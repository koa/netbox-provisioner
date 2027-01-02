//! Scope: The words of the findings about NetBox; nothing else.
use crate::graphql::authenticated::findings::ScopeKind;
use yew::{Html, html};

pub const TITLE: &str = "Befunde in NetBox";
pub const NETWORK_TITLE: &str = "Befunde zum ganzen Netz";
pub const NONE: &str =
    "Keine Befunde: NetBox ist für diese Site vollständig, soweit der Provisioner das prüft.";
pub const ERROR: &str = "Fehler";
pub const WARNING: &str = "Warnung";
pub const HINT: &str = "Hinweis";
/// beside the title: how many findings need a look, how many are hints
pub fn counts(open: usize, hints: usize) -> String {
    match (open, hints) {
        (0, hints) => hints_text(hints),
        (open, 0) => open_text(open),
        (open, hints) => format!("{} · {}", open_text(open), hints_text(hints)),
    }
}
fn open_text(open: usize) -> String {
    match open {
        1 => "1 Fehler oder Warnung".into(),
        n => format!("{n} Fehler und Warnungen"),
    }
}
fn hints_text(hints: usize) -> String {
    match hints {
        1 => "1 Hinweis".into(),
        n => format!("{n} Hinweise"),
    }
}
/// the toggle of the folded hints
pub fn hints(count: usize) -> String {
    hints_text(count)
}
/// a kind of finding this frontend doesn't know yet (an older page than the provisioner)
pub const UNKNOWN: &str = "Ein Befund, den diese Seite noch nicht kennt: neu laden.";

/// on a device or site card: how many findings, how many of them errors
pub fn count(all: usize, errors: usize) -> Option<String> {
    let all_text = match all {
        0 => return None,
        1 => "1 Befund".to_string(),
        n => format!("{n} Befunde"),
    };
    Some(match errors {
        0 => all_text,
        1 => format!("{all_text}, davon 1 Fehler"),
        n => format!("{all_text}, davon {n} Fehler"),
    })
}

/// the tag of a prefix pool
pub fn pool(loopback: bool) -> &'static str {
    if loopback { "loopback" } else { "transfer" }
}
pub fn version(v6: bool) -> &'static str {
    if v6 { "IPv6" } else { "IPv4" }
}

