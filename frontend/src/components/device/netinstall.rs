//! Scope: The modal of „Netinstall“ at a port: its choices, the job and its capture; not the
//! row it is opened from (`interfaces`).
//!
//! A Netinstall of the device at the port's cable (`Mutation.netinstall`, `docs/netinstall.md`):
//! the channel, the packages, what the device runs after it, how it gets restarted; then the
//! job of this device with its events, and its tunnel's frames as pcap for Wireshark: what can't
//! be tried in the lab is seen there in production.
use crate::{
    components::{
        job::JobView,
        widgets::{dialog::Dialog, facts::Facts, popup::Select},
    },
    error::FrontendError,
    graphql::{
        authenticated::{
            netinstall::{
                Config, NetinstallCaptureQuery, NetinstallCaptureVariables, NetinstallInput,
                NetinstallPort, NetinstallStore, NetinstallStoreQuery, Packages, Reboot,
                StartNetinstall, StartNetinstallVariables,
            },
            types::Channel,
        },
        request,
    },
    i18n::netinstall as t,
    reading_time::{local_time, read_at},
    svg_export::trigger_download,
};
use cynic::{MutationBuilder, QueryBuilder};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, DescriptionGroup, ModalVariant,
};
use std::fmt::{self, Display};
use yew::{Callback, Component, Context, Html, Properties, html, platform::spawn_local};

#[derive(Clone, PartialEq, Properties)]
pub struct NetinstallModalProps {
    /// the device of the page, the neighbor
    pub id: u32,
    pub device: String,
    pub port: NetinstallPort,
    /// writing to devices is allowed
    pub allow_apply: bool,
    pub onclose: Callback<()>,
}

/// A choice of the form with its words.
#[derive(Clone, PartialEq)]
pub struct Choice<T> {
    value: T,
    label: &'static str,
}

impl<T> Display for Choice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label)
    }
}

fn channels() -> Vec<Choice<Channel>> {
    [
        Channel::LongTerm,
        Channel::Stable,
        Channel::Testing,
        Channel::Development,
    ]
    .into_iter()
    .map(|channel| Choice {
        label: match channel {
            Channel::LongTerm => "long-term",
            Channel::Stable => "stable",
            Channel::Testing => "testing",
            _ => "development",
        },
        value: channel,
    })
    .collect()
}

fn packages() -> Vec<Choice<Packages>> {
    vec![
        Choice {
            value: Packages::Automatic,
            label: t::PACKAGES_AUTOMATIC,
        },
        Choice {
            value: Packages::RouterosOnly,
            label: t::PACKAGES_ROUTEROS,
        },
    ]
}

fn configs(setup: bool) -> Vec<Choice<Config>> {
    let mut configs = vec![Choice {
        value: Config::Empty,
        label: t::CONFIG_EMPTY,
    }];
    if setup {
        configs.insert(
            0,
            Choice {
                value: Config::Netbox,
                label: t::CONFIG_NETBOX,
            },
        );
    }
    configs
}

fn reboots() -> Vec<Choice<Reboot>> {
    vec![
        Choice {
            value: Reboot::PowerCycle,
            label: t::REBOOT_POWER,
        },
        Choice {
            value: Reboot::Manual,
            label: t::REBOOT_MANUAL,
        },
    ]
}

pub struct NetinstallModal {
    channel: Choice<Channel>,
    packages: Choice<Packages>,
    config: Choice<Config>,
    reboot: Choice<Reboot>,
    starting: bool,
    job: Option<i32>,
    error: Option<FrontendError>,
    /// the capture was asked for and isn't there
    no_capture: bool,
    /// the files kept for a Netinstall without the internet, with when MikroTik was last asked
    /// (milliseconds since the epoch)
    store: Option<(NetinstallStore, Option<f64>)>,
}

pub enum NetinstallMsg {
    Channel(Choice<Channel>),
    Packages(Choice<Packages>),
    Config(Choice<Config>),
    Reboot(Choice<Reboot>),
    Start,
    Started(Result<i32, FrontendError>),
    Capture,
    Captured(Result<Option<String>, FrontendError>),
    Store(Result<NetinstallStore, FrontendError>),
}

impl Component for NetinstallModal {
    type Message = NetinstallMsg;
    type Properties = NetinstallModalProps;

