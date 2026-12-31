//! Scope: Building a board profile from what a device reports; not reading the device (the helper
//! „Board erfassen“, `helper::board_profile`) and not what a profile means (`profile`).
//!
//! What can be read is taken as it is; what can't (a switch chip this version doesn't know, a port
//! named in a way no run of ports describes) is left out and named in [`Captured::unresolved`],
//! for the operator to add by hand. The profile built is checked against what was read: the ports
//! it generates must be the ports the device has, in their order.
use super::profile::{BoardProfile, ChipRun, EthernetRun, RadioRun};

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

/// A `/interface/wireless` radio as it is reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadWireless {
    /// `default-name`
    pub default_name: String,
    pub l2mtu: Option<u16>,
    pub antenna_gain: Option<u32>,
}

/// What the device reports of its radios: the packages installed, and the radios of the stacks
/// whose package is there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadRadios {
    /// the names of the packages installed (`wireless`, `wifi-qcom`, …)
    pub packages: Vec<String>,
    pub wireless: Vec<ReadWireless>,
    /// the number of `/interface/wifi` radios
    pub wifi: usize,
    /// the number of `/interface/w60g` radios
    pub w60g: usize,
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
pub fn capture(
    ports: &[ReadPort],
    switches: &[ReadSwitch],
    radios: &ReadRadios,
) -> Result<Captured, CaptureError> {
    if ports.is_empty() {
        return Err(CaptureError::NoPorts);
    }
    let ports = &in_order(ports);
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
            Ok((chip, note)) => {
                unresolved.extend(note);
                Some(chip)
            }
            Err(problem) => {
                unresolved.push(problem);
                None
            }
        })
        .collect();
    let mut profile = BoardProfile {
        schema: super::profile::SCHEMA,
        routerboard_models: Vec::new(),
        ethernet,
        chips,
        radio_package: None,
        runs_wireless: false,
        radios: Vec::new(),
        poe_groups: Vec::new(),
    };
    capture_radios(&mut profile, radios, &mut unresolved);
    if ports.iter().any(|port| port.poe_out.is_some()) {
        // the limits are on the product page, a device doesn't report them
        unresolved.push(
            "PoE-Grenzen (Strom je Gruppe von Ports, Produktseite) im Formular eintragen".into(),
        );
    }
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

/// `ports` by their numbers within each kind of name, the kinds in the order the device names
/// them first: RouterOS prints them in its own order (a D53G-5HacD2HnD gave `ether1`, `ether2`,
/// `ether5`, `ether3`, `ether4`), a profile numbers each kind through. A name that isn't a port's
/// stays where it is, refused by the runs.
fn in_order(ports: &[ReadPort]) -> Vec<ReadPort> {
    let mut kinds: Vec<&str> = Vec::new();
    let mut keyed: Vec<((usize, usize), usize, ReadPort)> = ports
        .iter()
        .enumerate()
        .map(|(index, port)| {
            let key = match split_name(&port.default_name) {
                Some((kind, number)) => {
                    let place = match kinds.iter().position(|k| *k == kind) {
                        Some(place) => place,
                        None => {
                            kinds.push(kind);
                            kinds.len() - 1
                        }
                    };
                    (place, number)
                }
                None => (usize::MAX, index),
            };
            (key, index, port.clone())
        })
        .collect();
    keyed.sort_by_key(|(key, index, _)| (*key, *index));
    keyed.into_iter().map(|(.., port)| port).collect()
}

/// The radios and their package, from what the device reports.
fn capture_radios(profile: &mut BoardProfile, read: &ReadRadios, unresolved: &mut Vec<String>) {
    let has = |name: &str| read.packages.iter().any(|package| package == name);
    let wifi_package = ["wifi-qcom-ac", "wifi-qcom"]
        .into_iter()
        .find(|package| has(package));
    if let Some(package) = wifi_package
        && read.wifi > 0
    {
        profile.radio_package = Some(package.to_owned());
    } else if has("wireless") && (!read.wireless.is_empty() || read.w60g > 0) {
        profile.radio_package = Some("wireless".to_owned());
    } else if wifi_package.is_some() {
        unresolved.push(format!(
            "Paket {} ist installiert, das Gerät meldet aber keine Funkmodule",
            wifi_package.unwrap_or_default()
        ));
    }
    if !read.wireless.is_empty() {
        let names_ok = read
            .wireless
            .iter()
            .enumerate()
            .all(|(index, radio)| radio.default_name == format!("wlan{}", index + 1));
        let mtu = read.wireless.first().and_then(|radio| radio.l2mtu);
        if names_ok && mtu.is_some() && read.wireless.iter().all(|radio| radio.l2mtu == mtu) {
            profile.radios.push(RadioRun {
                stack: "wireless".into(),
                count: read.wireless.len(),
                l2mtu: mtu,
                antenna_gain: None,
            });
        } else {
            unresolved.push(
                "Die Funkmodule (wlan) haben ungleiche Namen oder l2mtu und lassen sich nicht als Reihe beschreiben"
                    .into(),
            );
        }
        // a point-to-point board (one ethernet port beside its radio) has its antenna in the
        // board, only the operator knows the gain; an access point reports one too (a wAP ac
        // 3 dBi, lab-wap) that is no setting of the board
        let ports: usize = profile.ethernet.iter().map(|run| run.count).sum();
        if ports <= 1
            && let Some(gain) = read
                .wireless
                .iter()
                .filter_map(|radio| radio.antenna_gain)
                .find(|gain| *gain > 0)
        {
            unresolved.push(format!(
                "Antennengewinn {gain} dBi gemeldet: bei einem Richtfunk-Board mit fester Antenne im Formular eintragen"
            ));
        }
    }
    if read.w60g > 0 {
        profile.radios.push(RadioRun {
            stack: "w60g".into(),
            count: read.w60g,
            l2mtu: None,
            antenna_gain: None,
        });
    }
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

/// The chip of `switch` with its ports, and a note where it is one the code has no name for: it
/// is a chip of the family `other` then, offloading nothing until the operator names what it does.
/// Err where its ports can't be described.
fn chip(switch: &ReadSwitch, ports: &[ReadPort]) -> Result<(ChipRun, Option<String>), String> {
    let (family, note) = match family(&switch.kind) {
        Some(family) => (family, None),
        None => (
            "other",
            Some(format!(
                "Switch-Chip `{}` ({}) ist dem Provisioner unbekannt: ohne Angabe lagert er nichts auf ihn aus; was der Chip kann, wählst du im Formular",
                switch.kind, switch.name
            )),
        ),
    };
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
    Ok((
        ChipRun {
            family: family.to_owned(),
            ports: spec,
            features: Vec::new(),
        },
        note,
    ))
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
