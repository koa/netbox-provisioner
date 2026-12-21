//! Scope: The helper „Board erfassen“; nothing else.
//!
//! Helper „Board erfassen“: the board profile of a device type (`docs/concepts/board-profiles.md`)
//! is read from a running device of the type: its ethernet ports and its switch chips. What the
//! device reports in a way a profile can't take is named in the plan, for the operator to add by
//! hand. Only the profile is written, to the device type, which every device of it takes.
use super::{NetboxPlan, PlanStep, UpdateBoardProfile, plan_device};
use crate::{
    Error,
    device::ros::hw_facts::{self, PoeKind, ReadPort, ReadRadios, ReadSwitch, ReadWireless},
    topology::access::{DeviceTarget, device::DeviceAccess},
};
use i18n::changelog::Plan;
use mikrotik_model::{
    model::{
        InterfaceEthernet, InterfaceEthernetListedSwitch, InterfaceW60G, InterfaceWifiRadio,
        InterfaceWireless, PoeOut, SystemPackageState,
    },
    resource::collect_resource,
    value::RosValue,
};
use std::time::Duration;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_secs(20);

pub async fn plan(device: &DeviceAccess) -> Result<NetboxPlan, Error> {
    let device_type_id = device
        .device_type_id()
        .ok_or_else(|| Error::NoDeviceTypeId(device.name().into()))?;
    let (ports, switches, switch_problem, radios) = timeout(TIMEOUT, read(device))
        .await
        .map_err(|_| Error::BoardRead("no answer".into()))??;
    let mut captured = hw_facts::capture(&ports, &switches, &radios)
        .map_err(|error| Error::BoardRead(error.to_string().into()))?;
    // the ports are worth having without the chip
    if let Some(problem) = switch_problem {
        captured
            .unresolved
            .push(format!("Switch-Chip nicht lesbar: {problem}"));
    }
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
async fn read(
    device: &DeviceAccess,
) -> Result<(Vec<ReadPort>, Vec<ReadSwitch>, Option<String>, ReadRadios), Error> {
    // the way the device's page reaches it: the primary IP, else the address it is kept at or
    // the one of its initial setup (`DeviceAccess::connect`)
    let accessible = device
        .connect(DeviceTarget::default())
        .await?
        .ok_or_else(|| Error::NoAddress(device.name().into()))?;
    let client = accessible.reader();
    let text = |value: &[u8]| String::from_utf8_lossy(value).into_owned();
    let ports = collect_resource::<InterfaceEthernet>(client)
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
    // a board without a switch lists none; one this model can't read keeps the ports
    let (switches, problem) = match collect_resource::<InterfaceEthernetListedSwitch>(client).await
    {
        Ok(switches) => (
            switches
                .iter()
                .filter_map(|switch| {
                    Some(ReadSwitch {
                        name: text(&switch.status.name),
                        kind: text(switch.status._type.as_deref()?),
                    })
                })
                .collect(),
            None,
        ),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    // a stack's table is read where its package is installed: without it the table isn't there
    let packages: Vec<String> = collect_resource::<SystemPackageState>(client)
        .await?
        .into_iter()
        .filter(|package| !package.disabled)
        .map(|package| text(&package.name.0))
        .collect();
    let has = |name: &str| packages.iter().any(|package| package == name);
    let mut radios = ReadRadios {
        packages: packages.clone(),
        ..ReadRadios::default()
    };
    if has("wireless") {
        radios.wireless = collect_resource::<InterfaceWireless>(client)
            .await?
            .iter()
            .filter_map(|radio| {
                Some(ReadWireless {
                    default_name: text(radio.status.default_name.as_deref()?),
                    l2mtu: radio.cfg.l_2_mtu,
                    antenna_gain: radio.cfg.antenna_gain,
                })
            })
            .collect();
        radios.w60g = collect_resource::<InterfaceW60G>(client).await?.len();
    }
    if has("wifi-qcom") || has("wifi-qcom-ac") {
        radios.wifi = collect_resource::<InterfaceWifiRadio>(client).await?.len();
    }
    Ok((ports, switches, problem, radios))
}

#[cfg(test)]
mod test;
