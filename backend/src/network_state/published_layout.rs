//! Scope: The network map's layout published in NetBox (custom field `map_position`) written,
//! removed and the last of these taken back; not laying it out (frontend).
//!
//! Each write goes with a changelog message of [`PREFIX`], so NetBox's changelog tells which
//! changes belong to one: taking back the last finds its changes there (same message, one after
//! the other) and writes each device's value from before. Taking back is itself such a write,
//! so a second one brings back what the first took back.
use crate::netbox::{NetboxError, rest::NetboxRest};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// What every changelog message of a layout write starts with.
pub const PREFIX: &str = "Netz-Karte, Layout";

/// The changelog message of a write of `what` by `user`, with the time it starts: one write's
/// changes have the same message, and no other write's.
pub fn message(what: &str, user: &str) -> String {
    let now = time::OffsetDateTime::now_utc();
    let started = now
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| now.unix_timestamp_nanos().to_string());
    format!("{PREFIX} {what} ({user}, {started})")
}

/// Writes `positions` (device id → position, `None` removes it) to NetBox.
pub async fn write(
    rest: &NetboxRest,
    positions: &BTreeMap<u32, Option<(i32, i32)>>,
) -> Result<(), NetboxError> {
    for (id, position) in positions {
        let value = position.map(|(x, y)| json!({ "x": x, "y": y }));
        rest.update(
            &format!("dcim/devices/{id}/"),
            json!({ "custom_fields": { "map_position": value } }),
        )
        .await?;
    }
    Ok(())
}

/// How far apart in time two changes of one write may be: a write is a request per device.
const WITHIN_SECONDS: i64 = 120;

/// The positions from before the last layout write in `changes` (NetBox's object changes of
/// devices, newest first, as `core/object-changes/` answers them): its changes are the newest one
/// with a message of [`PREFIX`] and those before it with the same message, each at most
/// [`WITHIN_SECONDS`] before the next, a device once (a write changes each once). The message
/// tells a write apart since it holds its start; before (until 2026-12-30) it held the user
/// alone, the time and the device once tell those apart. Empty when there was none.
pub fn before_last_write(changes: &[Value]) -> BTreeMap<u32, Option<(i32, i32)>> {
    let message = |change: &Value| change["message"].as_str().unwrap_or_default().to_string();
    let time = |change: &Value| {
        change["time"]
            .as_str()
            .and_then(|t| {
                time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()
            })
            .map(|t| t.unix_timestamp())
    };
    let position = |data: &Value| {
        let p = &data["custom_fields"]["map_position"];
        Some((p["x"].as_i64()? as i32, p["y"].as_i64()? as i32))
    };
    let mut layout = changes.iter().filter(|c| message(c).starts_with(PREFIX));
    let Some(last) = layout.next() else {
        return BTreeMap::new();
    };
    let wanted = message(last);
    let id = |change: &Value| change["changed_object_id"].as_u64();
    let mut group = vec![last];
    let mut seen = std::collections::BTreeSet::from([id(last)]);
    let mut next_time = time(last);
    for change in layout {
        if message(change) != wanted || !seen.insert(id(change)) {
            break;
        }
        match (time(change), next_time) {
            (Some(t), Some(next)) if next - t <= WITHIN_SECONDS => next_time = Some(t),
            _ => break,
        }
        group.push(change);
    }
    let mut before = BTreeMap::new();
    for change in group {
        if let Some(id) = id(change) {
            before.insert(id as u32, position(&change["prechange_data"]));
        }
    }
    before
}

/// NetBox's newest changes of devices, newest first, for [`before_last_write`].
pub async fn recent_changes(rest: &NetboxRest) -> Result<Vec<Value>, NetboxError> {
    let answer = rest
        .find(
            "core/object-changes/",
            &[
                ("changed_object_type", "dcim.device"),
                ("ordering", "-time"),
                ("limit", "1000"),
            ],
        )
        .await?;
    Ok(answer["results"].as_array().cloned().unwrap_or_default())
}

#[cfg(test)]
mod test;
