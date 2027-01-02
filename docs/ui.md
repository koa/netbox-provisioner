# Aufbau der Oberfläche

Wie die Seiten der Admins aufgebaut sind (C28, gebaut 2026-12-30/31 nach dem
[Konzept](concepts/ui.md), das nur noch das Offene hält; Prototyp
[ui-prototype.dc.html](concepts/ui-prototype.dc.html)). Alles mit Bausteinen von PatternFly 6 und
patternfly-yew 0.8; was ein Anwohner sieht, steht in [self-service.md](self-service.md).

## Grundsätze

- **Nach Objekten, nicht nach Aufgaben.** Jede Seite ist eine View eines Objekts (Netz, Site,
  Standort, Gerät, Port, Verbindung, VLAN-Gruppe, VLAN, WLAN-Gruppe, WLAN, Anwohner), mit einem
  Thema und wenigen Elementen. Es gibt keine Assistenten über mehrere Seiten; eine Aufgabe
  (Diagnose, Ändern planen, Ausrollen, Self-Service) ist ein Prüfstein, kein Menüpunkt.
- **Pfad `/<typ>/<id>/<view>`** mit der NetBox-ID (`routes.rs`, typisierte IDs in `ids.rs`),
  `/<typ>` ist die Liste. Ohne View öffnet ein Behälter (Netz, Site, Standort, Gruppen) seinen
  Inhalt, alles andere die Übersicht; das Netz öffnet auf den Problemen, es ist die Startseite.
