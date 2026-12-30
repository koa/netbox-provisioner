# Konzept: Aufbau der Oberfläche nach Objekten und Views

Stand: Entwurf (2026-12-30), aus der Bestandsaufnahme im Lab und den Richtlinien des Besitzers.
Aufgabe C28 in [todo.md](../todo.md). Ersetzt, wenn umgesetzt, den Aufbau in [ui.md](../ui.md).
Vor diesem Umbau wird nichts Neues an die alte Struktur gebaut, auch nicht die Seiten aus
[Konten und Notzugang](device-accounts.md).

Ein klickbarer Prototyp mit PatternFly 6 (Design-Canvas „Provisioner-Oberfläche“,
https://claude.ai/artifact/6JWnHRx1tLSGroB1Vi6w11, 2026-12-30) zeigt alle Objekte und Views mit
den Daten des Labs, Desktop und Telefon; die dunkle Leiste oben zeigt den Pfad mit dem Entwurf
in der Query. Gebaut wird mit den Bausteinen von PatternFly und patternfly-yew; eigene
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
| ↳ Port | `/device/<id>/port/<name>/<view>` | ein Anschluss am Gerät (auch Loopback, VLAN-Interface, Tunnel-Interface) | NetBox Interface + das Gerät |
| Verbindung | `/connection/<art>/<id>/<view>` | Kabel (auch über Dose und Patchpanel), Funkstrecke, Tunnel | NetBox Cable, Wireless Link, Tunnel |
| VLAN-Gruppe | `/vlan-group/<id>/<view>` | eine Gruppe von Netzen, mit VXLAN (VNI) | NetBox VLAN Group |
| VLAN | `/vlan/<id>/<view>` | ein Netz mit seinen Prefixen; seine WLANs verlinkt | NetBox VLAN + Prefix |
| WLAN-Gruppe | `/wlan-group/<id>/<view>` | ein Controller mit seinen Access Points | NetBox Wireless LAN Group |
| WLAN | `/wlan/<id>/<view>` | eine SSID; ihr VLAN verlinkt | NetBox Wireless LAN |
| Anwohner | `/tenant/<id>/<view>` | ein Haushalt mit Dosen, Geräten, Netzen | NetBox Tenant |
| Auftrag | `/job/<id>/<view>` | ein Anwenden, Update, Schreiben in NetBox | Provisioner |

Die Dose ist ein Port (ein Front-Port in ihrem Standort), die Werkbank eine View der Site (Z74).
Ein Prefix und eine IP-Adresse sind keine eigenen Objekte: Sie erscheinen beim VLAN und beim
Port, an dem sie liegen.

**Verbindung** ist ein Typ mit drei Arten, die Art steht im Pfad vor der ID, weil NetBox die drei
getrennt nummeriert: `/connection/cable/12`, `/connection/link/3`, `/connection/tunnel/5` (Z72).
`/connection` ist die Liste aller, `/connection/cable` die der Kabel.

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

Die Views sind Vorschläge; pro Objekt steht zuerst die View, die beim Öffnen kommt. Eine View
erscheint nur, wo sie etwas zeigt (ein Switch ohne Tunnel hat keine View „Tunnel“).

**Netz** (`/network`)

- `problems` **Probleme:** Läuft das Netz? Alle offenen Befunde aller Objekte nach Schwere,
  jeder mit seinem Objekt; die Zahl der offenen steht im Tab. Startseite.
- `map` **Plan:** die Karte aller Sites, Verbindungen mit ihrem Zustand.
- `sites`, `devices`, `connections`, `vlans`, `wlans`, `tenants`: die Listen der Typen (gleich
  wie `/<typ>`).
- `software` **Software:** RouterOS-Versionen aller Geräte, Kanal und Ziel pro Site; von hier
  werden Updates geplant (siehe Aufgaben).
- `jobs` **Aufträge:** laufende und letzte, über alle Objekte.

**Site**

- `devices` **Geräte:** der Baum der Standorte mit allen Geräten darin, jedes mit Zustand und
  Grund, das Dringendste zuerst; ein Standort zeigt, wie viele Geräte darin gestört sind.
  Startseite. Ersetzt die getrennten Views „Zustand“, „Standorte“ und die flache Gerätetabelle.
- `problems` **Probleme:** alle offenen Befunde der Site und ihrer Objekte (Geräte,
  Verbindungen, VLANs, WLANs) nach Schwere, dazu die Zahlen (erreicht, weichen ab, Fehler,
  Warnungen); die Zahl der offenen steht im Tab.
- `map` **Plan:** die Karte der Site.
- `rollout` **Ausrollen:** die Automatik (Runden, gehaltene Geräte mit Grund, Vorbedingung) und
  die Abweichung jedes Geräts; hier wird gemeinsam angewendet.
- `netbox` **NetBox:** die Befunde in den NetBox-Daten der Site (unvollständig, widersprüchlich).
- `neighbors` **Nachbarn:** was die Geräte an ihren Ports sehen gegen die Kabel in NetBox.
- `bench` **Werkbank:** die Anschlüsse der Werkbank an dieser Site, was daran hängt, und was es
  werden soll (heute die Seite „Werkbank“). Man ist zuerst an einem Ort und bereitet dort
  Geräte vor; die Werkbank-Ports gehören zu einem Gerät der Site, daraus folgt die Site.

**Standort**

- `overview` **Übersicht:** Unterstandorte, Geräte, Dosen, Anwohner darin.
- `sockets` **Dosen:** jede Dose mit ihrem Weg zum Switch, Netz und Link.

**Gerät**

- `status` **Zustand:** erreicht, über welchen Weg, weicht ab, Befunde; die Kennzahlen
  (Laufzeit, CPU, RAM, Disk, Health, PoE).
- `ports` **Ports:** die Ports in der Reihenfolge am Gerät (als Frontansicht, wo das Board-Profil
  sie kennt), jeder mit Gegenstelle, Netz und Zustand.
- `connections` **Verbindungen:** Kabel, Funkstrecken und Tunnel des Geräts, jede mit der
  Gegenstelle.
- `nets` **Netze:** VLANs, Adressen, DHCP, Routing (OSPF) auf dem Gerät.
- `wifi` **WLAN:** bei APs und Controllern: Radios, WLANs, Clients.
- `vpn` **Tunnel:** bei Routern: Tunnel, IPsec, BGP-Sitzungen (heute die Seite „VPNs“).
- `changes` **Abweichung:** was ein Anwenden ändern würde, in Worten, als Felder und als Skript;
  hier wird angewendet.
- `software` **Software:** RouterOS, Partitionen, Device-Mode, Firmware; Update, Neustart, Strom.
- `history` **Verlauf:** Aufträge und Log des Geräts.

**Port**

- `overview` **Übersicht:** Konfiguration aus NetBox und gelesen vom Gerät nebeneinander, Netz,
  PoE, Link, Fehlerzähler.
- `connection` **Verbindung:** was am Port hängt, bis zum Gerät am anderen Ende.

**Verbindung**

- `overview` **Übersicht:** beide Enden, der Weg (Dose, Patchpanel, Funk), Transfernetz,
  Zustand.
- `live` **Live:** Signal und Rate einer Funkstrecke, Link und Fehler eines Kabels, Zustand und
  Routen eines Tunnels (BGP, OSPF-External).

**VLAN-Gruppe**

- `overview` **Übersicht:** die VLANs der Gruppe, VXLAN (VNI), die Geräte, über die es läuft.

**VLAN**

- `overview` **Übersicht:** VID, Prefixe, Gateway, DHCP, Besitzer (Anwohner), die WLANs darauf.
- `ports` **Ports:** wo das VLAN anliegt (untagged, tagged, über ein WLAN).
- `clients` **Clients:** Leases im Netz.
- `internet` **Internet:** der Weg zum Uplink und seine Qualität.

**WLAN-Gruppe**

- `overview` **Übersicht:** Controller, Access Points mit ihrem Zustand, die WLANs der Gruppe.

**WLAN**

- `overview` **Übersicht:** SSID, Sicherheit, Passwort (ändern), sein VLAN, die Access Points,
  die es senden.
- `clients` **Clients:** wer gerade verbunden ist, an welchem Access Point, mit welchem Signal.

**Anwohner**: die Views der Anwohneransicht (`status`, `sockets`, `nets`, `changes`), für einen
Admin dieselben unter `/tenant/<id>/…`, für den Anwohner unter seiner eigenen Startseite.

**Auftrag**

- `overview` **Übersicht:** Art, Objekte, Schritte mit Zustand, Ergebnis.
- `journal` **Journal:** das ganze Protokoll.

## Rahmen und Navigation

- **Kopfleiste:** links die Objekttypen (Netz, Sites, Geräte, Verbindungen, VLANs, WLANs,
  Anwohner),
  rechts eine Suche über alle Objekte (Name, IP, MAC, Seriennummer), die laufenden Aufträge und
  das Benutzermenü. Am Telefon ein Menü statt der Leiste, die Suche bleibt sichtbar.
- **Objektkopf:** Symbol und Typ, Name, ein Zustand (siehe Muster), der Ort im Netz als Pfad der
  realen Zugehörigkeit (Site › Standort › Gerät › Port), jedes Glied ein Link. Ein ▾ am Namen führt
  zu den Geschwistern. Rechts höchstens eine Hauptaktion, der Rest im ⋮.
- **Views des Objekts:** als Tabs unter dem Kopf (Z75), wie heute. Am Telefon und bei vielen
  Views (ein Router hat bis zu neun) lassen sich die Tabs seitlich wischen, die aktive bleibt
  sichtbar. Jede View mit einem Satz unter dem Titel; Erklärungen zur Technik hinter einem „?“,
  nicht im Text.
- **Bezüge:** Jede View zeigt am Rand die direkt verbundenen Objekte (an einem Gerät: Site,
  Standort, Nachbarn, Netze), damit man von Objekt zu Objekt geht wie im Netz.
- Alte Pfade leiten weiter; `/device/<id>` (der QR-Code der Etiketten) bleibt und öffnet `status`.

## Muster für alle Views

- **Ein Zustand pro Objekt**, mit einem Satz Wörter überall gleich: *Ok*, *Warnung*, *Fehler*,
  *unbekannt* (nicht gelesen), *aus*; dazu für Änderungen *Entwurf*, *weicht ab*, *wird
  ausgerollt*, *nicht ausgerollt*. Wie in der Anwohneransicht: Text nur, wenn etwas nicht Ok ist.
- **Links: im Provisioner oder nach NetBox, immer erkennbar.**
  - Ein Objektname (Gerät, Port, VLAN, Site …) führt immer zu seiner Seite im Provisioner, auch
    in Befunden, nie nach NetBox. Heute führen die Namen in den Befunden
    (`components::findings::netbox_link`), im Nachbarvergleich und auf der Seite „VPNs“ nach
    NetBox und sehen aus wie die internen Links; das überrascht.
  - Nach NetBox führt nur ein eigener Link, der es sagt und das Symbol für einen neuen Tab trägt
    (PatternFly: Link-Button mit dem Icon `arrow-up-right-from-square` am Ende, `target="_blank"`,
    `aria-label` „… in NetBox öffnen, neuer Tab“, die Adresse als Tooltip). Im Kopf jedes Objekts
    mit NetBox-Gegenstück steht er immer am selben Platz („In NetBox“), nicht im ⋮.
  - Ein Befund über NetBox-Daten nennt das Objekt (intern) und daneben, was in NetBox zu tun ist,
    als eigenen Link auf die Seite, die es ändert („Port in NetBox ändern“, „Prefix in NetBox
    anlegen“).
  - Dasselbe gilt für jedes andere Ziel ausserhalb (WebFig, MikroTik-Doku): der Name des Ziels im
    Text und das Symbol. Kein Klick auf eine Tabellenzeile öffnet etwas ausserhalb.
- **Referenzen zeigen, was sich vom Ort der View unterscheidet.** Ein Gerät kann als Name, als
  Site und Name oder als Site, Standortpfad und Name erscheinen. Welche Form, folgt aus dem Ort
  der aktuellen View (eine Site, ein Standort, der Standort des gezeigten Geräts; keiner auf
  netzweiten Seiten, bei Verbindungen, VLANs und WLANs): Der gemeinsame Anfang des Pfads fällt
  weg. Von lab-hex (Lab › Keller › Rack) aus heisst lab-np2 im selben Rack nur `lab-np2`,
  lab-sxt-a `Dach › lab-sxt-a`, ein Gerät einer anderen Site `Nord › Zentrale › router-nord`;
  auf `/network/problems` steht immer der ganze Pfad.
  - Nur der Name ist der Link zum Gerät; der Pfad davor steht gedämpft, jedes Glied ein Link zu
    Site oder Standort. Der volle Pfad steht immer im Tooltip.
  - Tabellen, die man sortiert oder filtert, haben statt des Präfixes eigene Spalten (Site,
    Standort, bei Befunden „Ort“); eine Spalte, die überall gleich wäre, fällt weg (in der
    Gerätetabelle einer Site keine Spalte Site). Im Baum der Standorte steht nur der Name, der Baum
    sagt den Ort.
  - Grund: NetBox hält Gerätenamen nur innerhalb einer Site eindeutig, und der Standort sagt bei
    der Diagnose, wohin man vor Ort geht.
- **Befunde gehören zu einem Objekt** und stehen dort; Zustand-Views (Netz, Site, Gerät) sammeln
  die ihrer Objekte und verlinken auf das Objekt mit der View, die den Grund zeigt.
- **Aktionen am Objekt, auf das sie wirken:** an der View, die das Betroffene zeigt (Anwenden in
  `changes`, Update in `software`, „Nachbarn lesen“ in `neighbors`), nie als eigene Karte mit
  Erklärtext, nie zweimal.
- **Ändern ohne Assistent:** Ein Feld ändert man dort, wo es steht (das Netz eines Ports in dessen
  Übersicht, eine Verbindung an einem freien Port). Die heutigen Helfer werden so zu
  Bearbeitungsfeldern ihrer Objekte; was sie zusätzlich rechnen (Adressen, Namen, VLANs), schlägt
  das Feld vor. Siehe „Entwürfe“.

## Entwürfe (Z76)

Ein **Entwurf lebt in genau einer View**, und sein Zustand steht in den **Query-Parametern** der
URL: `/device/12/port/ether3/overview?vlan=301&poe=auto`. Gewählt wird, was der Benutzer
eingibt, nicht das Ergebnis; das Ergebnis rechnet der Server bei jedem Laden neu.

- **Was das bringt:** Neu laden, Zurück und Vorwärts behalten den Entwurf; ein Link auf einen
  Entwurf lässt sich weitergeben; es gibt keinen Speicher für Entwürfe, weder im Browser noch auf
  dem Server. Wer die View verlässt, lässt den Entwurf liegen, findet ihn aber über „Zurück“
  wieder.
- **Vorschau und Schreiben:** Die View zeigt unter dem Entwurf die Vorschau (was in NetBox
  geschrieben wird, was sich auf welchem Gerät ändert) und „In NetBox schreiben“. Wie heute prüft
  das Schreiben den Fingerabdruck der Vorschau: Hat sich NetBox seither geändert, zeigt die View
  die neue Vorschau statt zu schreiben. Danach verschwinden die Parameter aus der URL.
- **Mehrere Objekte:** Ein Entwurf, der mehrere Objekte betrifft (eine Verbindung betrifft beide
  Enden), lebt in der View, in der er begonnen wurde; die Vorschau zeigt alle betroffenen Objekte.
  Eine Änderung über mehrere Views ist kein Entwurf, sondern mehrere nacheinander.
- **Geheimnisse nie in die URL:** Ein Passwort (WLAN) würde sonst im Verlauf des Browsers und in
  den Zugriffslogs des Servers stehen, denn die Seite wird mit ihrer Query geladen. Ein Entwurf
  mit Passwort hält es nur in der Seite; nach dem Neuladen ist das Feld wieder leer, der Rest des
  Entwurfs bleibt.
- **Länge:** Ein Entwurf sind wenige Felder; einige hundert Zeichen sind weit unter dem, was
  Browser und Ingress annehmen (einige KB).
- **Anmelden:** Läuft die Anmeldung ab, geht `yew-oauth2` zum Provider und kommt auf die aktuelle
  Seite zurück. Ob dabei die Query bleibt, ist beim Bau zu prüfen. Sonst merkt sich der Client
  Pfad und Query vor dem Login (`sessionStorage`) und stellt sie danach wieder her. Die Namen der
  Parameter dürfen nicht mit denen des Logins kollidieren (`code`, `state`).
- **Anwohner:** Ihre Ansicht hält Entwürfe heute über die Tabs hinweg (Badges mit der Zahl). Mit
  dem Umbau hat auch dort jede View ihren eigenen Entwurf.
- **Daten und ihr Alter:** jede View mit „Stand hh:mm, von <Quelle>“ und „Neu lesen“ als Symbol;
  beim Laden ein Gerüst der View statt einer leeren Fläche, Teile erscheinen, sobald sie da sind.
- **Aufträge:** Ein laufender Auftrag steht als Streifen unter dem Kopf jedes betroffenen
  Objekts, mit Link zum Auftrag; in der Kopfleiste die Zahl der laufenden.
- **Listen:** Tabellen mit Filter und Sortierung; am Telefon eine Zeile pro Objekt mit Name und
  Zustand, Details in der View des Objekts statt im Block.
- **Die Liste aller Geräte** (`/device`, heute 63 RouterOS-Geräte, es werden mehr) ist keine
  flache Tabelle:
  - Ohne Filter eine einzige Tree Table: oben je Site eine Zeile mit „n Geräte“ und den Zählern
    (Fehler, Warnungen), aufklappbar; darunter der Baum ihrer Standorte mit den Geräten wie unter
    `/site/<id>/devices`. Sites mit Fehlern sind aufgeklappt, die übrigen zu; „Alle aufklappen“
    und „Alle zuklappen“. Keine Karte pro Site.
  - Darüber eine Werkzeugleiste (PatternFly Toolbar): Suche (Name, IP, MAC, Seriennummer),
    Zustand, Rolle, RouterOS-Version, „nur mit Problemen“ und die Sortierung; gesetzte Filter als
    Chips, einzeln und alle zusammen entfernbar, dazu „n von m Geräten“.
  - Filter und Suche stehen in der URL (`/device?state=err&role=Router`), wie ein Entwurf:
    Neu laden und ein weitergegebener Link behalten sie; die Zahlen unter „Probleme“ verlinken so
    auf die passende Liste.
  - Mit einem Filter wird daraus eine flache, sortierbare Liste über alle Sites mit den Spalten
    Gerät, Site, Standort, Rolle, Zustand, Grund und RouterOS; bleibt nur eine Site übrig, fällt
    die Spalte Site weg.

## Prüfstein: die Aufgaben

**Diagnose — läuft das Netz, wo liegt das Problem?**
`/network/problems` zeigt die offenen Befunde nach Schwere („lab-sxt-a nicht erreicht“). Klick auf das
Objekt öffnet dessen `status`, der den Grund nennt (über lab-hex ether3, Funkstrecke lab-link-2
gestört) und die Verbindung verlinkt; deren `live` zeigt Signal und Rate. Der Plan (`map`) zeigt
dasselbe räumlich. Keine Seite muss man kennen, man folgt den Objekten.

**Änderungen planen — kleine Anpassungen, NetBox ergänzen**
Ein neues VLAN an einem Port: Port öffnen, in `overview` das Netz wählen → *Entwurf*. Eine
fehlende Verbindung: am freien Port „Verbinden“ → Gegenstelle wählen, Transfernetz wird
vorgeschlagen → *Entwurf*. Ein GRE-Tunnel: in `vpn` des Hubs „Tunnel zu …“. Unvollständige Daten
(Befunde in `/site/<id>/netbox`) verlinken auf die View mit dem Feld, das fehlt. Jeder Entwurf
zeigt seine Vorschau in seiner View, „In NetBox schreiben“ macht daraus eine Änderung.

**Änderungen ausrollen — automatisch, kontrollieren, manuell**
Automatisch: `/site/<id>/rollout` zeigt die Runden, gehaltene Geräte mit Grund, Freigeben.
Kontrolle: der Zustand des Objekts wird *wird ausgerollt* → *Ok* oder *nicht ausgerollt*; der
Auftrag zeigt die Schritte. Manuell: `/device/<id>/changes` „Anwenden“; mehrere Geräte zusammen
in `/site/<id>/rollout` auswählen und gemeinsam anwenden. Updates: `/network/software` oder
`/site/<id>/…` zeigt Ist und Ziel pro Gerät; „Update planen“ zeigt die Reihenfolge an Ort und
Stelle, „Ausführen“ startet den Auftrag. Kein Schritt-Assistent.

**Self-Service — lokale Diagnose, einfache Anpassungen**
Der Anwohner landet auf seinem `status`: läuft mein Netz, ist mein Internet ok (der Weg zum
Uplink und seine Qualität), was ist gestört. In `nets` öffnet er sein WLAN und ändert SSID und
Passwort dort (*Entwurf* → Vorschau → Speichern), in `sockets` das Netz einer Dose. Dieselben Muster wie bei den
Admins, nur mit seinen Objekten.

## Entschieden (2026-12-30)

- **Z72** Verbindung ist ein Typ, die Art steht im Pfad: `/connection/cable/12`,
  `/connection/link/3`, `/connection/tunnel/5`.
- **Z73** VLAN-Gruppe und WLAN-Gruppe nur zusammenfassen, wenn es einfach geht; das tut es nicht
  (NetBox kennt keine Beziehung, eine WLAN-Gruppe kann VLANs aus mehreren Gruppen haben). Sie
  bleiben getrennt, verknüpft sind VLAN und WLAN.
- **Z74** Die Werkbank ist eine View der Site (`/site/<id>/bench`): Man ist zuerst an einem Ort
  und bereitet dort Geräte vor.
- **Z75** Die Views eines Objekts sind Tabs unter dem Kopf; offen für einen anderen Ort, wo er
  besser passt.
- **Z76** Ein Entwurf lebt nur in einer View, sein Zustand steht in den Query-Parametern der URL
  (siehe „Entwürfe“); machbar, Passwörter ausgenommen.

## Schritte

1. Entwürfe der wichtigsten Views als klickbarer Prototyp (Netz-Probleme, Site, Gerät mit Ports
   und Abweichung, Verbindung, VLAN und WLAN, Anwohner), Desktop und Telefon; mit dem Besitzer
   durchgehen.
2. Rahmen: Routen nach `/<typ>/<id>/<view>`, Kopfleiste, Objektkopf, Views-Navigation, Suche,
   Weiterleitung der alten Pfade.
3. Muster als Bausteine: Zustand, Befund, Stand und Neu lesen, Gerüst beim Laden, Auftrag-Streifen.
4. Gerät und Port in die neuen Views umziehen (zuerst, weil am meisten genutzt), dann Site,
   Netz-Wurzel, Verbindung, VLAN und WLAN, Standort.
5. Entwürfe in der URL statt Helfer, Helfer für Helfer.
6. Anwohner auf dieselben Muster.
