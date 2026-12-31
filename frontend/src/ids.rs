//! Scope: The NetBox ids the routes carry, each a type of its own; not the GraphQL types, which
//! keep NetBox's `i32`.
//!
//! A route names its object by the object's NetBox id (`/site/<id>`, `/device/<id>`), so a link
//! stays valid when the object is renamed. Each kind of object has its own id type, so a site's
//! id can't land where a device's belongs.
use std::{fmt, num::ParseIntError, str::FromStr};

macro_rules! netbox_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            pub const fn new(id: u32) -> Self {
                Self(id)
            }
            /// The id as the pages before the typed ids take it.
            pub const fn get(self) -> u32 {
                self.0
            }
        }

        impl From<u32> for $name {
            fn from(id: u32) -> Self {
                Self(id)
            }
        }

        /// NetBox's ids in GraphQL are `i32` and never negative.
        impl From<i32> for $name {
            fn from(id: i32) -> Self {
                Self(id as u32)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl FromStr for $name {
            type Err = ParseIntError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.parse().map(Self)
            }
        }
    };
}

netbox_id!(
    /// A NetBox site's id (`/site/<id>`).
    SiteId
);
netbox_id!(
    /// A NetBox device's id (`/device/<id>`).
    DeviceId
);
netbox_id!(
    /// A NetBox VLAN's id (`/vlan/<id>`).
    VlanId
);
netbox_id!(
    /// A NetBox VLAN group's id (`/vlan-group/<id>`).
    VlanGroupId
);
netbox_id!(
    /// A NetBox wireless LAN's id (`/wlan/<id>`).
    WlanId
);
netbox_id!(
    /// A NetBox wireless LAN group's id (`/wlan-group/<id>`).
    WlanGroupId
);
netbox_id!(
    /// A NetBox location's id (`/location/<id>`).
    LocationId
);
