//! Scope: The marks the apply script leaves on the device and reading them; not what is done with
//! them (`apply`).
//!
//! Marks the apply script leaves on the device as it goes, in a file (`/file`), which outlasts
//! the reboot of a fallback: how far it got, the line it stopped at and why, and after which
//! line the provisioner stopped answering a ping from the device. The provisioner reads it
//! while it waits, so it learns of the script's end without its connection, and after a
//! fallback, to show where the apply cut the device off.
//!
//! The script also brings the fallback forward once it is through (`rearm`): from its end the
//! provisioner has the fallback's window to reach the device, instead of a delay counted from
//! the start that has to cover a script of any length.
//!
//! Checked on a CHR (7.24.5): a table line (`/ip/address`) inside `:onerror … in={}` keeps its
//! context across the script's own `:set`/`:if` lines, `$e` holds RouterOS' message, `/ping
//! … count=1` gives the number of replies, and `/file set … contents=` takes text.
use crate::{Error, device::ros::fallback::Rearmed};
use mikrotik_model::{
    command::Reads,
    model::{File, LogState, LogTopic, SystemScript, UserActiveState},
    resource::collect_resource,
};
use std::{collections::HashMap, fmt::Write, net::IpAddr, time::Duration};

/// The file the marks go to (`.txt` keeps RouterOS from taking it as anything else).
pub const FILE: &str = "netbox-provisioner-progress.txt";

/// Whether the device's root directory is in RAM: it has a disk `flash` (16 MiB of flash), and
/// what is uploaded to the root takes memory, not flash.
pub async fn root_in_ram(raw: &impl Reads) -> Result<bool, Error> {
    Ok(collect_resource::<File>(raw).await?.iter().any(|file| {
        *file.cfg.name.0 == *b"flash"
            && file
                .cfg
                ._type
                .as_ref()
                .is_some_and(|kind| *kind.0 == *b"disk")
    }))
}

/// Where [`FILE`] outlasts a reboot: under `flash/` where the device has that disk, its root is
/// in RAM then (lab-w60-a, a wAP 60G, 7.23.8: the marks were gone after the fallback's reboot,
/// only `flash/…` was left); in the root elsewhere (a CHR, newer RouterBOARDs).
pub async fn file_path(raw: &impl Reads) -> Result<String, Error> {
    Ok(if root_in_ram(raw).await? {
        format!("flash/{FILE}")
    } else {
        FILE.into()
    })
}

/// What [`instrument`] adds to a script.
pub struct Instrument<'a> {
    /// the file of the marks ([`file_path`])
    pub file: &'a str,
    /// names this run in the file, so a file left from an apply before isn't taken for it
    pub run: &'a str,
    /// how long the script waits before it changes anything
    pub lead: Duration,
    /// the provisioner's address as the device sees it: pinged after each line, until it
    /// doesn't answer, and then before each table, until it answers again
    pub probe: Option<IpAddr>,
    /// the fallback's new delay from the script's end, or after its error; `None` without a
    /// fallback
    pub rearm: Option<Duration>,
    /// the scheduler entry of the fallback
    pub fallback: &'a str,
}

/// The most a script's `source` may have: RouterOS closes the API connection at a sentence of
/// 64 KiB (CHR 7.24.8: a `source` of 65 490 bytes went in, one more closed it without a reply)
/// and refuses a longer one built on the device ("maximum message size exceeded").
pub const SOURCE_LIMIT: usize = 60_000;

/// The names of what the marks need: local to one script, or global where the script is in parts
/// ([`instrument_parts`]), whose scripts don't see each other's locals.
struct Names {
    mark: &'static str,
    probe: &'static str,
    again: &'static str,
    ln: &'static str,
    reach: &'static str,
    /// `:local` or `:global`
    scope: &'static str,
}

const LOCAL: Names = Names {
    mark: "mark",
    probe: "probe",
    again: "again",
    ln: "ln",
    reach: "reach",
    scope: ":local",
};

/// prefixed, so no hand-made script's globals are taken
const GLOBAL: Names = Names {
    mark: "npMark",
    probe: "npProbe",
    again: "npAgain",
    ln: "npLn",
    reach: "npReach",
    scope: ":global",
};

