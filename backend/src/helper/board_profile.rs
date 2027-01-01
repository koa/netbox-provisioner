//! Scope: The helper „Board erfassen“; nothing else.
//!
//! Helper „Board erfassen“: the board profile of a device type (`docs/concepts/board-profiles.md`)
//! is read from a running device of the type: its ethernet ports and its switch chips. What the
//! device reports in a way a profile can't take is named in the plan, for the operator to add by
//! hand. Only the profile is written, to the device type, which every device of it takes.
use super::{NetboxPlan, PlanStep, UpdateBoardProfile, plan_device};
use crate::{
    Error,
    device::{
        access::collect_if_present,
        ros::hw_facts::{
            self, BoardProfile, Features, PoeGroupRun, PoeKind, ReadPort, ReadRadios, ReadSwitch,
            ReadWireless,
        },
    },
    topology::access::{DeviceTarget, device::DeviceAccess},
};
use i18n::changelog::Plan;
use mikrotik_model::{
    model::{
        InterfaceEthernet, InterfaceEthernetListedSwitch, InterfaceW60G, InterfaceWifiRadioState,
        InterfaceWireless, PoeOut, SystemPackageState, SystemRouterboardState,
    },
    resource::{SingleResource, collect_resource},
    value::RosValue,
};
use std::time::Duration;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_secs(20);

/// What a device doesn't report about its board, as the operator gives it: kept from the
/// profile the device type has when left out (`None`), replaced when given (an empty list
/// takes the groups away).
#[derive(Debug, Clone, Default, PartialEq, Eq, async_graphql::InputObject)]
pub struct BoardProfileInput {
    pub device: u32,
    /// the PoE out groups with their current limits
    pub poe_groups: Option<Vec<PoeGroupInput>>,
    /// the integrated antenna's gain in dBi of a point-to-point board
    pub antenna_gain: Option<u32>,
    /// the board's `wifi` radios also run with `wireless`
    pub runs_wireless: Option<bool>,
    /// what a switch chip the code has no name for offloads (`bridge-offload`,
    /// `vlan-filtering-offload`, `igmp-snooping-offload`, `l3-offload`,
    /// `vlans-in-switch-table`); names the code doesn't know are left out
    pub chip_features: Option<Vec<String>>,
}

/// Ports sharing one PoE current limit (`hw_facts::profile::PoeGroupRun`).
#[derive(Debug, Clone, PartialEq, Eq, async_graphql::InputObject)]
pub struct PoeGroupInput {
    /// `5` or `2-5`: the `ether` numbers
    pub ports: String,
    /// in mA
    pub low: u32,
    /// in mA above 30 V, none where the board feeds none at it
    pub high: Option<u32>,
}

/// What the device type's interface templates (name and type, as NetBox gives them) say against
/// the ethernet ports a profile describes (their factory names): a port without a template can't
/// be cabled or addressed in NetBox, a template without a port is one the board doesn't have. The
/// radios, bridges and other virtual interfaces among the templates don't count.
fn template_notes(ports: &[String], templates: &[(String, String)]) -> Vec<String> {
    const MAX: usize = 8;
    let short = |names: Vec<&str>| {
        let more = names.len().saturating_sub(MAX);
        let mut text = names.into_iter().take(MAX).collect::<Vec<_>>().join(", ");
        if more > 0 {
            text.push_str(&format!(" und {more} weitere"));
        }
        text
    };
    let wired: Vec<&(String, String)> = templates
        .iter()
        .filter(|(name, kind)| {
            !(kind == "virtual"
                || kind == "bridge"
                || kind == "lag"
                || kind.starts_with("ieee802.11")
                || kind.starts_with("other-wireless")
                || name.starts_with("wlan")
                || name.starts_with("wifi"))
        })
        .collect();
    if templates.is_empty() {
        return vec![
            "Interface Templates: der Device Type hat keine, Kabel und Adressen lassen sich an seinen Geräten nicht dokumentieren"
                .to_owned(),
        ];
    }
    let mut notes = Vec::new();
    let without_template: Vec<&str> = ports
        .iter()
        .map(String::as_str)
        .filter(|port| !wired.iter().any(|(name, _)| name == port))
        .collect();
    if !without_template.is_empty() {
        notes.push(format!(
            "Interface Templates: fehlen für die Ports {}",
            short(without_template)
        ));
    }
    let without_port: Vec<&str> = wired
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| !ports.iter().any(|port| port == name))
        .collect();
    if !without_port.is_empty() {
        notes.push(format!(
            "Interface Templates: ohne Port am Gerät {}",
            short(without_port)
        ));
    }
    notes
}

/// The interface templates of device type `id`: name and type.
async fn read_templates(id: u32) -> Result<Vec<(String, String)>, crate::netbox::NetboxError> {
    let answer = crate::netbox::rest::NetboxRest::reader()?
        .find(
            "dcim/interface-templates/",
            &[("devicetype_id", &id.to_string()), ("limit", "1000")],
        )
        .await?;
    Ok(answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|template| {
            Some((
                template["name"].as_str()?.to_owned(),
                template["type"]["value"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            ))
        })
        .collect())
}

