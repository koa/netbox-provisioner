# Konzept: Aufbau der Oberfläche nach Objekten und Views

Stand: festgelegt (2026-12-30), aus der Bestandsaufnahme im Lab, den Richtlinien des Besitzers und
der Durchsicht des Prototyps; die Umsetzung ist unter „Umsetzung“ geplant.
Aufgabe C28 in [todo.md](../todo.md). Ersetzt, wenn umgesetzt, den Aufbau in [ui.md](../ui.md).
Vor diesem Umbau wird nichts Neues an die alte Struktur gebaut, auch nicht die Seiten aus
[Konten und Notzugang](device-accounts.md).

Ein klickbarer Prototyp mit PatternFly 6 (Design-Canvas „Provisioner-Oberfläche“,
https://claude.ai/artifact/6JWnHRx1tLSGroB1Vi6w11, 2026-12-30) zeigt alle Objekte und Views mit
den Daten des Labs, Desktop und Telefon; die dunkle Leiste oben zeigt den Pfad mit dem Entwurf
in der Query. Eine Kopie liegt in [ui-prototype.dc.html](ui-prototype.dc.html) (eine Design
Component wie [self-service-ui.dc.html](self-service-ui.dc.html); dargestellt mit der Runtime
der Design-Canvas und PatternFly 6.7.0, die nicht im Repository liegen). Gebaut wird mit den Bausteinen von PatternFly und patternfly-yew; eigene
Gestaltung nur, wo PatternFly nichts hat (die Frontansicht der Ports).

## Grundsätze

1. **Zwei Dimensionen.** Die Oberfläche zeigt das Netz und lässt es ändern (Struktur), und mit ihr
   erledigt man Aufgaben. Die **Struktur folgt den realen Objekten**, nicht den Aufgaben: keine
   Assistenten. Eine Aufgabe ist der Prüfstein, ob eine View zweckmässig ist, nicht der Bauplan.
2. **Objekt und View.** Navigiert wird nach Objekt und View. Ein darstellbares Objekt hat
   mindestens eine View, oft mehrere.
3. **Eine View, ein Thema.** Jede View sagt in einem Satz, wozu sie da ist und was sie zeigt. Sie
   hat wenig Elemente, damit man kaum scrollt; eine grosse View wird in mehrere Views geteilt,
   solange die Aktionen darunter nicht leiden.
4. **Der Zusammenhang bleibt sichtbar.** Jedes Objekt, das irgendwo genannt wird, ist ein Link zu
   ihm, mit dem Symbol seines Typs. Jede View sagt, woher ihre Daten kommen (NetBox, Gerät, OSPF)
   und wie alt sie sind.
5. **Pfad = Objekt.** `/<objekttyp>/<id>/<view>`, ein Unterobjekt verlängert den Pfad
   (`/device/<id>/port/<name>/<view>`). `/<objekttyp>` ohne ID ist die Liste dieses Typs. Die ID ist
   die NetBox-ID, der Name kann sich ändern.

## Heute (Bestandsaufnahme 2026-12-30)

Die Kopfleiste mischt Objekte (Sites, Anwohner, VPNs, Werkbank), Sichten auf dieselben Objekte
(Netzplan, Zustand) und eine Aufgabe (Updates, ein Assistent Auswahl → Plan → Ausführen). Die
wichtigsten Befunde:

- Standorte, Kabel, Funkstrecken, Netze (VLAN/WLAN) und Tunnel haben keine eigene Seite; eine
  Funkstrecke ist eine Textkette in einer Interface-Zeile.
- Ein Gerät ist verstreut: Gesundheit nur unter „Zustand“, Tunnel und BGP nur unter „VPNs“, die
  Lage im Netz nur im Netzplan.
- Die Site ist ein Stapel von Karten (Befunde, Geräte, Rollout, Abweichung, Nachbarvergleich), die
  Geräteübersicht ein Diff mit eigenen Tabs neben einer Checkliste „Was fehlt noch“.
- Interfaces sind nach Rolle gruppiert, nicht nach dem Gerät; ihre Helfer (rund 22) hängen schon
  am Objekt (⋮ der Zeile), einige nur an einem Befund.
- Update und Neustart gibt es dreimal (Updates, ⋮, Tab RouterOS), „Neu laden“ zweimal.
- Lange Erklärtexte zur Technik in jedem Kopf; viele verschiedene Wörter und Badges für Zustände;
  Laden bis 30 s mit einem Spinner auf leerer Fläche; am Telefon abgeschnittene Kopfleiste und
  lange Blöcke statt Tabellen.
- Gut und zu behalten: jeder Geräte- und Portname ist ein Link; die Anwohneransicht mit einem
  einzigen, wahrheitsgemässen Zustand pro Element.

## Die Objekte

| Typ | Pfad | Was es in der Wirklichkeit ist | Quelle |
|---|---|---|---|
| Netz (Wurzel) | `/network/<view>` | das ganze Netz des Betreibers | alles |
| Site | `/site/<id>/<view>` | ein Ort mit eigenem Netzteil (Lab, ein Dorfteil) | NetBox Site |
| Standort | `/location/<id>/<view>` | Gebäude, Stockwerk, Wohnung, Raum, verschachtelt | NetBox Location |
| Gerät | `/device/<id>/<view>` | ein Router, Switch, AP, eine Funkantenne | NetBox Device + das Gerät |
| ↳ Port | `/device/<id>/port/<interface-id>/<view>` | ein Anschluss am Gerät (auch Loopback, VLAN-Interface, Tunnel-Interface) | NetBox Interface + das Gerät |
| Verbindung | `/connection/<art>/<id>/<view>` | Kabel (auch über Dose und Patchpanel), Funkstrecke, Tunnel | NetBox Cable, Wireless Link, Tunnel |
| VLAN-Gruppe | `/vlan-group/<id>/<view>` | eine Gruppe von Netzen, mit VXLAN (VNI) | NetBox VLAN Group |
| VLAN | `/vlan/<id>/<view>` | ein Netz mit seinen Prefixen; seine WLANs verlinkt | NetBox VLAN + Prefix |
| WLAN-Gruppe | `/wlan-group/<id>/<view>` | ein Controller mit seinen Access Points | NetBox Wireless LAN Group |
| WLAN | `/wlan/<id>/<view>` | eine SSID; ihr VLAN verlinkt | NetBox Wireless LAN |
| Anwohner | `/tenant/<id>/<view>` | ein Haushalt mit Dosen, Geräten, Netzen | NetBox Owner (heute `/resident/<owner>`) |
| Auftrag | `/job/<id>/<view>` | ein Anwenden, Update, Schreiben in NetBox | Provisioner |

Die Dose ist ein Port (ein Front-Port in ihrem Standort), die Werkbank eine View der Site (Z74).
Ein Prefix und eine IP-Adresse sind keine eigenen Objekte: Sie erscheinen beim VLAN und beim
Port, an dem sie liegen.

Auch ein Port steht mit der NetBox-ID seines Interfaces im Pfad, nicht mit seinem Namen (`/device/9/port/1203/overview`): Namen können sich ändern und Zeichen enthalten, die im Pfad stören.

**Verbindung** ist ein Typ mit drei Arten, die Art steht im Pfad vor der ID, weil NetBox die drei
getrennt nummeriert: `/connection/cable/12`, `/connection/link/3`, `/connection/tunnel/5` (Z72).
`/connection` ist die Liste aller; die Art ist dort ein Filter (`/connection?kind=cable`).

Eine Verbindung gehört **keiner Site**: Tunnel und Funkstrecken verbinden oft zwei. Sie gehört zu
ihren Enden. Ihre Brotkrume ist die Liste ihrer Art („Verbindungen › Kabel“), ihre Bezüge sind
beide Enden, jedes mit Gerät und dessen Site. In einer Site erscheint sie nur über ihre Enden:
unter „Probleme“, wenn ein Ende in der Site liegt, und bei den Geräten und Ports dieser Enden.

**VLAN und WLAN bleiben getrennt** (Z73): NetBox kennt keine Beziehung zwischen VLAN-Gruppe und
WLAN-Gruppe, und die WLANs einer WLAN-Gruppe können VLANs aus verschiedenen VLAN-Gruppen haben;
eine Netzgruppe aus beiden wäre also nicht einfach. Verknüpft sind VLAN und WLAN: Ein WLAN hat
sein VLAN, ein VLAN zeigt die WLANs darauf. Wo man von „Netz“ spricht (beim Anwohner, an einem
Port), ist das VLAN gemeint, mit seinen WLANs.

## Die Views

Pro Objekt steht zuerst die View, die beim Öffnen kommt (siehe „Einheitliche Bedienung“). Eine
View erscheint nur, wo sie etwas zeigt (ein Switch ohne Tunnel hat keine View „Tunnel“). Die
Listen der Typen sind `/<typ>` und stehen in der Kopfleiste, nicht als Views des Netzes.

**Netz** (`/network`)

- `problems` **Probleme:** Läuft das Netz? Alle offenen Befunde aller Objekte nach Schwere, mit
  Ort; die Zahl der offenen steht im Tab. Startseite.
- `map` **Plan:** die Karte aller Geräte mit OSPF und ihrer Verbindungen (heute „Netzplan“).
- `geo` **Landkarte:** jede Site an ihrem Ort (Breiten- und Längengrad aus NetBox) auf der Karte
  von swisstopo, gefärbt nach ihrem schlimmsten Gerät oder ihrer schlimmsten Verbindung, Linien
  für die Verbindungen zwischen Sites; ein Klick öffnet die Site. Heute `/geo-map` mit einem
  Eintrag in der Kopfleiste (`components::geo_map`, Leaflet); beim Umbau wird sie diese View, die
  Komponente bleibt.
- `software` **Software:** RouterOS jedes Geräts gegen das Ziel seines Kanals; hier wird ein
  Update geplant (siehe Aufgaben).
- `jobs` **Aufträge:** laufende und letzte, über alle Objekte.

**Site**

- `devices` **Geräte:** der Baum der Standorte mit allen Geräten darin, jedes mit Rolle, Zustand,
  Grund und RouterOS; die Zeile eines Standorts zeigt die Zahl der gestörten Geräte darin.
  Startseite.
- `problems` **Probleme:** die offenen Befunde der Site und ihrer Objekte (Geräte, Verbindungen,
  VLANs, WLANs) nach Schwere, dazu die Zahlen (erreicht, weichen ab, Fehler, Warnungen).
- `map` **Plan:** die Karte der Site.
- `geo` **Landkarte:** die Site an ihrem Ort, mit den Verbindungen zu anderen Sites (dieselbe
  Komponente, die Site als Auswahl, `site: Option<u32>`).
- `rollout` **Ausrollen:** die Automatik (Runden, gehaltene Geräte mit Grund, Vorbedingung) und
  die Geräte, die abweichen; hier wird gemeinsam angewendet.
- `bench` **Werkbank:** die Anschlüsse der Werkbank an dieser Site, was daran hängt, was es
  werden soll (Z74).
- `netbox` **NetBox:** die Befunde in den NetBox-Daten der Site, jeder mit dem Link in NetBox,
  der ihn behebt.
- `neighbors` **Nachbarn:** was die Geräte an ihren Ports sehen (`/ip/neighbor`) gegen die Kabel
  in NetBox; „Nachbarn lesen“ liest live.

**Standort**

- `devices` **Geräte:** derselbe Baum wie unter der Site, ab diesem Standort. Startseite.
- `problems` **Probleme:** die offenen Befunde der Geräte an diesem Standort und darunter.
- `sockets` **Dosen:** jede Dose mit ihrem Weg zum Switch, Netz und Link.

**Gerät**

- `overview` **Übersicht:** oben die eigenen Probleme (Alert), dann erreicht und über welchen
  Weg, weicht ab, Board, RouterOS, die Kennzahlen (Laufzeit, CPU, RAM, Disk, Health). Startseite,
  auch für den QR-Code der Etiketten (`/device/<id>`).
- `ports` **Ports:** die Ports in der Reihenfolge am Gerät (als Frontansicht, wo das Board-Profil
  sie kennt), jeder mit Gegenstelle, Netz und Zustand.
- `connections` **Verbindungen:** Kabel, Funkstrecken und Tunnel des Geräts.
- `nets` **Netze:** VLANs, Adressen, DHCP, Routing (OSPF) auf dem Gerät.
- `wifi` **WLAN:** bei APs und Controllern: Radios, WLANs, Clients.
- `vpn` **Tunnel:** bei Routern: Tunnel, IPsec, BGP-Sitzungen (heute die Seite „VPNs“).
- `changes` **Abweichung:** was ein Anwenden ändern würde, in Worten, als Felder, als Skript und
  zurück; hier wird angewendet.
- `software` **Software:** RouterOS, Partitionen, Device-Mode, Firmware; Update, Neustart, Strom.
- `history` **Verlauf:** Aufträge und Log des Geräts.

**Port**

- `overview` **Übersicht:** Konfiguration aus NetBox und gelesen vom Gerät, Netz, PoE, Link; hier
  wird das Netz gewählt oder eine Verbindung entworfen.
- `connection` **Verbindung:** was am Port hängt, bis zum Gerät am anderen Ende.

**Verbindung**

- `overview` **Übersicht:** beide Enden, der Weg (Dose, Patchpanel, Funk), Transfernetz, Zustand.
- `live` **Live:** Signal und Rate einer Funkstrecke, Link und Fehler eines Kabels, ob ein Tunnel
  trägt (BGP, OSPF-External).

**VLAN-Gruppe**

- `vlans` **VLANs:** die VLANs der Gruppe nach VID. Startseite.
- `problems` **Probleme:** die offenen Befunde ihrer VLANs.

**VLAN**

- `overview` **Übersicht:** oben die eigenen Probleme, VID, Prefixe, Gateway, DHCP, Besitzer, die
  WLANs darauf.
- `ports` **Ports:** wo das VLAN anliegt (untagged, tagged, über ein WLAN).
- `clients` **Clients:** Leases im Netz.
- `internet` **Internet:** der Weg zum Uplink und seine Qualität.

**WLAN-Gruppe**

- `wlans` **WLANs:** die WLANs der Gruppe nach SSID. Startseite.
- `aps` **Access Points:** die Access Points der Gruppe mit Standort und Zustand.
- `problems` **Probleme:** die offenen Befunde ihrer WLANs und Access Points.

**WLAN**

- `overview` **Übersicht:** oben die eigenen Probleme, SSID, Sicherheit, sein VLAN, die Access
  Points, die es senden; hier werden SSID und Passwort geändert.
- `clients` **Clients:** wer gerade verbunden ist, an welchem Access Point, mit welchem Signal.

**Anwohner** (`overview` „Läuft mein Netz?“, `sockets`, `nets`, `changes`): dieselben Views für
den Admin unter `/tenant/<id>/…` und für den Anwohner unter seiner Startseite.

**Auftrag**

- `overview` **Übersicht:** Art, Objekte, Schritte mit Zustand, Ergebnis.
- `journal` **Journal:** das ganze Protokoll.

## Rahmen und Navigation

- **Kopfleiste:** links die Objekttypen (Netz, Sites, Geräte, Verbindungen, VLANs, WLANs,
  Anwohner), rechts die Sprungsuche, die laufenden Aufträge und das Benutzermenü. Am Telefon ein
  Menü statt der Leiste, die Suche bleibt sichtbar.
- **Sprungsuche:** führt zu einem Objekt, für „ich weiss, was ich suche“ (eine IP aus einem Log,
  eine MAC aus einer Lease, ein Gerätename). Sie sucht ab zwei Zeichen über alle Typen: Geräte
  (Name, MAC, Seriennummer, Board), Ports und Adressen (jede IPv4- und IPv6-Adresse jedes Ports,
  auch Loopback, VLAN- und Tunnel-Interfaces, mit und ohne Prefixlänge), Sites, Standorte,
  Verbindungen (Name, Transfernetz), VLANs (VID, Name, Prefix), WLANs (SSID), Anwohner. Die
  primäre IP eines Geräts ist eine Adresse seines Loopbacks und erscheint deshalb unter „Ports und
  Adressen“ (`lab-hex lo · 192.168.100.9/32`), ein Treffer öffnet den Port. Die Vorschläge stehen
  in einem PatternFly-Menü unter dem Feld, nach Typ gruppiert, höchstens fünf je Typ, jeder mit
  seinem Ort (`Lab › Dach`) oder seiner Gruppe und dem Feld, das passte, wenn es nicht der Name
  ist („MAC 48:A9:8A:…“). Klick oder Enter öffnet (Enter den ersten), Escape leert das Feld; „Alle
  n in der Liste zeigen“ öffnet die Liste des Typs mit derselben Suche.
- **Objektkopf:** Typ, Name, ein Zustand, der Ort im Netz als Pfad der realen Zugehörigkeit (Site ›
  Standort › Gerät › Port), jedes Glied ein Link. Ein ▾ am Namen führt zu den Geschwistern. Rechts
  „In NetBox“, höchstens eine Hauptaktion, der Rest im ⋮. Eine Liste hat keinen Typ, nur ihren
  Namen.
- **Views des Objekts:** als Tabs unter dem Kopf (Z75). Am Telefon und bei vielen Views lassen sich
  die Tabs seitlich wischen. Jede View mit einem Satz, was sie zeigt; Erklärungen zur Technik
  hinter einem „?“.
- **Bezüge:** jede View eines Objekts zeigt am Rand die direkt verbundenen Objekte (an einem
  Gerät: Site, Standort, Nachbarn, VLANs; an einer Gruppe: ihr VXLAN oder Controller).
- Alte Pfade leiten weiter; `/device/<id>` (der QR-Code der Etiketten) öffnet `overview`.

## Einheitliche Bedienung

- **Die erste View:** Objekte, die andere enthalten (Site, Standort, VLAN-Gruppe, WLAN-Gruppe),
  öffnen auf ihrem Inhalt, als Baum wo er Ebenen hat; alle anderen auf „Übersicht“. Das Netz
  öffnet auf „Probleme“: Seine Inhalte sind die Listen der Kopfleiste.
- **Probleme:** Ein Objekt, das andere enthält, hat den Tab „Probleme“ mit der Zahl der offenen im
  Tab; die übrigen zeigen ihre eigenen Probleme oben in der Übersicht als Alert. Ein Befund
  gehört zu einem Objekt und verlinkt auf die View, die seinen Grund zeigt.
- **Listen:** Jede Liste hat dieselbe Werkzeugleiste (PatternFly Toolbar): eine Suche, die Filter
  ihres Typs (Verbindungen: die Art; Geräte: Zustand, Rolle, RouterOS), „nur mit Problemen“, die
  gesetzten als Chips (einzeln und alle zusammen entfernbar) und „n von m“. Suche und Filter
  stehen in der URL, wie ein Entwurf. Was ein Objekt enthält, ist eine Ebene des Baums, keine
  Spalte; nichts ist aufklappbar; Suche und Filter dünnen den Baum aus. Keine wählbare
  Sortierung: Die Hierarchie legt die Reihenfolge fest, auf jeder Ebene der Name (VLANs die VID),
  nie der Zustand, damit keine Zeile springt.
- **Ein Zustand pro Objekt** mit überall denselben Wörtern: *Ok*, *Warnung*, *Fehler*,
  *unbekannt* (nicht gelesen), *aus*; für Änderungen *Entwurf*, *weicht ab*, *wird ausgerollt*,
  *nicht ausgerollt*. Was genau los ist, sagt ein Satz daneben („kein Link seit 2 T 23 h“), kein
  eigenes Wort. Eigene Wörter haben nur eigene Zustände: ein Auftrag (*läuft*, *fertig*,
  *fehlgeschlagen*, *wartet*), ein Port (*frei*).
- **Stand und Neu lesen:** einmal pro View, über ihrem Inhalt („Stand 07:31 · NetBox, OSPF ↻“),
  nicht pro Karte.
- **Werte laden einzeln:** Die View erscheint sofort mit allem, was der Server schon hat. Ein
  langsamer Wert, der live gelesen wird (CPU, Laufzeit, Signal einer Funkstrecke, Link eines
  Ports, Clients), steht als kleiner Spinner an seiner Stelle, bis er da ist, jeder für sich; nie
  wartet die ganze View auf ihn. „Neu lesen“ lädt so wieder.
- **Aktionen am Objekt, auf das sie wirken:** an der View, die das Betroffene zeigt (Anwenden in
  `changes`, Update in `software`, „Nachbarn lesen“ in `neighbors`), nie zweimal.
- **Ändern ohne Assistent:** Ein Feld ändert man dort, wo es steht; die heutigen Helfer werden zu
  Bearbeitungsfeldern ihrer Objekte. Siehe „Entwürfe“.
- **Aufträge:** Ein laufender Auftrag steht als Streifen unter dem Kopf jedes betroffenen Objekts,
  mit Link zum Auftrag; in der Kopfleiste die Zahl der laufenden.
- **Telefon:** Tabellen im Grid-Modus von PatternFly, eine Zeile pro Objekt; die Werkzeugleiste
  bricht um.

## Links und Referenzen

- **Im Provisioner oder nach NetBox, immer erkennbar.**
  - Ein Objektname führt immer zu seiner Seite im Provisioner, auch in Befunden, nie nach NetBox.
    Heute führen die Namen in den Befunden (`components::findings::netbox_link`), im
    Nachbarvergleich und auf der Seite „VPNs“ nach NetBox und sehen aus wie die internen Links.
  - Nach NetBox führt nur ein eigener Link, der es sagt und das Symbol für einen neuen Tab trägt
    (Link-Button mit dem Icon `arrow-up-right-from-square`, `target="_blank"`, `aria-label` „… in
    NetBox öffnen, neuer Tab“, die Adresse als Tooltip); im Kopf am selben Platz („In NetBox“).
  - Ein Befund über NetBox-Daten nennt das Objekt (intern) und daneben den Link auf die
    NetBox-Seite, die ihn behebt („Port in NetBox ändern“).
  - Dasselbe für jedes andere Ziel ausserhalb (WebFig, MikroTik-Doku). Kein Klick auf eine
    Tabellenzeile öffnet etwas ausserhalb.
- **Referenzen zeigen, was sich vom Ort der View unterscheidet.** Ein Gerät erscheint als Name, als
  Site und Name oder als Site, Standortpfad und Name, je nach dem Ort der View (eine Site, ein
  Standort, der Standort des gezeigten Geräts; keiner auf netzweiten Seiten, bei Verbindungen,
  VLANs und WLANs): Der gemeinsame Anfang des Pfads fällt weg. Von lab-hex (Lab › Keller › Rack)
  aus heisst lab-np2 im selben Rack `lab-np2`, lab-sxt-a `Dach › lab-sxt-a`, ein Gerät einer
  anderen Site `Nord › Zentrale › router-nord`.
  - Nur der Name ist der Link zum Gerät; der Pfad davor steht gedämpft, jedes Glied ein Link. Der
    volle Pfad steht im Tooltip.
  - Tabellen, die man filtert, haben statt des Präfixes eigene Spalten (Site, Standort, bei
    Befunden „Ort“); eine Spalte, die überall gleich wäre, fällt weg. Im Baum steht nur der Name.
  - Grund: NetBox hält Gerätenamen nur innerhalb einer Site eindeutig, und der Standort sagt bei
    der Diagnose, wohin man vor Ort geht.

## Entwürfe (Z76)

Ein **Entwurf lebt in genau einer View**, und sein Zustand steht in den **Query-Parametern** der
URL: `/device/9/port/1202/overview?vlan=301`. In der URL steht, was der Benutzer eingibt, nicht
das Ergebnis; das rechnet der Server bei jedem Laden neu.

- **Was das bringt:** Neu laden, Zurück und Vorwärts behalten den Entwurf; ein Link gibt ihn
  weiter; es gibt keinen Speicher für Entwürfe. Wer die View verlässt, findet ihn über „Zurück“
  wieder.
- **Vorschau und Schreiben:** Die View zeigt unter dem Entwurf die Vorschau (was in NetBox
  geschrieben wird, was sich auf welchem Gerät ändert) und „In NetBox schreiben“. Wie heute prüft
  das Schreiben den Fingerabdruck der Vorschau. Danach verschwinden die Parameter aus der URL.
- **Mehrere Objekte:** Ein Entwurf, der mehrere Objekte betrifft (eine Verbindung beide Enden),
  lebt in der View, in der er begonnen wurde; die Vorschau zeigt alle. Eine Änderung über mehrere
  Views sind mehrere Entwürfe nacheinander.
- **Geheimnisse nie in die URL:** Ein Passwort (WLAN) stünde sonst im Verlauf und in den
  Zugriffslogs. Ein Entwurf mit Passwort hält es nur in der Seite; nach dem Neuladen ist das Feld
  leer, der Rest bleibt.
- **Länge:** wenige Felder, einige hundert Zeichen, weit unter dem, was Browser und Ingress
  annehmen.
- **Anwohner:** Ihre Ansicht sammelt Entwürfe heute über die Tabs (Badges mit der Zahl); nach dem
  Umbau hat jede View ihren eigenen.

## Schnell: keine View wartet auf Geräte

Das heutige UI ist zäh, weil Seiten beim Öffnen Geräte lesen: „Zustand“ jeden Router, „VPNs“
jedes RouterOS-Gerät, die Geräteübersicht rechnet ihren Diff gegen das Gerät; über Funk und SOCKS
sind das 10 bis 30 s, bevor etwas erscheint.

- **Aus dem Schnappschuss des Servers:** Listen, Bäume, Köpfe und Probleme kommen aus dem, was der
  Server schon hat: die Topologie aus NetBox im Speicher, die OSPF-Datenbank (alle 5 s), der
  letzte Stand jedes Geräts (Zustand, RouterOS, Kennzahlen, aus dem regelmässigen Lesen für die
  Metriken) und der zuletzt gerechnete Diff. Jede View sagt, wie alt ihr Stand ist.
- **Live nur pro Wert:** Was live gelesen werden muss, kommt Wert für Wert nach (Spinner an seiner
  Stelle, siehe „Einheitliche Bedienung“), über die vorhandenen Subscriptions, nie als Bedingung
  dafür, dass die View erscheint.
- **Eine Abfrage pro View, gefiltert im Browser:** Eine Liste lädt alle ihre Zeilen einmal (auch
  einige hundert Geräte sind wenig); Suche und Filter laufen ohne Server. Die Sprungsuche nutzt ein
  Verzeichnis aller Namen, IPs, MACs und Seriennummern, einmal geladen und erneuert, wenn sich die
  Topologie ändert. Keine Abfrage pro Zeile.
- **Im Browser:** Zeilen mit Schlüssel (`key`), Komponenten, die nur bei geänderten Props neu
  zeichnen, die Eingabe in Suchfeldern kurz verzögert (etwa 150 ms).

## Für den Bau

- **Router:** `yew-nested-router` aus dem Fork https://github.com/koa/yew-nested-router (statt
  0.9.0 von crates.io) kann Query-Parameter: `#[target(query = "name")]` an einem Feld einer
  Route (auch `Option<…>`, Listen und eine Struktur aller Parameter einer View,
  `TargetParamSet`) und unterscheidet `push` und `replace`. Tippen schreibt mit `replace` (kein
  Eintrag im Verlauf pro Zeichen), eine Wahl mit `push`.
