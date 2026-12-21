//! Scope: The helper „Board erfassen“; nothing else.
//!
//! Helper „Board erfassen“: the board profile of a device type (`docs/concepts/board-profiles.md`)
//! is read from a running device of the type: its ethernet ports and its switch chips. What the
//! device reports in a way a profile can't take is named in the plan, for the operator to add by
//! hand. Only the profile is written, to the device type, which every device of it takes.
use super::{NetboxPlan, PlanStep, UpdateBoardProfile, plan_device};
use crate::{
    Error,
    config::CONFIG,
    device::ros::hw_facts::{self, PoeKind, ReadPort, ReadSwitch},
    device::{Credentials, Path, bootstrap::reachable_address, connect_reader},
    topology::access::device::DeviceAccess,
};
use i18n::changelog::Plan;
use mikrotik_model::{
    model::{InterfaceEthernet, InterfaceEthernetListedSwitch, PoeOut},
    resource::collect_resource,
    value::RosValue,
};
use std::time::Duration;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_secs(20);

pub async fn plan(device: &DeviceAccess) -> Result<NetboxPlan, Error> {
    let device_type_id = device
        .device_type_id()
        .ok_or_else(|| Error::UnknownDevice(device.id().0))?;
    let (ports, switches) = timeout(TIMEOUT, read(device))
        .await
        .map_err(|_| Error::BoardRead("no answer".into()))??;
    let captured = hw_facts::capture(&ports, &switches)
        .map_err(|error| Error::BoardRead(error.to_string().into()))?;
    let value = serde_json::to_value(&captured.profile)
        .map_err(|error| Error::Preview(error.to_string().into()))?;
    if device.hw_profile_json() == Some(&value) {
        return Err(Error::NothingToChange);
    }
    let profile = value.to_string();
    let before = device
        .hw_profile_json()
        .map(|before| Box::<str>::from(before.to_string()));
    let mut plan = NetboxPlan::new(
        device,
        Plan::BoardProfile {
            device_type: device.device_type().into(),
        },
    );
    plan.steps
        .push(PlanStep::UpdateBoardProfile(UpdateBoardProfile {
            device: plan_device(device),
            device_type: device.device_type().into(),
            device_type_id,
            profile: profile.into(),
            profile_before: before,
            unresolved: captured.unresolved.into_iter().map(Into::into).collect(),
        }));
    Ok(plan)
}

/// The ethernet ports and switches `device` reports.
async fn read(device: &DeviceAccess) -> Result<(Vec<ReadPort>, Vec<ReadSwitch>), Error> {
    let address =
        reachable_address(device).ok_or_else(|| Error::NoAddress(device.name().into()))?;
    let credentials = Credentials::Named(
        device
            .credentials()
            .ok_or(Error::MissingCredentials)?
            .into(),
    );
    // the management proxy's device is reached as the rest are
    let _ = &CONFIG;
    let client = connect_reader(device, address, &Path::Routed, &credentials).await?;
    let text = |value: &[u8]| String::from_utf8_lossy(value).into_owned();
    let ports = collect_resource::<InterfaceEthernet>(&client)
        .await?
        .iter()
        .map(|port| ReadPort {
            default_name: text(&port.status.default_name),
            l2mtu: port.cfg.l_2_mtu,
            advertise: port
                .cfg
                .advertise
                .iter()
                .map(|speed| text(&speed.encode_ros()))
                .collect(),
            poe_out: port.cfg.poe_out.as_ref().map(|_: &PoeOut| {
                if port.cfg.poe_voltage.is_some() {
                    PoeKind::PowerControl
                } else {
                    PoeKind::PowerCycle
                }
            }),
            switch: port.status.switch.as_deref().map(text),
        })
        .collect();
    let switches = collect_resource::<InterfaceEthernetListedSwitch>(&client)
        .await?
        .iter()
        .filter_map(|switch| {
            Some(ReadSwitch {
                name: text(&switch.status.name),
                kind: text(switch.status._type.as_deref()?),
            })
        })
        .collect();
    Ok((ports, switches))
}

#[cfg(test)]
mod test;
