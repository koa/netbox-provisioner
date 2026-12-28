//! Scope: The words of a job's events and states; not its journal entry (`journal`).
pub const CANCELLING: &str = "Wird abgebrochen …";
pub const LOST: &str = "Auftrag unterbrochen";
pub const LOST_TEXT: &str = "Der Provisioner wurde neu gestartet und kennt den Auftrag nicht \
    mehr. Was der Auftrag auf dem Gerät begonnen hat, läuft dort weiter. Wie weit er kam, steht \
    im Verlauf unten (Journal in NetBox).";
/// after LOST_TEXT for an apply or an update, whose fallback is still armed on the device
pub const LOST_FALLBACK: &str = " Ein Fallback, den er scharf gemacht hat, setzt das Gerät nach \
    Ablauf seiner Frist zurück und startet es neu.";

/// asking for the job failed, it is asked again
pub fn server_away(cause: &str) -> String {
    format!("Keine Antwort vom Provisioner, es wird weiter gefragt … ({cause})")
}
/// the server refuses the token (`401`/`403`), most likely it expired; the job goes on
pub fn login_refused(cause: &str) -> String {
    format!(
        "Der Provisioner nimmt die Anmeldung nicht mehr an, wohl ist sie abgelaufen ({cause}). \
         Der Auftrag läuft auf dem Server weiter; nach dem Anmelden zeigt die Seite ihn wieder."
    )
}
pub const SCRIPT: &str = "Skript:";
pub const REMAINING: &str = "Noch offen:";

pub const UPDATE: &str = "RouterOS-Update";
pub const DOWNGRADE: &str = "RouterOS-Downgrade";
pub const CLEANUP: &str = "Aufräumen";
pub const APPLY: &str = "Anwenden";
pub const BOOTSTRAP: &str = "Ersteinrichtung";
pub const REBOOT: &str = "Neustart";
pub const POWER_CYCLE: &str = "Strom aus und ein";
pub const NETINSTALL: &str = "Netinstall";
pub const DEVICE_MODE: &str = "Device-Mode-Änderung";
pub const REPARTITION: &str = "Aufteilen des Flash";
pub const BOOT_PARTITION: &str = "Start von einer anderen Partition";
pub const NETBOX_WRITE: &str = "Schreiben in NetBox";
pub const NETBOX_UNDO: &str = "Rückgängig in NetBox";
pub const SITE_DIFF: &str = "Abweichung von NetBox";
pub const ROLLOUT: &str = "Netz aktualisieren";

pub const NOTHING_TO_APPLY: &str = "Nichts anzuwenden, das Gerät entspricht NetBox";
pub const NOT_ALL_APPLIED: &str = "Nicht alles wurde angewendet";
pub const APPLIED: &str = "Angewendet, das Gerät entspricht jetzt NetBox";
/// applied, but `www-ssl` signs TLS 1.2 with the key before
pub const APPLIED_WEBFIG_NEEDS_REBOOT: &str =
    "Angewendet, aber WebFig über HTTPS braucht einen Neustart des Geräts";

pub fn set_up(address: &str) -> String {
    format!("Ersteinrichtung abgeschlossen, das Gerät antwortet an {address}")
}
pub fn running(what: &str) -> String {
    format!("{what} läuft")
}
/// The RouterOS versions an update went from and to.
pub struct Versions<'a> {
    pub from: &'a str,
    pub to: &'a str,
}

pub fn done(what: &str, update: Option<Versions>) -> String {
    match update {
        Some(Versions { from, to }) => format!("{what} abgeschlossen: RouterOS {from} → {to}"),
        None => format!("{what} abgeschlossen"),
    }
}
pub fn failed(what: &str) -> String {
    format!("{what} fehlgeschlagen")
}
pub fn cancelled(what: &str) -> String {
    format!("{what} abgebrochen")
}
/// a state this frontend doesn't know yet
pub fn other_state(what: &str, state: &str) -> String {
    format!("{what}: {state}")
}

/// The events, one sentence each.
pub mod event {
    use crate::common::list;

    /// an event this page doesn't know yet (an older page than the provisioner)
    pub const UNKNOWN: &str = "Ein Ereignis, das diese Seite noch nicht kennt: neu laden.";

    pub const NOTHING_TO_DO: &str = "Nichts zu tun: das Gerät entspricht NetBox";
    pub const IN_LINE: &str = "Das Gerät entspricht NetBox";
    pub const FALLBACK_STOPPED: &str =
        "Fallback gestoppt: das Gerät ist mit der neuen Konfiguration erreichbar";

    /// `window` after the script's end, `seconds` without one
    pub fn fallback_armed(seconds: u64, window: Option<u64>, radio_wait: Option<u64>) -> String {
        let text = match window {
            Some(window) => format!(
                "Backup gespeichert: das Gerät lädt es, wenn der Provisioner es nicht innert \
                 {window} s nach dem Ende des Skripts erreicht (kommt das Skript nicht zu Ende, \
                 nach {seconds} s)"
            ),
            None => format!(
                "Backup gespeichert: das Gerät lädt es in {seconds} s, wenn der Provisioner es danach nicht erreicht"
            ),
        };
        match radio_wait {
            Some(wait) => format!(
                "{text}; {} min davon, weil sich ein Funk ändert: auf einem DFS-Kanal prüft der AP \
                 bis zu 10 min auf Radar, bevor er sendet",
                wait / 60
            ),
            None => text,
        }
    }
    pub fn fallback_unavailable(device_mode: &str) -> String {
        format!(
            "Ohne Fallback: Der Device-Mode {device_mode} hat den Scheduler aus (Device-Mode \
             anpassen auf der Geräteseite). Schneidet das Anwenden das Gerät ab, holt nichts \
             die alte Konfiguration zurück"
        )
    }
    pub fn script_running(seconds: u64) -> String {
        format!(
            "Das Skript läuft auf dem Gerät; ist es durch, hat der Provisioner {seconds} s, das \
             Gerät wieder zu erreichen"
        )
    }
    pub fn script_not_started(error: &str) -> String {
        format!("Das Skript liess sich nicht starten ({error}), nichts ist angewendet")
    }
    pub fn fallback_fired(seconds: u64) -> String {
        format!(
            "Fallback ausgelöst ({seconds} s nach dem Backup): das Gerät hat das Backup von vor \
             dem Anwenden geladen und startet mit der Konfiguration von vorher neu"
        )
    }
    pub const MARKS: &str = "Marken des Skripts auf dem Gerät (Uhrzeit des Geräts)";

