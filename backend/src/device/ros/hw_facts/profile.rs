//! Scope: The board profile NetBox holds at a device type (custom field `hw_profile`): parsing and
//! checking it, and what the generator takes from it. `docs/concepts/board-profiles.md`.
//!
//! What a profile says is what `hw_facts` knows of a board by its model, so a device type with a
//! profile needs no entry there. It is written by the provisioner, not by hand.
use super::{ChipPorts, PoeOut, Ports, SwitchChip, SwitchChips, build_runs};
use mikrotik_model::{
    hwconfig::EthernetNamePattern,
    model::{EthernetSpeed, InterfaceEthernetByDefaultName},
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
    #[serde(default)]
    pub ethernet: Vec<EthernetRun>,
    #[serde(default)]
    pub chips: Vec<ChipRun>,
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
    /// `prestera`, `marvell88e6`, `mediatek`, `crs1xx`, `qca8337`, `atheros8227`, `ipq-ppe`
    pub family: String,
    /// `all` (every port that isn't a radio), `ether1-5`, or `ether1-5+sfp1`
    pub ports: String,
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