pub fn pool_missing(pool: Html, version: &str) -> Html {
    html!(<>{"Kein Prefix mit dem Tag "}{pool}{" für "}{version}{": Der Helfer hat nichts, woraus er vergeben kann."}</>)
}
pub fn pool_nearly_full(
    pool: Html,
    version: &str,
    scope: Option<Html>,
    free: u64,
    size: u64,
) -> Html {
    let scope = scope.map(|scope| html!(<>{" "}{scope}</>));
    html!(<>{"Der Pool "}{pool}{format!(" ({version})")}{scope}{format!(" ist fast voll: {free} von {size} Adressen frei.")}</>)
}
/// „der Site X“, „der Location X“, „der Region X“, „der Site-Gruppe X“
pub fn scope(kind: ScopeKind, name: Html) -> Html {
    let kind = match kind {
        ScopeKind::Location => "der Location",
        ScopeKind::Region => "der Region",
        ScopeKind::SiteGroup => "der Site-Gruppe",
        ScopeKind::Site | ScopeKind::Other => "der Site",
    };
    html!(<>{kind}{" "}{name}</>)
}
pub fn device_type_without_profile(device: Html, device_type: &str) -> Html {
    html!(<>
        {device}{format!(": Der Device Type „{device_type}“ hat kein Board-Profil, und der Provisioner kennt das Board nicht, darum wird nichts erzeugt. Auf der Geräteseite im Menü ⋮ mit „Board erfassen“ aus dem laufenden Gerät erfassen (nur solange es erreichbar ist).")}
    </>)
}
pub fn board_profile_invalid(device: Html, device_type: &str, error: &str) -> Html {
    html!(<>
        {device}{format!(": Das Board-Profil des Device Types „{device_type}“ ist ungültig ({error}), darum wird nichts erzeugt. Es wird vom Provisioner geschrieben, nicht von Hand: neu erfassen (Menü ⋮ der Geräteseite, „Board erfassen“, solange das Gerät erreichbar ist).")}
    </>)
}
pub fn no_loopback(device: Html) -> Html {
    html!(<>{device}{" hat kein Interface „lo“ (Typ Virtual) für die Loopback."}</>)
}
pub fn no_country(device: Html, site: Option<Html>, region: Option<&str>) -> Html {
    let known = "ch, li, de, at, fr, it";
    html! {<>
        {device}{" braucht für seine Radios das Land seiner Site, "}
        { match (site, region) {
            (None, _) => html!({"hat aber keine Site"}),
            (Some(site), None) => html!(<>{"aber die Site "}{site}{" hat keine Region"}</>),
            (Some(site), Some(region)) => html!(<>{"aber die oberste Region der Site "}{site}{format!(" ist „{region}“, kein bekanntes Land ({known})")}</>),
        } }
        {": Für die Radios lässt sich keine Konfiguration erzeugen."}
    </>}
}
pub fn no_primary_ipv4(device: Html) -> Html {
    html!(<>{device}{" hat keine Primary IPv4: keine OSPF-Router-ID, und keine Adresse aus NetBox, unter der es erreichbar ist."}</>)
}
pub fn primary_not_on_loopback(device: Html, address: Html, interface: Option<Html>) -> Html {
    match interface {
        Some(interface) => {
            html!(<>{"Die Primary IPv4 "}{address}{" von "}{device}{" liegt nicht auf „lo“, sondern auf "}{interface}{"."}</>)
        }
        None => {
            html!(<>{"Die Primary IPv4 "}{address}{" von "}{device}{" liegt auf keinem Interface."}</>)
        }
    }
}
pub fn address_without_prefix(interface: Html, address: Html, dhcp: bool) -> Html {
    let consequence = if dhcp {
        ": Der DHCP-Server dort entsteht nicht."
    } else {
        "."
    };
    html!(<>{address}{" an "}{interface}{" hat kein Prefix gleicher Länge"}{consequence}</>)
}
pub fn dhcp_pool_empty(interface: Html, address: Html, prefix: Option<Html>) -> Html {
    match prefix {
        Some(prefix) => {
            html!(<>{interface}{" hat das Tag „dhcp“, aber im Prefix "}{prefix}{" von "}{address}{" ist weder eine Adresse für einen Pool frei noch einem Gerät (mit MAC) fest zugewiesen: Der DHCP-Server dort entsteht nicht."}</>)
        }
        None => {
            html!(<>{interface}{" hat das Tag „dhcp“, aber "}{address}{" ist eine einzelne Adresse ohne Netz für Clients: Der DHCP-Server dort entsteht nicht."}</>)
        }
    }
}
pub fn lease_mac_not_primary(
    interface: Html,
    address: Html,
    macs: &[String],
    server: Html,
) -> Html {
    let macs = macs.join(", ");
    html! {<>
        {interface}{" hat "}{address}{" im Netz des DHCP-Servers an "}{server}{" und die MAC "}
        {macs}{", aber keine als primäre MAC-Adresse: Der statische Lease entsteht nicht. "}
        {"In NetBox am Interface die primäre MAC-Adresse setzen."}
    </>}
}
/// the link text of a VLAN
pub fn vlan_name(vid: i32, name: &str) -> String {
    format!("VLAN {vid} ({name})")
}
/// items joined by commas, the last by „und“
pub fn list(items: Vec<Html>) -> Html {
    let count = items.len();
    html! {<>{ for items.into_iter().enumerate().map(|(index, item)| html! {<>
        if index > 0 { { if index + 1 == count { " und " } else { ", " } } }
        {item}
    </>}) }</>}
}
pub fn vlan_with_several_gateways(vlan: Html, interfaces: Html) -> Html {
    html!(<>{vlan}{" hat mehr als einen L3-Übergang im selben Netz: "}{interfaces}{". Genau ein Gerät soll eine Adresse darin haben, die übrigen geben das VLAN nur auf L2 weiter."}</>)
}
pub fn vlan_without_gateway(vlan: Html, interfaces: Option<Html>) -> Html {
    html! {<>
        {vlan}{" hat in seinem Netz keinen L3-Übergang: Kein Gerät hat eine Adresse darin, die Clients erreichen nichts."}
        if let Some(interfaces) = interfaces { {" Untagged an "}{interfaces}{"."} }
    </>}
}
pub fn tagged_vlan_on_port(interface: Html, vlans: Html) -> Html {
    html!(<>{interface}{" führt tagged "}{vlans}{". Tagged VLANs an Ports sind nicht vorgesehen: Ein VLAN kommt über VXLAN zu einem anderen Gerät („vxlan_vni“ an der VLAN-Gruppe), eigene APs und Switches über eine Direktverbindung."}</>)
}
pub const RADIO_ROUTER_CABLE: &str = "das Kabel zum Router";
pub const RADIO_WIRELESS_LINK: &str = "der Wireless Link zum anderen Brückengerät";
pub const RADIO_SSID: &str = "die SSID des Wireless Links";
pub const RADIO_PEER_ROUTER_CABLE: &str = "das Kabel vom anderen Brückengerät zum Router";
pub fn radio_path_incomplete(radio: Html, missing: Vec<&'static str>) -> Html {
    html!(<>{"Die Richtfunk-Strecke von "}{radio}{" ist unvollständig, in NetBox fehlt "}{list(missing.into_iter().map(Html::from).collect())}{": Der Provisioner richtet den Weg zwischen den Routern nicht ein."}</>)
}
pub fn label_not_far_end(interface: Html, label: Option<&str>, far_device: Html) -> Html {
    html! {<>
        { match label {
            Some(label) => html!(<>{interface}{format!(" heisst „{label}“, am anderen Ende ist aber ")}</>),
            None => html!(<>{interface}{" hat kein Label, am anderen Ende ist "}</>),
        } }
        {far_device}{". Das Label geht in den Portnamen auf dem Gerät ein („e02-ap1“). „Verbindung“ und „Funkbrücke“ setzen es so, wo sie passen, sonst von Hand in NetBox."}
    </>}
}
pub fn vlan_without_port(interface: Html, vlan: Html) -> Html {
    html!(<>{"Das Netz an "}{interface}{" erreicht niemanden: "}{vlan}{" liegt an keinem Port des Geräts, in keinem WLAN und geht nicht über VXLAN weiter. „VLAN am Port“ legt es an einen Port."}</>)
}
pub fn wlan_without_vlan(wlan: Html, group: Html) -> Html {
    html!(<>{"Das WLAN "}{wlan}{" der Gruppe "}{group}{" hat keine VLAN: Die APs legen seine Clients in keine Bridge und haben kein VXLAN dafür, die Clients verbinden sich und erreichen nichts."}</>)
}
pub fn wlan_group_without_controller(group: Html) -> Html {
    html!(<>{"Die WLAN-Gruppe "}{group}{" hat keinen Controller (Custom Field „controller“): Für ihre APs lässt sich keine Konfiguration erzeugen."}</>)
}
pub fn port_like_name(interface: Html) -> Html {
    html!(<>{interface}{" ist ein physisches Interface, heisst aber nicht wie ein RouterOS-Port: Der Generator nimmt es nicht als Port."}</>)
}
pub fn loopback_without_ospf(device: Html, address: Html) -> Html {
    html!(<>{device}{" hat seine Primary IPv4 "}{address}{" auf lo, aber kein Interface mit ospf: Niemand kündigt sie an, der Provisioner erreicht das Gerät dort nicht."}</>)
}
pub fn no_way_to_root(device: Html) -> Html {
    html!(<>{device}{" hat ospf, erreicht über seine OSPF-Nachbarn aber kein Gerät mit propagate_default_route und nicht das des Management-Proxys: Sein Ping-Watchdog überwacht nichts. Fehlt eine Verbindung, oder soll er etwas Bestimmtes überwachen, dann das Custom Field watchdog_target setzen (none oder eine IPv4)."}</>)
}
pub fn device_name_taken(device: Html, others: Vec<Html>) -> Html {
    let others = others
        .into_iter()
        .enumerate()
        .map(|(n, other)| html!(<>{if n > 0 { ", " } else { "" }}{other}</>));
    html!(<>{device.clone()}{" heisst wie "}{for others}{": Die Identity unterscheidet sie nicht, ein Gerät, das sich an der Adresse von "}{device}{" mit diesem Namen meldet, gilt als dieses. Eines umbenennen (Menü ⋮ der Geräteseite, „Umbenennen“)."}</>)
}
pub fn watchdog_target_invalid(device: Html, value: &str) -> Html {
    html!(<>{device}{format!(" hat watchdog_target „{value}“, das ist weder leer, none noch eine IPv4: Der Ping-Watchdog überwacht wie ohne das Feld den Parent.")}</>)
}
pub fn wlan_port_on_wifi_board(interface: Html, device_type: &str) -> Html {
    html!(<>{interface}{format!(" heisst wlan…, aber der Gerätetyp „{device_type}“ hat nur Radios des Stacks /interface/wifi: Sie heissen wifi1, wifi2, …. Mit wlan-Ports hält der Generator das Gerät für ein CAP des alten /caps-man und richtet die Radios nicht ein, ohne Fehler.")}</>)
}
pub fn radio_without_role(interface: Html) -> Html {
    html!(<>{interface}{" ist ein Ende eines Wireless Links, hat aber keine RF-Rolle (AP oder Station): Der Provisioner richtet die Funkbrücke nicht ein, das Radio behält seine Konfiguration."}</>)
}
pub fn nat_without_internet(interface: Html) -> Html {
    html!(<>{interface}{" hat nat, aber nicht internet: Die Perimeter-Firewall schützt es trotzdem, in NetBox fehlt das Tag internet."}</>)
}
pub fn internal_firewall_on_ospf(interface: Html, prefix: Html) -> Html {
    html!(<>{prefix}{" hat guest oder protected, aber sein Gateway "}{interface}{" hat ospf: Dort wird ein Router erreicht, den die Regeln abschnitten. Der Provisioner setzt keine, das Netz bleibt offen."}</>)
}
pub fn internal_firewall_tags_differ(interface: Html, prefix: Html, other: Html) -> Html {
    html!(<>{"Die Prefixe des Netzes an "}{interface}{" tragen verschiedene Tags: "}{prefix}{" und "}{other}{". Das Netz bekommt die Regeln jedes Tags, das eines davon hat; beide sollten dieselben haben."}</>)
}
/// `uplink`: the perimeter firewall, else an internal one
pub fn routed_by_cpu(interface: Html, uplink: bool) -> Html {
    let why = if uplink {
        "ist ein Uplink, die Perimeter-Firewall und das Maskieren müssen sehen, was es routet"
    } else {
        "ist das Gateway eines Netzes mit interner Firewall, ihre Regeln müssen sehen, was es routet"
    };
    html!(<>{interface}{format!(" {why}: Seine Switch-Ports routet nicht der Chip, sondern die CPU (L3-Hardware-Offloading dort aus). Das kostet den Router; ein CRS318 brauchte bei 165 Mbit/s etwa ein Drittel seiner CPU statt 1 %.")}</>)
}
pub fn tunnel_end_unreachable(interface: Html, tunnel: Html) -> Html {
    html!(<>{"Die Gegenstelle im Tunnel "}{tunnel}{" baut zu "}{interface}{" auf, aber dessen Termination hat weder outside_ip noch endpoint, und das Gerät hat an lo keine globale IPv6: Sie weiss nicht, wohin, der Tunnel kommt nicht zustande."}</>)
}
/// `address` where the tunnel at `interface` runs from, `prefix` the one of its BGP groups
/// holding it
pub fn tunnel_endpoint_carried(interface: Html, tunnel: Html, address: &str, prefix: &str) -> Html {
    html!(<>{"Der Tunnel "}{tunnel}{" läuft an "}{interface}{" von "}<code>{address}</code>{" aus, doch die Adresse liegt in "}<code>{prefix}</code>{", das BGP durch denselben Tunnel trägt: Die Gegenstelle lernt den Weg dorthin über den Tunnel selbst, und er flattert. Die Adresse gehört in ein Prefix ohne BGP-Gruppe, getaggt tunnel-endpoint: Ohne outside_ip an der Termination gibt der Helfer „Tunnel-Endpunkt“ dem Gerät eine solche an lo; mit outside_ip gehört diese in NetBox auf eine solche Adresse geändert (oder entfernt)."}</>)
}
pub fn tunnel_at_wrong_interface(interface: Html, tunnel: Html) -> Html {
    html!(<>{"Die Termination des Tunnels "}{tunnel}{" hängt an "}{interface}{": Daraus würde der Provisioner den Tunnel machen, darum erzeugt er für das Gerät keine Konfiguration. Sie gehört an ein eigenes Interface vom Typ virtual (etwa gre-<Gegenseite>) mit den Adressen im Tunnel; die Adresse, von der der Tunnel läuft, nimmt der Provisioner von selbst an lo."}</>)
}
/// `role` NetBox's at `interface`, `hub` its device's `vpn_hub`, `other` the other end (none
/// outside NetBox) with its device's
pub fn hub_role_contradicts(
    interface: Html,
    tunnel: Html,
    role: &str,
    hub: Option<i32>,
    other: Option<Html>,
    other_hub: Option<i32>,
) -> Html {
    let value = |hub: Option<i32>| hub.map_or("keins".to_string(), |hub| hub.to_string());
    let why = match other {
        Some(other) if role == "hub" && hub.is_some() => {
            html!(<>{", aber "}{other}{format!(" ist mit vpn_hub {} der stärkere Hub (hier {})", value(other_hub), value(hub))}</>)
        }
        Some(other) if role == "spoke" => {
            html!(<>{format!(", aber sein Gerät ist mit vpn_hub {} der stärkere Hub (", value(hub))}{other}{format!(": {})", value(other_hub))}</>)
        }
        _ => html!({ ", aber sein Gerät hat kein vpn_hub" }),
    };
    html!(<>{"NetBox nennt "}{interface}{" im Tunnel "}{tunnel}{format!(" „{role}“")}{why}{". Der Provisioner folgt vpn_hub: wer aufbaut und wer Routen weitergibt."}</>)
}
pub fn internal_firewall_without_gateway(prefix: Html) -> Html {
    html!(<>{prefix}{" hat guest oder protected, aber kein RouterOS-Gerät hat eine Adresse darin: Kein Gateway setzt Regeln dafür."}</>)
}
pub fn forward_without_router(service: Html, address: Html, site: Html) -> Html {
    html!(<>{service}{" hat forward an "}{address}{", aber seine Site "}{site}{" hat keinen Router mit nat, und keiner mit nat, der die Default-Route verteilt, ist über OSPF mit ihr verbunden: Keine Port-Weiterleitung erreicht die Adresse."}</>)
}
pub fn forward_without_site(service: Html, address: Html) -> Html {
    html!(<>{service}{" hat forward an "}{address}{", aber keine Site: Weder ein Prefix um die Adresse noch das Gerät oder die VM des Service (oder ihr Cluster) hat eine. Keine Port-Weiterleitung erreicht die Adresse."}</>)
}
pub fn forward_port_taken(service: Html, port: &str, router: Html, by: Html) -> Html {
    html!(<>{service}{format!(" bekommt {port} auf ")}{router}{" nicht: Der Port geht dort schon an "}{by}{". Aussen gilt derselbe Port wie innen, jeder nur einmal pro Router."}</>)
}
pub fn forward_incomplete(service: Html) -> Html {
    html!(<>{service}{" hat forward, aber keine Adresse oder keinen Port: Er öffnet nichts."}</>)
}
pub fn vlan_without_group(interface: Html, vlan: Html) -> Html {
    html!(<>{interface}{" hat ein "}{vlan}{" ohne VLAN-Gruppe: Der Provisioner liest es nicht."}</>)
}
/// the link text of a VLAN known only by its NetBox id
pub fn vlan(id: i32) -> String {
    format!("VLAN (NetBox-ID {id})")
}
pub fn mtu_mismatch(interface: Html, mtu: i32, far_end: Html, far_mtu: i32) -> Html {
    html!(<>{"Ungleiche MTU an einem Kabel: "}{interface}{format!(" {mtu}, ")}{far_end}{format!(" {far_mtu}. OSPF kommt dazwischen nicht hoch.")}</>)
}
pub fn ospf_on_one_end(interface: Html, far_end: Html) -> Html {
    html!(<>{interface}{" hat den Tag „ospf“, das andere Ende "}{far_end}{" nicht."}</>)
}
pub fn no_common_subnet(interface: Html, far_end: Html) -> Html {
    html!(<>{interface}{" und "}{far_end}{" sind verkabelt, haben aber keine Adressen im selben Netz."}</>)
}
pub fn address_without_ospf(interface: Html, far_end: Html) -> Html {
    html!(<>{interface}{" und "}{far_end}{" sind verkabelt und im selben Netz, aber ohne „ospf“. Ist es ein Kunden-Port?"}</>)
}
