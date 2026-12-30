# Konzept: Aufbau der Oberfläche nach Objekten und Views

Stand: Entwurf (2026-12-30), aus der Bestandsaufnahme im Lab und den Richtlinien des Besitzers.
Aufgabe C28 in [todo.md](../todo.md). Ersetzt, wenn umgesetzt, den Aufbau in [ui.md](../ui.md).
Vor diesem Umbau wird nichts Neues an die alte Struktur gebaut, auch nicht die Seiten aus
[Konten und Notzugang](device-accounts.md).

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
| Verbindung | `/connection/<id>/<view>` | Kabel (auch über Dose und Patchpanel), Funkstrecke, Tunnel | NetBox Cable, Wireless Link, Tunnel |
| Netzgruppe | `/net-group/<id>/<view>` | eine VLAN-Gruppe mit ihrer WLAN-Gruppe (Z73) | NetBox VLAN Group + WLAN Group |
| Netz | `/net/<id>/<view>` | ein VLAN mit seinen WLANs und Prefixen | NetBox VLAN + Wireless LAN + Prefix |
| Anwohner | `/tenant/<id>/<view>` | ein Haushalt mit Dosen, Geräten, Netzen | NetBox Tenant |
| Auftrag | `/job/<id>/<view>` | ein Anwenden, Update, Schreiben in NetBox | Provisioner |

Die Dose ist ein Port (ein Front-Port in ihrem Standort), die Werkbank ein Standort mit
Anschlüssen (Z74). Ein Prefix und eine IP-Adresse sind keine eigenen Objekte: Sie erscheinen beim
Netz und beim Port, an dem sie liegen.

**Verbindung** ist ein Typ mit drei Arten: Die ID trägt die Art (`cable-12`, `link-3`,
`tunnel-5`), weil NetBox die drei getrennt nummeriert (Z72).

## Die Views

Die Views sind Vorschläge; pro Objekt steht zuerst die View, die beim Öffnen kommt. Eine View
erscheint nur, wo sie etwas zeigt (ein Switch ohne Tunnel hat keine View „Tunnel“).

**Netz** (`/network`)

- `status` **Zustand:** Läuft das Netz? Die Befunde aller Objekte nach Schwere, jeder mit seinem
  Objekt. Startseite.
- `map` **Plan:** die Karte aller Sites, Verbindungen mit ihrem Zustand.
- `sites`, `devices`, `connections`, `nets`, `tenants`: die Listen der Typen (gleich wie
  `/<typ>`).
- `software` **Software:** RouterOS-Versionen aller Geräte, Kanal und Ziel pro Site; von hier
  werden Updates geplant (siehe Aufgaben).
- `jobs` **Aufträge:** laufende und letzte, über alle Objekte.

**Site**

- `status` **Zustand:** Zahlen (Geräte, erreicht, weichen ab, Befunde) und die Befunde der Site
  und ihrer Objekte.
- `map` **Plan:** die Karte der Site.
- `locations` **Standorte:** der Baum der Standorte mit ihren Geräten und Dosen.
- `devices` **Geräte:** Tabelle (Name, Rolle, Standort, erreicht, weicht ab, Befunde).
- `rollout` **Ausrollen:** die Automatik (Runden, gehaltene Geräte mit Grund, Vorbedingung) und
  die Abweichung jedes Geräts; hier wird gemeinsam angewendet.
- `netbox` **NetBox:** die Befunde in den NetBox-Daten der Site (unvollständig, widersprüchlich).
- `neighbors` **Nachbarn:** was die Geräte an ihren Ports sehen gegen die Kabel in NetBox.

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

**Netzgruppe**

- `overview` **Übersicht:** Netze der Gruppe, VXLAN (VNI), Controller und APs der WLAN-Gruppe.

**Netz**

- `overview` **Übersicht:** VID, Prefixe, Gateway, DHCP, Besitzer (Anwohner), WLANs mit SSID.
- `ports` **Ports:** wo das Netz anliegt (untagged, tagged, als WLAN).
- `clients` **Clients:** Leases und WLAN-Clients.
- `internet` **Internet:** der Weg zum Uplink und seine Qualität.

