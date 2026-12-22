//! Scope: Writing the board table of `hw_facts` to the device types in NetBox as board profiles,
//! once (`examples/export_board_profiles.rs`); nothing else.
//!
//! Each device type whose `model` is a board of the table (`same_board`, so also the names
//! `BOARD_ALIASES` gives) gets that board's profile as its custom field `hw_profile`
//! (`docs/concepts/board-profiles.md`). Never over a profile a device type has already: that one
//! was captured from a device or entered by hand. A name for several boards whose profiles
//! differ is left to the operator.
use crate::{
    device::ros::hw_facts::{BOARDS, BoardProfile, same_board, table_profile},
    netbox::{NetboxError, rest::NetboxRest},
};
use serde_json::{Value, json};

/// What the export does with one device type.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// the board's profile goes to the device type
    Write {
        id: u32,
        model: String,
        board: String,
        profile: Value,
    },
    /// nothing is written, and why
    Skip {
        id: u32,
        model: String,
        reason: Skipped,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skipped {
    /// not a board of the table
    NoBoard,
    /// it has this profile already
    Same,
    /// it has another one, which stays
    HasOther,
    /// the boards its name stands for have different profiles
    Ambiguous(Vec<String>),
}

/// The profile of every board of the table, by model, as JSON.
pub fn profiles() -> Vec<(String, Value)> {
    BOARDS
        .iter()
        .filter_map(|&model| {
            let profile = table_profile(model)?;
            Some((
                String::from_utf8_lossy(model).into_owned(),
                serde_json::to_value(profile).ok()?,
            ))
        })
        .collect()
}

/// What to do with each device type of NetBox's `dcim/device-types/` (the `results`).
pub fn plan(device_types: &[Value]) -> Vec<Entry> {
    let profiles = profiles();
    device_types
        .iter()
        .filter_map(|device_type| {
            let id = device_type["id"].as_u64()? as u32;
            let model = device_type["model"].as_str()?.to_owned();
            let skip = |reason| {
                Some(Entry::Skip {
                    id,
                    model: model.clone(),
                    reason,
                })
            };
            let boards: Vec<&(String, Value)> = profiles
                .iter()
                .filter(|(board, _)| same_board(&model, board))
                .collect();
            let Some((board, profile)) = boards.first().copied() else {
                return skip(Skipped::NoBoard);
            };
            if boards.iter().any(|(_, other)| other != profile) {
                return skip(Skipped::Ambiguous(
                    boards.iter().map(|(board, _)| board.clone()).collect(),
                ));
            }
            match &device_type["custom_fields"]["hw_profile"] {
                Value::Null => Some(Entry::Write {
                    id,
                    model,
                    board: board.clone(),
                    profile: profile.clone(),
                }),
                found if found == profile => skip(Skipped::Same),
                _ => skip(Skipped::HasOther),
            }
        })
        .collect()
}

/// The device types of NetBox, all of them.
pub async fn device_types(rest: &NetboxRest) -> Result<Vec<Value>, NetboxError> {
    let answer = rest
        .find("dcim/device-types/", &[("limit", "1000")])
        .await?;
    Ok(answer["results"].as_array().cloned().unwrap_or_default())
}

/// Writes the profile of `entry` to its device type; `Write` only.
pub async fn write(rest: &NetboxRest, entry: &Entry) -> Result<(), NetboxError> {
    if let Entry::Write { id, profile, .. } = entry {
        rest.update(
            &format!("dcim/device-types/{id}/"),
            json!({ "custom_fields": { "hw_profile": profile } }),
        )
        .await?;
    }
    Ok(())
}

/// Every profile the export writes is one this version reads.
pub fn all_valid() -> Result<(), String> {
    for (board, profile) in profiles() {
        BoardProfile::from_json(&profile).map_err(|error| format!("{board}: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod test;
