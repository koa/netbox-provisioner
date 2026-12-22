# Firewall

Was der Generator an Firewall schreibt (`device/ros/firewall.rs`, auch `masquerade`
und die Liste `uplink`): die Perimeter-Firewall zum Internet, die Freigaben von dort und die
[interne Firewall](#interne-firewall) der Gäste- und geschützten Netze; dazu, welche Ports eines
Switches, der im Chip routet, über die CPU gehen ([L3-Hardware-Offloading](#l3-hardware-offloading)). Warum so:
[concepts/firewall.md](concepts/firewall.md).

## Eigene und fremde Regeln

In `/ip/firewall/filter`, `/ip/firewall/nat`, `/ipv6/firewall/filter` und
`/ipv6/firewall/address-list` gehören dem Provisioner nur die Einträge, deren Kommentar mit
`netbox-provisioner:` beginnt (Z1); jeder andere bleibt, wie er ist. Eine Regel ohne Kommentar,
die bis auf ihn einer eigenen gleicht, wird übernommen (die Regeln älterer Versionen hatten
keinen).

Die eigenen Regeln stehen **vor** den fremden, in der Reihenfolge des Ziels
(`move … destination=<erste fremde>`). Eine eigene Regel, deren Kommentar nach dem Präfix mit
`last ` weitergeht, steht dagegen **hinter** allen anderen (mikrotik-model `OWNED_LAST`, ein
zweites `move` ans Ende): das Verwerfen, mit dem eine Kette endet. So lässt eine von Hand gebaute
Regel weiter herein, was sie hereinlässt (bei router-faesigrund-keller die Webserver und das
IPsec der VPN), bis C2 das aus NetBox kann.

## Perimeter-Firewall

**Wo:** auf jedem Gerät mit einem Interface zum Internet, Tag `internet` (Z2). `nat` setzt
`internet` voraus; ein Interface mit `nat` ohne `internet` schützt der Generator trotzdem, die
Befunde melden es (`NatWithoutInternet`). Die Interfaces kommen in die Interface-Liste `uplink`
(`add_to_uplinks`), alle Regeln gelten nur für das, was dort hereinkommt (`in-interface-list=uplink`):
Das übrige Netz routet weiter ohne Regel. Ohne solches Interface schreibt der Generator keine Filter-Regel.

**Regeln**, für IPv4 und IPv6 gleich, in dieser Reihenfolge:

| Kette | Regel | Kommentar (nach dem Präfix) |
|---|---|---|
| `input` | `established,related` annehmen | `input established` |
| `input` | `invalid` verwerfen | `input invalid` |
| `input` | der Provisioner aus `api_networks` annehmen, je Netz seiner IP-Version (eine einzelne IPv4 ohne `/32`, wie RouterOS sie meldet) | `input provisioner <netz>` |
| `input` | was auf `ssh_blacklist` steht, verwerfen | `input ssh blacklisted` |
| `input` | ICMP annehmen (IPv6: ICMPv6, für ND und Path-MTU) | `input icmp`, `input icmpv6` |
| `input` | nur IPv6: UDP 546 von `fe80::/10`, die Antworten an den DHCPv6-Client | `input dhcpv6 client` |
| `input` | SSH-Stufen, siehe unten | `input ssh blacklist`, `… stage3`, `… stage2`, `… stage1` |
| `input` | SSH (TCP 22) annehmen | `input ssh` |
| `input` | die [WireGuard-Tunnel](vpn.md#wireguard-aus-netbox) des Geräts: UDP an jeder `tunnel_id`, einmal pro Port, nicht für einen `disabled` | `input wireguard <port>` |
| `input` (nur IPv6) | die [GRE-Tunnel](vpn.md#gre-mit-ipsec-aus-netbox) des Geräts, von der `outside_ip` der Gegenseite: GRE, mit IPsec-Profil auch IKE (UDP 500, 4500) und ESP; nicht für einen `disabled` | `input ike <Adresse>`, `input esp <Adresse>`, `input gre <Adresse>` |
| `input` | den Rest verwerfen (API, Winbox, DNS, SOCKS …) | `last input drop` |
| `forward` | `established,related` annehmen | `forward established` |
| `forward` | `invalid` verwerfen | `forward invalid` |
| `forward` | nur IPv4: was ein Port-Forwarding hereinlässt (`connection-nat-state=dstnat`) | `forward dstnat` |
| `forward` | nur IPv6: die [Freigaben](#freigaben), je Adresse und Port | `forward <adresse> <protokoll>/<port>` |
| `forward` | den Rest verwerfen | `last forward drop` |

Das frühere `close_dns` (DNS am `input` vom `nat`-Uplink verwerfen) geht im letzten
`input`-Drop auf, für IPv6 ebenso; ein Apply entfernt die alten Regeln, sie sind eigene.

**Bruteforce-Schutz für SSH** nach der
[MikroTik-Anleitung](https://manual.mikrotik.com/docs/firewall-and-quality-of-service/user-guides/bruteforce-prevention):
Eine neue SSH-Verbindung bringt ihre Quelle in `ssh_stage1`, eine weitere, solange sie dort steht,
nach `ssh_stage2`, dann `ssh_stage3`, dann `ssh_blacklist`. Die Regeln stehen von der letzten
Stufe her, so geht jede Verbindung nur eine Stufe weiter: Die vierte neue Verbindung kommt noch
durch und setzt die Quelle auf die Blacklist, die fünfte nicht mehr. Eine Stufe gilt eine Minute,
die Blacklist 10 Minuten (die Anleitung hat 10 Tage, so lange sperrte sich aus, wer sich von
aussen ein paarmal vertippt); der Config Context übersteuert beides (`ssh_stage_time`,
`ssh_blacklist_time`, Sekunden, siehe [netbox-modeling.md](netbox-modeling.md)). Die Einträge legt
RouterOS selbst an (dynamisch, ohne Kommentar); der Provisioner fasst sie nicht an.

**Der Zugang des Provisioners:** Die Netze aus `api_networks` (`config.yaml`) stehen vor den
SSH-Stufen, so zählen seine eigenen Logins und Uploads nie. Fehlen sie, erreicht er ein Gerät
vom Internet her nur noch per SSH, und ein Apply über den Uplink sperrt seine API aus; der
Fallback holt das Gerät zurück, aber ohne Änderung. Die Netze schreibt `generate_for`
(`allow_provisioner`), nach den übrigen Schritten.

**Der Management-Proxy** (`/ip socks` auf dem Gerät von `management_proxy`) nimmt mit
`api_networks` nur Verbindungen aus diesen Netzen an, auch von innen: je Netz eine Regel `allow`
in `/ip/socks/access`, dahinter ein `deny` für jede andere Quelle (Kommentar
`netbox-provisioner: last rest`), nach den Regeln, die jemand von Hand gesetzt hat; die bleiben
stehen. RouterOS lässt eine Quelle, die keine Regel nennt, durch, und prüft die Regeln erst bei
der Verbindungsanfrage (CONNECT), nicht schon bei der Begrüssung; ein abgewiesener Client
bekommt „connection not allowed by ruleset“ (CHR 7.24.5, Test
`socks_access_lets_only_the_allowed_sources_in`). Ohne `api_networks` nimmt der Proxy wie die API
jede Quelle an, mit dem Passwort. Fehlt die Adresse des Provisioners in den Netzen, sperrt sich
schon die API des Proxys selbst aus, und der Fallback nimmt das Apply zurück.

**NAT** (nur IPv4): Ein Interface mit `nat` bekommt `srcnat action=masquerade out-interface=<Uplink>`.

## Freigaben

Ein NetBox-Service mit Tag `forward` öffnet seine Ports vom Internet her (`topology/forwards.rs`;
wie er in NetBox aussieht: [netbox-modeling.md](netbox-modeling.md#freigaben-vom-internet-services-mit-forward)):

- **IPv4**, auf jedem Router mit `nat` der Site, ohne einen dort auf jedem mit `nat` und
  `propagate_default_route`, den die Router der Site über OSPF erreichen: `dstnat action=dst-nat in-interface-list=uplink
  protocol=<protokoll> dst-port=<port> to-addresses=<adresse>`, Kommentar `dstnat <adresse>
  <protokoll>/<port>`. Der Port bleibt derselbe (kein `to-ports`, Z3). Herein kommt die
  Verbindung über `forward dstnat`, die Antwort als `established`. Die Antwort nimmt die
  Default-Route: Über einen zweiten Router mit `nat` (Ausweichweg) kommt eine Verbindung nur
  zustande, wenn die Default-Route gerade über ihn geht; ein Maskieren der weitergeleiteten
  Verbindungen, das den Rückweg erzwänge, ist bewusst nicht gebaut (der Dienst sähe die
  Adresse des Clients nicht mehr).
- **IPv6**, auf jedem Router mit Uplink: `forward accept in-interface-list=uplink
  dst-address=<adresse>/128 protocol=… dst-port=…`, vor `last forward drop`.

Die Einträge in `/ip/firewall/nat` sind wie die Filter-Regeln geordnet, die eigenen vor den
fremden: Eine von Hand gebaute Weiterleitung auf denselben Port bleibt stehen, greift aber nicht
mehr. Nicht gebaut: Hairpin-NAT (ein Client im Netz erreicht den Dienst über die äussere Adresse
nicht, nur über die innere) und ein `dst-address` am dstnat (ein Router, der weitere öffentliche
Adressen routet, leitet den Port auch für sie weiter).

**Geprüft** auf CHR 7.24.5 (`perimeter_firewall_keeps_the_internet_out_but_the_provisioner`,
`internet -- router -- client`): Das Apply geht über den SOCKS-Proxy von `internet` an die
Uplink-Adresse, also durch die Firewall, die es aufsetzt; eine neue Verbindung auf demselben Weg
kommt danach herein, und der Diff ist leer. Der Client erreicht das Internet über IPv4
(maskiert) und IPv6, das Internet erreicht ihn über IPv6 nicht; ein Fremder kommt nicht an die API
(IPv4 und IPv6) und nach vier SSH-Verbindungen auf die Blacklist, der Provisioner nie. Ein
Service mit `forward` an den Adressen des Clients öffnet seine WebFig (`tcp/80`): vom Internet
über die Uplink-Adresse (IPv4, weitergeleitet) und über seine eigene (IPv6); seine API bleibt zu.

## Interne Firewall

**Wo:** am Gateway eines Netzes, dessen Prefix das Tag `guest` oder `protected` trägt
(`topology/internal_firewall.rs`). Das Gateway ist das Interface eines RouterOS-Geräts mit einer
Adresse im Prefix; ein Netz sind die Prefixe seiner Adressen, IPv4 und IPv6. Es ist `guest` oder
`protected`, sobald eines davon das Tag trägt (die strengere Seite gewinnt), und bekommt die Regeln
für beide Familien. Das Tag gilt nicht für die Prefixe darunter. Die Regeln nehmen nur, was am
Gateway hereinkommt (`guest`, `in-interface`) oder hinausgeht (`protected`, `out-interface`); das
übrige Netz routet ohne Regel. Sie stehen wie die der Perimeter-Firewall vor den fremden, hinter
den eigenen der Perimeter-Firewall: Was ein Service mit `forward` vom Internet her öffnet, kommt
auch in ein geschütztes Netz.

**FastTrack:** Ein Gerät mit internen Regeln bekommt ganz vorne `forward fasttrack-connection
connection-state=established,related` (Kommentar `forward fasttrack`, IPv4 und IPv6): Was
aufgebaut ist, geht ab dem nächsten Paket an allen Regeln vorbei, die es ohnehin durchliessen.
Das gilt auch für von Hand gebaute Regeln, Mangle und Queues auf dem Gerät (2026-12-09
entschieden). RouterOS zeigt dazu eine dynamische Regel „special dummy rule to show fasttrack
counters“.

**Gäste-Netz** (`guest`), Kommentar `<kette> guest <interface> …`:

| Kette | Regel | Kommentar (nach `guest <interface>`) |
|---|---|---|
| `input` | `established,related` annehmen | `established` |
| `input` | nur IPv4: DHCP (UDP 67) annehmen | `dhcp` |
| `input` | DNS (UDP und TCP 53) annehmen | `dns udp`, `dns tcp` |
| `input` | ICMP annehmen (IPv6: ICMPv6, darin Router Solicitation und ND) | `icmp`, `icmpv6` |
| `input` | den Rest verwerfen: Gäste kommen nicht an das Management des Routers | `drop` |
| `forward` | `established,related` annehmen: Antworten auf Verbindungen von innen | `established` |
| `forward` | die Netze aus `guest_access` annehmen | `<netz>` |
| `forward` | die Ports der Services mit `guest` und DNS (UDP und TCP 53) zu den Servern aus `dns_servers` und den Routern mit Internet-Zugang des OSPF-Netzes (die Reserve) annehmen | `<adresse> <protokoll>/<port>` |
| `forward` | alles Interne verwerfen | `inside <netz>` |

Intern sind die Aggregates der NetBox und alle Prefixe, zusammengefasst, wo sie aneinander
grenzen (`Topology::inside`); was nicht darin liegt, ist das Internet und geht durch (RouterOS'
`accept` am Ende der Kette). Die DNS-Server aus `dns_servers` und die Reserve sind freigegeben, weil der Router
dann selbst keine Anfragen beantwortet ([netbox-modeling.md](netbox-modeling.md#config-context-dns_servers)).

**Geschütztes Netz** (`protected`), Kommentar `forward protected <interface> …`:

| Kette | Regel | Kommentar (nach `protected <interface>`) |
|---|---|---|
| `forward` | `established,related` annehmen: Antworten auf Verbindungen von innen | `established` |
| `forward` | aus den Netzen von `protected_access` annehmen | `<netz>` |
| `forward` | die Ports der Services mit `protected` an Adressen im Netz annehmen | `<adresse> <protokoll>/<port>` |
| `forward` | den Rest verwerfen | `drop` |

Ein Netz mit beiden Tags bekommt beide Sätze.

**Nie an einem `ospf`-Interface:** Dort wird ein Router erreicht, und die Regeln schnitten ihn
(und den Weg des Provisioners) ab. Ein solches Gateway bekommt keine Regeln, das Netz bleibt
offen, der Befund `InternalFirewallOnOspf` (Fehler) sagt es. Die übrigen Befunde:
`InternalFirewallTagsDiffer` (Warnung), wenn die Prefixe eines Netzes verschiedene Tags tragen,
und `InternalFirewallWithoutGateway` (Warnung), wenn kein RouterOS-Gerät eine Adresse im
markierten Prefix hat.

**Geprüft** auf CHR 7.24.6 (`guests_reach_the_internet_and_what_is_let_through_only`, ein
Router mit `outside`, `guest`, `protected` und `admin`): Der Gast erreicht das Internet (IPv4 und
IPv6), sein Gateway per Ping und die WebFig des Druckers (Service mit `guest`, IPv4 und IPv6),
nicht dessen API, nicht die API des Routers, nicht das Admin-Netz per Ping und nicht das
geschützte Netz; das Admin-Netz erreicht den Gast. Das geschützte Netz erreicht das Admin-Netz
(`protected_access` mit beiden Prefixen) und vom Internet her nur seine WebFig (Service mit
`protected`); es selbst erreicht das Internet. Der Firewall-Diff nach dem Apply ist leer.

**Im Lab** (2026-12-09, lab-hex, hEX RB750Gr3 auf 7.24.6, an `ether3` ein Kunden-Netz mit
lab-sxt-a als Client): Als Gast erreichte der SXT das Internet (IPv4 und IPv6, Ping und HTTP),
sein Gateway per Ping und DNS beim Server aus `dns_servers`, nicht aber die API und WebFig des
Routers, die Loopbacks und Netze des Labs und das Netz des Uplinks; lab-np2 erreichte ihn. Als
geschütztes Netz kam nur `protected_access` (das Transfernetz lab-np2–lab-hex) herein, ein
fremder Absender (Loopback, WLAN-Netz) nicht, IPv6 nicht (kein Prefix in der Freigabe); der
Service mit `protected` öffnete die WebFig des SXT auch dem WLAN-Netz, nicht seine API. Der SXT
erreichte Internet und Lab. Der Diff nach jedem Apply des Rollouts war leer.

**Leistung:** Regeln mit Verbindungszustand schalten auf dem Router Connection Tracking ein
(`/ip firewall connection tracking` bleibt auf `auto`); nur Gateways solcher Netze haben sie.
Der Kopf der Geräteseite nennt diese Netze („Interne Firewall“, `DeviceAccess.internalFirewall`,
`DeviceAccess::gateway_firewalls`): ohne die an einem Interface mit `ospf`, die keine Regeln
bekommen. Gemessen auf lab-hex (Bandwidth-Test TCP von lab-np2 zum Gast, je etwa 230 Mbit/s,
begrenzt durch die Endpunkte, nicht den hEX): ohne Regeln rund 19 % CPU, mit den Regeln des
Gäste-Netzes rund 48 %, mit einer FastTrack-Regel für `established,related` davor rund 20 %
(der Verkehr lief an den Regeln vorbei). Auf lab-np2 (CRS318-16P-2S+, Marvell 98DX226S mit
`l3-hw-offloading=no`: er routet über seine zwei ARM-Kerne mit 800 MHz), UDP in beide Richtungen
durch ihn hindurch, zusammen etwa 165 Mbit/s: ohne Regeln rund 19 %, mit Connection Tracking
rund 44 %, mit FastTrack rund 23 %. Einseitiger UDP-Verkehr wird nie `established` und läuft
nie über FastTrack.

## L3-Hardware-Offloading

Ein Switch mit Prestera-Chip (CRS3xx/4xx/5xx/8xx, CCR2116, CCR2216; `hw_facts::SwitchChip::routes`)
routet im Chip: Der Generator schaltet am Switch `l3-hw-offloading=yes` und unter
`/interface/ethernet/switch/l3hw-settings` `ipv6-hw=yes` ein (`device/ros/l3hw.rs`). Das nur an
einem Switch, dessen Chip ein Prestera ist (`type` `Marvell-98DX…`, `l3hw::routing_switches`);
jeder andere behält, was er hat. Ein CRS354-48G-4S+2Q+ hat neben dem `Marvell-98DX3257` einen
zweiten Switch, einen `Atheros-8227` nur mit dem Management-Port `ether49`, der L3HW ablehnt
(„L3HW Offloading not supported“, klr-sw-1: das Skript blieb dort stehen). Was der
Chip routet, läuft **am Firewall-Filter vorbei**: Auf lab-np2 (CRS318-16P-2S+, Marvell
98DX226S, 7.24.6) liess eine Drop-Regel jeden Ping durch und zählte kein Paket. Deshalb bekommt
jeder Switch-Port, dessen Verkehr eine Firewall sehen muss, `l3-hw-offloading=no`: die Ports
unter einem Uplink (`internet`, `nat`: Perimeter-Firewall und Maskieren) und unter dem Gateway
eines Netzes mit interner Firewall (bei einem VLAN-Interface jeder Port, der das VLAN trägt).
Was zu oder von einem solchen Port geroutet wird, geht über die CPU, die Regeln greifen (auf
lab-np2 geprüft: mit dem Port ohne Offloading wurde verworfen), alle anderen Routen bleiben im
Chip. Der Befund `RoutedByCpu` (Warnung) nennt diese Interfaces. Im Lab (2026-12-09) brachte
ein Gäste-Netz an lab-np2 `ether9` per Rollout `set [find name=e09] l3-hw-offloading=no`, die
übrigen Ports blieben im Chip, der Diff danach war leer; ohne das Netz kam `e09` zurück. Der
Port zur CPU (`switch1-cpu`) hat die Einstellung nicht.

Gemessen auf lab-np2, UDP in beide Richtungen zusammen etwa 165 Mbit/s durch ihn hindurch: mit
Offloading rund 1 % CPU (IPv6 mit `ipv6-hw` 0 %), ohne rund 19 %; ein Port über die CPU mit
Connection Tracking rund 63 %, mit FastTrack rund 34 %. Der 98DX226S übernimmt FastTrack-
Verbindungen nicht in den Chip (`hw-supports-fasttrack: no`), FastTrack läuft dort in Software.

Die Ports stehen im Skript vor dem Einschalten am Switch (`l3hw::switches_last`). Benennt ein
Apply einen Port um, der über die CPU gehen muss, setzt der Sortierer ihn erst nach der
Umbenennung (der Port heisst wie sein Interface, `MutationOrdering::finds`); ist das Offloading
am Switch dann noch aus, bleibt es in diesem Apply aus, damit der Chip den Port nie an der
Firewall vorbei routet, und das nächste Apply schaltet es ein. Ein CRS1xx/2xx routet nicht im
Chip; andere Chips, die MikroTik mit weniger Funktionen führt (88E6393X), sind nicht geprüft und
bleiben, wie sie sind.