/// `script` (a generated one: a table line, then a command per line) with the marks of `how`.
/// Lines are counted from 1 as `script` has them, table lines included.
pub fn instrument(script: &str, how: &Instrument) -> String {
    let n = &LOCAL;
    let mut out = head(script, how, n);
    let _ = writeln!(out, ":onerror e in={{");
    for (_, unit) in units(script, how, n) {
        out.push_str(&unit);
    }
    out.push_str(&end(how, n));
    out.push_str(&tail(how, n));
    out
}

/// [`instrument`] as scripts of at most [`SOURCE_LIMIT`]: the one script where it fits, else a
/// script running parts named `<name>-<n>` one after the other (`/system script run`), each
/// with the tables it carries on and the marks as globals. An error in a part, a syntax error
/// too, stops it and lands in the first script's `:onerror` with RouterOS' message, the line
/// then being the first of that part (CHR 7.24.8).
pub fn instrument_parts(script: &str, how: &Instrument, name: &str) -> Vec<String> {
    let whole = instrument(script, how);
    if whole.len() <= SOURCE_LIMIT {
        return vec![whole];
    }
    let n = &GLOBAL;
    let declare = [n.mark, n.probe, n.again, n.ln, n.reach]
        .map(|global| format!(":global {global}"))
        .join("; ")
        + "\n";
    // each part with the script line it starts at
    let mut parts: Vec<(usize, String)> = Vec::new();
    let mut table: Option<&str> = None;
    for (index, (line, unit)) in units(script, how, n).into_iter().enumerate() {
        let opens_table = line.starts_with('/');
        let full = parts
            .last()
            .is_none_or(|(_, part)| part.len() + unit.len() > SOURCE_LIMIT);
        if full {
            let mut part = declare.clone();
            // the table the commands go on in carries over: each script starts at the root
            if let Some(table) = table.filter(|_| !opens_table) {
                let _ = writeln!(part, "{table}");
            }
            parts.push((index + 1, part));
        }
        if opens_table {
            table = Some(line);
        }
        parts.last_mut().expect("one at least").1.push_str(&unit);
    }
    let mut main = head(script, how, n);
    let _ = writeln!(main, ":onerror e in={{");
    for (number, (first, _)) in parts.iter().enumerate() {
        let _ = writeln!(main, ":set {} {first}", n.ln);
        let _ = writeln!(main, "/system script run \"{name}-{}\"", number + 1);
    }
    main.push_str(&end(how, n));
    main.push_str(&tail(how, n));
    let globals = [n.mark, n.probe, n.again, n.ln, n.reach]
        .map(|global| format!("name=\"{global}\""))
        .join(" or ");
    let _ = writeln!(
        main,
        ":do {{ /system script environment remove [find where {globals}] }} on-error={{}}"
    );
    std::iter::once(main)
        .chain(parts.into_iter().map(|(_, part)| part))
        .collect()
}

/// The marks' functions and the start: the file emptied, the start marked, a first ping, the
/// lead.
fn head(script: &str, how: &Instrument, n: &Names) -> String {
    let mut out = String::new();
    let file = how.file;
    let append = format!(
        ":do {{ /file set \"{file}\" contents=([/file get \"{file}\" contents] . [/system clock get time] . \" \" . $1 . \"\\n\") }} on-error={{}}"
    );
    let lines = script.lines().count();
    let (scope, mark, probe, again, ln, reach) = (n.scope, n.mark, n.probe, n.again, n.ln, n.reach);
    let _ = writeln!(out, "{scope} {mark} do={{ {append} }}");
    if let Some(address) = how.probe {
        let _ = writeln!(
            out,
            "{scope} {probe} do={{ :if ([/ping {address} count=1] > 0) do={{ :return \"ok\" }}; {append}; :return \"lost\" }}"
        );
        let _ = writeln!(
            out,
            "{scope} {again} do={{ :if ([/ping {address} count=1] = 0) do={{ :return \"lost\" }}; {append}; :return \"ok\" }}"
        );
    }
    let _ = writeln!(out, "{scope} {ln} 0");
    let _ = writeln!(out, "{scope} {reach} \"off\"");
    let _ = writeln!(
        out,
        ":do {{ /file remove [find name=\"{file}\"] }} on-error={{}}"
    );
    let _ = writeln!(
        out,
        ":do {{ /file add name=\"{file}\" contents=\"\" }} on-error={{}}"
    );
    let _ = writeln!(out, "${mark} \"start {lines} {}\"", how.run);
    if let Some(address) = how.probe {
        let _ = writeln!(
            out,
            ":if ([/ping {address} count=1] > 0) do={{ :set {reach} \"ok\"; ${mark} \"ping {address}\" }} else={{ ${mark} \"noping {address}\" }}"
        );
    }
    let _ = writeln!(out, ":delay {}s", how.lead.as_secs().max(1));
    out
}

