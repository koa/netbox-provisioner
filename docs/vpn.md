# VPNs

Die Seite „VPNs“ (`/vpn`, im Kopf jeder Seite neben „Zustand“) zeigt, was die Router an Tunneln
und BGP-Sitzungen haben, so wie sie es melden. Sie ist der erste Schritt von C22: erst sehen, was
heute läuft, dann in NetBox dokumentieren, dann WireGuard, GRE mit IPsec und BGP daraus erzeugen
(unten). Was
davon noch nicht gebaut ist, steht im [Konzept](concepts/vpn.md).

## Was gelesen wird

`Query.topology.vpnInventory(siteId)` liest jedes RouterOS-Gerät einer Site, ohne `siteId` jedes
Geräts jeder Site, alle zugleich (`device::vpn`). Die Tabellen dürfen bis 30 s alt sein
(`VPN_AGE`), so teilt ein zweiter Aufruf kurz danach die Antworten. Die Seite liest beim Öffnen
und mit „Neu lesen“; sie ändert nichts.

| Art | RouterOS | gezeigt |
|---|---|---|
| WireGuard | `/interface/wireguard`, `/interface/wireguard/peers` | Listen-Port; pro Peer, wohin er aufbaut (Name oder Adresse mit Port) oder dass er auf die Gegenseite wartet, wo die Gegenseite zuletzt war, der letzte Handshake, das Keepalive |
| GRE, GRE6, IPIP, EoIP | `/interface/gre`, `gre6`, `ipip`, `eoip` | lokale und entfernte Adresse, „mit IPsec“ bei `ipsec-secret` oder dem IPsec des Provisioners |
| OpenVPN-Client | `/interface/ovpn-client` | der Server mit Port |
| OpenVPN-Server | `/interface/ovpn-server` (die Bindungen eines Benutzers an ein Interface) | der Benutzer |
| IPsec | `/ip/ipsec/peer` (die eigenen, nicht die, die ein `ipsec-secret` anlegt, und nicht der Peer `netbox-tunnel-<ID>` eines GRE-Tunnels aus NetBox: der gehört zu dessen GRE6-Zeile, am gleichen Kommentar erkannt), `/ip/ipsec/policy` | lokale und entfernte Adresse |
| BGP | `/routing/bgp/session` | Gegenstelle mit AS, verbunden oder nicht, seit wann, wie viele Prefixe angenommen |

Der Zustand eines Tunnels: **läuft**, wenn das Interface `running` ist; bei WireGuard, wenn ein
Peer in den letzten 3 min einen Handshake hatte (`HANDSHAKE_UP`: WireGuard handshakt alle 2 min
neu, solange der Tunnel etwas trägt, mit `persistent-keepalive` immer); bei IPsec, wenn eine
Policy des Peers ihre Phase 2 hat (`ph2-state=established`), bei GRE mit `ipsec-secret` zudem
die Policy des Peers, den RouterOS nach dem Tunnel benennt, bei einem GRE-Tunnel aus NetBox die
seines Peers `netbox-tunnel-<ID>`. **aus**, wenn deaktiviert, sonst **unten**; die Peers eines
ausgeschalteten WireGuard-Interfaces sind mit ihm aus.

Eine Tabelle, die ein Gerät nicht hat (RouterOS 6, ein fehlendes Paket), zählt als leer. Ein
Gerät, das nicht antwortet, steht unter „Nicht gelesen“ mit dem Grund; eines ohne Tunnel und
Sitzung in einer Zeile unter „Ohne VPN und BGP“.

Die Tabellen sind in mikrotik-model reine Lese-Tabellen (`interface/Wireguard.txt`,
`interface/Tunnel.txt`, `ip/Ipsec.txt`, `/routing/bgp/session`; WireGuard, GRE6 und IPsec als
`…-seen` neben den Tabellen, die der Provisioner schreibt), jedes Feld ausser dem Namen
optional, geprüft an CHR 7.24.6 mit einem Tunnel jeder Art. Schlüssel, Passphrasen und
Passwörter sind dort `secret`; die Seite liest sie mit der Tabelle, gibt sie aber nie heraus.

## Daneben: was NetBox hat

