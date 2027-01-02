# Config-Helper

NetBox ist die Quelle der Wahrheit, aber die Daten waren in schlechtem Zustand: In der
gespeicherten Produktionsantwort hatten von 41 RouterOS-Geräten 15 keine Primary IPv4 und 14 kein
`lo`, von 201 Adressen 73 kein Prefix gleicher Länge, 167 Ports kein Kabel. Der Generator erzeugt
trotzdem für alle etwas; die Lücken fallen nicht als Fehler auf, sondern als Konfiguration, die
etwas anderes tut als das Netz. Die Regeln, wie man richtig modelliert
([netbox-modeling.md](netbox-modeling.md)), verteilen sich über viele NetBox-Formulare. Darum hat
der Provisioner zwei Werkzeuge:

1. **Befunde:** was in NetBox fehlt oder nicht zusammenpasst und, wo er es lesen kann, was das
   Gerät anders macht. Nur lesen.
2. **Helfer:** für die Standardfälle ein kurzer Ablauf, der die nötigen NetBox-Objekte anlegt oder
   ändert. Ein Helfer schreibt nur in NetBox, nie auf ein Gerät; dorthin kommt es über „Anwenden“.

Aufgerufen werden die Helfer vom Port aus, in der [Interface-Ansicht](interface-view.md) der
Geräteseite.

## Grundsätze

- **Plan, Vorschau, Bestätigen.** Jede Helfer-Aktion berechnet zuerst einen *NetBox-Plan*: die
  Liste der Objekte, die angelegt, geändert oder gelöscht werden, mit altem und neuem Wert. Der
  Plan wird angezeigt und erst nach Bestätigung geschrieben, wie beim Anwenden auf ein Gerät.
- **Vorschau bis aufs Gerät.** Der Plan wird zusätzlich auf die schon geladene NetBox-Antwort im
  Speicher angewendet (`FetchTopology`). Daraus baut der Provisioner wie gewohnt die Topologie
  (`build_topology_from`) und erzeugt die Konfiguration der betroffenen Geräte. Die Vorschau zeigt
  deshalb neben dem NetBox-Plan auch das RouterOS-Skript, das danach beim Anwenden käme. Fehler
  des Generators (MTU ungleich, Prefix fehlt, …) zeigen sich, *bevor* etwas in NetBox steht.
- **Nichts automatisch reparieren.** Der Befund schlägt Korrekturen vor, er führt keine aus.
  Jede Korrektur ist eine Helfer-Aktion mit Plan und Bestätigung, so wie der Provisioner auch
  auf Geräten nichts von selbst repariert.
- **Keine MACs von MikroTiks in NetBox.** Auch ein Import vom Gerät überträgt keine
  MAC-Adressen. Nur das Gerät hinter einer statischen Lease (ohne RouterOS) trägt seine MAC,
  als primäre (sonst `LeaseMacNotPrimary`).
- **Board-Wissen bleibt in `hw_facts.rs`.** Welche Ports ein Board hat, wo PoE-out ist, welches
  Funkpaket es braucht: Der Helfer fragt `hw_facts.rs`, statt eine zweite Tabelle zu führen.

## Befunde

Die Befunde stehen oben auf der Site-Seite, die Netz-Befunde auf der Site-Übersicht, ihre Anzahl
an den Gerätekarten, und auf der Geräteseite gruppiert an den Zeilen der Interface-Ansicht.

### NetBox in sich

Prüfungen, die nur NetBox brauchen (`topology/findings.rs`), einmal pro geladener Topologie
gerechnet. Jeder Befund hat eine Schwere (Fehler: Generator scheitert oder macht etwas Falsches;
Warnung; Hinweis) und die Objekte mit Link: Geräte, Ports, VLANs und Tunnel auf ihre Seite im
Provisioner, Adressen, Prefixe, Services und Pools nach NetBox. Fast jede Regel aus `netbox-modeling.md`
ist eine Prüfung:

- Gerät mit Platform `routeros` ohne `lo` (`NoLoopback`), ohne Primary IPv4 (`NoPrimaryIpv4`), beides
  Fehler, oder mit Primary IPv4 nicht auf `lo`.
- Ein RouterOS-Gerät, dessen Namen ein anderes NetBox-Gerät auch hat (`DeviceNameTaken`, Warnung;
  NetBox erlaubt das an einem anderen Standort): Die Identity unterscheidet sie nicht, ein Gerät,
  das sich an seiner Adresse mit dem Namen meldet, gilt als dieses.
- Eine Primary IPv4 auf `lo` ohne `ospf` an irgendeinem Interface (`LoopbackWithoutOspf`, Fehler):
  Niemand kündigt sie an, der Provisioner erreicht das Gerät dort nicht.
- Ein Gerät, das über seine OSPF-Nachbarn keine Wurzel erreicht und selbst keine ist
  (`NoWayToRoot`, Warnung): Sein Ping-Watchdog überwacht nichts ([Watchdog](watchdog.md)). Kein
  Befund, wo `watchdog_target` sagt, was es überwacht; ein unlesbarer Wert dort ist
  `WatchdogTargetInvalid` (Fehler).
- Adresse ohne Prefix gleicher Länge (`AddressWithoutPrefix`); `dhcp` an einem Interface, in dessen
  Prefix keine Adresse für einen Pool frei und keine einem Gerät fest zugewiesen ist
  (`DhcpPoolEmpty`, ein /30 mit beiden Hosts an Routern belegt, ein /31): Der Generator setzt
  dort keinen DHCP-Server auf, ohne Fehler, und der Befund rechnet wie er (`dhcp_serves_v4`). Ist
  die Client-Adresse einem Gerät ohne RouterOS mit MAC zugewiesen (statischer Lease), entsteht
  ein Server mit `address-pool=static-only`, der nur die Leases vergibt: kein Befund. Hat das
  Interface ein anderes Netz mit Pool, ist es kein
  Befund: Sein einer DHCP-Server bedient das, und das Netz ohne Platz braucht keine Clients (das
  /31 neben dem DHCP-Netz einer Funkbrücke ohne RouterOS).
- Ein Client im Netz eines DHCP-Servers, dessen Interface MACs hat, aber keine primäre
  (`LeaseMacNotPrimary`, Fehler am Router und am Client): Der statische Lease entsteht nicht
  ([Statische DHCP-Leases](netbox-modeling.md)).
- Kabel, dessen Enden nicht im selben Netz liegen (`NoCommonSubnet`), nur ein Ende `ospf` hat
  (`OspfOnOneEnd`) oder ungleiche MTU (`MtuMismatch`). Netz und `ospf` nur, wenn beide Enden (der
  Port oder seine Bridge) IPv4 haben: Ein Brückengerät ohne Adresse arbeitet nur auf L2, das OSPF
  des Routers geht hindurch.
- Verkabelter Port eines RouterOS-Geräts mit IP, aber ohne `ospf` (`AddressWithoutOspf`, Hinweis:
  es gibt Kunden-Ports).
- Interface-Namen, die wie ein Port aussehen, aber keiner sind (`PortLikeName`, `ether3-alt`).
- `wlan<N>`-Port an einem Gerät, dessen Board nur `wifi<N>`-Radios hat (`WlanPortOnWifiBoard`,
  Fehler am Interface; nach dem Gerätetyp, `hw_facts::wifi_only_device_type`, mit
  `BOARD_ALIASES`): Der Generator hielte es für ein CAP des alten `/caps-man` und richtete die
  Radios nicht ein (ap-aussen, ein wAP ax mit `wlan1`/`wlan2`: leerer Diff, kein Fehler). Das wAP ac
  (`runs_wireless`) darf `wlan<N>` haben.
