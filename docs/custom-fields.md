# Custom Fields in NetBox

Der Provisioner liest dreizehn Custom Fields und schreibt zwei (`provisioner_job`, `map_position`). Alle sind optional: Ein Feld, das in NetBox fehlt oder
leer ist, schaltet nur die jeweilige Funktion ab, die Generierung bricht deswegen nicht ab. Wo ein
leeres Feld trotzdem zu einem Fehler führt, steht es unten beim Feld.

Gelesen werden sie über `custom_field_data` (bei Wireless LAN Groups `custom_fields`) per Namen,
siehe das `JSON`-Struct in `backend/src/netbox/mod.rs`. Wie die Objekte drumherum modelliert
werden, beschreibt [netbox-modeling.md](netbox-modeling.md).

## Übersicht

| Name                   | Objekt-Typ         | NetBox-Typ                      | Wofür                                       |
|------------------------|--------------------|---------------------------------|---------------------------------------------|
| `mikrotik_credentials` | Tenant             | Text                            | Zugangsdaten für die Geräte des Tenants     |
| `wlan_group`           | Device             | Object → Wireless LAN Group     | Gerät ist Access Point dieser WLAN-Gruppe   |
| `propagate_default_route` | Device          | Boolean                         | OSPF gibt die Default-Route des Geräts weiter |
| `map_position`         | Device             | JSON                             | Position auf der Netz-Karte, von dort publiziert |
| `watchdog_target`      | Device             | Text (mit Regex)                | was der Ping-Watchdog überwacht             |
| `auto_rollout`         | Site, Device       | Boolean                         | Änderungen automatisch ausrollen (Gerät: `false` nimmt es aus) |
| `vpn_hub`              | Device             | Integer                         | Eignung als VPN-Hub, je höher, desto besser |
| `controller`           | Wireless LAN Group | Object → Device                 | CAPsMAN-Controller der Gruppe               |
| `wlan_mgmt`            | Wireless LAN Group | Object → VLAN                   | Management-VLAN der Gruppe                  |
| `vxlan_vni`            | VLAN Group         | Integer                         | VLANs der Gruppe über VXLAN verbinden       |
| `dhcp_lease_time`      | Prefix             | Integer                         | Lease-Zeit des DHCP-Servers im Netz (s)     |
| `guest_access`         | Prefix             | Multiple objects → Prefix       | Netze, die die Gäste erreichen              |
| `protected_access`     | Prefix             | Multiple objects → Prefix       | Netze, die das geschützte Netz erreichen    |
| `bgp_groups`           | Prefix, Tunnel     | Multiple selection              | BGP-Gruppen eines Prefixes, die ein Tunnel trägt |
| `endpoint`             | Tunnel Termination | Text                            | Name, unter dem ein Tunnel-Ende erreichbar ist |
| `bgp_remote_asn`       | Tunnel Termination | Integer                         | ASN einer Gegenstelle ausserhalb NetBox     |
| `rf_country`           | Wireless Link      | Text                            | Land einer Funkbrücke übersteuern           |
| `rf_frequency_mode`    | Wireless Link      | Selection                       | Frequency Mode einer Funkbrücke übersteuern |
| `hw_profile`           | Device Type        | JSON                            | Ports und Switch-Chips des Boards, vom Provisioner geschrieben |
| `geo_path`             | Circuit            | JSON                            | Verlauf im Gelände, vom cable-editor geschrieben (Landkarte) |
| `provisioner_job`      | Journal Entry      | JSON                            | Stand eines Jobs, vom Provisioner geschrieben |

## Anlegen

### Per Import

[`netbox-import/`](netbox-import/) enthält alle Definitionen als YAML zum Importieren. Ein Feld,
das es in NetBox schon gibt, lässt den ganzen Import scheitern; dessen Abschnitt (von `---` bis
zum nächsten `---`) vorher aus der Datei löschen.

1. **Customization → Custom Field Choice Sets → Import**, Format YAML, Inhalt von
   `1-custom-field-choice-sets.yaml`.
2. **Customization → Custom Fields → Import**, Format YAML, Inhalt von `2-custom-fields.yaml`.

### Von Hand

In NetBox unter **Customization → Custom Fields → Add**:

- **Object types:** der Objekt-Typ aus der Tabelle (z.B. `Tenancy > Tenant`).
- **Name:** genau wie in der Tabelle, klein geschrieben, mit Unterstrich. Der Provisioner findet
  das Feld nur über diesen Namen. Das **Label** ist frei.
