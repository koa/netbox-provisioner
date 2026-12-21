# Board-Profile in NetBox

Stand: Entwurf (2026-12-21), nichts gebaut. Aufgabe C25 in [todo.md](../todo.md).

## Ziel

Ein neues Board soll **ohne Änderung am Code und ohne neuen Build** hinzukommen: Heute braucht jedes
neue Gerät einen Eintrag in `device::ros::hw_facts` (Ports, Radios, Switch-Chips, PoE-Gruppen,
Funkpaket) und einen Release; ein unbekanntes Board erzeugt „Keine Konfiguration erzeugt“. Die
Beschreibung der Hardware gehört zum Device Type in NetBox, der Code behält, was er daraus macht.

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

Ob die Ports aus den Interface Templates des Device Types kommen können (Namen, Typen, PoE-Modus
hat NetBox schon) und das Profil nur trägt, was NetBox nicht kennt (l2mtu, `advertise`, Chip,
Radios), ist zu prüfen: Interface Templates tragen nicht in jeder NetBox-Version Custom Fields.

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

### Beispiel (Entwurf, kein festgelegtes Format)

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
   mehr als bisher).
2. **Befund und Export:** „Profil ungültig“/„fehlt“ am Device Type; die vorhandenen etwa 40 Boards
   aus `hw_facts.rs` einmal als JSON ausgeben und in NetBox eintragen.
3. **„Board erfassen“** als Helper.
4. **Aufräumen:** `hw_facts.rs` auf das verkleinern, was NetBox nicht tragen kann, `BOARD_ALIASES`
   entfällt.

## Offen

- Interface Templates oder alles im JSON: Tragen sie Custom Fields (NetBox 4.7.3 im Lab prüfen)?
- Die gut 15 Aufrufstellen, die heute das Board (`model`) als Bytes nehmen (`cfg.rs`, `ros/mod.rs`,
  `netinstall.rs`, `findings.rs`, `poe.rs`), bekommen das Profil des Device Types; wo nur ein
  Board ohne Gerät da ist (Netinstall: das Gerät ist noch nicht in NetBox), bleibt der Rückfall.
- Wer pflegt das Profil, wenn eine neue Firmware andere Werte meldet (`PORTS_MOVED` beim CRS326
  r2)? „Board erfassen“ liest den Stand einer Firmware, nicht eine Eigenschaft des Boards.
- Berechtigungen: Wer im NetBox das Profil ändern darf, ändert, was auf ein Gerät angewendet wird.
