//! Scope: The tools of a network map in its page's head (⋮): export, the own arrangement taken
//! back or published, the published one taken back or removed; not doing them (the map,
//! `components::network_map`).
//!
//! The head and the map are apart (`PageHead`), so a tool is told to the map
//! (`page_change::MapTool`), which has the drawn SVG and the arrangement.
use crate::{
    components::widgets::popup::{MenuActionItem, MenuGroup, PopupMenu},
    graphql::{authenticated::network_map::AllowNetboxWrite, request},
    i18n::network_map as t,
    page_change::{self, Change, MapTool},
};
use cynic::QueryBuilder;
use patternfly_yew::prelude::{Icon, MenuToggleVariant};
use yew::{Callback, Component, Context, Html, html, platform::spawn_local};

/// ⋮ with the map's tools; resetting and publishing only where NetBox may be written to.
pub struct MapTools {
    allow_netbox_write: bool,
}

impl Component for MapTools {
    type Message = bool;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let scope = ctx.link().clone();
        spawn_local(async move {
            let allowed = request(scope.clone(), AllowNetboxWrite::build(()))
                .await
                .is_ok_and(|data| data.allow_netbox_write);
            scope.send_message(allowed);
        });
        Self {
            allow_netbox_write: false,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, allowed: bool) -> bool {
        self.allow_netbox_write = allowed;
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        let tool = |tool: MapTool| Callback::from(move |()| page_change::tell(Change::Map(tool)));
        html! {
            <PopupMenu variant={MenuToggleVariant::Plain} icon={html!(Icon::EllipsisV)}
                aria_label={t::MAP_TOOLS} align_end=true>
                <MenuGroup>
                    <MenuActionItem onclick={tool(MapTool::ExportSvg)}>{t::EXPORT_SVG}</MenuActionItem>
                    <MenuActionItem onclick={tool(MapTool::ExportPng)}>{t::EXPORT_PNG}</MenuActionItem>
                </MenuGroup>
                if self.allow_netbox_write {
                    <MenuGroup divider=true>
                        <MenuActionItem onclick={tool(MapTool::Reset)}>{t::RESET}</MenuActionItem>
                        <MenuActionItem onclick={tool(MapTool::Publish)}>{t::PUBLISH}</MenuActionItem>
                        <MenuActionItem onclick={tool(MapTool::UndoPublished)}>{t::UNDO_PUBLISHED}</MenuActionItem>
                        <MenuActionItem onclick={tool(MapTool::ClearPublished)}>{t::CLEAR_PUBLISHED}</MenuActionItem>
                    </MenuGroup>
                }
            </PopupMenu>
        }
    }
}