/// Each line of `script` with its marks, after the line itself.
fn units<'s>(script: &'s str, how: &Instrument, n: &Names) -> Vec<(&'s str, String)> {
    let (mark, probe, again, ln, reach) = (n.mark, n.probe, n.again, n.ln, n.reach);
    script
        .lines()
        .enumerate()
        .map(|(index, line)| {
            let number = index + 1;
            let mut out = String::new();
            if line.starts_with('/') {
                if how.probe.is_some() {
                    let _ = writeln!(
                        out,
                        ":if (${reach} = \"lost\") do={{ :set {reach} [${again} (\"back \" . ${ln})] }}"
                    );
                }
                let _ = writeln!(out, "${mark} \"section {number}\"");
                let _ = writeln!(out, "{line}");
            } else {
                let _ = writeln!(out, ":set {ln} {number}");
                let _ = writeln!(out, "{line}");
                if how.probe.is_some() {
                    let _ = writeln!(
                        out,
                        ":if (${reach} = \"ok\") do={{ :set {reach} [${probe} \"lost {number}\"] }}"
                    );
                }
            }
            (line, out)
        })
        .collect()
}

/// After the last line: the last looks for the provisioner, `done`, and the error of the
/// `:onerror` begun after [`head`].
fn end(how: &Instrument, n: &Names) -> String {
    let (mark, again, ln, reach) = (n.mark, n.again, n.ln, n.reach);
    let mut out = String::new();
    // a ping lags behind a change (a drop rule removed answers the ping a second later), so
    // the end looks a few times
    if how.probe.is_some() {
        let _ = writeln!(
            out,
            ":for i from=1 to=3 do={{ :if (${reach} = \"lost\") do={{ :delay 1s; :set {reach} [${again} (\"back \" . ${ln})] }} }}"
        );
    }
    let _ = writeln!(out, "${mark} \"done\"");
    let _ = writeln!(out, "}} do={{ ${mark} (\"error \" . ${ln} . \" \" . $e) }}");
    out
}

/// The fallback brought forward to its window.
fn tail(how: &Instrument, n: &Names) -> String {
    let mut out = String::new();
    if let Some(window) = how.rearm {
        let name = how.fallback;
        let mark = n.mark;
        let seconds = window.as_secs().max(1);
        let _ = writeln!(
            out,
            ":do {{ :local s [/system scheduler find name=\"{name}\"]; :if ([:len $s] > 0) do={{ \
             :local ev [/system scheduler get $s on-event]; :local c [/system scheduler get $s comment]; \
             /system scheduler remove $s; \
             /system scheduler add name=\"{name}\" interval={seconds}s on-event=$ev comment=$c; \
             ${mark} (\"rearmed {seconds} \" . [/system resource get uptime]) }} }} on-error={{ ${mark} \"rearm-failed\" }}"
        );
    }
    out
}

/// The marks of a run, as [`instrument`] leaves them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Progress {
    /// the lines of the script
    pub lines: u32,
    /// the line of the last table begun
    pub section: Option<u32>,
    pub done: bool,
    /// the line it stopped at and RouterOS' reason
    pub error: Option<(u32, Box<str>)>,
    /// the address pinged, and whether it answered before the script changed anything
    pub probe: Option<(Box<str>, bool)>,
    /// the lines after which the ping stopped (`true`) or came back (`false`), in order
    pub reach: Vec<(u32, bool)>,
    /// the fallback's new delay from the end
    pub rearmed: Option<u64>,
    /// the device's uptime then, which the scheduler counts by
    pub rearmed_at: Option<Duration>,
    /// bringing the fallback forward failed: its delay from the start counts
    pub rearm_failed: bool,
    /// the file as it is, each line with the device's time; for a script RouterOS refused,
    /// its log entries
    pub text: Box<str>,
    /// RouterOS refused the script before its first line (`error`, E25): nothing of it ran
    pub rejected: bool,
}

