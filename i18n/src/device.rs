//! Scope: The texts of the device page; not those of a card with a module of its own.
pub const BOARD: &str = "Board";
/// the board reported isn't the device's NetBox device type
pub fn other_device_type(netbox: &str) -> String {
    format!("NetBox hat als Device Type „{netbox}“: in NetBox korrigieren")
}
pub const CONNECTED: &str = "Verbunden mit";
/// the device the connection reached (`access.connected`)
pub fn connected(address: &str, neighbor: Option<&str>, identity: &str) -> String {
    match neighbor {
        Some(neighbor) => format!("„{identity}“ an {address}, über {neighbor}"),
        None => format!("„{identity}“ an {address}"),
    }
}
/// before the neighbor a connection goes through, which follows as a link
pub const VIA: &str = ", über ";
/// which kind of way the connection went; `kept`: the address kept for the device
pub fn access_way(way: &str, kept: bool) -> String {
    match kept {
        true => format!("({way}, gemerkt: jeder Zugriff nimmt sie, bis die primäre IP antwortet)"),
        false => format!("({way})"),
    }
}
pub const WAY_PRIMARY: &str = "primäre IP";
pub const WAY_NETBOX: &str = "Adresse aus NetBox";
pub const WAY_MANUAL: &str = "eingetragene Adresse";
pub const WAY_NEIGHBOR: &str = "Tunnel über den Nachbarn";
pub const FORGET_ADDRESS: &str = "vergessen";
pub const INTERNAL_FIREWALL: &str = "Interne Firewall";
/// why the head names it
pub const INTERNAL_FIREWALL_COST: &str = "Für die Regeln dieser Netze verfolgt der Router \
    Verbindungen (Connection Tracking): Das kostet ihn Leistung.";
/// a network the device filters as its gateway, by the gateway's interface
pub fn gateway_firewall(interface: &str, guest: bool, protected: bool) -> String {
    let kind = match (guest, protected) {
        (true, true) => "Gäste, geschützt",
        (true, false) => "Gäste",
        _ => "geschützt",
    };
    format!("{interface} ({kind})")
}
pub fn other_identity(identity: &str, name: &str) -> String {
    format!(
        "Das Gerät heisst „{identity}“, nicht „{name}“: vor dem Anwenden prüfen, ob es das \
         richtige ist (nach der Ersteinrichtung heisst es noch wie ab Werk)"
    )
}
/// an identity of another device, confirmed by an admin as this one (E43)
pub fn confirmed_identity(identity: &str, name: &str) -> String {
    format!(
        "Das Gerät meldet sich noch als „{identity}“, ein Admin hat es als „{name}“ bestätigt. \
         Das automatische Rollout lässt es aus: von Hand anwenden, dann heisst es „{name}“"
    )
}
pub const ROUTEROS: &str = "RouterOS";

/// a job of `device` working through this one
pub fn job_through(device: &str) -> String {
    format!(
        "Die Ersteinrichtung von {device} läuft über dieses Gerät; bis sie endet, nimmt es keinen \
        Auftrag an."
    )
}
pub const CHANGES: &str = "Änderungen";
pub const RELOAD: &str = "Neu laden";
/// the label beside the device's name in its head
pub const STATE_RUNNING: &str = "Auftrag läuft";
pub const STATE_PENDING: &str = "Änderungen offen";
/// the head's ⋮ and its entries
pub const MORE_ACTIONS: &str = "Weitere Aktionen";
pub const CHANGE_ACCESS: &str = "Zugang ändern …";
pub const ROUTEROS_ACTIONS: &str = "Update, Neustart …";
/// the head's facts
pub const SITE: &str = "Site";
/// the tabs below the head
pub const TAB_OVERVIEW: &str = "Übersicht";
pub const TAB_PORTS: &str = "Ports";
pub const TAB_CONNECTIONS: &str = "Verbindungen";
pub const TAB_NETS: &str = "Netze";
pub const TAB_WIFI: &str = "WLAN";
pub const TAB_VPN: &str = "Tunnel";
pub const TAB_CHANGES: &str = "Abweichung";
pub const TAB_SOFTWARE: &str = "Software";
pub const TAB_HISTORY: &str = "Verlauf";

