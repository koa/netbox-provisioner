//! Scope: The texts of the page „VPNs“ (C22's inventory); nothing else.

pub const TITLE: &str = "VPNs";
pub const INTRO: &str = "Was die Router an Tunneln und BGP-Sitzungen haben, wie sie es melden: WireGuard mit seinen Peers, GRE, GRE6, IPIP, EoIP, OpenVPN und IPsec. Liest beim Öffnen und mit „Neu lesen“ jedes RouterOS-Gerät; was es vor höchstens 30 s gemeldet hat, nimmt die Seite von dort. Ändert nichts; private Schlüssel und Passwörter zeigt sie nie.";
pub const RELOAD: &str = "Neu lesen";
pub const LOADING: &str = "Lese die Router …";
/// the head's label
pub fn routers_with_vpn(count: usize) -> String {
    match count {
        0 => "Kein Router mit VPN".into(),
        1 => "1 Router mit VPN".into(),
        n => format!("{n} Router mit VPN"),
    }
}
pub const NOTHING: &str = "Kein Router hat einen Tunnel oder eine BGP-Sitzung.";
/// the routers without any, in one line
pub const WITHOUT: &str = "Ohne VPN und BGP";
pub const UNREACHED: &str = "Nicht gelesen";
/// the tunnels' columns
pub const TUNNELS: &str = "Tunnel";
pub const COL_KIND: &str = "Art";
pub const COL_NAME: &str = "Name";
pub const COL_STATE: &str = "Zustand";
pub const COL_LOCAL: &str = "Hier";
pub const COL_REMOTE: &str = "Gegenstelle";
/// the kinds
pub const WIREGUARD: &str = "WireGuard";
pub const GRE: &str = "GRE";
pub const GRE6: &str = "GRE6";
pub const IPIP: &str = "IPIP";
pub const EOIP: &str = "EoIP";
pub const OPENVPN_CLIENT: &str = "OpenVPN-Client";
pub const OPENVPN_SERVER: &str = "OpenVPN-Server";
pub const IPSEC: &str = "IPsec";
pub const UNKNOWN_KIND: &str = "unbekannt";
/// next to a GRE tunnel with `ipsec-secret`
pub const WITH_IPSEC: &str = "mit IPsec";
/// the states
pub const UP: &str = "läuft";
pub const DOWN: &str = "unten";
pub const DISABLED: &str = "aus";
/// a WireGuard peer
pub fn peer(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Peer {name}"),
        None => "Peer".into(),
    }
}
pub const WAITS: &str = "wartet auf die Gegenseite";
pub fn endpoint(endpoint: &str) -> String {
    format!("baut auf zu {endpoint}")
}
pub fn seen_at(endpoint: &str) -> String {
    format!("zuletzt von {endpoint}")
}
pub fn handshake(ago: &str) -> String {
    format!("Handshake vor {ago}")
}
pub const NO_HANDSHAKE: &str = "noch kein Handshake";
pub fn keepalive(seconds: u64) -> String {
    format!("Keepalive {seconds} s")
}
/// the BGP sessions' columns
pub const BGP: &str = "BGP-Sitzungen";
pub const COL_SESSION: &str = "Sitzung";
pub const COL_PEER: &str = "Gegenstelle";
pub const COL_UPTIME: &str = "Seit";
pub const COL_PREFIXES: &str = "Prefixe";
pub fn as_number(number: u64) -> String {
    format!("AS {number}")
}
pub const ESTABLISHED: &str = "verbunden";
pub const NOT_ESTABLISHED: &str = "nicht verbunden";
/// How long ago, from seconds: seconds, minutes, then as an uptime.
pub fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        _ => crate::network_map::uptime(seconds),
    }
}
/// the column of what NetBox has of a tunnel
pub const COL_NETBOX: &str = "NetBox";
pub const NOT_IN_NETBOX: &str = "nicht in NetBox";
/// a tunnel NetBox has at the device, which the device hasn't
pub const NOT_ON_DEVICE: &str = "fehlt auf dem Gerät";
pub fn kind_differs(encapsulation: &str) -> String {
    format!("Art passt nicht: in NetBox {encapsulation}")
}
/// NetBox's tunnel: its name, encapsulation and this end's role
pub fn in_netbox(name: &str, encapsulation: &str, role: &str) -> String {
    format!("{name} ({encapsulation}, {role})")
}
pub fn other_end(other: &str) -> String {
    format!("zu {other}")
}
/// the toggle of what the other end of a tunnel to outside NetBox needs of this one
pub const FOR_THE_OTHER_END: &str = "Für die Gegenstelle";
/// above the `wg-quick` config
pub const OTHER_END_CONFIG: &str = "WireGuard für die Gegenstelle (wg-quick, ohne ihren privaten Schlüssel; ihren öffentlichen hier \
     von Hand als Peer eintragen):";
/// no config: the key of this end follows from a setting the server lacks
pub const NO_WIREGUARD_SECRET: &str = "Ohne wireguard_secret in der Konfiguration des Servers ist der Schlüssel dieses Endes unbekannt.";
/// BGP between the two ends: the ASN here, the other end's and this end's addresses
pub fn other_end_bgp(local_as: u64, remote_as: Option<u64>, neighbors: &[String]) -> String {
    let remote = remote_as.map_or_else(
        || "ohne ASN (bgp_remote_asn)".into(),
        |asn| format!("AS {asn}"),
    );
    format!(
        "BGP: hier AS {local_as}, die Gegenstelle {remote}, Nachbar {}",
        neighbors.join(", ")
    )
}