    /// How far the script got (`ScriptProgress`).
    pub struct Progress<'a> {
        pub lines: u32,
        pub section: Option<u32>,
        pub done: bool,
        pub error: Option<ScriptError<'a>>,
        pub probe: Option<Probe<'a>>,
        pub lost: &'a [u32],
        pub back: &'a [u32],
        pub rearmed: Option<u64>,
        pub after_fallback: bool,
        /// RouterOS refused the script before its first line (E25), and why
        pub rejected: Option<Rejected<'a>>,
    }
    /// RouterOS' refusal of the script: the line of the generated script where it named one
    /// (none in the marks before it), and its message.
    pub struct Rejected<'a> {
        pub line: Option<u32>,
        pub error: &'a str,
    }
    /// Where the script stopped, and why.
    pub struct ScriptError<'a> {
        pub line: u32,
        pub error: &'a str,
    }
    /// The script's ping to the provisioner: its address, and whether it answered before the
    /// script.
    pub struct Probe<'a> {
        pub address: &'a str,
        pub answered_before: bool,
    }
    pub fn script_progress(p: Progress) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Rejected { line, error }) = p.rejected {
            out.push(match line {
                Some(line) => format!(
                    "RouterOS hat das Skript nicht angenommen, in Zeile {line} von {}: {error}; \
                     keine Zeile ist angewendet",
                    p.lines
                ),
                None => format!(
                    "RouterOS hat das Skript nicht angenommen: {error}; keine Zeile ist angewendet"
                ),
            });
            return out;
        }
        let read = if p.after_fallback {
            "Nach dem Fallback vom Gerät gelesen: "
        } else {
            ""
        };
        out.push(match (p.done, p.error) {
            (_, Some(ScriptError { line, error })) => format!(
                "{read}Das Skript hat in Zeile {line} von {} angehalten: {error}; die Zeilen \
                 davor sind angewendet",
                p.lines
            ),
            (true, None) => format!("{read}Das Skript ist durchgelaufen ({} Zeilen)", p.lines),
            (false, None) => match p.section {
                Some(section) => format!(
                    "{read}Das Skript ist nicht zu Ende gekommen: zuletzt begonnen ab Zeile \
                     {section} von {}",
                    p.lines
                ),
                None => format!("{read}Das Skript hat keine Zeile begonnen"),
            },
        });
        match p.probe {
            None => {
                out.push("Ohne Ping zum Provisioner: das Gerät kennt seine Adresse nicht".into())
            }
            Some(Probe {
                address,
                answered_before: false,
            }) => out.push(format!(
                "Der Provisioner ({address}) antwortete schon vor dem Skript nicht auf Ping, \
                 die Marken sagen nichts darüber, wo das Gerät abgeschnitten wurde"
            )),
            Some(Probe { address, .. }) if p.lost.is_empty() => out.push(format!(
                "Der Provisioner ({address}) antwortete nach jeder Zeile auf Ping"
            )),
            Some(Probe { address, .. }) => {
                for (index, lost) in p.lost.iter().enumerate() {
                    let back = match p.back.get(index) {
                        Some(back) => format!(", wieder ab Zeile {back}"),
                        None => ", bis zum Ende nicht wieder".into(),
                    };
                    out.push(format!(
                        "Ping vom Gerät zum Provisioner ({address}) ohne Antwort nach Zeile \
                         {lost}{back}; der Ping hinkt etwas nach, die Ursache ist diese Zeile \
                         oder eine kurz davor"
                    ));
                }
            }
        }
        if let Some(seconds) = p.rearmed {
            out.push(format!(
                "Am Ende hat das Skript den Fallback auf {seconds} s verkürzt"
            ));
        }
        out
    }
    pub fn not_checked(error: &str) -> String {
        format!("Das Gerät lässt sich nicht prüfen: {error}")
    }

    /// the devices applied together
    pub fn batch_apply(devices: &[String]) -> String {
        format!(
            "Gemeinsam anwenden: {}. Die Skripte werden auf allen hinterlegt und dann gleichzeitig \
             gestartet, die Fallbacks werden erst weggenommen, wenn alle wieder erreichbar und \
             angewendet sind",
            devices.join(", ")
        )
    }
    pub fn apply_written(lead: u64) -> String {
        format!("Skript auf dem Gerät hinterlegt; gestartet wartet es {lead} s, bis alle laufen")
    }
    pub fn apply_started(seconds: u64) -> String {
        format!("Skript gestartet, wendet in {seconds} s an")
    }
    pub fn apply_not_started(problem: &str) -> String {
        format!(
            "Skript nicht gestartet: {problem}; das Gerät bleibt, wie es ist, und alle gehen zurück"
        )
    }
    /// What of the internet the device reached, before the batch's scripts or `after_script`.
    pub fn internet_checked(v4: bool, v6: bool, after_script: bool) -> String {
        let family = |reached: bool| {
            if reached {
                "erreicht"
            } else {
                "nicht erreicht"
            }
        };
        let when = if after_script {
            "Nach dem Skript"
        } else {
            "Vor dem Anwenden"
        };
        format!(
            "{when}: Internet über IPv4 {}, über IPv6 {}",
            family(v4),
            family(v6)
        )
    }
    /// The devices outside the batch it looks at after the scripts, and those it leaves out.
    pub fn bystanders_watched(watched: &[String], not_answering: &[String]) -> String {
        let mut text = match watched.is_empty() {
            true => "Kein Gerät ausserhalb antwortet, nach den Skripten wird keines geprüft".into(),
            false => format!(
                "Nach den Skripten müssen auch diese Geräte ausserhalb wieder antworten, sonst \
                 gehen alle zurück: {}",
                watched.join(", ")
            ),
        };
        if !not_answering.is_empty() {
            text.push_str(&format!(
                "; schon vorher nicht erreichbar, nicht geprüft: {}",
                not_answering.join(", ")
            ));
        }
        text
    }
    pub fn batch_stopped(device: &str) -> String {
        format!(
            "Gemeinsames Anwenden abgebrochen, bevor etwas angewendet wurde: {device} ging nicht"
        )
    }
    pub fn batch_incomplete(
        unreached: &[String],
        not_applied: &[String],
        no_internet: &[String],
        ospf_missing: &[String],
        bgp_missing: &[String],
        cut_off: &[String],
    ) -> String {
        let mut parts = Vec::new();
        if !unreached.is_empty() {
            parts.push(format!("nicht wieder erreicht: {}", unreached.join(", ")));
        }
        if !not_applied.is_empty() {
            parts.push(format!("nicht angewendet: {}", not_applied.join(", ")));
        }
        if !no_internet.is_empty() {
            parts.push(format!("ohne Internet: {}", no_internet.join(", ")));
        }
        if !ospf_missing.is_empty() {
            parts.push(format!(
                "OSPF-Nachbar mit neuem Schlüssel fehlt: {}",
                ospf_missing.join(", ")
            ));
        }
        if !bgp_missing.is_empty() {
            parts.push(format!(
                "BGP-Sitzung von vorher nicht wieder verbunden: {}",
                bgp_missing.join(", ")
            ));
        }
        if !cut_off.is_empty() {
            parts.push(format!(
                "abgeschnitten, vorher erreichbar: {}",
                cut_off.join(", ")
            ));
        }
        format!(
            "Nicht alle durch ({}). Kein Fallback wird weggenommen, alle Geräte laden die \
             Konfiguration von vorher",
            parts.join("; ")
        )
    }
    /// Why the fallback stays (`FallbackLeftReason`).
    pub enum FallbackLeft<'a> {
        Cancelled,
        NotReached,
        NotStopped(Option<String>),
        Due,
        NotApplied,
        BatchIncomplete,
        NoInternet,
        OspfMissing,
        BgpMissing,
        Other(&'a str),
    }
    pub fn fallback_left(reason: FallbackLeft, seconds: u64) -> String {
        let reason = match reason {
            FallbackLeft::Cancelled => "Abgebrochen, der Fallback bleibt".into(),
            FallbackLeft::NotReached => "Gerät nicht erreicht, der Fallback bleibt".into(),
            FallbackLeft::NotStopped(Some(error)) => {
                format!("Fallback lässt sich nicht stoppen ({error})")
            }
            FallbackLeft::NotStopped(None) => "Fallback lässt sich nicht stoppen".into(),
            FallbackLeft::Due => {
                "Erreichbar, aber der Fallback löst gleich aus, zu spät, um ihn zu stoppen".into()
            }
            FallbackLeft::NotApplied => {
                "Erreichbar, aber die Änderungen sind nicht angewendet, der Fallback bleibt".into()
            }
            FallbackLeft::BatchIncomplete => {
                "Ein anderes Gerät des gemeinsamen Anwendens ist nicht durch, der Fallback bleibt"
                    .into()
            }
            FallbackLeft::NoInternet => {
                "Erreichbar und angewendet, aber ohne Internet über IPv4 und IPv6, der Fallback \
                 bleibt"
                    .into()
            }
            FallbackLeft::OspfMissing => {
                "Erreichbar und angewendet, aber ein OSPF-Nachbar eines Segments mit neuem \
                 Schlüssel ist nicht zurück, der Fallback bleibt"
                    .into()
            }
            FallbackLeft::BgpMissing => {
                "Erreichbar und angewendet, aber eine BGP-Sitzung von vorher ist nicht wieder \
                 verbunden, der Fallback bleibt"
                    .into()
            }
            FallbackLeft::Other(other) => format!("Fallback bleibt ({other})"),
        };
        format!(
            "{reason}: das Gerät lädt spätestens in etwa {seconds} s das Backup von vor dem Anwenden und startet neu"
        )
    }

    pub fn setup_started(neighbor: &str, port: &str, macs: &[String]) -> String {
        format!(
            "Konsole auf {neighbor}, MAC-Telnet an {port} zu {}",
            macs.join(", ")
        )
    }
    pub fn waiting_for_api(seconds: u64, address: &str) -> String {
        format!("Wartet bis zu {seconds} s, bis das Gerät an {address} die API öffnet")
    }
    pub fn setup_done(address: &str) -> String {
        format!("Das Gerät antwortet an {address}")
    }
    pub fn radios_reprovisioned(count: i64, table: &str) -> String {
        format!("{count} Radios neu provisioniert ({table})")
    }
    pub fn radios_not_reprovisioned(table: &str, error: &str) -> String {
        format!("{table} nicht neu provisioniert: {error}")
    }
    pub fn www_certificate_installed(name: &str, days: i64) -> String {
        format!("Zertifikat für WebFig über HTTPS angelegt ({name}, {days} Tage gültig)")
    }
    pub fn www_certificate_stale(certificate: &str) -> String {
        format!(
            "WebFig sendet nach dem Tausch noch ein anderes Zertifikat als {certificate}, \
             signiert aber mit dessen Schlüssel: Browser lehnen WebFig über HTTPS ab \
             (SEC_ERROR_BAD_SIGNATURE). Erst ein Neustart des Geräts behebt das, www-ssl aus \
             und ein reicht nicht"
        )
    }
    pub fn www_certificate_not_installed(error: &str) -> String {
        format!("Kein Zertifikat für WebFig über HTTPS, WebFig bleibt, wie es ist: {error}")
    }
    pub fn password_set(user: &str) -> String {
        format!("Aktuelles Passwort für {user} gesetzt")
    }
    pub fn password_not_set(user: &str, error: &str) -> String {
        format!("Aktuelles Passwort für {user} nicht gesetzt: {error}")
    }

    pub fn poe_chain(suppliers: &[String], consumers: &[String]) -> String {
        let mut parts = Vec::new();
        if !suppliers.is_empty() {
            parts.push(format!("über PoE versorgt von {}", suppliers.join(", ")));
        }
        if !consumers.is_empty() {
            parts.push(format!("versorgt über PoE {}", consumers.join(", ")));
        }
        format!("Das Gerät wird {}", parts.join(" und "))
    }
    pub fn waiting_for_supplier(device: &str) -> String {
        format!(
            "Wartet, bis {device} (versorgt das Gerät über PoE) nach seinem Neustart zurück ist"
        )
    }
    pub fn waiting_for_consumer(device: &str) -> String {
        format!(
            "Wartet mit dem Neustart, bis {device} (über PoE versorgt) sein Update abgeschlossen hat"
        )
    }
    pub fn waiting_behind_rebooting(device: &str) -> String {
        format!(
            "Wartet, bis {device} nach seinem Neustart zurück ist: ohne es ist das Gerät nicht \
             erreichbar"
        )
    }
    pub fn waiting_for_behind(device: &str) -> String {
        format!(
            "Wartet mit dem Neustart, bis {device} sein Update abgeschlossen hat: es ist nur \
             über dieses Gerät erreichbar"
        )
    }
    pub fn waiting_for(device: &str, reason: &str) -> String {
        format!("Wartet auf {device} ({reason})")
    }

    pub fn update_start(version: &str, architecture: &str, packages: &[String]) -> String {
        format!(
            "RouterOS {version} ({architecture}), Pakete: {}",
            list(packages)
        )
    }
    pub fn update_step(version: &str, files: &[String], uninstall: &[String]) -> String {
        let mut text = format!("Update auf {version}: {}", list(files));
        if !uninstall.is_empty() {
            text.push_str(&format!("; entfernt {}", uninstall.join(", ")));
        }
        text
    }
    pub fn ssh_restored(setting: &str, value: &str) -> String {
        format!("SSH: {setting}={value} wieder gesetzt")
    }
    pub fn ssh_for_upload(setting: &str, value: &str) -> String {
        format!(
            "SSH: {setting}={value} für die Anmeldung mit Passwort (der Benutzer hat SSH-Schlüssel)"
        )
    }
    pub fn downloaded(file: &str, bytes: u64) -> String {
        format!(
            "{file}: {:.1} MB heruntergeladen",
            bytes as f64 / 1_000_000.0
        )
    }
    pub fn uploading(file: &str, bytes: u64, total: u64) -> String {
        if bytes == 0 {
            return format!("{file}: Gerät nimmt die Datei an, Übertragung beginnt");
        }
        format!(
            "{file}: {:.1} von {:.1} MB auf das Gerät übertragen",
            bytes as f64 / 1_000_000.0,
            total as f64 / 1_000_000.0
        )
    }
    pub fn uploaded(file: &str) -> String {
        format!("{file}: auf das Gerät kopiert")
    }

    /// Why a reboot happens (`RebootReason`).
    pub enum Reboot<'a> {
        Packages,
        Firmware,
        Requested,
        DeviceMode,
        Repartition,
        Partition,
        Downgrade,
        ApplyFallback,
        Other(&'a str),
    }
    pub fn reboot(reason: Reboot, minutes: u64) -> String {
        let reason = match reason {
            Reboot::Packages => "zum Installieren der Pakete",
            Reboot::Firmware => "für die neue Firmware",
            Reboot::Requested => "auf Anfrage",
            Reboot::DeviceMode => "nach der Bestätigung",
            Reboot::Repartition => "zum Aufteilen des Flash",
            Reboot::Partition => "von der anderen Partition",
            Reboot::Downgrade => "zum Downgrade auf die hochgeladenen Pakete",
            Reboot::ApplyFallback => "mit der Konfiguration von vor dem Anwenden",
            Reboot::Other(other) => other,
        };
        format!("Neustart {reason}, wartet bis zu {minutes} min, bis das Gerät zurück ist")
    }
    pub fn routeros_running(version: &str) -> String {
        format!("RouterOS {version} läuft")
    }
    pub fn firmware_running(version: &str) -> String {
        format!("Firmware {version} läuft")
    }
    pub fn firmware_upgrade(current: &str, upgrade: &str) -> String {
        format!("Firmware {current} → {upgrade}")
    }
    pub fn update_done(from: &str, to: &str) -> String {
        format!("Fertig: RouterOS {from} → {to}")
    }
    /// What clearing a leftover did (`LeftoverAction`).
    pub enum Cleared<'a> {
        StopApplyFallback,
        ApplyFallbackNow,
        StopUpdateFallback,
        RestoreWatchdogs,
        RemovePackages,
        TakeAwayNetinstall,
        Other(&'a str),
    }
    pub fn leftover_cleared(cleared: Cleared) -> String {
        match cleared {
            Cleared::StopApplyFallback => {
                "Fallback des Anwendens gestoppt, die Konfiguration bleibt".into()
            }
            Cleared::ApplyFallbackNow => "Konfiguration von vor dem Anwenden geladen".into(),
            Cleared::StopUpdateFallback => {
                "Fallback des Updates gestoppt, das laufende RouterOS bleibt".into()
            }
            Cleared::RestoreWatchdogs => "Watchdogs wiederhergestellt".into(),
            Cleared::RemovePackages => "Hochgeladene Pakete entfernt".into(),
            Cleared::TakeAwayNetinstall => {
                "Bridge und VXLAN des Netinstall weggeräumt, der Port wie vorher".into()
            }
            Cleared::Other(other) => format!("Aufgeräumt: {other}"),
        }
    }
    pub fn downgraded(from: &str, to: &str) -> String {
        format!("Fertig: RouterOS {from} zurück auf {to}")
    }

    pub fn device_mode_confirm(features: &[String], minutes: u64) -> String {
        format!(
            "Jetzt am Gerät bestätigen: den Knopf (Reset oder Mode) drücken oder den Strom kurz unterbrechen, innerhalb von {minutes} min. Schaltet ein: {}",
            features.join(", ")
        )
    }
    pub fn power_cycled(supplier: &str, port: &str, device: &str, seconds: i64) -> String {
        format!("{supplier} hat PoE an {port} für {seconds} s ausgeschaltet: {device} startet kalt")
    }
    pub fn netinstall_prepared(
        neighbor: &str,
        port: &str,
        vni: i32,
        local: &str,
        remote: &str,
        version: &str,
        poe_ping_off: bool,
    ) -> String {
        let poe = if poe_ping_off {
            "; PoE-Überwachung des Ports aus"
        } else {
            ""
        };
        format!(
            "Tunnel steht: {neighbor} legt {port} mit VXLAN {vni} von {local} nach {remote} in eine eigene Bridge{poe}. Installiert wird RouterOS {version}"
        )
    }
    pub fn netinstall_rebooting(power_cycle: bool, minutes: u64) -> String {
        if power_cycle {
            format!(
                "PoE am Port aus und ein: das Gerät startet kalt. Wartet bis {minutes} min auf seine BOOTP-Anfrage"
            )
        } else {
            format!(
                "Jetzt das Gerät neu starten: Strom aus und ein, oder mit gedrücktem Reset-Knopf einschalten und halten, bis es per Netzwerk startet (Etherboot). Wartet bis {minutes} min auf seine BOOTP-Anfrage"
            )
        }
    }
    pub fn netinstall_heard(mac: &str, kind: &str) -> String {
        format!("Erster Rahmen von {mac} durch den Tunnel: {kind}")
    }
    pub fn netinstall_booting(
        mac: &str,
        vendor_class: Option<&str>,
        architecture: Option<&str>,
        answered: bool,
    ) -> String {
        let class = vendor_class.unwrap_or("ohne Hersteller-Kennung");
        match (architecture, answered) {
            (Some(arch), true) => {
                format!("BOOTP von {mac} ({class}, {arch}): beantwortet, Boot-Kernel /image")
            }
            (Some(arch), false) => format!(
                "BOOTP von {mac} ({class}, {arch}): nicht beantwortet, ein anderes Gerät wird installiert oder es gibt keinen Kernel dafür"
            ),
            (None, _) => format!(
                "BOOTP von {mac} ({class}): unbekannte Architektur oder keine, die RouterOS 7 kennt, nicht beantwortet"
            ),
        }
    }
    pub enum Transfer {
        Started,
        Running,
        Done,
        GaveUp,
        Refused,
        Other,
    }
    #[allow(clippy::too_many_arguments)]
    pub fn netinstall_transfer(
        file: &str,
        tftp: bool,
        state: Transfer,
        bytes: u64,
        size: u64,
        block_size: Option<i32>,
        resent: i32,
    ) -> String {
        let how = if tftp { "TFTP" } else { "Netinstall" };
        let mb = |bytes: u64| bytes as f64 / 1_000_000.0;
        let blocks = block_size
            .map(|size| format!(", Blöcke zu {size} Byte"))
            .unwrap_or_default();
        let again = if resent > 0 {
            format!(", {resent} Blöcke wiederholt")
        } else {
            String::new()
        };
        match state {
            Transfer::Started => format!("{file} über {how}: {:.1} MB beginnen{blocks}", mb(size)),
            Transfer::Running => format!("{file}: {:.1} von {:.1} MB{again}", mb(bytes), mb(size)),
            Transfer::Done => format!("{file}: {:.1} MB übertragen{blocks}{again}", mb(size)),
            Transfer::GaveUp => format!(
                "{file}: das Gerät antwortet nicht mehr nach {:.1} von {:.1} MB{blocks}{again}; es fragt meist von selbst neu an",
                mb(bytes),
                mb(size)
            ),
            Transfer::Refused => format!("{file} über {how} verlangt: gibt es nicht"),
            Transfer::Other => format!("{file}: {:.1} von {:.1} MB", mb(bytes), mb(size)),
        }
    }
    pub fn netinstall_discovered(
        mac: &str,
        board: &str,
        architecture: &str,
        kernel: &str,
        software_id: &str,
        storage: Option<u64>,
    ) -> String {
        let storage = storage
            .map(|bytes| format!(", {} MiB", bytes / 1024 / 1024))
            .unwrap_or_default();
        format!(
            "Installations-Kernel {kernel} meldet sich: {board} ({architecture}), {mac}, Software-ID {software_id}{storage}"
        )
    }
    pub fn netinstall_unexpected(what: &str) -> String {
        format!("Unerwartet: {what}")
    }
    pub fn netinstall_offline(version: &str, reason: &str) -> String {
        format!(
            "MikroTik nicht erreicht ({reason}): installiert long-term {version} aus dem Vorrat"
        )
    }
    pub fn netinstall_traffic(
        received: u64,
        sent: u64,
        foreign: u64,
        after_install: i32,
        captured: i32,
    ) -> String {
        let mut text = format!(
            "Tunnel: {received} Rahmen empfangen, {sent} gesendet, {captured} im Mitschnitt"
        );
        if foreign > 0 {
            text.push_str(&format!(", {foreign} Datagramme ohne passendes VXLAN"));
        }
        if after_install > 0 {
            text.push_str(&format!(
                ", {after_install} Rahmen des Geräts nach der Installation nicht beantwortet"
            ));
        }
        if received == 0 {
            text.push_str(
                ". Nichts kam an: Erreicht das VXLAN des Nachbarn den Provisioner (Route, Firewall, NAT)?",
            );
        }
        text
    }
    pub fn netinstall_done(mac: &str, files: &[String]) -> String {
        format!("{mac} hat alles ({}) und startet neu", list(files))
    }
    pub fn netinstall_torn_down(left: &[String], error: Option<&str>) -> String {
        match (left.is_empty(), error) {
            (true, None) => "Nachbar aufgeräumt: Bridge und VXLAN weg, Port wie vorher".into(),
            (true, Some(error)) => format!("Nachbar aufgeräumt, mit Fehler unterwegs: {error}"),
            (false, error) => format!(
                "Auf dem Nachbarn bleibt: {}{}. Der Scheduler-Eintrag räumt es nach einer Stunde selbst weg",
                list(left),
                error.map(|error| format!(" ({error})")).unwrap_or_default()
            ),
        }
    }
    pub fn partition_running(name: &str, version: &str) -> String {
        format!("Läuft von {name}: {version}")
    }
    pub fn partition_synced(name: &str, config_only: bool) -> String {
        match config_only {
            true => format!("Konfiguration auf {name} nachgezogen"),
            false => format!("RouterOS und Konfiguration auf {name} kopiert"),
        }
    }
    pub fn partition_not_synced(name: Option<&str>, error: &str) -> String {
        match name {
            Some(name) => format!(
                "{name} nicht nachgezogen (bootet das Gerät von dort, läuft die alte \
                 Konfiguration): {error}"
            ),
            None => format!("Andere Partition nicht nachgezogen: {error}"),
        }
    }
    pub fn update_fallback_armed(partition: &str, version: &str, minutes: u64) -> String {
        format!(
            "{version} samt Konfiguration auf {partition} kopiert: Erreicht der Provisioner das \
             Gerät nicht innert {minutes} min nach dem Start, startet es wieder von {partition}"
        )
    }
    pub fn update_fallback_disarmed(partition: &str) -> String {
        format!(
            "Gerät erreicht, es schaltet nicht mehr selbst zurück; {partition} bleibt als Weg zurück"
        )
    }
    pub fn update_without_fallback(partitions: i64, neighbors: &[String]) -> String {
        let partitions = match partitions {
            0 => "Ohne zweite Partition (das Gerät hat keine)".to_string(),
            n => format!(
                "Ohne zweite Partition ({n}, es braucht zwei: Partitionen auf der Geräteseite)"
            ),
        };
        match neighbors {
            [] => format!(
                "{partitions} und ohne Nachbarn, der es erreicht: ohne Weg zurück, so bestätigt"
            ),
            neighbors => format!(
                "{partitions}; findet es nicht ins Netz zurück, erreicht der Provisioner es über {}",
                neighbors.join(", ")
            ),
        }
    }
    pub fn netbox_created(display: &str, path: &str) -> String {
        format!("In NetBox angelegt: {display} ({path})")
    }
    /// the fields changed: name, value and the one before
    pub fn netbox_changed<'a>(
        display: &str,
        changes: impl Iterator<Item = (&'a str, Option<&'a str>, Option<&'a str>)>,
    ) -> String {
        let changes: Vec<String> = changes
            .map(|(field, value, previous)| match field {
                "tags" => [
                    value.map(|added| format!("Tag {added} dazu")),
                    previous.map(|removed| format!("Tag {removed} weg")),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", "),
                _ => format!(
                    "{field} {} (vorher {})",
                    value.unwrap_or("leer"),
                    previous.unwrap_or("leer")
                ),
            })
            .collect();
        format!("In NetBox geändert: {display}, {}", changes.join(", "))
    }
    pub fn netbox_deleted(display: &str) -> String {
        format!("In NetBox gelöscht: {display}")
    }
    /// created again by an undo, with a new id
    pub fn netbox_recreated(display: &str, path: &str) -> String {
        format!("In NetBox wieder angelegt: {display} ({path})")
    }
    pub fn netbox_restored(display: &str) -> String {
        format!("In NetBox zurückgesetzt: {display}")
    }
    pub fn ospf_neighbors_back(neighbors: &[String]) -> String {
        format!("OSPF-Nachbarn wieder benachbart: {}", neighbors.join(", "))
    }
    pub fn connecting(device: &str) -> String {
        format!("Verbinde mit {device}")
    }
    /// a step tried again (`attempt` of `tries`), its connection having failed in passing
    pub fn connection_retried(step: &str, attempt: i32, tries: i32, cause: &str) -> String {
        format!("{step}: Verbindung gestört ({cause}), Versuch {attempt} von {tries} in 10 s")
    }
    pub const RETRY_CONNECT: &str = "Verbinden";
    pub const RETRY_SESSION: &str = "Neue Verbindung";
    pub const RETRY_READ_STATE: &str = "Version lesen";
    pub const RETRY_UPLOAD: &str = "Hochladen";
    pub const RETRY_OTHER: &str = "Schritt";
    pub fn connected(
        device: &str,
        address: &str,
        neighbor: Option<&str>,
        identity: &str,
        same_name: bool,
    ) -> String {
        let way = match neighbor {
            Some(neighbor) => format!("{address}, über {neighbor}"),
            None => address.to_string(),
        };
        if same_name {
            format!("Verbunden mit {device} an {way}")
        } else {
            format!("Verbunden mit {device} an {way}; das Gerät heisst „{identity}“")
        }
    }
    pub fn update_target(version: &str, channel: Option<&str>) -> String {
        match channel {
            Some(channel) => format!("Ziel: RouterOS {version} ({channel})"),
            None => format!("Ziel: die laufende Version {version} (nur Pakete und Firmware)"),
        }
    }
    pub fn watchdog_not_set(device: &str) -> String {
        format!("{device} hat keinen Watchdog, der auslösen könnte: nichts auszusetzen")
    }
    /// A port that power cycles what it feeds when its ping to `address` goes unanswered.
    pub struct PingedPort<'a> {
        pub port: &'a str,
        pub address: &'a str,
    }
    /// what a device's watchdogs watch: its watch address and the ports power cycling
    /// the updating device
    pub fn watching(address: Option<&str>, ports: &[PingedPort]) -> String {
        address
            .map(|address| format!("watch-address {address}"))
            .into_iter()
            .chain(
                ports.iter().map(|PingedPort { port, address }| {
                    format!("PoE-Ping an {port} auf {address}")
                }),
            )
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub fn watchdog_suspended(device: &str, watching: &str, safety_net_minutes: u64) -> String {
        format!(
            "Watchdog von {device} ausgesetzt ({watching}); stellt sich nach \
            {safety_net_minutes} min selbst wieder her, falls der Provisioner es nicht tut"
        )
    }
    pub fn watchdog_restored(device: &str, watching: &str) -> String {
        format!("Watchdog von {device} wieder aktiv ({watching})")
    }
    pub fn watchdog_not_restored(device: &str, watching: &str, error: &str) -> String {
        format!(
            "Watchdog von {device} nicht wiederhergestellt ({error}): der Scheduler auf \
            {device} stellt {watching} nach Ablauf seiner Frist selbst wieder her"
        )
    }
    pub fn watchdog_left(device: &str, error: &str) -> String {
        format!(
            "Watchdog von {device} nicht ausgesetzt ({error}): {device} kann in der Zeit neu \
            starten"
        )
    }
    pub fn watchdog_kept(device: &str, watching: &str, safety_net_minutes: u64) -> String {
        format!(
            "Watchdog von {device} bleibt ausgesetzt, solange der Fallback noch auslösen kann: \
            der Scheduler auf {device} stellt {watching} nach {safety_net_minutes} min wieder her"
        )
    }
    /// another job still needs the watchdogs of `device` suspended: the last one restores them
    pub fn watchdog_still_held(device: &str, others: i32) -> String {
        let jobs = match others {
            1 => "ein anderer Job braucht".to_string(),
            others => format!("{others} andere Jobs brauchen"),
        };
        format!(
            "Watchdog von {device} bleibt ausgesetzt: {jobs} ihn noch so, der letzte stellt ihn \
             wieder her"
        )
    }
    /// the job's entry in NetBox' journal couldn't be written; the next state tries again
    pub fn journal_not_written(error: &str) -> String {
        format!(
            "Eintrag im NetBox-Journal nicht geschrieben, der nächste Stand versucht es wieder: {error}"
        )
    }
    pub fn resumed(seconds_ago: u64) -> String {
        format!(
            "Geht nach einem Neustart des Provisioners weiter, gespeichert vor {} min {} s",
            seconds_ago / 60,
            seconds_ago % 60
        )
    }
    pub fn repartition_started(count: i64, files: i64) -> String {
        format!("Teilt den Flash in {count} Partitionen auf ({files} Dateien vorher)")
    }
    pub fn repartitioned(partitions: &[String], missing_files: &[String]) -> String {
        let mut text = format!("Aufgeteilt: {}", partitions.join("; "));
        if !missing_files.is_empty() {
            text.push_str(&format!(". Nicht mehr da: {}", missing_files.join(", ")));
        }
        text
    }
    pub fn device_mode_changed(features: &[String]) -> String {
        if features.is_empty() {
            "Der Device-Mode hat schon alles, was der Provisioner braucht".into()
        } else {
            format!(
                "Device-Mode geändert, eingeschaltet: {}",
                features.join(", ")
            )
        }
    }
}