- **Type:** wie in der Tabelle. Bei *Object* zusätzlich das **Related object type**.
- **Required:** nein. Sonst verlangt NetBox den Wert an jedem Objekt dieses Typs.

Für `rf_frequency_mode` und `bgp_groups` zuerst unter **Customization → Custom Field Choice
Sets** eine Choice Set anlegen (siehe unten) und sie beim Feld auswählen.

## Die Felder im Einzelnen

### `mikrotik_credentials` (Tenant, Text)

Der Name eines Zugangsdaten-Eintrags in der Provisioner-Konfiguration (`config.yaml`, Abschnitt
`settings.mikrotik_credentials`). Das Passwort selbst steht nie in NetBox.

```yaml
settings:
  mikrotik_credentials:
    standort-berg:
      user: provisioner     # optional, Standard: admin
      password: "..."
```

Am Tenant steht dann `standort-berg`. Für ein Gerät sucht der Provisioner den Tenant in dieser
Reihenfolge: Tenant des Geräts, dann der Location, dann der Site. Der erste mit gesetztem Feld
gewinnt. Ohne einen solchen Tenant ist das Gerät nicht erreichbar; im Frontend lassen sich dann
Zugangsdaten von Hand eingeben.

### `wlan_group` (Device, Object → Wireless LAN Group)

Nur bei Access Points: die WLAN-Gruppe, deren WLANs das Gerät ausstrahlt. Ein Gerät mit
`wlan_group` bekommt die CAP-Konfiguration, auch wenn es kein AP ist. Ein Switch, der nur Ports im
WLAN-Netz hat, braucht das Feld deshalb nicht; ihm reicht das VLAN an den Ports.

### `propagate_default_route` (Device, Boolean)

Nur am Router mit dem Uplink ins Internet (in der Regel der mit `nat`): Sein OSPF gibt die
Default-Route weiter, die er selbst hat (vom DHCP-Client des Uplinks oder eine statische), sobald
sie installiert ist (`originate-default=if-installed`). Alle anderen Geräte, auch bei leerem Feld,
bekommen `originate-default=never`: Hat ein Gerät einen Uplink in ein anderes Netz (z.B. ein Lab
mit Uplink ins produktive Netz), ginge dessen Default-Route sonst über OSPF in dieses Netz zurück
und zöge dort den Verkehr an. Andere statische Routen verteilt OSPF weiterhin
(`redistribute=connected,static,bgp`).

Achtung beim Umstellen: Ein Router, der bisher eine Default-Route verteilt hat, hört damit beim
nächsten Anwenden auf, solange das Feld nicht gesetzt ist.

### `map_position` (Device, JSON)

Die Position des Geräts auf der Netz-Karte (`docs/network-map.md`), `{"x": …, "y": …}`
in Pixeln der SVG-Karte. Von Hand nichts eintragen: Ein Admin „publiziert“ die Anordnung aus der
Karte heraus (Mutation `publishLayout`, `allow_netbox_write`), das Feld ist nur deren Ziel. Ohne
Wert legt die Karte das Gerät selbst an (kräftebasiertes Layout).

### `watchdog_target` (Device, Text)

Was der Ping-Watchdog des Geräts überwacht ([Watchdog](watchdog.md)): leer seinen Parent auf dem
Weg zu einer Wurzel (wie ohne das Feld), `none` nichts, sonst die eingetragene IPv4. Für
Sonderfälle: ein Router ohne OSPF-Weg zu einer Wurzel (Befund `NoWayToRoot`), oder einer, der
einen anderen Nachbarn überwachen soll. Eine feste Adresse gilt auch, wo die PoE-Regel sonst
nichts überwachen liesse; ein Update ihres Geräts setzt den Watchdog aus wie den eines Kindes.
Anderes als leer, `none` oder eine IPv4 ist der Befund `WatchdogTargetInvalid` (Fehler), der
Watchdog überwacht dann wie ohne das Feld. Damit es nicht so weit kommt, beim Anlegen die
**Validation regex** setzen:

```
^(none|((25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])\.){3}(25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9]))$
```

### `auto_rollout` (Site und Device, Boolean)

Ein Feld für beide Objekt-Typen. An der Site: Die RouterOS-Geräte der Site bekommen, was sich in
NetBox ändert, ohne Anwenden von Hand ([Automatisches Rollout](auto-rollout.md)). Am Gerät: `false` nimmt es in einer solchen
Site aus, es bleibt beim Anwenden von Hand; leer oder `true` folgt der Site. Nur Admins setzen es.

### `controller` (Wireless LAN Group, Object → Device)

