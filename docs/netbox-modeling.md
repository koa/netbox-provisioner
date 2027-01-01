# Geräte in NetBox modellieren

Diese Anleitung beschreibt, welche NetBox-Features der Provisioner auswertet und wie Router und
Switches gepflegt werden müssen, damit am Ende eine korrekte RouterOS-Konfiguration herauskommt.
Was der Provisioner aus den Daten macht, steht in den anderen Dateien dieses Ordners (siehe
[overview.md](overview.md)).

Grundlage ist ausschließlich das, was `backend/src/netbox/fetch_topology.rs` abfragt und
`backend/src/topology/fetch.rs` auswertet. Alles, was dort nicht vorkommt, ignoriert der
Provisioner, auch wenn es in NetBox gepflegt ist (siehe [Was nicht ausgewertet wird](#was-nicht-ausgewertet-wird)).

## Einmalige Einrichtung in NetBox

Diese Objekte müssen in NetBox existieren, bevor irgendein Gerät provisioniert werden kann.

### Tags

Die Slugs müssen exakt so heißen:

| Tag-Slug      | Wirkung, wenn am Interface gesetzt                            |
|---------------|---------------------------------------------------------------|
| `ospf`        | OSPF (v2 und v3) auf diesem Interface aktivieren              |
| `dhcp`        | DHCP-**Server** auf diesem Interface (nur IPv4)               |
| `dhcp-client` | DHCP-**Client** auf diesem Interface, falls es keine IP hat   |
|               | (mit `ospf` ohne Default-Route: die kommt dann über OSPF)     |
| `nat`         | Uplink, dessen Netz nicht zurückroutet: ausgehend maskieren   |
|               | (mit `dhcp-client` auch ein IPv6-DHCP-Client mit Prefix       |
|               | Delegation, siehe Rezept unten); setzt `internet` voraus      |
| `internet`    | Interface zum Internet (Uplink, auch ohne `nat`)              |
| `bench`       | Anschluss der Werkbank: freier Ethernet-Port eines RouterOS-  |
|               | Geräts, an dem Geräte für das Feld vorbereitet werden; er     |
|               | bekommt `169.254.<n>.1/30` ([Werkbank](bench.md)). Auch an    |
|               | einem Front-Port (Dose): dann der Switch-Port dahinter        |

An einem Gerät sagt der Tag `provisioner`, dass der Provisioner darauf läuft (die Server, auf
denen sein Kubernetes läuft, z.B. sr02 bis sr04). Die Config ändert er nicht. Der Rollout von
Updates nimmt die Geräte, an die deren Kabel gehen (klr-sw-3), und alle, ohne die diese das
Netz nicht erreichen, als Weg des Provisioners: Startet eines davon neu, erreicht der
Provisioner kein Gerät mehr. Diese kommen zuletzt und allein dran, nie als Pilot
([Updates im ganzen Netz](network-update.md)).

An Prefixen markieren drei Tags, woraus der Config-Helper Adressen vergibt
([Config-Helper](config-helper.md#prefixe)). Die Befunde melden einen fehlenden oder fast vollen
Pool (unter 10 % frei; `tunnel-endpoint` nur, wo es Tunnel gibt):

| Tag-Slug          | Bedeutung, wenn am Prefix gesetzt                                   |
|-------------------|---------------------------------------------------------------------|
| `loopback`        | daraus kommen die Loopback-Adressen (je ein Prefix für IPv4 und IPv6) |
| `transfer`        | daraus kommen die Transfernetze zwischen Routern (IPv4 `/31`, IPv6 `/127` für Tunnel) |
| `tunnel-endpoint` | daraus kommen die Adressen an `lo`, von denen Tunnel laufen (IPv6, `/128`) |

`tunnel-endpoint` ändert auch die Config: Ein Tunnel ohne `outside_ip` läuft von der Adresse an
`lo` in diesem Pool ([VPNs](vpn.md#termination-und-aussenadresse)). Das Prefix darf in keiner
BGP-Gruppe liegen, auch nicht unter einem Prefix mit `bgp_groups`: Sonst lernt die Gegenseite
den Weg zum Endpunkt über den Tunnel selbst, und er flattert (Befund `TunnelEndpointCarried`).
Die `bgp_groups` gehören deshalb an die Netze darin, nicht an das ganze delegierte Prefix.

Ein Pool gilt netzweit, solange er keinen Scope hat. Mit einem Scope (Site, Location, Region oder
Site-Gruppe, am Prefix selbst oder an einem Prefix darüber) gilt er nur für die Sites, die der
Scope umfasst, und diese nehmen nur noch ihre eigenen Pools. Ein Standort an einem anderen
Internetanschluss bekommt so sein IPv6-Aggregat als Prefix mit seinem Scope und den
Loopback-Pool darunter ([Pools](config-helper.md#pools)).

Zwei weitere Tags am Prefix geben seinem Netz eine interne Firewall am Gateway
([Interne Firewall](#interne-firewall-gäste--und-geschützte-netze)):

| Tag-Slug    | Bedeutung, wenn am Prefix gesetzt                                   |
|-------------|---------------------------------------------------------------------|
| `guest`     | Gäste-Netz: das Internet, intern nur, was freigegeben ist            |
| `protected` | geschütztes Netz: von innen nur, was freigegeben ist                 |

An einem Service (IPAM → Services) öffnet das Tag `forward` seine Ports vom Internet her
([Freigaben](#freigaben-vom-internet-services-mit-forward)), `guest` für alle Gäste-Netze und
`protected` an einer Adresse in einem geschützten Netz für alle Netze; ein Service ohne sie bleibt
Doku.

An Journal-Einträgen erkennt der Provisioner seine eigenen am Tag `netbox-provisioner`
([Protokoll](protocol.md)); er setzt ihn selbst.

Alle elf Tags lassen sich mit [netbox-import/3-tags.yaml](netbox-import/3-tags.yaml) anlegen
(Customization > Tags > Import, YAML).

`internet` (und `nat`, das es voraussetzt; fehlt es, meldet das der Befund
`NatWithoutInternet`) nimmt das Interface in die Interface-Liste `uplink` auf, die die
Perimeter-Firewall schützt ([firewall.md](firewall.md)): vom Internet herein nur Antworten, ICMP,
SSH mit Bruteforce-Schutz und der Provisioner aus `api_networks`. Auf die Liste können sich auch
von Hand gebaute Firewall-Regeln beziehen (die IPv6-Firewall von router-faesigrund-keller); was
sie hereinlassen, kommt weiter herein, das Verwerfen des Provisioners steht hinter ihnen. Andere
Listen als `uplink` und `maintenance` entfernt ein Apply. `nat` erzeugt zudem `srcnat
action=masquerade out-interface=<Uplink>`.

### Freigaben vom Internet: Services mit `forward`

Ein Service (IPAM → Services) am Gerät, das den Dienst anbietet (ein Gerät ohne RouterOS, z.B.
der Server mit seinem statischen Lease), oder an der VM eines Kubernetes-Clusters, mit seinen
Ports (`tcp/443`, `udp/1194`; NetBox kennt TCP, UDP und SCTP), seinen IP-Adressen und dem Tag
`forward`:

- **IPv4:** Jeder Router mit `nat` der Site leitet jeden Port vom Uplink an die Adresse weiter,
  aussen derselbe Port wie innen (Z3). Hat die Site keinen, tun es die Router mit `nat` und
  `propagate_default_route`, die ihre Router über OSPF erreichen (Nachbarn mit `ospf` im selben
  IPv4-Netz, über beliebig viele Hops): Dorthin gehen auch die Antworten. Die Site ist die des Prefixes der Adresse (oder des
  nächsten darüber mit Site), sonst die des Geräts des Service, sonst die seiner VM (oder die,
  auf die ihr Cluster beschränkt ist; NetBox trägt sie der VM selbst ein), sonst die des
  Geräts, dessen Interface die Adresse hat. Eine LoadBalancer-Adresse, die der Cluster als /32
  per BGP ankündigt, braucht also weder Prefix noch Interface. Ohne Site ist das der Befund
  `ForwardWithoutSite`, ohne Router mit `nat` an ihr und ohne einen erreichten, der die
  Default-Route verteilt, `ForwardWithoutRouter` (beides Fehler).
  Von zwei Routern mit `nat` ist nur einer gedacht in Betrieb zu sein (der andere als
  Ausweichweg): Die Antworten gehen über die Default-Route hinaus, eine Verbindung über den
  anderen bekommt keine. Jeder Port geht pro Router nur an einen Service, der mit der
  kleineren NetBox-ID bekommt ihn, der andere den Befund `ForwardPortTaken` (Fehler).
- **IPv6:** Jeder Router mit einem Interface zum Internet lässt die Ports der Adresse herein
  (die Adresse ist überall dieselbe, ein Prefix routet über jeden Uplink).
- Ein Service mit `forward`, aber ohne Adresse oder Port, öffnet nichts: Befund
  `ForwardIncomplete` (Warnung).

Was das auf den Geräten ergibt: [firewall.md](firewall.md#freigaben).

### Interne Firewall: Gäste- und geschützte Netze

Das Tag kommt an das Prefix des Netzes, nicht an das Interface: Das Gateway (das Interface eines
RouterOS-Geräts mit einer Adresse im Prefix) findet der Generator selbst, so folgt der Schutz dem
Netz, wenn es auf einen anderen Router wandert. Ein Tag an einem der Prefixe (IPv4 oder IPv6)
gilt für das ganze Netz, besser tragen beide dasselbe (sonst der Befund
`InternalFirewallTagsDiffer`). Das Tag gilt nur für dieses Prefix, nicht für die darunter.

- **`guest`:** Die Clients erreichen das Internet, am Router nur DHCP, DNS und ICMP. Intern
  erreichen sie die Netze im Custom Field `guest_access` des Prefixes (Prefixe), die Ports der
  Services mit `guest` (etwa der Drucker) und DNS bei den Servern aus `dns_servers`.
- **`protected`:** Aus anderen internen Netzen kommen nur die Netze im Custom Field
  `protected_access` des Prefixes herein und die Ports der Services mit `protected` an einer
  Adresse im Netz; aus dem Netz hinaus geht alles, die Antworten kommen zurück.

Das Gateway darf kein `ospf` haben: Über ein solches Interface wird ein Router erreicht, und es
bekommt keine Regeln (Befund `InternalFirewallOnOspf`). Hat kein RouterOS-Gerät eine Adresse im
Prefix, setzt niemand Regeln (`InternalFirewallWithoutGateway`). Die Regeln im Einzelnen:
[firewall.md](firewall.md#interne-firewall).

### Config Context `dns_servers`

```json
{"dns_servers": ["172.31.88.2", "2a02:16a:fe00:1a0::10:5", "172.16.1.4", "fd7e:907d:34ab::4"]}
```

Die DNS-Server der Client-Netze, der erste wird zuerst gefragt (z.B. Blocky mit Adfilter, dann
ein Fallback). Zuweisen wie jeder Config Context, z.B. pro Tenant oder Site. Der Provisioner
verteilt die IPv4-Server per DHCP und die IPv6-Server per Router Advertisement (RDNSS), letzteres
nur auf den Interfaces, deren /64 das Gerät ankündigt (ein Client-Netz mit `dhcp`). Nur dort
sendet ein Gerät überhaupt Router Advertisements; eines ohne solches Interface (ein AP, ein
Switch im VXLAN eines WLANs) sendet keine, sonst nähmen die Clients es als Default-Router. Jedes Gerät fragt die Server auch selbst
(`/ip dns servers`), beantwortet aber keine DNS-Anfragen (`allow-remote-requests=no`). Steht
eine eigene Adresse des Geräts in der Liste (im Beispiel die Loopbacks von
router-faesigrund-keller), ist es selbst ein Resolver: Es fragt nur die übrigen Server und
beantwortet Anfragen; die Perimeter-Firewall hält das Internet davon fern.

**Reserve: die Router mit Internet-Zugang.** Ein Router mit einem Interface mit Tag `internet`
bekommt seinen DNS von seinem Uplink (`use-peer-dns`) und beantwortet Anfragen
(`allow-remote-requests=yes`; die Firewall lässt sie nur von innen zu, nie vom Uplink). So
funktioniert DNS im örtlichen Netz auch, wenn die Server aus `dns_servers` ausfallen. Alle Router
und DHCP-Server desselben OSPF-Netzes bekommen die Loopbacks (IPv4 und IPv6) aller dieser Router
**hinter** den Servern aus `dns_servers`: per DHCP und Router Advertisement an die Clients, und als
eigene Server (`/ip dns servers`). Das OSPF-Netz sind die Router, die über gemeinsame IPv4-Netze
von `ospf`-Interfaces zusammenhängen; ein VPN verbindet keine (Router in einem anderen Netz sind
keine Reserve). Ein Router mit Internet-Zugang selbst fragt keine anderen solchen Router (zwei,
die sich gegenseitig fragten, gäben eine Anfrage im Kreis), seine Clients bekommen aber alle,
auch ihn. Im Gäste-Netz (`guest`) lässt die Firewall die Reserve zu.

### Config Context `ssh_stage_time`, `ssh_blacklist_time`

```json
{"ssh_stage_time": 60, "ssh_blacklist_time": 600}
```

Die Zeiten des SSH-Bruteforce-Schutzes der Perimeter-Firewall in Sekunden
([firewall.md](firewall.md#perimeter-firewall)): wie lange eine neue SSH-Verbindung ihre Quelle in
einer Stufe hält (ohne: 60) und wie lange eine erwischte Quelle gesperrt bleibt (ohne: 600,
10 Minuten). Länger ist riskant: Wer sich von aussen ein paarmal vertippt, sperrt sich selbst so
lange aus.

### Custom Fields

| Objekt-Typ          | Name                   | Typ                          | Zweck                                         |
|---------------------|------------------------|------------------------------|-----------------------------------------------|
| Tenant              | `mikrotik_credentials` | Text                         | Name eines Zugangsdaten-Eintrags im Provisioner |
| Device              | `wlan_group`           | Objekt → Wireless LAN Group  | Gerät ist Access Point dieser WLAN-Gruppe     |
| Device              | `propagate_default_route` | Boolean                   | OSPF gibt die Default-Route des Geräts weiter |
| Wireless LAN Group  | `controller`           | Objekt → Device              | CAPsMAN-Controller der Gruppe                 |
| Wireless LAN Group  | `wlan_mgmt`            | Objekt → VLAN                | Management-VLAN der Gruppe                    |
| VLAN Group          | `vxlan_vni`            | Integer                      | VLANs der Gruppe über VXLAN verbinden         |
| Prefix              | `dhcp_lease_time`      | Integer (Sekunden)           | Lease-Zeit des DHCP-Servers dieses Netzes     |
| Prefix              | `guest_access`         | Mehrere Objekte → Prefix     | Netze, die die Gäste eines `guest`-Prefixes erreichen |
| Prefix              | `protected_access`     | Mehrere Objekte → Prefix     | Netze, die ein `protected`-Prefix erreichen   |
| Wireless Link       | `rf_country`           | Text                         | Land beider Enden einer Funkbrücke übersteuern |
| Wireless Link       | `rf_frequency_mode`    | Selection                    | Frequency Mode beider Enden übersteuern       |
| Journal Entry       | `provisioner_job`      | JSON                         | Stand eines Jobs, vom Provisioner geschrieben |
| Device              | `map_position`         | JSON                         | Position auf der Netz-Karte, von dort publiziert |
| Device              | `watchdog_target`      | Text (mit Regex)             | was der Ping-Watchdog überwacht (leer: Parent, `none`, IPv4) |
| Site, Device        | `auto_rollout`         | Boolean                      | Änderungen automatisch ausrollen; am Gerät `false` nimmt es aus |
| Circuit             | `geo_path`             | JSON                         | Verlauf im Gelände, vom cable-editor geschrieben (Landkarte) |

Die Namen müssen exakt stimmen. Anlegen, Werte und Wirkung im Einzelnen:
[custom-fields.md](custom-fields.md).

### Weitere Stammdaten

- **Platform** mit Name `routeros`: markiert ein Gerät als RouterOS-Gerät. Die Geräteliste im
  Frontend filtert darauf (`has_routeros`).
- **IP-Range-Rolle** mit Slug `dhcp`: markiert eine IP-Range als DHCP-Pool.
- **VLAN-Gruppe(n)**: jedes VLAN muss in einer VLAN-Gruppe liegen (siehe [VLANs](#vlans)).
- **Regionen**: Die oberste Region einer Site ist das Land, mit dem ISO-3166-Code als Slug (z.B.
  Region „Schweiz“, Slug `ch`). Darunter dürfen beliebige weitere Regionen hängen; ausgewertet
  werden bis zu sechs Ebenen. Gebraucht wird das Land für die Funkregeln einer
  [Funkbrücke](#funkbrücke). Regionen und Site-Gruppen (ebenfalls bis zu sechs Ebenen) können
  auch der Scope eines Pools für mehrere Sites sein (siehe [Tags](#tags) am Prefix).

## Besitz (Anwohner)

Ein Anwohner (Haushalt, Firma) ist ein **Owner** in NetBox (Feld `owner`, NetBox 4.7), in einer
Owner Group (NetBox verlangt eine; der Provisioner beachtet sie nicht). Gelesen wird `owner` an
**Gerät**, **Interface**, **Front-Port** und **VLAN**, gesetzt nur von Admins:

- ein Gerät gehört ihm mit allen seinen Ports;
- eine **Dose in der Wohnung** ist ein Front-Port mit `owner`: Das Gerät ist die Wand (nach dem
  Raum benannt, z. B. „Büro Ecke“), der Front-Port die Buchse („links“), sein Label ein
  Name für den Anwohner (optional). An die Vorderseite kommt das Kabel seines Geräts, der
  Rear-Port ist hinter der Wand zum Panel oder Switch gekabelt. Das Netz der Dose ist das des
  Switch-Ports, bei dem der Weg über den Rear-Port ankommt: sein untagged VLAN, sonst das seiner
  Bridge;
- ein Port eines fremden Geräts (ein Port am Switch des Betreibers) über `owner` am Interface;
- ein VLAN ist sein Netz; die WLANs auf seinen VLANs gehören ihm damit, und deren WLAN-Gruppe
  ist seine. `owner` am Wireless LAN wird nicht gelesen.

Die Anwohneransicht gruppiert nach Site und darin nach der **Location** des Geräts mit den
Locations, in denen sie liegt („1. OG › Wohnung Meier“). Die Wand einer Dose gehört also in
die Location ihrer Wohnung oder ihres Raums.

Was ihm gehört, berechnet `topology::ownership`. Auf die Konfiguration der Geräte hat der
Besitz keinen Einfluss. Wer sich als welcher Anwohner anmeldet, steht unter
[Rollen](self-service.md#rollen).

## Zugangsdaten

Der Provisioner speichert keine Passwörter in NetBox. Stattdessen:

1. In der Provisioner-Konfiguration (`config.yaml`, Abschnitt `settings`) einen benannten Eintrag
   anlegen:
   ```yaml
   settings:
     mikrotik_credentials:
       standort-berg:
         user: provisioner     # optional, Standard: admin
         password: "..."
   ```
2. Am **Tenant** das Custom Field `mikrotik_credentials` auf diesen Namen setzen
   (`standort-berg`).

Der Tenant wird in dieser Reihenfolge gesucht: Tenant des Geräts, dann Tenant der Location, dann
Tenant der Site. Der erste Tenant, der das Feld gesetzt hat, gewinnt. Findet sich keiner, ist das
Gerät nicht erreichbar. Im Frontend kann man dann noch Ad-hoc-Zugangsdaten eingeben.

## Gerät (Device)

| NetBox-Feld                  | Verwendung                                                              |
|------------------------------|-------------------------------------------------------------------------|
| Name                         | `/system identity`; außerdem Teil generierter Bridge-Namen              |
| Platform                     | `routeros` = RouterOS-Gerät                                             |
| Tenant / Location / Site     | Zugangsdaten (siehe oben)                                               |
| Primary IPv6 / Primary IPv4  | **Management-Adresse**: der Provisioner verbindet sich zur primären IPv6, falls gesetzt, sonst zur primären IPv4 |
| Primary IPv4                 | **OSPF-Router-ID** und **VXLAN-VTEP-Adresse**. Ohne primäre IPv4 wird **kein OSPF** generiert |
| Custom Field `wlan_group`    | nur für Access Points, siehe [WLAN](#wlan)                              |
| Custom Field `propagate_default_route` | nur am Router mit dem Internet-Uplink: OSPF gibt seine Default-Route weiter; sonst keine (`originate-default=never`) |

Das **Board-Modell** kommt nicht aus NetBox, sondern wird live vom Gerät gelesen
(`/system/routerboard`). Das `model` des Device Types soll genau das sein, was das Gerät dort
als `model` meldet (Gross- und Kleinschreibung, Leerzeichen und ein führendes `RB` zählen
nicht; eine Revision wie `r2` schon): Sonst warnt der Kopf der Geräteseite. Unterstützt sind nur die Modelle in
`backend/src/device/ros/hw_facts.rs`: `RB750Gr3`, `RB960PGS`, `RB962UiGS-5HacT2HnT`,
`RBwAPG-5HacD2HnD`, `RBwAPG-5HacT2HnD` (erster wAP ac, nur `wireless`), `RBcAP2n` (cAP 2n, nur `wireless`), `Groove A-52HPn` (nur `wireless`), `RB750GL`, `C52iG-5HaxD2HaxD`, `cAPGi-5HaxD2HaxD`, `CRS109-8G-1S-2HnD`, `CRS125-24G-1S`, `CRS309-1G-8S+`, `CRS318-16P-2S+`,
`CRS326-24G-2S+`, `CRS354-48G-4S+2Q+`, `CCR1009-7G-1C-1S+`, `CCR1009-8G-1S-1S+`, `CCR2004-1G-12S+2XS`, dazu `RB941-2nD` (hAP lite), `RB5009UPr+S+`, `wAPG-5HaxD2HaxD` (wAP ax), die Boards
der [Funkbrücken](#funkbrücke) und `RB912UAG-2HPnD`. Ein **anderes Modell** bekommt sein
**Board-Profil** (Custom Field `hw_profile` am Device Type, [Custom Fields](custom-fields.md),
[Board-Profile](concepts/board-profiles.md)): auf der Geräteseite „Weitere Aktionen“ → „Board
erfassen“ liest es vom laufenden Gerät. Ohne Profil und ohne Eintrag in `hw_facts.rs` bricht die
Generierung mit `NoPortsFound` ab.

**Empfehlung:** Die primäre IPv4 auf das Loopback-Interface legen (siehe unten). Dann ist die
Router-ID stabil, und die VTEP-Adresse hängt an keinem physischen Link.

## Interfaces

### Namen müssen den RouterOS-Standardnamen entsprechen

Der Provisioner erkennt ein Interface nur am **Namen** als physischen Port (`PhysicalPortId::from_str`):

| NetBox-Interface-Name | wird zu                                           |
|-----------------------|---------------------------------------------------|
| `ether<N>`            | Ethernet-Port N (`/interface ethernet`, `ether<N>`) |
| `sfp-sfpplus<N>`      | SFP+-Port N                                       |
| `sfpplus<N>`          | SFP+-Port N ohne SFP (der zweite Käfig eines `CRS226…`) |
| `sfp<N>`              | SFP-Port N (z.B. `RB962…`, `CRS109…`)             |
| `combo<N>`            | Combo-Port N (z.B. `CCR1009…`)                    |
| `qsfpplus<N>-<L>`     | Lane L des QSFP+-Ports N (z.B. `CRS354…`)         |
| `wlan<N>`             | Radio des `wireless`-Pakets (`/interface/wireless`): Funkbrücke (siehe [Funkbrücke](#funkbrücke)) oder, auf einem AP, Radio des klassischen CAPsMAN |
| `wlan60-<N>`          | 60-GHz-Funk-Port (`/interface/w60g`, siehe [Funkbrücke](#funkbrücke)) |
| `wifi<N>`             | Radio von `/interface/wifi` (`wifi-qcom`, `wifi-qcom-ac`): auf einem AP Radio eines CAP (siehe [WLAN](#wlan)) |
| `lo`                  | Loopback                                          |
| alles andere          | **virtuelles** Interface (Bridge, VLAN-Interface …) |

Die NetBox-Namen bleiben also immer `ether1`, `ether2` usw. Den sprechenden Namen auf dem Gerät
(z.B. `e03-ap-keller`) erzeugt der Provisioner selbst aus Port und **Label** (siehe
[interface-naming.md](interface-naming.md)). Der menschenlesbare Teil gehört deshalb ins Feld
**Label**, nicht in den Namen.

Der Name muss **exakt** passen: `uplink-ether3` oder `ether3-alt` sind virtuelle Interfaces, kein
Port.

QSFP+-Ports heißen in RouterOS immer pro Lane, auch ohne Breakout-Kabel: `qsfpplus1-1` ist dann
der ganze 40G-Port. Bei einem Breakout-Kabel (ein QSFP+-Port auf vier SFP+-Gegenstellen) pro
genutzter Lane ein Interface `qsfpplus1-1`, `qsfpplus1-2`… anlegen, mit eigenem Kabel und eigener
IP. Ein NetBox-Interface `qsfpplus1` ohne Lane ist kein Port und wird ignoriert; es kann entfernt
werden.

### Felder pro Interface

| NetBox-Feld          | Verwendung                                                                 |
|----------------------|----------------------------------------------------------------------------|
| Name                 | Port-Erkennung (siehe oben)                                                |
| Label                | sprechender Name auf dem Gerät, z.B. Label `AP Keller` an `ether3` → `e03-ap-keller` |
| Type                 | nur relevant für `lo`: das Loopback muss Typ **Virtual** haben             |
| Bridge               | Mitglied welcher Bridge (siehe [Bridges](#bridges-und-vlans))              |
| 802.1Q: Untagged VLAN | Access-VLAN des Ports bzw. VLAN eines VLAN-Interfaces                     |
| 802.1Q: Tagged VLANs | getaggte VLANs (Trunk)                                                     |
| IP Addresses         | IP-Adressen auf dem Interface                                              |
| Tags                 | `ospf`, `dhcp`, `dhcp-client`, `nat` (siehe oben)                          |
| PoE Mode             | `PSE` → PoE-Ausgang `auto-on`, mit einem passiven **PoE Type** (`Passive 24V/48V …`) `forced-on`, sonst `off` (nur auf PoE-fähigen Boards). `auto-on` speist erst, wenn RouterOS eine Last erkennt, eine UISP Wave Nano erkennt es nicht; `forced-on` legt die Spannung ohne Prüfung an, deshalb nur, wenn das Gerät am anderen Ende passives PoE nimmt; das Gerät am anderen Kabelende gilt als von diesem Port gespeist. Ein Update startet das speisende Gerät erst neu, wenn kein gespeistes (auch weiter unten in der Kette) mehr ein Update macht. Würde Anwenden an einem Port mit eingeschaltetem PoE-Ausgang diesen ausschalten, warnt die Geräteseite davor. `PD` am gespeisten Port hält die Gegenseite fest (Helfer „PoE“), der Generator braucht es nicht. `PSE` geht auch ohne Kabel (PoE an, bevor das Gerät dort erfasst ist; „Neues Gerät“ gibt ihm dann `PD`). Die Live-Prüfung der Interfaces meldet `PSE` an einem Port ohne PoE-out oder verkabelt ohne Last, einen speisenden Port, dessen Gegenüber nicht `PD` ist („PoE vervollständigen“), und `PD` an einem Port, an dem das Gerät speist; „Kein PoE“ im Helfer entfernt einen Eintrag samt Gegenstück |
| MTU                  | L3-MTU eines Ethernet-Ports oder `wlan`-Radios, siehe [MTU](#mtu) |
| Speed, Duplex        | feste Geschwindigkeit eines Ethernet-Ports ohne Autonegotiation, siehe [Feste Geschwindigkeit](#feste-geschwindigkeit) |
| RF Role, RF Channel Frequency/Width, TX Power | Funk-Port einer [Funkbrücke](#funkbrücke) |
| Wireless Link        | SSID, PSK und Funkregeln einer [Funkbrücke](#funkbrücke)                   |
| Cable                | Namensgenerierung, wenn kein Label gesetzt ist; Weg für die Ersteinrichtung; der Typ (DAC, Glasfaser, Kupfer) für eine [feste Geschwindigkeit](#feste-geschwindigkeit) |

Der 802.1Q-Mode selbst (Access/Tagged) wird nicht ausgewertet. NetBox verlangt ihn aber, damit
man VLANs zuweisen kann.

### Feste Geschwindigkeit

Ohne `Speed` in NetBox handelt ein Port die Geschwindigkeit aus (`auto-negotiation=yes`). Mit
`Speed` läuft er fest damit, ohne Autonegotiation: Ein QSFP+-Breakout an einem DAC (klr-sw-1
`qsfpplus1-1`) kommt nur so hoch. RouterOS nennt die Geschwindigkeit mit dem Medium
(`10G-baseCR` Twinax, `10G-baseSR-LR` Optik, `10G-baseT` Kupfer); bei einem SFP-/QSFP-Käfig
ergibt es sich aus dem **Typ des Kabels** (`DAC (Passive/Active)`, `SMF…`/`MMF…`/`AOC`,
`CAT…`), ohne Typ schlägt die Generierung fehl. `Duplex` zählt nur bei Kupfer bis 1G
(`Half`, sonst voll).

- **Beide Enden brauchen dieselbe Speed** (wenn am anderen Ende RouterOS läuft), sonst schlägt
  die Generierung fehl: Fest gegen Autonegotiation gibt keinen Link.
- Eine Geschwindigkeit, die das Board am Port nicht anbietet (`advertise`), lehnt die
  Generierung ab.
- Zurück auf Autonegotiation (Speed gelöscht) bleibt die alte `speed` auf dem Gerät stehen:
  RouterOS lehnt sie leer ab und braucht sie dann nicht.

### MTU

Ohne MTU in NetBox behält ein Port die 1500 von RouterOS. Mit MTU bekommt ein Ethernet-Port oder
ein `wlan`-Radio diese L3-MTU (`mtu`) und eine L2-MTU (`l2mtu`), die sie samt VLAN-Tag trägt: die
des Boards, mindestens MTU + 4. Auf anderen Interfaces (Bridge, VLAN, `wifi`, `wlan60`) lehnt die
Generierung eine MTU ab; eine Bridge nimmt die kleinste MTU ihrer Ports.

- **Beide Enden eines Kabels brauchen dieselbe MTU** (ohne Angabe 1500), sonst schlägt die
  Generierung fehl: OSPF bildet nur zwischen gleichen MTUs eine Nachbarschaft, und RouterOS 7 hat
  kein `mtu-ignore`. Das gilt für die ganze Strecke: über eine Funkbrücke tragen auch die Ports
  und Radios der Brückengeräte die MTU.
- **Wofür:** VXLAN braucht für einen vollen, getaggten Client-Frame (1518 Byte) außen 1554 Byte
  (über IPv4) bzw. 1574 (über IPv6). Mit MTU 1500 auf den Transportstrecken wird er fragmentiert.
  Im Lab haben alle Strecken zwischen den Geräten **2000**: Das liegt unter dem kleinsten Maximum
  der Boards dort (2290 der `wireless`-Radios; ein hEX liegt vermutlich bei etwa 2026), Jumbo
  Frames gehen deshalb nicht. Clients bleiben bei 1500.
- **Umstellen:** Bis beide Enden einer Strecke umgestellt sind, ist sie für OSPF unterbrochen.
  Deshalb vom Einstieg des Provisioners nach außen anwenden: Jedes weitere Gerät erreicht der
  Provisioner dann über den Nachbarn am Kabel ([Ersteinrichtung](#ersteinrichtung-über-mac-telnet),
  den Weg über das Gerät des Management-Proxys zuerst), und sein Apply stellt die Strecke zum
  schon umgestellten Nachbarn wieder her.
- **Funk:** Eine neue MTU startet ein `wlan`-Radio neu. Auf einem DFS-Kanal hört es danach erst
  auf Radar, bevor es sendet; im Wetterradar-Bereich (5600–5650 MHz) dauert das nach ETSI
  10 Minuten (im Lab gemessen). So lange ist die Funkbrücke weg.

### Ersteinrichtung über MAC-Telnet

Ein neues Gerät (Werkseinstellung oder ohne Adresse) richtet der Provisioner per Knopf auf der
Geräteseite über einen erreichbaren Nachbarn ein: Der Nachbar öffnet an seinem Port MAC-Telnet
zum neuen Gerät und setzt dort Passwort, Adresse und API. Dafür braucht das neue Gerät in NetBox
einen Port mit:

- einer **IPv4-Adresse** (auf dem Port selbst oder auf der Bridge, zu der er gehört), und
- einem **Kabel** zu einem Port des Nachbarn, der eine IPv4-Adresse im selben Netz hat.

MAC-Adressen werden in NetBox nicht gepflegt. Welches physische Gerät die Konfiguration bekommt,
wählt man auf der Geräteseite aus: Dort steht, was der Nachbar an seinem Port per Neighbor
Discovery sieht (Identity, Board, Version, MAC), oder man gibt die MAC von Hand ein. Hinter einer
Funkbrücke sieht der Nachbar auch Geräte, die weiter weg sind.

MAC-Telnet und Neighbor Discovery laufen auf einem konfigurierten Gerät nur an den Ports der
Interface-Liste `maintenance`: Ports mit Kabel zu einem Gerät mit RouterOS, Funkstrecken und
freie Ports (in NetBox ohne Kabel, Adresse, VLAN und Bridge, oder dort gar nicht vorhanden). An
Kunden-Ports kündigt sich der Router nicht an. Für ein neues Gerät muss der Port des Nachbarn
deshalb in dieser Liste sein: frei, oder mit dem Kabel in NetBox und danach beim Nachbarn
angewendet. Das gilt für MAC-Telnet schon länger, die Discovery folgt jetzt derselben Liste.

Ein Heim-AP (z.B. wAP ac) hat im Werkszustand ether1 als WAN: Firewall, und weder MAC-Telnet
noch Neighbor Discovery auf diesem Port. Der Nachbar sieht ihn dann nicht. So einen AP mit dem
Reset-Knopf in den **CAPs-Modus** zurücksetzen (halten, bis die LED blinkt, dann noch etwa 5 s,
bis sie dauerhaft leuchtet, und loslassen): ether1 ist dann ein normaler Management-Port. Den
CAP, den dieser Modus einschaltet, schaltet die Ersteinrichtung wieder aus (sonst lehnt RouterOS
das Umbenennen der Funkmodule ab); das Anwenden setzt ihn danach so, wie NetBox es vorgibt.

Antwortet das Gerät zwischendurch nicht (es bootet noch oder ist ausgelastet), bricht MAC-Telnet
die Sitzung ab oder meldet sogar ein falsches Passwort. Die Ersteinrichtung versucht es darum
bis zu zwei Minuten lang wieder; erst dann meldet sie „abgelehnt“ oder „keine Antwort“. Falsche
Zugangsdaten zeigen sich also erst nach dieser Zeit. Den Port aus der Werks-Bridge nimmt das
Gerät erst, wenn keine MAC-Telnet-Sitzung mehr offen ist: Eine eigene Sitzung zum neuen Gerät
während der Einrichtung schliessen.

Bis zum ersten Anwenden (das OSPF bringt) erreicht der Provisioner das neue Gerät über einen
SSH-Tunnel zum Nachbarn: Die Verbindungen kommen von der Adresse des Nachbarn auf dem Kabel, das
neue Gerät braucht also keine Route zurück. Dafür setzt die generierte Konfiguration auf jedem
Gerät `/ip ssh forwarding-enabled=local`; ein Nachbar muss also selbst schon einmal angewendet
worden sein.

### Loopback

Ein Interface mit Name `lo` und Typ **Virtual** anlegen und ihm eine `/32`- (bzw. `/128`-)Adresse
geben. Die erste IP darauf wird als Loopback-Adresse gesetzt. Diese Adresse in der Regel auch als
primäre IPv4 des Geräts markieren.

## Bridges und VLANs

### Bridges

Eine Bridge muss man nur anlegen, wenn man sie wirklich braucht. Jedes Interface, das eine VLAN
trägt und keine Bridge nennt, landet automatisch auf der **Standard-Bridge** des Geräts (`bridge`,
auf einem Access Point `bridge-caps`). Eine eigene Bridge braucht man nur für:

- eine **flache Port-Gruppe ohne VLAN** (z.B. ein Switch-LAN, dessen Ports keine VLAN tragen),
- ein bewusst **getrenntes L2-Segment** mit eigener Bridge,
- einen eigenen Bridge-Namen.

Eine Bridge wird in NetBox als **virtuelles Interface** am Gerät angelegt (Typ Bridge). Alle
Ports, VLAN-Interfaces und IPs, die dazugehören sollen, bekommen im Feld **Bridge** diese Bridge
eingetragen.

- Der Name der Bridge in NetBox wird **nicht** übernommen. Auf dem Gerät heißt sie
  `bridge-<name-des-bridge-interfaces>` (z.B. NetBox-Name `sw` → `bridge-sw`).
- Ob daraus eine einfache Bridge, eine VLAN-Filtering-Bridge oder gar keine Bridge wird, entscheidet
  der Provisioner selbst (siehe [l2-generation.md](l2-generation.md)). Ein Port ohne Bridge und
  ohne VLAN bleibt ein eigenständiger Port.
- Wo der Switch-Chip VLAN-Filtering in Hardware kann (CRS3xx, RB5009, hEX u.a.), werden die
  Bridges VLANs einer einzigen Bridge, denn jeder Chip ausser CRS1xx/2xx übernimmt nur eine
  Bridge in Hardware; eine Bridge ohne VLAN bekommt eine lokale VLAN-ID ab 4094 abwärts
  ([l2-generation.md](l2-generation.md#nach-dem-switch-chip-l2setupfor_switch_chips)). In NetBox
  ändert sich dafür nichts. Auf einem CRS1xx/2xx kommen die VLANs stattdessen in die Switch-Tabellen,
  die Bridge bleibt ohne VLAN-Filtering
  ([l2-generation.md](l2-generation.md#nach-dem-switch-chip-l2setupfor_switch_chips)).
- Führt eine modellierte Bridge eine VLAN, kommen bridge-lose Ports und VLAN-Interfaces mit
  derselben VLAN in diese Bridge statt in die Standard-Bridge. Ein bridge-loser Trunk-Port darf
  dadurch nicht auf zwei Bridges verteilt werden (`PortInMultipleBridges`).
- Hat die Bridge ein **Untagged VLAN**, sind alle ihre Ports ohne eigenes VLAN in diesem VLAN. So
  lässt sich ein ganzes Switch-LAN in ein VLAN legen, ohne jeden Port einzeln zu setzen.
- **Tags an der Bridge gelten für alle VLANs dieser Bridge.** Die Tags `ospf`/`dhcp`/`dhcp-client`
  werden bei Bridges vom Bridge-Interface gelesen, nicht von den Bridge-Ports. `dhcp` an der Bridge
  aktiviert also einen DHCP-Server auf **jeder** VLAN der Bridge, die eine IP hat. Zusätzlich
  zählen die Tags des VLAN-Interfaces, das die IP einer VLAN trägt (siehe unten).

### VLANs

- Jedes VLAN muss in einer **VLAN-Gruppe** liegen. Der Provisioner liest VLANs nur über die
  VLAN-Gruppen. Ein VLAN ohne Gruppe ist für ihn unsichtbar: ein Port, der es referenziert, bekommt
  dann eine synthetische VLAN-ID ab 60000 statt der echten.
- Dieselbe VLAN-ID darf auf einem Gerät nicht in zwei modellierten Bridges vorkommen, und zwei
  verschiedene VLANs mit derselben VID dürfen nicht auf demselben Gerät landen. Sonst bricht die
  Generierung mit `AmbiguousVlanIds` ab.
- Der VLAN-Name fließt in den Interface-Namen ein (`vlan-<name>-<vid>`).

### L3 auf einem VLAN (Gateway-Adresse)

Für eine IP-Adresse auf einem VLAN ein **virtuelles Interface** anlegen (Typ Virtual) mit:
- **Untagged VLAN** = das VLAN,
- **IP Address** = die Gateway-Adresse,
- **Bridge** = die Bridge, falls das VLAN auf einer modellierten Bridge liegt. Ohne Bridge kommt
  das VLAN-Interface auf die Bridge, die dieses VLAN führt, sonst auf die Standard-Bridge.
- **Tags** `dhcp`/`dhcp-client`/`ospf` für dieses VLAN.

Der Provisioner legt dafür ein `/interface vlan` auf der Bridge an und setzt die IP dort. Die IP
nie direkt an einen Bridge-Port hängen; ein Bridge-Mitglied kann in RouterOS keine eigene IP
tragen.

## IP-Adressen, Prefixe und DHCP

- **Kein reines L2-Gerät mit RouterOS:** Jedes RouterOS-Gerät braucht seine Loopback und
  OSPF; eines ohne Adresse ist ein Fehler (`NoLoopback`, `NoPrimaryIpv4`) und bekommt keinen
  DHCP-Client. Eine reine L2-Brücke läuft nicht mit RouterOS: NetBox braucht für sie nur den
  DHCP-Server und die IP-Range, aus denen sie ihre Management-Adresse bekommt.
- Zu jeder IP-Adresse muss ein **Prefix** mit genau derselben Länge existieren (Adresse
  `192.168.50.1/24` braucht Prefix `192.168.50.0/24`). Für DHCP-Server ist das zwingend,
  sonst `MissingPrefixOnIpAddress`.
- **DHCP-Pool explizit:** im Prefix eine **IP-Range** mit Rolle `dhcp` anlegen. Start und Ende
  müssen im selben Prefix liegen.
- **DHCP-Pool automatisch:** ohne `dhcp`-Range nimmt der Provisioner den gesamten freien Rest des
  Prefixes, abzüglich aller dort vergebenen IP-Adressen, Kind-Prefixe und anderen Ranges.
- **Lease-Zeit:** Custom Field `dhcp_lease_time` am Prefix, in Sekunden; leer (oder 0) bleibt
  es bei RouterOS' 30 min. Eine kurze Lease braucht ein Netz, dessen Clients bei einem Ausfall
  schnell zu einem anderen Server wechseln sollen (Funkbrücke mit zwei DHCP-Seiten, der Helfer
  setzt dort 120 s).
- **Mehrere IPv4-Netze an einem Interface mit `dhcp`:** RouterOS nimmt nur einen DHCP-Server pro
  Interface. Das erste Netz mit freien Adressen legt ihn an, jedes weitere hängt seine Adressen an
  dessen Pool und bekommt einen eigenen Netz-Eintrag (Gateway, DNS). Welches Netz ein Client
  bekommt, lässt sich nicht steuern; die Lease-Zeit ist die kürzeste der Netze. Ein Netz ohne freie Adresse (ein Transfernetz, dessen
  Adressen alle vergeben sind) bekommt nichts.
- Ein IPv6-/64 an einem Interface mit `dhcp` wird per Router Advertisement angekündigt
  (`advertise=yes`, SLAAC). Andere IPv6-Adressen nicht.
- Gateway des DHCP-Netzes ist die eigene Adresse des Routers auf diesem Interface. DNS-Server
  sind die aus dem Config Context `dns_servers`. Ohne diesen ist es ebenfalls die eigene Adresse,
  und der Router beantwortet DNS-Anfragen (`allow-remote-requests=yes`). Dahinter stehen immer
  die Router mit Internet-Zugang des OSPF-Netzes als Reserve (siehe
  [`dns_servers`](#config-context-dns_servers)). Hat er selbst keinen `dhcp-client`, lernt er
  keinen DNS-Server und fragt nur diese Reserve.
- **Statische DHCP-Leases:** ein Gerät ohne RouterOS (Device Type beliebig, z.B. „Generic“,
  Rolle z.B. „Client“) mit einem Interface, das eine **primäre MAC-Adresse** und eine IPv4 im
  Prefix eines `dhcp`-Interfaces hat, ist ein statischer Lease dieses Servers: Adresse und MAC
  aus NetBox, der Gerätename als Kommentar, sonst RouterOS' Vorgaben. Die Adresse fällt aus dem
  automatischen Pool; bleibt keiner übrig (ein /30 mit einem Client), vergibt der Server nur die
  Leases (`address-pool=static-only`). Der Provisioner verwaltet die statischen Leases ganz: einer, den NetBox
  nicht kennt, wird beim Anwenden entfernt; dynamische bleiben. Die Live-Prüfung der Interfaces
  zeigt solche vorher, mit „Lease übernehmen“ ([Config-Helper](config-helper.md#lease-übernehmen)).
  Eine MAC, die dem Interface nur zugeordnet ist, genügt nicht: NetBox macht sie nicht von
  selbst zur primären (am Interface „Primary MAC address“ wählen). Hat das Interface MACs, aber
  keine primäre, ist das der Befund `LeaseMacNotPrimary` (Fehler, am Router und am Client); ein
  Client ganz ohne MAC (die Adresse am Gerät selbst eingestellt) ist keiner.
  MikroTik-Geräte selbst werden nie über eine MAC in NetBox erkannt.

## Rezept: Router

Beispiel: Core-Router mit Uplink, OSPF zu zwei Nachbarn und einem Kunden-Port.

1. **Gerät** anlegen: Name, Platform `routeros`, Tenant mit `mikrotik_credentials`.
2. **Loopback**: Interface `lo`, Typ Virtual, IP `172.16.1.1/32`. Diese IP als **Primary IPv4**
   markieren. Optional eine IPv6 als **Primary IPv6** (wird dann Management-Adresse).
3. **Transit-Links zu OSPF-Nachbarn**: auf `ether1`, `ether2` je eine Transfer-IP (z.B.
   `10.172.12.65/30`), Tag `ospf`, Label mit dem Ziel (z.B. `Kirche`). Ohne Bridge, ohne VLAN →
   eigenständige Ports.
4. **Kabel** zu den Nachbargeräten in NetBox eintragen. Das ist nicht nötig für die Config, hilft
   aber bei der Namensgebung, falls kein Label gesetzt ist.
5. **Kunden-/Haushalts-Port** mit DHCP: `ether5` mit Label `Bachmann Dachboden`, IP
   `192.168.30.1/24`, Tags `dhcp`. Prefix `192.168.30.0/24` muss existieren.
6. **Uplink ohne feste IP**: `ether8` mit Tag `dhcp-client` und ohne IP, dazu `nat`, wenn das Netz
   dahinter die eigenen Netze nicht kennt (keine Route zurück). Ist das der Uplink ins Internet,
   am Gerät `propagate_default_route` setzen, damit OSPF die Default-Route an die anderen Router
   weitergibt. Bei einem Uplink in ein Netz, das selbst eine Default-Route hat (z.B. ein Lab am
   produktiven Netz), nicht: die Default-Route ginge sonst in jenes Netz zurück.
   Mit `dhcp-client` und `nat` bekommt der Uplink auch einen IPv6-DHCP-Client, der eine Adresse
   und einen Prefix anfragt (`request=address,prefix`): Der Prefix kommt in den Pool
   `pd-<Interface>` (Stücke von /64), noch nimmt kein Netz daraus; die Default-Route wie beim
   IPv4-Client. Hat das Gerät dort schon einen Client, behält er seine übrigen Einstellungen und
   den Namen seines Pools. Clients an anderen Interfaces bleiben, wie sie sind.

## Rezept: Switch mit Haushalts-VLANs

Beispiel: Switch mit getaggtem Uplink, zwei Haushalts-VLANs als Access-Ports, Management per OSPF.

1. **Gerät** wie oben (Platform, Tenant, Loopback, Primary IPv4).
2. **VLAN-Gruppe** mit den Haushalts-VLANs anlegen, z.B. `haushalt-10` (VID 10), `haushalt-20`
   (VID 20).
3. **Bridge**: virtuelles Interface `sw`, Typ Bridge. Tag `ospf` hier setzen, falls OSPF über
   die VLANs laufen soll (gilt dann für alle VLANs der Bridge).
4. **Uplink** `ether1`: Bridge = `sw`, 802.1Q Mode Tagged, Tagged VLANs = `haushalt-10`,
   `haushalt-20`, Label `Uplink`.
5. **Access-Ports** `ether2`, `ether3`: Bridge = `sw`, 802.1Q Mode Access, Untagged VLAN =
   `haushalt-10` bzw. `haushalt-20`, Label = Wohnung/Dose.
6. **Gateway auf einem VLAN** (falls der Switch dort L3 machen soll): virtuelles Interface
   `haushalt-10`, Bridge = `sw`, Untagged VLAN = `haushalt-10`, IP `192.168.10.1/24`.

Daraus entsteht eine VLAN-Filtering-Bridge `bridge-sw`. `ether1` wird als nur-getaggt konfiguriert,
`ether2`/`ether3` als ungetaggt mit passender PVID, und es gibt ein `/interface vlan` mit der
Gateway-IP.

Die Bridge `sw` (Schritt 3) ist hier optional. Ohne sie und ohne die Bridge-Felder entsteht dieselbe
Struktur auf der Standard-Bridge `bridge`; das Tag `ospf` kommt dann an das VLAN-Interface.

## VXLAN

Ein VXLAN gehört zu einer **VLAN-Gruppe**:

1. Custom Field **`vxlan_vni`** (Integer) auf VLAN-Gruppen anlegen und bei der Gruppe die VNI
   eintragen, z.B. `Berg-WLAN` = `1`.
2. Den Ports, Bridges und VLAN-Interfaces, die im Netz sein sollen, das VLAN zuweisen.

Kommt ein VLAN einer solchen Gruppe auf mehr als einem Gerät vor, wird es zwischen diesen Geräten
getunnelt. Ein WLAN-VLAN kommt dabei auf jedem AP und dem Controller der WLAN-Gruppe vor. Jedes
beteiligte Gerät braucht eine **Primary IPv4**, sie ist seine VTEP-Adresse.

- Ein VXLAN pro Gruppe, mit allen getunnelten VLANs der Gruppe getaggt darin. Name auf dem Gerät:
  `vxlan-{gruppenname}`.
- VLANs aus Gruppen ohne `vxlan_vni` bleiben lokal, auch auf mehreren Geräten.
- Ein **L2VPN** wird nicht mehr gelesen und kann gelöscht werden; ebenso VXLAN-Interfaces und
  `bridge-caps`, die als Interface modelliert sind.

Statt zu generieren meldet der Provisioner einen Fehler, wenn in einem VLAN über alle beteiligten
Geräte

- Adressen aus **mehr als einem Netz** liegen (z.B. `10.192.2.1/24` am Controller und
  `10.192.5.1/24` an einem Switch),
- **mehr als ein** Interface das Tag `dhcp` hat,
- ein getunneltes VLAN **zusätzlich über ein Kabel** zu einem anderen Gerät läuft, das es ebenfalls
  trägt (Schleife), oder
- zwei getunnelte VLANs derselben Gruppe auf einem Gerät in **verschiedenen Bridges** liegen.

Details: [vxlan-generation.md](vxlan-generation.md).

### Rezept: Netze am Controller

Die WLANs einer WLAN-Gruppe können **verschiedene VLANs** haben, jedes WLAN seine eigene. Ein AP
mit 802.11ac-Radios (wAP ac) kann dann nicht mit `wifi-qcom-ac` CAP sein, diese Chips taggen
keine VLANs: Er bekommt seine Radios als `wlan<N>` (siehe [WLAN](#wlan)). Mit einer einzigen VLAN
in der Gruppe geht auch `wifi-qcom-ac`.

Jedes Netz, das der Controller für die WLANs bereitstellt, ist ein **virtuelles Interface** mit
Untagged VLAN = WLAN-VLAN, IP-Adresse und gegebenenfalls Tag `dhcp`. Keine Bridge pro Netz: das
VXLAN kann nur in einer Bridge sein, und alle Netze liegen auf der Standard-Bridge.

### Rezept: LAN-Ports eines Access Points im Haushalts-WLAN

Ziel: An einem AP (z.B. `ap-mimi-buero`) sollen `ether2`–`ether5` im selben Netz wie das WLAN
`wlan-mimi` sein.

1. Der AP ist Mitglied der WLAN-Gruppe (Custom Field `wlan_group`).
2. Die Ports bekommen **Untagged VLAN** = `wlan-mimi`. **Keine** Bridge.

Die Ports landen auf `bridge-caps`, zusammen mit dem VXLAN und dem CAP-Datapath.

### Rezept: Wohnungs-Ports eines Switches im Netz eines WLANs

Ziel: Ein Drucker an der LAN-Dose einer Wohnung soll im selben Netz wie das WLAN der Wohnung sein.

1. Die Ports der Wohnung auf dem Switch bekommen **Untagged VLAN** = das VLAN des WLANs (wie jeder
   Access-Port). Hängen sie an einer Bridge, reicht das VLAN an der Bridge.
2. Der Switch braucht eine **Primary IPv4**.

Alle anderen Teilnehmer tragen den Switch dann automatisch als Remote-VTEP ein. Der Switch darf
keine eigene IP oder keinen DHCP-Server in einem anderen Netz desselben VLANs haben.

## Funkbrücke

Eine Punkt-zu-Punkt-Funkstrecke (z.B. `hegglin-schopf` ↔ `schopf-hegglin`), die das L2 transparent
weiterreicht. Pro Seite:

1. Ein Gerät mit Platform `routeros`. Unterstützt sind die Boards `RBDynaDishG-5HacDr3` und
   `SXT G-5HPacD` (5 GHz) sowie `RBwAPG-60ad`, `RBwAPG-60ad-A` und `RBLHGG-60ad` (60 GHz); weitere
   müssen erst im Provisioner eingetragen werden.
2. Interfaces mit den RouterOS-Namen: `ether1` und der Funk-Port, **`wlan1`** bei 5 GHz,
   **`wlan60-1`** bei 60 GHz.
3. Eine Bridge (virtuelles Interface), bei `ether1` und dem Funk-Port als **Bridge** eingetragen.
4. Management: `lo` mit Loopback als Primary IP und eine feste IPv4 an der Bridge im Netz der
   Router-Ports, mit Tag `ospf` an der Bridge: die Brücke ist dann ein OSPF-Router, der seine
   Loopback ankündigt, die Nutzdaten bleiben auf L2. Für IPv6 reichen die Link-Local-Adressen.
   Eine Loopback ohne `ospf` meldet `LoopbackWithoutOspf`. Ohne Adresse ist das Gerät ein
   Fehler und nicht erreichbar (siehe [IP-Adressen, Prefixe und DHCP](#ip-adressen-prefixe-und-dhcp)).
5. Am Funk-Port die **RF Role**: `AP` auf der einen, `Station` auf der anderen Seite.
   **RF Channel Frequency** (MHz) und **RF Channel Width** sind optional; die Frequenz gilt nur
   am AP, ohne sie wählt er selbst (`auto`). **TX Power** (dBm, nur 5 GHz) ist ebenfalls
   optional: gesetzt sendet die Seite fest mit dieser Leistung, sonst mit der Standardleistung.
6. Die Site liegt in einer Region mit dem Land (siehe [Weitere Stammdaten](#weitere-stammdaten)).

Dazu einmal pro Strecke ein **Wireless Link** zwischen den beiden Funk-Ports: **SSID**,
Authentication **WPA Personal** und der **PSK**. Er ist der gemeinsame Schlüssel beider Seiten
(Nv2-Schlüssel bei 5 GHz, Passwort bei 60 GHz). Mit Authentication **Open** läuft die Strecke
unverschlüsselt. Bei WPA Personal ohne PSK bricht die Generierung ab.

Ein Funk-Port ohne RF Role wird nicht als Funk verwaltet: seine Konfiguration bleibt, wie sie
auf dem Gerät ist. Mit RF Role legt der Provisioner dagegen **alle** Einstellungen des Funk-Ports
fest; was von Hand gesetzt war, geht verloren.

**Land und Funkregeln.** Normalerweise gelten die Regeln des Landes der Site
(`frequency-mode=regulatory-domain`, `country` aus der Region). Beide Seiten müssen in derselben
Regelung laufen; jede Seite nimmt aber das Land ihrer eigenen Site. Liegt eine Strecke über eine
Landesgrenze, muss `rf_country` gesetzt sein. Das wird nicht geprüft. Abweichend davon lässt sich
am Wireless Link übersteuern:

- `rf_country`: der RouterOS-Wert direkt, bei 5 GHz für `country` (z.B. `etsi 5.5-5.7 outdoor`),
  bei 60 GHz für `region` (z.B. `eu`, `no-region-set`). Er wird nicht geprüft; ein Tippfehler
  fällt erst beim Anwenden auf.
- `rf_frequency_mode`: `regulatory-domain`, `manual-txpower` oder `superchannel` (nur 5 GHz).

Ein Übersteuern verlässt in der Regel die zulässigen Grenzen. Es ist für Ausnahmen gedacht, nicht
für den Normalfall.

Der Helfer **Funkbrücke** (Karte „NetBox ergänzen“ auf der Seite einer Brücke) trägt das alles
ein, was fehlt: Kabel, Bridge, Namen, RF Role, Wireless Link mit PSK, Loopback, Adressen und
`ospf` ([config-helper.md](config-helper.md#funkbrücke)).

Was daraus generiert wird und worauf beim Ausrollen zu achten ist:
[radio-bridge-generation.md](radio-bridge-generation.md).

Brückengeräte ohne RouterOS (UISP Wave Nano) sind Geräte ohne Platform mit einem Ethernet- und
einem Funk-Interface (NetBox-Typ, Namen beliebig), Kabel zum Router-Port und Wireless Link. Die
Router-Ports haben ein gemeinsames `/31` und je ein eigenes Netz mit `dhcp` und kurzer
`dhcp_lease_time`; die Wave Nanos haben keine Adresse in NetBox. Der Helfer trägt auch das ein
([config-helper.md](config-helper.md#brückengeräte-ohne-routeros)).

## WLAN

Generiert wird der WiFi-Stack (`/interface/wifi`, RouterOS 7) mit CAPsMAN auf dem Controller und
lokalem Forwarding auf den APs (siehe [wlan-generation.md](wlan-generation.md)). Der AP ist wie
jedes Gerät geroutet angebunden (Loopback, eigenes Transfernetz mit `ospf`). Für das Netz des WLANs
gibt es zwei Varianten:

- **Lokal auf dem AP**: eine Bridge mit IP und `dhcp`-Tag auf dem AP, in der die WiFi-Interfaces
  (`wifi1`, `wifi2`) und allenfalls Kundenports Mitglied sind. Das WLAN hat keine VLAN.
- **Auf dem Controller** (oder einem anderen Gerät): Das WLAN hat eine VLAN aus einer VLAN-Gruppe
  mit `vxlan_vni`, das Netz ist dort ein virtuelles Interface mit dieser VLAN, IP und `dhcp` (siehe
  [Rezept: Netze am Controller](#rezept-netze-am-controller)). Die WiFi-Interfaces des AP bekommen
  keine Bridge; Kundenports des AP bekommen die VLAN als Untagged VLAN (siehe
  [Rezept](#rezept-lan-ports-eines-access-points-im-haushalts-wlan)).

1. **Wireless LAN Group** anlegen, Custom Field `controller` = Controller-Gerät (Pflicht; eine
   Gruppe ohne Controller wird komplett ignoriert), `wlan_mgmt` = Management-VLAN. Pro Controller
   nur **eine** Gruppe; ist ein Gerät Controller mehrerer Gruppen, gewinnt eine davon.
2. **Wireless LANs** in der Gruppe anlegen: SSID, VLAN und Authentifizierung. Ausgewertet werden
   nur **WPA Personal** (mit PSK) und **Open** (wird als OWE umgesetzt). WLANs mit anderer
   Authentifizierung werden übersprungen. Ein WLAN mit Status `Disabled` ist ausgeschaltet: der
   Generator lässt es weg (keine Konfiguration am Controller, seine VLAN kommt nicht mehr wegen
   ihm auf die APs); jeder andere Status gilt als eingeschaltet.
3. Jeden **Access Point**: Custom Field `wlan_group` = die Gruppe. Nur echte APs: ein Gerät mit
   `wlan_group` bekommt die CAP-Konfiguration. Ein Switch, der nur Ports im WLAN-Netz hat, braucht
   das Feld nicht, ihm reicht das VLAN an den Ports. Ein alter AP mit dem `wireless`-Paket (z.B.
   SXT, RB912) bekommt seine Radios als `wlan<N>`-Interfaces (Typ IEEE 802.11a/g/n/ac). Er wird
   dann CAP des klassischen CAPsMAN auf dem Controller und bringt die Clients selbst in die VLAN
   ihres WLANs, wie ein CAP von `/interface/wifi` (Variante auf dem Controller, das VXLAN trägt sie
   dorthin). Ohne `wlan<N>`-Interfaces in NetBox behält ein solcher AP seine CAP-Konfiguration,
   wie sie ist. Ein **wAP ac** läuft mit `wifi1`/`wifi2` auf `wifi-qcom-ac`, mit `wlan1`/`wlan2`
   (2,4 und 5 GHz) auf `wireless` als CAP des klassischen CAPsMAN; das braucht er für eine Gruppe
   mit mehreren VLANs. Nach dem Wechsel in NetBox tauscht „Pakete anpassen“ auf der Geräteseite
   die Pakete (ohne die RouterOS-Version zu ändern), danach bringt Anwenden die Konfiguration.
   Ist der **Controller selbst AP** der Gruppe (`wlan_group` auf dem Controller, WiFi-Interfaces
   in NetBox), betreibt sein CAPsMAN die eigenen Radios direkt als lokale Radios, sein CAP bleibt
   aus. Die Konfigurationen der WLANs bekommen dann die Bridge des WLAN-Netzes (`bridge-caps`) und
   die VLAN jedes WLANs, sonst senden die eigenen Radios die SSIDs, hängen aber an keiner Bridge.
   Das gilt auch für die Radios der übrigen CAPs; deren WLAN-Bridge heisst ebenfalls `bridge-caps`.
4. Für die Variante auf dem Controller: Die VLAN-Gruppe der WLAN-VLANs bekommt eine `vxlan_vni`
   (siehe [VXLAN](#vxlan)). Der AP bringt die Clients jedes WLANs in dessen VLAN.
5. Das `country` der WLANs kommt aus der Region des Standorts des Controllers.

## VPN-Tunnel

NetBox' eigenes VPN-Modell (C22, [VPNs](vpn.md)): ein `Tunnel` pro Paar von Enden, mit
`encapsulation` (`wireguard`, `gre`, `ipsec-tunnel`, …) und je einer Termination am
Tunnel-Interface eines Geräts. Das Interface ist vom Typ `virtual` und heisst wie der Tunnel auf
dem Gerät (`wg-hub`): Daran ordnet die Seite „VPNs“ NetBox und Gerät einander zu. Die Rolle der
Termination: `peer` an beiden Enden, `hub` und `spoke` für Spokes, die zu einem Hub aufbauen.
`outside_ip` ist die feste Adresse eines Endes, `endpoint` ([Custom Field](custom-fields.md))
der Name eines Endes mit dynamischer Adresse. Die Adressen am Anschluss des Providers sind
dynamisch, auch die IPv6; fest ist nur das delegierte Prefix. Eine IPv6 als `outside_ip` ist deshalb
die Loopback-Adresse des Geräts (`lo`, aus dem Loopback-Pool im delegierten Prefix), nicht die am
Uplink: Das Prefix wird an den Router geroutet, und die Adresse bleibt, wenn der Provider die am
Anschluss wechselt. Haben beide Enden eine IPv6 als `outside_ip`,
läuft ein WireGuard-Tunnel über IPv6, sonst über IPv4 (die IPv4-`outside_ip` oder der
`endpoint`); ein Ende mit statischem IPv6 und dynamischer IPv4 hat also die IPv6 als
`outside_ip` und den DDNS-Namen als `endpoint`. Innen trägt der Tunnel beide Familien. Liegt die Gegenstelle ausserhalb NetBox, hat der
Tunnel nur die eigene Termination, die Gegenstelle steht in seiner Beschreibung (Z60).
Die Termination hängt nie an `lo`, einem Port oder einer Bridge (sonst erzeugt das Gerät nicht,
`TUNNEL_AT_WRONG_INTERFACE`); die Adresse an `lo` gehört in die `outside_ip`. Ohne `outside_ip`
nimmt der Provisioner die eine globale IPv6 an `lo` des Geräts: bei GRE immer, bei WireGuard nur,
wo die Gegenseite sonst nichts hat ([VPNs](vpn.md#termination-und-aussenadresse)).

Ein Tunnel mit `encapsulation` `wireguard` wird erzeugt ([VPNs](vpn.md#wireguard-aus-netbox)),
ausser im Status `planned` (`disabled`: das Interface aus). Er braucht die `tunnel_id`, den Port,
an dem beide Enden lauschen (jeder Tunnel eines Geräts einen eigenen). Das Interface ist eines
für sich, nie in einer Bridge: Seine Adressen (ein `/31` aus dem Transfer-Pool), `ospf` und die
`mtu` (sonst 1420) gelten wie an jedem anderen. Die Rolle `spoke` baut auf und hält das NAT mit
einem Keepalive offen; ein Ende mit `outside_ip` oder `endpoint` wird von der Gegenseite
angewählt. Wer aufbaut, folgt aber zuerst aus `vpn_hub` der Geräte (unten).

Ein Tunnel mit `encapsulation` `gre` wird als GRE über IPv6 erzeugt, mit einem IPsec-Profil
verschlüsselt ([VPNs](vpn.md#gre-mit-ipsec-aus-netbox), Rezept unten). Die übrigen Arten werden
nur gelesen und auf der Seite „VPNs“ gezeigt.

### BGP

BGP über einen Tunnel ([VPNs](vpn.md#bgp-aus-netbox)) braucht:

- **die ASN der Site**: IPAM → ASNs, eine ASN (private unter einem RIR mit „is private“) mit der
  Site jedes Geräts mit BGP; jede Site ihre eigene.
- **Gruppen am Tunnel**: Custom Field `bgp_groups` mit den Gruppen, die er trägt; ohne spricht
  er kein BGP.
- **Gruppen an den Prefixen**: `bgp_groups` an den Prefixen, die über BGP gehen (ein Prefix nimmt
  seine Kinder mit), mit der Site als Scope, wo sie einer gehören: Die eigene Site kündigt ihre
  an und nimmt sie nie herein.
- **Adressen am Tunnel-Interface**: die beiden Enden je eine IPv4 im selben Netz (ein `/31`),
  für IPv6 je eine im selben Netz (ein `/127`; Link-Local zählt nicht): pro Familie eine Sitzung
  durch denselben Tunnel. Bei nur einer Termination die Gegenstelle als andere Adresse des
  Netzes und ihre ASN im Custom Field `bgp_remote_asn` der Termination.
- **Hubs**: Custom Field `vpn_hub` am Gerät, je höher, desto bevorzugter; nur ein Hub gibt
  weiter, was er gelernt hat.

### Rezept: WireGuard-Tunnel mit BGP

Beispiel: `router-a` (statisches IPv6, dynamische IPv4 unter `router-a.example.net`) ist Hub,
`router-b` (Mobilfunk hinter CGNAT) baut zu ihm auf. Durch den Tunnel gehen IPv4 und IPv6, die
Routen dazu lernen beide über BGP.

**Einmal für alle Tunnel:**

1. **Custom Fields** anlegen ([Custom Fields](custom-fields.md)): `endpoint` und
   `bgp_remote_asn` an der Tunnel Termination, `bgp_groups` an Prefix und Tunnel (zuerst die
   Choice Set `bgp_groups` mit den Gruppen, etwa `intern`), `vpn_hub` am Gerät.
2. **`wireguard_secret`** in der `config.yaml` des Provisioners ([Deployment](deployment.md)):
   Daraus leitet er alle Schlüssel ab. Ohne erzeugt ein Gerät mit einem WireGuard-Tunnel nicht
   (`NO_WIREGUARD_SECRET`).
3. **Eine ASN pro Site**: IPAM → ASNs, eine private ASN (RIR mit „is private“), der Site des
   Geräts zugewiesen. BGP braucht RouterOS 7.20 oder neuer.
4. **Prefixe in Gruppen**: an den Prefixen, die über BGP gehen, `bgp_groups` setzen und die Site
   als Scope, der sie gehören. Ein Prefix nimmt seine Kinder mit, also reicht meist das
   Netz einer Site.
5. **Hubs**: `vpn_hub` an den Geräten, die Hub sind, je stärker der Anschluss, desto höher
   (`router-a`: `20`); an den übrigen leer.

**Pro Tunnel:**

1. **Tunnel-Interface an beiden Geräten**: Typ `virtual`, Name wie auf dem Gerät (`wg-b` an
   `router-a`, `wg-a` an `router-b`). Nicht in eine Bridge, kein `ospf` (die Routen kommen über
   BGP); `mtu` nur, wenn nicht 1420.
2. **Adressen am Interface**: ein `/31` für IPv4 und ein `/127` für IPv6, je Ende eine Adresse
   (`10.255.99.0/31` an `router-a`, `10.255.99.1/31` an `router-b`), aus dem Transfer-Pool. Die
   Prefixe der beiden Netze auch anlegen, sonst meldet der Befund „kein Prefix gleicher Länge“.
   Ohne IPv6-Adressen gibt es nur die IPv4-Sitzung.
3. **Tunnel** (VPN → Tunnels):
   - `encapsulation` `wireguard`; die übrigen Arten zeigt die Seite „VPNs“ nur.
   - `tunnel_id`: der UDP-Port, an dem beide Enden lauschen, etwa `13300`. Jeder Tunnel eines
     Geräts braucht einen eigenen; ohne erzeugt das Gerät nicht (`WIREGUARD_WITHOUT_PORT`).
   - `status`: `planned` nur dokumentiert, `active` wird erzeugt, `disabled` erzeugt mit
     ausgeschaltetem Interface.
   - `bgp_groups`: die Gruppen, die der Tunnel trägt (`intern`). Leer: kein BGP, nur der Tunnel.
4. **Zwei Terminations**, Typ Interface, je eine an jedem Tunnel-Interface:
   - **Rolle** passend zu `vpn_hub`: `hub` am Gerät mit dem höheren Wert, `spoke` am anderen,
     `peer` bei zwei gleichwertigen. Wer aufbaut, folgt aus `vpn_hub`; eine Rolle dagegen meldet
     der Befund „Rolle gegen vpn_hub“.
   - **Wo ein Ende erreichbar ist**, an jedem Ende, zu dem aufgebaut wird (dem Hub): eine feste
     Adresse als `outside_ip` (eine IP-Adresse aus NetBox; bei IPv6 die Loopback-Adresse aus dem Pool, nicht die dynamische am Uplink) oder
     ein DDNS-Name als `endpoint`. `router-a` bekommt beides: die IPv6 als `outside_ip`, den
     Namen als `endpoint` für die IPv4. Haben beide Enden eine IPv6 als `outside_ip`, läuft der
     Tunnel über IPv6, sonst über IPv4. Fehlt beides am Hub, meldet der Befund „Tunnel-Ende ohne
     Adresse“. `router-b` hinter CGNAT bleibt leer, er baut nur auf.
5. **Firewall**: nichts zu tun. Hat das Gerät einen Uplink (`internet`), lässt die
   Perimeter-Firewall die `tunnel_id` (UDP) herein, für IPv4 und IPv6
   ([Firewall](firewall.md#perimeter-firewall)). Eine Regel von Hand dafür kann weg.
6. **Prüfen und anwenden**: Die Befunde der Site sind leer, die Seite „VPNs“ zeigt den Tunnel als
   „fehlt auf dem Gerät“, der Diff beider Geräte das neue Interface und die Sitzung. Beide Enden
   zusammen anwenden („Gemeinsam anwenden“ oder das automatische Rollout). Danach zeigt „VPNs“
   den Handshake und die Sitzungen verbunden.

**Gegenstelle ausserhalb NetBox** (ein Router, den wir nicht verwalten, Z60):

- Der Tunnel hat **nur eine Termination**, an unserem Interface; die Gegenstelle steht in der
  Beschreibung des Tunnels.
- **Adressen**: unser Ende eine Adresse des `/31` (und des `/127`), die Gegenstelle bekommt die
  andere.
- **Rolle**: `spoke`, wenn wir zu ihr aufbauen, sonst `hub` oder `peer`, dann mit `outside_ip`
  oder `endpoint` an unserer Termination. `hub` nur an einem Gerät mit `vpn_hub`.
- **BGP**: ihre ASN im Custom Field `bgp_remote_asn` der Termination.
- **Austausch**: Ist der Tunnel nicht mehr `planned`, zeigt die Seite „VPNs“ unter „Für die
  Gegenstelle“ eine `wg-quick`-Konfiguration für ihren Betreiber, mit unserem öffentlichen
  Schlüssel und beiden ASNs. Ihren öffentlichen Schlüssel (und, wenn wir aufbauen, ihre Adresse)
  trägt man auf unserem Gerät von Hand als Peer am Tunnel-Interface ein. Diese Peers lässt der
  Provisioner stehen.
- **GRE**: Adresse und Schlüssel der Gegenstelle stehen nirgends in NetBox. GRE6 und IPsec
  richtet man darum auf beiden Seiten von Hand ein; das GRE6-Interface auf unserem Gerät heisst
  wie das NetBox-Interface (sonst `GRE_OUTSIDE_WITHOUT_INTERFACE`). Der Provisioner lässt es mit
  seinem IPsec stehen und setzt nur `mtu` und `disabled` aus NetBox; Adressen im Tunnel und BGP
  kommen wie sonst aus NetBox, die Firewall-Regeln für GRE und IKE von dort bleiben von Hand.

### Rezept: GRE-Tunnel mit IPsec zwischen Hubs

Für zwei Enden mit festem IPv6, die Hubs. Ein Ende mit dynamischer Adresse oder hinter NAT
bleibt bei WireGuard.

**Mit dem Helfer** (am Hub, Zeile Loopback, „GRE-Tunnel“; nur an Geräten mit `vpn_hub`,
[Config-Helper](config-helper.md#gre-tunnel)): Einmal das IPsec-Profil wie in Schritt 1 unten
und ein Prefix mit dem Tag `tunnel-endpoint` je Site (ein kleines IPv6-Prefix im delegierten,
ohne BGP-Gruppe), dann legt der Helfer Endpunkte, Interfaces, Adressen, Tunnel und Terminations
an, den Tunnel als `planned`. Danach Schritt 5. „GRE-Tunnel abräumen“ an der Zeile des
Tunnel-Interfaces nimmt ihn wieder heraus.

**Von Hand:**

1. **Einmal das IPsec-Profil** (VPN → IPSec):
   - IKE-Proposal: Authentisierung `Pre-shared keys`, Verschlüsselung `AES (256-bit CBC)`,
     Authentisierung `SHA-256 HMAC`, Gruppe 19, SA-Lebensdauer etwa 28800. Kein GCM: IKE kann
     es in RouterOS nicht.
   - IKE-Policy: Version 2, das Proposal; den Pre-Shared Key leer lassen, der Provisioner leitet
     ihn ab.
   - IPsec-Proposal: Verschlüsselung `AES (256-bit GCM)`, Authentisierung leer (GCM
     authentisiert selbst), SA-Lebensdauer etwa 3600 Sekunden.
   - IPsec-Policy: das Proposal, PFS-Gruppe 19.
   - IPsec-Profil: Modus `ESP`, die beiden Policies.
2. **Interfaces:** an jedem Hub ein Interface vom Typ `virtual` mit dem Namen auf dem Gerät
   (`gre-<Gegenseite>`), den inneren Adressen (ein `/31`, ein `/127`) und, wenn gewünscht, der
   `mtu` (ohne `auto`: RouterOS rechnet ESP dabei nicht ein, TCP passt sich über
   `clamp-tcp-mss` an).
3. **Tunnel:** `encapsulation` `GRE`, das IPsec-Profil, Status zuerst `planned`. Zwei
   Terminations, Rolle `peer`, je an diesem Interface (nicht an `lo`). `outside_ip` die Adresse
   an `lo` aus dem Pool `tunnel-endpoint`; leer läuft GRE von dieser Adresse, sonst von der
   einzigen globalen IPv6 an `lo`.
4. **BGP** wie beim WireGuard-Tunnel: `bgp_groups` am Tunnel, die ASN der Sites, die Gruppen an
   den Prefixen.
5. **Prüfen und aktivieren:** in den Diffs beider Hubs das `gre6`-Interface, die IPsec-Einträge
   `netbox-tunnel-<ID>` und die Freigaben in der Perimeter-Firewall; dann `active`, beide Enden
   zusammen. Auf „VPNs“ zeigt GRE6 „läuft“, die BGP-Sitzung „verbunden“.

Umstieg von einem WireGuard-Tunnel: den GRE-Tunnel mit denselben `bgp_groups` daneben aufbauen,
dann laufen zwei Sitzungen; erst wenn die neue steht, den WireGuard-Tunnel löschen.

## Was nicht ausgewertet wird

Diese Felder werden gelesen oder sind in NetBox vorhanden, beeinflussen die Config aber nicht. Es
reicht also nicht, sie zu setzen:

- **Interface `enabled`**: wird abgefragt, aber ignoriert. Ein in NetBox deaktiviertes Interface
  wird trotzdem konfiguriert.
- **Device Role** (`router`, `switch`, `wireless-bridge`): `wireless-bridge` macht ein Gerät zum
  Brückengerät (Interface-Ansicht, „Neues Gerät“ ohne „Verbindung“); die anderen werden gelesen,
  aber nirgends verwendet.
  Router und Switch unterscheiden sich nur durch ihre Interfaces.
- **Device Type**: wird gelesen (für den Config-Helper und den Abgleich mit dem Board) mit seiner
  Id und dem Custom Field `hw_profile` (Ports und Switch-Chips des Boards, vom Provisioner
  geschrieben); das Board selbst kommt live vom Gerät.
- **Prefixe**: Die Beschreibung wird gelesen, aber nicht ausgewertet. Die Tags
  `loopback`/`transfer` (die Pools) brauchen nur die Befunde und die Helfer, nicht die
  Generierung. Der Scope (Site) zählt dagegen: für die Router eines Port-Forwardings
  ([Freigaben](firewall.md#freigaben)) und als Eltern eines Kunden-Netzes.
- **802.1Q Mode**: siehe oben; nur die VLAN-Zuweisungen zählen.
- **Tags an Bridge-Ports**: bei Bridges zählen die Tags des Bridge-Interfaces und des
  VLAN-Interfaces, das die IP trägt, nicht die der Mitgliedsports.
- **VLANs ohne VLAN-Gruppe**, **WLAN-Gruppen ohne Controller**.
- **Breite und Länge einer Site** (`latitude`, `longitude`) und der Verlauf eines Circuits
  (`geo_path`): nur für die Landkarte (`docs/network-map.md`). Eine Site ohne beide steht dort
  in der Liste über der Karte statt auf ihr.
- **L2VPNs**: werden nicht gelesen, VXLANs kommen aus der VLAN-Gruppe.
