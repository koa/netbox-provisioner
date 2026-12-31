# Aufbau der Oberfläche

Wie die Seiten der Admins aufgebaut sind, nach dem Entwurf vom 2026-12-08 (Geräteseite mit Tabs,
Site-Seite mit Gerätetabelle, alles mit Bausteinen von PatternFly 6 und patternfly-yew 0.8).
Umgesetzt wird er Schritt für Schritt; [Stand](#stand) sagt, was schon so ist.

## Rahmen

Zwei Ebenen, jede mit einer Aufgabe:

- **Kopfleiste** (`components/frame/masthead.rs`): wählt den Objekttyp: Netz (mit den Tabs
  Probleme, Plan, Landkarte, Software, Tunnel; die Startseite), Sites, Geräte (`/device`: alle
  Geräte als Baum nach Site und Standort, Suche, Zustand und „nur mit Problemen“ in der Query,
  `pages::device_list`), Verbindungen, VLANs, WLANs (`pages::objects`, aus `topology.connections`,
  `vlanGroups`, `wlanGroups`: nur NetBox; Listen als Baum der Gruppen mit Suche in der Query,
  Verbindungen nach Art filterbar; ein VLAN mit Übersicht und Ports, eine VLAN-Gruppe mit ihren
  VLANs, ein WLAN mit Gruppe, Controller und Access Points, eine WLAN-Gruppe mit WLANs und Access
  Points, eine Verbindung `/connection/<cable|link|tunnel>/<id>` mit beiden Enden; jedes mit
  „In NetBox“), Anwohner; daneben die Sprungsuche (`components/frame/jump.rs`: das
  Verzeichnis aus `topology.directory` einmal gelesen und im Browser gefiltert, nach Name,
  jeder Port-Adresse, MAC, VID, SSID, Seriennummer; was eine Seite im Provisioner hat zuerst,
  ein Prefix öffnet NetBox in einem neuen Tab). Rechts das
  Benutzermenü mit dem Namen aus dem ID-Token, dem Download der Root-CA von WebFig (nur mit
  `www_ca`) und „Abmelden“. Sieht auf jeder Seite gleich aus.
- **Seitenkopf**: sagt, welches Objekt man vor sich hat. Der Name mit ▾ führt zu den
  Geschwistern (`components/frame/switch.rs`): an einer Site zu den anderen Sites, an einem
  Gerät zu den anderen Geräten seiner Site, zur Site und zu ihrer Karte. Dazu der Zustand und die
  Aktionen.

Der Grund der Seiten ist PatternFlys sekundäres Grau (`pf-m-secondary` am Seitenbereich), die
Karten stehen einzeln weiss darauf, über die ganze Breite; die Hülle um den Seitenbereich ist über
ihre eigenen Variablen unsichtbar (`local.css`, `.app-page`).

**Pfade** (`routes.rs`, seit U1 des [Konzepts](concepts/ui.md#umsetzung)):
`/<typ>/<id>/<view>` mit der NetBox-ID (`ids.rs`), `/<typ>` ist die Liste. Heute: `/site`,
`/site/<id>/devices` und `/map`, `/device/<id>/overview`, `/ports`, `/software`, `/history`
(`/device/<id>` öffnet die Übersicht, der QR-Code der Etiketten), `/network/problems`, `/map`,
`/geo`, `/software`. Ein Anwohner ist `/tenant/<owner>` (die
Support-Ansicht, `/tenant` mit dem ersten). Noch als eigene Seite erreichbar: `/bench` (die
Werkbank aller Sites). Die
alten Pfade (`/sites`, `/site/<id>/device/<id>/show`, `/network-map`, `/geo-map`,
`/condition`, `/rollout`) ersetzen sich durch ihren neuen (`AppRoute::canonical`); „Zurück“
landet nicht wieder dort. Die Query einer Seite übersteht den Login (`auth::start_login`).

Brotkrumen gibt es nicht mehr: Sie wiederholten den Bereich der Kopfleiste. Ein Anwohner sieht
die Kopfleiste nicht, nur seine eigene Seite.

„Updates“ heisst der Bereich der RouterOS-Updates über mehrere Sites (`/network/software`,
früher „Netz aktualisieren“). „Rollout“ meint im Programm das automatische Ausrollen der Konfiguration pro
Site, das auf der Site-Seite steht.

## Kopf aus der Route

`app` stellt über jede Seite `PageHead` (`components/frame/page_head.rs`) und gibt ihm nur die
Route. Welcher Kopf es ist, Titel, ▾ und Tabs folgen aus ihr; was der Kopf sonst zeigt, liest er
selbst: der Gerätekopf (`components/device/head.rs`) den Namen, ob ein Job läuft, das Board, die
Verbindung und ob Anwenden etwas ändern würde (`DeviceHeadWatch`), der Kopf von „Zustand“
(`components/frame/condition_head.rs`) die Zahl der Befunde. „Anwenden“ und „Umbenennen“ starten im
Kopf; die Seite zeigt den Job, der auf dem Gerät läuft, wie jeden. Den gewählten Zugang eines
Geräts halten beide in `target` (`target::chosen`); dass er wechselt und „Neu lesen“ von „Zustand“
sagen sie einander über `page_change` (ein `Watching` hört mit, bis die Komponente geht). Ob
Schreiben erlaubt ist, fragt jede Komponente mit `graphql::ask_allow_apply`. Die Sites mit
ihren Geräten beobachtet `PageHead` einmal und gibt sie dem Kopf einer Site und dem ▾ und den
Eckdaten eines Geräts weiter. Jeder Kopf ist eine `HeadCard`: Titel mit ▾, Label, Aktionen,
Eckdaten und darunter, was er braucht (Warnungen, das Formular für den Zugang). Die Tabs eines
Geräts sind Routen (`DeviceView`: `overview`, `ports`, `connections`, `nets` (seine VLANs, an
welchen Ports, als Gateway mit welchen Netzen), `wifi` (die WLAN-Gruppen, deren Controller oder
Access Point es ist), `vpn` „Tunnel“ (die Seite „VPNs“ für dieses
Gerät, `vpnInventory(deviceId)`), `changes`, `software`, `history`, in `routes.rs`),
gerendert mit patternfly-yews `TabsRouter`; ein anderer Tab behält die Seite (sie ist nach dem Gerät
geschlüsselt). Der Name im Gerätekopf kommt sofort aus den Sites, bis das Gerät antwortet. Eine
Site hat die Tabs „Geräte“ (ein Baum: jeder NetBox-Standort als Zeile vor seinen Geräten,
nichts auf- oder zuzuklappen), „Probleme“, „Plan“, „Landkarte“ (die Site an ihrem Ort mit
ihren Verbindungen), „Ausrollen“ (Automatik und Abweichung von NetBox), „Werkbank“ (die Ports
der Werkbank-Geräte dieser Site), „NetBox“ (die Befunde in NetBox) und „Nachbarn“ (`SiteView`);
der Tab „Probleme“ trägt die Zahl der offenen Probleme.

Ein **Port** (`/device/<id>/port/<interface-id>/{overview,connection}`, `pages/port.rs`, aus
`topology.portById`) steht unter dem Kopf seines Geräts: Übersicht (Art, VLANs, Adressen, MTU,
PoE, Bridge und ihre Ports, Tags) und Verbindung (das andere Ende, „Strecke prüfen“); seine
Helfer bleiben in seiner Zeile unter „Ports“. Jeder Port-Link führt dorthin, auch die
Sprungsuche. Eine Verbindung (Kabel, Funkstrecke) hat „Strecke prüfen“ vom ersten Ende; ein VLAN
und ein WLAN haben „Clients“ (`topology.vlanClients`, dieselbe Lesung wie die Netze der Anwohner,
`resident::live::devices_in`; beim WLAN die Clients seiner SSID).

Ein **Standort** (`/location/<id>`, `pages/location.rs`) hat die Tabs „Geräte“ (der Baum der
Site ab hier, mit den Standorten darin) und „Probleme“ (`problems(locationId)`); im Baum der Site
ist jede Standortzeile ein Link dorthin.

**Probleme** (`components/problems.rs`, aus `topology.problems`, live): die Tabelle der Site
(Zustand, Objekt als Link zur View mit dem Grund, Grund, Stand: wie alt die Messung ist oder
„NetBox“), die Zahl im Tab und oben auf der Übersicht eines Geräts ein Hinweis mit seinen eigenen
Problemen, der vor der Antwort des Geräts steht. Ein Name ist ein Link im Provisioner; ein Link
nach NetBox öffnet einen neuen Tab und trägt das Symbol für extern (`findings::external_link`).

## Auf dem Handy

- Die Kopfleiste ist PatternFlys Masthead mit horizontaler Nav, als Markup geschrieben
  (`pf-v6-c-nav pf-m-horizontal`): patternfly-yews `Nav` hat keine horizontale Variante, und
  sein `Page` steuert die Seitenleiste nur beim Erzeugen. Unter 48 rem stellt PatternFly das Logo
  über die Nav, deren Liste sich seitlich wischen lässt; vom Benutzermenü bleibt das Symbol.
- Im Seitenkopf rutschen die Aktionen unter den Namen.
- Tabellen gehen in PatternFlys Grid-Modus (`TableGridMode::Medium`): ein Block pro Zeile, die
  Spaltenköpfe als Beschriftung.

## Seiten

- **Sites:** die Sites als Tabelle mit ihrem Zustand.
- **Site:** Kopf mit „Alle Geräte prüfen“, darunter Zahlen (Geräte, erreichbar, weichen ab,
  Warnungen), die Geräte als Tabelle, die Befunde nach Schwere mit eingeklappten Hinweisen.
  Umgesetzt: Kopf mit „Karte“ und den Zahlen (`components/site/figures.rs`, live, ohne ein Gerät
  zu fragen: Geräte; „Im OSPF erreicht“ aus der OSPF-Datenbank wie die Karte; „Weichen ab“ aus den
  gespeicherten Diffs, von den gelesenen; Fehler und Warnungen), die Befunde (Fehler und Warnungen offen, die Hinweise
  eingeklappt, die Zahlen neben dem Titel), die Geräte als Tabelle (Name, Adresse, erreichbar
  per Ping, Board und Seriennummer, wie das Gerät sie meldet, Befunde; ein Ping, den der
  Provisioner nicht schicken kann, ist „nicht gepingt“ mit dem Grund als Tooltip, kein roter
  Block), dann Rollout, „Abweichung von NetBox“ und „Vergleich mit den Geräten“.
- **Sites:** die Sites als Tabelle (Geräte, Befunde).
- **Gerät:** Kopf mit Zustand, „Anwenden“ und ⋮ (Neu laden, Gemeinsam anwenden, Umbenennen,
  Etikett drucken, Zugang, Update, Neustart, Strom). Ein laufender Auftrag unter dem Kopf. Tabs: Übersicht
  (Änderungen, Was fehlt noch, Eckdaten, zuletzt), Interfaces, RouterOS (mit Partitionen),
  Verlauf & Log. Nebenfehler (eine nicht abrufbare Version) als kleine Zeile, nicht als Alert über
  der Seite.
- **Netzplan:** die Karte über die ganze Fläche, ein Klick auf einen Knoten zeigt ihn in einem
  Drawer mit dem Link zur Geräteseite; Export, Zurücksetzen und Veröffentlichen im ⋮ des Kopfs,
  die der Karte über `page_change` gesagt werden (`components/network_map/tools.rs`).
- **Zustand:** zuerst die Befunde, dann die Router als sortierbare Tabelle mit eigenen Spalten.
- **Updates:** Auswahl, Plan als Tabelle in Update-Reihenfolge, Ausführen; die drei als
  Schritte oben (`widgets::steps`, auch die Schritte eines Helfers: PatternFlys horizontaler
  Stepper, auf dem Handy in einer Zeile).
- **Anwohner:** die Wahl des Anwohners als Name mit ▾, „Support-Ansicht“ als Label.

## Stand

| Schritt | Stand |
|---|---|
| Rahmen: Kopfleiste, Benutzermenü, ▾ an Site und Gerät, Kopf der Site-Seiten | umgesetzt 2026-12-08 |
| Geräteseite | umgesetzt 2026-12-08 (E44) |
| Site-Seite und Sites | umgesetzt 2026-12-08 (E45), mit den Zahlen im Kopf; „Alle Geräte prüfen“ und „Nachbarn lesen“ bleiben Karten unter der Tabelle (ihre Ergebnisse stehen dort) |
| Zustand | umgesetzt 2026-12-08 (E46): Kopf mit Befunden und „Neu lesen“, die Befunde, die Router als sortierbare Tabelle (RouterOS, läuft seit, CPU, RAM frei, Disk frei, Health; knapp markiert unter 10 MiB Disk oder 20 % RAM, zuerst nach freier Disk) |
| Netzplan (bis 2026-12-29 Netzwerkkarte), Updates, Anwohner | umgesetzt 2026-12-08 (E46): Titel und Erklärung im Kopf; Updates mit den Schritten und der Auswahl als eigener Karte, Plan und Ausführung darunter; Anwohner als Route `/resident/<owner>` mit Name, ▾ und „Support-Ansicht“ im Kopf (ohne Wahl der erste); die Karte mit dem Knoten im Drawer und ihren Werkzeugen im ⋮ des Kopfs |
