//! Scope: The page of the map of the sites; not the map (`components::geo_map`).
//!
//! The map of the sites (`/geo-map`).
use crate::components::geo_map::GeoMap;
use yew::{Html, function_component, html};

#[function_component(GeoMapPage)]
pub fn geo_map_page() -> Html {
    html!(<GeoMap/>)
}
