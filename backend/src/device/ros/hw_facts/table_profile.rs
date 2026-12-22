//! Scope: The board table of `hw_facts` as board profiles (`docs/concepts/board-profiles.md`,
//! the export of the table); nothing else.
//!
//! A profile says what the table knows of a board by its model, so each board of the table can be
//! written to its device type in NetBox and the table dropped once they all are. The profile is
//! built from the table's own functions, so it can't differ from it; the tests check that a
//! profile gives back what the table gives.
use super::{
    ChipPorts, PoeOut, SwitchChip, SwitchChips, board_runs, build_w60g_ports, build_wireless_ports,
    poe_groups,
    profile::{BoardProfile, ChipRun, EthernetRun, PoeGroupRun, RadioRun, SCHEMA},
    radio_package, runs_wireless,
};
use mikrotik_model::{hwconfig::EthernetNamePattern, value::RosValue};

/// Every model the table has the ethernet ports of; a test keeps it complete.
pub const BOARDS: &[&[u8]] = &[
    b"912UAG-2HPnD",
    b"C52iG-5HaxD2HaxD",
    b"CCR1009-7G-1C-1S+",
    b"CCR1009-8G-1S-1S+",
    b"CCR2004-1G-12S+2XS",
    b"CRS109-8G-1S-2HnD",
    b"CRS125-24G-1S",
    b"CRS226-24G-2S+",
    b"CRS309-1G-8S+",
    b"CRS318-16P-2S+",
    b"CRS326-24G-2S+",
    b"CRS354-48G-4S+2Q+",
    b"Groove A-52HPn",
    b"RB5009UPr+S+",
    b"RB750GL",
    b"RB750Gr3",
    b"RB912UAG-2HPnD",
    b"RB941-2nD",
    b"RB960PGS",
    b"RB962UiGS-5HacT2HnT",
    b"RBDynaDishG-5HacDr3",
    b"RBLHGG-60ad",
    b"RBcAP2n",
    b"RBwAPG-5HacD2HnD",
    b"RBwAPG-5HacT2HnD",
    b"RBwAPG-60ad",
    b"RBwAPG-60ad-A",
    b"SXT G-5HPacD",
    b"SXT G-5HPacD r2",
    b"cAPGi-5HaxD2HaxD",
    b"wAPG-5HaxD2HaxD",
];

/// The profile of a board of the table, none for a model it has no ports of.
pub fn table_profile(model: &[u8]) -> Option<BoardProfile> {
    let ethernet = board_runs(model)
        .iter()
        .map(|run| {
            Some(EthernetRun {
                name: pattern_name(run.name)?.to_owned(),
                count: run.count,
                l2mtu: run.l2mtu,
                advertise: run
                    .speeds
                    .iter()
                    .map(|speed| String::from_utf8_lossy(&speed.encode_ros()).into_owned())
                    .collect(),
                poe_out: match run.poe_out {
                    PoeOut::No => None,
                    PoeOut::PowerCycle => Some("power-cycle".to_owned()),
                    PoeOut::PowerControl => Some("power-control".to_owned()),
                },
            })
        })
        .collect::<Option<Vec<_>>>()?;
    if ethernet.is_empty() {
        return None;
    }
    let chips = SwitchChips::of(model)
        .0
        .iter()
        .map(|(chip, ports)| ChipRun {
            family: family_name(*chip).to_owned(),
            features: match chip {
                SwitchChip::Described(features) => {
                    features.names().into_iter().map(str::to_owned).collect()
                }
                _ => Vec::new(),
            },
            ports: match ports {
                ChipPorts::All => "all".to_owned(),
                ChipPorts::Ether(range) => format!("ether{}-{}", range.start(), range.end()),
                ChipPorts::EtherAndSfp1(range) => {
                    format!("ether{}-{}+sfp1", range.start(), range.end())
                }
            },
        })
        .collect();
    let mut radios = Vec::new();
    let wireless = build_wireless_ports(model);
    if !wireless.is_empty() {
        let gain = wireless.iter().find_map(|radio| radio.data.antenna_gain);
        radios.push(RadioRun {
            stack: "wireless".to_owned(),
            count: wireless.len(),
            l2mtu: if gain.is_some() {
                None
            } else {
                wireless.first().and_then(|radio| radio.data.l_2_mtu)
            },
            antenna_gain: gain,
        });
    }
    let w60g = build_w60g_ports(model);
    if !w60g.is_empty() {
        radios.push(RadioRun {
            stack: "w60g".to_owned(),
            count: w60g.len(),
            l2mtu: None,
            antenna_gain: None,
        });
    }
    // what RouterOS reports: the model, and without its `RB` (RouterOS 6 reports some so)
    let model_name = String::from_utf8_lossy(model).into_owned();
    let mut routerboard_models = vec![model_name.clone()];
    if let Some(short) = model_name.strip_prefix("RB") {
        routerboard_models.push(short.to_owned());
    }
    Some(BoardProfile {
        schema: SCHEMA,
        routerboard_models,
        ethernet,
        chips,
        radio_package: radio_package(model).map(|package| package.name().to_owned()),
        runs_wireless: runs_wireless(model),
        radios,
        poe_groups: poe_groups(model)
            .iter()
            .map(|group| PoeGroupRun {
                ports: if group.ports.start() == group.ports.end() {
                    group.ports.start().to_string()
                } else {
                    format!("{}-{}", group.ports.start(), group.ports.end())
                },
                low: group.low,
                high: group.high,
            })
            .collect(),
    })
}

fn pattern_name(pattern: EthernetNamePattern) -> Option<&'static str> {
    Some(match pattern {
        EthernetNamePattern::Ether => "ether",
        EthernetNamePattern::Combo => "combo",
        EthernetNamePattern::Sfp => "sfp",
        EthernetNamePattern::SfpSfpPlus => "sfp-sfpplus",
        EthernetNamePattern::SfpPlus => "sfpplus",
        EthernetNamePattern::Sfp28 => "sfp28",
        EthernetNamePattern::QsfpPlus => "qsfp-plus",
    })
}

fn family_name(chip: SwitchChip) -> &'static str {
    match chip {
        SwitchChip::Prestera => "prestera",
        SwitchChip::Marvell88E6 => "marvell88e6",
        SwitchChip::MediaTek => "mediatek",
        SwitchChip::Crs1xx => "crs1xx",
        SwitchChip::Qca8337 => "qca8337",
        SwitchChip::Atheros8227 => "atheros8227",
        SwitchChip::IpqPpe => "ipq-ppe",
        SwitchChip::Described(_) => "other",
    }
}

#[cfg(test)]
mod test;