**Anwohner**: die Views der Anwohneransicht (`status`, `sockets`, `nets`, `changes`), für einen
Admin dieselben unter `/tenant/<id>/…`, für den Anwohner unter seiner eigenen Startseite.

**Auftrag**

- `overview` **Übersicht:** Art, Objekte, Schritte mit Zustand, Ergebnis.
- `journal` **Journal:** das ganze Protokoll.

## Rahmen und Navigation

- **Kopfleiste:** links die Objekttypen (Netz, Sites, Geräte, Verbindungen, Netze, Anwohner),
  rechts eine Suche über alle Objekte (Name, IP, MAC, Seriennummer), die laufenden Aufträge und
  das Benutzermenü. Am Telefon ein Menü statt der Leiste, die Suche bleibt sichtbar.
- **Objektkopf:** Symbol und Typ, Name, ein Zustand (siehe Muster), der Ort im Netz als Pfad der
  realen Zugehörigkeit (Site › Standort › Gerät › Port), jedes Glied ein Link. Ein ▾ am Namen führt
  zu den Geschwistern. Rechts höchstens eine Hauptaktion, der Rest im ⋮.
- **Views des Objekts:** als Liste links neben dem Inhalt (Desktop), als Auswahl unter dem Kopf
  (Telefon). Jede View mit einem Satz unter dem Titel; Erklärungen zur Technik hinter einem „?“,
  nicht im Text.
- **Bezüge:** Jede View zeigt am Rand die direkt verbundenen Objekte (an einem Gerät: Site,
  Standort, Nachbarn, Netze), damit man von Objekt zu Objekt geht wie im Netz.
- Alte Pfade leiten weiter; `/device/<id>` (der QR-Code der Etiketten) bleibt und öffnet `status`.

## Muster für alle Views

- **Ein Zustand pro Objekt**, mit einem Satz Wörter überall gleich: *Ok*, *Warnung*, *Fehler*,
  *unbekannt* (nicht gelesen), *aus*; dazu für Änderungen *Entwurf*, *weicht ab*, *wird
  ausgerollt*, *nicht ausgerollt*. Wie in der Anwohneransicht: Text nur, wenn etwas nicht Ok ist.
- **Befunde gehören zu einem Objekt** und stehen dort; Zustand-Views (Netz, Site, Gerät) sammeln
  die ihrer Objekte und verlinken auf das Objekt mit der View, die den Grund zeigt.
- **Aktionen am Objekt, auf das sie wirken:** an der View, die das Betroffene zeigt (Anwenden in
  `changes`, Update in `software`, „Nachbarn lesen“ in `neighbors`), nie als eigene Karte mit
  Erklärtext, nie zweimal.
- **Ändern ohne Assistent:** Ein Feld ändert man dort, wo es steht (das Netz eines Ports in dessen
  Übersicht, eine Verbindung an einem freien Port). Jede Änderung wird ein **Entwurf** am Objekt
  (sichtbar als *Entwurf*); eine Leiste „Entwürfe“ zeigt alle offenen, mit der Vorschau (was in
  NetBox geschrieben wird, was sich auf welchem Gerät ändert) und „In NetBox schreiben“. Die
  heutigen Helfer werden so zu Bearbeitungsfeldern ihrer Objekte; was sie zusätzlich rechnen
  (Adressen, Namen, VLANs), schlägt das Feld vor.
- **Daten und ihr Alter:** jede View mit „Stand hh:mm, von <Quelle>“ und „Neu lesen“ als Symbol;
  beim Laden ein Gerüst der View statt einer leeren Fläche, Teile erscheinen, sobald sie da sind.
- **Aufträge:** Ein laufender Auftrag steht als Streifen unter dem Kopf jedes betroffenen
  Objekts, mit Link zum Auftrag; in der Kopfleiste die Zahl der laufenden.
- **Listen:** Tabellen mit Filter und Sortierung; am Telefon eine Zeile pro Objekt mit Name und
  Zustand, Details in der View des Objekts statt im Block.

## Prüfstein: die Aufgaben

