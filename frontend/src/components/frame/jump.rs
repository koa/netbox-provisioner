//! Scope: The jump search in the masthead: the directory read once and filtered in the browser;
//! not the directory (`backend::topology::directory`).
//!
//! docs/concepts/ui.md („Sprungsuche“): one field over every object, by its name and what an
//! admin types instead (an address of any port, a MAC, a VID, an SSID, a serial number). A hit
//! with a page in the provisioner opens it; a prefix opens in NetBox, in a new tab with the
//! external icon.
use crate::{
    error::FrontendError,
    graphql::{
        authenticated::directory::{Directory, DirectoryEntry, DirectoryKind},
        request,
    },
    i18n::jump as t,
    routes::{AppRoute, DeviceView, SiteView, VlanGroupView, VlanView, WlanGroupView},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Icon, Menu, MenuAction, MenuChildVariant, MenuLink, TextInput};
use yew::{Callback, Component, Context, Html, html, html_nested, platform::spawn_local};
use yew_nested_router::prelude::RouterContext;

#[cfg(test)]
mod test;

/// How many hits are shown.
pub const SHOWN: usize = 10;

/// What a hit leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Route(AppRoute),
    /// a path in NetBox' web UI
    Netbox(String),
}

/// Where `entry` leads.
pub fn target(entry: &DirectoryEntry) -> Option<Target> {
    let id = entry.id as u32;
    Some(match entry.kind {
        DirectoryKind::Device => Target::Route(AppRoute::device(id)),
        DirectoryKind::Port => Target::Route(AppRoute::device_tab(
            entry.device? as u32,
            DeviceView::Ports,
        )),
        DirectoryKind::Site => Target::Route(AppRoute::site(id, SiteView::Devices)),
        DirectoryKind::Location => {
            Target::Route(AppRoute::site(entry.site? as u32, SiteView::Devices))
        }
        DirectoryKind::VlanGroup => Target::Route(AppRoute::VlanGroup {
            id: id.into(),
            view: VlanGroupView::Vlans,
        }),
        DirectoryKind::Vlan => Target::Route(AppRoute::vlan(id, VlanView::Overview)),
        DirectoryKind::WlanGroup => Target::Route(AppRoute::WlanGroup {
            id: id.into(),
            view: WlanGroupView::Wlans,
        }),
        DirectoryKind::Wlan => Target::Route(AppRoute::wlan(id)),
        DirectoryKind::Prefix => Target::Netbox(format!("ipam/prefixes/{id}/")),
        DirectoryKind::Other => return None,
    })
}

/// A hit: the entry and, found by another word than its name, that word.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit<'a> {
    pub entry: &'a DirectoryEntry,
    pub term: Option<&'a str>,
}

/// The hits for `needle`, case aside: those with a page in the provisioner before those only in
/// NetBox, within each names starting with it first, then names containing it, then the other
/// words, then by kind and the directory's order. At most [`SHOWN`].
pub fn hits<'a>(entries: &'a [DirectoryEntry], needle: &str) -> Vec<Hit<'a>> {
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut ranked = entries
        .iter()
        .filter_map(|entry| {
            let name = entry.name.to_lowercase();
            if name.starts_with(&needle) {
                Some((0, entry.kind, Hit { entry, term: None }))
            } else if name.contains(&needle) {
                Some((1, entry.kind, Hit { entry, term: None }))
            } else {
                let term = entry
                    .terms
                    .iter()
                    .find(|term| term.to_lowercase().contains(&needle))?;
                Some((
                    2,
                    entry.kind,
                    Hit {
                        entry,
                        term: Some(term.as_str()),
                    },
                ))
            }
        })
        .collect::<Vec<_>>();
    // what has a page in the provisioner first (an address finds its port before NetBox's
    // prefixes); a stable sort keeps the directory's order within a rank and kind
    ranked.sort_by_key(|(rank, kind, hit)| {
        let netbox_only = matches!(target(hit.entry), Some(Target::Netbox(_)) | None);
        (netbox_only, *rank, *kind)
    });
    ranked
        .into_iter()
        .take(SHOWN)
        .map(|(.., hit)| hit)
        .collect()
}

