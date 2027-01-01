//! Scope: Where and as whom a device is reached when the operator picks another address or
//! credentials; not the form for it (`components::device::adjust_target`).
//!
//! Where and as whom a device is reached, when the operator picks another address or other
//! credentials than NetBox's (`components::device::adjust_target`); every view asking the device
//! takes it.
use crate::{
    graphql::authenticated::types::{AdhocCredentials, DeviceTarget},
    page_change::{self, Change},
};
use std::{cell::RefCell, collections::HashMap, net::IpAddr};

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

thread_local! {
    static TARGETS: RefCell<HashMap<u32, SelectedTarget>> = RefCell::new(HashMap::new());
}

/// The target chosen for `device`, NetBox's address and credentials without. The head of the
/// device's page and the page below it both take it from here.
pub fn chosen(device: u32) -> SelectedTarget {
    TARGETS.with_borrow(|targets| targets.get(&device).cloned().unwrap_or_default())
}

/// Chooses `target` for `device`; the watchers hear of it (`page_change::Change::Target`).
pub fn choose(device: u32, target: SelectedTarget) {
    let changed = TARGETS.with_borrow_mut(|targets| {
        targets.insert(device, target.clone()).unwrap_or_default() != target
    });
    if changed {
        page_change::tell(Change::Target(device));
    }
}

/// Every device's choice, as the requests carry it (the GraphQL extension `deviceAccess`,
/// `backend::session_access`): every access to a device from this session goes that way, not
/// only the device page's. None while nothing is chosen.
pub fn extension() -> Option<serde_json::Value> {
    let chosen = TARGETS.with_borrow(|targets| {
        targets
            .iter()
            .filter(|(_, target)| **target != SelectedTarget::default())
            .map(|(device, target)| {
                let mut entry = serde_json::to_value(target.input()).unwrap_or_default();
                entry["device"] = serde_json::json!(device);
                entry
            })
            .collect::<Vec<_>>()
    });
    (!chosen.is_empty()).then(|| serde_json::json!(chosen))
}

/// `body` (a GraphQL request as JSON) with the session's choice of access ([`extension`]).
pub fn with_extension(mut body: serde_json::Value) -> serde_json::Value {
    if let Some(chosen) = extension()
        && let Some(object) = body.as_object_mut()
    {
        object.insert(
            "extensions".into(),
            serde_json::json!({ "deviceAccess": chosen }),
        );
    }
    body
}
