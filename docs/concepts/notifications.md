# Konzept: Meldungen über Wartungen und Unterbrüche

Status: nicht gebaut. Entschieden am 2026-12-19 (siehe unten), geprüft im Lab: `netbox-notices`
in NetBox 4.7.3 (Anlegen per REST, Lesen per GraphQL). Baut auf der [Überwachung](monitoring.md)
und dem [Self-Service](self-service.md) auf.

## Ziel

Anwohner erfahren, **was ein geplanter oder aktueller Unterbruch für sie bedeutet**: nicht „Router
X ist weg“, sondern „dein WLAN ‚meier-wlan‘ und der Port an der Dose im Wohnzimmer sind
morgen von 22 bis 23 Uhr unterbrochen“. Zwei Arten von Meldungen:

- **Geplante Wartungen und Anpassungen**, vorher angekündigt.
- **Aktuelle Unterbrüche**, hoffentlich durch eine geplante Wartung gedeckt; was nicht gedeckt
  ist, ist eine **Störung** und wird anders gemeldet.

Zwei Wege zum Anwohner: eine Anzeige in seiner Ansicht und eine Push-Nachricht.

## Entschieden (2026-12-19)

- **Nur die private Ansicht**, keine öffentliche Status-Seite: Sie wäre im selben Netz wie der
  Provisioner und fiele bei einem Unterbruch mit aus (zurückgestellt, nicht verworfen).