/// The state a job is in (`device_state`), named as in `docs/jobs.md`.
pub mod phase {
    pub fn running(state: &str) -> String {
        format!("Stand: {state}")
    }
    pub fn ended(state: &str) -> String {
        format!("Endete in: {state}")
    }

    pub const PLANNING: &str = "Planen";
    pub const INSTALLING_CERTIFICATE: &str = "Zertifikat anlegen";
    pub const CHECKING_INTERNET: &str = "Internet prüfen";
    pub const SUSPENDING_WATCHDOGS: &str = "Watchdogs aussetzen";
    pub const ARMING_FALLBACK: &str = "Fallback setzen";
    pub const WRITING_SCRIPT: &str = "Skript schreiben";
    pub const STARTING_SCRIPT: &str = "Skript starten";
    pub const SCRIPT_RUNNING: &str = "Skript läuft";
    pub const TAKING_BACK: &str = "Zurücknehmen";
    pub const WAITING_FOR_BGP: &str = "BGP-Sitzungen abwarten";
    pub const STOPPING_FALLBACK: &str = "Fallback wegnehmen";
    pub const NOT_REACHED: &str = "Nicht erreicht, Fallback bleibt";
    pub const CHECKING: &str = "Nachprüfen";
    pub const FINISHING: &str = "Nacharbeit";