- **Anmelden:** Ob `yew-oauth2` nach dem Login die Query behält, ist zu prüfen; sonst merkt sich
  der Client Pfad und Query vor dem Login (`sessionStorage`). Die Namen der Parameter dürfen nicht
  mit `code` und `state` des Logins kollidieren.
- **Letzter Stand pro Gerät:** Der Cache der Fakten hält höchstens 15 min; für Bäume und Listen
  braucht es einen dauerhaften letzten Stand pro Gerät (Zustand, RouterOS, Grund, wann zuletzt
  gelesen) im `state_dir`, damit ein Gerät, das länger nicht antwortet, nicht ohne Version und
  Grund dasteht.
- **Helfer zu Feldern:** Die rund 22 Helfer nehmen ihre Eingaben als Felder am Objekt an;
  Vorschau mit Fingerabdruck und Schreiben (`writeNetboxPlan`) bleiben. Der grösste Teil der
  Arbeit.
- **Ports per Interface-ID** im Pfad; die Seiten finden den Port über die ID, der Name ist nur
  Anzeige.

## Prüfstein: die Aufgaben

**Diagnose — läuft das Netz, wo liegt das Problem?**
`/network/problems` zeigt die offenen Befunde nach Schwere („lab-sxt-a nicht erreicht“, Ort
`Lab › Dach`). Klick auf das Objekt öffnet seine Übersicht, die oben den Grund nennt (über lab-hex
ether3, kein Link) und Kabel und Funkstrecke verlinkt; deren `live` zeigt Link, Signal und Rate,
Wert für Wert. Der Plan (`map`) zeigt dasselbe räumlich. Keine Seite muss man kennen, man folgt
den Objekten; wer die IP aus einem Log hat, springt über die Sprungsuche direkt zum Port.