- **Web Push, keine E-Mail** (Spam-Filter).
- **Wartungen in NetBox** mit dem Plugin `netbox-notices` (Version 1.4.0).
- **Auslöser eines Unterbruchs ist der Alertmanager**, wie am 2026-10-23 für Alarme entschieden
  ([Überwachung](monitoring.md#entschieden-2026-10-23)). Der Provisioner entscheidet nicht, was
  ausgefallen ist, sondern **rechnet aus, wen es trifft**, und bereitet es für den Anwohner auf.
- **Umfang pro Anwohner wählbar:** nur Meldungen, die ihn selbst betreffen, oder die des ganzen
  Netzes.

## Ausgangslage

- Ein Anwohner ist ein NetBox-Owner; `Topology::owned_by` gibt seine Ports, WLANs auf seinen
  VLANs und deren Gruppen ([Self-Service](../self-service.md#besitz)).
- Die Anwohner-Ansicht kennt den Weg jedes Netzes nach draussen (`graphql::resident::live::way_out`,
  der `ManagementTree` bis zum Router mit Uplink) und fragt alle 15 s nach. Daraus lässt sich
  rechnen, wen der Ausfall eines Routers trifft.
- `/metrics` hat `device` und `site` als Labels an jeder Reihe, auch die Strecken
  (`mikrotik_link_up`, `link`): Prometheus-Regeln können damit Alerts bauen, die der Provisioner
  einem Gerät zuordnen kann.
- Zustand, der einen Neustart überstehen muss, liegt als JSON in `state_dir`
  (`saved_job::state_file`, wie `auto_rollout.json`).
- Der Provisioner liest **nichts vor und hält keine Historie** ([Gerätezustand](../device-state.md)):
  Er weiss nicht von selbst, dass ein Router *eben* ausgefallen ist. Das liefert der Alertmanager.
- Es gibt kein Modell für Wartungen und kein Wartungsfenster (auto-rollout: „Ein Wartungsfenster
  dafür gibt es nicht“). Eine Anwohner-Änderung, die auf ihren Rollout wartet („Wartet: …“), kennt
  der Provisioner dagegen selbst (`auto_rollout::changes`).
- Die Anwohner-Ansicht hat kein Push und keinen Service Worker.

## Vorschlag

```
NetBox (netbox-notices)  ──REST──►  Provisioner  ◄──Webhook──  Alertmanager ◄── Prometheus ◄── /metrics
  Maintenance + Impact              │
                                    ├─ Auswirkung: Objekt ─► Owner (Topologie, Besitz, Weg nach draussen)
                                    ├─ Abgleich: Unterbruch ⊂ Wartung?  geplant / Störung
                                    ├─ Anzeige in der Anwohner-Ansicht
                                    └─ Web Push (VAPID) ─► Browser der Anwohner
```

### Wartungen in NetBox

`netbox-notices` hat zwei Ereignisarten, `Maintenance` (Beginn, Ende, Status) und `Outage`, und pro
Ereignis beliebig viele `Impact`s auf Objekte (Device, Site; Circuit und Power Feed sind
mitgeliefert, aber für uns ohne Belang).

- **Status:** `TENTATIVE`, `CONFIRMED`, `IN-PROCESS`, `COMPLETED`, `CANCELLED`, `RE-SCHEDULED`.
  Angekündigt wird ab `CONFIRMED`; `CANCELLED` und `RE-SCHEDULED` sind eine Meldung wert.
- **Stufe pro Objekt:** `NO-IMPACT`, `REDUCED-REDUNDANCY`, `DEGRADED`, `OUTAGE`. Sie bestimmt den
  Text („unterbrochen“ gegen „langsamer“) und ob überhaupt gepusht wird (nicht bei `NO-IMPACT`).
- **Provider ist Pflicht** (Circuits-Provider, auch für interne Wartungen): ein fester Provider
  für das eigene Netz (Z68).
- **Pflege:** die Techniker in der NetBox-Oberfläche. Der Provisioner schreibt hier nichts.

Gelesen wird **per REST und nicht über die Topologie-Abfrage**: `fetch_topology.rs` ist eine
GraphQL-Abfrage, die gegen `schema.graphqls` geprüft wird. Ein Feld, das eine NetBox ohne das
Plugin nicht kennt, liesse die ganze Topologie scheitern. Die Wartungen kommen darum über
`netbox::rest::NetboxRest` (`/api/plugins/notices/maintenance/` und `…/impact/`, der Impact nennt
sein Ziel aufgelöst) und fehlen ohne Plugin einfach (leer, eine Warnung im Log), die Topologie
bleibt davon unberührt. Per GraphQL wären Impacts nur über `event_object_id`/`target_object_id`
verknüpft, und der Typ des Ziels nur als `target_content_type { pk }`, einer Nummer, die pro
NetBox anders ist (im Lab 9 für `dcim.device`).

Gelesen wird beim Webhook von NetBox (`/netbox-webhook`, schon da für das Rollout; eine Event Rule
für `notices` kommt dazu) und alle paar Minuten.

### Auswirkung: vom Objekt zum Anwohner

Eine Funktion `betroffen(Objekt, Stufe) → Menge von Owner mit ihren Objekten`:

- **Device:** jeder Owner, dessen Weg nach draussen über das Gerät geht (`way_out`: Hops des
  `ManagementTree`), dessen Geräte oder Ports an ihm hängen, oder dessen WLANs es als AP der
  Gruppe ausstrahlt. Je Owner die Namen: WLANs (SSID), Ports und Dosen (Raum, Gerät, Port), Netze.
- **Site:** jeder Owner mit Besitz an der Site.
- Dieselbe Rechnung dient dem geplanten und dem aktuellen Unterbruch.

Die Nachricht nennt ausschliesslich **Objekte des Empfängers**; in „ganzes Netz“ steht nur der Ort
und die Dienste („Standort Kirchgasse, Internet und WLAN“), nie ein fremder Anwohner.

### Aktuelle Unterbrüche: Alertmanager

- Der Provisioner nimmt Webhooks an einem Endpunkt an (neben `/netbox-webhook`; der Alertmanager
  schickt ein Bearer-Token mit `http_config.authorization`, keine HMAC-Signatur).
- Ein Alert trägt `device`/`site`/`link` (Labels der Metriken). Daraus wird ein **Unterbruch**:
  Beginn, betroffene Objekte, Auswirkung nach obiger Funktion. `firing` öffnet ihn, `resolved`
  schliesst ihn; der Alertmanager wiederholt und gruppiert, der Provisioner führt offene
  Unterbrüche mit dem Fingerprint des Alerts als Schlüssel und merkt, was er schon gemeldet hat
  (`state_dir`, übersteht einen Neustart).
- **Abgleich:** Liegt ein Unterbruch in einem laufenden Fenster (`CONFIRMED`/`IN-PROCESS`, Zeit
  passt) einer Wartung, deren Impacts das Gerät enthalten, gehört er zu ihr und wird nicht neu
  gemeldet („Wartung läuft“, Ende offen). Sonst ist er eine **Störung**: sofort melden, ohne
  Ankündigung, mit dem Wort „Störung“. Den Admins zeigt der Abgleich die Lücke.
- Die **Alert-Regeln** (`mikrotik_link_up == 0`, Gerät ohne Antwort, Uplink ohne Default-Route, …)
  gehören zu Prometheus, nicht zum Provisioner (Z67).

### Geplante Meldungen

Der Provisioner plant aus jeder Wartung Zeitpunkte: Ankündigung, 24 h vorher, Beginn, Ende,
Absage, Verschiebung. Er merkt sich pro Wartung (ID, Status, Beginn), was er an wen gesendet hat,
damit nichts doppelt kommt und eine Verschiebung neu beginnt. Dazu zählt eine **Anpassung, die
auf ihren Rollout wartet** (`auto_rollout`), als Meldung „Änderung wird in der Nacht auf … nachgeholt“.

### Push

- Web Push mit VAPID (welche Rust-Bibliothek, ist zu prüfen). Der
  Schlüssel ist eine Einstellung mit Secret (`config.rs`, Chart: `values.yaml`,
  `configmap.yaml`, `_helpers.tpl`).
- Die Anwohner-Ansicht fragt nach der Erlaubnis und schickt die Subscription an den Provisioner
  (Mutation `ResidentOrAdmin`). Gespeichert wird sie in `state_dir` mit dem Owner, dem Benutzer
  (`preferred_username`) und dem **Umfang**: `OWN` oder `NETWORK`. Ein Gerät, das der Push-Dienst
  mit 404 oder 410 ablehnt, wird gelöscht.
- Der Service Worker und ein `manifest.webmanifest` kommen mit dem Frontend (`trunk`, in `dist`
  eingebettet); der Worker muss unter dem Wurzelpfad ausgeliefert werden.
- **iOS** zeigt Web Push erst ab 16.4 und nur für eine zum Home-Bildschirm hinzugefügte Seite: ein
  Hinweis im UI, sonst wirkt der Knopf kaputt.

### Anzeige

Die Anwohner-Ansicht bekommt über den Karten einen Abschnitt „Meldungen“: aktuelle Unterbrüche
und kommende Wartungen, je mit den eigenen Objekten, Zeit und Stufe (gleiche Rechnung wie Push,
also immer gleich zur Nachricht). Der Schalter „nur meine / ganzes Netz“ steht dort beim Knopf
„Benachrichtigungen“.

## Grenzen

- **Push braucht Internet auf beiden Seiten.** Der Provisioner muss die Push-Dienste von Google,
  Mozilla und Apple erreichen, das Gerät des Anwohners ebenso. Fällt der Uplink, über den der
  Provisioner nach draussen geht, aus, geht keine Nachricht ab (Z66).
- Browser entscheiden, wann ein Push erlaubt ist; viele Anwohner sagen nein. Die Anzeige in der
  Ansicht bleibt der Weg, der immer geht.
- Eine Auswirkung wird aus der Topologie gerechnet, nicht gemessen: Bridges und VXLAN machen sie
  ungenau (wie bei `ResidentPlan.devices`, E33). Im Zweifel meldet sie eher zu viel.
- Das Plugin ist eine Abhängigkeit der NetBox, nicht des Provisioners: ohne sie keine geplanten
  Meldungen, aber Störungen gehen weiter.

## Reihenfolge

1. Wartungen lesen (REST), Auswirkung rechnen, in der Anwohner-Ansicht anzeigen. Kein Push.
2. Alertmanager-Webhook, Unterbrüche, Abgleich mit Wartungen, Anzeige.
3. Web Push mit Service Worker, Subscriptions, Umfang `OWN`/`NETWORK`, geplante Zeitpunkte.
4. Alert-Regeln und Chart (Z67), iOS-Hinweis.

Das Lab hat `netbox-notices` über `local/netbox/install-plugins.sh` (gepinnt, geprüft); die
produktive NetBox braucht es von Hand (Z68).