impl Progress {
    /// The script has come to its end, or stopped at an error.
    pub fn finished(&self) -> bool {
        self.done || self.error.is_some()
    }

    /// When the fallback fires, where the script brought it forward.
    pub fn rearm(&self) -> Option<Rearmed> {
        Some(Rearmed {
            at: self.rearmed_at?,
            window: Duration::from_secs(self.rearmed?),
        })
    }

    /// The marks in `text`, if they are of `run`.
    pub fn parse(text: &str, run: &str) -> Option<Progress> {
        let mut progress = Progress {
            text: text.into(),
            ..Progress::default()
        };
        let mut of_run = false;
        for line in text.lines() {
            // `HH:MM:SS kind args`
            let Some((_, mark)) = line.split_once(' ') else {
                continue;
            };
            let (kind, args) = mark.split_once(' ').unwrap_or((mark, ""));
            let number = || args.split(' ').next().and_then(|n| n.parse::<u32>().ok());
            match kind {
                "start" => {
                    let mut parts = args.split(' ');
                    progress.lines = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    of_run = parts.next() == Some(run);
                }
                "ping" => progress.probe = Some((args.into(), true)),
                "noping" => progress.probe = Some((args.into(), false)),
                "section" => progress.section = number(),
                "lost" => progress.reach.extend(number().map(|n| (n, true))),
                "back" => progress.reach.extend(number().map(|n| (n, false))),
                "done" => progress.done = true,
                "error" => {
                    let (line, message) = args.split_once(' ').unwrap_or((args, ""));
                    progress.error =
                        Some((line.parse().unwrap_or(0), without_line(message).into()));
                }
                "rearmed" => {
                    let mut parts = args.split(' ');
                    progress.rearmed = parts.next().and_then(|n| n.parse().ok());
                    progress.rearmed_at = parts.next().and_then(script_uptime);
                }
                "rearm-failed" => progress.rearm_failed = true,
                _ => {}
            }
        }
        of_run.then_some(progress)
    }
}

