# L2-Generierung (Bridges, VLANs, Ports)

Code: `backend/src/device/ros/l2/mod.rs` (`L2Setup::new`, `L2Setup::logical_interfaces`),
`backend/src/device/ros/l2/target.rs::setup_l2` (Realisierung als RouterOS-Config).

Das ist der komplexeste und zentralste Teil der Generierungs-Pipeline — fast alles andere
(IP-Adressen, DHCP, OSPF, VXLAN/WLAN-Anbindung) baut auf dem Ergebnis von `L2Setup::new` auf.

## Schritt 1: "Ebenen" (`planes`) aus der Topologie sammeln

Für jedes Interface eines Geräts wird bestimmt, zu welcher **Root** und welcher **VLAN** (oder
"kein VLAN") es gehört. Diese `(root, vlan)`-Paare heißen hier "Ebenen" (`planes:
BTreeMap<(Option<InterfaceId>, Option<VlanId>), BTreeSet<L2Port>>`). Die Root ist:

- die in NetBox eingetragene **Bridge** (`bridge()`), wenn das Interface eine nennt;
- sonst, wenn das Interface eine VLAN trägt (ungetaggt oder getaggt) und nicht selbst eine Bridge
  ist: **keine** Root (`None`), also die [Standard-Bridge](#standard-bridge) des Geräts;
- sonst das Interface **selbst** (ein einzelner Port ohne VLAN, ein Loopback, eine Bridge).

### Standard-Bridge

Ein Interface, das eine VLAN trägt, aber keine Bridge nennt, landet in der root-losen Gruppe. In
diese Gruppe sortiert der Code auch alle VXLAN-/CAPsMAN-/CAP-Anbindungen ohne physische Root ein.
Diese Gruppe wird zur **Standard-Bridge** des Geräts (`bridge`, auf einem Access Point
`bridge-caps`, siehe [interface-naming.md](interface-naming.md)). Dadurch muss man in NetBox nur
dann eine Bridge anlegen, wenn man sie wirklich braucht:

- für eine flache Port-Gruppe ohne VLAN (z.B. ein Switch-LAN ohne VLAN-Tagging),
- für ein bewusst getrenntes L2-Segment, oder
- für einen eigenen Bridge-Namen.

Für alles andere reicht es, die VLAN an Ports und VLAN-Interfaces einzutragen. Typischer Fall: die
LAN-Ports eines Access Points, die in einem per VXLAN transportierten Haushalts-VLAN hängen (z.B.
`ap-mimi-buero` `ether2`–`ether5`). Sie bilden zusammen mit dem VXLAN und dem CAP-Datapath ein L2.

Zwei Interfaces ohne Bridge mit derselben VLAN auf demselben Gerät sind damit dasselbe L2-Segment,
so wie NetBox eine VLAN ohnehin versteht.

Pro physischem Interface mit externem Port:
- Jede **getaggte VLAN** (`tagged_vlans()`) erzeugt einen `L2Port::TaggedEthernet`-Eintrag auf der
  Ebene `(root, Some(vlan))`.
- Eine **ungetaggte VLAN** (`untagged_vlan()`) erzeugt einen `L2Port::UntaggedEthernet`-Eintrag,
  ebenso auf `(root, Some(vlan))`.
- Hat das Interface **weder** getaggte noch ungetaggte VLAN, erbt ein Bridge-Mitglied die
  ungetaggte VLAN seiner Bridge: `L2Port::UntaggedEthernet` auf `(root, Some(vlan der bridge))`.
  Eine Bridge mit Untagged VLAN ist also eine flache Port-Gruppe in diesem VLAN (z.B. ein
  Switch-LAN in einem Haushalts-VLAN), und ein VXLAN oder Gateway dieses VLANs erreicht ihre Ports.
- Sonst landet es als `L2Port::UntaggedEthernet` auf der "kein VLAN"-Ebene `(root, None)`.

Eigene IP-Adressen eines Interfaces (`interface.ips()`) werden als `L2Port::Ip { ip, owner }` auf **derselben
VLAN-Ebene** eingeordnet, zu der das Interface selbst über seine eigene `untagged_vlan()` gehört —
nicht pauschal auf die "kein VLAN"-Ebene. Das ist, was eine rein virtuelle "VLAN-Schnittstelle" in
NetBox (ein Interface ohne externen Port, nur mit `vlan` + `ips`) erlaubt, ihre L3-Adresse korrekt
auf dieser VLAN-Ebene zu tragen.

VXLAN- und WLAN-Anbindungen haben **kein** physisches Root-Device und werden daher auf root-losen
Ebenen `(None, Some(vlan))` einsortiert (`L2Port::VxLan`,
`L2Port::CapsMan`, `L2Port::Cap`, `L2Port::CapsManMgmt`, `L2Port::CapMgmt` — siehe
[vxlan-generation.md](vxlan-generation.md) und [wlan-generation.md](wlan-generation.md)).

## Schritt 2: Nach Root gruppieren, root-lose Ebenen zusammenführen

Alle Ebenen werden nach Root umgruppiert (`by_root: Root -> VLAN -> Ports`). Die root-lose Gruppe
(Standard-Bridge) wird anschließend **pro VLAN eingemischt**: Führt eine in NetBox modellierte
Bridge bereits dieselbe VLAN, kommen deren Einträge (VXLAN/CAPsMan/..., bridge-lose Ports und
VLAN-Interfaces) dorthin. Sonst bleiben sie in der Standard-Bridge. Die "kein VLAN"-Ebene der
root-losen Gruppe wird nie eingemischt, weil sie keine VLAN-Identität hat, die zu einer anderen
Bridge passen könnte.

## Schritt 3: Konsistenz-Checks

Erst **nach** dem Zusammenführen wird geprüft (vorher würde z.B. ein AP-Port in einer modellierten
Bridge plus der CAP-Eintrag derselben VLAN fälschlich als Konflikt gelten):

- **Mehrdeutige VLAN-IDs**: Alle Ebenen werden nach ihrer **echten numerischen** NetBox-VLAN-ID
  gruppiert. Taucht dieselbe Nummer in mehr als einer Ebene auf (dieselbe VLAN auf zwei modellierten
  Bridges, oder zwei verschiedene NetBox-VLANs mit derselben Nummer auf einem Gerät), bricht die
  Generierung mit `SetupError::AmbiguousVlanIds` ab, statt stillschweigend eine Bedeutung zu
  verlieren.
- **Port in mehreren Bridges**: Weil pro VLAN zusammengeführt wird, könnte ein bridge-loser
  Trunk-Port mit einer VLAN in einer modellierten Bridge und einer anderen in der Standard-Bridge
  landen. Ein Port kann aber nur Mitglied einer Bridge sein, daher `SetupError::PortInMultipleBridges`.
  Dasselbe gilt für das VXLAN einer VLAN-Gruppe, das jedem getunnelten VLAN beitritt.
- **L2-Domäne**: Schon in Schritt 1 prüft `check_l2_domain` jedes VLAN über alle Geräte, auf die es
  getunnelt wird: Kabel parallel zum Tunnel, mehrere IP-Netze, mehrere DHCP-Server (siehe
  [vxlan-generation.md](vxlan-generation.md#was-abgelehnt-wird)).

## Schritt 4: Klassifizierung pro Root — welche der drei L2-Domänen-Arten?

Für jede Root-Gruppe wird genau einer von drei Fällen gewählt:

1. **`single_ports`** (ein `SingleInterfaceEntry`, keine Bridge in RouterOS):
   Bedingung: die Gruppe hat ein physisches Root-Device, besteht aus **genau einer** Ebene (der
   "kein VLAN"-Ebene), **keine** VXLAN/CAPsMan/Cap-Anbindung, und enthält **genau einen**
   `UntaggedEthernet`-Port. Das deckt den Standardfall "ein einzelner, nicht gebridgeter
   Access-Port" ab, ohne unnötig eine RouterOS-Bridge-Schnittstelle anzulegen.
2. **`simple_bridges`** (eine `/interface/bridge` **ohne** VLAN-Filtering):
   Gleiche Bedingung wie oben, aber **mehr als ein** physischer Port auf der einzigen Ebene (reines
   "mehrere Ports, eine flache L2-Domäne"-Bridging, kein VLAN-Tagging nötig).
3. **`tagged_bridges`** (eine `/interface/bridge` **mit** VLAN-Filtering, `protocol_mode = Mstp`):
   In allen übrigen Fällen — insbesondere sobald **mehr als eine** VLAN-Ebene vorkommt, oder
   **irgendeine** VXLAN-/CAPsMan-/Cap-Anbindung im Spiel ist, selbst wenn es nur eine VLAN-Ebene
   wäre. Diese Variante ist die allgemeinste und teuerste (RouterOS-seitig mehr Konfiguration), wird
   also bewusst nur verwendet, wenn die beiden einfacheren Fälle nicht ausreichen.

Jede Ebene innerhalb einer `TaggedBridge` bekommt dabei ihre eigene **numerische VLAN-ID**
zugewiesen — entweder die echte NetBox-ID, oder, falls keine vorhanden (z.B. die "kein
VLAN"-Ebene einer sonst getaggten Bridge), eine **synthetische** ID ab `60000` aufwärts
(`next_synthetic_vlan_id`, kollisionsfrei gegenüber allen in Schritt 3 gesammelten echten IDs).

Der Interface-Name einer VLAN-Ebene innerhalb einer getaggten Bridge ist:
- der **Bridge-Name selbst**, wenn es die "kein VLAN"/native Ebene ist (keine eigene
  `/interface/vlan`-Schnittstelle nötig — IP-Adressen auf der nativen VLAN sitzen direkt auf dem
  Bridge-Interface),
- sonst ein **dediziertes `/interface/vlan`**-Sub-Interface, benannt über
  `NameGenerator::generate_vlan_name` (siehe [interface-naming.md](interface-naming.md)).

Das ist bewusst so, weil ein Bridge-Mitgliedsport in RouterOS nie selbst eine IP tragen kann, sobald
er versklavt ist — die L3-Präsenz einer VLAN muss daher immer entweder auf der Bridge selbst (native
VLAN) oder auf einer eigenen VLAN-Sub-Schnittstelle sitzen, nie auf dem Namen eines einzelnen
Mitgliedsports, egal wie viele physische Ports diese VLAN tragen.

### Nach dem Switch-Chip (`L2Setup::for_switch_chips`)

Was ein Switch-Chip in Hardware übernimmt, steht in `hw_facts::SwitchChip`, nach MikroTiks
Handbuch („Bridge Hardware Offloading“ und die Board-Tabelle von „Switch Chip Features“,
2026-10-30). `hw_facts::SwitchChips` ordnet die Ports eines Boards seinen Chips zu: Ein Board
kann mehrere Chips haben (RB2011: Atheros8327 an `ether1`–`ether5` und `sfp1`, Atheros8227 an
`ether6`–`ether10`), und manche Ports hängen an keinem, sondern direkt an der CPU (`sfp1` eines
hAP ac, `ether1` eines L009, beim CCR1009-8G alles ausser `ether1`–`ether4`). Entschieden wird
deshalb pro Bridge nach den Chips ihrer Ports; Funk-Ports und Ports der CPU laufen ohnehin in
Software. Ein Board ohne Switch-Chip (CCR1009-7G-1C-1S+: alle Ports an der CPU, srv-router-berg
meldet keinen) oder eines, das die Tabelle nicht nennt, behält, was jedes Board bekommt.

| Chip | Boards (Beispiele) | VLAN-Filtering | IGMP-Snooping |
|---|---|---|---|
| Marvell Prestera | CRS3xx/4xx/5xx/8xx, CCR2116, CCR2216 | ✓ | ✓ |
| 88E6393X, 88E6191X, 88E6190 | RB5009, L009, CCR2004-16G-2S+ | ✓ | ✓ |
| MT7621, MT7531, EN7523, RTL8367 | hEX, hEX S, RB4011 | ✓ | ✗ |
| CRS1xx/2xx | CRS109, CRS125 | in den Switch-Tabellen | ✓ |
| QCA8337, Atheros8327/8316 | hAP ac, hEX PoE, wAP ac, CCR1009-8G | ✗ | ✗ |
| Atheros8227/7240 | hAP lite, hEX lite, der Management-Port `ether49` eines CRS354 | ✗ | ✗ |
| IPQ-PPE, QCA8386, 98PX1012 | hAP ax², cAP ax, CCR2004-1G-12S+2XS | nichts in Hardware | |

Was ein Chip nicht übernimmt, schaltet die Hardware für die ganze Bridge ab. Ausser CRS1xx/2xx
übernimmt jeder Chip nur **eine** Bridge.

**Eine Bridge.** Die Bridges, deren Switch-Ports alle an Chips mit VLAN-Filtering in Hardware
hängen, werden eine VLAN-Filtering-Bridge, sobald es mehr als eine ist
(`L2Setup::into_one_bridge`). Die übrigen bleiben, wie sie sind, ebenso eine Bridge, die
snoopen muss, auf einem Chip, der das nicht in Hardware kann: Sie läuft so oder so auf der CPU.

- Die VLANs der getaggten Bridges bleiben, wie sie sind (dieselbe VLAN-ID in zwei Bridges ist
  schon `AmbiguousVlanIds`).
- Jede flache Bridge wird ein VLAN mit einer **lokalen** ID ab 4094 abwärts, die auf dem Gerät
  frei ist; ihre Ports sind Access-Ports (`pvid`). Die ID verlässt das Gerät nie getaggt, sie
  darf also anderswo im Netz belegt sein. Dasselbe gilt für die native Ebene einer getaggten
  Bridge, die sonst eine synthetische ID ab 60000 hätte.
- Hat ein solches VLAN eine Adresse, bekommt es ein `/interface/vlan`, benannt nach der Bridge,
  die es war (`vlan-switch-clients-4094`); Adresse, DHCP-Server und OSPF ziehen dorthin um.
- Die Bridge heisst `bridge` (`bridge-caps` auf einem CAP, falls es sie gibt; `bridge-switch`,
  wenn eine Bridge ausserhalb schon `bridge` heisst).

Auf einem bestehenden Gerät heisst das beim ersten Apply: Bridges umbenannt, Ports umgehängt,
ein kurzer Unterbruch auf allen Bridge-Ports.

**IGMP/MLD-Snooping** (`L2Setup::snoops_multicast`). Ohne Snooping bekamen Android und ChromeOS
(IPv6 nur per SLAAC) im WLAN hinter srv-router-berg keine Adresse; das WLAN kam dort über ein
VXLAN in die Bridge des Routers. Eine Bridge mit Funk-Port, VXLAN oder CAPsMAN-Anbindung snoopt
deshalb immer. Vorher snoopte keine Bridge, und die Clients am Kabel bekamen ihre Adresse; eine
andere Bridge snoopt deshalb nur dann nicht, wenn ein Chip ihrer Ports sie ohne Snooping in
Hardware nähme und mit nicht (MT7621-Familie, QCA8337-Familie und Atheros8227 bei einer flachen
Bridge). Wird Snooping abgeschaltet, meldet RouterOS die Multicast-Felder nicht mehr (CHR
7.24.5), es bleibt also kein Diff.

**Querier und Multicast-Router** (`L2Setup::queries_multicast`). Eine snoopende Bridge, auf
der das Gerät eine Adresse hat (im WLAN der Router), ist Querier und selbst permanenter
Multicast-Router (`multicast-router=permanent` der Bridge: ihre CPU bekommt jede Gruppe).
Android und ChromeOS im WLAN hinter srv-router-berg verloren ab und zu ihre IPv6-Adresse
(interne Webseiten, nur IPv6, unerreichbar). Der CHR-Test `tests/chr_network/multicast.rs`
misst, wie lange ein Client nach dem Wiederkommen bis zu Adresse und Ping zum Router braucht
(CHR 7.24.6, je 3 Runden, nachdem die beim Boot gelernten Gruppen abgelaufen sind): ohne Querier
rund 6 s, ohne Snooping rund 8 s, mit der Router-Bridge als Querier allein nie innerhalb von
11 min. Die Bridge meldet ihre eigenen Gruppen dann nur in VLAN 1 an, nicht im VLAN ihres
VLAN-Interfaces, und RS und NS des Clients erreichen ihre CPU nicht; erst das nächste
unsolicited RA (alle 200–600 s) bringt die Adresse. Als permanenter Multicast-Router ging es auch
mit Querier in 6 s. Im Feld fehlte IPv6 auch damit nach dem Wechsel; dort lag es an den
Router Advertisements anderer Geräte im VXLAN (1og-sw2, ap-klr-solar), die sich den Clients als
Default-Router ankündigten (Android und ChromeOS verwerfen IPv6, wenn sie einen davon nicht
erreichen). Seit nur noch der Router sie sendet (`setup_router_advertisements`,
docs/netbox-modeling.md), ist die Adresse nach dem Wechsel sofort da (srv-router-berg mit
Querier und `permanent`). Eine Bridge ohne eigene Adresse (ein AP zwischen WLAN und VXLAN) ist keins von
beiden: Ihre IGMP-Queries kämen von 0.0.0.0, was manche Clients ignorieren. Zwei Querier in
einem Segment wählen einen, den mit der kleinsten Adresse.

**VLANs in den Switch-Tabellen eines CRS1xx/2xx** (`L2Setup::switch_vlans`, `device/ros/switch_table.rs`).
Eine VLAN-Filtering-Bridge läuft dort auf der CPU; die VLANs baut stattdessen der Switch selbst
(MikroTiks Handbuch, „CRS1xx/2xx series switches examples“). Das gilt für eine getaggte Bridge,
deren Ports alle Ethernet-Ports am Switch-Chip sind und die ausser Adressen nichts enthält
(`L2Setup::vlans_in_switch_table`); eine mit VXLAN, Funk oder CAPsMAN bleibt
VLAN-Filtering-Bridge, sie läuft so oder so auf der CPU. Die Bridge bleibt dann ohne
VLAN-Filtering (RSTP), ihre Ports ohne `pvid` und `/interface/bridge/vlan` leer, und pro VLAN
entsteht:

- `/interface/ethernet/switch/vlan` mit allen Ports des VLANs, dazu `switch1-cpu`, wenn das Gerät
  selbst im VLAN ist (ein `/interface/vlan` auf der Bridge, wie bei jeder getaggten Bridge);
- `…/egress-vlan-tag` mit den Ports, die es getaggt führen, und `switch1-cpu`;
- `…/ingress-vlan-translation` für die Access-Ports: ungetaggte Frames (`customer-vid=0`)
  bekommen die VLAN-ID.

Der Switch verwirft, was an einem dieser Ports ausserhalb seiner VLANs ankommt
(`drop-if-invalid-or-src-port-not-member-of-vlan-on-ports`). lab-crs125 (CRS125-24G-1S, 7.24.6)
behält so alle Bridge-Ports in Hardware (`hw=yes`). Die Struktur `/interface/ethernet/switch`
selbst kennt dort kein `set <numbers>` (`/console/inspect`), mikrotik-model führt sie deshalb
als einzelne Struktur (`single`); ein Board mit mehreren Switches könnte sie so nicht nehmen.

Beim Wechsel von einer VLAN-Filtering-Bridge meldet RouterOS `ether-type`, `frame-types`,
`ingress-filtering` und `pvid` der Bridge nicht mehr; der Diff leert sie deshalb nicht
(`l2::after_vlan_filtering_off`), sonst stünde `ether-type=""` im Skript.

## Schritt 5: Realisierung als RouterOS-Config (`BaseDeviceDataTarget::setup_l2`)

Erst **nachdem** `L2Setup::new` die komplette Klassifizierung oben berechnet hat, übersetzt
`setup_l2` das Ergebnis in tatsächliche RouterOS-Mutationen:

- `single_ports`: benennt nur den physischen Port um, legt keine Bridge an.
- `simple_bridges`: legt eine Bridge mit `vlan_filtering = false`, `ingress_filtering = false`,
  `protocol_mode = Rstp` an; jeder Mitgliedsport bekommt
  `frame_types = AdmitOnlyUntaggedAndPriorityTagged`.
  `mvrp` bleibt leer: RouterOS meldet das Feld ohne VLAN-Filtering gar nicht.
- `tagged_bridges`: legt eine Bridge mit `vlan_filtering = true`, `mvrp = false`,
  `protocol_mode = Mstp` an. Wird eine solche Bridge später flach, will der Diff `mvrp` leeren,
  und RouterOS lehnt ein leeres `mvrp=` ab. Dieser Übergang ist nicht abgedeckt. Für
  jeden physischen Port wird aus der Menge seiner getaggten/ungetaggten VLAN-Zugehörigkeiten (über
  alle VLAN-Ebenen dieser Bridge hinweg gesammelt) die passende `frame_types`/`pvid`/
  `ingress_filtering`-Kombination abgeleitet:
  - nur ungetaggt auf einer VLAN → `AdmitOnlyUntaggedAndPriorityTagged`, `pvid` = diese VLAN.
  - ungetaggt auf einer VLAN **und** zusätzlich getaggt auf anderen → `AdmitAll`, `pvid` = die
    ungetaggte VLAN.
  - nur getaggt (keine ungetaggte VLAN) → `AdmitOnlyVlanTagged`, kein `pvid`.
  Zusätzlich wird pro VLAN-ID ein `/interface/bridge/vlan`-Eintrag erzeugt, der die Liste der
  getaggten bzw. ungetaggten Mitgliedsports dieser VLAN zusammenfasst. Hat die VLAN ein eigenes
  `/interface/vlan`, ist die **Bridge selbst** getaggtes Mitglied; mit VLAN-Filtering sieht das
  VLAN-Interface sonst keinen Verkehr (und z.B. ein DHCP-Server darauf keine Anfragen).
  Ein `L2Port::VxLan` wird dabei wie ein nur-getaggter Port behandelt: das VXLAN-Interface wird
  angelegt (inkl. VTEPs) und getaggtes Mitglied der VLAN. Die übrigen virtuellen Varianten
  (`CapsMan`/`Cap`/`*Mgmt`/`Ip`) erzeugen keinen Bridge-Port.
  Über ein VXLAN läuft nie STP. Das VXLAN ist ein Segment, das sich alle Bridges der
  VLAN-Gruppe teilen, und es schliesst keine Schleife, weil seine VLANs nicht zusätzlich auf
  Kabeln liegen. Eine Bridge, deren einziger Uplink das VXLAN ist (`bridge-caps` eines CAP),
  läuft deshalb ganz ohne STP (`protocol_mode = None`): Bei ap-buero-1og hat MSTP über das VXLAN
  sonst den Port blockiert. Eine Bridge mit VXLAN und Ethernet-Ports behält STP für ihre eigenen
  Ports, der VXLAN-Port ist aber `edge=yes`. Ein solcher Port sendet keine BPDUs und beachtet
  eingehende nicht, der Switch ist also Root für seine eigenen Ports. Im Lab blieb lab-np2
  (CRS318, 7.24.8) Root, obwohl hinter dem VXLAN eine Bridge mit besserer Priorität sendete. Mit
  `edge=auto` wurde jene Root und der VXLAN-Port `root-port`.
  Auslöser war klr-sw-1 (CRS354, 7.24.8, 2026-12-26), Gateway eines WLAN-VLANs. Die Root-Bridge
  lag hinter dem VXLAN, der VXLAN-Port war `root-port`. In diesem Zustand ging nichts
  Geflutetes aus der CPU des Switches ins VXLAN, auch keine Router Advertisements, während
  Unicast durchging: Telefone im WLAN bekamen keine IPv6-Adresse. Mit `edge=yes` ist der Switch
  selbst Root, der VXLAN-Port `designated-port`, und die Advertisements kommen an. Auf lab-np2
  liess sich der Fehler auch als `root-port` nicht nachstellen, er hängt also auch am Chip.
  BPDUs mit `/interface/bridge/filter` zu verwerfen, bringt nichts: Die Regeln zählten auf
  beiden Geräten keine einzige BPDU und änderten nichts.
  Pro VLAN gibt es genau einen `/interface/bridge/vlan`-Eintrag; RouterOS lehnt überlappende
  Einträge derselben VLAN-ID (z.B. ein `1-4094`-Bereich neben einem Eintrag für VLAN 4) mit
  `vlan already added` ab (geprüft gegen CHR 7.24.5).

## `logical_interfaces()`: die vereinheitlichte Sicht für alles Nachgelagerte

`L2Setup::logical_interfaces()` liefert für **alle drei** Domänen-Arten eine gemeinsame
`LogicalInterface`-Sicht (Interface-Name, IP-Adressen, `use_ospf`, `enable_dhcp_client`,
`enable_dhcp_server`). IP-/DHCP-/OSPF-Setup (siehe [ospf-generation.md](ospf-generation.md)) iteriert
ausschließlich über diese Sicht und muss daher selbst nie unterscheiden, ob eine logische
Schnittstelle ein Einzelport, eine flache Bridge oder eine VLAN-Ebene einer getaggten Bridge ist.
Für eine Bridge (flach oder getaggt) werden `use_ospf`/`enable_dhcp_client`/`enable_dhcp_server`
dabei als "mindestens eine beteiligte Root hat dieses Flag" berechnet. Die Tags eines
Bridge-Mitglieds selbst zählen also nicht, nur die der Bridge. Bei einer VLAN-Ebene einer getaggten
Bridge zählen zusätzlich die Tags des Interfaces, dem eine IP-Adresse auf dieser VLAN gehört
(`L2Port::Ip`'s `owner`, typischerweise das VLAN-Interface). Auf der Standard-Bridge gibt es kein
NetBox-Interface für die Bridge, dort ist das VLAN-Interface der einzige Ort für diese Tags. Bei
bridge-losen Ports der Standard-Bridge ist die Root der Port selbst, dessen Tags zählen deshalb mit.
