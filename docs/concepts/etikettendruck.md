# Konzept: Etiketten für Geräte drucken

Status: die erste Stufe (Etiketten für Geräte im Kopf der Geräteseite) ist gebaut, aber nicht mit einem
Drucker geprüft; sie ist in [Geräteseite](../device-page.md#etikett-drucken) beschrieben, hier bleibt, was später
kommt (Option, siehe unten). Entschieden am 2026-12-27. Die Bibliothek und die Oberfläche
gibt es im Schwesterprojekt [cable-editor](https://github.com/koa/cable-editor)
(`cable-editor-frontend/src/components/label_printer.rs`); hier kommt dieselbe Bibliothek in das
Frontend des Provisioners.

## Ziel

Ein Admin druckt am Gerät ein Etikett mit seinem Namen auf einem Brady-Etikettendrucker, vom
Browser aus über Bluetooth, ohne Zwischenschritt über eine Datei oder ein Programm. Das Etikett
klebt am Gehäuse, damit man vor Ort das Gerät findet, das die Seite im Provisioner zeigt.

## Entschieden (2026-12-27)

- **Zuerst Etiketten für Geräte.** Etiketten für Kabel und Dosen sind später eine Option, nicht
  Teil der ersten Stufe.
- **Nur Admins** drucken. Drucken ist eine Ansicht der Daten, die ein Admin ohnehin sieht, und
  schreibt nichts: kein Job, kein Eintrag in NetBox, keine Anfrage an das Backend.
- **Die Bandbreite kommt vom eingelegten Band.** Der Drucker meldet Band und Modell, der Dialog
  liest sie live aus, wie der cable-editor, und rechnet das Layout daraus.

## Ausgangslage im cable-editor

- Die Bibliothek ist `brady-web-sdk` (Git-Abhängigkeit, `https://git.panter.ch/open-source/brady-web-sdk-rs.git`,
  in `Cargo.lock` festgelegt), ein Rust-Wrapper um `@bradycorporation/brady-web-sdk`. Das JS-SDK
  spricht den Drucker über Web Bluetooth an und lädt sein Wasm und pdf.js relativ zu seinem
  `bundle.js`.
- `index.html` bindet es mit einer Import-Map (`"brady-web-sdk": "/brady-web-sdk/bundle.js"`) und
  einem `copy-dir` des npm-Pakets aus `node/node_modules`.
- `BradyProvider` liegt in `pages/mod.rs` über dem `BackdropViewer`, damit ein Dialog dem
  Druckerstatus folgt. `PrinterStatusBar` ist ein fester Balken unten, nur sichtbar, wenn der
  Browser Web Bluetooth kann (`is_supported_browser`).
- `PrintLabelButton` bekommt Textvarianten (`LabelText`), verbindet im Klick (Web Bluetooth
  verlangt eine Benutzergeste), wartet auf die Bandmeldung des Druckers
  (`wait_for_supply`, 10 s), öffnet den Dialog mit Vorschau und druckt dann
  (`print_all_offset`).
- Das Etikett wird in ein Canvas gezeichnet (Schrift Barlow, mit `index.html` geladen, schwarz
  auf weiss) und mit `image_from_canvas` an den Drucker gegeben. Die Höhe des Canvas ist die
  Breite der Druckzone, die Länge folgt dem Text.
- `LabelGeometry::from_status` rechnet aus dem Status: Breite des Bandes (`supply_width`), die
  Druckzone (`print_zone`), den Versatz quer zum Band, den Vorschub je Etikett und die Auflösung
  (`dots_per_inch`). M211 und M511 haben je eine feste Kopfbreite und der M211 einen anderen
  Vorschub, beides steht im SDK fest und ist im cable-editor nachgebaut. Stanzetiketten
  (`media_is_die_cut`) lehnt er ab, der Dialog meldet „Band nicht unterstützt“.

## Entwurf

### Was gedruckt wird

Ein Etikett je Gerät, in einer Zeile. Der Dialog bietet Textvarianten an (der cable-editor
nennt sie `LabelText`); die erste ist vorgewählt:

| Variante | Text | Quelle |
|---|---|---|
| Name | `1og-sw2` | `DeviceAccess.name` |
| Name und Ort | `1og-sw2 – Berg 1654, Keller` | Name, Site und der Pfad des Standorts in NetBox (`Device.location`) |
| Name und Adresse | `1og-sw2 – 172.17.1.21` | Name und die Verwaltungsadresse (`managementAddress`) |

Weitere Varianten (Seriennummer, ein QR-Code mit dem Link auf die Geräteseite) sind möglich,
aber nicht Teil der ersten Stufe. Der Kabeldurchmesser des cable-editors entfällt (`diameter` aus):
das Etikett klebt flach, die Schrift ist so gross, wie die Druckzone erlaubt (80 % der Breite).

Welche Felder die Geräteseite schon abfragt und welche fehlen: `name`, `site`,
`managementAddress` und `serial` hat `DeviceAccess` im Schema; der Standort ist im Backend da
(`DeviceAccess::location_id`, `Topology::locations`), fehlt aber als Feld und kommt dazu, bevor
die zweite Variante geht.

### Live lesen

Das Layout hängt vom Band im Drucker, nicht von einer Einstellung:

- Beim Klick auf „Etikett drucken“ verbindet sich der Dialog, wartet auf die Meldung des Bandes
  und baut daraus die Geometrie (`LabelGeometry`). Das ist dieselbe Rechnung wie im cable-editor,
  samt Kopfbreite und Vorschub je Modell.
- Solange der Dialog offen ist, folgt er dem Status: Wechselt der Admin die Kassette, ändern
  sich Vorschau, Länge und Schrifthöhe, ohne dass der Dialog schliesst. Ist kein Band eingelegt,
  das Band nicht unterstützt (Stanzetikett) oder der Drucker getrennt, zeigt er das statt der
  Vorschau und sperrt „Etikett drucken“.
- Die Vorschau nennt die Länge in Millimetern und den Vorschub, wie im cable-editor.
- Die Statusleiste zeigt Drucker, Band und Akku (`printer_name`, `supply_name`,
  `battery_level_percentage`) und hat „Etikettendrucker verbinden“ und „trennen“.

### Wo im Frontend

- **Gerätekopf** (`components/device/head.rs`): „Etikett drucken“ im Menü „Weitere Aktionen“ der
  Geräteseite, neben „Neu laden“ und „Umbenennen“. Der Knopf erscheint nur, wo der Browser
  Web Bluetooth kann (`use_printer_supported`).
- **Geräteliste einer Site** (`components/site/device_row.rs`): ein kompakter Knopf je Zeile, mit
  Symbol und Namen als `title`/`aria_label` (siehe `docs/ui.md`).
- **Seitenrahmen** (`app.rs`, `components/frame`): `BradyProvider` um das, was `BackdropViewer`
  enthält, und `PrinterStatusBar` unten, über dem Seiteninhalt (der cable-editor setzt einen
  Abstandshalter darunter).
- Nur Admins: die Seiten sind schon die der Admins (`app::RoleGate`); die Anwohner-Seiten haben
  den Knopf nicht und die Statusleiste nicht.

### Aufbau des Codes

Das Etikett, die Geometrie und der Status sind reines Rechnen und bleiben von der Oberfläche
getrennt, damit sie sich testen und später mit dem cable-editor teilen lassen:

- `components/label_printer/layout.rs`: `LabelGeometry`, `text_layout`, die Rechnung aus dem Status
  (ohne `web_sys`).
- `components/label_printer/render.rs`: Canvas und Schrift (braucht den Browser).
- `components/label_printer/dialog.rs`, `status_bar.rs`, `button.rs`: Yew.

Der cable-editor hat das in einer Datei (601 Zeilen), mit `FormDialog`, `IconButton` und
`FrontendError`. Hier sind es die Gegenstücke des Provisioners (`widgets::dialog::Dialog`, die
Fehler der Seiten); die Texte kommen nach `i18n` wie die anderen Oberflächentexte. Ein
gemeinsamer Crate für beide Projekte lohnt sich erst, wenn der Code hier steht und beide ihn
brauchen.

### Build und Betrieb

- `frontend/Cargo.toml`: `brady-web-sdk` als Git-Abhängigkeit, im `Cargo.lock` festgelegt; crane
  holt sie wie `mikrotik-model` und braucht Zugriff auf `git.panter.ch`.
- `frontend/node/package.json`: `@bradycorporation/brady-web-sdk`; danach braucht `flake.nix` den
  neuen `npmDeps`-Hash (`CLAUDE.md`, „Build“).
- `frontend/index.html`: Import-Map, `copy-dir` des `dist`-Ordners des SDKs nach `brady-web-sdk`
  und die Schrift Barlow (im cable-editor mitgeliefert).
- Web Bluetooth läuft nur in Chromium-Browsern (Chrome, Edge, auf Android), nicht in Firefox und
  Safari, auch nicht auf iOS, und nur über HTTPS. Der Provisioner läuft hinter HTTPS, ausserhalb
  davon fehlt der Knopf einfach.
- Der Dialog braucht keine Rechte am Backend und keine neue Anfrage; nur die Felder, die er
  zeigt, kommen aus der Geräteabfrage.

### Tests

- Reine Rechnung (`layout.rs`): Breite aus Band und Kopf, Versatz, Schrifthöhe und Anzahl
  Kopien, für M211 (der Drucker im Einsatz) und M511, mit und ohne Druckzone, Stanzetikett abgelehnt. Native Tests wie
  die der Netz-Karte (`cargo test -p frontend --bin frontend`).
- Der Druck selbst braucht einen Drucker und einen Browser mit Bluetooth und ist in der Sandbox
  nicht zu prüfen; die Vorschau im Browser mit einem Drucker ist die Abnahme.

## Später (Option)

- **Kabel:** zwei Etiketten je Kabel, eines je Ende mit der Gegenstelle (`InterfaceRow.far_ends`),
  mit Kabeldurchmesser wie im cable-editor (der Text wiederholt sich rund ums Kabel).
- **Ports:** der Portname mit Gegenstelle in den Zeilen der Schnittstellenansicht.
- **Dosen:** der Name der Dose in der Ansicht der Anwohner und der Admins.
- **Mehrere Etiketten auf einmal:** alle Ports eines Switches; das SDK druckt eine Liste von
  Bildern.
- **Nach „Neues Gerät anschliessen“:** das Etikett des neuen Geräts im letzten Schritt des Helpers.
- **Anwohner:** nur wenn gewünscht; dann eine eigene Entscheidung über Rechte und Texte.

## Schritte

1. Abhängigkeit, Import-Map, `BradyProvider`, `PrinterStatusBar`; die Rechnung (`layout.rs`) mit
   Tests.
2. Dialog mit Vorschau und der Knopf im Gerätekopf mit der Variante „Name“.
3. Die Varianten „Name und Ort“ (Feld `location` im Schema) und „Name und Adresse“; der Knopf in
   der Geräteliste einer Site.
4. Doku (`docs/device-page.md`, `docs/ui.md`), Eintrag in `docs/done.md`.

## Drucker

Im Einsatz ist ein M211 (2026-12-27): Kopfbreite 0,63 Zoll, 203 dpi, Vorschub 0,87 Zoll (etwa
22 mm) je Etikett. Das Layout liest Modell, Band und Auflösung weiter aus dem Status; der M211 ist
der Fall, der zuerst stimmen muss, und auf ihn sind Tests und Abnahme ausgerichtet. Bei ihm geht
je Etikett ein Stück Band für den Vorschub verloren, die Vorschau nennt es („+22 mm Vorschub“),
und kurze Etiketten kosten dadurch verhältnismässig viel Band: ein Grund, mehrere Etiketten
später in einem Druck zu schicken. Die Schrift ist auf 203 dpi gezeichnet, dafür taugen die
geraden Formen von Barlow. Ein anderes Modell fiele auf die Vorgaben des cable-editors zurück
(Kopf gleich Band, 0,125 Zoll Vorschub), die für M610 und M710 ungeprüft sind.

## Offen

- Ob `git.panter.ch` aus der CI erreichbar ist, ist nicht geprüft.
