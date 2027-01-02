//! Scope: Tests of `ros::progress`; nothing else.
use super::{Instrument, Progress, instrument, rejection};
use crate::device::ros::fallback::Rearmed;
use std::time::Duration;

const SCRIPT: &str =
    "/interface/list\nadd name=a\nadd name=b\n/ip/address\nadd address=10.0.0.1/24 interface=a\n";

fn how(probe: bool, rearm: bool) -> Instrument<'static> {
    Instrument {
        file: "flash/netbox-provisioner-progress.txt",
        run: "r1",
        lead: Duration::from_secs(1),
        probe: probe.then(|| "10.0.2.2".parse().unwrap()),
        rearm: rearm.then_some(Duration::from_secs(90)),
        fallback: "netbox-provisioner-fallback",
    }
}

#[test]
fn the_script_lines_stay_in_order_with_their_marks() {
    let script = instrument(SCRIPT, &how(true, true));
    let kept: Vec<&str> = script
        .lines()
        .filter(|line| SCRIPT.lines().any(|original| original == *line))
        .collect();
    assert_eq!(kept, SCRIPT.lines().collect::<Vec<_>>());
    assert!(
        script.contains("$mark \"section 4\"\n/ip/address\n"),
        "{script}"
    );
    assert!(
        script.contains(":set ln 5\nadd address=10.0.0.1/24 interface=a\n"),
        "{script}"
    );
    assert!(script.contains("$probe \"lost 5\""), "{script}");
    assert!(script.contains("interval=90s"), "{script}");
    assert!(
        script.contains("/file add name=\"flash/netbox-provisioner-progress.txt\""),
        "{script}"
    );
}

#[test]
fn without_probe_or_fallback_nothing_pings_or_rearms() {
    let script = instrument(SCRIPT, &how(false, false));
    assert!(!script.contains("/ping"), "{script}");
    assert!(!script.contains("scheduler"), "{script}");
}

#[test]
fn marks_of_a_run_that_lost_the_provisioner() {
    let text = "10:00:01 start 5 r1\n10:00:01 ping 10.0.2.2\n10:00:02 section 1\n\
                10:00:02 section 4\n10:00:03 lost 5\n10:00:04 done\n10:00:04 rearmed 90 1w1d11:21:27\n";
    let progress = Progress::parse(text, "r1").unwrap();
    assert_eq!(progress.lines, 5);
    assert_eq!(progress.section, Some(4));
    assert_eq!(progress.reach, [(5, true)]);
    assert_eq!(progress.probe, Some(("10.0.2.2".into(), true)));
    assert!(progress.done && progress.finished());
    assert_eq!(progress.rearmed, Some(90));
    let at = Duration::from_secs(((8 * 24 + 11) * 60 + 21) * 60 + 27);
    assert_eq!(
        progress.rearm(),
        Some(Rearmed {
            at,
            window: Duration::from_secs(90)
        })
    );
}

/// The uptime as a script writes it, which the fallback's time counts from.
#[test]
fn uptimes_of_a_script() {
    let uptime = |text| super::script_uptime(text).map(|d| d.as_secs());
    assert_eq!(uptime("00:12:34"), Some(754));
    assert_eq!(uptime("2d00:00:05"), Some(2 * 86400 + 5));
    assert_eq!(uptime("1w00:00:00"), Some(7 * 86400));
    assert_eq!(uptime("12:34"), None);
}

#[test]
fn an_error_keeps_routeros_message_without_its_own_line() {
    let text = "10:00:01 start 5 r1\n10:00:02 section 1\n10:00:02 error 3 failure: already have \
                interface list with such name (/interface/list/add; line 21)\n";
    let progress = Progress::parse(text, "r1").unwrap();
    assert!(progress.finished() && !progress.done);
    assert_eq!(
        progress.error,
        Some((
            3,
            "failure: already have interface list with such name (/interface/list/add)".into()
        ))
    );
}

#[test]
fn marks_of_another_run_are_not_taken() {
    assert_eq!(
        Progress::parse("10:00:01 start 5 r0\n10:00:02 done\n", "r1"),
        None
    );
    assert_eq!(Progress::parse("", "r1"), None);
}

