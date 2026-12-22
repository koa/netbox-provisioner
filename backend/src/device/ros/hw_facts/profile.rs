//! Scope: The board profile NetBox holds at a device type (custom field `hw_profile`): parsing and
//! checking it, and what the generator takes from it. `docs/concepts/board-profiles.md`.
//!
//! What a profile says is what `hw_facts` knows of a board by its model, so a device type with a
//! profile needs no entry there. It is written by the provisioner, not by hand.
use super::{
    ChipPorts, Features, PoeGroup, PoeOut, Ports, RadioPackage, SwitchChip, SwitchChips,
    build_runs, w60g_port, wireless_bridge_port,
};
use mikrotik_model::{
    hwconfig::{EthernetNamePattern, generate_wlan},
    model::{
        EthernetSpeed, InterfaceEthernetByDefaultName, InterfaceW60GByName,
        InterfaceWirelessByDefaultName,
    },
    value::{ParseRosValueResult, RosValue},
};
use serde::{Deserialize, Serialize};

/// The newest `schema` this version reads. A profile of a newer one is refused: it may say
/// things this version would misread.
pub const SCHEMA: u32 = 1;

/// What the provisioner knows of a board from NetBox. Fields and values this version doesn't
/// know are ignored (a later one may add them); a missing one means "not there".
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct BoardProfile {
    pub schema: u32,
    /// the names `/system/routerboard` reports for this board (`RB941-2nD`, `941-2nD`); case,
    /// spaces and a leading `RB` don't count. Empty: the board is the device type's `model`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routerboard_models: Vec<String>,
    #[serde(default)]
    pub ethernet: Vec<EthernetRun>,
    #[serde(default)]
    pub chips: Vec<ChipRun>,
    /// the package of the board's radios: `wireless`, `wifi-qcom` or `wifi-qcom-ac`; absent: the
    /// board has none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radio_package: Option<String>,
    /// the board's `wifi` radios also run with `wireless` (a wAP ac)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs_wireless: bool,
    /// the radios of `/interface/wireless` and `/interface/w60g` the table builds
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radios: Vec<RadioRun>,
    /// the PoE out groups with the current limits of the product page
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poe_groups: Vec<PoeGroupRun>,
}

/// A run of radios of one old stack: `wireless` (`wlan<N>`) or `w60g` (`wlan60-<N>`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct RadioRun {
    /// `wireless` or `w60g`
    pub stack: String,
    pub count: usize,
    /// of a `wireless` radio, as `/interface/wireless` reports it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l2mtu: Option<u16>,
    /// a `wireless` radio of a point-to-point bridge board with its integrated antenna's gain in
    /// dBi (`hw_facts::wireless_bridge_port`); absent: a plain radio
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antenna_gain: Option<u32>,
}

/// Ports whose PoE out shares one current limit, in mA (`hw_facts::PoeGroup`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct PoeGroupRun {
    /// `5` or `2-5`: the `ether` numbers
    pub ports: String,
    pub low: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<u32>,
}

/// A run of alike ethernet ports, as in `hw_facts` (`Ports`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct EthernetRun {
    /// `ether`, `combo`, `sfp`, `sfp-sfpplus`, `sfpplus`, `sfp28`, `qsfp-plus`: how RouterOS
    /// names the ports (`default-name` without the number)
    pub name: String,
    pub count: usize,
    pub l2mtu: u16,
    /// as `/interface/ethernet/print` reports `advertise` (`10M-baseT-half`, …)
    pub advertise: Vec<String>,
    /// `power-cycle` or `power-control` where the ports give PoE out; absent: none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poe_out: Option<String>,
}

/// The ports of a board on one switch chip.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ChipRun {
    /// `prestera`, `marvell88e6`, `mediatek`, `crs1xx`, `qca8337`, `atheros8227`, `ipq-ppe`, or
    /// `other` for one the code has no name for (then `features` says what it does)
    pub family: String,
    /// `all` (every port that isn't a radio), `ether1-5`, or `ether1-5+sfp1`
    pub ports: String,
    /// of a chip of the family `other`: what it offloads (`bridge-offload`,
    /// `vlan-filtering-offload`, `igmp-snooping-offload`, `l3-offload`, `vlans-in-switch-table`);
    /// none named is none offloaded. Ignored for a family the code knows
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    #[error("the profile is not valid JSON of a profile: {0}")]
    Json(String),
    #[error("the profile has schema {found}, this version reads up to {SCHEMA}")]
    NewerSchema { found: u32 },
    #[error("the profile describes no ethernet port")]
    NoPorts,
    #[error("ethernet ports `{name}`: {problem}")]
    Ethernet { name: String, problem: String },
    #[error("switch chip `{family}`: {problem}")]
    Chip { family: String, problem: String },
    #[error("routerboard_models: {0}")]
    Models(String),
    #[error("radios: {0}")]
    Radios(String),
    #[error("PoE group `{ports}`: {problem}")]
    PoeGroup { ports: String, problem: String },
}

