# Board-Profile in NetBox

Stand: Entwurf (2026-12-21); Schritt 1 gebaut für Ethernet-Ports und Switch-Chips (siehe „Schritte“). Aufgabe C25 in [todo.md](../todo.md).

## Ziel

Ein neues Board soll **ohne Änderung am Code und ohne neuen Build** hinzukommen: Heute braucht jedes
neue Gerät einen Eintrag in `device::ros::hw_facts` (Ports, Radios, Switch-Chips, PoE-Gruppen,
Funkpaket) und einen Release; ein unbekanntes Board erzeugt „Keine Konfiguration erzeugt“. Die
Beschreibung der Hardware gehört zum Device Type in NetBox, der Code behält, was er daraus macht.

### Wer schreibt: nur der Provisioner

Das Profil **liegt** in NetBox, wird aber **nur über den Provisioner bearbeitet**, nie von Hand in
NetBox (festgelegt 2026-12-21). Folgen:

- Die Custom Fields sind in der NetBox-Oberfläche nicht editierbar (`ui_editable` auf „nein“ oder
  „versteckt“); der Provisioner schreibt über die API mit seinem Token. NetBox ist Speicher und
  Verteilung (jede Instanz sieht dasselbe Profil, Sicherung und Verlauf kommen mit), nicht der
  Editor.
- Der Provisioner prüft vor dem Schreiben (Schema, Namen, Wertebereiche); ein ungültiges Profil
  gelangt nicht nach NetBox. Ein von Hand verändertes erkennt der Befund „Profil ungültig“.
- Der Weg ins Profil ist „Board erfassen“ (am Gerät gelesen) und danach ein Formular im
  Provisioner für das, was man nicht lesen kann (Chip-Fähigkeiten, PoE-Grenzen), jeweils mit
  Vorschau und Bestätigung wie die übrigen Helper.

## Heute

`hw_facts.rs` (rund 870 Zeilen) mischt dreierlei:

1. **Ports und Radios** eines Boards: Namen, Speeds, l2mtu, PoE-out (`build_ethernet_ports`,
   `build_wireless_ports`, `build_w60g_ports`). Der Generator braucht sie, damit sein Soll-Zustand
   genau das ist, was RouterOS meldet, sonst wird der Diff nie leer. Das meiste davon ist am
   Gerät **lesbar** (`/interface/ethernet/print`, `/interface/wifi/radio/print`,
   `/interface/wireless/print`); bei RB5009, wAP ax und hAP lite musste es geraten werden, bis ein
   Gerät es bestätigte.
2. **Was RouterOS nicht verrät:** die Fähigkeiten der Switch-Chips (aus dem Handbuch,
   `SwitchChip`), PoE-Grenzen (Produktseiten, `poe_groups`), welches Funkpaket ein Board braucht
   (`radio_package`), ob ein wAP ac beide Stacks fährt (`runs_wireless`).
3. **Namen:** Wie NetBox ein Board nennt gegenüber dem, was RouterOS meldet (`BOARD_ALIASES`).

## Entwurf

### Wo

Am **Device Type** in NetBox, als Custom Fields (`dcim.devicetype`), von der Topologie mitgelesen
(`fetch_topology.rs`, wie die übrigen Custom Fields in `netbox/mod.rs`). Der Generator nimmt das
Profil des Device Types des Geräts, nicht das Board, das es meldet: Es braucht kein Gerät, die
Vorschau, die Tests und der Export funktionieren damit auch ohne eines.

| Feld | Art | Inhalt |
|---|---|---|
| `hw_features` | Mehrfachauswahl (Choice Set) | Fähigkeiten, siehe unten |
| `hw_profile` | JSON | Ports, Radios, Chips mit ihren Ports, PoE-Gruppen, `schema` (Version) |
| `routerboard_models` | Text-Liste | die Namen, die `/system/routerboard` meldet (`RB941-2nD`, `941-2nD`); ersetzt `BOARD_ALIASES` und den Vergleich mit dem NetBox-`model` |