fn kind_word(kind: DirectoryKind) -> &'static str {
    match kind {
        DirectoryKind::Device => t::KIND_DEVICE,
        DirectoryKind::Port => t::KIND_PORT,
        DirectoryKind::Site => t::KIND_SITE,
        DirectoryKind::Location => t::KIND_LOCATION,
        DirectoryKind::VlanGroup => t::KIND_VLAN_GROUP,
        DirectoryKind::Vlan => t::KIND_VLAN,
        DirectoryKind::WlanGroup => t::KIND_WLAN_GROUP,
        DirectoryKind::Wlan => t::KIND_WLAN,
        DirectoryKind::Prefix => t::KIND_PREFIX,
        DirectoryKind::Other => "",
    }
}

pub struct JumpSearch {
    text: String,
    /// read on the first focus
    directory: Option<Result<(String, Vec<DirectoryEntry>), FrontendError>>,
    asked: bool,
}

pub enum JumpMsg {
    Focus,
    Text(String),
    Directory(Result<(String, Vec<DirectoryEntry>), FrontendError>),
    Go(AppRoute),
    Clear,
}

impl Component for JumpSearch {
    type Message = JumpMsg;
    type Properties = ();

    fn create(_ctx: &Context<Self>) -> Self {
        Self {
            text: String::new(),
            directory: None,
            asked: false,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            JumpMsg::Focus => {
                if !std::mem::replace(&mut self.asked, true) {
                    let scope = ctx.link().clone();
                    spawn_local(async move {
                        let directory = request(scope.clone(), Directory::build(()))
                            .await
                            .map(|data| (data.topology.netbox_url, data.topology.directory));
                        scope.send_message(JumpMsg::Directory(directory));
                    });
                }
                false
            }
            JumpMsg::Text(text) => {
                self.text = text;
                ctx.link().send_message(JumpMsg::Focus);
                true
            }
            JumpMsg::Directory(directory) => {
                self.directory = Some(directory);
                true
            }
            JumpMsg::Go(route) => {
                if let Some((router, _)) = ctx
                    .link()
                    .context::<RouterContext<AppRoute>>(Callback::noop())
                {
                    router.push(route);
                }
                self.text.clear();
                true
            }
            JumpMsg::Clear => {
                self.text.clear();
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let link = ctx.link();
        let menu = match (&self.directory, self.text.trim().is_empty()) {
            (_, true) => html!(),
            (None, false) => html! {
                <Menu><MenuAction disabled=true onclick={Callback::noop()}>{t::LOADING}</MenuAction></Menu>
            },
            (Some(Err(error)), false) => html! {
                <Menu><MenuAction disabled=true onclick={Callback::noop()}>{error.to_string()}</MenuAction></Menu>
            },
            (Some(Ok((netbox, entries))), false) => {
                let hits = hits(entries, &self.text);
                if hits.is_empty() {
                    html! {
                        <Menu><MenuAction disabled=true onclick={Callback::noop()}>{t::NONE}</MenuAction></Menu>
                    }
                } else {
                    let items = hits.into_iter().filter_map(|hit| {
                        let word = kind_word(hit.entry.kind);
                        let description = Some(match hit.term {
                            Some(term) => t::matched(word, term),
                            None => word.to_string(),
                        });
                        let name = hit.entry.name.clone();
                        Some(match target(hit.entry)? {
                            Target::Route(route) => MenuChildVariant::from(html_nested! {
                                <MenuAction {description}
                                    onclick={link.callback(move |()| JumpMsg::Go(route.clone()))}>
                                    {name}
                                </MenuAction>
                            }),
                            Target::Netbox(path) => MenuChildVariant::from(html_nested! {
                                <MenuLink {description} href={format!("{netbox}{path}")}
                                    target="_blank" icon={html!(Icon::ExternalLinkAlt)}>
                                    {name}
                                </MenuLink>
                            }),
                        })
                    });
                    html!(<Menu>{ for items }</Menu>)
                }
            }
        };
        let onkeydown = link.batch_callback(|event: web_sys::KeyboardEvent| {
            (event.key() == "Escape").then_some(JumpMsg::Clear)
        });
        html! {
            <div class="popup-menu jump-search" {onkeydown}
                onfocusin={link.callback(|_| JumpMsg::Focus)}>
                <TextInput value={self.text.clone()} placeholder={t::PLACEHOLDER}
                    onchange={link.callback(JumpMsg::Text)}/>
                {menu}
            </div>
        }
    }
}