**Änderungen planen — kleine Anpassungen, NetBox ergänzen**
Ein neues VLAN an einem Port: Port öffnen, in `overview` das Netz wählen → *Entwurf* (in der URL),
Vorschau, „In NetBox schreiben“. Eine fehlende Verbindung: am freien Port „Oder verbinden mit“ →
Gegenstelle wählen, Transfernetz wird vorgeschlagen → *Entwurf*. Ein GRE-Tunnel: in `vpn` des Hubs
„Tunnel zu …“. Unvollständige Daten: `/site/<id>/netbox` nennt das Objekt und verlinkt die
NetBox-Seite, die es behebt.

**Änderungen ausrollen — automatisch, kontrollieren, manuell**
Automatisch: `/site/<id>/rollout` zeigt die Runden und gehaltene Geräte mit Grund. Kontrolle: der
Zustand des Objekts wird *wird ausgerollt* → *Ok* oder *nicht ausgerollt*; der Auftrag zeigt die
Schritte. Manuell: `/device/<id>/changes` „Anwenden“; mehrere Geräte in `/site/<id>/rollout`
wählen und gemeinsam anwenden. Updates: `/network/software` zeigt Ist und Ziel pro Gerät; „Update
planen“ zeigt die Reihenfolge an Ort und Stelle (ein Entwurf), „Ausführen“ startet den Auftrag.
Kein Schritt-Assistent.