Zu jedem Gerät liest die Seite NetBox' Tunnel, deren Termination an einem Interface des Geräts
liegt (`device::vpn::netbox_ends`, aus der Topologie: `tunnel_list` mit Terminations, ihrem
Interface über `termination_type` `dcim.interface` und `termination_id`, `outside_ip` und dem
Custom Field `endpoint`). Zugeordnet wird über den Namen: Der Tunnel auf dem Gerät heisst wie
das NetBox-Interface der Termination ([NetBox-Modellierung](netbox-modeling.md#vpn-tunnel)).
Die Spalte „NetBox“ nennt den Tunnel (verlinkt), seine Encapsulation, die Rolle dieses Endes
und das andere Ende (Gerät und Interface, oder bei nur einer Termination die Beschreibung des
Tunnels).

- **nicht in NetBox**: ein Tunnel auf dem Gerät ohne Termination an einem Interface seines
  Namens.
- **Art passt nicht**: die Encapsulation passt nicht zur Art (`wireguard` zu WireGuard, `gre` zu
  GRE, GRE6 und EoIP, `ip-ip` zu IPIP, `openvpn` zu OpenVPN, `ipsec-…` zu IPsec; `fits`).
- **fehlt auf dem Gerät**: eine Termination am Gerät, zu der es keinen Tunnel dieses Namens hat.
- **Für die Gegenstelle** (aufklappbar, `device::vpn::outside`): bei einem WireGuard-Tunnel mit
  nur einer Termination (Gegenstelle ausserhalb NetBox), nicht `planned` (erst dann gibt es
  dieses Ende und sein BGP), was ihr Betreiber eintragen muss, als
  `wg-quick`-Konfiguration ohne ihren privaten Schlüssel. Unter `[Interface]` ihre Adressen im
  Tunnel (die andere Adresse des `/31` oder `/30` und des `/127`) und der Port (`tunnel_id`);
  unter `[Peer]` der öffentliche Schlüssel dieses Endes, wo es erreichbar ist (`outside_ip` oder
  `endpoint`, IPv4 zuerst: ob die Gegenstelle IPv6 hat, weiss NetBox nicht), `AllowedIPs` mit
  den Tunnel-Adressen dieses Endes und den Prefixen, die es über BGP schickt, und ein Keepalive
  von 25 s, wo dieses Ende nicht selbst aufbaut (nicht `spoke`). Mit BGP-Gruppen daneben beide
  ASNs und die Nachbar-Adressen. Ohne `wireguard_secret` kein Schlüssel, also keine
  Konfiguration. Ihren öffentlichen Schlüssel trägt man an diesem Ende von Hand als Peer ein:
  Die Peers eines solchen Tunnels bleiben, wie sie sind.

## Termination und Aussenadresse

Was WireGuard und GRE gemeinsam haben (`device::ros::tunnel`):

- **Termination an einem eigenen Interface:** Die Termination nennt das Tunnel-Interface,
  in NetBox vom Typ `virtual`: nicht `lo`, keinen physischen Port, keine Bridge und keinen ihrer
  Ports. An einem solchen würde der Provisioner das Interface selbst zum Tunnel machen (`lo` zu
  einem GRE6-Interface `lo`, seine Adressen zu denen des Tunnels). Ein Gerät mit einer solchen
  Termination eines erzeugten Tunnels erzeugt deshalb nicht (`TUNNEL_AT_WRONG_INTERFACE`), und
  das Ende zählt nicht als Tunnel.
- **Interface eines Tunnels:** Seine MTU setzt der Tunnel (`/interface/wireguard`,
  `/interface/gre6`), nicht die Port-Einstellungen. Ist der Tunnel `planned`, wartet sein
  Interface: Der Provisioner erzeugt weder es noch seine Adressen, bis der Tunnel `active` ist
  (Lab, 2026-12-23: vorher scheiterte die Konfiguration an der MTU eines solchen Interfaces,
  `MTU_NOT_SUPPORTED`, auch an einem aktiven).
- **Aussenadresse:** die `outside_ip` der Termination, sonst der Endpunkt des Geräts (die
  Adresse an `lo` in einem Prefix mit dem Tag `tunnel-endpoint`), sonst die eine globale IPv6 an
  `lo` (eine ULA oder IPv4 dort zählt nicht, mehrere globale lassen die Wahl `outside_ip`).
- **Keine Schleife:** Läge die Aussenadresse in einem Prefix, das BGP durch denselben Tunnel
  trägt, lernte die Gegenseite den Weg dorthin über den Tunnel selbst: Seine eigenen Pakete
  gingen hinein, und er flatterte. Der Befund `TunnelEndpointCarried` meldet das; der Pool
  `tunnel-endpoint` liegt in keiner BGP-Gruppe ([NetBox-Modellierung](netbox-modeling.md#tags)).
- **Anlegen:** Die Helfer „Tunnel-Endpunkt“, „GRE-Tunnel“ und „Tunnel abräumen“ (GRE und WireGuard)
  ([Config-Helper](config-helper.md#gre-tunnel)), „WireGuard-Tunnel“ in der Tunnel-Sicht des
  Geräts ([dort](config-helper.md#wireguard-tunnel)); „Tunnel-Interface“ hängt eine Termination von
  `lo` oder einem Port an ein eigenes Interface ([dort](config-helper.md#tunnel-interface)).

## WireGuard aus NetBox

Einen Tunnel mit `encapsulation` `wireguard` erzeugt der Provisioner selbst
(`device::ros::wireguard`), nicht im Status `planned`; `disabled` macht das Interface aus. Wie er
in NetBox steht: [NetBox-Modellierung](netbox-modeling.md#vpn-tunnel).

- **Interface:** pro Ende `/interface/wireguard` mit dem Namen des NetBox-Interfaces, `listen-port`
  aus der `tunnel_id` (fehlt sie, erzeugt das Gerät nicht: `WIREGUARD_WITHOUT_PORT`), `mtu` aus
  NetBox oder 1420. Im L2-Aufbau ist es ein Interface für sich (`L2Setup::tunnels`), nie eine
  Bridge; Adressen und `ospf` wie an jedem anderen.
- **Peer:** die andere Termination mit ihrem öffentlichen Schlüssel, `allowed-address`
  `0.0.0.0/0,::/0` (ein Interface pro Paar, das Routing entscheidet), `endpoint-address` mit der
  `tunnel_id` als Port; am `spoke` ein `persistent-keepalive` von 25 s.
- **Über IPv6, wo möglich:** Haben beide Enden eine IPv6 als `outside_ip` (die Loopback-Adresse aus
  dem Pool: die Adressen am Anschluss sind dynamisch, nur das delegierte Prefix ist fest), läuft
  der Tunnel über IPv6 (`endpoint-address` die IPv6 der Gegenseite). Sonst über IPv4: die IPv4-`outside_ip` der
  Gegenseite, sonst ihr `endpoint` (DDNS-Name), und nur wenn sie nichts anderes hat, ihre IPv6;
  hat sie gar nichts davon, die globale IPv6 an ihrem `lo`. Ein Tunnel, der heute über IPv4 oder
  einen Namen läuft, bleibt also dabei; über IPv6 läuft er, wo beide Enden ihre IPv6 als
  `outside_ip` haben.
  Was der Tunnel trägt, hängt nicht davon ab: Er trägt IPv4 und IPv6, mit den Adressen, die
  NetBox am Tunnel-Interface hat (etwa ein `/31` und ein `/127`). Ohne Endpunkt meldet RouterOS `endpoint-port=0`, das setzt das
  Ziel so. Hat der Tunnel nur eine Termination (Gegenstelle ausserhalb NetBox, Z60), bleiben die
  Peers des Geräts an diesem Interface, wie sie sind.
- **Schlüssel:** der private eines Endes `HMAC-SHA256(wireguard_secret, "wireguard <Tunnel>
  <Interface>")` (die NetBox-IDs), geklemmt wie X25519 ihn nimmt; der öffentliche folgt daraus.
  Jedes Ende rechnet beide selbst aus, gespeichert wird keiner, NetBox hält keinen. Die
  Schlüssel sind `secret` (nur Admins sehen sie, im Log maskiert). Ohne `wireguard_secret`
  ([Deployment](deployment.md)) erzeugt ein Gerät mit einem solchen Tunnel nicht
  (`NO_WIREGUARD_SECRET`).
- **Was bleibt:** Die Einträge des Provisioners tragen den Kommentar `netbox-provisioner: tunnel
  <ID>` und gehen mit dem Tunnel, die Adressen auf einem solchen Interface mit ihm (sonst
  blieben sie auf einem entfernten `*N`, der zweite Diff wollte sie weg und der Batch ging
  zurück: so beim Aufräumen von C22 im Lab, 2026-12-12). Jedes andere WireGuard-Interface des Geräts bleibt mit seinen
  Peers und Adressen. Ein Interface von Hand mit dem Namen eines NetBox-Endes übernimmt der
  Provisioner (neue Schlüssel, der Peer der Gegenseite).
- **Firewall:** Auf einem Gerät mit Uplink (`internet`) lässt die Perimeter-Firewall die
  `tunnel_id` jedes Tunnels herein, UDP für IPv4 und IPv6 (`input wireguard <port>`,
  [Firewall](firewall.md#perimeter-firewall)), an jedem Ende, nicht nur dem, zu dem aufgebaut
  wird: WireGuard antwortet ohne den Schlüssel des Peers nicht, und beide Enden können einen
  Handshake beginnen. Ein `disabled` Tunnel bleibt zu.
- **Ohne WireGuard:** Ein Gerät ohne die Tabelle (RouterOS 6) hat nichts zu behalten oder zu
  entfernen.

## GRE mit IPsec aus NetBox

Einen Tunnel mit `encapsulation` `gre` erzeugt der Provisioner als GRE über IPv6
(`device::ros::ipsec`), nicht im Status `planned`; `disabled` macht das Interface aus. Er ist für
zwei Enden mit festen Adressen gedacht, die Hubs über ihr statisches IPv6
([Konzept](concepts/vpn.md#wireguard-oder-ipsec)). Wie er in NetBox steht:
[NetBox-Modellierung](netbox-modeling.md#rezept-gre-tunnel-mit-ipsec-zwischen-hubs).

- **Interface:** pro Ende `/interface/gre6` mit dem Namen des NetBox-Interfaces, von der eigenen
  Aussenadresse zu der der Gegenseite, `mtu` aus NetBox oder `auto`. Die Aussenadresse eines
  Endes ist die IPv6 seiner `outside_ip`, ohne sie die eine globale IPv6 (2000::/3) an `lo` des
  Geräts: die feste Loopback eines Hubs. Beide Enden brauchen eine und beide Terminations ein
  Gerät in NetBox (`GRE_WITHOUT_OUTSIDE_IP`); bei mehreren globalen IPv6 an `lo` sagt nur
  `outside_ip`, welche gemeint ist. Hat der Tunnel nur eine Termination (Gegenstelle ausserhalb
  NetBox, Z60), bleibt das GRE6-Interface des Geräts mit diesem Namen, wie es von Hand
  eingerichtet ist, samt seinem IPsec: Adresse und Schlüssel der Gegenstelle kennt NetBox nicht.
  Aus NetBox kommen dann nur `mtu` und `disabled`; fehlt das Interface oder heisst es anders,
  erzeugt das Gerät nicht (`GRE_OUTSIDE_WITHOUT_INTERFACE`). Im L2-Aufbau ist es ein Interface für sich wie ein WireGuard-Tunnel,
  Adressen, `ospf` und BGP wie dort.
- **IPsec aus dem IPsec-Profil des Tunnels:** pro Tunnel ein IKE-Profil, ein ESP-Proposal und ein
  Peer namens `netbox-tunnel-<ID>`, eine Identity mit Pre-Shared Key und eine Policy im
  Transport-Modus, die für GRE zwischen den beiden Adressen ESP verlangt (`level=require`). Ohne
  Profil läuft GRE unverschlüsselt.

  | NetBox | RouterOS |
  |---|---|
  | IKE-Proposals: Verschlüsselung, Authentisierung, Gruppe, SA-Lebensdauer | Profil: `enc-algorithm` (`aes-256-cbc` wird `aes-256`), `hash-algorithm` (`hmac-sha256` wird `sha256`), `dh-group` (19 wird `ecp256`), `lifetime` (die kürzeste, sonst 1d) |
  | IKE-Policy: `version`, `mode` | Peer: `exchange-mode` `ike2`, bei Version 1 `main` oder `aggressive` |
  | IPsec-Proposals: Verschlüsselung, Authentisierung, SA-Lebensdauer in Sekunden | Proposal: `enc-algorithms`, `auth-algorithms` (bei GCM leer), `lifetime` (die kürzeste, sonst 30m) |
  | IPsec-Policy: `pfs_group` | Proposal: `pfs-group` (leer: `none`) |
  | Profil: `mode` | nur `esp` |

  Was RouterOS nicht nehmen kann, erzeugt nicht (`IPSEC_UNSUPPORTED` mit dem Wert aus NetBox):
  - GCM für IKE: Das Profil kennt nur `aes-128`, `aes-192`, `aes-256`, `3des` und `des`.
  - `hmac-sha384` für ESP.
  - Eine Authentisierung neben GCM in ESP: RouterOS lehnt sie ab („AEAD already provides
    authentication“).
  - Mehrere IKE-Hashes.
  - Eine DH-Gruppe ausser 1, 2, 5, 14–21 und 31 (31, `x25519`, nur für IKE).
  - Zertifikate statt Pre-Shared Keys, und `ah`.

  Die SA-Lebensdauer in Daten (`sa_lifetime_data`) wertet der Provisioner nicht aus.
- **Schlüssel:** der Pre-Shared Key `HMAC-SHA256(wireguard_secret, "ipsec <Tunnel>")` in Base64,
  an beiden Enden derselbe, aus demselben Geheimnis wie die WireGuard-Schlüssel. Das Feld
  `preshared_key` der IKE-Policy in NetBox bleibt leer. Ohne `wireguard_secret` erzeugt ein Gerät
  mit einem solchen Tunnel nicht (`NO_IPSEC_SECRET`).
- **Was bleibt:** Die Einträge des Provisioners tragen den Kommentar `netbox-provisioner: tunnel
  <ID>` (das Profil, das keinen Kommentar hat, seinen Namen) und gehen mit dem Tunnel. Jedes
  andere GRE6-Interface und jeder andere IPsec-Eintrag bleibt: die von Hand, die
  Standard-Einträge (Profil und Proposal `default`, die Vorlage der Policies) und die dynamischen
  eines `ipsec-secret`. Lassen sich die Tabellen auf einem Gerät nicht lesen, erzeugt es nur
  dann nicht, wenn NetBox dort einen GRE-Tunnel hat (`IPSEC_UNREADABLE`).
- **Firewall:** Auf einem Gerät mit Uplink lässt die Perimeter-Firewall von der `outside_ip` der
  Gegenseite GRE herein, mit IPsec zudem IKE (UDP 500, 4500) und ESP (`input ike|esp|gre
  <Adresse>`, nur IPv6). Entschlüsselt kommt GRE von derselben Adresse; unverschlüsseltes GRE von
  dort verwirft die Policy.

## BGP aus NetBox

Ein Tunnel mit BGP-Gruppen (Custom Field `bgp_groups`, eine Auswahlliste) macht eine Sitzung
zwischen seinen Enden (`device::ros::bgp`), nicht im Status `planned`; `disabled` schaltet sie
aus. Wie es in NetBox steht: [NetBox-Modellierung](netbox-modeling.md#bgp).

- **ASN:** die NetBox-ASN der Site des Geräts (IPAM, `ASN`, an der Site), in der Instanz
  `netbox` mit der Primär-IPv4 als `router-id`; zwischen zwei Sites eBGP, innerhalb einer iBGP.
  Ohne ASN erzeugt das Gerät nicht (`BGP_WITHOUT_ASN`). Die Instanzen gibt es ab RouterOS 7.20
  (`NO_BGP_INSTANCES`). Lässt sich das BGP eines Geräts nicht lesen, etwa ein Eintrag von Hand
  mit einem Feld, das mikrotik-model nicht kennt, nennt `BGP_UNREADABLE` den Grund.
- **Sitzung:** pro Tunnel-Ende und Adressfamilie eine Verbindung, beide durch denselben Tunnel:
  über die IPv4 der beiden Tunnel-Interfaces im selben Netz eine mit dem Namen des Interfaces
  (`afi=ip`), über ihre IPv6 eine mit `-v6` dahinter (`afi=ipv6`, eigene Ketten
  `bgp-in-<Interface>-v6` …), jede mit den Prefixen ihrer Familie. Link-Local zählt nicht. Eine
  Familie am einen Ende ohne Adresse im selben Netz am anderen, oder ein Interface ganz ohne
  Adresse: `BGP_WITHOUT_ADDRESS`. Hat der Tunnel nur eine Termination (Gegenstelle ausserhalb
  NetBox), ist die Gegenseite die andere Adresse des `/31` (oder `/30`) und des `/127`, ihre ASN
  das Custom Field `bgp_remote_asn` der Termination.
- **Gruppen:** Ein Prefix ist in den Gruppen, die NetBox ihm oder einem Prefix darüber gibt. Was
  eine Sitzung trägt, sind die Prefixe der Gruppen ihres Tunnels; beide Enden filtern gleich
  (Ketten `bgp-in-<Interface>` und `bgp-out-<Interface>`, jede Regel mit `dst-len` bis 32, also
  mit allem darin):
  - **hinaus** die Prefixe der eigenen Site in einer Gruppe des Tunnels, an einem Hub (Custom
    Field `vpn_hub` am Gerät) jedes Prefix der Gruppen: Er gibt weiter, was er gelernt hat. Ein
    Gerät ohne `vpn_hub` gibt nichts weiter, es ist nie Weg zwischen zwei anderen. Nie ein
    Default.
  - **hinein** nie ein Prefix der eigenen Site, sonst was in den Gruppen ist; von einem Hub mit
    der Local Preference `100 + vpn_hub`, so nimmt jeder den stärkeren Hub, solange er antwortet.
- **Was hinausgeht,** ist, was der Router davon hat (`output.redistribute` connected, static,
  OSPF, BGP), kein Aggregat: Ein Prefix ohne Route bleibt unangekündigt. Gelerntes verteilt OSPF
  weiter (`ospf_redistribute`).
- **Was bleibt:** Nur die Instanz `netbox`, die Verbindungen mit dem Kommentar
  `netbox-provisioner: tunnel <ID>` und die Filterregeln mit `netbox-provisioner: …` gehören dem
  Provisioner. Jede andere Instanz, Verbindung und Regel bleibt, so läuft BGP von Hand daneben,
  bis es abgeschaltet wird. Eine Verbindung von Hand mit dem Namen eines Tunnel-Interfaces
  übernimmt er.
- **Zurück, wenn die Sitzung nicht wiederkommt:** Ein Batch (das automatische Rollout,
  „Gemeinsam anwenden“) liest vorher die verbundenen Sitzungen und nimmt die Fallbacks erst weg,
  wenn jede wieder verbunden ist, deren Verbindung bleibt; sonst lädt jedes Gerät seine
  Konfiguration von vorher ([Jobs](jobs.md)). Eine neue ASN geht so nur mit beiden Enden im
  Batch durch; zu einer Gegenstelle ausserhalb NetBox muss diese zuerst umgestellt sein. Ein
  Gerät allein wartet ebenso auf seine Sitzungen, bevor es den Fallback wegnimmt
  (`BgpAbwarten`, [Jobs](jobs.md)), und geht sonst zurück.
- **Wer aufbaut:** Die Rolle des WireGuard-Endes folgt aus `vpn_hub`: Das Ende mit dem kleineren
  Wert (keiner unter jedem) baut auf und hält mit dem Keepalive das NAT offen; nur bei gleichem
  Wert gilt NetBox' Rolle `spoke`.
- **Befunde** ([Config-Helper](config-helper.md#netbox-in-sich)): ein Ende, zu dem die Gegenstelle
  aufbaut, ohne `outside_ip` und ohne `endpoint` an seiner Termination (`TunnelEndUnreachable`,
  Fehler: der Tunnel kommt nicht zustande); NetBox' Rolle gegen `vpn_hub`
  (`HubRoleContradicts`, Warnung): `hub` an einem Gerät ohne `vpn_hub` oder mit dem kleineren
  Wert, `spoke` an dem mit dem grösseren. Der Provisioner folgt `vpn_hub`.

## Geprüft

- CHR 7.24.6: jede Art von Tunnel angelegt und gelesen; zwei CHRs mit WireGuard und eBGP
  darüber.
- **Ein Name als Endpunkt folgt der Adresse:** Ein Peer mit `endpoint-address=hub.test` (ein
  statischer DNS-Eintrag) fand den Hub etwa 20 s nachdem der Eintrag auf eine neue Adresse zeigte
  und die alte weg war, wieder mit Handshake und Ping. Der Hub hatte weder Endpunkt noch
  Keepalive, er kann den Spoke also nicht selbst erreicht haben. Ein Skript, das den Peer
  nachführt (wie heute für GRE und IPsec), braucht WireGuard nicht.
- Lab (2026-12-10): alle sieben Geräte gelesen, lab-crs125 ohne Fehler, ein WireGuard-Tunnel mit
  eBGP zwischen lab-hex und lab-crs226 auf beiden Seiten mit Handshake und verbundener Sitzung.
- **Erzeugt** (CHR-Test `a_wireguard_tunnel_from_netbox_comes_up`, CHR 7.24.6): zwei Router, der
  Hub über seine Adresse am Kabel erreicht, jeder mit seiner eigenen Konfiguration; der Tunnel
  kommt mit Handshake hoch, die Adresse der Gegenseite antwortet, der zweite Diff ist leer. Lab
  (2026-12-10): der von Hand angelegte `wg-test` zwischen lab-hex (Hub, `outside_ip` seine
  Primär-IPv4) und lab-crs226 (Spoke) übernommen, im automatischen Rollout als Skript angewendet,
  danach ein Handshake mit den neuen Schlüsseln, Ping und die BGP-Sitzung darüber verbunden.
- **BGP erzeugt** (CHR-Test `bgp_from_netbox_carries_the_groups_prefixes`, CHR 7.24.6): Hub und
  Spoke an zwei Sites mit eigener ASN, ein WireGuard-Tunnel mit der Gruppe `intern`; jeder lernt
  das Loopback des anderen über BGP, ein Netz des Spokes ohne Gruppe bleibt zu Hause, der zweite
  Diff ist leer (RouterOS meldet an der Verbindung `as` und `vrf` der Instanz mit, die Regeln
  so, wie sie geschrieben sind). Seit 2026-12-11 mit IPv4 und IPv6 am Kabel und im Tunnel, beide
  Enden mit ihrer IPv6 als `outside_ip`: Der Tunnel läuft über IPv6, beide Sitzungen kommen
  hoch, jeder lernt Loopback und IPv6-Adresse des anderen, Ping über beide Familien. Lab
  (2026-12-11): `wg-test` mit `fd97::/127` innen und den IPv6-Loopbacks von lab-hex und
  lab-crs226 als `outside_ip`, gemeinsam angewendet: Der Peer baut zur IPv6 der Gegenseite auf,
  Handshake, `wg-test` und `wg-test-v6` verbunden, jedes Ende lernt die Test-Adressen des
  anderen in beiden Familien, Ping hin und zurück, der zweite Diff leer. Lab (2026-12-11): lab-hex (Site „Lab“, 65501, `vpn_hub` 10)
  und lab-crs226 (Site „Lab Aussen“, 65502) über `wg-test` mit der Gruppe `lab-test`, gemeinsam
  angewendet: Sitzung verbunden, jedes Ende mit der Test-Adresse des anderen über BGP. Danach
  die ASN von „Lab Aussen“ auf 65503 und nur lab-crs226 angewendet: Das Skript lief durch, die
  Sitzung kam nicht wieder (`bgp_missing`), der Fallback lud die Konfiguration von vorher.
  Ebenso allein (2026-12-12): ASN in NetBox geändert, das automatische Rollout aus, nur
  lab-crs226 angewendet (`applyCfg`); das Apply wartete auf die Sitzungen, liess den Fallback
  mit `BgpMissing` stehen, er löste 96 s nach dem Start aus, lab-crs226 kam mit der ASN von
  vorher und beiden Sitzungen zurück. Mit dem Rollout an brachte es lab-hex nach, die
  Sitzungen kamen wieder, und das Apply nahm den Fallback erst dann weg.
- **GRE mit IPsec erzeugt** (CHR-Test `bgp_over_gre_with_ipsec_carries_the_groups_prefixes`, CHR
  7.24.6, 2026-12-22): derselbe Aufbau mit einem Tunnel `gre` und dem Profil des Konzepts (IKEv2
  mit AES-256-CBC, SHA-256 und ECP256, ESP mit AES-256-GCM und PFS-Gruppe 19) zwischen den
  IPv6-Adressen am Kabel. Beide Policies haben ihre Phase 2, beide Sitzungen kommen hoch, jeder
  lernt die Adressen des anderen, der zweite Diff ist leer. Vorher von Hand auf zwei CHRs: dieselben
  Einträge, `installed-sa` mit AES-GCM, Ping durch den Tunnel. Lab-NetBox 4.7.3 (2026-12-22):
  Ein Tunnel `gre` mit IPsec-Profil wird angenommen, auch ohne `preshared_key` in der IKE-Policy.
  Nicht geprüft: auf echten Hubs, und welche Proposals CCR2004 und RB5009 in Hardware rechnen
  (`installed-sa` zeigt das mit dem Flag `H`, „hw-aead“).
