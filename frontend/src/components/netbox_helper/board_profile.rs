//! Scope: The form of „Board erfassen“ for what the device doesn't report; nothing else.
//!
//! The PoE groups with their current limits (the product page has them), the gain of a
//! point-to-point board's integrated antenna, and whether the board's `wifi` radios also run
//! with `wireless`. Left alone, each keeps what the device type's profile has; the plan is
//! made again when a field is left or confirmed with Enter, not on each key.
use super::{NetboxHelper, NetboxHelperMsg, choice::BoardProfileEntries, t};
use patternfly_yew::prelude::{Button, ButtonVariant, Form, FormGroup, Icon, Switch, TextInput};
use yew::{Context, Html, html};

pub enum BoardProfileMsg {
    /// the ports of group `n` typed
    Ports(usize, String),
    /// the limit of group `n` typed, mA
    Low(usize, String),
    /// the limit above 30 V of group `n` typed, mA
    High(usize, String),
    /// another group
    Add,
    /// group `n` out
    Remove(usize),
    /// the antenna gain typed, dBi
    Gain(String),
    RunsWireless(bool),
    /// feature `n` of an unknown chip on or off
    ChipFeature(usize, bool),
    /// the fields left or confirmed: planned
    Commit,
}

/// One PoE group as typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GroupRow {
    ports: String,
    low: String,
    high: String,
}

/// What „Board erfassen“ is given: the groups (once touched), the gain and the switch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardProfileChoice {
    groups: Vec<GroupRow>,
    /// a group was added, changed or removed: the list replaces the profile's
    groups_touched: bool,
    gain: String,
    runs_wireless: bool,
    runs_touched: bool,
    /// which of [`CHIP_FEATURES`] the operator named, once one was touched
    chip_features: [bool; CHIP_FEATURES.len()],
    chip_touched: bool,
    /// what was planned
    pub(super) planned: BoardProfileEntries,
}

/// What an unknown chip may do: the name in the profile and the words for it.
const CHIP_FEATURES: [(&str, &str); 5] = [
    ("bridge-offload", t::BOARD_PROFILE_CHIP_BRIDGE),
    ("vlan-filtering-offload", t::BOARD_PROFILE_CHIP_VLAN),
    ("igmp-snooping-offload", t::BOARD_PROFILE_CHIP_IGMP),
    ("l3-offload", t::BOARD_PROFILE_CHIP_L3),
    ("vlans-in-switch-table", t::BOARD_PROFILE_CHIP_TABLE),
];

impl BoardProfileChoice {
    /// The entries as typed: the rows with ports and a limit, the gain if a number.
    fn entries(&self) -> BoardProfileEntries {
        BoardProfileEntries {
            poe_groups: self.groups_touched.then(|| {
                self.groups
                    .iter()
                    .filter_map(|row| {
                        let ports = row.ports.trim();
                        let low = row.low.trim().parse().ok()?;
                        (!ports.is_empty())
                            .then(|| (ports.to_string(), low, row.high.trim().parse().ok()))
                    })
                    .collect()
            }),
            antenna_gain: self.gain.trim().parse().ok(),
            runs_wireless: self.runs_touched.then_some(self.runs_wireless),
            chip_features: self.chip_touched.then(|| {
                CHIP_FEATURES
                    .iter()
                    .zip(self.chip_features)
                    .filter(|(_, on)| *on)
                    .map(|((name, _), _)| (*name).to_owned())
                    .collect()
            }),
        }
    }
}