    fn create(ctx: &Context<Self>) -> Self {
        let port = &ctx.props().port;
        fn pick<T>(choices: Vec<Choice<T>>) -> Choice<T> {
            choices.into_iter().next().expect("a choice")
        }
        let scope = ctx.link().clone();
        spawn_local(async move {
            let store = request(scope.clone(), NetinstallStoreQuery::build(()))
                .await
                .map(|data| data.netinstall_store);
            scope.send_message(NetinstallMsg::Store(store));
        });
        Self {
            channel: pick(channels()),
            packages: pick(packages()),
            config: pick(configs(port.setup)),
            reboot: if port.poe {
                pick(reboots())
            } else {
                reboots().pop().expect("manual")
            },
            starting: false,
            job: None,
            error: None,
            no_capture: false,
            store: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            NetinstallMsg::Channel(choice) => self.channel = choice,
            NetinstallMsg::Packages(choice) => self.packages = choice,
            NetinstallMsg::Config(choice) => self.config = choice,
            NetinstallMsg::Reboot(choice) => self.reboot = choice,
            NetinstallMsg::Start => {
                self.starting = true;
                self.error = None;
                let props = ctx.props();
                let variables = StartNetinstallVariables {
                    id: props.id as i32,
                    interface: props.port.interface.id,
                    input: NetinstallInput {
                        channel: self.channel.value.clone(),
                        packages: self.packages.value,
                        config: self.config.value,
                        reboot: self.reboot.value,
                    },
                };
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let started = request(scope.clone(), StartNetinstall::build(variables))
                        .await
                        .map(|data| data.netinstall.id);
                    scope.send_message(NetinstallMsg::Started(started));
                });
            }
            NetinstallMsg::Started(started) => {
                self.starting = false;
                match started {
                    Ok(job) => self.job = Some(job),
                    Err(error) => self.error = Some(error),
                }
            }
            NetinstallMsg::Capture => {
                let Some(job) = self.job else {
                    return false;
                };
                let scope = ctx.link().clone();
                spawn_local(async move {
                    let variables = NetinstallCaptureVariables { job };
                    let capture = request(scope.clone(), NetinstallCaptureQuery::build(variables))
                        .await
                        .map(|data| data.job.and_then(|job| job.netinstall_capture));
                    scope.send_message(NetinstallMsg::Captured(capture));
                });
            }
            NetinstallMsg::Captured(capture) => match capture {
                Ok(Some(pcap)) => {
                    self.no_capture = false;
                    let href = format!("data:application/vnd.tcpdump.pcap;base64,{pcap}");
                    if let Some(job) = self.job {
                        trigger_download(&href, &t::capture_file(job));
                    }
                }
                Ok(None) => self.no_capture = true,
                Err(error) => self.error = Some(error),
            },
            NetinstallMsg::Store(store) => match store {
                Ok(store) => {
                    let checked = store.checked_age.map(read_at);
                    self.store = Some((store, checked));
                }
                // only shown: the dialog works without
                Err(_) => return false,
            },
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let port = &props.port;
        let error = self.error.as_ref().map(FrontendError::to_html);
        let body = match self.job {
            Some(job) => html! {<>
                <JobView key={job} id={job} on_finished={Callback::noop()}/>
                if self.no_capture {
                    <Alert inline=true r#type={AlertType::Info} title={t::NO_CAPTURE}/>
                }
            </>},
            None => self.form(ctx),
        };
        let footer = match self.job {
            Some(_) => html! {<>
                <Button variant={ButtonVariant::Secondary} label={t::CAPTURE}
                    onclick={ctx.link().callback(|_| NetinstallMsg::Capture)}/>
                <Button variant={ButtonVariant::Link} label={t::CLOSE}
                    onclick={props.onclose.reform(|_| ())}/>
            </>},
            None => html! {<>
                <Button variant={ButtonVariant::Danger} label={t::START}
                    disabled={self.starting || !props.allow_apply}
                    onclick={ctx.link().callback(|_| NetinstallMsg::Start)}/>
                <Button variant={ButtonVariant::Link} label={t::CLOSE}
                    onclick={props.onclose.reform(|_| ())}/>
            </>},
        };
        html! {
            <Dialog
                title={t::title(&port.interface.name)}
                variant={ModalVariant::Large}
                onclose={props.onclose.clone()}
                keep_open_outside=true
                {footer}
            >
                {error}
                {body}
            </Dialog>
        }
    }
}

impl NetinstallModal {
    fn form(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let port = &props.port;
        let far_end = port.far_end.as_ref().map_or_else(
            || t::NOTHING_IN_NETBOX.to_string(),
            |far| format!("{} {}", far.device.name, far.name),
        );
        html! {<>
            <p>{t::intro(&props.device, &port.interface.name)}</p>
            <Facts stacked_on_phone=true>
                <DescriptionGroup term={t::FAR_END}>{far_end}</DescriptionGroup>
                if let Some((store, checked)) = &self.store {
                    <DescriptionGroup term={t::STORE}>{store_text(store, *checked)}</DescriptionGroup>
                }
                <DescriptionGroup term={t::CHANNEL}>
                    <Select<Choice<Channel>>
                        entries={channels()}
                        selected={Some(self.channel.clone())}
                        onselect={ctx.link().callback(NetinstallMsg::Channel)}
                    />
                </DescriptionGroup>
                <DescriptionGroup term={t::PACKAGES}>
                    <Select<Choice<Packages>>
                        entries={packages()}
                        selected={Some(self.packages.clone())}
                        onselect={ctx.link().callback(NetinstallMsg::Packages)}
                    />
                </DescriptionGroup>
                <DescriptionGroup term={t::CONFIG}>
                    <Select<Choice<Config>>
                        entries={configs(port.setup)}
                        selected={Some(self.config.clone())}
                        onselect={ctx.link().callback(NetinstallMsg::Config)}
                    />
                </DescriptionGroup>
                <DescriptionGroup term={t::REBOOT}>
                    <Select<Choice<Reboot>>
                        entries={reboots()}
                        selected={Some(self.reboot.clone())}
                        onselect={ctx.link().callback(NetinstallMsg::Reboot)}
                    />
                </DescriptionGroup>
            </Facts>
            if !port.setup {
                <p class="pf-v6-u-text-color-subtle">{t::CONFIG_NO_NETBOX}</p>
            }
            <Alert inline=true r#type={AlertType::Info} title={t::ETHERBOOT_HINT}/>
        </>}
    }
}

/// What the store holds, for the form: whether a Netinstall works without the internet.
fn store_text(store: &NetinstallStore, checked: Option<f64>) -> String {
    if !store.enabled {
        return t::STORE_OFF.into();
    }
    let checked = checked.map(local_time);
    let mut text = match &store.version {
        Some(version) => t::store_held(version, store.files, store.bytes.0, checked.as_deref()),
        None => t::STORE_EMPTY.into(),
    };
    if let Some(version) = &store.downloading {
        text.push_str(&t::store_downloading(version));
    }
    if let Some(error) = &store.error {
        text.push_str(&t::store_error(error));
    }
    text
}