/// A log entry of the device, as `/log` gives one.
fn entry(
    id: u32,
    topics: &[mikrotik_model::model::LogTopic],
    message: &str,
) -> mikrotik_model::model::LogState {
    use mikrotik_model::value::{ParseRosValueResult, RosValue};
    let ParseRosValueResult::Value(time) =
        mikrotik_model::value::LogTime::parse_ros(b"2026-12-07 05:54:07")
    else {
        panic!("a log time")
    };
    mikrotik_model::model::LogState {
        id: mikrotik_model::value::Id(id),
        time,
        topics: topics.iter().cloned().collect(),
        message: message.into(),
        extra_info: None,
    }
}

/// A script RouterOS doesn't parse (E25): no mark, only the log naming the line of the script
/// as it is on the device (CHR 7.24.6), which goes back to the generated script's line; an
/// entry from before the script doesn't count.
#[test]
fn a_refused_script_names_its_line_of_the_generated_script() {
    use mikrotik_model::model::LogTopic::{Debug, Error, Info, Script, System};
    let source = instrument(SCRIPT, &how(true, true));
    // the instrumented line of the generated line 5 (`add address=…`)
    let at = source
        .lines()
        .position(|line| line == "add address=10.0.0.1/24 interface=a")
        .unwrap()
        + 1;
    let log = [
        entry(
            3,
            &[Script, Error, Debug],
            "expected end of command (line 2 column 1)",
        ),
        entry(8, &[System, Info], "new script added"),
        entry(
            9,
            &[Script, Error],
            "executing script netbox-provisioner-apply",
        ),
        entry(
            10,
            &[Script, Error, Debug],
            &format!("expected end of command (line {at} column 12)"),
        ),
    ];
    let refused = rejection(&log, 8, &source).unwrap();
    assert!(refused.rejected);
    assert!(refused.finished());
    assert_eq!(refused.lines, 5);
    assert_eq!(refused.error, Some((5, "expected end of command".into())));
    // nothing after the script started: no refusal
    assert_eq!(rejection(&log, 10, &source), None);
}

/// A script too long for one `source`: every part fits, each begins at the root with the table
/// it goes on in, the lines keep their order, and the first script runs the parts with the
/// marks as globals and takes those away at its end.
#[test]
fn a_long_script_goes_into_parts() {
    use super::{SOURCE_LIMIT, instrument_parts};
    let mut script = String::from("/ip/firewall/filter\n");
    for n in 0..1500 {
        script.push_str(&format!(
            "move [find comment=\"netbox-provisioner: rule {n}\" dynamic!=yes] destination=*13\n"
        ));
    }
    script.push_str("/ip/address\nadd address=10.0.0.1/24 interface=a\n");
    let how = how(true, true);
    assert_eq!(
        instrument_parts(SCRIPT, &how, "apply"),
        [instrument(SCRIPT, &how)],
        "a short one stays one"
    );
    let scripts = instrument_parts(&script, &how, "apply");
    assert!(scripts.len() > 2, "{}", scripts.len());
    assert!(scripts.iter().all(|source| source.len() <= SOURCE_LIMIT));
    let (main, parts) = scripts.split_first().unwrap();
    for number in 1..=parts.len() {
        assert!(main.contains(&format!("/system script run \"apply-{number}\"\n")));
    }
    assert!(main.starts_with(":global npMark do={"), "{main}");
    assert!(main.contains("$npMark \"start 1503 r1\""), "{main}");
    assert!(main.contains("interval=90s"), "{main}");
    assert!(main.contains("/system script environment remove"), "{main}");
    for part in parts {
        assert!(
            part.starts_with(":global npMark; :global npProbe;"),
            "{part}"
        );
        let first_command = part
            .lines()
            .position(|line| line.starts_with("move ") || line.starts_with("add "));
        let first_table = part.lines().position(|line| line.starts_with('/'));
        assert!(
            first_table < first_command,
            "a part starts in its table: {part}"
        );
    }
    let kept: Vec<&str> = parts
        .iter()
        .flat_map(|part| part.lines())
        .filter(|line| script.lines().any(|original| original == *line))
        .collect();
    // the table line repeated at the start of a part counts once
    let mut without_repeats = Vec::new();
    let mut table = "";
    for line in kept {
        if line.starts_with('/') {
            if line == table {
                continue;
            }
            table = line;
        }
        without_repeats.push(line);
    }
    assert_eq!(without_repeats, script.lines().collect::<Vec<_>>());
}
