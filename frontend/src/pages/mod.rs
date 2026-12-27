//! Scope: The pages, one per route; not a component shown on several (`components`).
//!
//! The pages, one per route, as the masthead and the ▾ in a page's head lead to them (`routes`): the sites, the map of
//! all sites, the network's condition, the VPNs, the residents (support view, and a resident's own page), and below a site its
//! devices, its map and each device.
pub mod bench;
pub mod condition;
pub mod network_map;
pub mod residents;
pub mod rollout;
pub mod site;
pub mod sites;
pub mod vpn;