**Self-Service — lokale Diagnose, einfache Anpassungen**
Der Anwohner landet auf seiner Übersicht: läuft mein Netz, ist mein Internet ok (der Weg zum
Uplink und seine Qualität), was ist gestört. Unter `nets` öffnet er sein WLAN und ändert SSID und
Passwort dort (*Entwurf* → Vorschau → Speichern), unter `sockets` das Netz einer Dose. Dieselben
Muster wie bei den Admins, nur mit seinen Objekten.

## Entschieden (2026-12-30)

- **Z72** Verbindung ist ein Typ, die Art steht im Pfad: `/connection/cable/12`,
  `/connection/link/3`, `/connection/tunnel/5`; in der Liste ist die Art ein Filter.
- **Z73** VLAN-Gruppe und WLAN-Gruppe bleiben getrennt, verknüpft sind VLAN und WLAN.
- **Z74** Die Werkbank ist eine View der Site (`/site/<id>/bench`).
- **Z75** Die Views eines Objekts sind Tabs unter dem Kopf.
- **Z76** Ein Entwurf lebt nur in einer View, sein Zustand in den Query-Parametern der URL,
  Passwörter ausgenommen.
- Ports stehen mit der NetBox-ID ihres Interfaces im Pfad, nicht mit ihrem Namen.
- Langsame Live-Werte laden einzeln, die View erscheint sofort.
- Die Landkarte ist eine View von Netz und Site (`/network/geo`, `/site/<id>/geo`), kein Eintrag
  der Kopfleiste; die Kopfleiste hat nur Objekttypen.

