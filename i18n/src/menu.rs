//! Scope: The texts of the masthead (its areas, the user's menu) and of the switches to a sibling
//! site or device in a page's head; nothing else.
pub const NOT_LOADED: &str = "Nicht geladen";
/// the areas of the masthead
pub const AREAS: &str = "Bereiche";
pub const SITES: &str = "Sites";
/// the masthead's object types
pub const NETWORK: &str = "Netz";
pub const DEVICES: &str = "Geräte";
pub const CONNECTIONS: &str = "Verbindungen";
pub const VLANS: &str = "VLANs";
pub const WLANS: &str = "WLANs";
/// the network map of every site
pub const ALL_SITES_MAP: &str = "Netzplan";
/// the map of the sites at their places
pub const GEO_MAP: &str = "Landkarte";
/// the RouterOS updates over several sites
pub const ROLLOUT: &str = "Updates";
/// the admins' page of what to check or maintain
pub const CONDITION: &str = "Zustand";
pub const VPN: &str = "VPNs";
/// the page where devices are prepared for the field
pub const BENCH: &str = "Werkbank";
/// the residents' view for support
pub const RESIDENTS: &str = "Anwohner";
pub const BRAND: &str = "Provisioner";

/// the user's menu in the masthead
pub const USER_MENU: &str = "Benutzer";
pub const LOGOUT: &str = "Abmelden";
/// the root CA of WebFig over HTTPS, downloaded from the user's menu
pub const WWW_CA: &str = "Root-CA für WebFig";
pub const WWW_CA_HINT: &str = "Einmal im Browser als Zertifizierungsstelle importieren";

/// the switch to another site, beside the site's name
pub const OTHER_SITE: &str = "Andere Site";
/// the switch to another device of the site, beside the device's name
pub fn other_device(site: &str) -> String {
    format!("Anderes Gerät von {site}")
}
/// the tabs of a site's head (and its ▾ on a device)
pub const SITE_MAP: &str = "Plan";
pub const SITE_DEVICES: &str = "Geräte";
pub const SITE_GEO: &str = "Landkarte";
/// the network's tabs
pub const NETWORK_MAP: &str = "Plan";
pub const NETWORK_SOFTWARE: &str = "Software";
pub const NETWORK_VPN: &str = "Tunnel";
pub const SITE_ROLLOUT: &str = "Ausrollen";
pub const SITE_BENCH: &str = "Werkbank";
pub const SITE_NETBOX: &str = "NetBox";
pub const SITE_NEIGHBORS: &str = "Nachbarn";
/// a site or device NetBox doesn't have
pub const UNKNOWN: &str = "unbekannt";
