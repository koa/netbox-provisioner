# Aufgaben

Alle offenen Aufgaben über die drei Repositories (netbox-provisioner, mikrotik-model,
mikrotik-api), gesammelt aus [pending.md](pending.md), den [Konzepten](concepts/) und der
Durchsichten des Codes vom 2026-10-19 und 2026-11-06. Die Nummern bleiben, auch wenn umsortiert wird; eine
erledigte Aufgabe wandert mit Datum und Commit nach [done.md](done.md), ein erledigter Teil
ebenso, der Rest bleibt hier.

Aufwand grob: **S** Stunden, **M** ein bis zwei Tage, **L** mehr.
Status: **offen**, **in Arbeit**.
Spalte **Lab**: was im Lab zusätzlich nötig ist, bevor die Aufgabe live geprüft werden kann
(Stand 2026-11-28); „–“: nichts. Das Lab heute: lab-np2 (CRS318, Management-Proxy mit dem Uplink,
rollt von Hand aus; seit 2026-12-05 ohne OSPF zur Produktion, die das Lab statisch routet), lab-wap (wAP ac), lab-hex, lab-crs125, lab-crs226, die Funkstrecke
lab-sxt-a/b (an lab-hex ether3 und lab-np2 ether13), lab-ap1 (SXT G-5HPacD an lab-np2 ether9, von dort gespeist, `preboot-etherboot=30s` für Netinstall-Tests, seit 2026-12-20). Ein Netzteil reicht nicht für alle
PoE-Geräte zugleich: neue PoE-Geräte brauchen eigene Speisung. In done.md hat die Spalte keinen Platz.

## Entscheidungen

