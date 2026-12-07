//! Scope: The helper „Umbenennen“: new names for devices in NetBox and the labels naming them;
//! not who logs in under which name (`device::other_device_named`).
//!
//! Devices get new names in NetBox (E23, `docs/config-helper.md`), several at once, so names
//! can be swapped or passed on in a chain: only the names after the whole plan must be unique.
//! The ports of other devices cabled to a renamed one whose label names it (the rule of
//! `LabelNotFarEnd`) get the new name as label. NetBox keeps a name unique, so where a name is
//! still another renamed device's, that one first gets a name of its own for the moment
//! (`<old>-umbenennen`), and its new one after.
use super::{NetboxPlan, PlanStep, UpdateDeviceName, UpdateInterface, plan_device, plan_interface};
use crate::{
    Error,
    topology::{DeviceId, Topology, findings::names},
};
use i18n::changelog::Plan;
use std::{collections::BTreeMap, sync::Arc};

/// A device and its new name.
#[derive(Debug, Clone, PartialEq, Eq, async_graphql::InputObject)]
pub struct RenameEntry {
    pub device: u32,
    pub name: String,
}

/// The devices to rename, the first the one whose plan it is.
#[derive(Debug, Clone, PartialEq, Eq, async_graphql::InputObject)]
pub struct RenameInput {
    pub renames: Vec<RenameEntry>,
}

/// The suffix of a name a device has for the moment, while its new one is still another's.
const INTERIM: &str = "-umbenennen";

pub fn plan(topology: &Arc<Topology>, input: &RenameInput) -> Result<NetboxPlan, Error> {
    let first = input.renames.first().ok_or(Error::NothingToChange)?;
    let device = topology
        .get_device_by_id(&DeviceId(first.device))
        .ok_or(Error::UnknownDevice(first.device))?;
    // the new name of each device renamed, by its id
    let mut renamed = BTreeMap::new();
    for entry in &input.renames {
        let device = topology
            .get_device_by_id(&DeviceId(entry.device))
            .ok_or(Error::UnknownDevice(entry.device))?;
        let name = entry.name.trim();
        if name.is_empty() {
            return Err(Error::NameMissing(device.name().into()));
        }
        if name != device.name() {
            renamed.insert(device.id(), (device, Box::<str>::from(name)));
        }
    }
    if renamed.is_empty() {
        return Err(Error::NothingToChange);
    }
    // the names afterwards: each once
    let mut after = BTreeMap::<Box<str>, DeviceId>::new();
    for other in topology.list_devices() {
        let name = renamed
            .get(&other.id())
            .map_or_else(|| other.name().into(), |(_, name)| name.clone());
        if after.insert(name.clone(), other.id()).is_some() {
            return Err(Error::DeviceNameTaken(name));
        }
    }
    let mut plan = NetboxPlan::new(
        &device,
        Plan::Rename {
            renames: renamed
                .values()
                .map(|(device, name)| (device.name().into(), name.clone()))
                .collect(),
        },
    );
    // in an order that takes no name another still has: one waiting for its name gets a name
    // for the moment, and its new one once the name is free
    let mut current = topology
        .list_devices()
        .map(|other| (other.id(), Box::<str>::from(other.name())))
        .collect::<BTreeMap<_, _>>();
    let mut waiting = renamed.keys().copied().collect::<Vec<_>>();
    while !waiting.is_empty() {
        let free = waiting.iter().position(|id| {
            let name = &renamed[id].1;
            !current
                .iter()
                .any(|(other, held)| other != id && held == name)
        });
        let (index, interim) = match free {
            Some(index) => (index, false),
            // a swap or a ring: the first one steps aside
            None => (0, true),
        };
        let id = waiting[index];
        let (device, name) = &renamed[&id];
        let before = current[&id].clone();
        let name = if interim {
            format!("{}{INTERIM}", device.name()).into()
        } else {
            waiting.remove(index);
            name.clone()
        };
        plan.steps
            .push(PlanStep::UpdateDeviceName(UpdateDeviceName {
                device: plan_device(device),
                name: name.clone(),
                name_before: before,
            }));
        current.insert(id, name);
    }
    // the labels of the ports cabled to a renamed device that name it
    for (device, name) in renamed.values() {
        for port in device.interfaces().iter() {
            for far in port.connected_interfaces() {
                let Some(far_device) = far.device() else {
                    continue;
                };
                if far_device.id() == device.id() {
                    continue;
                }
                let Some(label) = far.label() else {
                    continue;
                };
                if !names(label, device.name()) || label == &**name {
                    continue;
                }
                plan.steps.push(PlanStep::UpdateInterface(UpdateInterface {
                    interface: plan_interface(&far),
                    label: Some(name.clone()),
                    label_before: Some(label.into()),
                    mtu: None,
                    mtu_before: None,
                    tags_added: Box::default(),
                    tags_removed: Vec::new(),
                    poe: None,
                    poe_before: None,
                    poe_removed: false,
                }));
            }
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod test;