    pub const READING: &str = "Lesen";
    pub const WAITING_FOR_CHAIN: &str = "Wartet auf die PoE-Kette und die Wege";
    pub const REMEMBERING_NEIGHBORS: &str = "OSPF-Nachbarn merken";
    pub const DOWNLOADING: &str = "Pakete laden";
    pub const UPLOADING: &str = "Pakete hochladen";
    pub const WAITING_TO_REBOOT: &str = "Wartet auf den Neustart";
    pub const REBOOTING: &str = "Neustart";
    pub const NOT_UPDATED: &str = "Nicht aktualisiert";
    pub const WAITING_FOR_NEIGHBORS: &str = "Wartet auf die OSPF-Nachbarn";
    pub const FIRMWARE: &str = "Firmware";
    pub const WAITING_TO_REBOOT_FIRMWARE: &str = "Wartet auf den Neustart für die Firmware";
    pub const REBOOTING_FIRMWARE: &str = "Neustart für die Firmware";
    pub const RESTORING_WATCHDOGS: &str = "Watchdogs zurück";

    pub const CUTTING: &str = "Strom aus";
    pub const WAITING_FOR_DEVICE: &str = "Wartet auf das Gerät";

    pub const REQUESTING: &str = "Änderung anfordern";
    pub const WAITING_FOR_CONFIRMATION: &str = "Wartet auf die Bestätigung am Gerät";