impl NetboxHelper {
    pub(super) fn update_board_profile(
        &mut self,
        ctx: &Context<Self>,
        msg: BoardProfileMsg,
    ) -> bool {
        let choice = &mut self.board_profile;
        match msg {
            BoardProfileMsg::Ports(row, text) => {
                if let Some(row) = choice.groups.get_mut(row) {
                    row.ports = text;
                    choice.groups_touched = true;
                }
                return false;
            }
            BoardProfileMsg::Low(row, text) => {
                if let Some(row) = choice.groups.get_mut(row) {
                    row.low = text;
                    choice.groups_touched = true;
                }
                return false;
            }
            BoardProfileMsg::High(row, text) => {
                if let Some(row) = choice.groups.get_mut(row) {
                    row.high = text;
                    choice.groups_touched = true;
                }
                return false;
            }
            BoardProfileMsg::Add => {
                choice.groups.push(GroupRow::default());
                choice.groups_touched = true;
            }
            BoardProfileMsg::Remove(row) => {
                if row < choice.groups.len() {
                    choice.groups.remove(row);
                    choice.groups_touched = true;
                    self.plan_board_profile(ctx);
                }
            }
            BoardProfileMsg::Gain(text) => {
                choice.gain = text;
                return false;
            }
            BoardProfileMsg::RunsWireless(on) => {
                choice.runs_wireless = on;
                choice.runs_touched = true;
                self.plan_board_profile(ctx);
            }
            BoardProfileMsg::ChipFeature(index, on) => {
                if let Some(feature) = choice.chip_features.get_mut(index) {
                    *feature = on;
                    choice.chip_touched = true;
                    self.plan_board_profile(ctx);
                }
            }
            BoardProfileMsg::Commit => self.plan_board_profile(ctx),
        }
        true
    }
    fn plan_board_profile(&mut self, ctx: &Context<Self>) {
        let entries = self.board_profile.entries();
        if entries == self.board_profile.planned {
            return;
        }
        self.board_profile.planned = entries;
        self.choose(ctx);
    }
    pub(super) fn board_profile_form(&self, ctx: &Context<Self>) -> Html {
        let choice = &self.board_profile;
        let commit = || {
            ctx.link()
                .callback(|_: yew::FocusEvent| BoardProfileMsg::Commit)
        };
        let enter = || {
            ctx.link().batch_callback(|event: yew::KeyboardEvent| {
                (event.key() == "Enter").then(|| {
                    event.prevent_default();
                    NetboxHelperMsg::from(BoardProfileMsg::Commit)
                })
            })
        };
        let row = |(index, row): (usize, &GroupRow)| {
            html! {
                <div class="board-profile-group">
                    <FormGroup label={t::BOARD_PROFILE_POE_PORTS}>
                        <TextInput
                            value={row.ports.clone()}
                            placeholder="2-5"
                            onchange={ctx.link().callback(move |text| BoardProfileMsg::Ports(index, text))}
                            onblur={commit()}
                            onkeydown={enter()}
                        />
                    </FormGroup>
                    <FormGroup label={t::BOARD_PROFILE_POE_LOW}>
                        <TextInput
                            value={row.low.clone()}
                            placeholder="2000"
                            onchange={ctx.link().callback(move |text| BoardProfileMsg::Low(index, text))}
                            onblur={commit()}
                            onkeydown={enter()}
                        />
                    </FormGroup>
                    <FormGroup label={t::BOARD_PROFILE_POE_HIGH}>
                        <TextInput
                            value={row.high.clone()}
                            onchange={ctx.link().callback(move |text| BoardProfileMsg::High(index, text))}
                            onblur={commit()}
                            onkeydown={enter()}
                        />
                    </FormGroup>
                    <Button
                        variant={ButtonVariant::Link}
                        icon={Icon::Times}
                        label={t::BOARD_PROFILE_POE_REMOVE}
                        onclick={ctx.link().callback(move |_| BoardProfileMsg::Remove(index))}
                    />
                </div>
            }
        };
        html! {
            <Form>
                <p>{t::BOARD_PROFILE_MANUAL}</p>
                { for choice.groups.iter().enumerate().map(row) }
                <Button
                    variant={ButtonVariant::Secondary}
                    icon={Icon::PlusCircle}
                    label={t::BOARD_PROFILE_POE_ADD}
                    onclick={ctx.link().callback(|_| BoardProfileMsg::Add)}
                />
                <FormGroup label={t::BOARD_PROFILE_GAIN}>
                    <TextInput
                        value={choice.gain.clone()}
                        onchange={ctx.link().callback(BoardProfileMsg::Gain)}
                        onblur={commit()}
                        onkeydown={enter()}
                    />
                </FormGroup>
                <Switch
                    label={t::BOARD_PROFILE_RUNS_WIRELESS}
                    checked={choice.runs_wireless}
                    onchange={ctx.link().callback(BoardProfileMsg::RunsWireless)}
                />
                <p>{t::BOARD_PROFILE_CHIP}</p>
                { for CHIP_FEATURES.iter().enumerate().map(|(index, (_, label))| html! {
                    <Switch
                        label={*label}
                        checked={choice.chip_features[index]}
                        onchange={ctx.link().callback(move |on| BoardProfileMsg::ChipFeature(index, on))}
                    />
                }) }
            </Form>
        }
    }
}
