//! Scope: The form of „Umbenennen“; nothing else.
//!
//! „Umbenennen“ (E23): the new name of the page's device, and of further devices renamed with
//! it (a swap, a chain), each chosen among every device of NetBox (`NewDeviceDevices`). A name is
//! planned when left or confirmed with Enter, not on each key; a row without a device or name
//! is left out.
use super::{Choice, NetboxHelper, NetboxHelperMsg, t};
use crate::{
    components::widgets::popup::Select,
    error::FrontendError,
    graphql::{authenticated::helper_options::NewDeviceDevices, request},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{
    Button, ButtonVariant, Form, FormGroup, Icon, Spinner, SpinnerSize, TextInput,
};
use yew::{Context, Html, html, html::Scope, platform::spawn_local};

pub enum RenameMsg {
    /// every device: id and name
    Devices(Result<Vec<Choice>, FrontendError>),
    /// the name of row `n` typed
    Name(usize, String),
    /// the names left or confirmed: planned
    Commit,
    /// the device of row `n`
    Device(usize, Choice),
    /// another device renamed with it
    Add,
    /// row `n` out
    Remove(usize),
}

/// One device renamed: its id (none before one is chosen) and its new name as typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenameRow {
    pub(super) device: Option<u32>,
    pub(super) name: String,
}

/// What „Umbenennen“ is choosing: the rows, the page's device first, and what was planned.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenameChoice {
    pub(super) rows: Vec<RenameRow>,
    pub(super) planned: Vec<(u32, String)>,
}

impl RenameChoice {
    /// The page's device `id` alone, its name to fill in.
    pub fn new(id: u32) -> Self {
        Self {
            rows: vec![RenameRow {
                device: Some(id),
                name: String::new(),
            }],
            planned: Vec::new(),
        }
    }
    /// The rows with a device and a name, as planned.
    fn complete(&self) -> Vec<(u32, String)> {
        self.rows
            .iter()
            .filter_map(|row| {
                let name = row.name.trim();
                (!name.is_empty()).then(|| Some((row.device?, name.to_string())))?
            })
            .collect()
    }
}

impl NetboxHelper {
    pub(super) fn update_rename(&mut self, ctx: &Context<Self>, msg: RenameMsg) -> bool {
        match msg {
            RenameMsg::Devices(devices) => {
                // the page's device starts with its name, to edit
                if let (Ok(devices), Some(first)) = (&devices, self.rename.rows.first_mut())
                    && first.name.is_empty()
                    && let Some(own) = devices.iter().find(|d| Some(d.id) == first.device)
                {
                    first.name = own.text.clone();
                }
                self.rename_devices = Some(devices);
            }
            RenameMsg::Name(row, name) => {
                if let Some(row) = self.rename.rows.get_mut(row) {
                    row.name = name;
                }
                return false;
            }
            RenameMsg::Commit => {
                let complete = self.rename.complete();
                if complete == self.rename.planned {
                    return false;
                }
                self.rename.planned = complete;
                self.choose(ctx);
            }
            RenameMsg::Device(row, device) => {
                if let Some(row) = self.rename.rows.get_mut(row) {
                    row.name = device.text.clone();
                    row.device = Some(device.id);
                }
            }
            RenameMsg::Add => self.rename.rows.push(RenameRow::default()),
            RenameMsg::Remove(row) => {
                // the page's device stays
                if row > 0 && row < self.rename.rows.len() {
                    self.rename.rows.remove(row);
                    self.rename.planned = self.rename.complete();
                    self.choose(ctx);
                }
            }
        }
        true
    }
    pub(super) fn rename_form(&self, ctx: &Context<Self>) -> Html {
        let devices = match &self.rename_devices {
            None => return html!(<Spinner size={SpinnerSize::Md}/>),
            Some(Err(error)) => return error.to_html(),
            Some(Ok(devices)) => devices,
        };
        let commit = || ctx.link().callback(|_: yew::FocusEvent| RenameMsg::Commit);
        let enter = || {
            ctx.link().batch_callback(|event: yew::KeyboardEvent| {
                (event.key() == "Enter").then(|| {
                    event.prevent_default();
                    NetboxHelperMsg::from(RenameMsg::Commit)
                })
            })
        };
        let row = |(index, row): (usize, &RenameRow)| {
            let own = index == 0;
            let name_of = |id: Option<u32>| {
                devices
                    .iter()
                    .find(|d| Some(d.id) == id)
                    .map(|d| d.text.clone())
            };
            let label = match (own, name_of(row.device)) {
                (true, Some(name)) => t::rename_new_name(&name),
                _ => t::RENAME_NEW_NAME.to_string(),
            };
            html! {
                <div class="rename-row">
                    if !own {
                        <FormGroup label={t::RENAME_DEVICE}>
                            <Select<Choice>
                                placeholder={t::RENAME_DEVICE_PLACEHOLDER}
                                entries={devices.clone()}
                                selected={devices.iter().find(|d| Some(d.id) == row.device).cloned()}
                                onselect={ctx.link().callback(move |device| RenameMsg::Device(index, device))}
                            />
                        </FormGroup>
                    }
                    <FormGroup {label}>
                        <TextInput
                            value={row.name.clone()}
                            onchange={ctx.link().callback(move |name| RenameMsg::Name(index, name))}
                            onblur={commit()}
                            onkeydown={enter()}
                        />
                    </FormGroup>
                    if !own {
                        <Button
                            variant={ButtonVariant::Link}
                            icon={Icon::Times}
                            label={t::RENAME_REMOVE}
                            onclick={ctx.link().callback(move |_| RenameMsg::Remove(index))}
                        />
                    }
                </div>
            }
        };
        html! {
            <Form>
                { for self.rename.rows.iter().enumerate().map(row) }
                <Button
                    variant={ButtonVariant::Secondary}
                    icon={Icon::PlusCircle}
                    label={t::RENAME_ADD}
                    onclick={ctx.link().callback(|_| RenameMsg::Add)}
                />
            </Form>
        }
    }
    /// The helper's choice: the complete rows, the page's device first.
    pub(super) fn rename_choice(&self) -> Option<Vec<(u32, String)>> {
        let planned = &self.rename.planned;
        (!planned.is_empty()).then(|| planned.clone())
    }
}

pub(super) fn fetch_rename_devices(scope: Scope<NetboxHelper>) {
    spawn_local(async move {
        let devices = request(scope.clone(), NewDeviceDevices::build(()))
            .await
            .map(|data| {
                let mut devices = data
                    .topology
                    .all_devices
                    .into_iter()
                    .map(|device| Choice {
                        id: device.id as u32,
                        text: device.name,
                    })
                    .collect::<Vec<_>>();
                devices.sort_by(|a, b| a.text.cmp(&b.text));
                devices
            });
        scope.send_message(RenameMsg::Devices(devices));
    });
}
