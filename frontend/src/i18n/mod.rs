//! Scope: The frontend's wording: the crate `i18n` passed on, and what builds `Html` or words the
//! frontend's own types; no text a backend could use too (crate `i18n`).
//!
//! Every text the UI shows, in German. Most come from the crate `i18n`, shared with the
//! backend, and are passed on here, so components keep writing `crate::i18n::…`; the modules
//! below build `Html` or word the frontend's own types, so they stay here. Components write no
//! text inline.

pub use ::i18n::{
    auto_rollout, batch, bench, common, condition, device, device_list, diff_view, error, geo_map,
    helper, helper_flow, job, journal, jump, label_printer, link_check, location, login, menu,
    netinstall, network_map, objects, open_steps, pages, problems, resident, rollout, saved_jobs,
    site_devices, site_diff, vpn,
};

/// What NetBox lacks or what doesn't fit together (`components::findings`). The objects come in
/// as links to NetBox.
pub mod findings;

/// What the devices see at their ports against NetBox's cables (`components::neighbors`).
pub mod neighbors;

/// Choosing another address or other credentials (`components::device::adjust_target`).
pub mod target;

/// The device's interfaces by task (`components::device::interfaces`).
pub mod interfaces;

/// A warning of `generateCfg` (the device page, `components::device::batch_apply`).
pub mod apply_warning;

/// The features of a device-mode change, with why each is needed (the device page,
/// `components::job`).
pub mod device_mode;

/// A job's state by its kind (`components::job`, the saved jobs, a rollout's devices).
pub mod job_phase;

/// A step of a NetBox plan (`components::netbox_helper`).
pub mod plan_step;

/// How far a saved change has reached its devices (`components::site::auto_rollout`,
/// `components::resident`).
pub mod change_rollout;

/// A diff's tables and entries (`components::diff_view`).
pub mod diff;

/// A rollout's plan per device (`pages::rollout`).
pub mod rollout_plan;

/// A WLAN client's band (`components::resident`).
pub mod wlan_band;

/// A port's PoE state (the network map, the interfaces' live rows).
pub mod poe;
