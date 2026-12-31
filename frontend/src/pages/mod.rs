//! Scope: The pages, one per route; not a component shown on several (`components`).
//!
//! The pages, one per route, as the masthead and the ▾ in a page's head lead to them (`routes`): the sites, the map of
//! all sites, the network's condition, the VPNs, the residents (support view, and a resident's own page), and below a site its
//! devices, its map and each device; a device by its id alone goes on to its page.
pub mod bench;
pub mod condition;
pub mod device_list;
pub mod geo_map;
pub mod location;
pub mod network_map;
pub mod objects;
pub mod port;
pub mod residents;
pub mod rollout;
pub mod site;
pub mod sites;
pub mod vpn;