/// The card of the last state on the overview (`components::device::last_state`), from the
/// server's snapshot: there at once, with its age.
pub const LAST_STATE: &str = "Letzter Stand";
pub const LAST_STATE_NONE: &str = "Noch nie gelesen: der Provisioner liest ein Gerät für die \
    Karte, den Zustand und die Metriken.";
pub const LAST_REACHED: &str = "Erreicht";
pub const LAST_ROUTEROS: &str = "RouterOS";
pub const LAST_BOARD: &str = "Board";
pub const LAST_UPTIME: &str = "Läuft seit";
pub const LAST_CPU: &str = "CPU";
pub const LAST_MEMORY: &str = "RAM frei";
pub const LAST_DISK: &str = "Disk frei";
/// reached when read `ago` (`vor 2 min`)
pub fn last_reached(ago: &str) -> String {
    format!("ja, {ago}")
}
/// not reached when read `ago`, last reached `reached_ago` if ever
pub fn last_not_reached(ago: &str, reached_ago: Option<&str>) -> String {
    match reached_ago {
        Some(reached) => format!("nein ({ago}), zuletzt erreicht {reached}"),
        None => format!("nein ({ago}), bisher nie"),
    }
}
/// the figures are as of the last reach, `ago`
pub fn as_of_reach(ago: &str) -> String {
    format!("Werte von {ago}")
}
/// while the part of a view that needs the device is read
pub const READING_DEVICE: &str = "Gerät wird gelesen";
/// when the device was read for what the page shows (`generateCfg.age`, as the local time)
pub fn as_of(time: &str) -> String {
    format!("Stand {time}")
}
/// the card with RouterOS, device mode and partitions
pub const DEVICE: &str = "Gerät";
pub const APPLY: &str = "Anwenden";

pub const LOCKED: &str = "Schreiben auf Geräte ist gesperrt";
pub const LOCKED_BEFORE: &str = "Anwenden, Ersteinrichtung, Update und Neustart gibt erst ";
pub const LOCKED_AFTER: &str = " in der config.yaml des Provisioners frei.";

pub const ADJUST_PACKAGES: &str = "Pakete anpassen";
pub const UP_TO_DATE: &str = " aktuell";
pub const NO_WAY_BACK_TITLE: &str = "Kein Weg zurück nach einem Update";
pub const NO_WAY_BACK: &str = "Das Gerät hat keine zweite Partition mit dem laufenden RouterOS, \
    und kein Nachbar erreicht es, wenn es nach dem Update nicht ins Netz zurückfindet. Geht dabei \
    etwas schief, muss jemand vor Ort hin.";
pub const UPDATE_WITHOUT_WAY_BACK: &str = "Trotzdem ohne Weg zurück aktualisieren";
pub const WATCHDOG_TITLE: &str = "Watchdogs, die während des Updates auslösen können";
/// a device watching an address the update may cut off; `supplier`: it powers this one
pub fn watchdog_watching(device: &str, supplier: bool, address: &str) -> String {
    if supplier {
        format!(
            "{device} speist dieses Gerät über PoE und überwacht {address}. Ist die Adresse \
            nur über dieses Gerät erreichbar, startet {device} während des Updates neu und \
            schaltet ihm mitten in der Installation den Strom ab."
        )
    } else {
        format!(
            "{device} überwacht {address} auf dem Weg über dieses Gerät und startet neu, wenn \
            das Update länger dauert als sein ping-timeout."
        )
    }
}
/// a port powering this device, power cycling it when it doesn't answer
pub fn watchdog_poe_ping(device: &str, port: &str, address: &str) -> String {
    format!(
        "{device} schaltet {port} aus und wieder ein, wenn {address} nicht antwortet: dauert \
        die Installation zu lange, verliert dieses Gerät mittendrin den Strom."
    )
}
pub fn watchdog_unread(device: &str, problem: &str) -> String {
    format!("Watchdog von {device} nicht lesbar: {problem}")
}
pub const SUSPEND_WATCHDOGS: &str = "Watchdogs während des Updates aussetzen (danach wieder \
    hergestellt; ein Scheduler auf jedem Gerät tut es nach 2 h selbst, falls der Provisioner \
    nicht dazu kommt)";