- RouterOS-Gerät, dessen Device Type kein Board-Profil hat und dessen Board die Tabelle in
  `hw_facts.rs` nicht kennt (`DeviceTypeWithoutProfile`, Fehler): Es wird nichts erzeugt. Abhilfe:
  [Board erfassen](#board-erfassen). Ein Profil, das diese Version nicht liest
  (`BoardProfileInvalid`, Fehler; es wird nur vom Provisioner geschrieben): neu erfassen.
- VLAN ohne VLAN-Gruppe (`VlanWithoutGroup`); WLAN ohne VLAN (`WlanWithoutVlan`, Fehler am
  Controller und an den APs ihrer Gruppe: Die Clients verbinden sich und erreichen nichts).
- WLAN-Gruppe ohne `controller`, aber mit APs (`WlanGroupWithoutController`, Fehler an den APs):
  Der Provisioner lässt die Gruppe weg, und für ihre APs scheitert der Generator
  (`MissingController`); ohne APs ist es kein Befund, es wird nichts daraus gebaut. Im Lab an
  `lab-wap` in `lab-wlan` geprüft (vorübergehend, danach zurück).
- Gerät, dessen Radios das Land der Site brauchen (AP oder Controller einer WLAN-Gruppe, ein
  Radio ohne Wireless Link mit eigenem Land), dessen Site aber keine Region hat oder deren oberste
  Region kein bekanntes Land ist (`NoCountry`, Fehler: der Generator scheitert mit
  `MissingCountry`/`UnknownCountry`). Ein Radio nur als Port in einer Bridge braucht kein Land. Im
  gespeicherten Export: `lte-17` (Site ohne Region); im Lab an `lab-wap` geprüft (Region der Site
  und WLAN-Gruppe vorübergehend, danach zurück).
- Ein Ende eines Wireless Links ohne RF-Rolle (`RadioWithoutRole`, Warnung): Das Radio behält seine
  Konfiguration, die Funkbrücke wird nicht eingerichtet.
- Ein Uplink mit `nat` ohne `internet` (`NatWithoutInternet`, Warnung): `nat` setzt `internet`
  voraus (Z2); in NetBox fehlt das Tag.
- Ein Netz mit `guest` oder `protected` ([interne Firewall](firewall.md#interne-firewall)):
  sein Gateway hat `ospf` (`InternalFirewallOnOspf`, Fehler: keine Regeln, das Netz bleibt
  offen), seine Prefixe tragen verschiedene Tags (`InternalFirewallTagsDiffer`, Warnung), oder
  kein RouterOS-Gerät hat eine Adresse im Prefix (`InternalFirewallWithoutGateway`, Warnung).
- Ein Uplink oder das Gateway eines Netzes mit interner Firewall auf einem Switch, der im Chip
  routet (`RoutedByCpu`, Warnung): Seine Ports gehen über die CPU, damit die Firewall sieht, was
  geroutet wird ([L3-Hardware-Offloading](firewall.md#l3-hardware-offloading)).
- Ein WireGuard-Tunnel ([VPNs](vpn.md#bgp-aus-netbox)): ein Ende, zu dem die Gegenstelle
  aufbaut, hat weder `outside_ip` noch `endpoint` noch eine globale IPv6 an `lo` (`TunnelEndUnreachable`, Fehler), oder die
  Rolle `hub`/`spoke` der Termination widerspricht `vpn_hub` der Geräte (`HubRoleContradicts`,
  Warnung).
- Ein Tunnel mit BGP-Gruppen, der von einer Adresse läuft, die in einem Prefix seiner Gruppen
  liegt (`TunnelEndpointCarried`, Fehler, [VPNs](vpn.md#termination-und-aussenadresse)): Die
  Gegenseite lernt den Weg dorthin über den Tunnel selbst, und er flattert. Die Adresse gehört in
  ein Prefix ohne Gruppe mit dem Tag `tunnel-endpoint`: Ohne `outside_ip` an der Termination gibt
  der Helfer „Tunnel-Endpunkt“ dem Gerät eine solche an `lo` (in der Zeile des Tunnels
  vorgeschlagen, wo der Pool der Site eine hat); mit `outside_ip` gewinnt diese, dann ist sie in
  NetBox von Hand zu ändern oder zu entfernen.
- Die Termination eines Tunnels, den der Provisioner erzeugt, hängt an `lo`, einem Port, einer
  Bridge oder einem Port einer Bridge (`TunnelAtWrongInterface`, Fehler): Daraus würde er den
  Tunnel machen, darum erzeugt er für das Gerät keine Konfiguration
  (`TUNNEL_AT_WRONG_INTERFACE`). Sie gehört an ein eigenes Interface vom Typ virtual: Die Zeile
  (bei `lo` die Zeile Loopback) schlägt „Tunnel-Interface“ vor. Sie bietet „Tunnel abräumen“
  nicht an, und das Abräumen vom anderen Ende lässt das
  Interface stehen, mit seinen Adressen.
- Pool fehlt oder ist fast voll (`PoolMissing`, `PoolNearlyFull`, siehe [Pools](#pools)).
- Die Befunde der Interface-Ansicht (ein L3-Übergang pro VLAN, tagged VLAN am Port, Strecke
  unvollständig, Label, VLAN ohne Port), siehe [dort](interface-view.md#was-geprüft-wird).

Den Stand des gespeicherten Exports schreibt der Test `findings_of_netbox_example` nach
`target/netbox-example/findings.txt`.

### NetBox gegen Gerät

Für erreichbare Geräte liest der Provisioner das Gerät nur und vergleicht. Das Gerät ist die
Wahrheit über das, was *ist*, NetBox über das, was *sein soll*; welche Seite recht hat,
entscheidet der Mensch: „In NetBox übernehmen“ (Helfer) oder „Gerät anpassen“ (Anwenden).

- **Nachbarn → Kabel** (`device/neighbors.rs`): `/ip/neighbor` (MNDP/LLDP) sagt, welches Gerät an
  welchem Port hängt. Fehlt das Kabel in NetBox oder geht es anderswohin, ist das ein Befund, mit
  „Kabel übernehmen“ bzw. „Verbindung“. Zugeordnet wird über den Namen des Nachbarn (Identity =
  NetBox-Name) und seinen Port, nicht über die MAC. „Nachbarn lesen“ auf der Site-Seite fragt jedes
  Gerät mit einer eigenen Abfrage (`access.neighborFindings`), alle gleichzeitig, und zeigt jedes,
  sobald es antwortet; die Geräteseite zeigt es in der Live-Prüfung der Interfaces.
- **Adressen und Leases**, die nur auf dem Gerät stehen: in der Live-Prüfung, mit [Adresse
  übernehmen](#adresse-übernehmen) und [Lease übernehmen](#lease-übernehmen).
- **PoE**, das NetBox anders hat als das Gerät: in der Live-Prüfung, siehe [PoE](#poe).
- **Die ganze Site:** siehe [Abweichung von NetBox](#abweichung-von-netbox).

Was dabei gelernt wurde:

- Auf dem Gerät heissen die Ports wie die generierte Config sie nennt (`s01-core`), auch die,
  die ein Nachbar meldet. Zugeordnet wird über den NetBox-Namen (Default-Name) oder das Kürzel
  vor dem ersten `-` (`s01` ist `sfp-sfpplus1`).
- Über eine Funkbrücke sieht ein Router den Router der Gegenseite, nicht das Brückengerät. Ein
  Kabel zu einem Brückengerät (Rolle `wireless-bridge` oder ein Port mit RF-Rolle) gilt deshalb als
  erfüllt, solange das Gerät dort nur bekannte Geräte sieht, die NetBox anderswo hat.
- Im Lab hatten `lab-ap1`, `lab-sxt-a` und `lab-sxt-b` `discover-interface-list=*2000011`: Die
  Discovery verweist auf eine Interface-Liste, die ein Apply entfernt hat (die Factory-Liste
  `LAN`), und ist damit aus. Das meldet der Befund als eigenen Fehler statt lauter „sieht
  niemanden“. Der Generator setzt sie jetzt auf die Interface-Liste `maintenance` (die Ports zu
  eigenen Geräten und die freien Ports, dieselbe wie für mac-telnet), nicht auf Kunden-Ports.

### Abweichung von NetBox

Am Anfang und nach Arbeiten von Hand gilt für jedes Gerät dieselbe Schleife: den Diff ansehen,
was davon gewollt ist (dann NetBox korrigieren, etwa mit „Adresse übernehmen“) und was falsch
(dann anwenden). Den Überblick gibt „Abweichung von NetBox“ auf der Site-Seite (`diffSite`,
`device/site_diff.rs`, `components::site::site_diff`): Ein Job der Site liest ihre RouterOS-Geräte,
vier zugleich, und meldet je Gerät, was ein Anwenden je Tabelle hinzufügt, ändert und entfernt (wie
das Skript: Updates ohne Felder zählen nicht), oder warum es nicht lesbar war. Die Karte zeigt
den Zwischenstand in der Reihenfolge von NetBox, jedes Gerät eine Zeile hoch (beim Lesen
verschiebt sich nichts; was nicht Platz hat, endet in „…“ und steht im Tooltip): von jedem Gerät
mit Änderungen die Übersicht des Diffs (hebt entfernte Adressen, statische Leases, OSPF und
Bridge-Ports hervor) und „Details“: ein Popup mit den übrigen Tabs des Diffs der Geräteseite (Felder, Skript, Zurück);
sie zählt, wer schon „entspricht NetBox“. Der Job sperrt kein Gerät, ein
Anwenden daneben geht; ein zweiter Start gibt den laufenden zurück, und die Seite übernimmt beim
Öffnen den letzten Job der Site.

Historische Reste in echten Konfigurationen (deaktivierte oder verwaiste Einträge) sind nicht
automatisch Anforderungen; der Mensch entscheidet beim Übernehmen.

## Helfer

Jeder Helfer ist ein kurzes Formular, das einen Plan erzeugt (`backend/src/helper/`, im Frontend
`components/netbox_helper/`, ein Modul pro Helfer).

### Neues Gerät

Vom freien Port eines Routers aus („Neues Gerät anschliessen“, `helper::new_device`): das
Gerät hängt an diesem Port. Frei ist ein Port ohne Kabel und einer, dessen einziger Kabelweg
offen an einem Patchpanel endet (Front- oder Rear-Port ohne weiteres Kabel, `landing`): im Feld
der Normalfall, Port → Panel → Dose, die Dose ohne dokumentiertes Gerät. Das neue Kabel geht
dann von diesem offenen Ende zum Gerät, die Panels bleiben, wie NetBox sie hat. Sieht die Live-Prüfung dort ein MikroTik, das NetBox nicht kennt
(`NeighborsNotInNetbox` mit Board), ist die Aktion ein Lösungsvorschlag mit Identity, Board und
Port der Gegenseite. Ein Gerät ohne Kabel zu einem bekannten Gerät hat keinen Einstieg: die
Ersteinrichtung braucht den Nachbarn.

Eingabe: Name, Device Type, Rolle, Port am neuen Gerät (gesehen, sonst `ether1`) und für einen
Access Point die WLAN-Gruppe (nur Gruppen mit Controller). Der **Device Type** ist einer der
MikroTik-Typen in NetBox (`Query.newDeviceOptions`): RouterOS meldet das Board
(`RB962UiGS-5HacT2HnT`), NetBox heisst die Typen meist wie MikroTik sie verkauft („hAP ac“).
Vorgewählt ist der Typ, dessen Modell oder Part Number das gesehene Board ist; sonst wählt man,
und fehlt der Typ, legt man ihn zuerst in NetBox an (entschieden 2026-10-24). Die Rolle ist mit
`router` vorbelegt.

Ein Plan (entschieden 2026-10-24):

1. Device (`CreateDevice`): Site des Routers, Platform `routeros` (nach Namen gesucht, wie
   `has_routeros` sie erkennt), Device Type, Rolle, Status aktiv, Tenant des Routers (sein
   eigener, sonst der seiner Location; ohne beide keiner, dann gilt der der Site). Der Tenant
   trägt die Zugangsdaten, und die Ersteinrichtung loggt sich vom Router aus ein. Dazu
   `wlan_group`, wenn gewählt.
2. Der Port, an dem das Kabel landet, und das Kabel selbst, wenn es an einem Patchpanel beginnt
   oder das Gerät ein Brückengerät ist (sonst legt es „Verbindung“ an). Legt NetBox ihn mit dem Device Type schon an, übernimmt
   der Schreib-Job diesen. Weitere Ports legt der Helfer nicht an: die des Device Types kommen
   von NetBox, ein Port, den NetBox nicht hat, ist für den Generator frei.
3. „Loopback“ und, ausser für ein Brückengerät (Rolle `wireless-bridge`), „Verbindung“ zum Port
   (/31, `ospf`, Labels), beide auf der Vorschau des Geräts gerechnet. Ein Brückengerät bekommt
   nur das Kabel; seinen Richtfunk macht danach „Funkbrücke“.

Die Schritte nach dem Gerät verweisen auf seine Objekte als geplante (`ObjectId::Planned`, siehe
[Technik](#technik)); der Schreib-Job setzt die Ids ein, die NetBox beim Anlegen vergibt.
„Rückgängig“ löscht alles in umgekehrter Folge, zuletzt das Gerät mit den Ports seines Device
Types. Nach dem Schreiben führt „Zum neuen Gerät“ auf dessen Seite mit der
Ersteinrichtung; der Router bekommt die Verbindung mit „Anwenden“.

### Loopback

Nächste freie `/32` aus dem Loopback-Pool (siehe [Pools](#pools)), auf `lo`, als
Primary IPv4, dazu eine `/128` aus dem IPv6-Loopback-Pool als Primary IPv6. Was schon da ist,
bleibt: ein `lo`, eine Adresse der IP-Version darauf, eine Primary IP, die diese Adresse ist.

`POST …/available-ips/` legt die Adresse mit der Länge des Prefixes an (`/26`), nicht
als `/32`. Der Plan liest deshalb die erste freie Adresse (`GET …/available-ips/?limit=1`) und
legt sie beim Schreiben als `/32` bzw. `/128` an, nachdem er geprüft hat, dass sie noch frei ist.
Hat sie inzwischen jemand, bricht er ab (siehe Gleichzeitige Änderungen).

Frei in NetBox heisst nicht frei im Netz: Ein Gerät, das NetBox nicht kennt, kann die Adresse
schon haben. Deshalb prüft der Plan jede neue Adresse gegen die Routen eines Routers der
OSPF-Area, die alle dieselben kennen (`helper/routes.rs`, nur lesend): zuerst den
Einstiegs-Router (`management_proxy.device`), sonst die Router mit den meisten OSPF-Interfaces,
den ersten von dreien, der antwortet. Liegt die
Adresse in einer Route, die spezifischer ist als der Pool-Prefix (eine /32 aus OSPF, ein
Transfernetz), überspringt er sie und nimmt die nächste freie. Die übersprungene zeigt der Plan
mit Route und Gateway an, damit sie in NetBox nachgetragen wird. Antwortet keiner, vergibt der
Helfer keine Adresse. Der Schreib-Job rechnet den Plan neu und
prüft damit noch einmal.

### Verbindung

Zwei Varianten, beide mit dem nächsten freien Netz aus dem Transfer-Pool (`POST
…/available-prefixes/`), `ospf` an beiden Enden, gleicher MTU an beiden Enden (Vorgabe übernehmen
oder eingeben) und als Label je dem Namen der Gegenseite, wo es ihn nicht schon nennt (dieselbe
Regel wie `LabelNotFarEnd`: ohne Gross-/Kleinschreibung und Satzzeichen, das eine im anderen):

- **Direkt:** Zwei Ports wählen (oder ein Kabel aus dem Befund übernehmen). Plan: Kabel, falls es
  fehlt; ein `/31`, je eine Adresse an beide Enden. Ein `/31` hat genau zwei Adressen, ohne
  Netz- und Broadcast-Adresse (RFC 3021); der Transfer-Pool reicht so doppelt so weit wie mit
  `/30`. Die vorhandenen `/30` bleiben gültig, der Helfer vergibt nur neue als `/31`.
- **Über eine Bridge:** Die beiden Router hängen an den Enden einer [Funkbrücke](#funkbrücke).
  Plan: ein `/29` mit festen Adressen für die beiden Router und die beiden Brückengeräte, siehe
  [Brückengeräte mit fester Adresse](#brückengeräte-mit-fester-adresse).

Geprüft (CHR 7.24.5): `three_node_ospf_chain_over_31` (Kette über zwei `/31`, OSPF mit dem
generierten `type=broadcast` auf beiden Hops `Full`, Anwenden über den Nachbarn) und
`mac_telnet_setup_over_31` (Ersteinrichtung und Tunnel über den Nachbarn im `/31`). Der
Generator vergleicht bei der Ersteinrichtung nur Netze, der DHCP-Pool betrifft nur `dhcp`-Netze.

„Direkt“ (`helper/connection.rs`, nur zwischen Ethernet-Ports, `NOT_ETHERNET` sonst: eine Bridge,
ein VLAN-Interface oder Radio bekommt kein Kabel; angeboten nur an einem solchen Port): vom
eigenen Port aus die Gegenseite und deren Port wählen
(`linkPorts`; ein Port mit Kabel zu einem Router bringt die Gegenseite mit) und optional die MTU (sonst die grössere der
beiden Ports). Was schon da ist, bleibt: ein Kabel zwischen den beiden, Adressen in einem
gemeinsamen Netz. Fehlt dessen Prefix (`AddressWithoutPrefix`, klr-sw-01 – chateau-11 mit einem
`/30`), legt der Plan es an, im kleinsten Prefix, das es enthält, mit der Site des Geräts, ausser
jenes gehört einem Pool (wie „Adresse übernehmen“); beim Schreiben dürfen genau die beiden
Adressen darin liegen (`CreatePrefix.holding`), jede andere heisst, das Netz ist vergeben. Im Lab
geprüft mit einem vorübergehenden Kabel lab-crs125 `ether4` – lab-np2 `ether10` und
`10.99.99.1/30`, `.2/30`: Prefix geschrieben, Befund weg, Rückgängig nahm es wieder weg. Abgelehnt wird ein Port mit Kabel woandershin, in einer Bridge oder mit einer
IPv4 ausserhalb des Netzes der Gegenseite. Das `/31` ist das erste aus `available-prefixes` des
Pools, in dem NetBox auch keine Adresse hat (ältere Verbindungen haben oft Adressen ohne Prefix)
und das kein Router routet (wie bei Loopback). Das neue Prefix bekommt kein Tag, als
Beschreibung die beiden Geräte. Ports und Geräte stehen in der Auswahl in NetBox' Reihenfolge
(`topology/natural.rs`, wie NetBox' `naturalize_interface`). Meldet der Vergleich mit den Geräten an einem Port, den NetBox hat, „kein Kabel“ und sieht das
Gerät dort genau einen Nachbarn, dessen Port NetBox auch hat, öffnet „Verbindung“ mit diesen beiden
Enden. Den Helfer selbst im Lab geprüft: Plan, Vorschau, Schreiben und Rückgängig mit zwei
vorübergehenden Ports `sfp-sfpplus2` an lab-np1 und lab-np2 (danach gelöscht); das Lab-NetBox hat
dafür den Transfer-Pool `192.168.101.0/24`.

**Verbindung abräumen** (`helper/disconnect.rs`): Nimmt eine falsche Verbindung aus NetBox, damit
„Verbindung“ die richtige anlegen kann. Für einen Port: sein Kabel, seine Adressen aus dem
Transfer-Pool und die der Gegenseite im selben Netz, das Prefix dieses Netzes, wenn danach nichts
mehr darin ist (nie ein Prefix des Pools selbst), und mit dem Kabel an beiden Enden das Label,
wenn es die Gegenseite nennt (dieselbe Regel wie oben), und `ospf`, wo keine andere IPv4 bleibt.
Andere Adressen (ein Kunden-Netz) bleiben. Ist eine
der Adressen die Primary IP eines Geräts, lehnt der Helfer ab. Die Adressen verschwinden beim
nächsten Anwenden von den Geräten; ein Gerät, das sonst keine Verbindung zu einem Router hat,
nennt der Plan als abgeschnitten, bis die neue Verbindung an beiden Enden angewendet ist. In
„Verbindung“ bekommt ein gewählter Port, dessen Verbindung im Weg ist (Kabel woandershin, IPv4
aus dem Transfer-Pool nicht im Netz der Gegenseite), einen Knopf „Verbindung an … abräumen“. Eine
andere IPv4 (ein Kunden-Netz) nimmt „Verbindung abräumen“ nicht, darum kein Knopf: Der Plan lehnt
den Port ab (`PORT_ADDRESSED`), das Netz geht mit „Kunden-Anschluss abräumen“. Der Port kann auch der
Gegenseite gehören; geschrieben wird im Job des Geräts, dessen Seite fragt. „Rückgängig“ legt
Gelöschtes aus dem JSON wieder an, das NetBox vorher hatte (mit neuer ID). Im Lab geprüft mit
vorübergehenden Ports `sfp-sfpplus2` an lab-np1 und lab-np2 und `ether9` an lab-np2: Knopf,
Plan, Vorschau, Schreiben, Rückgängig (Kabel, Adressen, Prefix, Label und `ospf` wieder da),
danach gelöscht.

**Kabel übernehmen** (`helper/cable_takeover.rs`): Sieht das Gerät an einem Port genau einen
Router (kein Brückengerät), aber NetBox hat dort ein Kabel woandershin (`CableElsewhere`) oder an
einen anderen Port desselben Geräts (`OtherFarPort`; nicht bei einem Gerät ohne RouterOS: eine
Ubiquiti-Brücke meldet ihre Bridge `br0`, das Kabel steckt an `lan0`), bietet die Live-Prüfung der Zeile „Kabel
übernehmen“ mit beiden Enden an; ohne Kabel in NetBox „Verbindung“ mit beiden Enden. Der Plan ist
„Verbindung abräumen“ an jedem der beiden Ports, der in NetBox eine andere Verbindung hat (Kabel
oder Adressen), nacheinander auf der Vorschau des vorigen, dann „Verbindung“ auf dem Ergebnis,
deren Schritte hinten angehängt. Ein Kabel über ein Patch-Panel lehnt er ab (`PORT_PATCHED`): Das
neue Kabel wäre direkt und ersetzte, was NetBox vom Gebäude dokumentiert; das korrigiert man von
Hand. Im Lab geprüft: das Kabel lab-np2 `ether2` – lab-wap `ether1` in NetBox vorübergehend auf
lab-wap `ether2` gelegt, auf lab-np2 Live prüfen, „Kabel übernehmen“ (11 Schritte, neues `/31`,
lab-wap als abgeschnitten genannt), Schreiben, Rückgängig, danach das Kabel zurückgelegt.

### Kunden-Netz

Für einen Port oder ein VLAN das **Parent-Prefix** wählen: Der Helfer bietet die Prefixe der Site
des Geräts an (Kunden-Netze gehören zum Standort), gewählt wird von Hand, nicht automatisch.
Plan: nächstes freies Netz darin (Länge wählbar, Vorgabe `/24`), Gateway-Adresse (erste Adresse)
am Port bzw. an einem neuen virtuellen VLAN-Interface, `dhcp`. Dazu oder allein ein
**IPv6-Prefix** der Site: das nächste freie `/64` mit `::1` als Gateway am selben Interface, das
`dhcp` per SLAAC ankündigt. Ohne Range ist der DHCP-Pool der freie Rest des Netzes. Mit dem
Häkchen „DHCP-Range anlegen“ (nur bei IPv4 und DHCP-Server, Z35) legt der Plan danach eine
IP-Range mit Rolle `dhcp` an (`CreateIpRange`), die dann der Pool ist: erste und letzte Adresse
als Nummer im Netz (bei einem `/24` das letzte Oktett), leer die obere Hälfte (bei einem `/24`
`.128`–`.254`); die untere bleibt für feste Adressen. Eine Nummer vor `2` (Netz, Gateway) oder
nach der vorletzten Adresse lehnt der Plan ab (`DHCP_RANGE_OUTSIDE`); das Schreiben verlangt die
Rolle `dhcp` in NetBox (`NO_DHCP_ROLE`) und keine Range im Netz. Im Lab geprüft an lab-wap
`ether2` mit erster Adresse 100: Pool `.100-.254` im Skript der Vorschau und nach dem Schreiben,
Rückgängig nimmt die Range mit; nicht angewendet.

`helper/customer_net.rs`:
- **Auswahl:** freie Ports und Bridges (ohne IPv4, oder ein Kunden-Netz mit `dhcp` ohne IPv6;
  nicht in einer Bridge, ohne VLAN, nicht zu einem Router verkabelt) und die VLANs des Geräts
  ebenso. Jede Familie ist wahlfrei („keins“), mindestens eine muss es sein; so bekommt ein
  bestehendes IPv4-Kunden-Netz sein IPv6 nachträglich, eine Familie, die der Port schon hat,
  lehnt der Plan ab. Ein VLAN mit einem
  virtuellen Interface ohne Adresse bekommt das Netz dort, sonst entsteht ein neues virtuelles
  Interface mit dem Namen des VLANs (Mode access, Untagged VLAN).
- **Parent-Prefixe:** je Familie die Prefixe mit Scope der Site des Geräts, ohne Tag `loopback`/`transfer`
  und ohne Adresse eigener Länge darin (also selbst kein Netz). Die Topologie liest dafür den Scope
  der Prefixe (`IpPrefixData.site`).
- **Plan:** das erste freie Netz der Länge (`available-prefixes`), in dem NetBox keine Adresse hat
  und das kein Router routet, auch nicht teilweise (`Routes::overlapping`). Dazu das Prefix mit
  Scope Site und, bei einem VLAN, dem VLAN, die erste Adresse als Gateway und das Tag `dhcp`.

Im Lab geprüft an lab-np1 mit einem vorübergehenden Port `ether9` und einem VLAN `lab-test` (199)
im Prefix `192.168.120.0/22` (Scope Lab): Die Vorschau zeigt in beiden Fällen Pool, DHCP-Server
und DHCP-Netz. Für das VLAN habe ich geschrieben und rückgängig gemacht, danach alles gelöscht.
IPv6 ebenso an `ether9` mit `fd99:1ab::/48` (Scope Lab): beide Familien zusammen (Vorschau mit
`fd99:1ab::1/64 advertise=yes` neben Pool und DHCP-Server), und an einem schon mit
`192.168.120.1/24` und `dhcp` versehenen Port nur das `/64`; IPv4 dort lehnt der Plan ab.

### OSPF- und DHCP-Flags

Die Tags `ospf`, `dhcp`, `dhcp-client`, `nat`, `internet` eines Interfaces als Schalter (`helper/flags.rs`).
Die Tabelle zeigt die Interfaces des Geräts in NetBox' Reihenfolge mit Adressen, Kabel und
Bridge. Ports einer Bridge fehlen, weil dort
die Tags der Bridge zählen; einer mit eigenem Tag steht trotzdem da, damit es sich entfernen lässt.
Ein umgestellter Schalter ist markiert, der Plan ändert je Interface die Tags in einem Schritt.
Von einem Port der Interface-Ansicht her zeigt die Tabelle nur dieses Interface.
Darunter stehen die Befunde des Geräts, wie sie nach den umgestellten Schaltern wären
(`topology.findings(deviceId:, after:)` rechnet sie auf der Vorschau des Plans), mit Links nach
NetBox. Schaltet man etwa `ospf` an einem Ende einer Verbindung aus, erscheint „`ospf` nur an einem
Ende“, bevor etwas geschrieben ist. Im Lab geprüft an lab-np1: `ospf` an `sfp-sfpplus1` aus zeigt
den Befund, `nat` an `ether2` zeigt in der Vorschau die `srcnat`-Regel; Schreiben und Rückgängig.

### PoE

Eine Beziehung zwischen zwei Ports (`helper::poe`): `PSE` am speisenden, `PD` am gespeisten. Die
Karte wählt die Richtung (das Gerät speist oder wird gespeist), seinen Port und Gerät und Port der
Gegenseite (die Geräte der Site und die, zu denen seine Kabel gehen; alle Ethernet-Ports, auch von
Geräten ohne RouterOS). „Vom Gerät ablesen“ liest `/interface/ethernet/poe/monitor` und zeigt die
Ports mit `poe-out-status=powered-on`, mit der Gegenseite aus dem Kabel in NetBox oder, ohne
Kabel, aus `/ip/neighbor`; „Übernehmen“ setzt sie in die Karte. Hat NetBox es schon so (Kabel,
`PSE` hier, `PD` dort), steht „in NetBox so erfasst“ statt des Knopfs. Der Plan setzt `PSE` und `PD`
(`UpdateInterface.poe`) und legt das Kabel an, wenn beide Ports frei sind. Ein Kabel woandershin
wird abgelehnt. Ob das Board am Port PoE-out hat, weiss NetBox nicht (kein Board-Modell); der
Generator setzt `poe-out` ohnehin nur, wo das Board es hat. Im Lab geprüft an lab-np1: abgelesen
`e01-sxt-a` und `e02-ap1`, übernommen, `lab-sxt-a ether1` bekam `PD`, Rückgängig nahm es wieder
weg. Ein gespeistes Gerät meldet seine Quelle nicht; abgelesen wird deshalb am speisenden.
Von einem Port der Interface-Ansicht her ist er vorbelegt, die Gegenseite mit dem Ende seines
Kabels.

Speist das Gerät, darf die Gegenseite offen bleiben (`PoeInput.pd` leer): dann bekommt nur der
Port `PSE`, und der Generator schaltet dort PoE-out ein (`setup_poe` braucht kein Kabel). So
läuft PoE, bevor das Gerät am anderen Ende in NetBox ist. Kommt es online, sieht die
Live-Prüfung es am Port, und „Neues Gerät anschliessen“ legt es an. An einem `PSE`-Port bekommt
dabei sein Port gleich `PD` (`new_device`). Ist das Gerät schon erfasst und verkabelt, schlägt die
Live-Prüfung „PoE vervollständigen“ vor, sobald der Port laut Gerät speist (`powered-on`) und am
Gegenüber `PD` fehlt (`PoeProblem::PdMissing`). „PoE“ ist dann mit dem Port und dem Kabelende
vorbelegt. Im Lab geprüft: lab-core `ether1` allein auf `PSE` geschrieben und zurückgenommen.

Die dritte Richtung „Kein PoE an diesem Port“ nimmt einen Eintrag wieder heraus
(`Helper.poeRemove`, `helper::poe::plan_remove`, `UpdateInterface.poeRemoved`): den Modus des
Ports und am anderen Kabelende den passenden (`PD` gegenüber einem `PSE` und umgekehrt), denn ein
Ende allein sagt nichts. Ein Gegenüber mit demselben oder keinem Modus bleibt.

Geprüft gegen das Gerät wird in der Live-Prüfung der Interfaces (`device::poe::mismatches`,
`LiveRow.poe`), an jedem Port eines RouterOS-Geräts mit Modus in NetBox:
- `PSE`, aber der Port hat kein `poe-out` (`/interface/ethernet`): das Board kann dort nicht
  speisen.
- `PSE` mit Kabel, aber `poe-out-status=waiting-for-load`: am anderen Ende bezieht nichts Strom.
  Das Gerät dort kann kein PoE, hat ein eigenes Netzteil oder ist aus. Im Lab so bei lab-np2
  `ether3` zu lab-ap2, das bewusst ohne Strom ist. Ohne Kabel ist das kein Befund: Der Port
  wartet auf sein Gerät (lab-np2 `ether4`).
- `PD`, aber das Gerät speist dort selbst (`powered-on`).
Jeder dieser Ports bekommt den Vorschlag „PoE-Eintrag entfernen“: „PoE“ mit „Kein PoE“
vorbelegt. Nicht prüfbar: ob ein Port PoE annimmt (RouterOS meldet es nicht pro Port), und alles
an Geräten ohne RouterOS; deren Einträge lassen sich nur von Hand entfernen. Im Lab geprüft:
`ether4` von lab-np2 entfernt (NetBox nimmt `poe_mode` leer an), Rückgängig setzte `PSE` wieder.

### Funkbrücke

Vervollständigt oder korrigiert eine Brücke zwischen zwei Routern, deren beide Geräte in NetBox
schon existieren (anlegen ist Teil von „Neues Gerät“); Brückengeräte ohne RouterOS siehe
[unten](#brückengeräte-ohne-routeros). Aufgerufen auf der Seite einer der beiden
Brücken (`radioBridgeCandidates`: Geräte mit genau einem Funk-Port) oder vom Router-Port
einer Richtfunk-Zeile der Interface-Ansicht her, dann für das dort verkabelte Brückengerät mit
diesem Router-Port vorbelegt. Von einem freien Router-Port her („Als Richtfunk“) wählt man zuerst
das Brückengerät (genau ein Funk-Port, kein Kabel zu einem Router), dann ebenso. Eingabe: ob diese
Brücke AP oder Station ist (immer gewählt, vorbelegt mit ihrer RF Role), die andere Brücke
(vorbelegt mit der Gegenseite ihres Wireless Links), je Seite der Router-Port nur dort, wo
`ether1` noch nicht zu einem Router verkabelt ist, optional die Adresse jeder Bridge und die SSID.

Plan (`helper::radio_bridge`) für jede Seite:

- Kabel vom ersten freien Ethernet-Port zum gewählten Router-Port, falls keines zu einem Router
  geht (`NoRouterPort` ohne beides).
- Die Bridge des Geräts (die des Funk-Ports, sonst ein vorhandenes Bridge-Interface), sonst eine
  neue `bridge` mit `ospf`; Ethernet-Port und Funk-Port als ihre Ports (`UpdatePort`).
- Der Funk-Port mit dem RouterOS-Namen (`wlan1`, bei 60 GHz `wlan60-1`; `NameTaken`, wenn das
  Gerät schon so ein Interface hat) und der RF Role.
- `lo` mit Loopback wie der Helfer „Loopback“, falls sie fehlt.

Dann der Wireless Link: einer zu einem dritten Gerät wird abgelehnt (`WirelessLinkElsewhere`). Ein
vorhandener bekommt fehlende SSID (Eingabe, sonst der Name des APs) und, wenn er offen ist, WPA
Personal mit einem erzeugten PSK (24 Zeichen). Ein vorhandener PSK bleibt; ist der Link
verschlüsselt, NetBox gibt den PSK aber nicht heraus, bricht der Plan ab (`PskUnreadable`). Ohne
Link wird einer angelegt (`CreateWirelessLink`). Ändert sich am Funk etwas, stehen AP und
Station in `apply_together`: Sie finden sich erst wieder, wenn beide die neuen Einstellungen
haben. Das geht nur gemeinsam (Batch); nacheinander lädt der Fallback der zuerst angewendeten
Seite die alten Einstellungen zurück.

Zuletzt das Segment: L3-Interfaces sind die beiden Router-Ports (bzw. deren Bridge) und die beiden
Bridges. Das Netz ist das IPv4-Netz eines Router-Ports (`PortAddressed`, wenn der andere eins
ausserhalb hat), sonst ein neues `/29` aus dem Transfer-Pool. Jedes Ende ohne IPv4 bekommt eine
Adresse darin (die eingegebene oder die nächste freie, gegen die Routen geprüft wie bei
„Verbindung“; `NetworkTooSmall`, wenn das Netz keine vier Adressen hat) und `ospf`. Für IPv6
reichen die Link-Local-Adressen, die Brücken sind über ihre Loopback erreichbar. Die Adresse,
die eine Brücke per DHCP hatte, kennt NetBox nicht; ist sie die nächste freie, bekommt sie
dieselbe, sonst eine andere (die eingegebene geht vor).

Zuletzt die Labels: An beiden Kabeln bekommt jedes Ende den Namen des Geräts am anderen Ende,
wo sein Label es nicht schon nennt (`LabelNotFarEnd`), wie bei „Verbindung“. Hat der Plan für
das Interface schon eine Änderung (`ospf`), kommt das Label in dieselbe: Eine zweite fände das
Label beim Schreiben schon geändert.

Geschrieben werden Port-Änderungen (Name, RF Role, Bridge, vorher geprüft) und der Wireless Link
(`POST wireless/wireless-links/`, `status=connected`, `auth_cipher=aes`); der PSK steht nicht im
Fingerprint und nicht im Job-Log. Rückgängig nimmt beim geänderten Link Authentication und PSK
wieder weg.

Im Lab geprüft an `lab-sxt-a`/`lab-sxt-b`: vollständig ergab „NetBox hat schon alles dafür“; ohne
die Bridge-Adresse von `lab-sxt-b` plante der Helfer `192.168.101.12/29` (dieselbe) und schrieb
sie; ohne RF Role an `lab-sxt-b wlan1` setzte er `station`. Anlegen des Links, Umbenennen und
Verkabeln sind nur mit Unit-Tests geprüft (`schopf_burri_gets_its_addresses` am Produktions-Export:
drei Adressen in `172.17.0.40/29`, `ospf` auf beiden Bridges).

#### Brückengeräte ohne RouterOS

Zwei Brückengeräte ohne Platform `routeros` (zwei UISP Wave Nano,
[foreign-radio-bridge.md](foreign-radio-bridge.md)) richtet man von Hand ein, als L2-Brücke
mit DHCP-Client. Sie sind Kandidaten wie die mit RouterOS (`radioBridgeCandidates.routeros`),
ein Ethernet-Port nach dem NetBox-Typ, und die andere Brücke ist von derselben Art (eine mit
RouterOS gegenüber einer ohne: `NoRouterOs`). Eine Wave Nano hat zwei Funk-Ports, `wlan0`
(60 GHz) und das 5-GHz-Backup `wlan1`: Angezeigt wird sie mit dem einen 60-GHz-Port
(`main_radio`), geplant werden alle. Die Funk-Ports der beiden Seiten bilden Paare, über den
Wireless Link, den einer hat, sonst über den gleichen Namen; einer ohne Gegenstück ist
`RadioUnpaired`, einer mit Link zu einem dritten Gerät `WirelessLinkElsewhere`. Das Formular hat keine Adressen. Der Plan
(`helper::foreign_radio_bridge`) ist die Seite von NetBox und den Routern:

- Kabel und Labels wie oben, die RF Role an jedem Funk-Port (`UpdatePort` ohne Bridge).
- Je Paar der Wireless Link mit SSID; ein neuer mit erzeugtem PSK, den man auf den Funkgeräten
  setzt.
  Ein vorhandener bekommt keinen: Seine Geräte laufen mit einem Schlüssel, den NetBox nicht kennt.
  Nichts in `apply_together`, die Funkgeräte wendet der Provisioner nicht an.
- Ein `/31` aus dem Transfer-Pool zwischen den beiden Router-Ports für OSPFv2, das Nachbarn nur
  im selben Subnetz bildet. Ein Router-Port in einer Bridge ist `PortInBridge`: Netze, `dhcp`
  und `ospf` kämen auf die Bridge und alle ihre Ports (1og-sw2 `ether13` steckt in seiner
  Client-Bridge); „Aus Bridge lösen“ macht ihn vorher frei.
- An jedem Router-Port ein eigenes `/29` aus dem Transfer-Pool, die erste freie Adresse darin am
  Port, mit `dhcp_lease_time` 120 s (`LEASE_SECONDS`): Eine Wave Nano nimmt das erste Angebot und
  wechselt innerhalb einer Lease zum anderen Router, wenn ihrer oder die Strecke ausfällt.
- `ospf` und `dhcp` an beiden Router-Ports.

Vorhandenes bleibt: Das Netz, das beide Router-Ports haben, ist das Transfernetz, eins, das nur
ein Port hat, sein DHCP-Netz; ein zweites eigenes (oder ein eigenes `/31`) ist `PortAddressed`.
Die beiden Netze des Plans liegen nicht übereinander (`next_free_network` lässt die schon
geplanten Prefixe aus). Die Vorschau generiert für den Router auf der AP-Seite.

Im Lab geprüft: `lab-wave-a`/`lab-wave-b`, von Hand so eingerichtet, ergaben nur RF Roles und
Labels. Zwei vorübergehende Wave-Geräte zwischen `lab-core ether1` und `lab-np2 ether9` (nur
geplant, nicht geschrieben) bekamen `192.168.101.28/31` und die beiden `/29` `.64` und `.72`; die
Vorschau von lab-core hatte den DHCP-Server mit `lease-time=120s`.

### Richtfunk abräumen

Nimmt das Netz einer Richtfunk-Strecke aus NetBox, damit „Funkbrücke“ oder eine andere
Verbindung an ihre Stelle kann. Aufgerufen von der Richtfunk-Zeile der Interface-Ansicht („Richtfunk
abräumen“, auf dem Router wie auf dem Brückengerät), mit einem Funk-Port der Strecke.

Plan (`helper::radio_disconnect`): L3-Enden sind die Bridges beider Brückengeräte und die
Router-Ports (bzw. deren Bridge), die mit ihnen verkabelt sind. Von diesen gehen die IPv4-Adressen
im Netz des Segments: jedes Netz auf einer Bridge eines Brückengeräts, im Transfer-Pool oder an
mindestens zwei Enden. Eine Primary IP bricht den Plan ab (`PrimaryAddress`). Das Prefix des
Netzes geht, wenn danach nichts mehr darin ist (wie bei „Verbindung abräumen“), `ospf` und
`dhcp` an jedem Ende, an dem keine andere IPv4 bleibt, und an beiden Kabeln das Label, das das
andere Ende nennt. Eine Strecke über Brücken ohne RouterOS (Wave Nano, „Funkbrücke“ mit
[fremden Brückengeräten](#brückengeräte-mit-fester-adresse)) geht genauso: Ihr `eth0` zählt nach
dem NetBox-Typ als Ethernet-Port, und mit dem `/31` und den beiden DHCP-Netzen der Router-Ports
gehen dort `ospf` und `dhcp`.
Kabel, Brückengeräte, ihre Bridges und die Funk-Ports bleiben. Der Wireless Link geht nur mit dem
Schalter im Plan (`DeleteWirelessLink`, das Rückgängig legt ihn samt PSK wieder an). IPv6 bleibt:
„Funkbrücke“ legt im Segment keine an.

Nach dem Anwenden sind die Brückengeräte abgeschnitten, niemand kündigt ihre Loopback mehr an;
ein Router auch, wenn er nur über diese Strecke erreichbar war (`cut_off`).

### Kunden-Anschluss abräumen

Das Gegenstück zu „Kunden-Netz“, aufgerufen von der Kunden-Zeile der Interface-Ansicht
(„Kunden-Anschluss abräumen“) mit dem Interface der Zeile: einem Port, einer Bridge oder einem
VLAN-Interface.

Plan (`helper::customer_disconnect`): alle Adressen des Interfaces (eine Primary IP bricht ab),
ihr Prefix, wenn danach nichts mehr darin ist, vorher seine IP-Ranges (`DeleteIpRange`, die
DHCP-Range von „Kunden-Netz“; sonst bliebe das Prefix stehen und würde beim nächsten
„Kunden-Netz“ als Eltern-Prefix angeboten), `dhcp` und die VLANs am Port (`UpdatePortVlan`:
untagged und tagged weg, ohne Mode). Bei einer Bridge sind das die Bridge und ihre Ports, bei
einem VLAN-Interface die Kunden-Ports des Geräts mit seinem VLAN (Ethernet, in keiner Bridge,
kein Kabel zu einem RouterOS-Gerät). Ein VLAN-Interface, das sonst nichts hat (kein `ospf`,
`nat`, `internet`, `dhcp-client`, Label oder tagged VLAN), wird gelöscht (`DeleteInterface`, nach seinen
Adressen). Das VLAN selbst bleibt, andere Geräte können es haben. Ein Port, dessen L3 anderswo
liegt, verliert nur sein VLAN.

### Aus Bridge lösen

Nimmt einen Port aus der Bridge eines Kunden-Anschlusses, vom Menü des Ports aus
(`helper::bridge_leave`): ein Schritt `UpdatePort` ohne Bridge (`leaves_bridge`, geprüft gegen
die Bridge von vorher) und, wenn der Port eigene VLANs hat, `UpdatePortVlan` ohne sie. Danach
ist er frei. Sein Kabel bleibt, die Bridge mit Adressen, Prefix und `dhcp` auch: War er ihr
letzter Port, nennt der Plan sie (`NetboxPlan.emptied_bridge`), ihr Netz erreicht dann
niemanden, und „Kunden-Anschluss abräumen“ auf ihrer Zeile nimmt es heraus. Ein Port ohne
Bridge ist `NO_BRIDGE`. Im Lab geprüft an lab-np2 `ether4` (letzter Port von `lan`): Plan mit
dem Hinweis, geschrieben, Rückgängig brachte ihn zurück in `lan`.

### Adresse übernehmen

Trägt eine Adresse, die nur auf dem Gerät steht, in NetBox an ihrem Interface ein, damit das
nächste Anwenden sie nicht entfernt (Datenkorrektur).
Die Live-Prüfung der Interfaces findet sie: statische Einträge von `/ip/address` und
`/ipv6/address` (ohne link-local), deren IP keines der NetBox-Interfaces des Geräts hat. Adressen
an Interfaces, die der Provisioner nicht verwaltet, lässt das Anwenden stehen, wie BGP: Tunnel
(`gre`, `ipip`, …), PPPoE-Clients und alles andere von Hand Eingerichtete; die Prüfung zeigt sie
deshalb nicht (`/interface` vom Typ nicht `ether`, `bridge`, `vlan`, `vxlan`, `wlan`, `wifi`,
`w60g`, `loopback`). Eine an einem gelöschten Interface (`*35`) entfernt es. Sie
stehen an der Zeile ihres NetBox-Interfaces (über den Port-Namen oder eine andere Adresse, die
NetBox dort hat) unter „Nur auf dem Gerät“, als Warnung, sonst unter den weiteren Befunden. Den
Knopf „<Adresse> übernehmen“ gibt es nur, wenn NetBox die IP nirgends hat; hat sie ein anderes
Gerät oder kein Interface, nennt die Zeile das.

Plan (`helper::address_takeover`): `CreateAddress` am Interface, davor `CreatePrefix` für ihr Netz,
wenn NetBox weder dieses Prefix noch eine Adresse darin hat und die Länge keine Host-Länge ist
(`/32`, `/128`), mit dem kleinsten Prefix, das es enthält, als „aus“ und der Site des Geräts
(ausser in einem Pool, wie bei den anderen Helfern). Hat NetBox die IP schon, ist das
`ADDRESS_IN_NETBOX`.

Eine Adresse, die NetBox an keinem Interface annimmt, trägt der Plan als andere Adresse ein. Das
betrifft die Netz-ID ihres Netzes (ausser IPv4 `/31`, `/32` und IPv6 `/127`, `/128`) und bei IPv4
die Broadcast-Adresse (NetBox' `IPAddress.clean`, 4.7: „is a network ID, which may not be
assigned to an interface“). RouterOS hat so etwas, wo eine IPv6-Adresse ohne Host-Teil gesetzt
wurde (`2a02:16a:fe01:1::/64` auf router-loch `vlan-home`). Eingetragen wird der erste Host
ihres Netzes, den NetBox nirgends hat (hier `2a02:16a:fe01:1::1/64`). Der Plan nennt das als
Warnung (`NetboxPlan.replaced_address`), denn das nächste Anwenden ersetzt die Adresse auf dem
Gerät durch die neue. Ist im Netz kein Host frei, ist das `NO_HOST_FREE`.

Im Lab geprüft an lab-np1 `ether6`: `192.168.199.1/30` über NetBox und
Anwenden aufs Gerät gebracht, in NetBox gelöscht; die Live-Prüfung zeigte sie, der Plan legte
Prefix und Adresse an, danach war der Diff leer; Rückgängig und Anwenden nahmen sie wieder weg.

### Lease übernehmen

Trägt den Client eines statischen DHCP-Leases, den nur der Router hat, in NetBox ein, damit das
nächste Anwenden ihn schreibt statt entfernt (Datenkorrektur, wie „Adresse übernehmen“; zum
Modell siehe [NetBox-Modellierung](netbox-modeling.md), „Statische DHCP-Leases“). Die
Live-Prüfung liest `/ip/dhcp-server` und seine Leases: die statischen, deren Adresse NetBox
nicht als Lease des Routers hat, stehen an der Zeile des Server-Interfaces (bei einem Lease für
alle Server die Zeile, deren Netz die Adresse enthält) unter „Leases nur auf dem Gerät“, als
Warnung, mit dem, was NetBox nicht halten kann (`block-access`, `rate-limit`, Lease-Zeit, …)
und dem Hinweis, wenn NetBox die Adresse an einem anderen Gerät hat. Der Knopf „Lease
<Adresse> übernehmen“ kommt nur für einen Lease mit MAC (nicht per Client-ID), dessen Adresse
NetBox nirgends hat.

Das Formular nimmt den Namen, den der Client geschickt hat (`host-name` bis zum ersten
Steuerzeichen: ein Tinkerforge-Brick füllt sein Feld mit Nullbytes auf), sonst den Kommentar;
Device Type und Rolle aus NetBox, „Generic“ und `client` vorgewählt, wo es sie gibt. Plan
(`helper::lease_takeover`): `CreateDevice` an der Site des Routers ohne Plattform,
`CreateInterface` `eth0` mit der MAC als primärer (`dcim/mac-addresses`, dann
`primary_mac_address` am Interface), `CreateAddress` mit der Länge des DHCP-Netzes. Abgelehnt
wird eine Adresse in keinem DHCP-Netz des Routers (`NO_DHCP_NETWORK`), eine, die NetBox schon
hat, eine ungültige MAC (`INVALID_MAC`) und ein vergebener Name. Die Übersicht der Site hebt
entfernte statische Leases hervor. Im Lab geprüft an lab-np2 `lan`: ein Client mit MAC über
NetBox und Anwenden als Lease aufs Gerät gebracht (danach leerer Diff), in NetBox gelöscht; die
Live-Prüfung zeigte ihn mit Name und MAC, der Plan legte Gerät, Interface und Adresse an,
danach war der Diff leer.

### VLAN am Port

Legt ein VLAN untagged an einen Port des Geräts (Mode access), für einen Kunden: das Netz eines
VLAN-Interfaces, dessen VLAN noch an keinem Port liegt (Befund `VlanWithoutPort`, von der
Kunden-Zeile aus mit dem VLAN vorbelegt), oder einen Port, dessen Netz auf einem anderen Gerät
liegt und über das VXLAN der VLAN-Gruppe kommt (aus „Rolle zuweisen“ einer unbekannten Zeile mit
dem Port vorbelegt, auch einer freien).

Plan (`helper::port_vlan`): ein Schritt `UpdatePortVlan`, tagged VLANs am Port fallen weg (Z26).
Ohne VLAN (`vlan: null`, nur über die API, für die Anwohner) nimmt er Mode und VLANs vom Port.
Zur Wahl stehen (`portVlanOptions`) die Ethernet-Ports ohne Bridge, Adresse, Uplink
(`dhcp-client`, `nat`, `internet`) und Kabel zu einem RouterOS-Gerät, auch einer mit einem VLAN (das dann
ersetzt wird), und die VLANs, die das Gerät schon hat, oder aus einer Gruppe mit `vxlan_vni`: ein
lokales VLAN eines anderen Geräts erreichte den Port nicht. Gewählt wird in zwei Stufen, erst die
VLAN-Gruppe, dann ihr VLAN. Vorbelegt ist die Gruppe des vorbelegten VLANs, sonst die eines VLANs,
das das Gerät schon hat, die eines WLANs zuerst.

VLANs aus verschiedenen Gruppen dürfen auf einem Gerät liegen. Weggelassen und im Plan abgelehnt
wird, was der Generator nicht aufsetzen könnte:

- eine VID, die auf dem Gerät schon ein anderes VLAN hat (`VLAN_ID_TAKEN`, im Generator
  `AmbiguousVlanIds`): RouterOS kennt nur die Nummer, nicht die Gruppe. Das VLAN, das der Port
  selbst hat, zählt nicht, er bekommt ja das neue.
- ein getunneltes VLAN einer Gruppe, deren VXLAN auf dem Gerät in einer anderen Bridge hängt, als
  der Port käme (`VXLAN_IN_BRIDGE`, im Generator `PortInMultipleBridges`). Der Port kommt in die
  modellierte Bridge, die sein VLAN schon führt, sonst in die Standard-Bridge
  ([L2](l2-generation.md#schritt-2-nach-root-gruppieren-root-lose-ebenen-zusammenführen)).

Was diese Regeln nicht fassen, fängt der Plan ab: Er setzt auf seiner Vorschau L2 auf wie der
Generator und lehnt mit dessen Fehler ab, wenn das Gerät vorher ging und danach nicht mehr. Hat
der Port das VLAN schon (und kein tagged), lehnt der Plan ab (`PORT_HAS_VLAN`). Im Lab geprüft:
lab-wap `ether2` von VLAN 104 auf 105, Vorschau (`pvid=105` an seinem Bridge-Port), Schreiben und
Rückgängig; die Gruppe `lab-wlan` war vorbelegt.

### WLAN ändern

Neuer Name, neues WPA-Passwort oder ein- und ausschalten (Status `active`/`disabled`) eines
WLANs (`helper::wlan`, ein Schritt `UpdateWirelessLan`),
der Plan des Controllers der WLAN-Gruppe. Gerufen wird er vom Anwohner-UI
([Self-Service](self-service.md#ändern)); im Admin-Schema ist er `Helper.wlan`, ein Formular
der Admins gibt es dafür nicht. Die Passwörter stehen weder im Fingerprint noch im Job-Log.

Ebenso nur aus dem Anwohner-UI kommen „Gerät anschliessen“ (`helper::connect_device`) und „Raum
eines Geräts“ (`helper::device_location`), beschrieben in [Self-Service](self-service.md#ändern).
Mehrere Helfer zusammen plant `helper::sequence`: jeden auf der Vorschau der vorherigen, ihre
Schritte zu einem Plan aneinandergehängt (`NetboxPlan::append`); geschrieben wird dieser Plan
in einem Job (`helper::write` nimmt die Teile).

### Umbenennen

Ein Gerät bekommt in NetBox einen neuen Namen (`helper::rename`, E23), geöffnet mit
„Umbenennen“ im Menü ⋮ im Kopf der Geräteseite. Weitere Geräte lassen sich im selben Plan
umbenennen, so dass zwei Namen getauscht oder in einer Kette weitergegeben werden können: Erst am
Ende muss jeder Name einmal vorkommen, sonst lehnt der Plan ab (`DEVICE_NAME_TAKEN`, ein leerer
Name `NAME_MISSING`). Die Schritte:

- `UpdateDeviceName` pro Gerät, in einer Reihenfolge, in der kein Name einem anderen noch
  gehört (NetBox hält Namen eindeutig). Bei einem Tausch oder Ring bekommt das erste Gerät
  zuerst einen Namen für den Moment (`<alt>-umbenennen`), danach seinen neuen.
- `UpdateInterface` mit dem neuen Namen als Label für jeden Port eines anderen Geräts, der per
  Kabel zum umbenannten führt und dessen Label es nennt (dieselbe Regel wie `LabelNotFarEnd`).
  Andere Labels bleiben.

Die Vorschau zeigt die Diffs des Geräts (Identity, das WebFig-Zertifikat für den neuen Namen) und
der Geräte an seinen Kabeln, deren Port-Namen nach ihm heissen. Ausgerollt wird wie jede
NetBox-Änderung. Bis dahin meldet sich das Gerät mit dem alten Namen. Ist das der neue eines
anderen Geräts (nach einem Tausch), gilt es trotzdem als das richtige, wenn es die Seriennummer
meldet, die NetBox für dieses Gerät hat (`device::wrong_device`, `/system/routerboard
serial-number` gegen NetBox' `serial`); ohne Seriennummer in NetBox bleibt es `WrongDevice`, bis
es angewendet ist. Die Geräteseite zeigt dann unter „Änderungen“, dass sich das Gerät als das
andere meldet, mit „Ist das richtige Gerät“ (`confirmDeviceIdentity`, E43): Die Bestätigung gilt
für diese Identity (`device::identity_confirmed`, in `state_dir/confirmed_identities.json`), bis
ein Login eine andere sieht, also bis das Anwenden den neuen Namen gesetzt hat. Bis dahin hält
das automatische Rollout das Gerät zurück (`IdentityConfirmed`): Ein Admin wendet es von Hand an
oder gibt es frei. Der Kopf der Geräteseite sagt, dass die Identity bestätigt ist. Ein Login aus
den letzten 60 s wird nach einer Umbenennung in NetBox neu geprüft (`Login.named_other`), damit
der Tausch nicht an einem alten Login vorbeigeht.

Im Lab geprüft (`lab_helpers.rs`, Fall `rename`, 2026-12-07): lab-crs226 als „lab-crs226-neu“,
lab-np2 mit dem neuen Port-Namen an `ether8`, vom automatischen Rollout angewendet wie in der
Vorschau, dann rückgängig. Ein Haltegrund des Rollouts kam dabei nicht.

### Tunnel-Endpunkt

In der Zeile Loopback eines Hubs (`vpn_hub`) und jedes Geräts, an dem ein Tunnel endet, den der
Provisioner erzeugt (WireGuard, GRE), solange es keinen Endpunkt hat und der Pool seiner Site
einen hergibt (`tunnel::endpoint_wanted`); als Vorschlag auch in der Zeile des Tunnels mit dem
Befund `TunnelEndpointCarried`, wenn dessen Termination keine `outside_ip` hat (die gewänne
sonst, und der Befund bliebe; eine `outside_ip` auf der Loopback leert man in NetBox von Hand)
(`helper::tunnel_endpoint`): die nächste freie `/128` aus dem Pool `tunnel-endpoint` seiner Site
an `lo` (ohne `lo` legt er es an). Die erste Adresse eines IPv6-Prefixes, die
Subnet-Router-Anycast-Adresse, lässt er aus, wie „Loopback“ auch: NetBox gibt sie in einem Pool
als frei aus. Von ihr laufen die Tunnel des Geräts, wo die Termination keine
`outside_ip` hat. Das Prefix liegt in keiner BGP-Gruppe, so lernt die Gegenseite den Weg dorthin
nie über den Tunnel selbst. „Loopback“ hält eine solche Adresse nicht für die IPv6-Loopback.

### GRE-Tunnel

An einem Hub in der Zeile Loopback (`helper::gre_tunnel`): ein GRE-Tunnel zu einem anderen
Hub, gewählt werden die Gegenseite (nur RouterOS-Geräte mit `vpn_hub`: GRE braucht an beiden
Enden ein festes IPv6), das IPsec-Profil von NetBox (oder keines), die
BGP-Gruppen (die an Prefixen und Tunneln vorkommen) und die MTU (ohne 1380: GRE über IPv6 und ESP
brauchen gut 100 Byte). Der Plan:

1. an beiden Enden der Tunnel-Endpunkt, wo er fehlt (wie „Tunnel-Endpunkt“);
2. an beiden ein Interface `gre-<Gegenseite>` vom Typ `virtual` mit der MTU;
3. das nächste freie `/31` aus dem Transfer-Pool mit einer Adresse an jedem Ende, dazu ein
   `/127`, wo ein IPv6-Transfer-Pool ist (darüber laufen die BGP-Sitzungen). Ohne einen solchen
   für die Sites der beiden Enden warnt der Plan „Keine IPv6-Adressen im Tunnel“
   (`NetboxPlan.withoutIpv6Transfer`): BGP liefe dann nur über IPv4;
4. der Tunnel, `gre`, Status `planned`, mit Profil und Gruppen (`CreateTunnel`);
5. zwei Terminations `peer` an den neuen Interfaces, ihr Endpunkt als `outside_ip`
   (`CreateTunnelTermination`).

Hat NetBox zwischen den beiden schon einen GRE-Tunnel (`TUNNEL_EXISTS`) oder ein Interface des
Namens (`INTERFACE_TAKEN`), plant er nichts. Danach in den Diffs beider Enden prüfen und den
Tunnel in NetBox auf `active` stellen. Für die Vorschau liest er das Profil mit seinen Policies
und Proposals über REST, wie die Topologie es aus GraphQL hat. Die Vorschau setzt die IDs der
neuen Interfaces bitgleich als `i32` in `termination_id` (GraphQL kennt nur `Int`), die Topologie
liest sie so zurück.

### WireGuard-Tunnel

In der Tunnel-Sicht des Geräts (`/device/<id>/vpn`, Knopf „WireGuard-Tunnel“, als Entwurf über
den Tunneln; `helper::wireguard_tunnel`): ein WireGuard-Tunnel zu einem anderen RouterOS-Gerät.
Gewählt werden die Gegenseite, der Name, unter dem das wartende Ende erreichbar ist (DDNS, Custom
Field `endpoint` der Termination; leer: sein Tunnel-Endpunkt oder die globale IPv6 an `lo`), der
UDP-Port (leer: der kleinste ab 51820, den keines der beiden Geräte für einen anderen
WireGuard-Tunnel braucht), die BGP-Gruppen und die MTU (ohne 1420). Wer wartet, folgt `vpn_hub`
wie beim Erzeugen ([VPNs](vpn.md#bgp-aus-netbox)): der stärkere Hub; zwischen gleichen wählt das
Formular. Der Plan:

1. am wartenden Ende ohne Namen dessen Tunnel-Endpunkt als `outside_ip`, aus dem Pool
   `tunnel-endpoint` seiner Site, wo er fehlt (wie „Tunnel-Endpunkt“); ohne Pool die globale
   IPv6 an `lo`, ohne die auch nichts (`WIREGUARD_UNREACHABLE`). Das aufbauende Ende braucht
   nichts davon, es darf hinter NAT sitzen; ist das wartende Ende ohne Namen aber nur über IPv6
   erreichbar, braucht das aufbauende einen IPv6-Tunnel-Endpunkt als Zeichen, dass es IPv6 nach
   aussen hat, sonst verlangt der Helfer einen Namen (`WIREGUARD_NEEDS_NAME`; chateau-11, nur IPv4
   über LTE, bekam die IPv6 der Gegenseite);
2. an beiden ein Interface `wg-<Gegenseite>` vom Typ `virtual` mit der MTU;
3. das nächste freie `/31` aus dem Transfer-Pool mit einer Adresse an jedem Ende, dazu ein
   `/127`, wo ein IPv6-Transfer-Pool ist (sonst die Warnung „Keine IPv6-Adressen im Tunnel“);
4. der Tunnel „WireGuard <a> – <b>“, `wireguard`, Status `active`, mit dem Port als `tunnel_id`
   und den Gruppen (`CreateTunnel.tunnel_id`): Anders als „GRE-Tunnel“ nicht `planned`, so zeigt
   die Vorschau die Konfiguration beider Enden, und das Rollout bringt sie;
5. zwei Terminations: zwischen gleichen Hubs das aufbauende Ende `spoke`, sonst beide `peer`
   (`vpn_hub` entscheidet, kein `HubRoleContradicts`), das wartende mit `outside_ip` oder Name.

Hat NetBox zwischen den beiden schon einen WireGuard-Tunnel (`TUNNEL_EXISTS`), ein Interface des
Namens (`INTERFACE_TAKEN`) oder braucht eines der Geräte den gewählten Port schon
(`WIREGUARD_PORT_TAKEN`), plant er nichts. Die Schlüssel rechnet der Provisioner selbst aus
(`wireguard_secret`), NetBox hält keine. Abgeräumt wird er mit
[„Tunnel abräumen“](#tunnel-abräumen).

### Tunnel abräumen

An der Zeile eines Tunnel-Interfaces, dessen Tunnel `gre` oder `wireguard` ist (eine solche Zeile
bietet sonst nur „Flags“ und, mit `TunnelEndpointCarried`, „Tunnel-Endpunkt“): löscht den Tunnel
mit seinen Terminations (`DeleteTunnel`, erst die Terminations, dann den Tunnel, jedes zum
Wiederanlegen), seine eigenen Interfaces (`virtual`, `gre-…`/`wg-…`, ohne VLAN) mit ihren
Adressen, deren Prefixe, wo sonst nichts darin ist (wie „Verbindung abräumen“), und den Endpunkt
an `lo` eines Geräts, an dem kein anderer Tunnel endet und das kein Hub (`vpn_hub`) ist: Ein Hub
behält ihn für die Tunnel zu den anderen Hubs, „Tunnel-Endpunkt“ böte ihn sonst gleich wieder an.
Eine Termination an einem anderen Interface (ein VLAN-Interface, `lo`, ein Port) lässt dieses mit
seinen Adressen stehen. „Rückgängig“ legt Tunnel und Terminations wieder an, die Terminations am
neuen Tunnel, an den neu angelegten Interfaces und mit dem neu angelegten Endpunkt als
`outside_ip`.

Lab-Test `gre_tunnel_and_remove` (`backend/tests/lab_helpers.rs`, 2026-12-23): „GRE-Tunnel“
zwischen lab-hex und lab-crs226 mit dem Profil `lab-gre` und der Gruppe `intern`
(`local/netbox/seed-lab.py`), abgeräumt, das Abräumen rückgängig gemacht, wieder abgeräumt; nach
jedem Schritt das Rollout gegen die Vorschau und jedes Gerät wie NetBox. Solange der Tunnel
`planned` ist, bekommen die Geräte nur ihren Endpunkt.

### Tunnel-Interface

Vorschlag in der Zeile eines Interfaces mit dem Befund `TunnelAtWrongInterface`, bei `lo` in der
Zeile Loopback (`helper::tunnel_interface`): hängt jede Termination eines erzeugten Tunnels
(WireGuard, GRE), die dort hängt, an ein eigenes Interface:

1. ein Interface vom Typ `virtual`, `gre-<Gegenseite>` (`wg-` bei WireGuard), wo die Gegenseite
   nicht in NetBox ist nach dem Tunnel (klein, `gre-` davor, wenn der Name es nicht schon hat:
   „gre-faesigrund-colab“ bleibt so); mit der MTU von „GRE-Tunnel“ (1380) bzw.
   „WireGuard-Tunnel“ (1420). Hat das Gerät
   schon ein Interface des Namens, an dem ein Tunnel enden darf und keiner endet, nimmt er das,
   mit seinen Adressen;
2. die Termination dorthin (`UpdateTunnelTermination`): Rolle und `outside_ip` bleiben; ohne
   `outside_ip` läuft der Tunnel wie bisher vom Endpunkt oder der Loopback an `lo`;
3. die Adressen im Tunnel: hat die Gegenseite ein eigenes Interface mit einer Adresse aus einem
   `/31` (`/127`), die andere davon; hängt auch sie falsch, das nächste freie `/31` (und `/127`)
   aus dem Transfer-Pool der Sites beider Enden (wie „GRE-Tunnel“), die erste Adresse hier, die zweite bekommt sie, wenn man sie umhängt;
   ist sie nicht in NetBox, keine (ihre Adressen kennt er nicht, die trägt man von Hand nach).

Das alte Interface behält seine Adressen, `lo` also Loopback und Tunnel-Endpunkt. Beim Schreiben
sucht er die Termination über REST nach Tunnel und altem Interface; findet er nicht genau eine,
bricht er ab (`NetboxChanged`). „Rückgängig“ hängt sie zurück, bevor es das neue Interface
löscht. Ohne Termination am falschen Interface plant er nichts (`NO_MISPLACED_TUNNEL`), ein
belegter Name ergibt `INTERFACE_TAKEN`.

Im Lab von Hand versucht (2026-12-24): ein Tunnel `gre-lab-colab` mit einer Termination an `lo`
von lab-hex; der Plan legte `gre-lab-colab` (MTU 1380) an und hängte die Termination um, `lo`
behielt beide Adressen, der Befund verschwand; „Rückgängig“ hängte sie zurück an `lo` und
löschte das Interface.

### Board erfassen

Geräteseite → „Weitere Aktionen“ → „Board erfassen“, oder der Vorschlag in „Was fehlt noch“, wo der
Device Type kein Profil hat (er steht vor „Loopback“). Liest vom laufenden Gerät die Ethernet-Ports
(`default-name`, `l2mtu`, `advertise`, PoE-out, Switch) und die Switch-Chips und schreibt daraus
das **Board-Profil** (`hw_profile`) an den **Device Type** in NetBox; jedes Gerät dieses Typs
nimmt es danach, der Provisioner braucht keinen Eintrag in `hw_facts.rs`
([Board-Profile](concepts/board-profiles.md)). Der Plan zeigt das Profil als JSON; was das Gerät
nicht in einer Form meldet, die das Profil tragen kann (ein unbekannter Chip), steht darin als „von
Hand zu ergänzen“. Er gleicht die Ports mit den Interface Templates des Device Types ab (Name und Typ, Radios und
virtuelle Interfaces zählen nicht): ein Port ohne Template und ein Template ohne Port stehen im
Plan unter „noch offen“, ein Device Type ganz ohne Templates ebenso; geschrieben wird trotzdem,
denn die Templates sind Handarbeit in NetBox. Auch Funkpaket und Funkmodule liest er (aus den installierten Paketen und den Tabellen
`/interface/wireless`, `/interface/wifi/radio`, `/interface/w60g`). PoE-Grenzen, den
Antennengewinn eines Richtfunk-Boards und ein Board, das `wireless` und `wifi` kann, meldet das
Gerät nicht: der Plan nennt sie unter „noch offen“, und im Formular des Helpers trägst du sie
ein (PoE-Gruppen mit ihren Strom-Grenzen, Antennengewinn, „läuft auch mit wireless“, was ein
Switch-Chip kann, den der Code nicht kennt). Was du leer
lässt, bleibt, wie es im Profil des Device Types steht; ein erneutes Erfassen verliert sie nicht. Das Profil muss die Ports genau so
erzeugen, wie das Gerät sie meldet, sonst
bricht der Helper ab, statt etwas Falsches zu schreiben. Die Reihenfolge, in der RouterOS die
Ports ausgibt, zählt dabei nicht: Er nimmt sie innerhalb jeder Art (`ether`, `sfp`, …) nach
ihrer Nummer (`capture::in_order`; ein D53G-5HacD2HnD gab `ether1`, `ether2`, `ether5`,
`ether3`, `ether4` aus). Das Feld `hw_profile` muss in NetBox
angelegt sein ([Custom Fields](custom-fields.md)).

### Brückengeräte mit fester Adresse

Ohne feste Adresse holte sich ein Brückengerät seine per DHCP-Client von einem der beiden Router
([netbox-modeling.md](netbox-modeling.md#funkbrücke)); funktionierte dieser Router nicht richtig,
war es gerade dann nicht erreichbar, wenn man es zur Fehlersuche brauchte. Der Helfer
[Funkbrücke](#funkbrücke) legt die Brückengeräte deshalb wie Router an, nur ohne Routing der
Nutzdaten:

- **Loopback** `/32` und `/128` aus den Loopback-Pools als Primary IPv4 (Router-ID) und
  Primary IPv6 (Management-Adresse).
- **Feste Adresse im `/29`** auf der Bridge des Brückengeräts, Tag `ospf` an der Bridge.
- **OSPF-Priorität 0** (v2 und v3) auf einem Brückengerät (`is_bridge_device`): Es wird nie DR
  oder BDR seines Segments, das es mit den Routern an beiden Enden teilt; Router behalten die
  Vorgabe von RouterOS (128). Geprüft (CHR 7.24.5, `bridge_devices_are_never_dr_or_bdr_of_their_segment`):
  zwei Router und zwei Brückengeräte in einem `/29` hinter einer fünften CHR als Switch; die
  Router werden DR und BDR, die Brückengeräte `dr-other`. Fällt der DR weg, übernimmt der andere
  Router, und kein Brückengerät rückt als BDR nach; kommt er zurück, sind es wieder die Router.

Warum das hilft:

- Ohne DHCP-Abhängigkeit bleibt ein Brückengerät erreichbar, solange einer der beiden Router es
  erreicht.
- Fällt die Funkstrecke aus, zerfällt das `/29` in zwei Hälften. Beide Router kündigen es weiter an,
  eine Adresse im `/29` wäre also nur zufällig richtig geroutet. Die Loopback dagegen kündigt nur
  die Seite an, auf der das Brückengerät noch hängt. So ist jedes Brückengerät auch bei
  unterbrochener Strecke von seiner Seite her erreichbar. Das ist der Fall, in dem man es am
  dringendsten braucht.

Die Nutzdaten bleiben auf L2: Die beiden Router sind im selben `/29` direkt Nachbarn und schicken
sich ihre Pakete direkt zu. Die Bridge des Brückengeräts leitet sie nur weiter. Zur CPU des
Brückengeräts kommt nur, was an seine eigenen Adressen geht (Management, OSPF-Hellos). Das
Brückengerät hat nur ein L3-Interface und kann deshalb keinen Transit-Verkehr routen. Weiterhin
gilt: Die Bridge darf keine IP-Firewall für gebridgten Verkehr einschalten (`use-ip-firewall=no`,
der Standard).

## Prefixe

| Prefix | in NetBox | vergeben wird |
|---|---|---|
| Loopback | gibt es, netzweit, IPv4 und IPv6 | `/32` und `/128` je Gerät, automatisch |
| Transfer | gibt es, netzweit, nur IPv4 | `/31` (direkt) oder `/29` (über Bridge) je Verbindung, automatisch |
| Kunden | pro Standort (Scope Site) | Netz wählbarer Länge im **gewählten** Parent-Prefix |

Transfernetze bekommen keine IPv6-Adressen: OSPFv3 und der IPv6-Verkehr laufen dort über die
Link-Local-Adressen der Ports.

Loopback und Transfer vergibt der Helfer automatisch. Die Prefixe dafür tragen die **Tags**
`loopback` (für IPv4 und IPv6) bzw. `transfer` (wie `ospf`/`dhcp` an Interfaces, Import:
[3-tags.yaml](netbox-import/3-tags.yaml)). Die Abfrage liest Tags und Scope der Prefixe (Site,
Location, Region, Site-Gruppe) und Region und Site-Gruppe jeder Site.
Kunden-Netze brauchen kein Tag: Angeboten werden die Prefixe mit Scope der Site des Geräts.

### Pools

Alle Prefixe mit demselben Tag und derselben IP-Version bilden einen **Pool**. In Produktion sind das
für `transfer` `172.17.0.0/24` (Richtfunk) und `172.17.1.0/24` (direkt), für `loopback`
`172.16.1.0/24` und `2a02:16a:fe00:ffff:ffff:ffff:ffff:ff00/120`.

- **Gemischte Längen.** Direkt- (`/31`) und Bridge-Verbindungen (`/29`) kommen aus demselben Pool.
  NetBox vergibt per First-Fit und richtet jedes Netz an seiner Grösse aus: Ein `/29` beginnt auf
  einer Achtergrenze, die `/31` davor füllen die Lücke. Lücken entstehen nur durch Löschen, und
  kleinere Netze füllen sie wieder. Die beiden heutigen `/24` reichen zusammen für 256 `/31` oder
  64 `/29`. Die Art der Verbindung ist am Netz selbst nicht mehr abzulesen; sie steht im Kabel
  bzw. im Wireless Link.
- **Reihenfolge im Pool.** Die Prefixe werden nacheinander gefüllt (aufsteigend nach Adresse).
  Ist eines voll, kommt das nächste dran. Ein neues Prefix mit dem Tag erweitert den Pool, ohne
  dass sich am Provisioner etwas ändert.
- **Pools pro Standort.** Ein Pool-Prefix kann einen Scope haben. Es gilt dann für die Sites,
  die der Scope umfasst:
  - eine Site oder eine Location darin: nur diese Site;
  - eine Site-Gruppe oder eine Region: alle ihre Sites, auch die in Untergruppen oder
    Unterregionen.

  Hat das Prefix selbst keinen Scope, gilt der des nächsten Prefix darüber. So bekommt ein
  Standort mit eigenem Internetanschluss sein ganzes IPv6-Aggregat als ein Prefix mit seinem
  Scope (Site, Site-Gruppe oder Region), und der Loopback-Pool darunter braucht keinen eigenen.
  Der Helfer nimmt für ein Gerät die Pools, deren Scope seine Site umfasst: zuerst die einer
  Site oder Location, dann die einer Site-Gruppe oder Region, je nach Adresse. Bei einer
  Verbindung zählen die Sites beider Router. Hat keine Site einen eigenen Pool, nimmt er die
  Pools ohne Scope, nie den Pool einer anderen Site (`Topology::pool_prefixes_for`). Das gilt
  für „Loopback“, „Verbindung“, „Funkbrücke“, „Richtfunk“, „Tunnel-Endpunkt“ und „GRE-Tunnel“.
  Beim Abräumen zählt jede Adresse in irgendeinem Pool.
- **Befund.** Gibt es für eine IP-Version gar keinen Pool, meldet das `PoolMissing`. Ist ein Pool
  fast voll, meldet das `PoolNearlyFull`; der Pool eines Scopes zählt dabei für sich und der
  Befund nennt den Scope. Der Helfer vergibt dann nur, was noch geht.

## Technik

- **Schreiben über die REST-API.** NetBox' GraphQL kann nur lesen. `backend/src/netbox/rest.rs`
  (reqwest) liest und schreibt unter `api/`; GraphQL kann auch keine freien Adressen auflisten.
- **Eigene Freigabe.** `allow_netbox_write` (wie `allow_apply`) und ein eigenes Token
  `netbox_write_token` mit Schreibrechten (`NetboxWritesAllowed`). Ohne beide läuft der
  Provisioner nur lesend, die Befunde gehen trotzdem. An `/graphql` kommen nur Admins, und jeder
  darf jeden Helfer. Anwohner schreiben über ihr eigenes Schema, nur an eigenen Objekten
  ([Self-Service](self-service.md#ändern)).
- **Wer war es.** Jedes Schreiben trägt `changelog_message` mit Aktion und Benutzer aus dem
  OIDC-Token (z.B. „Verbindung lab-np1 ether2 – lab-np2 ether1 (koa)“; die Aktion ist im Plan
  typisiert und wird in `i18n::changelog` gewortet). Im Changelog von NetBox steht so, wer im
  Provisioner was ausgelöst hat, auch wenn alle Änderungen mit demselben Token laufen.
- **Keine Transaktion, aber Reihenfolge und Rückweg.** NetBox' REST-API hat keine Transaktion über
  mehrere Objekte. Der Plan schreibt in einer Reihenfolge, nach der jeder Zwischenstand gültig ist
  (erst Prefix, dann Adressen, dann Primary IP). Das Schreiben ist ein Job; was geschrieben ist,
  steht in seinen Events (`NetboxWritten`, mit den alten Werten), und „Rückgängig“ ist ein eigener
  Job, der sie rückwärts abarbeitet: Angelegtes löschen, alte Werte zurück, Gelöschtes aus dem
  JSON wieder anlegen, das NetBox vorher hatte. Ein wieder angelegtes Objekt bekommt eine neue Id;
  was danach zurückkommt (die Adressen eines gelöschten VLAN-Interfaces, ein Kabel, ein Wireless
  Link, `bridge`/`parent` eines Ports), verweist auf die neue. Was der Job an einem Objekt
  geändert oder gelöscht hat, das er selbst angelegt hat (`NetboxWritten.of_created`), setzt
  „Rückgängig“ nicht zurück: Das Löschen des Objekts nimmt es mit. Nach einem Neustart des
  Provisioners geht „Rückgängig“ nicht mehr, dann bleibt NetBox' Changelog. Bricht ein Plan
  mittendrin ab, sagt der Helfer „Nur teilweise geschrieben“.
- **Gleichzeitige Änderungen.** Der Schreib-Job rechnet den Plan neu und vergleicht ihn mit dem
  gezeigten (`fingerprint`). Vor jedem Schritt prüft er den Wert, auf dem der Schritt aufbaut:
  `lo` fehlt noch, die Adresse ist noch frei, die Primary IP ist noch die alte. Das erkennt genau
  die Änderungen, die der Plan überschreiben würde, und nicht jede andere an denselben Objekten.
  PoE-Modus und MTU eines Interfaces dürfen auch schon so sein, wie der Plan sie setzt
  (`write::as_planned`): NetBox legt die Ports eines neuen Geräts nach den Vorlagen seines Device
  Types an, und eine Vorlage mit `poe_mode=pd` liess „Neues Gerät“ an einem `pse`-Port scheitern
  (lab-ap1, 2026-12-20: „NetBox changed since the plan“ nach dem Anlegen des Geräts). Einen so
  schon angelegten Port nimmt der Schritt „Interface anlegen“ eines neuen Geräts und gibt ihm,
  was der Plan vorsieht: MAC (als primäre), Tags und VLAN. Ohne MAC verlor „Lease übernehmen“
  sonst mit einem Device Type, der eine Vorlage `eth0` hat, die MAC und damit beim nächsten
  Anwenden den Lease.
- **Eigene Ids getrennt von NetBox'.** Ein Schritt verweist auf ein Objekt als
  `ObjectId::Netbox(id)` oder als `ObjectId::Planned(n)`: das Objekt, das Schritt `n` anlegt und
  das in NetBox noch keine Id hat. `n` zählt über die Pläne, auf deren Vorschau ein Plan
  gerechnet ist (`NetboxPlan::first`), so dass ein Teil hinter einen anderen kommt, ohne dass
  sich ein Verweis verschiebt; einen Teil, der nicht auf der Vorschau des Plans gerechnet ist,
  weist `append_steps` ab. Nur die Vorschau gibt einem geplanten Objekt eine Zahl
  (`preview_id`, von `u32::MAX` abwärts), und die Topologie der Vorschau kennt ihre Anzahl
  (`Topology::planned`): Ein Helfer, der auf ihr rechnet, bekommt dafür wieder `Planned`
  (`PlanId::plan_id`, `plan_device`, `plan_interface`). Beim Schreiben löst `Ids::netbox` jedes
  `Planned` zur Id auf, die NetBox dem Objekt gegeben hat.
- **Danach neu laden.** Nach dem Schreiben oder Rückgängig lädt der Provisioner die Topologie neu.
- **Tests:** die Vorschau auf dem gespeicherten Export
  (`helper::test::preview_has_what_the_plan_creates`, `preview_has_the_new_link`), die Ids
  (`helper::plan::test`, `helper::write::test::planned_objects_get_netbox_ids`), die Pläne pro
  Helfer (`helper::connection::test`, …); im Lab-NetBox (`local/lab/`) von Hand, wie bei jedem
  Helfer oben beschrieben. Gegen das laufende Lab prüft `backend/tests/lab_helpers.rs` (E9) einen
  Helfer ganz: Vorschau-Skript jedes Geräts, Schreiben, das automatische Rollout wendet genau
  diese Skripte an, danach jedes Gerät wie NetBox, Rückgängig und wieder wie vorher. Bisher mit
  „Loopback“, „Verbindung“ samt „Abräumen“ (zwei freie Ports von lab-hex und lab-crs226) und
  „Kunden-Netz“ samt „Kunden-Port abräumen“ (lab-crs226);
  „Richtfunk“ und „Neues Gerät“ brauchen freie Hardware im Lab (E42).