- **Keine View wartet auf Geräte.** Listen und Köpfe kommen aus dem Schnappschuss des Servers
  (letzter Stand, Probleme, Verzeichnis: [Gerätezustand](device-state.md#letzter-stand-und-befunde-ohne-gerät)),
  jede View hat ihre eigene Abfrage; was ein Gerät liefern muss, zeigt an seiner Stelle einen
  Spinner, der Rest steht sofort.
- **Ein Name ist ein Link im Provisioner,** überall, wo eine View ein Objekt mit eigener Seite nennt
  (Gerät, Port, Standort, Site, Verbindung, VLAN, WLAN, Anwohner); eine eigene Spalte „Bezüge“
  wie im Prototyp gibt es nicht (Z77); nach NetBox führt nur ein ausdrücklicher Link, der
  einen neuen Tab öffnet und das Symbol für extern trägt (`findings::external_link`, „In
  NetBox“ im Kopf).
- **Probleme oben:** ein Behälter hat einen Tab „Probleme“ mit ihrer Zahl, ein Gerät zeigt seine
  oben auf der Übersicht.
- **Ein Entwurf lebt in seiner View** (Z76): ein Helfer öffnet als Karte in der View, nicht als
  Dialog; was geöffnet ist, steht in der Query.

## Objekte, Pfade und Views

| Objekt | Pfad | Views |
|---|---|---|
| Netz | `/network/<view>` | `problems` (Kopf „Netz“ mit „Neu lesen“ aller Router; die Probleme aus dem Schnappschuss, darunter „Zustand“ mit seiner Erklärung), `map` Plan, `geo` Landkarte, `software` (Updates über mehrere Sites), `vpn` Tunnel aller Router |
| Site | `/site`, `/site/<id>/<view>` | `devices` (Baum der Standorte mit den RouterOS-Geräten), `problems`, `map`, `geo`, `rollout` (Automatik, Abweichung von NetBox), `bench` (Werkbank-Ports der Site), `netbox` (Befunde in NetBox), `neighbors` |
| Standort | `/location/<id>/<view>` | `devices` (der Baum ab hier, darunter „Weitere Geräte“ ohne RouterOS; die Anwohner mit einem Gerät hier im Kopf, `LocationObject.otherDevices`, `residents`), `problems` (`problems(locationId)`, mit den Standorten darin) |
| Gerät | `/device`, `/device/<id>/<view>` | `overview`, `ports`, `connections`, `nets`, `wifi`, `vpn` Tunnel, `changes` Abweichung, `software`, `history`; `/device/<id>` ist auch der QR-Code der Etiketten |
| Port | `/device/<id>/port/<interface-id>/<view>` | `overview` (aus NetBox: Art, VLANs, Adressen, MTU, PoE, Bridge, Tags), `connection` (das andere Ende, „Strecke prüfen“) |
| Verbindung | `/connection`, `/connection/<cable\|link\|tunnel>/<id>` | Übersicht mit beiden Enden; an Kabel und Funkstrecke „Strecke prüfen“ |
| VLAN-Gruppe | `/vlan-group/<id>` | `vlans` |
| VLAN | `/vlan`, `/vlan/<id>/<view>` | `overview` (VID, VNI, Netze, Gateway, WLANs), `ports` (untagged, tagged), `clients` |
| WLAN-Gruppe | `/wlan-group/<id>/<view>` | `wlans`, `aps` (Controller, Management-VLAN, Access Points) |
| WLAN | `/wlan`, `/wlan/<id>/<view>` | `overview` (Zustand, VLAN, Gruppe, Controller, Access Points), `clients` (die seiner SSID) |
| Anwohner | `/tenant`, `/tenant/<owner>` | die Support-Ansicht von [self-service.md](self-service.md) |

Verbindungen, VLANs, WLANs, ihre Gruppen und Ports kommen allein aus NetBox
(`topology::objects`: `connections`, `vlanGroups`, `wlanGroups`, `locations`, `portById`), eine
Abfrage pro View; „Clients“ liest live (`topology.vlanClients`, dieselbe Lesung wie die Netze der
Anwohner, `resident::live::devices_in`; dazu die Spalte „Anschluss“: für ein Gerät ohne WLAN
der Port, an dem ein RouterOS-Switch mit dem VLAN seine MAC gelernt hat und dessen Kabel zu
keinem RouterOS-Gerät führt, `/interface/bridge/host` jedes solchen Switches, `learned_at`; die
Anwohner sehen die Spalte nicht), „Strecke prüfen“ ist `device::link_check`. Die Seiten
dieser Objekte zeigen ihren Kopf selbst (`pages::objects`, `pages::location`, `pages::port`).

**Weiterleitungen.** Die Pfade von vorher (`/sites`, `/site/<id>/device/<id>/show` und die
anderen Tabs, `/network-map`, `/geo-map`, `/condition`, `/rollout`, `/vpn`, `/residents`,
`/resident/<owner>`) ersetzen sich durch ihren neuen (`AppRoute::canonical`), „Zurück“ landet
nicht wieder dort; Lesezeichen und Links in NetBox bleiben gültig. `/bench` bleibt als Werkbank
aller Sites erreichbar.

## Rahmen

- **Kopfleiste** (`components/frame/masthead.rs`, PatternFlys Masthead mit horizontaler Nav als
  Markup: patternfly-yews `Nav` hat keine horizontale Variante): die Objekttypen Netz, Sites,
  Geräte, Verbindungen, VLANs, WLANs, Anwohner; daneben die **Sprungsuche**
  (`components/frame/jump.rs`): das Verzeichnis (`topology.directory`) wird beim ersten Fokus
  einmal gelesen und im Browser gefiltert, nach Name, jeder Adresse eines Ports (IPv4 und IPv6),
  MAC, VID, SSID, Seriennummer; was eine Seite im Provisioner hat zuerst, ein Prefix öffnet NetBox.
  Rechts das Benutzermenü (Name aus dem ID-Token, Root-CA von WebFig mit `www_ca`, „Abmelden“).
- **Kopf** (`PageHead`, `components/frame/page_head.rs`, nur aus der Route): Name mit ▾ zu den
  Geschwistern (`components/frame/switch.rs`), Zustand, Aktionen, Eckdaten; darunter die Views als
  Tabs (`TabsRouter`, jede eine Route). Der Gerätekopf (`components/device/head.rs`, mit „In NetBox“,
  sobald seine Abfrage antwortet) liest das
  Gerät selbst (`DeviceHeadWatch`), den Namen nimmt er sofort aus den Sites, die `PageHead` einmal
  beobachtet. Den gewählten Zugang eines Geräts halten Kopf und Seite in `target`; dass er wechselt
  oder „Neu lesen“ gedrückt wurde, sagen sie einander über `page_change`. Ob Schreiben erlaubt
  ist, fragt jede Komponente (`graphql::ask_allow_apply`).
- Der Grund der Seiten ist PatternFlys sekundäres Grau, die Karten stehen weiss darauf
  (`local.css`, `.app-page`). Brotkrumen gibt es nicht. Ein Anwohner sieht die Kopfleiste nicht.

## Listen

Jede Liste ist ein Baum ohne Auf- und Zuklappen in NetBox' Reihenfolge (`topology::natural`): die
Geräte nach Site und Standort (`pages::device_list`, `/device`; die Geräte einer Site und eines
Standorts mit denselben Spalten, `device_list::device_row`: Name, Zustand, RouterOS und Board aus
dem letzten Stand, Befunde; gepingt wird nicht), die VLANs und WLANs unter ihren
Gruppen, die Verbindungen mit der Art als Filter und ihrem Zustand im OSPF (`ConnectionStates`, die Kanten des Netzplans nach den Interfaces ihrer Enden, eine eigene Abfrage: die Liste steht vorher, der Zustand kommt mit einem Spinner nach; „nur mit Problemen“ lässt die unterbrochenen und die ohne OSPFv3 stehen). Darüber Suche und Filter; was sie stehen lassen,
zählt „n von m“, und ein Zweig ohne Treffer fällt weg. Suche, Zustand und „nur mit Problemen“
stehen in der Query (Fork von `yew-nested-router` mit Query-Parametern, im Workspace auch für
patternfly-yew gepatcht): Tippen ersetzt die Adresse, eine Wahl legt einen Schritt an, den
„Zurück“ wieder aufhebt. Die Query übersteht den Login (`auth::start_login`: `yew-oauth2` wirft
sie weg, der Login kehrt ohne sie zurück und setzt sie aus dem `sessionStorage` wieder ein).

## Probleme und letzter Stand

`components/problems.rs` zeigt `topology.problems` live: als Tabelle (Zustand mit festen Wörtern,
Objekt als Link zur View mit dem Grund, Ort: Site › Standort seines Geräts, `Problem.place`, Grund,
Stand: wie alt die Messung ist oder „NetBox“; die Hinweise von NetBox' Befunden nicht, die stehen in
der View „NetBox“ der Site), als
Zahl im Tab und als Hinweis oben auf der Übersicht eines Geräts, der vor der Antwort des Geräts
steht. Die Übersicht zeigt dazu den **letzten Stand** (`components/device/last_state.rs`:
erreicht und wann, RouterOS, Board, Laufzeit, CPU, RAM, Disk, wie alt); was das Gerät liefern
muss (Liegengebliebenes, „Was fehlt noch“), kommt darunter, sobald es antwortet. Ein nicht
erreichtes Gerät zeigt auf der Übersicht Grund, Ersteinrichtung und Zugang. Die Software-View
zeigt den letzten Stand ebenso zuerst, Update, Device-Mode und Partitionen darunter, sobald das Gerät
antwortet
([Geräteseite](device-page.md)).

## Entwürfe

Ein Helfer aus der Zeile eines Ports öffnet als Karte über den Ports mit dem Stepper Plan →
Vorschau → In NetBox schreiben → Anwenden (`components/helper_flow.rs`, `inline`); was geöffnet
ist, Titel und `HelperPreset`, steht als `netbox_helper::Draft` in JSON in der Query der Route
(`/device/<id>/ports?draft=…`). Ein Neuladen oder ein Link öffnet ihn wieder, „Schliessen“ nimmt
ihn heraus, „Jetzt anwenden“ springt zur Abweichung. Die Tunnel-Sicht des Geräts
(`/device/<id>/vpn`) bietet an einem RouterOS-Gerät „WireGuard-Tunnel“ ebenso als Entwurf über
den Tunneln an
(`/device/<id>/vpn?draft=…`, `pages::vpn`). „Umbenennen“, „Board erfassen“ und die
Vorschläge von „Was fehlt noch“ öffnen ebenso als Karte
([Interface-Sicht](interface-view.md#vom-vorschlag-zum-gerät)).

## Auf dem Handy

- Unter 48 rem stellt PatternFly das Logo über die Nav, deren Liste sich seitlich wischen lässt;
  vom Benutzermenü bleibt das Symbol.
- Im Kopf rutschen die Aktionen unter den Namen.
- Tabellen gehen in PatternFlys Grid-Modus (`TableGridMode::Medium`): ein Block pro Zeile, die
  Spaltenköpfe als Beschriftung.

## Offen

Was vom Konzept noch fehlt, steht dort und als Aufgaben E53–E58 in [todo.md](todo.md).