pub const REBOOT: &str = "Neu starten";
pub const REBOOT_NOW: &str = "Jetzt neu starten";
pub const REBOOT_CONFIRM: &str =
    "Das Gerät und was es über PoE versorgt, ist während des Neustarts weg. ";

pub const POWER_CYCLE: &str = "Strom aus und ein";
pub const POWER_CYCLE_NOW: &str = "Jetzt Strom aus und ein";
pub fn power_cycle_confirm(supplier: &str, port: &str) -> String {
    format!(
        "{supplier} schaltet PoE an {port} für einige Sekunden aus: ein Kaltstart dieses Geräts \
         und von allem, was es weiter versorgt. "
    )
}

pub const DEVICE_MODE: &str = "Device-Mode";
pub const PARTITIONS: &str = "Partitionen";
pub const PARTITIONS_SPLIT: &str = "In zwei Partitionen aufteilen";
pub const PARTITIONS_NOW: &str = "Jetzt aufteilen";
pub const PARTITIONS_CONFIRM: &str = "Das Gerät formatiert den Flash neu und startet neu; laut \
    MikroTik bleibt nur die laufende Partition erhalten. Das Gerät und was es über PoE versorgt, \
    ist währenddessen weg. ";

/// one partition, e.g. `part0: RouterOS v7.23.8 …, 128 MiB, läuft`
pub fn partition(name: &str, version: &str, size_mib: i32, active: bool, running: bool) -> String {
    let mut text = format!(
        "{name}: {}, {size_mib} MiB",
        if version.is_empty() { "leer" } else { version }
    );
    if running {
        text.push_str(", läuft");
    } else if active {
        text.push_str(", startet beim nächsten Neustart");
    }
    text
}
pub fn partition_boot(name: &str) -> String {
    format!("Von {name} starten")
}
pub const PARTITION_BOOT_NOW: &str = "Jetzt starten";
pub const PARTITION_BOOT_CONFIRM: &str = "Das Gerät startet neu mit dem RouterOS und der \
    Konfiguration auf dieser Partition. Das Gerät und was es über PoE versorgt, ist \
    währenddessen weg. ";
pub const DEVICE_MODE_ADJUST: &str = "Device-Mode anpassen";
pub const DEVICE_MODE_NOW: &str = "Jetzt anpassen";
pub const DEVICE_MODE_CONFIRM: &str = "Danach verlangt das Gerät eine Bestätigung vor Ort: den Knopf \
    am Gerät drücken oder den Strom kurz unterbrechen. Das Gerät und was es über PoE versorgt, \
    startet dabei neu. ";

/// the features the provisioner needs that are off
pub fn device_mode_missing(features: &[String]) -> String {
    format!("; fehlt: {}", features.join(", "))
}

pub const UNREACHABLE: &str = "Gerät nicht erreichbar";
/// it answered with the name of another device in NetBox (`WRONG_DEVICE`)
pub fn confirm_identity_hint(identity: &str) -> String {
    format!(
        "Wurden die Namen getauscht und hat NetBox keine Seriennummer dafür, meldet es sich bis \
         zum Anwenden als „{identity}“. Ist es das richtige Gerät, bestätigen: Das gilt, bis es \
         sich anders meldet; das automatische Rollout lässt es bis dahin aus"
    )
}
pub const CONFIRM_IDENTITY: &str = "Ist das richtige Gerät";
pub const UNREACHABLE_HINT: &str = "Mit einer anderen Adresse oder anderen Zugangsdaten versuchen:";
pub const NOT_GENERATED: &str = "Keine Konfiguration erzeugt";
/// the generator failed without saying why (its error comes with the answer otherwise)
pub const NOT_GENERATED_UNKNOWN: &str = "Der Provisioner hat keinen Grund mitgeteilt.";
pub const IN_LINE: &str = "Gerät entspricht NetBox";
pub const PREVIOUS_PASSWORD: &str = "Das Gerät hat noch das vorherige Passwort";
pub const WWW_CERTIFICATE_NEEDED: &str = "WebFig über HTTPS braucht ein Zertifikat";
pub const WWW_CERTIFICATE_NEEDED_HINT: &str = "Anwenden stellt es von der CA aus und legt es zuerst \
     an, mit den Zwischenzertifikaten bis zur Root-CA; danach schaltet die Konfiguration www-ssl ein \
     und www (HTTP) aus.";
