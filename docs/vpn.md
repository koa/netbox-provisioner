# VPNs

Die Seite „VPNs“ (`/vpn`, im Kopf jeder Seite neben „Zustand“) zeigt, was die Router an Tunneln
und BGP-Sitzungen haben, so wie sie es melden. Sie ist der erste Schritt von C22: erst sehen, was
heute läuft, dann in NetBox dokumentieren, dann WireGuard erzeugen. Was davon noch nicht gebaut
ist, steht im [Konzept](concepts/vpn.md).

## Was gelesen wird

`Query.topology.vpnInventory(siteId)` liest jedes RouterOS-Gerät einer Site, ohne `siteId` jedes
Geräts jeder Site, alle zugleich (`device::vpn`). Die Tabellen dürfen bis 30 s alt sein
(`VPN_AGE`), so teilt ein zweiter Aufruf kurz danach die Antworten. Die Seite liest beim Öffnen
und mit „Neu lesen“; sie ändert nichts.

| Art | RouterOS | gezeigt |
|---|---|---|
| WireGuard | `/interface/wireguard`, `/interface/wireguard/peers` | Listen-Port; pro Peer, wohin er aufbaut (Name oder Adresse mit Port) oder dass er auf die Gegenseite wartet, wo die Gegenseite zuletzt war, der letzte Handshake, das Keepalive |
| GRE, GRE6, IPIP, EoIP | `/interface/gre`, `gre6`, `ipip`, `eoip` | lokale und entfernte Adresse, „mit IPsec“ bei `ipsec-secret` |
| OpenVPN-Client | `/interface/ovpn-client` | der Server mit Port |
| OpenVPN-Server | `/interface/ovpn-server` (die Bindungen eines Benutzers an ein Interface) | der Benutzer |
| IPsec | `/ip/ipsec/peer` (die eigenen, nicht die, die ein `ipsec-secret` anlegt), `/ip/ipsec/policy` | lokale und entfernte Adresse |
| BGP | `/routing/bgp/session` | Gegenstelle mit AS, verbunden oder nicht, seit wann, wie viele Prefixe angenommen |

Der Zustand eines Tunnels: **läuft**, wenn das Interface `running` ist; bei WireGuard, wenn ein
Peer in den letzten 3 min einen Handshake hatte (`HANDSHAKE_UP`: WireGuard handshakt alle 2 min
neu, solange der Tunnel etwas trägt, mit `persistent-keepalive` immer); bei IPsec, wenn eine
Policy des Peers ihre Phase 2 hat (`ph2-state=established`), bei GRE mit `ipsec-secret` zudem
die Policy des Peers, den RouterOS nach dem Tunnel benennt. **aus**, wenn deaktiviert, sonst
**unten**.

Eine Tabelle, die ein Gerät nicht hat (RouterOS 6, ein fehlendes Paket), zählt als leer. Ein
Gerät, das nicht antwortet, steht unter „Nicht gelesen“ mit dem Grund; eines ohne Tunnel und
Sitzung in einer Zeile unter „Ohne VPN und BGP“.

Die Tabellen sind in mikrotik-model reine Lese-Tabellen (`interface/Wireguard.txt`,
`interface/Tunnel.txt`, `ip/Ipsec.txt`, `/routing/bgp/session`), jedes Feld ausser dem Namen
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
