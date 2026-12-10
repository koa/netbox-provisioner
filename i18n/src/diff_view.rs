//! Scope: The texts of the views of a diff (`components::diff_view`), its summary by table
//! too; nothing else.

pub const SUMMARY: &str = "Übersicht";
pub const SCRIPT: &str = "Skript";
pub const REVERT: &str = "Zurück";
pub const FIELDS: &str = "Felder";
pub const REVERT_HINT: &str = "So ginge es von Hand zurück; ausgeführt wird es nie, nach einem \
    gescheiterten Anwenden lädt der Fallback die Sicherung. Eine geänderte Reihenfolge stellt \
    es nicht wieder her.";
pub const FIELD: &str = "Feld";
pub const BEFORE: &str = "Vorher";
pub const AFTER: &str = "Nachher";
/// a field without a value
pub const NONE: &str = "–";
/// next to a secret's value (a key, a passphrase), which only an admin sees
pub const SECRET: &str = "geheim";
/// a secret's value, withheld: only an admin gets it
pub const MASKED: &str = "verborgen";
pub const MASKED_HINT: &str = "Ein Geheimnis: den Wert sehen nur Admins.";

/// What a change does to its entry (`EntryChangeKind`).
pub enum Kind<'a> {
    Add,
    Set,
    Remove,
    Move,
    Other(&'a str),
}

pub fn kind(kind: Kind) -> String {
    match kind {
        Kind::Add => "neu".into(),
        Kind::Set => "geändert".into(),
        Kind::Remove => "entfernt".into(),
        Kind::Move => "umgestellt".into(),
        Kind::Other(other) => other.into(),
    }
}

pub fn changes(count: u32) -> String {
    match count {
        1 => "1 Änderung".into(),
        count => format!("{count} Änderungen"),
    }
}
/// the changes of one table: added, changed, removed
pub fn table(table: &str, added: i64, changed: i64, removed: i64) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!("+{added}"));
    }
    if changed > 0 {
        parts.push(format!("~{changed}"));
    }
    if removed > 0 {
        parts.push(format!("−{removed}"));
    }
    format!("/{table} {}", parts.join(" "))
}
/// the parts that need a closer look
pub fn removes_addresses(count: i64) -> String {
    match count {
        1 => "entfernt 1 Adresse".into(),
        count => format!("entfernt {count} Adressen"),
    }
}
pub fn removes_leases(count: i64) -> String {
    match count {
        1 => "entfernt 1 statischen Lease".into(),
        count => format!("entfernt {count} statische Leases"),
    }
}
pub const TOUCHES_OSPF: &str = "ändert OSPF";
pub const TOUCHES_BRIDGE_PORTS: &str = "ändert Bridge-Ports";

/// The summary's list of every change in words (E13).
pub const IN_WORDS: &str = "In Worten";
/// a change that needs a closer look
pub const CLOSER_LOOK: &str = "genau ansehen";
pub fn show_all(count: usize) -> String {
    format!("alle {count} Änderungen zeigen")
}

/// What an entry of a RouterOS table is, by its path; none for a table without a name here,
/// which is shown by its path.
pub fn noun(table: &str) -> Option<&'static str> {
    Some(match table {
        "ip/address" => "Adresse",
        "ipv6/address" => "IPv6-Adresse",
        "ip/pool" => "Pool",
        "ip/dhcp-server" => "DHCP-Server",
        "ip/dhcp-server/network" => "DHCP-Netz",
        "ip/dhcp-server/lease" => "statischer Lease",
        "ip/dhcp-client" => "DHCP-Client",
        "ipv6/dhcp-client" => "IPv6-DHCP-Client",
        "ipv6/nd" => "Router-Advertisement",
        "ipv6/settings" => "IPv6-Einstellungen",
        "ip/dns" => "DNS",
        "ip/service" => "Dienst",
        "ip/ssh" => "SSH",
        "ip/socks" => "SOCKS-Proxy",
        "ip/socks/access" => "SOCKS-Freigabe",
        "ip/neighbor/discovery-settings" => "Nachbarerkennung",
        "ip/firewall/filter" => "Firewall-Regel",
        "ipv6/firewall/filter" => "IPv6-Firewall-Regel",
        "ip/firewall/nat" => "NAT-Regel",
        "ip/firewall/address-list" => "Adressliste",
        "ipv6/firewall/address-list" => "IPv6-Adressliste",
        "interface/ethernet" => "Ethernet-Port",
        "interface/ethernet/poe" => "PoE",
        "interface/ethernet/switch" => "Switch-Chip",
        "interface/ethernet/switch/port" => "Switch-Port",
        "interface/ethernet/switch/vlan" => "Switch-VLAN",
        "interface/ethernet/switch/egress-vlan-tag" => "Switch-Tag beim Senden",
        "interface/ethernet/switch/ingress-vlan-translation" => "Switch-VLAN beim Empfang",
        "interface/bridge" => "Bridge",
        "interface/bridge/port" => "Bridge-Port",
        "interface/bridge/vlan" => "Bridge-VLAN",
        "interface/vlan" => "VLAN-Interface",
        "interface/vxlan" => "VXLAN",
        "interface/vxlan/vteps" => "VXLAN-Gegenstelle",
        "interface/list" => "Interface-Liste",
        "interface/list/member" => "Mitglied einer Interface-Liste",
        "interface/wireless" => "Funk-Interface",
        "interface/wireless/security-profiles" => "Funk-Sicherheitsprofil",
        "interface/wireless/cap" => "CAP",
        "interface/wifi" => "WLAN-Radio",
        "interface/wifi/configuration" => "WLAN-Konfiguration",
        "interface/wifi/datapath" => "WLAN-Datapath",
        "interface/wifi/security" => "WLAN-Sicherheit",
        "interface/wifi/capsman" => "CAPsMAN",
        "interface/wifi/cap" => "CAP",
        "interface/wifi/provisioning" => "CAPsMAN-Zuweisung",
        "routing/ospf/instance" => "OSPF-Instanz",
        "routing/ospf/area" => "OSPF-Area",
        "routing/ospf/interface-template" => "OSPF-Template",
        "system/identity" => "Name des Geräts",
        "system/logging" => "Logging-Regel",
        "system/logging/action" => "Logging-Ziel",
        "system/watchdog" => "Watchdog",
        "system/scheduler" => "Scheduler",
        "system/ntp/client" => "NTP-Client",
        "tool/mac-server" => "MAC-Server",
        "certificate" => "Zertifikat",
        "user" => "Benutzer",
        _ => return None,
    })
}

/// One change in words: what happens, to what (a noun, else the table's path), the entry where
/// it is named, and for a change the fields it sets.
pub fn entry_line(kind: Kind, what: &str, entry: Option<&str>, fields: &[&str]) -> String {
    let mut line = format!("{}: {what}", self::kind(kind));
    if let Some(entry) = entry {
        line.push(' ');
        line.push_str(entry);
    }
    if !fields.is_empty() {
        line.push_str(&format!(" ({})", fields.join(", ")));
    }
    line
}