pub const PREVIOUS_PASSWORD_HINT: &str =
    "Anwenden setzt am Schluss das aktuelle, über die API; im Skript steht es nicht.";

pub fn update_to(version: &str) -> String {
    format!("Auf {version} aktualisieren")
}

pub const LOG: &str = "Log des Geräts";
pub fn log_entries(count: usize) -> String {
    format!("Die letzten {count} Einträge")
}

pub const DOWNGRADE: &str = "Downgrade";
pub const DOWNGRADE_PLACEHOLDER: &str = "ältere Version, z. B. 7.20.8";
pub const DOWNGRADE_NOW: &str = "Jetzt downgraden";
pub fn downgrade_to(version: &str) -> String {
    format!("Auf {version} downgraden")
}
pub fn downgrade_confirm(version: &str) -> String {
    format!(
        "Die Pakete von RouterOS {version} werden hochgeladen, dann startet das Gerät damit neu; \
         es und was es über PoE versorgt, ist dabei weg. Die Konfiguration bleibt, was erst neuere \
         Versionen kennen, kann {version} verwerfen. "
    )
}

pub fn packages(installed: &[String], wanted: &[String]) -> String {
    format!(
        " (Pakete: {}; nach dem Update: {})",
        installed.join(", "),
        wanted.join(", ")
    )
}

/// what the channel select shows, e.g. `stable: 7.20.8`
pub fn channel(name: &str, newest: &str) -> String {
    format!("{name}: {newest}")
}

/// The initial setup over MAC-Telnet from a neighbor (`bootstrapPlan`).
pub mod setup {
    pub const IDENTITY: &str = "Identity";
    pub const BOARD: &str = "Board";
    pub const ROUTEROS: &str = "RouterOS";
    pub const MAC: &str = "MAC";
    pub const PORT: &str = "Port";
    pub const MAC_PLACEHOLDER: &str = "MAC-Adresse";
    pub const WITH_MAC: &str = "Mit dieser MAC einrichten";

    pub fn plan(neighbor: &str, neighbor_port: &str, port: &str, address: &str) -> String {
        format!(
            "Ersteinrichtung: {neighbor} öffnet an {neighbor_port} MAC-Telnet zum gewählten Gerät, meldet sich an, setzt das Passwort und gibt dessen {port} die Adresse {address}."
        )
    }

    pub const RESCUE: &str = "Auch zur Rettung eines Geräts, das nach einem Update seine Adresse \
        verloren hat: Es meldet sich mit seinen Zugangsdaten an, bekommt nur die Adresse, die API \
        und eine Firewall-Regel für den Nachbarn, der Rest seiner Konfiguration bleibt.";

    pub fn searching(neighbor: &str, port: &str) -> String {
        format!(" {neighbor} sucht Geräte an {port} …")
    }

    pub fn search_failed(neighbor: &str, error: &str) -> String {
        format!("{neighbor} kann nicht nach Geräten suchen: {error}")
    }

    pub fn nothing_found(neighbor: &str, port: &str) -> String {
        format!("{neighbor} sieht an {port} kein Gerät.")
    }

    pub fn set_up_as(name: &str) -> String {
        format!("Als {name} einrichten")
    }

    pub fn impossible(problem: &str) -> String {
        format!("Keine Ersteinrichtung möglich: {problem}")
    }
}

