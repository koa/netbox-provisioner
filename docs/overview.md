# Config-Generierungs-Pipeline: Überblick

Dieses Verzeichnis beschreibt, wie `backend/src/device/ros/` aus NetBox-Topologiedaten eine
RouterOS-Konfiguration ableitet. Es beschreibt **Verhalten und Design-Entscheidungen**, nicht die
Rust-Typen selbst — die sind im Code (`device/ros/mod.rs`, `device/ros/radio/`, `device/ros/l2/mod.rs`) meist gut genug
benannt, dass eine zusätzliche Typ-Referenz hier nur veralten würde.

Wie Router und Switches in NetBox gepflegt werden müssen, damit die Generierung funktioniert,
steht in [netbox-modeling.md](netbox-modeling.md); die dafür nötigen Custom Fields in
[custom-fields.md](custom-fields.md). Wie Geräte heissen sollen, schlägt der
[Namens-Leitfaden](naming-guide.md) vor (nicht vom Provisioner geprüft). Wie der Login (OIDC,
z.B. Pocket-ID) in `config.yaml` eingerichtet wird, steht in [login.md](login.md).

Was der Provisioner ausser der Generierung tut, steht in eigenen Dateien:

- [Geräteseite](device-page.md): Aufbau der Seite eines Geräts, Zugang, Ersteinrichtung.
- [Jobs und Gerätezustand](jobs.md): Jobs, ihre State-Machines, Weiterführen nach einem Neustart, Liegengebliebenes.
- [Zugriff auf die Geräte](device-access.md): Befehle als Typen mit ihrer Wirkung, Verbindungen, der Aktionskatalog, `Reader` und `Session`, der Rahmen pro GraphQL-Operation, der CHR-Harness.
- [Gerätezustand](device-state.md): der Cache der Erkenntnisse über die Geräte, ihr Verwerfen, die Live-Aktualisierung der Seiten, Metriken und Grafana-Dashboard.
- [Interfaces nach Aufgabe](interface-view.md): die Karte „Interfaces“, Aufgaben, Prüfungen, Aktionen pro Port.
- [Werkbank](bench.md): Geräte an einem Anschluss der Werkbank für das Feld vorbereiten (zurücksetzen oder Netinstall, dann die Konfiguration aus NetBox), auch Ersatzgeräte.
- [Netinstall](netinstall.md): ein Gerät am Port eines Nachbarn über das Netzwerk neu installieren, mit VXLAN zum Provisioner und Diagnose.
- [Config-Helper](config-helper.md): Befunde über NetBox und gegen das Gerät, die Helfer, die NetBox ergänzen, Pools.
- [Update-Fallback](update-fallback.md): Partitionen, Rettung über den Nachbarn, Downgrade, Device-Mode, Strom aus und ein.
- [Updates im ganzen Netz](network-update.md): Wegegraph und Regel beim Neustart, Plan mit Piloten, Rollout über mehrere Sites.
- [Automatisches Rollout](auto-rollout.md): Sites, deren Geräte NetBox-Änderungen ohne Anwenden von Hand bekommen, Runden, Fehlerzustand, Webhook.
- [Protokoll](protocol.md): ein Eintrag pro Job im Journal des Geräts in NetBox, Beobachtungen ohne Job, der Verlauf auf der Geräteseite.
- [Self-Service](self-service.md): Anwohner als NetBox-Owner, Rollen, die Schnittstelle der Anwohner.
- [OSPF-Authentisierung](ospf-auth.md): ein Schlüssel pro Segment, nur gewechselt, wenn alle Enden im selben Anwenden sind.
- [Watchdog](watchdog.md): Hardware-, Ping- und PoE-Watchdog, ihre Ziele aus der Topologie, das Aussetzen bei Update und Funkänderung.
- [Gerätemetriken](device-metrics.md): WLAN-Clients, Health, PoE, System, Interfaces und Leases der Geräte an `/metrics`, statt des mikrotik-metrik-exporter.
- [Bekannte Probleme](known-issues.md): was im Betrieb auftrat und nicht geklärt ist, mit dem, was dazu bekannt und versucht ist (heute: WebFig sendet nach dem Tausch des Zertifikats das alte, E52).
- [VPNs](vpn.md): was die Router an Tunneln und BGP-Sitzungen haben, gelesen, nicht verändert (C22).
- [Netz-Ansicht](network-map.md): die Karte aus der OSPF-LSDB, Zustand der Kanten und Knoten, Health, PoE-Pfeile und -Budget, Layout; die Landkarte der Sites.
- [Verlauf eines Circuits](circuit-geo-path.md): das Custom Field `geo_path`, das der cable-editor für die Landkarte schreibt (Vertrag und Anleitung).
- [Deployment](deployment.md): Binary, Image mit Nix, Helm-Chart, GitHub Actions.
- [GraphQL](graphql.md): die Abfragen mit cynic, die drei Schemas des Frontends, die NetBox-Abfrage.