## Umsetzung

**Vorgehen.** Die neue Oberfläche wächst neben der alten: neue Pfade, neue Seiten, die alten
bleiben erreichbar, bis ihr Ersatz steht. Die Kopfleiste schaltet um, sobald Gerät und Site neu
sind (U5); danach leiten die alten Pfade weiter, und was übrig ist, zieht Schritt für Schritt um.
Jeder Schritt ist ein eigener Stand auf master, mit Tests und im Lab geprüft (Playwright,
`local/screenshots/`), und führt [ui.md](../ui.md) und dieses Konzept nach: Gebautes wandert nach
`ui.md`, offen bleibt hier, was fehlt. Vorhandene Komponenten werden umgehängt, nicht neu
geschrieben (die Diff-Ansicht, der Job-Streifen, die Interface-Zeilen, die Karte, die Werkbank, die
Helfer). Andere Sitzungen am Frontend bekommen vor jedem Schritt die Liste der Dateien.

Aufwand grob wie in [todo.md](../todo.md): **S** Stunden, **M** ein bis zwei Tage, **L** mehr.

**U1 Router und Pfade** (M). **Erledigt 2026-12-30**, bis auf die Query-Strukturen: die
bekommt jede View mit ihrer Werkzeugleiste (U3, U6) und ihrem Entwurf (U8). Gelernt: der Fork
muss per `[patch.crates-io]` auch unter patternfly-yew liegen (sonst sehen dessen Tabs einen
anderen Router), sein Branch heisst `main`; `yew-oauth2` wirft nach dem Login die ganze Query weg,
der Login kehrt darum ohne Query zurück und setzt sie aus dem `sessionStorage` wieder ein
(`auth::start_login`); `/device/<id>` braucht die Site nicht mehr (die Weiterleitung über die
Site entfällt); die Anwohner-ID ist ein NetBox-Owner, kein Tenant (bleibt `/resident/<owner>`
bis U9). `/bench` und `/vpn` bleiben, bis ihre Views stehen (U5, U4). Der Plan war:
`yew-nested-router` aus dem Fork (git, im `Cargo.lock`). Neue `AppRoute`: `/<typ>/<id>/<view>` mit typisierten NetBox-IDs (`SiteId`,
`LocationId`, `DeviceId`, `InterfaceId`, …), Views als Enums, Query-Parameter als Struktur pro View
(`TargetParamSet`), `push` bei einer Wahl, `replace` beim Tippen. Weiterleitung der alten Pfade
(`/site/<id>/device/<id>/show` → `/device/<id>/overview`, `/device/<id>`, `/network-map`,
`/condition`, `/vpn`, `/rollout`, `/bench`, `/geo-map`, `/residents`). Prüfen, ob `yew-oauth2`
nach dem Login die Query behält, sonst `sessionStorage`. Tests: jede Route hin und zurück
(native, wie `network_map::test`). Abhängig: nichts.