/// An uptime as a script writes it: `1w1d11:21:27`, `2d00:00:05`, `00:12:34`.
fn script_uptime(text: &str) -> Option<Duration> {
    let (weeks, rest) = text.split_once('w').unwrap_or(("0", text));
    let (days, clock) = rest.split_once('d').unwrap_or(("0", rest));
    let mut parts = clock
        .split(':')
        .map(|part| part.split('.').next().unwrap_or(part).parse::<u64>());
    let (Some(Ok(hours)), Some(Ok(minutes)), Some(Ok(seconds)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let days = weeks.parse::<u64>().ok()? * 7 + days.parse::<u64>().ok()?;
    Some(Duration::from_secs(
        ((days * 24 + hours) * 60 + minutes) * 60 + seconds,
    ))
}

/// RouterOS' message without the line of the instrumented script, which isn't the one shown
/// (`… (/interface/list/add; line 12)` → `… (/interface/list/add)`).
fn without_line(message: &str) -> String {
    match message.rfind("; line ") {
        Some(at) if message.ends_with(')') => format!("{})", &message[..at]),
        _ => message.into(),
    }
}

/// The newest entry of the device's log (`/log`), whose id a refusal of the script started
/// after it is newer than ([`rejection`]).
pub async fn last_log_id(raw: &impl Reads) -> Result<Option<u32>, Error> {
    Ok(collect_resource::<LogState>(raw)
        .await?
        .iter()
        .map(|entry| entry.id.0)
        .max())
}

/// RouterOS' refusal of the apply script `script` (its name) in the log after `after` (E25):
/// a script that doesn't parse runs no line and leaves no mark, only `script,error` entries
/// naming the line and column of the script as it is on the device (CHR 7.24.6: `bad
/// parameter foo (line 3 column 57)`). The line is taken back to the generated script's.
pub async fn read_rejection(
    raw: &impl Reads,
    script: &str,
    after: u32,
) -> Result<Option<Progress>, Error> {
    let log = collect_resource::<LogState>(raw).await?;
    if !log.iter().any(|entry| entry.id.0 > after) {
        return Ok(None);
    }
    let source = collect_resource::<SystemScript>(raw)
        .await?
        .into_iter()
        .find(|entry| entry.cfg.name.to_string() == script)
        .and_then(|entry| entry.cfg.source)
        .map(|source| source.to_string())
        .unwrap_or_default();
    Ok(rejection(&log, after, &source))
}

/// [`read_rejection`] in `log` with the script's `source` as it is on the device.
pub fn rejection(log: &[LogState], after: u32, source: &str) -> Option<Progress> {
    let entries = log
        .iter()
        .filter(|entry| entry.id.0 > after)
        .filter(|entry| {
            entry.topics.contains(&LogTopic::Script) && entry.topics.contains(&LogTopic::Error)
        })
        .collect::<Vec<_>>();
    let (at, message) = entries.iter().find_map(|entry| {
        let message = entry.message.to_string();
        Some((line_of(&message)?, message))
    })?;
    // the API's own run prefixes who ran it: `(api:admin@10.0.2.2) bad parameter …`
    let message = match message.strip_prefix('(') {
        Some(rest) if rest.starts_with("api:") => rest
            .split_once(") ")
            .map_or(message.clone(), |(_, after)| after.to_string()),
        _ => message,
    };
    let lines = source
        .lines()
        .find_map(|line| {
            line.strip_prefix("$mark \"start ")
                .and_then(|rest| rest.split(' ').next())
                .and_then(|n| n.parse().ok())
        })
        .unwrap_or(0);
    let generated = generated_line(source, at);
    Some(Progress {
        lines,
        error: Some((generated.unwrap_or(0), without_position(&message).into())),
        rejected: true,
        text: entries
            .iter()
            .map(|entry| format!("{} {}", entry.time, entry.message))
            .collect::<Vec<_>>()
            .join("\n")
            .into(),
        ..Progress::default()
    })
}

/// The line RouterOS names in `… (line 3 column 57)`.
fn line_of(message: &str) -> Option<u32> {
    let at = message.rfind("(line ")?;
    message[at + "(line ".len()..]
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// RouterOS' message without its position, which is the instrumented script's.
fn without_position(message: &str) -> &str {
    message
        .rfind(" (line ")
        .map_or(message, |at| &message[..at])
}

/// The line of the generated script that line `at` (from 1) of the instrumented `source` is
/// ([`instrument`]): the last `:set ln` or table mark before it, or the line itself; none in
/// the marks before the script's first line.
fn generated_line(source: &str, at: u32) -> Option<u32> {
    let mut current = None;
    for (index, line) in source.lines().enumerate() {
        if index + 1 > at as usize {
            break;
        }
        if let Some(n) = line.strip_prefix(":set ln ") {
            current = n.trim().parse().ok();
        } else if let Some(n) = line
            .strip_prefix("$mark \"section ")
            .and_then(|rest| rest.strip_suffix('"'))
        {
            current = n.parse().ok();
        }
    }
    current
}

/// The marks on the device, if there are any of `run` (in the root or under `flash/`).
pub async fn read(raw: &impl Reads, run: &str) -> Result<Option<Progress>, Error> {
    Ok(contents(raw)
        .await?
        .iter()
        .find_map(|text| Progress::parse(text, run)))
}

/// What the progress files on the device hold, of whichever run.
pub async fn contents(raw: &impl Reads) -> Result<Vec<Box<str>>, Error> {
    Ok(collect_resource::<File>(raw)
        .await?
        .iter()
        .filter(|file| file.cfg.name.to_string().trim_start_matches("flash/") == FILE)
        .filter_map(|file| file.cfg.contents.as_ref())
        .map(|contents| contents.to_string().into())
        .collect())
}

/// The provisioner's address as the device sees it: the one most of the device's API
/// sessions come from (the provisioner holds several), behind the SOCKS proxy the proxy's.
pub async fn provisioner_address(raw: &impl Reads) -> Result<Option<IpAddr>, Error> {
    let mut counts = HashMap::<IpAddr, usize>::new();
    for session in collect_resource::<UserActiveState>(raw).await? {
        if session.via.as_ref().is_some_and(|via| *via.0 == *b"api")
            && let Some(address) = session
                .address
                .as_ref()
                .and_then(|address| address.to_string().parse().ok())
        {
            *counts.entry(address).or_default() += 1;
        }
    }
    Ok(counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(address, _)| address))
}

#[cfg(test)]
mod test;