**Diagnose — läuft das Netz, wo liegt das Problem?**
`/network/status` zeigt die Befunde nach Schwere („lab-sxt-a nicht erreicht“). Klick auf das
Objekt öffnet dessen `status`, der den Grund nennt (über lab-hex ether3, Funkstrecke lab-link-2
gestört) und die Verbindung verlinkt; deren `live` zeigt Signal und Rate. Der Plan (`map`) zeigt
dasselbe räumlich. Keine Seite muss man kennen, man folgt den Objekten.

**Änderungen planen — kleine Anpassungen, NetBox ergänzen**
Ein neues VLAN an einem Port: Port öffnen, in `overview` das Netz wählen → *Entwurf*. Eine
fehlende Verbindung: am freien Port „Verbinden“ → Gegenstelle wählen, Transfernetz wird
vorgeschlagen → *Entwurf*. Ein GRE-Tunnel: an der Netz-Übersicht des Hubs oder in `vpn` „Tunnel zu …“.
Unvollständige Daten (Befunde in `/site/<id>/netbox`) verlinken auf das Feld, das fehlt. Die
Leiste „Entwürfe“ zeigt alles zusammen, „In NetBox schreiben“ macht daraus eine Änderung.

**Änderungen ausrollen — automatisch, kontrollieren, manuell**
Automatisch: `/site/<id>/rollout` zeigt die Runden, gehaltene Geräte mit Grund, Freigeben.
Kontrolle: der Zustand des Objekts wird *wird ausgerollt* → *Ok* oder *nicht ausgerollt*; der
Auftrag zeigt die Schritte. Manuell: `/device/<id>/changes` „Anwenden“; mehrere Geräte zusammen
in `/site/<id>/rollout` auswählen und gemeinsam anwenden. Updates: `/network/software` oder
`/site/<id>/…` zeigt Ist und Ziel pro Gerät; „Update planen“ zeigt die Reihenfolge an Ort und
Stelle, „Ausführen“ startet den Auftrag. Kein Schritt-Assistent.

**Self-Service — lokale Diagnose, einfache Anpassungen**
Der Anwohner landet auf seinem `status`: läuft mein Netz, ist mein Internet ok (der Weg zum
Uplink und seine Qualität), was ist gestört. In `nets` ändert er SSID und Passwort direkt am WLAN
(*Entwurf* → Vorschau → Speichern), in `sockets` das Netz einer Dose. Dieselben Muster wie bei den
Admins, nur mit seinen Objekten.

## Offen

- **Z72** Verbindung als ein Typ mit Art in der ID (`/connection/cable-12`) oder drei Typen
  (`/cable/12`, `/link/3`, `/tunnel/5`)?
- **Z73** Wie gehören VLAN-Gruppe und WLAN-Gruppe zusammen: gleicher Name, ein Custom Field an der
  VLAN-Gruppe, oder über die VLANs der WLANs (wie heute der Besitz)?
- **Z74** Werkbank: ein Standort mit Anschlüssen (ein Tag am Standort oder an den Ports), oder
  eine View des Netzes?
- **Z75** Views als Liste links (Desktop) oder als Tabs unter dem Kopf wie heute?
- **Z76** Entwürfe: eine Leiste für alle offenen Entwürfe des Benutzers, auch über mehrere
  Objekte und Sites, oder Entwürfe pro Site?

## Schritte

1. Entwürfe der wichtigsten Views als klickbarer Prototyp (Netz-Zustand, Site, Gerät mit Ports
   und Abweichung, Verbindung, Netz, Anwohner), Desktop und Telefon; mit dem Besitzer
   durchgehen, die offenen Fragen entscheiden.
2. Rahmen: Routen nach `/<typ>/<id>/<view>`, Kopfleiste, Objektkopf, Views-Navigation, Suche,
   Weiterleitung der alten Pfade.
3. Muster als Bausteine: Zustand, Befund, Stand und Neu lesen, Gerüst beim Laden, Auftrag-Streifen.
4. Gerät und Port in die neuen Views umziehen (zuerst, weil am meisten genutzt), dann Site,
   Netz-Wurzel, Verbindung, Netz, Standort.
5. Entwürfe statt Helfer, Helfer für Helfer.
6. Anwohner auf dieselben Muster.