impl BoardProfile {
    /// The profile NetBox holds, checked: a profile that isn't valid isn't used at all.
    pub fn from_json(value: &serde_json::Value) -> Result<Self, ProfileError> {
        let profile: Self = serde_json::from_value(value.clone())
            .map_err(|error| ProfileError::Json(error.to_string()))?;
        profile.check()?;
        Ok(profile)
    }

    fn check(&self) -> Result<(), ProfileError> {
        if self.schema > SCHEMA {
            return Err(ProfileError::NewerSchema { found: self.schema });
        }
        if self.ethernet.is_empty() {
            return Err(ProfileError::NoPorts);
        }
        for run in &self.ethernet {
            run.check()?;
        }
        for chip in &self.chips {
            chip.parse()?;
        }
        if self
            .routerboard_models
            .iter()
            .any(|name| name.trim().is_empty())
        {
            return Err(ProfileError::Models("a name is empty".to_owned()));
        }
        if let Some(name) = &self.radio_package
            && package_named(name).is_none()
        {
            return Err(ProfileError::Radios(format!("unknown package `{name}`")));
        }
        for run in &self.radios {
            run.check()?;
        }
        for group in &self.poe_groups {
            group.parse()?;
        }
        Ok(())
    }

    /// The ethernet ports RouterOS reports for the board.
    pub fn ethernet_ports(&self) -> Box<[InterfaceEthernetByDefaultName]> {
        // the speeds live as long as the runs borrowing them
        let speeds: Vec<Vec<EthernetSpeed>> = self
            .ethernet
            .iter()
            .map(|run| run.speeds().unwrap_or_default())
            .collect();
        let runs: Vec<Ports> = self
            .ethernet
            .iter()
            .zip(&speeds)
            .filter_map(|(run, speeds)| run.ports(speeds))
            .collect();
        build_runs(&runs)
    }

    /// Whether `reported`, the model `/system/routerboard` answers with, is one of the board's
    /// names.
    pub fn names_board(&self, reported: &str) -> bool {
        let reported = super::plain_board_name(reported);
        self.routerboard_models
            .iter()
            .any(|name| super::plain_board_name(name) == reported)
    }

    /// The package of the board's radios, none for a board without.
    pub fn radio_package(&self) -> Option<RadioPackage> {
        self.radio_package.as_deref().and_then(package_named)
    }

    /// The `/interface/wireless` radios of the board.
    pub fn wireless_ports(&self) -> Box<[InterfaceWirelessByDefaultName]> {
        let mut index = 0;
        let mut ports = Vec::new();
        for run in self.radios.iter().filter(|run| run.stack == "wireless") {
            for _ in 0..run.count {
                index += 1;
                ports.push(match run.antenna_gain {
                    Some(gain) => wireless_bridge_port(index, gain),
                    None => generate_wlan(run.l2mtu.unwrap_or(1600))(index),
                });
            }
        }
        ports.into()
    }

    /// The `/interface/w60g` radios of the board.
    pub fn w60g_ports(&self) -> Box<[InterfaceW60GByName]> {
        let count: usize = self
            .radios
            .iter()
            .filter(|run| run.stack == "w60g")
            .map(|run| run.count)
            .sum();
        (1..=count).map(w60g_port).collect()
    }

    /// The PoE out groups of the board.
    pub fn poe_groups(&self) -> Vec<PoeGroup> {
        self.poe_groups
            .iter()
            .filter_map(|group| group.parse().ok())
            .collect()
    }

    /// The board's switch chips and their ports.
    pub fn switch_chips(&self) -> SwitchChips {
        SwitchChips::from_runs(
            self.chips
                .iter()
                .filter_map(|chip| chip.parse().ok())
                .collect(),
        )
    }
}

impl EthernetRun {
    fn check(&self) -> Result<(), ProfileError> {
        let problem = |problem: &str| ProfileError::Ethernet {
            name: self.name.clone(),
            problem: problem.to_owned(),
        };
        self.pattern().ok_or_else(|| problem("unknown name"))?;
        if !(1..=128).contains(&self.count) {
            return Err(problem("count is not between 1 and 128"));
        }
        if !(576..=16_000).contains(&self.l2mtu) {
            return Err(problem("l2mtu is not between 576 and 16000"));
        }
        if self.advertise.is_empty() {
            return Err(problem("no speed advertised"));
        }
        self.speeds()?;
        self.poe_out()?;
        Ok(())
    }

    fn pattern(&self) -> Option<EthernetNamePattern> {
        use EthernetNamePattern::*;
        Some(match self.name.as_str() {
            "ether" => Ether,
            "combo" => Combo,
            "sfp" => Sfp,
            "sfp-sfpplus" => SfpSfpPlus,
            "sfpplus" => SfpPlus,
            "sfp28" => Sfp28,
            "qsfp-plus" => QsfpPlus,
            _ => return None,
        })
    }