Fragen aus den Konzepten und der Durchsicht, mit der Antwort und den Aufgaben, die davon
abhängen. Eine neue Frage kommt mit Status **offen** dazu; entschieden, wird sie mit Datum
markiert und ins Konzept übernommen (dort unter „Entschieden“); sind alle Aufgaben einer
Entscheidung erledigt, wandert sie nach [done.md](done.md#entscheidungen).

| # | Frage | Entscheidung | betrifft |
|---|---|---|---|
| Z39 | Reiner L2-Switch (C18): Wie wird er in NetBox modelliert, und welche VLANs trägt sein Trunk? | Custom Field `l3_uplink` am Port des alten Switches zum L3-Switch, dessen L3-Funktionen dort umgesetzt werden; VLAN-IDs automatisch aus einem auf beiden Switches unbenutzten Bereich (2026-11-07) | C18 |
| Z41 | Zertifikat eines OpenVPN-Servers (E26, nur wo OpenVPN nach C22 bleibt): Woher weiss der Provisioner, dass ein Gerät einen OpenVPN-Server hat (ein Service in NetBox, ein Custom Field am Gerät)? Stellt `www_ca` auch dieses Zertifikat aus, oder eine eigene CA für OpenVPN (die Clients sollten nur ihr trauen)? | **offen** | E26 |
| Z59 | VPNs in NetBox (C22): das eigene VPN-Modell oder etwas anderes? | das eigene VPN-Modell, ein Tunnel pro Paar von Enden, Terminations an virtuellen Interfaces, Custom Field `endpoint` (DDNS-Name) an der Termination; IPv6/IPsec/GRE zwischen den Hubs (`gre` mit IPsec-Profil), IPv4/WireGuard vom Spoke zum Hub (2026-11-25) | C22 |
| Z60 | Gegenstelle in einem Netz ausserhalb NetBox (C22): ein Gerät dafür in NetBox (eigene Site „extern“, nur Tunnel-Interface und äussere IP), oder der Tunnel mit einer Termination und die Gegenstelle in der Beschreibung? | der Tunnel mit einer Termination, die Gegenstelle in der Beschreibung (2026-12-10) | C22 |
| Z61 | BGP mit den VPNs in NetBox (C22)? Am 2026-10-02 entschieden: bleibt von Hand, ohne NetBox-Modell; mit den VPNs neu zu entscheiden | aus NetBox, ohne Plugin abgeleitet wie `ospf`: die NetBox-eigene ASN an der Site, ein Tag `bgp` am Tunnel-Interface macht eine Sitzung zwischen den Enden, Ankündigen und Annehmen aus den Prefixen der Sites, die ASN einer Gegenstelle ausserhalb NetBox in einem Custom Field (2026-12-10) | C22 |
| Z62 | Erzeugt der Provisioner die WireGuard-Tunnel aus NetBox (Schlüssel abgeleitet wie `ospf_auth`) oder dokumentiert NetBox sie nur und der Provisioner vergleicht? | erzeugen, die Schlüssel abgeleitet wie `ospf_auth`, NetBox hält keinen (2026-12-10) | C22 |
| Z63 | Hubs der VPNs (C22)? | die beiden Standorte mit statischem IPv6-/48 und 10 Gbit/s (CCR2004, RB5009), untereinander über IPv6 mit IPsec/GRE; die übrigen fünf (RB1100AHx4, RB760iGS, drei Chateau an LTE hinter CGNAT) über IPv4 mit WireGuard zu beiden (2026-11-25) | C22 |
| Z65 | Wird der Provisioner selbst Syslog-Server, etwa für eine Historie der OSPF-Meldungen („Funkbrücke 3-mal in der letzten Stunde weggefallen“)? Syslog über UDP geht verloren, wenn die Strecke ausfällt; den Zustand liest der Provisioner ohnehin ab ([Überwachung](concepts/monitoring.md#historie-über-syslog)) | **offen** | C8 |
| Z66 | Web Push braucht Internet vom Provisioner aus: Wo läuft er im Verhältnis zum Uplink der Anwohner, und was passiert, wenn der Uplink selbst ausfällt (kein Push möglich)? | **offen** | C23 |
| Z67 | Wer pflegt die Alert-Regeln, aus denen der Alertmanager Unterbrüche meldet: Prometheus von Hand, oder bringt das Helm-Chart eine `PrometheusRule` mit (`mikrotik_link_up`, Gerät ohne Antwort, Uplink ohne Default-Route)? | **offen** | C23 |
| Z68 | Provider der Wartungen in `netbox-notices` (Pflichtfeld, auch intern): ein fester Provider für das eigene Netz, und wer installiert das Plugin in der produktiven NetBox (wie E39 von Hand)? | **offen** | C23 |

## A. Sicherheit

| # | Aufgabe | Aufwand | Lab | Status |
|---|---|---|---|---|

## B. Bereinigungen

| # | Aufgabe | Aufwand | Lab | Status |
|---|---|---|---|---|

## C. Konzepte zum Umsetzen

| # | Aufgabe | Konzept | Aufwand | Lab | Status |
|---|---|---|---|---|---|
| C18 | Reiner L2-Switch als „Extender“: Ein alter Switch ohne L3-Offload oder mit anderen Problemen (CRS2xx, CRS354) hängt an einem modernen Switch oder Router, der seine L3-Funktionen über einen Trunk übernimmt: Port oder Bridge, mit IP oder VLAN (Z39) | [Reiner L2-Switch](concepts/l2-extender.md) | M–L | ein Client an einem Port von lab-crs226 oder lab-crs125 (beide hängen an lab-np2, dem L3-Switch) | offen |
| C22 | VPNs: OpenVPN- und IPsec-Verbindungen zwischen den Netzen (Routing über BGP), auch zu einem Netz ausserhalb NetBox, lesend erfassen, in NetBox dokumentieren und wo möglich auf WireGuard umstellen; sieben Standorte: alle IPv4 dynamisch, drei davon Mobilfunk hinter CGNAT, zwei mit statischem IPv6-/48 (Z59–Z63). Was die Geräte melden und was NetBox davon hat, zeigt die Seite „VPNs“, WireGuard, GRE mit IPsec und BGP erzeugt der Provisioner aus NetBox (in done.md); offen: der Umzug von router-faesigrund-keller (Betrieb) | [VPNs](concepts/vpn.md) | L | ein Lab-Router mit eigenem Internet ausserhalb des Lab-Uplinks (etwa LTE hinter CGNAT) und ein von dort erreichbarer Hub; Exporte der heutigen VPN-Konfigurationen ohne Schlüssel, falls nicht schon da | in Arbeit |
| C23 | Meldungen über Wartungen und Unterbrüche: Wartungen aus NetBox (`netbox-notices`, REST) lesen, Auswirkung auf Anwohner rechnen (Weg nach draussen, Besitz), Alertmanager-Webhook für aktuelle Unterbrüche mit Abgleich gegen Wartungen, Anzeige in der Anwohner-Ansicht und Web Push mit wählbarem Umfang (eigene / ganzes Netz); ohne öffentliche Seite (Z66–Z68) | [Meldungen](concepts/notifications.md) | L | `netbox-notices` im Lab (`local/netbox/install-plugins.sh`, erledigt 2026-12-19); für den Alertmanager eine Prometheus-Regel auf `mikrotik_link_up` | offen |
| C26 | Etiketten für Geräte drucken: Brady-Drucker über Bluetooth aus dem Frontend (`brady-web-sdk` wie im cable-editor), Layout live aus dem eingelegten Band, Knopf „Etikett drucken“ im Gerätekopf und in der Geräteliste, nur für Admins; Kabel, Ports und Dosen später als Option | [Etikettendruck](concepts/etikettendruck.md) | M | ein Brady-Drucker (M211 oder M511) und ein Chromium-Browser mit Bluetooth, in der Sandbox nicht prüfbar. Gebaut (2026-12-28): Statusleiste, Dialog mit Vorschau, „Etikett drucken“ im Kopf der Geräteseite mit den Texten Name, Name und Ort, Name und Adresse. Offen: `npm install` im `frontend/node` für `package-lock.json` und danach der `npmDeps`-Hash in `flake.nix` (aus der Sandbox ist die npm-Registry nicht erreichbar), die Abnahme mit dem M211, der Knopf in der Geräteliste einer Site | in Arbeit |

## D. In Arbeit, Rest offen

| # | Aufgabe | Konzept | Aufwand | Lab | Status |
|---|---|---|---|---|---|
| C24 | Netinstall über den Nachbarn, Rest: Läufe in der Zielumgebung gingen durch, auch ein hAP lite (smips) nach der Korrektur (2026-12-21); der Offline-Vorrat in der Zielumgebung (Claim, erste Füllung von MikroTik), weitere Architekturen (arm, arm64, mmips); ob der Vorrat steht, sagt das Log des Pods („Netinstall store …“) | [Netinstall](netinstall.md#offen) | S–M | lab-ap1 an lab-np2 `ether9` (`preboot-etherboot=30s`), ein Provisioner, der UDP vom Lab empfängt (Cluster oder ein Host wie dt01), nicht aus der Sandbox | teilweise geprüft |
| C25 | Board-Profile in NetBox: Ports, Radios, Switch-Chips, PoE-Gruppen und Funkpaket eines Boards als Custom Fields am Device Type statt in `hw_facts.rs`, damit ein neues Board ohne Build hinzukommt; Fähigkeiten als Mehrfachauswahl (nur hinzufügen, unbekannt ignorieren, Standard „nicht vorhanden“), die Namen, die RouterOS meldet, statt `BOARD_ALIASES`, und ein Helper „Board erfassen“, der das Profil aus einem laufenden Gerät liest und mit Bestätigung nach NetBox schreibt. Zuerst NetBox, dann der eingebaute Stand | [Board-Profile](concepts/board-profiles.md) | L | ein NetBox mit den Feldern (Lab 4.7.3); ein Gerät, dessen Board `hw_facts.rs` nicht kennt | Gebaut (2026-12-21/22): Profil mit Ports, Chips, Funkpaket, Radios, PoE-Gruppen; die Befunde; „Board erfassen“ mit Formular; der Export der Tabelle als Befehl (noch nicht gegen NetBox gelaufen). Auch `routerboard_models`, die Chip-Fähigkeiten (`features`) und der Abgleich mit den Interface Templates (2026-12-22), der Export im Lab gegen NetBox und das Erfassen an echter Hardware (hex, crs125, crs226, np2, wap, SXT) geprüft. Offen: den Export in der Produktion laufen lassen, danach `hw_facts.rs` auf das verkleinern, was NetBox nicht tragen kann (Tabelle, `BOARD_ALIASES`) |

## E. Erweiterungen umgesetzter Teile

| # | Aufgabe | Doku | Aufwand | Lab | Status |
|---|---|---|---|---|---|
| E52 | WebFig sendet nach dem Tausch des Zertifikats das alte (RouterOS 7.24.8, arm64, zweimal im Betrieb, nicht nachgestellt; Neustart behebt es): Beobachtungen, Versuche und was beim nächsten Mal zu sichern ist stehen unter [Bekannte Probleme](known-issues.md#webfig-sendet-nach-dem-tausch-des-zertifikats-das-alte-aufgabe-e52). Zu tun, sobald es sich weiterverfolgen lässt: arm64-CHR im Harness, andere Reihenfolge beim Tausch, SAN auf wenige Adressen beschränken. Erkannt und gemeldet wird es seit 2026-12-28 (`WwwCertificateStale`). | [Bekannte Probleme](known-issues.md) | M | arm64-CHR oder ein Gerät zum Nachstellen | offen |
| E42 | Lab-Fälle für „Richtfunk“ und „Neues Gerät“ (`backend/tests/lab_helpers.rs`, E9): Beide brauchen freie Hardware im Lab. „Richtfunk abräumen“ auf der einzigen Strecke (lab-sxt-a/b) nimmt den SXT OSPF und die Adresse der Strecke; danach erreicht sie niemand mehr, Rückgängig und neu Anlegen gehen nicht, und der PoE-Ping von lab-np2 ether13 auf lab-sxt-b schlüge an (Vorschau 2026-11-27, nicht geschrieben). Mit einem freien SXT-Paar an zwei Routern: „Richtfunk“ legt die Strecke an, „Richtfunk abräumen“ nimmt sie heraus, die Geräte bleiben über ihr Kabel erreichbar; „Neues Gerät“ mit einem unbenutzten Gerät an einem freien Port | [Config-Helper](config-helper.md#technik) | S | ein freies Paar Funkbrücken an zwei Routern; ein unbenutztes RouterOS-Gerät an einem freien Port | offen |
| E15 | Port angeschlossener Geräte ohne RouterOS erkennen: Für ein Gerät mit dokumentierter IPv4 oder IPv6 über ARP, IPv6-Nachbarn und die Host-Tabelle der Bridge finden, an welchem Port des Routers oder Switches es hängt, und in der Live-Prüfung der Interfaces ein fehlendes oder anders gelegtes Kabel melden, mit einem Helfer, der es in NetBox anlegt (Plan, Vorschau, Rückgängig). Zuordnung über die IP, nie über MACs aus NetBox; mehrere MACs an einem Port (Switch ohne RouterOS dahinter) machen ihn mehrdeutig | [Config-Helper](config-helper.md#netbox-gegen-gerät) | M–L | ein Gerät ohne RouterOS mit fester IP oder statischem Lease an einem Lab-Router (Laptop, Raspberry Pi, Drucker), ein Switch ohne RouterOS mit zwei Geräten; einmal ein Kabel umstecken | offen |
| E26 | Zertifikat für einen OpenVPN-Server: das Zertifikat aus einer CA ausstellen, hochladen und belassen wie das von WebFig (`www_certificate`), wo NetBox einen OpenVPN-Server nennt (Z41). Dass Apply eine OpenVPN-CA entfernte, ist behoben (in done.md). Nur wo OpenVPN nach C22 bleibt | [Deployment](deployment.md) | M | ein OpenVPN-Server mit einem Client, erst nach C22 und Z41 | offen |
| E30 | Wartefenster nach einem Apply, das einen OSPF-Link umnummeriert: Das Fenster nach dem Skript (`apply_fallback_seconds`, 90 s) reicht nicht, wenn sich die Adresse oder das Template eines `ospf`-Ports ändert. Im Lab (lab-np2 – lab-wap, 2026-11-20, ein Anwohner hängte lab-wap ab und wieder an) war lab-wap danach 53–54 s nicht erreichbar, IPv4 kam später als IPv6; beim zweiten Versuch hatte lab-wap bei der letzten Prüfung vor dem Rückfall IPv6, aber kein IPv4, und beide gingen zurück; mit 240 s lief derselbe Batch durch. Ein dritter (Anschluss übernommen, neue /31 und neue OSPF-Schlüssel) lief in 67 s durch: Es trifft nicht jedes Mal. Ob die neue Adresse oder der neue Kommentar am Template das OSPF-Interface neu startet (Wartezeit bis zur DR-Wahl im Broadcast-Netz), ist ungeprüft. Plan: auf einer CHR klären, was neu startet; dann wie `radio_wait` ein längeres Fenster für einen Plan, der das tut, oder den Neustart vermeiden | [Apply](config-helper.md) | M | – | offen |
| E33 | Geräte in der Vorschau eines Anwohners genau: `ResidentPlan.devices` nähert an (Geräte der Schritte, APs einer WLAN-Gruppe, die Geräte eines VLANs mit VXLAN, wenn ein Port-Gerät es betritt oder verlässt). Ein Switch ohne RouterOS hinter einer Dose ist kein VTEP, nennt so aber alle Geräte des VLANs; geändert hat sich im Lab nur lab-np2 (die Bridge-VLAN zum Switch, 2026-11-21), ein VLAN ohne VXLAN nennt so niemanden auf dem Weg. Plan: die Konfiguration, die der Generator aus NetBox vor und nach dem Plan für die RouterOS-Geräte der betroffenen VLANs erzeugt, vergleichen (ohne Lesen am Gerät) und nur die mit Unterschied nennen | [Self-Service](self-service.md) | M | – | offen |
| E38 | Anwohner-UI mit dem Entwurf vergleichen (`docs/concepts/self-service-ui.dc.html`): Der Vergleich durch den Benutzer steht aus; was er findet, wird zu eigenen Aufgaben | [Self-Service](concepts/self-service.md#anwohner-ui) | S | – | offen |
| E39 | Leserechte in der produktiven NetBox (C7): Anwohner sehen nur die WLANs auf ihren VLANs, samt PSK; von Hand einrichten wie `local/netbox/seed-residents.py` im Lab | [Self-Service](concepts/self-service.md#leserechte-in-netbox) | S | – (produktive NetBox) | offen (Admin, kein Code) |
| E40 | Radios von `/interface/wifi` in `mikrotik_wireless_radio_*` wie heute die von `/interface/wireless` und `/caps-man`; kein Lab-Gerät sendet unter `/interface/wifi`, also erst mit Hardware prüfbar | [Gerätemetriken](device-metrics.md) | S | ein AP unter `/interface/wifi` (wifi-qcom: hAP ax², cAP ax, wAP ax) mit einem Client | offen |
| E41 | 60-GHz-Strecken in `/metrics`: `/interface/w60g/monitor` pro Radio (welche Felder er meldet, ist ungeprüft); kein w60g-Gerät im Lab, also erst mit Hardware prüfbar | [Gerätemetriken](device-metrics.md) | M | eine 60-GHz-Strecke (Wireless Wire, Cube 60) | offen |