/// The warnings of `generateCfg` (`ApplyWarning`), before applying.
pub mod warning {
    /// a kind of warning this page doesn't know yet (an older page than the provisioner)
    pub const UNKNOWN: &str = "Eine Warnung, die diese Seite noch nicht kennt: neu laden.";
    /// `port` (with `default_name` where it is named otherwise) loses its PoE out
    pub fn poe_cut(port: &str, default_name: &str) -> String {
        let port = if port == default_name {
            port.to_string()
        } else {
            format!("{port} ({default_name})")
        };
        format!("Soll der Strom an {port} wirklich abgeschaltet werden?")
    }

    /// the board's radios run with `package`
    pub fn cap_off_outside_wlan_group(package: &str) -> String {
        let table = if package == "wireless" {
            "/interface wireless"
        } else {
            "/interface wifi"
        };
        format!(
            "Das Gerät ist in NetBox in keiner WLAN-Gruppe und nutzt keinen seiner Funk-Ports: \
             sein CAP ({table} cap) ist danach aus, es sendet kein WLAN. Für einen Access Point \
             die WLAN-Gruppe in NetBox ergänzen."
        )
    }

    /// a watchdog's address (`port`'s power cycling, else the ping watchdog) that doesn't
    /// answer from the device
    pub fn watch_target_silent(address: &str, port: Option<&str>, device: &str) -> String {
        let watchdog = match port {
            Some(port) => format!("Der PoE-Watchdog an {port}"),
            None => "Der Ping-Watchdog".to_string(),
        };
        let device = if device.is_empty() {
            String::new()
        } else {
            format!(" ({device})")
        };
        format!(
            "{watchdog} soll {address}{device} überwachen, aber die Adresse antwortet vom Gerät \
             aus nicht: er bleibt, wie er ist, bis sie antwortet (ein Gerät ohne erstes \
             Anwenden hat noch keine Loopback)."
        )
    }

    /// clients of the plain API outside `api_networks`, connected now
    pub fn api_clients_outside(clients: &[impl AsRef<str>]) -> String {
        let clients = clients
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "Die API (Port 8728) soll nur noch aus api_networks antworten, aber gerade ist sie \
             auch mit {clients} verbunden, darunter vielleicht der Provisioner selbst: sie bleibt, \
             wie sie ist, bis api_networks diese Adressen enthält."
        )
    }

    /// What keeps the OSPF credentials of a segment (`OspfAuthDoubt`).
    pub enum OspfDoubt<'a> {
        EndsOutside(&'a [String]),
        EndNotOspf {
            address: &'a str,
            device: Option<&'a str>,
        },
        ForeignNeighbor {
            device: &'a str,
            router_id: &'a str,
        },
        NeighborMissing {
            device: &'a str,
            missing: &'a str,
        },
        Unknown,
    }

    /// the OSPF credentials of the segment at `port` stay, though they aren't the
    /// provisioner's
    pub fn ospf_auth_kept(port: &str, network: &str, doubt: OspfDoubt) -> String {
        let doubt = match doubt {
            OspfDoubt::EndsOutside(devices) => format!(
                "nicht im selben Anwenden: {}; gemeinsam mit ihnen anwenden",
                devices.join(", ")
            ),
            OspfDoubt::EndNotOspf {
                address,
                device: Some(device),
            } => format!("NetBox hat {address} an {device}, dort ist aber kein OSPF-Ende"),
            OspfDoubt::EndNotOspf {
                address,
                device: None,
            } => format!("NetBox hat {address} im Segment, dort ist aber kein OSPF-Ende"),
            OspfDoubt::ForeignNeighbor { device, router_id } => {
                format!("{device} hat dort einen fremden OSPF-Nachbarn ({router_id})")
            }
            OspfDoubt::NeighborMissing { device, missing } => {
                format!("{device} sieht {missing} dort nicht als OSPF-Nachbarn")
            }
            OspfDoubt::Unknown => "unbekannter Grund".into(),
        };
        format!(
            "Der OSPF-Schlüssel an {port} ({network}) bleibt, wie er ist: {doubt}. Er wechselt \
             nur, wenn alle Enden des Segments gemeinsam angewendet werden und nichts im \
             Zweifel ist; haben die Enden verschiedene Schlüssel, repariert das gemeinsame \
             Anwenden das Segment."
        )
    }
}