**U2 Schnappschuss des Servers** (L). **Erledigt 2026-12-30**
([Gerätezustand](../device-state.md#letzter-stand-und-befunde-ohne-gerät)): letzter Stand pro
Gerät (`DeviceAccess.lastState`), Befunde (`topology.problems`) aus NetBox, dem letzten Stand
und dem letzten „Zustand“, Verzeichnis (`topology.directory`); keine dieser Abfragen fragt ein
Gerät. Anders als geplant: kein eigenes `deviceTree`, denn die Geräte einer Site mit
`locationPath` und `lastState` sind der Baum in einer Abfrage. `vlanTree`, `wlanTree` und
`connections` kommen mit ihren Views (U7). Als Befunde fehlen noch Nachbarn, VPNs und
Abweichung (mit U5). Der „Zustand“ wird nur gelesen, wenn ihn jemand öffnet, und die Befunde
daraus sind so alt wie dieses Lesen; ob der Server ihn regelmässig selbst liest, entscheidet
sich mit U5. Der Plan war: Backend, ohne neue Seite:
- dauerhafter letzter Stand pro Gerät im `state_dir` (Zustand, Grund, RouterOS, Board,
  Kennzahlen, wann gelesen), geschrieben bei jedem Lesen (Metriken, Karte, Seiten), gelesen von
  Listen und Köpfen ohne das Gerät zu fragen;
- ein Befund-Modell über alles (`Problem`: Objekt-Referenz, Schwere, Satz, Ziel-View), gespeist aus
  den Befunden in NetBox, dem heutigen „Zustand“ (`network_state::condition`), dem
  Nachbarvergleich, den VPNs und der Abweichung, pro Objekt und gesammelt pro Site und Netz;
- die Abfragen pro View: `deviceTree(siteId|locationId)` (Zeilen aus Topologie und letztem
  Stand), `problems(scope)`, `vlanTree`, `wlanTree`, `connections`;
- das Verzeichnis der Sprungsuche (Namen, Adressen aller Ports, MACs, Seriennummern, Prefixe,
  SSIDs) als eine Abfrage, neu bei einer neuen Topologie.
Messen vorher und nachher mit dem `operation`-Log (Befehle an Geräte pro Abfrage): Listen und
Köpfe senden keinen. Abhängig: nichts; parallel zu U1.

**U3 Bausteine** (M). **Begonnen 2026-12-30** mit dem, was die Probleme brauchen (siehe
[ui.md](../ui.md#kopf-aus-der-route)): Problem-Tabelle, Zahl im Tab, Hinweis oben auf dem Gerät,
NetBox-Link mit Symbol; die Site hat Tabs. Offen ist der Rest der Liste. Geplant waren
Komponenten mit patternfly-yew, je mit Tests der reinen Logik:
Zustand (Label mit festen Wörtern), Referenz mit relativem Pfad und Tooltip, NetBox-Link mit
Symbol, Wert mit Spinner (live, einzeln), Stand mit „Neu lesen“ pro View, Werkzeugleiste mit Suche,
Filtern, Schalter, Chips und „n von m“ (in der Query), Baum-Tabelle (Ebenen, ohne Aufklappen,
ausgedünnt), Problem-Tabelle mit Ort, Objektkopf (Typ, Name, Zustand, Brotkrume, „In NetBox“,
Hauptaktion, ⋮, Tabs), Bezüge am Rand, Auftrag-Streifen (der heutige Job, umgehängt).
Abhängig: U1.

**U4 Gerät und Port** (L). **Begonnen 2026-12-31** ([Geräteseite](../device-page.md)): Tabs
Übersicht, Ports, Abweichung, Software, Verlauf; jeder wartet nur auf seinen Teil, die Übersicht
zeigt sofort Probleme und letzten Stand. Offen: Kennzahlen live einzeln, Frontansicht,
Verbindungen, Netze, WLAN, Tunnel, der Port als Objekt. Geplant war: Die Views des Geräts: Übersicht (Probleme oben, letzter Stand sofort,
Kennzahlen live einzeln), Ports (Frontansicht aus dem Board-Profil, Zeilen aus der heutigen
Interface-Ansicht), Verbindungen, Netze, WLAN, Tunnel (aus der Seite „VPNs“, pro Gerät),
Abweichung (`components::diff_view`, Anwenden, Gemeinsam), Software (RouterOS, Partitionen,
Device-Mode, Update, Neustart, Strom), Verlauf. Der Port als eigenes Objekt (Übersicht,
Verbindung) mit den Aktionen seiner Zeile; die Helfer laufen hier noch im heutigen Modal.
Abhängig: U1–U3.

**U5 Site, Standort, Netz; Kopfleiste schaltet um** (L). **Weitgehend erledigt 2026-12-31:** die
Site in ihren Views, das Netz mit Tabs (Probleme mit dem „Zustand“ darunter, Plan, Landkarte,
Software, Tunnel: die Übersicht der VPNs bleibt so erreichbar), die Kopfleiste nach Objekttypen,
die Startseite ist das Netz. Offen: der Standort als Objekt, „Aufträge“, „Beheben“-Links. Geplant
war: Site: Geräte (Baum), Probleme, Plan und
Landkarte (die vorhandenen Komponenten mit Site), Ausrollen (Automatik und gemeinsames Anwenden),
Werkbank (umgehängt), NetBox (Befunde mit „Beheben“-Link), Nachbarn. Standort: Geräte, Probleme,
Dosen. Netz: Probleme, Plan, Landkarte, Software (die heutige Seite „Updates“ als Entwurf in der
View), Aufträge. Die Kopfleiste mit den Objekttypen und die Weiterleitungen gehen live.
Abhängig: U4.

**U6 Listen und Sprungsuche** (M). **Begonnen 2026-12-31:** `/device` mit Suche, Zustand und
„nur mit Problemen“ in der Query, die Sprungsuche in der Kopfleiste; offen `/connection`,
`/vlan`, `/wlan`, `/tenant` (mit U7). Geplant war: `/site`, `/device` (Baum über alle Sites, Filter Zustand,
Rolle, RouterOS), `/connection` (Art als Filter), `/vlan` und `/wlan` (Bäume der Gruppen),
`/tenant`; die Sprungsuche in der Kopfleiste über das Verzeichnis aus U2, im Browser gefiltert.
Abhängig: U2, U3.

**U7 Verbindung, VLAN, WLAN, Gruppen** (M). **Begonnen 2026-12-31:** alle fünf als Objekte mit
Liste, Kopf und Views aus NetBox (`topology::objects`). Dazu „Strecke prüfen“ an Kabel und
Funkstrecke, „Clients“ an VLAN und WLAN. Offen: VLAN „Internet“, ob ein Tunnel trägt, die
Probleme der Gruppen. Geplant war: Verbindung: Übersicht, Live (aus „Strecke prüfen“,
`link_check`, und dem Tunnel-Zustand der Karte). VLAN: Übersicht, Ports, Clients, Internet (aus der
Anwohneransicht). WLAN: Übersicht, Clients. VLAN-Gruppe: VLANs, Probleme. WLAN-Gruppe: WLANs, Access
Points, Probleme. Abhängig: U3; nach U5.

**U8 Entwürfe statt Helfer** (L, in Teilen). **Begonnen 2026-12-31:** jeder Helfer öffnet als
Karte in seiner View statt im Dialog; der Helfer der Ports mit seinem Titel und `HelperPreset`
in der Query (`draft`, [Interface-Sicht](../interface-view.md#vom-vorschlag-zum-gerät)). Offen:
die Eingaben der Formulare in der Query, pro Helfer; die Helfer am Port-Objekt selbst statt in
der Ports-View. Geplant war: Pro Helfer: Eingaben als Felder in der View des
Objekts, Entwurf in der Query, Vorschau darunter, „In NetBox schreiben“ mit Fingerabdruck wie
heute; das Modal des Helfers fällt weg. Reihenfolge nach Gebrauch: Netz am Port (`port_vlan`),
Verbindung, Kunden-Netz, PoE, Flags, Loopback, Umbenennen, Neues Gerät, Richtfunk und
Funkbrücke, GRE-Tunnel und Tunnel-Endpunkt, Übernahmen (Kabel, Adresse, Lease), Abräumen.
Jeder Helfer ein eigener Stand, sein Lab-Fall in `backend/tests/lab_helpers.rs` läuft weiter.
Abhängig: U4, U7.

**U9 Anwohner** (M). **Begonnen 2026-12-31:** die Pfade `/tenant` und `/tenant/<owner>` (die alten
leiten weiter). Offen bewusst: die Anwohneransicht auf die neuen Bausteine und Entwürfe pro
View umzubauen; sie hat ihr eigenes, erprobtes Entwurfsmodell über die Tabs, ein Umbau wäre ein
Neubau des Self-Service mit dem Risiko, Funktionen zu verlieren, und braucht eine Entscheidung.
Geplant war: Dieselben Bausteine und Entwürfe pro View für `/tenant/<id>` und die
Startseite des Anwohners; seine Entwürfe über die Tabs hinweg fallen weg. Abhängig: U8 für die
Entwürfe an Port und WLAN.

**U10 Aufräumen** (S). Alte Seiten und Komponenten entfernen, [ui.md](../ui.md) neu schreiben,
was gebaut ist aus diesem Konzept nach `docs/` verschieben, C28 nach [done.md](../done.md).

**Reihenfolge und Parallelität.** U1 und U2 zuerst und nebeneinander, dann U3; U4 und U5 sind der
Kern (danach ist die neue Oberfläche die normale), U6 und U7 können nebeneinander laufen, U8 ist
der längste Teil und geht Helfer für Helfer, U9 und U10 am Ende. [Konten und
Notzugang](device-accounts.md) (C27) baut erst auf dem neuen Rahmen.

**Risiken.**
- *Leistung*: Das Ziel ist eine View in unter 1 s ohne Live-Werte (im Lab mit Playwright gemessen);
  liegt eine View darüber, fehlt ihr etwas im Schnappschuss (U2), nicht ein schnelleres Gerät.
- *Grösse des Umbaus*: Die Weiterleitungen halten Lesezeichen und QR-Codes; bis U5 bleibt die alte
  Kopfleiste, die neuen Seiten sind über ihre Pfade erreichbar und so im Lab prüfbar.
- *Parallele Sitzungen am Frontend*: vor jedem Schritt die Dateien ansagen; Komponenten, die eine
  andere Sitzung baut (Landkarte), werden umgehängt, nicht geändert.