**Die Ports kommen aus den Interface Templates** des Device Types (festgelegt 2026-12-21): Ohne sie
lassen sich Verbindungen und IP-Adressen nicht dokumentieren, der Device Type hat sie also ohnehin.
Namen, Typ und PoE-Modus liest der Provisioner von dort. Das Profil trägt nur, was NetBox nicht
kennt: l2mtu und `advertise` je Portgruppe, Chip mit seinen Ports, Radios, PoE-Grenzen. Es
verweist auf die Templates über deren Namen (Muster wie `ether1-5`), nicht über eine zweite
Portliste. Da Interface Templates nicht in jeder NetBox-Version Custom Fields tragen, liegen diese
Werte im `hw_profile` des Device Types.

**Der Device Type selbst bleibt Handarbeit** (Import aus der NetBox-Bibliothek oder von Hand, mit
Interface Templates). Der Provisioner legt keinen an; er **ergänzt** ihn um die Hardware-Fakten
für sich. Automatisch, was am Gerät oder in den Templates steht; von Hand, was bleibt.

### Grundsatz: NetBox beschreibt, der Code entscheidet

| im Code | in NetBox |
|---|---|
| wie VLANs und Bridges je nach Fähigkeit erzeugt werden (`into_one_bridge`, `switch_table.rs`, `l3hw.rs`) | welche Fähigkeiten ein Board hat |
| Besonderheiten von RouterOS (versteckte Felder, Felder, die es nicht löschen lässt) | nichts davon |
| was bei RouterOS-Version X anders ist | nichts davon (hängt an der Version, nicht am Board) |
| was jeder Wert von `hw_features` bedeutet | der Wert selbst (an oder aus) |
| der Rückfall bei unbekannten oder fehlenden Daten | das Profil |

Ein NetBox-Wert wählt aus, was der Code kann; er erfindet nichts. Eine Fähigkeit ohne Weg im Code
bleibt wirkungslos, bis jemand ihn baut.

### Fähigkeiten, die den Code nie ungültig machen

`hw_features` beschreibt, **was die Hardware tut**, nicht was der Code damit macht, etwa
`vlan-filtering-offload`, `igmp-snooping-offload`, `l3-offload`, `multi-bridge-offload`,
`vlans-in-switch-table`. Damit künftige Funktionen im Code keine NetBox-Daten ungültig machen:

- **Nur hinzufügen:** Eine neue Fähigkeit ist ein neuer Wert der Choice Set. Bestehende Device
  Types bleiben gültig; ein fehlender Wert heisst „kann es nicht“.
- **Unbekanntes ignorieren:** Der Code liest, was er kennt. Ein unbekannter Wert und ein
  unbekanntes JSON-Feld sind kein Fehler (kein `deny_unknown_fields`, ein Feature-Wert, den eine
  spätere Version nicht mehr kennt, schadet nicht).
- **Der Standard ist „nicht vorhanden“:** Eine fehlende Fähigkeit ergibt eine korrekte, aber
  langsamere Konfiguration (zwei Bridges statt einer, die CPU bridgt). Eine zu Unrecht
  angenommene ergäbe eine kaputte. Wo etwas fehlt, ist die Richtung des Fehlers die sichere.
- **Ein Befund sagt, was fehlt:** „Device Type ohne Profil“, „Profil ungültig“ (am Device Type, bevor
  jemand anwendet), „Fähigkeit nicht angegeben, die der Code seit Version X auswertet“.
- **Die Bedeutung eines Werts nie ändern:** Ändert sie sich, bekommt er einen neuen Namen.
- **Mehrere Chips pro Board:** `hw_profile` führt die Chips als Liste mit ihren Ports (der CRS354
  hat `ether49` an einem eigenen Chip); die Fähigkeiten gelten je Chip.

### Eigenheiten des Berichts lesen, Fähigkeiten eintragen

Ob ein Port `power-cycle-ping-enabled`, `poe-voltage` oder `bandwidth` meldet (heute
`PoeOut::PowerCycle`/`PowerControl`, von Hand), ist keine Fähigkeit, sondern eine Eigenheit der
gemeldeten Felder; sie wird besser **vom Gerät gelesen** als beschrieben. Was man nicht lesen kann
(Chip-Handbuch, PoE-Grenzen), trägt man ein.

### „Board erfassen“