/// What a job left on the device (`components::device::leftovers`).
pub mod leftovers {
    pub const TITLE: &str = "Auf dem Gerät liegt noch etwas von einem früheren Auftrag";
    pub const TEXT: &str = "Ein Auftrag ist nicht zu Ende gekommen (abgebrochen, Provisioner neu \
        gestartet, Gerät nicht erreicht). Was er auf dem Gerät vorbereitet hat, wirkt weiter, bis \
        es weggeräumt ist.";

    /// `next_run`: as the device reports it
    fn next(next_run: Option<&str>) -> String {
        next_run
            .map(|run| format!(" Nächster Lauf laut Gerät: {run}."))
            .unwrap_or_default()
    }
    pub fn apply_fallback(next_run: Option<&str>) -> String {
        format!(
            "Fallback des Anwendens: lädt die Konfiguration von vor dem Anwenden und startet neu.{}",
            next(next_run)
        )
    }
    pub const STOP_APPLY_FALLBACK: &str = "Fallback stoppen (Konfiguration bleibt)";
    pub const APPLY_FALLBACK_NOW: &str = "Jetzt zurück";
    pub const APPLY_FALLBACK_CONFIRM: &str =
        "Die Konfiguration von vor dem Anwenden wird geladen, das Gerät startet neu. ";
    pub const APPLY_FALLBACK_NOW_CONFIRMED: &str = "Jetzt zurück laden";

    pub const UPDATE_FALLBACK: &str = "Fallback des Updates: startet nach Ablauf seiner Frist die \
        Partition von vor dem Update. Erst stoppen, wenn RouterOS und die OSPF-Nachbarn auf dieser \
        Seite stimmen.";
    pub const STOP_UPDATE_FALLBACK: &str = "Fallback stoppen (RouterOS bleibt)";

    /// `watching`: what the safety net sets again, already worded
    pub fn watchdogs(watching: &[String], next_run: Option<&str>) -> String {
        format!(
            "Ausgesetzte Watchdogs: das Sicherheitsnetz setzt {} wieder.{}",
            watching.join(", "),
            next(next_run)
        )
    }
    pub fn watch_address(address: &str) -> String {
        format!("die Watch-Address {address}")
    }
    pub fn poe_ping(port: &str, address: &str) -> String {
        format!("den PoE-Ping an {port} auf {address}")
    }
    pub const RESTORE_WATCHDOGS: &str = "Jetzt wiederherstellen";

    pub const WATCHDOGS_HELD_TITLE: &str = "Watchdogs von einem laufenden Auftrag ausgesetzt";
    /// `watching`: what the job sets again, already worded
    pub fn watchdogs_held(watching: &[String], device: &str, job: u32) -> String {
        format!(
            "Der Auftrag #{job} auf {device} läuft noch und setzt {} an seinem Ende wieder; bis \
            dahin würde ein Watchdog dieses Gerät neu starten, solange {device} weg ist.",
            watching.join(", ")
        )
    }

    pub fn netinstall(next_run: Option<&str>) -> String {
        format!(
            "Netinstall über diesen Nachbarn: Der Port hängt noch mit einem VXLAN zum \
             Provisioner in der Bridge „netinstall“; der Eintrag räumt das eine Stunde nach dem \
             Start selbst weg.{}",
            next(next_run)
        )
    }
    pub const TAKE_AWAY_NETINSTALL: &str = "Jetzt wegräumen";

    pub const APPLY_SCRIPT_RUNNING: &str = "Das Skript eines Anwendens läuft noch; es endet von \
        selbst, danach zeigt die Seite, was es geändert hat.";

    pub fn packages(files: &[String]) -> String {
        format!(
            "Hochgeladene Pakete, die beim nächsten Neustart installiert werden: {}",
            files.join(", ")
        )
    }
    pub const REMOVE_PACKAGES: &str = "Pakete entfernen";
}
