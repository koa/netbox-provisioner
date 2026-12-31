//! Scope: The page of the map of the sites; not the map (`components::geo_map`).
//!
//! The map of the sites (`/network/geo`), or one site with its links to the others
//! (`/site/<id>/geo`).
use crate::components::geo_map::GeoMap;
use yew::{Html, Properties, function_component, html};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct GeoMapPageProps {
    /// the site chosen; none for every site
    pub site: Option<u32>,
}

#[function_component(GeoMapPage)]
pub fn geo_map_page(props: &GeoMapPageProps) -> Html {
    html!(<GeoMap site={props.site}/>)
}