Was noch nicht umgesetzt ist, steht als Konzept in [concepts/](concepts/), die Aufgaben dazu in
[todo.md](todo.md).

## Die Pipeline (`device/ros/cfg.rs::DeviceCfg`)

1. **Fetch**: `DeviceCfg::fetch`/`fetch_with_board_model` liest den **Ist-Zustand** direkt vom
   Zielgerät (`BaseDeviceDataCurrent::fetch`, plus optional `WirelessDeviceDataCurrent`/
   `WifiDeviceDataCurrent`, je nachdem welche Pakete installiert sind). Das Board-Modell (z.B.
   `CCR1009-7G-1C-1S+`) bestimmt die erwartete Ethernet-Port-Liste (`hw_facts.rs`,
   siehe [interface-naming.md](interface-naming.md)).
2. **Generate (Soll)**: `DeviceCfg::generate_from` baut den **Ziel-Zustand**
   (`BaseDeviceDataTarget` + optional `WirelessDeviceDataTarget`/`W60GDeviceDataTarget`/
   `WifiDeviceDataTarget`/`CapsManDeviceDataTarget`) aus der NetBox-Topologie (`DeviceAccess`
   und die anderen `topology::access::*`-Typen). Das passiert in diesen Schritten, in dieser
   Reihenfolge, weil spätere Schritte auf dem Ergebnis früherer aufbauen:
   - `set_name_and_loopback` — Identity + Loopback-IP.
   - `L2Setup::new` — die komplette Schicht-2-Topologie (Bridges, VLANs, welche physischen Ports
     wohin gehören), inklusive VXLAN-Transport der WLAN-VLANs auf Access Points, danach
     `for_switch_chips` für das, was die Switch-Chips des Boards können. Siehe
     [l2-generation.md](l2-generation.md) und [vxlan-generation.md](vxlan-generation.md).
   - `setup_addressing` — IP-Adressen, DHCP-Server/-Client, DNS, Router Advertisements, die
     Perimeter-Firewall an den Interfaces zum Internet (Liste `uplink`,
     [firewall.md](firewall.md)) und OSPF. Adressen und OSPF arbeiten auf
     `L2Setup::logical_interfaces()`, einer vereinheitlichten Sicht über alle drei
     L2-Domänen-Arten, und müssen daher selbst nicht wissen, ob eine logische Schnittstelle ein
     Einzelport, eine flache Bridge oder ein VLAN auf einer getaggten Bridge ist. Siehe
     [ospf-generation.md](ospf-generation.md).
   - Die Funk-Stacks: Funkbrücken (`WirelessDeviceDataTarget`/`W60GDeviceDataTarget`, siehe
     [radio-bridge-generation.md](radio-bridge-generation.md); ohne RouterOS in
     [foreign-radio-bridge.md](foreign-radio-bridge.md)), WLAN mit CAPsMAN
     (`WifiDeviceDataTarget`, der klassische `CapsManDeviceDataTarget`, siehe
     [wlan-generation.md](wlan-generation.md)), auf einem CRS1xx/2xx die Switch-Tabellen.
   - `setup_ports` — realisiert den bereits berechneten `L2Setup` als tatsächliche
     Bridge-/Bridge-Port-/Bridge-VLAN-/Interface-VLAN-Einträge (`setup_l2`) und benennt dabei
     jeden physischen Ethernet-Port auf seinen generierten Namen um; legt die geplanten
     VXLAN-Interfaces samt VTEPs an. Dazu die Wartungs-Ports (mac-telnet), MTU, Speed, PoE und
     die Watchdogs.
   - Was das Gerät von Hand hat und bleiben soll: Adressen auf Interfaces, die der Provisioner
     nicht verwaltet, DHCPv6-Clients, die OSPF-Zugangsdaten ([ospf-auth.md](ospf-auth.md)).

   `generate_for` legt die Bedürfnisse des Provisioners darüber: die Watchdogs zu seinen
   Wurzeln, den SOCKS-Proxy des Management-Geräts, Syslog, `/ip/service` und seinen Zugang durch
   die Perimeter-Firewall. `generate_live` passt das an, was nur das Gerät live sagt (stumme
   Watchdog-Ziele, API-Verbindungen von ausserhalb, das WebFig-Zertifikat).
