//! Scope: The components that aren't a page, by what they show; not a page (`pages`).
//!
//! The components, by what they show: `frame` is around every page (masthead, login),
//! `widgets` are general building blocks without a subject of their own, `device` and `site`
//! show what belongs to one device or one site. A component shown for several subjects (a job, a
//! device's link, findings, what devices see, the NetBox helpers, the network map, the saved jobs) is a module of its own here.
pub mod bench;
pub mod device;
pub mod device_link;
pub mod diff_view;
pub mod findings;
pub mod frame;
pub mod geo_map;
pub mod helper_flow;
pub mod job;
pub mod label_printer;
pub mod neighbors;
pub mod netbox_helper;
pub mod network_map;
pub mod problems;
pub mod resident;
pub mod saved_jobs;
pub mod site;
pub mod widgets;
pub mod www_ca;