Ein Helper (wie `helper::loopback` und die anderen, mit Vorschau und Bestätigung): liest an einem
laufenden Gerät `/system/routerboard`, die Ethernet-, WLAN-/WiFi- und W60G-Tabellen,
`/interface/ethernet/switch` und die PoE-Tabelle, bildet daraus das Profil und schreibt es in die
Felder des Device Types (ein Schritt des `NetboxPlan`, rückgängig wie die übrigen). Ein unbekanntes
Board bietet ihn an, statt „Keine Konfiguration erzeugt“ zu melden. Das ist heute der Handweg beim
hAP lite; er hätte die geratenen l2mtu-Werte vermieden.

### Beispiel: ein RB750GL als Device Type ergänzen

Ziel (2026-12-21): Der Provisioner kann einen **von Hand angelegten** Device Type RB750GL um seine
Hardware-Fakten ergänzen.

| Fakt | Quelle | Wie |
|---|---|---|
| Portnamen, Typ (1000base-t), PoE-in an ether1 | Interface Templates | automatisch gelesen |
| Name, den RouterOS meldet (`RB750GL`) | `/system/routerboard` | automatisch, vom Gerät |
| l2mtu, Speed (`advertise`) je Portgruppe | `/interface/ethernet/print detail` | automatisch, vom Gerät |
| Chip und seine Ports (Atheros-8327) | `/interface/ethernet/switch/print` | automatisch; die Familie wird einer bekannten zugeordnet |
| Fähigkeiten des Chips (VLAN-Filter-Offload usw.) | `hw_features` | automatisch, **wenn** der Chip bekannt ist; sonst von Hand im Formular |
| PoE-Grenzen, Funkpaket, Radios | Produktseite | von Hand (Radios und Paket automatisch, soweit lesbar) |

Ablauf: Der Provisioner findet für das Gerät kein Profil, der Befund „Device Type ohne Profil“
bietet „Board erfassen“ an. Der Helper liest, gleicht die gelesenen Ports mit den Interface
Templates ab (fehlt eines oder weicht der Name ab, ist das ein Befund an dieser Stelle, vor
jedem Apply), zeigt die Vorschau mit Lücken markiert, nimmt Handeingaben für die Lücken entgegen
und schreibt erst dann. Ohne Gerät (Device Type noch ohne Instanz) gibt es nur die Handeingabe
und die Templates.

### Beispiel für das Profil (Entwurf, kein festgelegtes Format)

```json
{
  "schema": 1,
  "routerboard_models": ["RB941-2nD", "941-2nD"],
  "ethernet": [
    { "name": "ether", "count": 4, "advertise": "100m", "l2mtu": 1598 }
  ],
  "radios": [
    { "stack": "wireless", "name": "wlan1", "l2mtu": 1600 }
  ],
  "chips": [
    { "family": "atheros8227", "ports": "ether1-4", "features": [] }
  ]
}
```

l2mtu der Ports am Gerät bestätigt (2026-12-21), der des Radios noch nicht.

## Schritte

1. **Schema und Lesen:** Felder am Device Type, `hw_profile` lesen und prüfen; erst NetBox, dann
   der eingebaute Stand in `hw_facts.rs`, sonst die Meldung wie heute (ein Board fehlt nie
   mehr als bisher). **Gebaut (2026-12-21)** für Ethernet-Ports, Switch-Chips,
   Funkpaket (`radio_package`, `runs_wireless`), Radios (`wireless`, `w60g`) und PoE-Gruppen
   (`hw_facts/profile.rs`, `DeviceAccess::hw_profile`, Fehler `BOARD_PROFILE_INVALID`); überall,
   wo der Code das Board nach dem Modell fragte, fragt er zuerst das Profil. Noch nicht:
   `hw_features`, `routerboard_models`, der Abgleich mit den Interface Templates.