Das Gerät, das als CAPsMAN-Controller die WLANs der Gruppe verteilt. **Pflicht** für eine
WLAN-Gruppe: eine Gruppe ohne `controller` ignoriert der Provisioner komplett, samt ihren WLANs.
Pro Controller nur **eine** Gruppe; ist ein Gerät Controller mehrerer Gruppen, gewinnt eine
davon.

### `wlan_mgmt` (Wireless LAN Group, Object → VLAN)

Das VLAN, über das die Access Points der Gruppe ihren Controller erreichen. Optional.

### `vxlan_vni` (VLAN Group, Integer)

Die VNI des VXLAN, über das die VLANs dieser Gruppe zwischen Geräten getunnelt werden, z.B. `1`.
VLANs aus Gruppen ohne `vxlan_vni` bleiben lokal, auch wenn
sie auf mehreren Geräten vorkommen. Details: [VXLAN](netbox-modeling.md#vxlan).

### `dhcp_lease_time` (Prefix, Integer)

Die Lease-Zeit des DHCP-Servers für dieses Netz, in Sekunden, z.B. `120`. Leer oder `0` bleibt es
bei RouterOS' 30 min; hat ein Interface mehrere Netze mit `dhcp`, gilt die kürzeste. Gedacht für
Netze, deren Clients bei einem Ausfall schnell zu einem anderen Server wechseln sollen; der Helfer
„Funkbrücke“ setzt sie an den DHCP-Netzen einer Funkbrücke ohne RouterOS
([config-helper.md](config-helper.md#brückengeräte-ohne-routeros)). Details:
[IP-Adressen, Prefixe und DHCP](netbox-modeling.md#ip-adressen-prefixe-und-dhcp).

### `guest_access` (Prefix, Multiple objects → Prefix)

An einem Prefix mit dem Tag `guest`: die Netze, die seine Gäste erreichen, z.B. das Netz eines
Medienservers. Sonst erreichen sie intern nur die Services mit `guest` und die DNS-Server aus
`dns_servers`. Ohne das Tag wirkt das Feld nicht. Details:
[Interne Firewall](netbox-modeling.md#interne-firewall-gäste--und-geschützte-netze).

### `protected_access` (Prefix, Multiple objects → Prefix)

An einem Prefix mit dem Tag `protected`: die Netze, die es erreichen, z.B. das Admin-Netz,
mit seinem IPv4- und seinem IPv6-Prefix (das Feld nennt Prefixe; ein fehlendes sperrt diese
Familie aus, für `guest_access` ebenso).
Sonst kommen aus anderen internen Netzen nur Verbindungen zu den Services mit `protected` im
Netz herein. Ohne das Tag wirkt das Feld nicht.

### `endpoint` (Tunnel Termination, Text)

Der Name, unter dem ein Ende eines Tunnels erreichbar ist, wo seine Adresse dynamisch ist (ein
DDNS-Name, etwa von RouterOS' `/ip cloud`). NetBox' `outside_ip` nimmt nur eine feste Adresse.
Leer: Das Ende baut nur selbst auf (ein Standort hinter CGNAT). RouterOS löst den Namen eines
WireGuard-Peers neu auf, wenn die Adresse dahinter nicht mehr antwortet ([VPNs](vpn.md#geprüft)).
Ein WireGuard-Peer baut zu diesem Namen auf ([VPNs](vpn.md#wireguard-aus-netbox)).

### `bgp_remote_asn` (Tunnel Termination, Integer)

An der einen Termination eines Tunnels, dessen Gegenstelle ausserhalb NetBox liegt: die ASN der
Gegenstelle für die BGP-Sitzung ([VPNs](vpn.md#bgp-aus-netbox)). Ohne erzeugt das Gerät nicht
(`BGP_WITHOUT_ASN`), sobald der Tunnel BGP-Gruppen hat.

### `bgp_groups` (Prefix, Tunnel, Multiple selection)

Am Prefix die BGP-Gruppen, in denen es mit allem darin liegt; am Tunnel die Gruppen, deren
Prefixe seine BGP-Sitzung trägt: Mit einer Gruppe sprechen seine Enden BGP, beide filtern nach
den Gruppen ([VPNs](vpn.md#bgp-aus-netbox)). Choice Set `bgp_groups`, Werte frei (etwa
`intern`, `partner`); eine neue Gruppe ist ein neuer Wert der Choice Set.

### `vpn_hub` (Device, Integer)

Wie sehr ein Gerät als VPN-Hub taugt (Router und Internetanschluss: öffentliche Adresse,
Bandbreite), je höher, desto besser; leer: kein Hub. Ein Hub gibt über BGP weiter, was er
gelernt hat, die anderen nehmen seine Routen mit der Local Preference `100 + vpn_hub`; bei
WireGuard baut das Ende mit dem kleineren Wert auf ([VPNs](vpn.md#bgp-aus-netbox)).

### `rf_country` (Wireless Link, Text)

Übersteuert das Land einer [Funkbrücke](netbox-modeling.md#funkbrücke) für beide Enden. Ohne
dieses Feld nimmt jede Seite das Land aus der obersten Region ihrer Site (Slug = ISO-Code, z.B.
`ch` → `switzerland`). Gesetzt wird der RouterOS-Wert direkt eingetragen:

- 5 GHz: der Wert für `/interface/wireless country`, z.B. `switzerland` oder
  `etsi 5.5-5.7 outdoor`.
- 60 GHz: der Wert für `/interface/w60g region`, z.B. `eu` oder `no-region-set`.

Der Wert wird nicht geprüft; ein Tippfehler fällt erst beim Anwenden auf. Nötig ist das Feld
- für eine Strecke über eine Landesgrenze, weil sonst jede Seite ein anderes Land bekäme;
- für eine Site in einem Land, das der Provisioner nicht kennt (`UnknownCountry`; bekannt sind
  `ch`, `li`, `de`, `at`, `fr`, `it`);
- für eine Strecke, die bewusst außerhalb der Länderregeln läuft.

Hat die Site keine Region und ist `rf_country` leer, bricht die Generierung des Geräts ab
(`MissingCountry`).

### `rf_frequency_mode` (Wireless Link, Selection)

Übersteuert `/interface/wireless frequency-mode` für beide Enden einer 5-GHz-Funkbrücke. Leer
bedeutet `regulatory-domain`: RouterOS hält sich an die Kanäle und Sendeleistungen des Landes. Bei
60 GHz hat das Feld keine Wirkung.

Choice Set (**Customization → Custom Field Choice Sets → Add**), Werte und Labels gleich:

| Wert                | Wirkung                                                         |
|---------------------|-----------------------------------------------------------------|
| `regulatory-domain` | Länderregeln (wie leer)                                         |
| `manual-txpower`    | Kanäle des Landes, Sendeleistung ohne Begrenzung durch das Land |
| `superchannel`      | alle Kanäle der Hardware, keine Länderregeln                    |

Ein anderer Wert bricht die Generierung ab (`InvalidFrequencyMode`). Mit `manual-txpower` oder
`superchannel` sendet die Strecke in der Regel außerhalb des Zulässigen. Das ist für Ausnahmen
gedacht, nicht für den Normalfall.

Beispiel `hegglin-bachmann`: `rf_country` = `etsi 5.5-5.7 outdoor`, `rf_frequency_mode` =
`manual-txpower`.

### `provisioner_job` (Journal Entry, JSON)

Schreibt der Provisioner selbst, in jeden seiner Einträge im Journal eines Geräts
([Protokoll](protocol.md)): die Art des Jobs (`job`), wie er steht oder endete (`outcome`:
`Running`, `Done`, `Incomplete`, `Failed`, `Cancelled`, `Interrupted`), der Zustand, in dem er
ist oder endete (`state`, z.B. `SCRIPT_RUNNING`), was er auf dem Gerät lässt (`left`:
`ApplyFallback`, `UpdateFallback`, `WatchdogSafetyNet`) und wann der Eintrag geschrieben wurde
(`at`, Unix-Sekunden), welche dieser Arten der Job angefasst hat (`touched`), wer ihn gestartet
hat (`by`), der Lauf des Apply-Skripts, das er schrieb (`run`, so heissen seine Marken auf dem
Gerät), und bei einer Beobachtung ohne Job deren Befund (`observation`). Von Hand nichts
eintragen. Fehlt das Feld in NetBox, lehnt NetBox jeden
Eintrag ab, und jeder Job meldet „Eintrag im NetBox-Journal nicht geschrieben“.

### `geo_path` (Circuit, JSON)

Der Verlauf eines Circuits im Gelände, als GeoJSON-`LineString` in WGS 84 (`[Länge, Breite]`,
vom A- zum Z-Ende), etwa
`{"type": "LineString", "coordinates": [[8.84490, 47.43960], [8.84612, 47.44031]]}`. Von Hand
nichts eintragen: Der cable-editor schreibt ihn beim Sync aus den Trassen seiner Kabel
([circuit-geo-path.md](circuit-geo-path.md)). Die Landkarte (`docs/network-map.md`,
„Landkarte“) zeichnet eine Verbindung zwischen zwei Sites, deren Kabelweg durch den Circuit
geht, entlang dieses Verlaufs statt gerade. Fehlt das Feld oder ist der Wert kein `LineString`
aus mindestens zwei gültigen Punkten, bleibt die Linie gerade; die Generierung liest es nicht.

### `hw_profile` (Device Type, JSON)

Was der Provisioner von einem Board wissen muss, das `hw_facts.rs` nicht kennt: Ethernet-Ports
(Namen, Zahl, `l2mtu`, `advertise`, PoE-out) und Switch-Chips mit ihren Ports. Ein Device Type
mit Profil braucht keinen Eintrag im Code; das Profil geht dem eingebauten Stand vor.
**Das Feld wird vom Provisioner geschrieben, nicht von Hand** (im Import `ui_editable: "no"`):
auf der Geräteseite unter „Weitere Aktionen“ → „Board erfassen“, das den Device Type des Geräts
aus dem laufenden Gerät befüllt. Das Feld muss dafür in NetBox angelegt sein.
Ein ungültiges Profil wird nie benutzt: Die Konfiguration entsteht dann nicht, mit der
Meldung, was nicht stimmt. Felder und Werte, die diese Version nicht kennt, werden ignoriert.
Format und Entwurf: [Board-Profile](concepts/board-profiles.md).

```json
{
  "schema": 1,
  "ethernet": [
    { "name": "ether", "count": 5, "l2mtu": 1598,
      "advertise": ["10M-baseT-half", "10M-baseT-full", "100M-baseT-half",
                    "100M-baseT-full", "1G-baseT-half", "1G-baseT-full"] }
  ],
  "chips": [{ "family": "qca8337", "ports": "ether1-5" }]
}
```

Weitere Felder, alle optional (fehlt eines, hat das Board es nicht):

```json
{
  "routerboard_models": ["RB941-2nD", "941-2nD"],
  "radio_package": "wireless",
  "runs_wireless": false,
  "radios": [{ "stack": "wireless", "count": 1, "l2mtu": 1600 }],
  "poe_groups": [{ "ports": "2-5", "low": 2000, "high": 2000 }]
}
```

`routerboard_models`: die Namen, die `/system/routerboard` für das Board meldet (Gross- und
Kleinschreibung, Leerzeichen und ein führendes `RB` zählen nicht). Mit ihnen warnt die Geräteseite
nicht, wenn das `model` des Device Types anders heisst als das gemeldete Board („hAP lite“ für
`RB941-2nD`); fehlen sie, ist das `model` das Board. „Board erfassen“ trägt das gemeldete Modell
ein und behält die vorhandenen Namen.

`radio_package` ist `wireless`, `wifi-qcom` oder `wifi-qcom-ac` (ohne: das Board hat keine
Funkmodule). `radios` beschreibt die Module der alten Stacks: `wireless` (`wlan<N>`, mit `l2mtu`,
oder bei einem Richtfunk-Board mit fester Antenne mit `antenna_gain` in dBi statt `l2mtu`) und
`w60g`; die Module von `/interface/wifi` stehen nicht darin, die liest der Provisioner vom Gerät.
`poe_groups`: die Ports (`5` oder `2-5`, `ether`-Nummern), die sich ein Stromlimit teilen, in mA,
`high` über 30 V.

`name` ist `ether`, `combo`, `sfp`, `sfp-sfpplus`, `sfpplus`, `sfp28` oder `qsfp-plus`; mehrere
Läufe zählen weiter wie RouterOS (`ether` 1 Port, dann 4 mit `"poe_out": "power-cycle"`).
`family`: `prestera`, `marvell88e6`, `mediatek`, `crs1xx`, `qca8337`, `atheros8227`, `ipq-ppe`;
`ports`: `all`, `ether1-5` oder `ether1-5+sfp1`.

Ein Chip, den der Code nicht kennt, hat die Familie `other` und sagt in `features`, was er auslagert:
`bridge-offload` (eine Bridge bleibt in Hardware), `vlan-filtering-offload`,
`igmp-snooping-offload`, `l3-offload` (routet in Hardware), `vlans-in-switch-table` (seine VLANs
gehören in die Tabellen des Switches). Was nicht genannt ist, gilt als nicht vorhanden: eine
korrekte, aber langsamere Konfiguration (die CPU bridgt). Ein Name, den diese Version nicht kennt,
wird ignoriert; für eine bekannte Familie sind `features` ohne Wirkung.

```json
"chips": [{ "family": "other", "ports": "all",
            "features": ["bridge-offload", "vlan-filtering-offload"] }]
```
