//! Scope: Building a board profile from what a device reports; not reading the device (the helper
//! „Board erfassen“, `helper::board_profile`) and not what a profile means (`profile`).
//!
//! What can be read is taken as it is; what can't (a switch chip this version doesn't know, a port
//! named in a way no run of ports describes) is left out and named in [`Captured::unresolved`],
//! for the operator to add by hand. The profile built is checked against what was read: the ports
//! it generates must be the ports the device has, in their order.
use super::profile::{BoardProfile, ChipRun, EthernetRun};

/// An ethernet port as `/interface/ethernet/print` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPort {
    /// `default-name`
    pub default_name: String,
    pub l2mtu: Option<u16>,
    /// the speeds in `advertise`, as RouterOS writes them
    pub advertise: Vec<String>,
    /// `poe-out` is reported at all (the port can give PoE), and `poe-voltage` is as well
    pub poe_out: Option<PoeKind>,
    /// the name of the switch the port is on (`switch`)
    pub switch: Option<String>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PoeKind {
    /// the power cycling of a hung PD only
    PowerCycle,
    /// with the voltage selection too
    PowerControl,
}

/// A switch chip as `/interface/ethernet/switch/print` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadSwitch {
    pub name: String,
    /// `QCA-8337`, `Atheros-8327`, `MT7621`, …
    pub kind: String,
}

/// A profile and what couldn't be read into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    pub profile: BoardProfile,
    /// what the operator adds by hand, one line each
    pub unresolved: Vec<String>,
}

/// Why nothing could be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    #[error("the device reports no ethernet port")]
    NoPorts,
    #[error("port {0} reports no l2mtu or no speed")]
    Incomplete(String),
    #[error("the ports can't be described as runs of alike ports: {0}")]
    NotDescribable(String),
}

/// The profile of a device that reports `ports` and `switches`.
pub fn capture(ports: &[ReadPort], switches: &[ReadSwitch]) -> Result<Captured, CaptureError> {
    if ports.is_empty() {
        return Err(CaptureError::NoPorts);
    }
    let mut ethernet: Vec<EthernetRun> = Vec::new();
    for port in ports {
        let (Some(l2mtu), false) = (port.l2mtu, port.advertise.is_empty()) else {
            return Err(CaptureError::Incomplete(port.default_name.clone()));
        };
        let Some((name, _)) = split_name(&port.default_name) else {
            return Err(CaptureError::NotDescribable(port.default_name.clone()));
        };
        let poe_out = port.poe_out.map(|kind| match kind {
            PoeKind::PowerCycle => "power-cycle".to_owned(),
            PoeKind::PowerControl => "power-control".to_owned(),
        });
        match ethernet.last_mut() {
            Some(last)
                if last.name == name
                    && last.l2mtu == l2mtu
                    && last.advertise == port.advertise
                    && last.poe_out == poe_out =>
            {
                last.count += 1
            }
            _ => ethernet.push(EthernetRun {
                name: name.to_owned(),
                count: 1,
                l2mtu,
                advertise: port.advertise.clone(),
                poe_out,
            }),
        }
    }
    let mut unresolved = Vec::new();
    let chips = switches
        .iter()
        .filter_map(|switch| match chip(switch, ports) {
            Ok(chip) => Some(chip),
            Err(problem) => {
                unresolved.push(problem);
                None
            }
        })
        .collect();
    let profile = BoardProfile {
        schema: super::profile::SCHEMA,
        ethernet,
        chips,
    };
    // what the profile generates is what the device has
    let generated: Vec<String> = profile
        .ethernet_ports()
        .iter()
        .map(|port| port.default_name.to_string())
        .collect();
    let read: Vec<&str> = ports.iter().map(|port| &*port.default_name).collect();
    if generated != read {
        return Err(CaptureError::NotDescribable(format!(
            "it would give {generated:?}, the device has {read:?}"
        )));
    }
    Ok(Captured {
        profile,
        unresolved,
    })
}

/// The pattern of a RouterOS port name and its number: `ether5` is (`ether`, 5).
fn split_name(name: &str) -> Option<(&'static str, usize)> {
    // `qsfpplus1-2` is the second lane of the first cage: numbered through, four to a cage
    if let Some((cage, lane)) = name
        .strip_prefix("qsfpplus")
        .and_then(|numbers| numbers.split_once('-'))
        && let (Ok(cage), Ok(lane)) = (cage.parse::<usize>(), lane.parse::<usize>())
        && cage >= 1
        && (1..=4).contains(&lane)
    {
        return Some(("qsfp-plus", (cage - 1) * 4 + lane));
    }
    // the longer prefixes first: `sfp-sfpplus1` starts with `sfp`
    for pattern in ["sfp-sfpplus", "sfpplus", "sfp28-", "combo", "ether", "sfp"] {
        if let Some(number) = name.strip_prefix(pattern)
            && let Ok(number) = number.parse()
        {
            return Some((pattern.trim_end_matches('-'), number));
        }
    }
    None
}

/// The chip of `switch` with its ports, or what is left to the operator.
fn chip(switch: &ReadSwitch, ports: &[ReadPort]) -> Result<ChipRun, String> {
    let family = family(&switch.kind).ok_or_else(|| {
        format!(
            "Switch-Chip `{}` ({}) ist dem Provisioner unbekannt",
            switch.kind, switch.name
        )
    })?;
    let on: Vec<&ReadPort> = ports
        .iter()
        .filter(|port| port.switch.as_deref() == Some(&*switch.name))
        .collect();
    let spec = if on.len() == ports.len() {
        "all".to_owned()
    } else {
        ports_of(&on).ok_or_else(|| {
            format!(
                "die Ports von {} ({}) lassen sich nicht als Bereich beschreiben",
                switch.name, switch.kind
            )
        })?
    };
    Ok(ChipRun {
        family: family.to_owned(),
        ports: spec,
    })
}

/// `ether1-5`, or `ether1-5+sfp1`, for ports that are those.
fn ports_of(ports: &[&ReadPort]) -> Option<String> {
    let mut ether = Vec::new();
    let mut sfp1 = false;
    for port in ports {
        match split_name(&port.default_name)? {
            ("ether", number) => ether.push(number),
            ("sfp", 1) => sfp1 = true,
            _ => return None,
        }
    }
    let (first, last) = (*ether.first()?, *ether.last()?);
    ether
        .windows(2)
        .all(|pair| pair[1] == pair[0] + 1)
        .then(|| format!("ether{first}-{last}{}", if sfp1 { "+sfp1" } else { "" }))
}

/// The family of a chip by the type RouterOS reports, as `hw_facts::SwitchChip` has them.
fn family(kind: &str) -> Option<&'static str> {
    let kind = kind.to_ascii_uppercase();
    let has = |parts: &[&str]| parts.iter().any(|part| kind.contains(part));
    Some(if has(&["98PX1012", "IPQ", "QCA8386"]) {
        "ipq-ppe"
    } else if kind.starts_with("MARVELL-98") {
        "prestera"
    } else if has(&["88E6"]) {
        "marvell88e6"
    } else if has(&["MT7", "EN7523", "RTL83"]) {
        "mediatek"
    } else if has(&["8513", "8511", "8519"]) {
        "crs1xx"
    } else if has(&["8337", "8327", "8316"]) {
        "qca8337"
    } else if has(&["8227", "7240"]) {
        "atheros8227"
    } else {
        return None;
    })
}

#[cfg(test)]
mod test;
