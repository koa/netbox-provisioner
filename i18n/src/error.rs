//! Scope: The words of every error the UI shows; nothing else.
/// An error the backend reports (`backend::error_info::ErrorInfo`): what [`server`] words.
pub trait Problem {
    /// e.g. `DEVICE_API`
    fn code(&self) -> &str;
    /// the value of param `name`, empty without it
    fn param(&self, name: &str) -> &str;
    /// the backend's English text, for a code not worded here yet
    fn message(&self) -> &str;
}

pub const BROWSER: &str = "Fehler im Browser";
pub const UNREADABLE: &str = "Antwort des Servers nicht lesbar";
pub const SERVER: &str = "Fehler vom Server";
pub const UNREACHABLE: &str = "Server nicht erreichbar";
pub const HEADER: &str = "Ungültiger HTTP-Header";
pub const MISSING_DATA: &str = "Keine Daten";
pub const MISSING_DATA_TEXT: &str = "Der Server hat keine Daten geliefert.";

/// where in the response a GraphQL error is (`path`)
pub fn at(message: &str, path: &str) -> String {
    format!("{message} bei {path}")
}

/// An error the backend reports, by its `code` (`backend::error_info`); a code not worded
/// here yet shows the backend's English `message`.
/// `PORT_IN_BRIDGES`: a port (the VXLAN of a VLAN group) whose VLANs NetBox puts in
/// different bridges, each VLAN with its bridge (`vlans`, `vlanNames`, `bridges`: a line each).
fn port_in_bridges(problem: &impl Problem) -> String {
    let lines = |name| problem.param(name).split('\n');
    let vlans = lines("vlans")
        .zip(lines("vlanNames"))
        .zip(lines("bridges"))
        .map(|((vlan, name), bridge)| {
            let vlan = match (vlan, name) {
                ("", _) => "ohne VLAN".to_string(),
                (vlan, "") => format!("VLAN {vlan}"),
                (vlan, name) => format!("VLAN {vlan} ({name})"),
            };
            match bridge {
                "" => format!("{vlan} ohne Bridge"),
                bridge => format!("{vlan} in {bridge}"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{} müsste Port mehrerer Bridges sein, seine VLANs liegen in NetBox in verschiedenen: \
         {vlans}. Ein Port kann nur in einer Bridge sein: leg diese VLANs in dieselbe Bridge",
        problem.param("port")
    )
}

pub fn server(problem: &impl Problem) -> String {
    let p = |name| problem.param(name);
    match problem.code() {
        "DEVICE_API" => format!("Zugriff auf das Gerät fehlgeschlagen: {}", p("cause")),
        "MISSING_CREDENTIALS" => "Keine Zugangsdaten für das Gerät".into(),
        "APPLY_NOT_ALLOWED" => "Schreiben auf Geräte ist gesperrt (allow_apply)".into(),
        "NOT_ALLOWED" => "Das darf dieser Benutzer nicht".into(),
        "UNKNOWN_DEVICE" => format!("Gerät {} gibt es in NetBox nicht", p("id")),
        "BENCH_PORT_UNKNOWN" => format!(
            "{} ist kein Anschluss der Werkbank (Tag „bench“ in NetBox)",
            p("port")
        ),
        "UNKNOWN_DEVICE_NAME" => format!("Gerät {} gibt es in NetBox nicht (mehr)", p("device")),
        "UNKNOWN_SITE" => format!("Site {} gibt es in NetBox nicht", p("id")),
        "UNKNOWN_INTERFACE" => format!("Interface {} gibt es in NetBox nicht", p("id")),
        "UNKNOWN_TUNNEL" => format!(
            "An Interface {} dieses Geräts endet in NetBox kein GRE-Tunnel",
            p("id")
        ),
        "TUNNEL_EXISTS" => format!(
            "Zwischen den beiden hat NetBox schon den Tunnel „{}“",
            p("tunnel")
        ),
        "WIREGUARD_PORT_TAKEN" => format!(
            "{} hat den WireGuard-Port {} schon für einen anderen Tunnel",
            p("device"),
            p("port")
        ),
        "WIREGUARD_UNREACHABLE" => format!(
            "Die Gegenstelle weiss nicht, wohin: {} hat keinen Tunnel-Endpunkt (und seine Site keinen Pool dafür) und keine globale IPv6 an lo. Einen Namen (DDNS) angeben oder zuerst „Tunnel-Endpunkt“",
            p("device")
        ),
        "WIREGUARD_NEEDS_NAME" => format!(
            "{} ist ohne Namen nur über IPv6 erreichbar, {} hat aber keinen IPv6-Tunnel-Endpunkt, also vielleicht kein IPv6 nach aussen (LTE hinter CGNAT). Einen Namen (DDNS) für {} angeben, oder {} zuerst „Tunnel-Endpunkt“ geben, wo es IPv6 hat",
            p("waiting"),
            p("connecting"),
            p("waiting"),
            p("connecting")
        ),
        "NO_MISPLACED_TUNNEL" => format!(
            "An Interface {} dieses Geräts hängt keine Termination, die dort falsch ist",
            p("id")
        ),
        "INTERFACE_TAKEN" => format!("NetBox hat {} schon", p("interface")),
        "NO_TOPOLOGY" => "NetBox liess sich nicht lesen".into(),
        "TIMEOUT" => format!("Keine Antwort von {}", p("address")),
        "NO_ADDRESS" => format!("{} hat in NetBox keine Adresse", p("device")),
        "PROXY" => format!(
            "Keine Verbindung über den Management-Proxy {}: {}",
            p("address"),
            p("cause")
        ),
        "NO_BOOTSTRAP_PATH" => match p("obstacle") {
            "NO_IPV4_PORT" => format!("{} hat in NetBox keinen Port mit IPv4-Adresse", p("device")),
            "NO_REACHABLE_NEIGHBOR" => "Von keinem Port mit IPv4-Adresse führt ein Kabel zu \
                                        einem erreichbaren Gerät im selben Netz"
                .into(),
            _ => problem.message().into(),
        },
        "CONSOLE" => format!("Konsole: {}", p("cause")),
        "DEVICE_MODEL" => format!("Fehler im Datenmodell des Geräts: {}", p("cause")),
        "MUTATIONS" => format!("Die Änderungen lassen sich nicht berechnen: {}", p("cause")),
        "SCRIPT" => format!("Das Skript lässt sich nicht schreiben: {}", p("cause")),
        "CONSOLE_LOGIN_REFUSED" => format!(
            "Anmeldung über mac-telnet an {} abgelehnt (Werkseinstellung und hinterlegte \
             Zugangsdaten)",
            p("macs")
        ),
        "CONSOLE_NO_ANSWER" => format!(
            "Keine Antwort auf die Anmeldung über mac-telnet an {}",
            p("macs")
        ),
        "SETUP_COMMAND" => format!(
            "Ersteinrichtung fehlgeschlagen bei {}: {}",
            p("command"),
            p("cause")
        ),
        "NEIGHBOR_NO_ANSWER" => format!(
            "{} hat die Verbindung zu {} angenommen, aber das Gerät hat in drei Versuchen \
             nicht auf den Login geantwortet: kommt der Nachbar bis zum API-Dienst (Firewall \
             des Geräts, Route auf {})?",
            p("neighbor"),
            p("address"),
            p("neighbor")
        ),
        "NEIGHBOR_NO_FORWARDING" => format!(
            "{} leitet keine Verbindungen zum Gerät weiter (/ip ssh forwarding-enabled={}); \
             es braucht local, wie es jede generierte Konfiguration hat: {} zuerst anwenden",
            p("neighbor"),
            p("forwarding"),
            p("neighbor")
        ),
        "CONSOLE_SESSION_ENDED" => format!("Die mac-telnet-Sitzung endete vor {}", p("command")),
        "DOWNLOAD" => format!("{} nicht geladen: {}", p("url"), p("cause")),
        "UNKNOWN_RELEASE" => format!("{} nennt keine RouterOS-Version: {}", p("url"), p("answer")),
        "MISSING_DEVICE_STATE" => format!("Das Gerät meldet {} nicht", p("field")),
        "UPLOAD_MISSING" => format!("{} fehlt nach dem Hochladen auf dem Gerät", p("file")),
        "UPLOAD_INCOMPLETE" => format!(
            "{} hat auf dem Gerät {} Bytes statt {}",
            p("file"),
            p("size"),
            p("expected")
        ),
        "UNEXPECTED_AFTER_REBOOT" => match p("firmware") {
            "" => format!(
                "Nach dem Neustart läuft RouterOS {}, nicht was das Update erwartet",
                p("version")
            ),
            firmware => format!(
                "Nach dem Neustart läuft RouterOS {} mit Firmware {firmware}, nicht was das \
                 Update erwartet",
                p("version")
            ),
        },
        "NOT_BACK_AFTER_REBOOT" => "Das Gerät ist nach dem Neustart nicht zurück".into(),
        "REBOOT_NOT_SENT" => {
            "Der Provisioner wurde neu gestartet, bevor er das Gerät neu startete: \
                              Die hochgeladenen Pakete und der Fallback des Updates liegen noch \
                              auf dem Gerät (siehe Geräteseite)"
                .into()
        }
        "UPDATE_FAILED_BEFORE" => format!(
            "Das Update schlug vor dem Neustart des Provisioners fehl: {}",
            p("message")
        ),
        "PANIC" => format!(
            "Interner Fehler im Provisioner (bitte melden): {}",
            p("message")
        ),
        "UPDATE_ROLLED_BACK" => format!(
            "Update zurückgenommen: Das Gerät war nach dem Update nicht erreichbar und läuft \
             wieder mit RouterOS {} von {}",
            p("version"),
            p("partition")
        ),
        "NO_POWER_SUPPLY" => format!("Kein Gerät speist {} über PoE (NetBox)", p("device")),
        "NETINSTALL_IMAGE" => format!("Kein Boot-Kernel für Netinstall: {}", p("cause")),
        "NETINSTALL_SETUP" => format!("Netinstall auf dem Nachbarn: {}", p("cause")),
        "NETINSTALL_TUNNEL" => format!("Tunnel für Netinstall: {}", p("cause")),
        "NETINSTALL_NO_POE" => format!(
            "{} kann PoE an {} nicht schalten: Gerät von Hand neu starten",
            p("device"),
            p("port")
        ),
        "NETINSTALL_TIMEOUT" => format!(
            "Netinstall hat aufgegeben: zu lange nichts mehr ({}, {} Rahmen aus dem Tunnel empfangen)",
            netinstall_stage(p("stage")),
            p("received")
        ),
        "NETINSTALL_NO_SETUP" => format!(
            "Keine Ersteinrichtung aus NetBox für das Gerät an {}: NetBox hat dort kein Gerät mit Adresse am Kabel",
            p("port")
        ),
        "NETINSTALL_BUSY" => format!(
            "Auf {} läuft schon ein Netinstall; es geht einer aufs Mal",
            p("device")
        ),
        "POE_PORT_NOT_FOUND" => format!(
            "{} hat keinen Port {}, an dem es PoE schalten kann",
            p("device"),
            p("port")
        ),
        "LEFTOVER_GONE" => format!(
            "Auf {} liegt das nicht mehr, die Seite ist neu geladen",
            p("device")
        ),
        "LEFTOVER_HELD" => format!(
            "Die Watchdogs von {} hält der laufende Auftrag #{} ausgesetzt; er setzt sie an seinem Ende wieder",
            p("device"),
            p("job")
        ),
        "NO_DOWNGRADE" => format!(
            "Kein Downgrade von RouterOS {} auf {}: nur auf eine ältere Version von RouterOS 7",
            p("running"),
            p("target")
        ),
        "NO_VERSION" => format!("„{}“ ist keine RouterOS-Version", p("version")),
        "NO_UPDATE_FALLBACK" => format!(
            "{} hätte nach einem Update keinen Weg zurück (keine zweite Partition, kein Nachbar, \
             über den es erreichbar bleibt). Nur mit Bestätigung auf der Geräteseite",
            p("device")
        ),
        "OSPF_NEIGHBORS_MISSING" => format!(
            "Nach dem Update fehlen OSPF-Nachbarn, mit denen das Gerät vorher benachbart war: {}. \
             Zurück geht es auf der Geräteseite unter Partitionen",
            p("neighbors")
        ),
        "REFUSED" => format!("Das Gerät lehnt ab: {}", p("cause")),
        "WWW_CA_INVALID" => format!(
            "Die CA für WebFig über HTTPS (www_ca) lässt sich nicht lesen: {}",
            p("cause")
        ),
        "WWW_CERTIFICATE_NOT_ISSUED" => {
            format!("Kein Zertifikat für WebFig ausgestellt: {}", p("cause"))
        }
        "WWW_CERTIFICATE_NOT_IMPORTED" => format!(
            "Das Zertifikat {} kam ohne seinen Schlüssel auf das Gerät",
            p("name")
        ),
        "CANNOT_REPARTITION" => format!(
            "Der Flash lässt sich nicht aufteilen: {} Partitionen, oder der Device-Mode erlaubt keine",
            p("count")
        ),
        "DEVICE_MODE_NOT_CONFIRMED" => {
            "Die Änderung des Device-Mode wurde am Gerät nicht rechtzeitig bestätigt".into()
        }
        "DEVICE_MODE_UNCHANGED" => format!(
            "Das Gerät läuft weiter ohne {} im Device-Mode",
            p("features")
        ),
        "MISSING_DEPENDENCIES" => format!(
            "Änderungen warten aufeinander oder verweisen auf Fehlendes: {}",
            p("cause")
        ),
        "BUSY" => format!("Auf {} läuft schon ein Auftrag", p("device")),
        "BATCH_STOPPED" => format!(
            "Gemeinsames Anwenden abgebrochen: {} ging nicht",
            p("device")
        ),
        "NO_INTERNET" => format!(
            "{} erreicht das Internet nicht über IPv4 und IPv6, nichts wurde angewendet",
            p("device")
        ),
        "BATCH_INCOMPLETE" => format!(
            "Nicht durch: {}; alle Geräte laden die Konfiguration von vorher",
            p("devices")
        ),
        "SCRIPT_NOT_STARTED" => format!(
            "Skript läuft nicht innerhalb von {} s nach dem Start",
            p("seconds")
        ),
        "UNKNOWN_JOB" => format!("Auftrag {} gibt es nicht (mehr)", p("id")),
        "NO_SAVED_JOB" => format!(
            "Für Gerät {} wartet kein gespeicherter Auftrag (mehr)",
            p("device")
        ),
        "CANCELLED" => "Abgebrochen".into(),
        "PING" => format!("Ping fehlgeschlagen: {}", p("cause")),
        "NETBOX_WRITE_NOT_ALLOWED" => "Schreiben in NetBox ist gesperrt (allow_netbox_write, \
            netbox_write_token in der config.yaml)"
            .into(),
        "NETBOX" => format!("NetBox: {}", p("cause")),
        "PLAN_OUTDATED" => "NetBox hat sich seit der Vorschau geändert: bitte den Plan neu \
            ansehen"
            .into(),
        "NETBOX_CHANGED" => format!(
            "NetBox hat sich seit dem Plan geändert ({}): nichts weiter geschrieben",
            p("what")
        ),
        "NO_PREVIEW" | "PREVIEW" => {
            format!("Vorschau nicht möglich: {}", problem.message())
        }
        "NO_FREE_ADDRESS" => format!(
            "Im Pool {} ist keine IPv{}-Adresse mehr frei",
            p("pool"),
            p("version")
        ),
        "NO_HOST_FREE" => format!(
            "NetBox nimmt {} an keinem Interface an, und in seinem Netz ist kein Host mehr frei",
            p("address")
        ),
        "NO_DEVICE_TYPE_ID" => format!(
            "Der Device Type von {} hat in NetBox keine Id: ein Board lässt sich nur an einem \
             Gerät erfassen, das es in NetBox gibt",
            p("device")
        ),
        "BOARD_READ" => format!("Das Board lässt sich nicht erfassen: {}", p("reason")),
        "NO_ROUTE_CHECK" => format!(
            "Keine Adresse vergeben: ob sie im Netz schon belegt ist, lässt sich nicht \
            prüfen ({})",
            p("reason")
        ),
        "NOTHING_TO_UNDO" => format!("Auftrag {} hat nichts in NetBox geschrieben", p("job")),
        "SAME_DEVICE" => format!("Beide Enden sind auf {}", p("device")),
        "NO_ROUTEROS" => format!("Auf {} läuft laut NetBox kein RouterOS", p("device")),
        "PORT_CABLED" => match p("far") {
            "" => format!("{} hat schon ein Kabel", p("port")),
            far => format!("{} hat schon ein Kabel zu {far}", p("port")),
        },
        "PORT_PATCHED" => format!(
            "{} ist auf ein Patch-Panel verkabelt: das Kabel in NetBox von Hand korrigieren, ein \
             direktes Kabel würde die Panels ersetzen",
            p("port")
        ),
        "PORT_IN_BRIDGE" => format!(
            "{} ist Port der Bridge {}: eine Verbindung braucht den Port für sich",
            p("port"),
            p("bridge")
        ),
        "PORT_ADDRESSED" => format!("{} hat schon die Adresse {}", p("port"), p("address")),
        "TAG_MISSING" => format!("Den Tag {} gibt es in NetBox nicht", p("tag")),
        "PRIMARY_ADDRESS" => format!(
            "{} ist die Primary IP von {}: zuerst eine andere Primary IP setzen (Loopback)",
            p("address"),
            p("device")
        ),
        "NOTHING_TO_DISCONNECT" => format!(
            "{} hat in NetBox kein Kabel und keine Adresse aus dem Transfer-Pool mehr",
            p("port")
        ),
        "NO_BRIDGE" => format!("{} ist in keiner Bridge", p("port")),
        "ADDRESS_IN_NETBOX" => format!("NetBox hat {} schon", p("address")),
        "INVALID_ADDRESS" => format!("{} ist keine Adresse mit Länge", p("address")),
        "INVALID_MAC" => format!("{} ist keine MAC-Adresse", p("mac")),
        "NO_DHCP_NETWORK" => format!("{} liegt in keinem DHCP-Netz des Routers", p("address")),
        "NO_CUSTOMER_NET" => format!(
            "{} hat in NetBox kein Kunden-Netz mehr: keine Adresse, kein dhcp und kein VLAN",
            p("interface")
        ),
        "VLAN_ID_TAKEN" => format!(
            "VID {} hat auf dem Gerät schon VLAN {} der Gruppe {}: RouterOS kennt nur die Nummer",
            p("vid"),
            p("vlan"),
            p("group")
        ),
        "VXLAN_IN_BRIDGE" => {
            let bridge = match p("bridge") {
                "" => "der Standard-Bridge".to_string(),
                bridge => format!("Bridge {bridge}"),
            };
            format!(
                "Das VXLAN der Gruppe {} hängt auf dem Gerät an {bridge}, der Port käme in eine andere: ein VXLAN kann nur in einer Bridge sein",
                p("group")
            )
        }
        "PORT_UPLINK" => format!("{} ist ein Uplink (dhcp-client oder nat)", p("port")),
        "PORT_HAS_VLAN" => format!(
            "{} hat VLAN {} schon, untagged und ohne weitere",
            p("port"),
            p("vlan")
        ),
        "NO_SITE" => format!("{} hat in NetBox keine Site", p("device")),
        "NO_DEVICE_NAME" => "Das Gerät braucht einen Namen".to_string(),
        "DEVICE_NAME_TAKEN" => format!("NetBox hat schon ein Gerät {}", p("name")),
        "UNKNOWN_WLAN_GROUP" => {
            format!(
                "WLAN-Gruppe {} gibt es nicht oder sie hat keinen Controller",
                p("id")
            )
        }
        "NO_PLATFORM" => format!("NetBox hat keine Plattform „{}“", p("name")),
        "UNKNOWN_PREFIX" => format!("Prefix {} ist keines der Site des Geräts", p("id")),
        "UNKNOWN_VLAN" => format!("VLAN {} hat das Gerät nicht", p("id")),
        "NETWORK_LENGTH" => format!(
            "Ein /{} passt nicht in {} (länger als das Prefix, höchstens /30)",
            p("length"),
            p("parent")
        ),
        "NOT_ETHERNET" => format!("{} ist laut NetBox kein Ethernet-Port", p("port")),
        "UNKNOWN_WLAN" => "Dieses WLAN gibt es nicht (mehr), oder seine WLAN-Gruppe hat keinen \
            Controller"
            .into(),
        "WLAN_NOT_PERSONAL" => format!(
            "{} hat kein WPA-Passwort; die Sicherheit eines WLANs ändert ein Admin",
            p("ssid")
        ),
        "PSK_INVALID" => "Ein WLAN-Passwort hat 12 bis 63 Zeichen, ohne Umlaute".into(),
        "SSID_INVALID" => {
            "Ein WLAN-Name hat 1 bis 32 Bytes, ohne Leerzeichen am Anfang oder Ende".into()
        }
        "SSID_TAKEN" => format!("Den WLAN-Namen {} hat schon ein anderes WLAN", p("ssid")),
        "NOTHING_TO_CHANGE" => "Es gibt nichts zu ändern".into(),
        "NOT_A_LINK" => format!(
            "{} ist keine Direkt- oder Richtfunkverbindung",
            p("interface")
        ),
        "NAME_MISSING" => format!("Für {} fehlt der neue Name", p("device")),
        "SOCKET_WITHOUT_PORT" => format!(
            "Die Dose {} führt in NetBox zu keinem Switch-Port",
            p("socket")
        ),
        "NO_UPLINK_PORT" => format!(
            "{} hat keinen Port für den Anschluss: keiner führt zum Netz, keiner ist frei",
            p("device")
        ),
        "DEVICE_AT_PORT" => format!(
            "An diesem Port ist {} angebunden: Häng es zuerst ab, dann geht ein Netz",
            p("device")
        ),
        "UNKNOWN_LOCATION" => format!("Location {} gibt es in NetBox nicht", p("id")),
        "OTHER_CREDENTIALS" => format!(
            "In diesem Raum bekäme {} andere Zugangsdaten; der Provisioner käme nicht mehr darauf",
            p("device")
        ),
        "CUT_OFF" => format!(
            "Danach wäre {} nicht mehr erreichbar; schliesse es an einem anderen Port an",
            p("device")
        ),
        "NOT_OWNED" => {
            let what = match p("what") {
                "RESIDENT" => "Anwohner",
                "DEVICE" => "Gerät",
                "PORT" => "Port",
                "SOCKET" => "Dose",
                "VLAN" => "Netz",
                "WLAN" => "WLAN",
                "LOCATION" => "Raum",
                other => other,
            };
            format!("Das gehört nicht dir: {what} {}", p("id"))
        }
        "FOREIGN_DEVICE_AT_PORT" => format!(
            "Dort hängt {}, das nicht dir gehört; das ändert ein Admin",
            p("device")
        ),
        "TWO_DEVICES_AT_PORT" => {
            "Zwei Geräte sollen an denselben Port: es passt nur ein Kabel hinein".to_string()
        }
        "FOREIGN_DEVICE_BEHIND" => format!(
            "An diesem Gerät hängt {}, das nicht dir gehört: es wäre danach weg",
            p("device")
        ),
        "FOREIGN_DEVICE_CUT_OFF" => format!(
            "Danach wäre {} eines anderen nicht mehr erreichbar; das ändert ein Admin",
            p("device")
        ),
        "NO_SINGLE_RADIO" => format!(
            "{} hat in NetBox keinen oder mehrere Funk-Ports: eine Funkbrücke hat genau einen",
            p("device")
        ),
        "RADIO_UNPAIRED" => format!(
            "{} hat auf der anderen Brücke kein Gegenstück: keinen Wireless Link dorthin und \
             keinen Funk-Port gleichen Namens",
            p("port")
        ),
        "NO_ROUTER_PORT" => format!(
            "{} ist mit keinem Router verkabelt: den Router-Port wählen",
            p("device")
        ),
        "WIRELESS_LINK_ELSEWHERE" => match p("far") {
            "" => format!("{} hat schon einen Wireless Link", p("port")),
            far => format!("{} hat schon einen Wireless Link zu {far}", p("port")),
        },
        "PSK_UNREADABLE" => format!(
            "Der Wireless Link an {} ist verschlüsselt, NetBox gibt seinen PSK aber nicht \
            heraus (Rechte des API-Tokens)",
            p("port")
        ),
        "NETWORK_TOO_SMALL" => format!(
            "{} hat keinen Platz für {} Adressen (zwei Router, zwei Brücken)",
            p("net"),
            p("ends")
        ),
        "NAME_TAKEN" => format!("{} hat schon ein Interface {}", p("device"), p("name")),
        "WRONG_DEVICE" => format!(
            "An {} antwortet {}, ein anderes Gerät in NetBox, nicht {}: Adresse doppelt \
             vergeben oder ein DHCP-Client noch aktiv?",
            p("address"),
            p("other"),
            p("device")
        ),
        "WATCHDOG_NOT_SUSPENDED" => format!(
            "Der Watchdog von {} liess sich nicht aussetzen ({}): kein Update gestartet",
            p("device"),
            p("cause")
        ),
        "NO_PARENT" => "Ein IPv4- oder IPv6-Prefix wählen, aus dem das Netz kommt".into(),
        "DHCP_RANGE_WITHOUT_DHCP" => "Eine DHCP-Range braucht ein IPv4-Netz mit DHCP-Server".into(),
        "DHCP_RANGE_OUTSIDE" => format!(
            "DHCP-Range {} bis {} liegt nicht zwischen dem Gateway und dem Ende eines /{}",
            p("first"),
            p("last"),
            p("length")
        ),
        "NO_DHCP_ROLE" => "NetBox hat keine IP-Range-Rolle mit Slug dhcp".into(),
        "NO_FREE_NETWORK" => format!("In {} ist kein /{} mehr frei", p("parent"), p("length")),
        "NO_ROUTERBOARD" => "Das Gerät meldet kein RouterBOARD".into(),
        "NO_PREFIX" => format!(
            "DHCP-Server auf {} (Tag dhcp): NetBox hat kein Prefix {}, aus dem der Pool käme",
            p("interface"),
            p("net")
        ),
        "NO_PORTS" => format!(
            "Das Board {} ist im Provisioner nicht beschrieben (hw_facts.rs): seine Ports sind unbekannt",
            p("model")
        ),
        "BOARD_PROFILE_INVALID" => format!(
            "Das Board-Profil des Device Types {} ist ungültig, darum wird nichts erzeugt: {}. \
             Es wird vom Provisioner geschrieben, nicht von Hand: neu erfassen",
            p("device_type"),
            p("error")
        ),
        "PORT_NOT_FOUND" => format!("Port {} aus NetBox gibt es auf dem Gerät nicht", p("port")),
        "PORTS_MOVED" => format!(
            "RouterOS meldet für Ports andere Werksnamen (default-name), als sie hatten, als der \
             Provisioner sie benannte: {}. Umbenennen nach den Werksnamen legte Namen, Adressen \
             und Bridges auf andere Buchsen, darum wird nichts erzeugt. Am Gerät klären, an \
             welcher Buchse welches Kabel steckt",
            p("ports")
        ),
        "MISSING_PACKAGE" => format!(
            "RouterOS-Paket {} fehlt (ein RouterOS-Update installiert es)",
            p("package")
        ),
        "NO_CONTROLLER" => format!(
            "{} ist AP einer Wireless LAN Group, deren Controller keine Loopback-Adresse hat",
            p("device")
        ),
        "BGP_WITHOUT_ADDRESS" => format!(
            "Der BGP-Tunnel an {} hat in NetBox keine IPv4 im selben Netz wie sein anderes Ende",
            p("interface")
        ),
        "BGP_WITHOUT_ASN" => format!(
            "Die BGP-Sitzung an {} hat keine ASN: die der Site in NetBox, oder bei einer \
             Gegenstelle ausserhalb NetBox das Custom Field bgp_remote_asn der Termination",
            p("interface")
        ),
        "NO_BGP_INSTANCES" => format!(
            "NetBox hat eine BGP-Sitzung an {}, aber das Gerät kennt keine BGP-Instanzen \
             (RouterOS 7.20 oder neuer)",
            p("interface")
        ),
        "BGP_UNREADABLE" => format!(
            "NetBox hat eine BGP-Sitzung an {}, aber das BGP auf dem Gerät lässt sich nicht \
             lesen (wohl ein Eintrag von Hand, den der Provisioner nicht kennt): {}",
            p("interface"),
            p("reason")
        ),
        "WIREGUARD_WITHOUT_PORT" => format!(
            "Der WireGuard-Tunnel an {} hat in NetBox keine Tunnel-ID, seinen Port",
            p("interface")
        ),
        "NO_WIREGUARD_SECRET" => format!(
            "NetBox hat einen WireGuard-Tunnel an {}, aber die Einstellung wireguard_secret \
             fehlt: ohne sie erzeugt der Provisioner keine Schlüssel",
            p("interface")
        ),
        "GRE_WITHOUT_OUTSIDE_IP" => format!(
            "Der GRE-Tunnel an {} braucht an beiden Enden eine IPv6: die outside_ip der \
             Termination, sonst genau eine globale IPv6 an lo des Geräts",
            p("interface")
        ),
        "GRE_OUTSIDE_WITHOUT_INTERFACE" => format!(
            "Der GRE-Tunnel an {0} hat nur eine Termination, die Gegenstelle liegt ausserhalb \
             NetBox: GRE6 und IPsec richtet man darum auf dem Gerät von Hand ein. Das \
             GRE6-Interface dafür fehlt auf dem Gerät oder heisst anders; es muss {0} heissen",
            p("interface")
        ),
        "TUNNEL_AT_WRONG_INTERFACE" => format!(
            "Die Termination des Tunnels „{}“ hängt in NetBox an {}. Sie gehört an ein eigenes \
             Interface vom Typ virtual (etwa gre-<Gegenseite>) mit den Adressen im Tunnel. Von \
             lo nimmt der Provisioner von selbst die Adresse, über die der Tunnel läuft",
            p("tunnel"),
            p("interface")
        ),
        "IPSEC_UNSUPPORTED" => format!(
            "Das IPsec-Profil des Tunnels an {} verlangt {}, was RouterOS so nicht kann",
            p("interface"),
            p("value")
        ),
        "IPSEC_UNREADABLE" => format!(
            "NetBox hat einen GRE-Tunnel an {}, aber GRE6 und IPsec auf dem Gerät lassen sich \
             nicht lesen (wohl ein Eintrag von Hand, den der Provisioner nicht kennt): {}",
            p("interface"),
            p("reason")
        ),
        "NO_IPSEC_SECRET" => format!(
            "NetBox hat einen GRE-Tunnel mit IPsec an {}, aber die Einstellung wireguard_secret \
             fehlt: aus ihr leitet der Provisioner den Pre-Shared Key ab",
            p("interface")
        ),
        "PORT_IN_BRIDGES" => port_in_bridges(problem),
        "NO_ADDRESS_ON_PREFIX" => format!("Prefix {} hat in NetBox kein Netz", p("prefix")),
        "NO_AP_MGMT_INTERFACE" => "Kein Management-Interface für den AP festgelegt".into(),
        "AMBIGUOUS_VLAN_IDS" => "Mehrere VLANs derselben Bridge haben auf dem Gerät dieselbe \
                                 VID: RouterOS kennt nur die Nummer"
            .into(),
        "VLAN_LOOP" => format!(
            "VLAN {} geht über das VXLAN seiner Gruppe und zugleich über das Kabel von {} zu {}: \
             das gäbe eine Schleife",
            p("vlan"),
            p("interface"),
            p("farEnd")
        ),
        "NETWORKS_ON_VLAN" => format!(
            "VLAN {} verbände mehrere IP-Netze in einer L2-Domäne: {}",
            p("vlan"),
            p("networks")
        ),
        "DHCP_SERVERS_ON_VLAN" => format!(
            "VLAN {} hätte mehrere DHCP-Server in einer L2-Domäne: {}",
            p("vlan"),
            p("servers")
        ),
        "NO_VTEP_ADDRESS" => format!(
            "Das Gerät hat Ports am VXLAN {}, aber keine primäre IPv4-Adresse als VTEP",
            p("vxlan")
        ),
        "CHANNEL_WIDTH" => format!(
            "Kanalbreite {} MHz kann ein wireless-Radio nicht",
            p("width")
        ),
        "NO_RADIO_PROFILE" => format!(
            "Radio {} hat eine RF-Rolle, aber das Board hat kein Profil für Richtfunk \
             (hw_facts.rs)",
            p("radio")
        ),
        "NO_WIRELESS_LINK" => format!(
            "Radio {} hat eine RF-Rolle, ist aber kein Ende eines Wireless Links",
            p("radio")
        ),
        "NO_PSK" => format!(
            "Wireless Link {} ist verschlüsselt, NetBox gibt aber keinen PSK heraus",
            p("link")
        ),
        "NO_COUNTRY" => format!(
            "{} hat ein Radio, aber seine Site keine Region (Land) und sein Link kein rf_country",
            p("device")
        ),
        "UNKNOWN_COUNTRY" => format!(
            "Für die Region {} kennt RouterOS kein Land: rf_country am Wireless Link setzen",
            p("region")
        ),
        "FREQUENCY_MODE" => format!("Unbekannter rf_frequency_mode {}", p("mode")),
        "WLAN_VLANS_UNTAGGED" => format!(
            "Die WLANs der Wireless LAN Group von {} haben verschiedene VLANs, die seine \
             802.11ac-Radios (wifi-qcom-ac) nicht taggen können: in NetBox die Radios des alten \
             CAPsMAN geben (wlan1, wlan2 statt wifi1, wifi2)",
            p("device")
        ),
        "MTU_MISMATCH" => format!(
            "{} hat MTU {}, das andere Ende des Kabels, {}, {}: OSPF braucht auf beiden dieselbe",
            p("port"),
            p("mtu"),
            p("farEnd"),
            p("farMtu")
        ),
        "SPEED_NOT_SUPPORTED" => format!(
            "{} hat in NetBox eine Geschwindigkeit, die nur Ethernet-Ports fest bekommen",
            p("port")
        ),
        "SPEED_NEEDS_CABLE_TYPE" => format!(
            "{} läuft in NetBox fest mit {}: sein Kabel braucht einen Typ (DAC, Glasfaser oder \
             Kupfer), RouterOS nennt die Geschwindigkeit mit dem Medium",
            p("port"),
            p("speed")
        ),
        "UNKNOWN_SPEED" => format!(
            "{} läuft in NetBox fest mit {}: dafür hat RouterOS an diesem Port mit diesem \
             Kabeltyp keine Geschwindigkeit",
            p("port"),
            p("speed")
        ),
        "SPEED_NOT_ON_PORT" => format!(
            "{} läuft in NetBox fest mit {}, das bietet das Board an diesem Port nicht",
            p("port"),
            p("speed")
        ),
        "SPEED_MISMATCH" => {
            let far = match p("farSpeed") {
                "" => "handelt die Geschwindigkeit aus".to_string(),
                speed => format!("läuft mit {speed}"),
            };
            format!(
                "{} läuft in NetBox fest mit {}, das andere Ende des Kabels, {}, {far}: ohne \
                 dieselbe feste Geschwindigkeit an beiden Enden kommt kein Link",
                p("port"),
                p("speed"),
                p("farEnd")
            )
        }
        "MTU_NOT_SUPPORTED" => format!(
            "{} hat in NetBox eine MTU, die nur Ethernet-Ports und wlan-Radios bekommen",
            p("port")
        ),
        _ => problem.message().into(),
    }
}

/// What a status the server answers instead of a result means: `401` and `403` come from
/// the token check (`binary`; the server log has the reason). A user the token names but who
/// may not call a field gets `NOT_ALLOWED` in the answer instead.
pub fn refused(status: u16) -> String {
    match status {
        401 => "Nicht angemeldet: bitte neu anmelden".into(),
        403 => "Kein Zugriff: Anmeldung abgelehnt".into(),
        status => format!("Server antwortet {status}"),
    }
}

/// Where a Netinstall stood (`NETINSTALL_TIMEOUT`, the backend's `server::Stage`).
fn netinstall_stage(stage: &str) -> &str {
    match stage {
        "WaitingForBoot" => "keine BOOTP-Anfrage des Geräts",
        "Booting" => "beim Laden des Boot-Kernels über TFTP",
        "Starting" => "Boot-Kernel geladen, das Gerät meldet sich nicht",
        "WaitingForPackages" => "beim Herunterladen der Pakete",
        "Installing" => "beim Übertragen der Pakete",
        "Done" => "nach der Installation",
        other => other,
    }
}
