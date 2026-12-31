//! Scope: Every text the provisioner shows, in German, one module per page, component or record; no
//! `Html` and no type of the frontend or backend (`frontend/src/i18n`).
//!
//! Every text the provisioner shows, in German, by the page, component or record showing it.
//! The frontend takes its texts from here and writes none inline, and so does the backend
//! where it writes text for people (the NetBox journal): it sends data, which is worded here
//! (job events, warnings, errors). A second language replaces these functions, or makes them
//! choose by language, without touching the code using them. Names RouterOS or NetBox use
//! themselves (`RouterOS`, `Board`, `long-term`) stay as they are.
//!
//! Only plain values go in (`&str`, numbers, the enums defined here); what builds `Html` or
//! knows the frontend's types stays in the frontend's `i18n` module, which passes these on.

/// Texts used in several places.
pub mod common;

/// An error the backend reports, and the frontend's own.
pub mod error;

pub mod login;

/// The breadcrumb of dropdowns (`components::frame::navigation`).
pub mod menu;

pub mod pages;

/// A location's page (`pages::location`).
pub mod location;

/// The VLANs, WLANs, their groups and the connections (`pages::objects`).
pub mod objects;

/// The jump search in the masthead (`components::frame::jump`).
pub mod jump;

/// The list of every device (`pages::device_list`).
pub mod device_list;

/// The open problems of the network, a site or a device (`components::problems`).
pub mod problems;

/// Printing labels on the Brady printer (`components::label_printer`).
pub mod label_printer;

/// Jobs saved before a restart that didn't go on (`components::saved_jobs`).
pub mod saved_jobs;

/// How far each device of a site is from NetBox (`components::site::site_diff`).
pub mod site_diff;

/// The views of a diff: script, the way back, the fields (`components::diff_view`).
pub mod diff_view;

/// A site's automatic rollout (`components::site::auto_rollout`).
pub mod auto_rollout;

/// Updates across the network (`pages::rollout`).
pub mod rollout;

/// What a resident sees of its network (`components::resident`, `pages::residents`).
pub mod resident;

/// The site's devices and edges as OSPF sees them (`components::network_map`).
pub mod network_map;

/// The map of the sites (`components::geo_map`).
pub mod geo_map;

/// The admins' page „Zustand“ (`pages::condition`).
pub mod condition;

/// The admins' page „VPNs“ (`pages::vpn`).
pub mod vpn;

/// The device page (`pages::site::device::show`).
pub mod device;

/// Applying together with other devices (`components::device::batch_apply`).
pub mod batch;

/// The site page's table of devices and the sites' table (`components::site::device_row`,
/// `pages::sites`).
pub mod site_devices;

/// One link of a device checked live: its ends and pings along it
/// (`components::device::link_check`).
pub mod link_check;

/// The page „Werkbank“, where devices are prepared for the field (`pages::bench`).
pub mod bench;

/// Netinstall of the device at a port, from the interfaces' card
/// (`components::device::netinstall`).
pub mod netinstall;

/// What the device still lacks, from NetBox to the live checks
/// (`components::device::open_steps`).
pub mod open_steps;

/// A job and its events (`components::job`), as the backend reports them.
pub mod job;

/// A job's entry in the device's journal in NetBox (`backend::journal`).
pub mod journal;

/// The helpers that write to NetBox (`components::netbox_helper`).
pub mod helper;

/// What a helper's write says in NetBox's changelog (`backend::helper`).
pub mod changelog;

/// A helper in a modal with its steps (`components::helper_flow`).
pub mod helper_flow;