    fn speeds(&self) -> Result<Vec<EthernetSpeed>, ProfileError> {
        self.advertise
            .iter()
            .map(|speed| match EthernetSpeed::parse_ros(speed.as_bytes()) {
                ParseRosValueResult::Value(speed) => Ok(speed),
                _ => Err(ProfileError::Ethernet {
                    name: self.name.clone(),
                    problem: format!("unknown speed `{speed}`"),
                }),
            })
            .collect()
    }

    fn poe_out(&self) -> Result<PoeOut, ProfileError> {
        match self.poe_out.as_deref() {
            None => Ok(PoeOut::No),
            Some("power-cycle") => Ok(PoeOut::PowerCycle),
            Some("power-control") => Ok(PoeOut::PowerControl),
            Some(other) => Err(ProfileError::Ethernet {
                name: self.name.clone(),
                problem: format!("unknown poe_out `{other}`"),
            }),
        }
    }

    fn ports<'a>(&self, speeds: &'a [EthernetSpeed]) -> Option<Ports<'a>> {
        Some(Ports {
            name: self.pattern()?,
            speeds,
            l2mtu: self.l2mtu,
            poe_out: self.poe_out().ok()?,
            count: self.count,
        })
    }
}

impl ChipRun {
    fn parse(&self) -> Result<(SwitchChip, ChipPorts), ProfileError> {
        let problem = |problem: String| ProfileError::Chip {
            family: self.family.clone(),
            problem,
        };
        let chip = match self.family.as_str() {
            "prestera" => SwitchChip::Prestera,
            "marvell88e6" => SwitchChip::Marvell88E6,
            "mediatek" => SwitchChip::MediaTek,
            "crs1xx" => SwitchChip::Crs1xx,
            "qca8337" => SwitchChip::Qca8337,
            "atheros8227" => SwitchChip::Atheros8227,
            "ipq-ppe" => SwitchChip::IpqPpe,
            "other" => SwitchChip::Described(Features::from_names(&self.features)),
            _ => return Err(problem("unknown family".to_owned())),
        };
        let ports = match self.ports.as_str() {
            "all" => ChipPorts::All,
            text => {
                let (ether, with_sfp1) = match text.strip_suffix("+sfp1") {
                    Some(ether) => (ether, true),
                    None => (text, false),
                };
                let range = ether
                    .strip_prefix("ether")
                    .and_then(|numbers| numbers.split_once('-'))
                    .and_then(|(first, last)| Some(first.parse().ok()?..=last.parse().ok()?))
                    .filter(|range: &std::ops::RangeInclusive<u16>| range.start() <= range.end())
                    .ok_or_else(|| problem(format!("ports `{text}` not understood")))?;
                if with_sfp1 {
                    ChipPorts::EtherAndSfp1(range)
                } else {
                    ChipPorts::Ether(range)
                }
            }
        };
        Ok((chip, ports))
    }
}

fn package_named(name: &str) -> Option<RadioPackage> {
    Some(match name {
        "wireless" => RadioPackage::Wireless,
        "wifi-qcom" => RadioPackage::WifiQcom,
        "wifi-qcom-ac" => RadioPackage::WifiQcomAc,
        _ => return None,
    })
}

impl RadioRun {
    fn check(&self) -> Result<(), ProfileError> {
        let problem = |problem: &str| ProfileError::Radios(format!("{}: {problem}", self.stack));
        if !matches!(self.stack.as_str(), "wireless" | "w60g") {
            return Err(problem("unknown stack"));
        }
        if !(1..=8).contains(&self.count) {
            return Err(problem("count is not between 1 and 8"));
        }
        if self.stack == "wireless" && self.l2mtu.is_none() && self.antenna_gain.is_none() {
            return Err(problem("a radio needs its l2mtu"));
        }
        if self.l2mtu.is_some_and(|mtu| !(576..=16_000).contains(&mtu)) {
            return Err(problem("l2mtu is not between 576 and 16000"));
        }
        Ok(())
    }
}

impl PoeGroupRun {
    fn parse(&self) -> Result<PoeGroup, ProfileError> {
        let problem = |problem: &str| ProfileError::PoeGroup {
            ports: self.ports.clone(),
            problem: problem.to_owned(),
        };
        let (first, last) = match self.ports.split_once('-') {
            Some((first, last)) => (first.parse().ok(), last.parse().ok()),
            None => (self.ports.parse().ok(), self.ports.parse().ok()),
        };
        let (Some(first), Some(last)) = (first, last) else {
            return Err(problem("ports are not `5` or `2-5`"));
        };
        if first == 0 || first > last {
            return Err(problem("ports are not in order"));
        }
        if self.low == 0 {
            return Err(problem("no current limit"));
        }
        Ok(PoeGroup {
            ports: first..=last,
            low: self.low,
            high: self.high,
        })
    }
}
