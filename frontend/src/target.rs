//! Scope: Where and as whom a device is reached when the operator picks another address or
//! credentials; not the form for it (`components::device::adjust_target`).
//!
//! Where and as whom a device is reached, when the operator picks another address or other
//! credentials than NetBox's (`components::device::adjust_target`); every view asking the device
//! takes it.
use crate::graphql::authenticated::types::{AdhocCredentials, DeviceTarget};
use std::net::IpAddr;

#[derive(Debug, Clone, PartialOrd, PartialEq, Default)]
pub enum SelectedCredentials {
    #[default]
    Default,
    Named(Box<str>),
    Adhoc {
        username: Box<str>,
        password: Box<str>,
    },
}

#[derive(Debug, Clone, PartialOrd, PartialEq, Default)]
pub struct SelectedTarget {
    pub address: Option<IpAddr>,
    pub credentials: SelectedCredentials,
}

impl SelectedTarget {
    /// As the queries take it (`DeviceTarget`).
    pub fn input(&self) -> DeviceTarget {
        let (credential_name, adhoc_credentials) = match &self.credentials {
            SelectedCredentials::Default => (None, None),
            SelectedCredentials::Named(name) => (Some(name.to_string()), None),
            SelectedCredentials::Adhoc { username, password } => (
                None,
                Some(AdhocCredentials {
                    username: Some(username.to_string()),
                    password: Some(password.to_string()),
                }),
            ),
        };
        DeviceTarget {
            address: self.address.map(|address| address.to_string()),
            credential_name,
            adhoc_credentials,
        }
    }
}

/// What the head of a page (`components::frame::page_head`) and the page below it share, as
/// both read on their own: the target chosen for a device, and a page to read anew. Each takes
/// it from here and [`watch`]es the changes.
pub mod shared {
    use super::SelectedTarget;
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };
    use yew::Callback;

    /// A change one side makes and the other follows.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Change {
        /// another target for the device (its NetBox id)
        Target(u32),
        /// „Neu lesen“ of the page „Zustand“
        ReloadCondition,
    }

    thread_local! {
        static TARGETS: RefCell<HashMap<u32, SelectedTarget>> = RefCell::new(HashMap::new());
        static WATCHERS: RefCell<Vec<(u64, Callback<Change>)>> = const { RefCell::new(Vec::new()) };
        static NEXT: Cell<u64> = const { Cell::new(0) };
    }

    /// The target chosen for `device`, NetBox's address and credentials without.
    pub fn target(device: u32) -> SelectedTarget {
        TARGETS.with_borrow(|targets| targets.get(&device).cloned().unwrap_or_default())
    }

    /// Chooses `target` for `device`; the watchers hear of it.
    pub fn choose(device: u32, target: SelectedTarget) {
        let changed = TARGETS.with_borrow_mut(|targets| {
            targets.insert(device, target.clone()).unwrap_or_default() != target
        });
        if changed {
            tell(Change::Target(device));
        }
    }

    /// Tells every watcher of `change`.
    pub fn tell(change: Change) {
        let watchers = WATCHERS.with_borrow(|watchers| {
            watchers
                .iter()
                .map(|(_, watcher)| watcher.clone())
                .collect::<Vec<_>>()
        });
        for watcher in watchers {
            watcher.emit(change.clone());
        }
    }

    /// `watcher` hears each change until [`unwatch`] with the id given back.
    pub fn watch(watcher: Callback<Change>) -> u64 {
        let id = NEXT.replace(NEXT.get() + 1);
        WATCHERS.with_borrow_mut(|watchers| watchers.push((id, watcher)));
        id
    }

    pub fn unwatch(id: u64) {
        WATCHERS.with_borrow_mut(|watchers| watchers.retain(|(watcher, _)| *watcher != id));
    }
}