/// The notes of `capture` that the profile, with what the operator gave and what the device
/// type had, answers already.
fn answered(note: &str, profile: &BoardProfile) -> bool {
    let described = || {
        profile
            .chips
            .iter()
            .filter(|chip| chip.family == "other")
            .all(|chip| !chip.features.is_empty())
    };
    (note.starts_with("PoE-Grenzen") && !profile.poe_groups.is_empty())
        || (note.starts_with("Switch-Chip") && note.contains("unbekannt") && described())
        || (note.starts_with("Antennengewinn")
            && profile.radios.iter().any(|run| run.antenna_gain.is_some()))
}

/// What the operator gave and what the device type has already, put into the profile read.
fn merge(
    profile: &mut BoardProfile,
    before: Option<&BoardProfile>,
    input: &BoardProfileInput,
    reported: Option<&str>,
) {
    if let Some(before) = before {
        profile.routerboard_models = before.routerboard_models.clone();
        // a chip the code has no name for keeps what was said it does
        for chip in profile
            .chips
            .iter_mut()
            .filter(|chip| chip.family == "other")
        {
            if let Some(said) = before
                .chips
                .iter()
                .find(|said| said.family == "other" && said.ports == chip.ports)
            {
                chip.features = said.features.clone();
            }
        }
        profile.poe_groups = before.poe_groups.clone();
        profile.runs_wireless = before.runs_wireless;
        let gain = before.radios.iter().find_map(|run| run.antenna_gain);
        for run in profile
            .radios
            .iter_mut()
            .filter(|run| run.stack == "wireless")
        {
            run.antenna_gain = gain;
        }
    }
    // the name the device reports is one of the board's
    if let Some(reported) = reported
        && !profile.names_board(reported)
    {
        profile.routerboard_models.push(reported.to_owned());
    }
    if let Some(groups) = &input.poe_groups {
        profile.poe_groups = groups
            .iter()
            .map(|group| PoeGroupRun {
                ports: group.ports.trim().to_owned(),
                low: group.low,
                high: group.high,
            })
            .collect();
    }
    if let Some(gain) = input.antenna_gain {
        for run in profile
            .radios
            .iter_mut()
            .filter(|run| run.stack == "wireless")
        {
            run.antenna_gain = (gain > 0).then_some(gain);
        }
    }
    if let Some(runs_wireless) = input.runs_wireless {
        profile.runs_wireless = runs_wireless;
    }
    if let Some(features) = &input.chip_features {
        let known: Vec<String> = Features::NAMES
            .into_iter()
            .filter(|name| features.iter().any(|given| given == name))
            .map(str::to_owned)
            .collect();
        for chip in profile
            .chips
            .iter_mut()
            .filter(|chip| chip.family == "other")
        {
            chip.features = known.clone();
        }
    }
}

pub async fn plan(device: &DeviceAccess, input: &BoardProfileInput) -> Result<NetboxPlan, Error> {
    let device_type_id = device
        .device_type_id()
        .ok_or_else(|| Error::NoDeviceTypeId(device.name().into()))?;
    let read = timeout(TIMEOUT, read(device))
        .await
        .map_err(|_| Error::BoardRead("no answer".into()))??;
    let mut captured = hw_facts::capture(&read.ports, &read.switches, &read.radios)
        .map_err(|error| Error::BoardRead(error.to_string().into()))?;
    // the ports are worth having without the chip
    if let Some(problem) = read.switch_problem {
        captured
            .unresolved
            .push(format!("Switch-Chip nicht lesbar: {problem}"));
    }
    merge(
        &mut captured.profile,
        device.hw_profile().ok().flatten().as_ref(),
        input,
        read.model.as_deref(),
    );
    let profile = &captured.profile;
    captured.unresolved.retain(|note| !answered(note, profile));
    // the templates NetBox has for the type, against the ports the profile gives
    let ports: Vec<String> = captured
        .profile
        .ethernet_ports()
        .iter()
        .map(|port| port.default_name.to_string())
        .collect();
    match read_templates(device_type_id).await {
        Ok(templates) => captured
            .unresolved
            .extend(template_notes(&ports, &templates)),
        Err(error) => captured
            .unresolved
            .push(format!("Interface Templates nicht lesbar: {error}")),
    }
    let value = serde_json::to_value(&captured.profile)
        .map_err(|error| Error::Preview(error.to_string().into()))?;
    // what was typed has to be a profile this version reads
    BoardProfile::from_json(&value).map_err(|error| Error::BoardRead(error.to_string().into()))?;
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

/// What `device` reports of its board.
struct Read {
    ports: Vec<ReadPort>,
    switches: Vec<ReadSwitch>,
    /// why the switches couldn't be read, the ports are worth having without
    switch_problem: Option<String>,
    radios: ReadRadios,
    /// the model `/system/routerboard` reports
    model: Option<String>,
}

/// The ethernet ports and switches `device` reports.
async fn read(device: &DeviceAccess) -> Result<Read, Error> {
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
        radios.wireless = collect_if_present::<InterfaceWireless>(client)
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
        radios.w60g = collect_if_present::<InterfaceW60G>(client).await?.len();
    }
    if has("wifi-qcom") || has("wifi-qcom-ac") {
        radios.wifi = collect_if_present::<InterfaceWifiRadioState>(client)
            .await?
            .len();
    }
    // a CHR has none
    let model = SystemRouterboardState::fetch(client)
        .await?
        .map(|board| board.model.to_string());
    Ok(Read {
        ports,
        switches,
        switch_problem: problem,
        radios,
        model,
    })
}

#[cfg(test)]
mod test;