2. **Befund und Export:** „Profil ungültig“/„fehlt“ am Device Type; die vorhandenen etwa 40 Boards
   aus `hw_facts.rs` einmal als JSON ausgeben und in NetBox eintragen. **Befunde gebaut
   (2026-12-21)**: `DeviceTypeWithoutProfile` (RouterOS-Gerät, Device Type ohne Profil und ohne
   Tabelleneintrag) und `BoardProfileInvalid`, beide Fehler am Gerät; der Hinweis nennt „Board
   erfassen“; der Knopf dazu steht im Schritt „Was fehlt noch“ der Geräteseite
   (`ActionHelper::BoardProfile`, vor der Loopback, 2026-12-22). **Export gebaut (2026-12-22)**: `hw_facts::table_profile`
   baut aus den eigenen Funktionen der Tabelle das Profil jedes ihrer 31 Boards mit Ports (Test:
   jedes Profil gibt Ports, Chips, Funkpaket, Radios und PoE-Gruppen genau so zurück wie die
   Tabelle; ein Test hält die Liste `BOARDS` vollständig), und `cargo run -p backend --example
   export_board_profiles` setzt sie an die Device Types, deren `model` das Board ist (auch unter
   den Namen von `BOARD_ALIASES`). Ohne `--write` zeigt er nur, was er täte; ein Device Type mit
   Profil behält es, einer mit uneindeutigem Namen wird ausgelassen (`--json` gibt die Profile
   aus). Im Lab gegen NetBox gelaufen (2026-12-22): sieben Device Types, danach bei allen Lab-Geräten der
   Diff wie vorher. `routerboard_models` (die Namen, die RouterOS meldet) steht im `hw_profile`,
   nicht in einem Feld für sich, wie im Beispielprofil unten: der Export schreibt sie, „Board
   erfassen“ ergänzt sie, die Geräteseite vergleicht damit das gemeldete Board. Die Fähigkeiten
   (`hw_features`) sind `features` eines Chips der Familie `other` im Profil, ebenfalls ohne neues
   Feld: „Board erfassen“ legt einen unbekannten Chip so an (er lagert nichts aus) und das
   Formular wählt, was er kann.
3. **„Board erfassen“** als Helper. **Gebaut (2026-12-21)** für Ethernet-Ports und Switch-Chips
   (`helper/board_profile.rs`, `hw_facts/capture.rs`): Menü „Weitere Aktionen“ der Geräteseite,
   liest `/interface/ethernet` und `/interface/ethernet/switch`, zeigt das Profil als Schritt des
   Plans und schreibt es an den Device Type (`dcim/device-types/<id>`, Feld `hw_profile`),
   rückgängig wie die übrigen Helper. Er liest auch die installierten Pakete und die Funkmodule
   (`/interface/wireless`, `/interface/wifi/radio`, `/interface/w60g`, je nach Paket) und leitet
   Funkpaket und Radios ab. Von Hand (im Formular des Helpers, Stand 2026-12-22) bleiben: die PoE-Grenzen (stehen nur auf der Produktseite),
   der Antennengewinn eines Richtfunk-Boards, `runs_wireless` (ein wAP ac läuft mit einem Paket
   zur Zeit, das Gerät sagt es nicht). Das Profil muss die Ports des Geräts genau
   wiedergeben (geprüft: erzeugte gegen gelesene Namen in Reihenfolge); was nicht geht (ein
   unbekannter Chip, Ports wie `qsfpplus1-1`) steht im Plan unter „von Hand zu ergänzen“ oder
   bricht ab. Der Abgleich mit den Interface Templates (2026-12-22): ein Port ohne Template, ein
   Template ohne Port und ein Device Type ohne Templates stehen im Plan unter „noch offen“; sie
   verhindern das Schreiben nicht.
4. **Aufräumen:** `hw_facts.rs` auf das verkleinern, was NetBox nicht tragen kann, `BOARD_ALIASES`
   entfällt.

## Offen

- Abgleich Templates gegen gelesene Ports: Wie streng (Name, Typ, Anzahl)? Und lassen sich
  Portgruppen aus den Templates ableiten, ohne dass das Muster im JSON geraten wird?
- Die gut 15 Aufrufstellen, die heute das Board (`model`) als Bytes nehmen (`cfg.rs`, `ros/mod.rs`,
  `netinstall.rs`, `findings.rs`, `poe.rs`), bekommen das Profil des Device Types; wo nur ein
  Board ohne Gerät da ist (Netinstall: das Gerät ist noch nicht in NetBox), bleibt der Rückfall.
- Wer pflegt das Profil, wenn eine neue Firmware andere Werte meldet (`PORTS_MOVED` beim CRS326
  r2)? „Board erfassen“ liest den Stand einer Firmware, nicht eine Eigenschaft des Boards.
- Berechtigungen: Wer im NetBox das Profil ändern darf, ändert, was auf ein Gerät angewendet wird.