    pub const CHECKING_NEIGHBOR: &str = "Nachbar prüfen";
    pub const CONSOLE: &str = "Konsole";
    pub const WAITING_FOR_API: &str = "Wartet auf die API";

    pub const CLEARING: &str = "Wegräumen";

    pub const PREPARING: &str = "Nachbar vorbereiten";
    pub const WAITING_FOR_BOOT: &str = "Wartet auf BOOTP des Geräts";
    pub const BOOTING: &str = "Boot-Kernel über TFTP";
    pub const INSTALLING: &str = "Installieren";
    pub const TEARING_DOWN: &str = "Nachbar aufräumen";

    pub const WRITING: &str = "Schreiben";
    pub const UNDOING: &str = "Zurücknehmen";
    pub const REFETCHING: &str = "NetBox neu lesen";

    /// A state by its GraphQL name (`SCRIPT_RUNNING`), as the backend names it; `None` for one
    /// not worded here yet.
    pub fn of(name: &str) -> Option<&'static str> {
        Some(match name {
            "PLANNING" => PLANNING,
            "INSTALLING_CERTIFICATE" => INSTALLING_CERTIFICATE,
            "CHECKING_INTERNET" => CHECKING_INTERNET,
            "SUSPENDING_WATCHDOGS" => SUSPENDING_WATCHDOGS,
            "ARMING_FALLBACK" => ARMING_FALLBACK,
            "WRITING_SCRIPT" => WRITING_SCRIPT,
            "STARTING_SCRIPT" => STARTING_SCRIPT,
            "SCRIPT_RUNNING" => SCRIPT_RUNNING,
            "TAKING_BACK" => TAKING_BACK,
            "WAITING_FOR_BGP" => WAITING_FOR_BGP,
            "STOPPING_FALLBACK" => STOPPING_FALLBACK,
            "NOT_REACHED" => NOT_REACHED,
            "CHECKING" => CHECKING,
            "FINISHING" => FINISHING,
            "READING" => READING,
            "WAITING_FOR_CHAIN" => WAITING_FOR_CHAIN,
            "REMEMBERING_NEIGHBORS" => REMEMBERING_NEIGHBORS,
            "DOWNLOADING" => DOWNLOADING,
            "UPLOADING" => UPLOADING,
            "WAITING_TO_REBOOT" => WAITING_TO_REBOOT,
            "REBOOTING" => REBOOTING,
            "NOT_UPDATED" => NOT_UPDATED,
            "WAITING_FOR_NEIGHBORS" => WAITING_FOR_NEIGHBORS,
            "FIRMWARE" => FIRMWARE,
            "WAITING_TO_REBOOT_FIRMWARE" => WAITING_TO_REBOOT_FIRMWARE,
            "REBOOTING_FIRMWARE" => REBOOTING_FIRMWARE,
            "RESTORING_WATCHDOGS" => RESTORING_WATCHDOGS,
            "CUTTING" => CUTTING,
            "WAITING_FOR_DEVICE" => WAITING_FOR_DEVICE,
            "REQUESTING" => REQUESTING,
            "WAITING_FOR_CONFIRMATION" => WAITING_FOR_CONFIRMATION,
            "CHECKING_NEIGHBOR" => CHECKING_NEIGHBOR,
            "CONSOLE" => CONSOLE,
            "WAITING_FOR_API" => WAITING_FOR_API,
            "CLEARING" => CLEARING,
            "PREPARING" => PREPARING,
            "WAITING_FOR_BOOT" => WAITING_FOR_BOOT,
            "BOOTING" => BOOTING,
            "INSTALLING" => INSTALLING,
            "TEARING_DOWN" => TEARING_DOWN,
            "WRITING" => WRITING,
            "UNDOING" => UNDOING,
            "REFETCHING" => REFETCHING,
            _ => return None,
        })
    }
}