3. **Diff**: `DeviceCfg::generate_mutations` vergleicht Ist (Schritt 1) gegen Soll (Schritt 2) und
   erzeugt eine Liste von `ResourceMutation`s (Add/Set/Remove pro RouterOS-Pfad). Das ist generischer
   `mikrotik-model`-Mechanismus, nicht spezifisch für diese Pipeline.
4. **Apply**: der Diff als Skript auf dem Gerät, im Hintergrund gestartet, mit Fallback und
   Marken des Fortschritts, danach ein neuer Diff; siehe [Anwenden](jobs.md#anwenden). Das
   Skript erzeugt `mikrotik-model` (`apply_mutations_via_script`).

## Zentrale Idee: drei unabhängige L2-Domänen-Arten

Eine NetBox-Topologie wird nicht als eine flache Liste von Interfaces behandelt, sondern in genau
drei Kategorien pro physischem "Root"-Gerät (meist: der Switch/Router selbst) klassifiziert:

- **Einzelport** (`single_ports`): ein Port, keine Bridge nötig.
- **Flache Bridge** (`simple_bridges`): mehrere Ports, aber nur eine L2-Domäne (kein VLAN-Filtering).
- **Getaggte Bridge** (`tagged_bridges`): VLAN-Filtering-Bridge, sobald mehr als eine VLAN-Ebene
  oder ein VXLAN/CAPsMAN-Attachment im Spiel ist.

Diese Klassifizierung passiert einmalig in `L2Setup::new` und wird von allen nachgelagerten
Schritten (IP, DHCP, OSPF, Bridge-Realisierung) weiterverwendet. Details: siehe
[l2-generation.md](l2-generation.md).

## Namensgenerierung ist austauschbar

Alle Namen (Interface, VLAN, VXLAN, Bridge) werden über das `NameGenerator`-Trait erzeugt, nicht
hart codiert. Produktiv wird `EndpointNameGenerator` verwendet (sprechende Namen aus Port-Kurzname +
Label/Kabel-Fernende); Tests nutzen oft `KeepNameGenerator` (triviale, deterministische Namen).
Siehe [interface-naming.md](interface-naming.md).

## Bekannte Lücken (Stand dieser Dokumentation)

- Patch-Panel-Ketten (`FrontPort`/`RearPort`) und Circuits (eine Leitung, z.B. Glasfaser zwischen
  Gebäuden: der Pfad geht am anderen Ende des Circuits weiter, wie NetBox' Trace) werden von
  `InterfaceAccess::connected_interfaces` (cable walk) zwar generisch aufgelöst, aber der
  Multi-CHR-Testharness verkabelt bisher nur direkte Interface-zu-Interface-Kabel.
