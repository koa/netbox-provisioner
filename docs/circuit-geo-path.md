# Verlauf eines Circuits (`geo_path`): Vertrag und Anleitung für den cable-editor

Stand: 30.12.2026. Der Provisioner liest das Feld (umgesetzt), der cable-editor schreibt es
noch nicht. Dieses Dokument ist der Auftrag dafür: Es richtet sich an den, der im cable-editor
(`koa/cable-editor`) den Sync erweitert, und sagt, was der Provisioner erwartet.

## Wozu

Die Landkarte des Provisioners (`/network/geo`, [network-map.md](network-map.md), „Landkarte“)
zeigt jede Site als Punkt und die Verbindungen zwischen Sites als Linien. Läuft ein Kabelweg
zwischen zwei Routern durch einen Circuit (eine Glasfaser zwischen Gebäuden, im cable-editor
geplant und als `FIBER-…`-Circuit nach NetBox synchronisiert), soll die Linie dem Weg im
Gelände folgen statt gerade über die Karte zu gehen. NetBox' Circuit kennt nur die Länge
(`distance`, `distance_unit`), die der cable-editor schon schreibt. Den Weg trägt deshalb ein
Custom Field.

## Der Vertrag

| | |
|---|---|
| Feld | Custom Field `geo_path` am Objekt-Typ `circuits.circuit` |
| NetBox-Typ | JSON |
| Wert | ein GeoJSON-`LineString` (RFC 7946) |
| Koordinaten | WGS 84 (EPSG:4326), je Punkt `[Länge, Breite]` (Länge zuerst, wie GeoJSON es will) |
| Richtung | vom A-Ende des Circuits zum Z-Ende (`term_side` `A` → `Z`) |
| Genauigkeit | 6 Nachkommastellen (etwa 10 cm), mehr bringt nichts |
| ohne Weg | `null` (das Feld leer), nicht weglassen, nicht `{}` |

Beispiel:

```json
{"type": "LineString", "coordinates": [[8.844900, 47.439600], [8.845310, 47.439912], [8.846120, 47.440310]]}
```

Was der Provisioner damit macht (`backend/src/topology/fetch.rs`, `geo_path`):

- Er nimmt nur einen `LineString` mit mindestens zwei Punkten, alle mit Breite in −90…90 und
  Länge in −180…180. Alles andere (anderer Typ, `MultiLineString`, ein ungültiger Punkt) gilt
  als „kein Weg“: Die Linie bleibt gerade. Ein falscher Wert lässt nichts anderes scheitern.
- Er dreht den Weg selbst, so dass er an der Site anfängt, von der die Linie kommt. Die
  Richtung A → Z ist also gewünscht, aber kein Fehler, wenn sie einmal nicht stimmt.
- Die Enden des Wegs müssen nicht genau an den Sites liegen: Die Linie geht von der Site zum
  ersten Punkt, den Weg entlang und vom letzten Punkt zur anderen Site.
- Mehrere Circuits hintereinander auf einem Kabelweg hängt er in ihrer Reihenfolge aneinander.

## Vorbedingung in NetBox

Das Feld muss in NetBox angelegt sein, bevor der cable-editor es schreibt. NetBox lehnt ein
unbekanntes Custom Field mit HTTP 400 ab, und der ganze Sync scheitert dann am ersten Circuit. Die Definition steht im
Provisioner in [netbox-import/2-custom-fields.yaml](netbox-import/2-custom-fields.yaml) (Import
unter *Customization → Custom Fields → Import*). Im Lab des Provisioners ist es angelegt
(2026-12-30). In der produktiven NetBox legt es der User an. Der cable-editor legt es nicht
selbst an.

## Anleitung für den cable-editor

Alles spielt sich in `cable-editor-backend/src/graphql/authenticated/mutation/sync.rs` ab
(`sync_plan_to_netbox`). Der Sync schreibt heute bei jedem Lauf jeden Circuit: neue mit POST
(`circuit_payload`), bestehende mit PATCH (`update_payload`, Beschreibung und Länge). `geo_path`
kommt in beide Payloads, neben `distance`:

```rust
"custom_fields": { "geo_path": circuit.geo_path },   // serde_json::Value, Null ohne Weg
```

Weil jeder Lauf jeden bestehenden Circuit patcht, braucht es keine eigene Änderungserkennung.
Die Triggers, die einen Sync anstossen (`netbox-auto-sync`: `kabel`, `kabel_trasse`, `trasse`
mit seiner Geometrie, `schacht`), decken eine geänderte Trasse schon ab.

### Den Weg berechnen

1. **Welche Kabel.** Beim Verfolgen eines Connectors (`start.trace(conn, plan_id,
   FirstHop::Fiber)`) liegen die Kabel des Faserwegs schon in ihrer Reihenfolge vor
   (`trace.usages`, je `usage.cable`, heute für `trace_length` ohne Doppelte gesammelt). Diese
   Liste, in dieser Reihenfolge, ist der Weg einer Faser. Sie gehört neben `trace_length` in
   `port_pairs` (das Tupel bekommt die Kabel-Ids dazu) und von dort in `PlannedCircuit` (ein
   Feld neben `distance`).
2. **Welche Faser.** Ein Circuit fasst alle Fasern (`members`) zwischen denselben zwei Rear
   Ports zusammen, `distance` ist ihr Mittel. Für den Weg genügt einer: der des ersten Members
   nach `order()`. Dort ist `start_port` das A-Ende (`start_netbox_id`, beim Anlegen
   `term_side` `A`), sein Faserweg läuft also von A nach Z. Gehen die Fasern eines Circuits
   verschiedene Wege, gilt trotzdem der erste. Die Landkarte zeigt eine Linie pro Circuit.
3. **Die Geometrie.** Jedes Kabel hat seinen Verlauf schon als View `kabel_pfad` (LV95,
   EPSG:2056, aus den Trassen in `kabel_trasse.sequenz`-Reihenfolge, mit den Schächten an den
   Enden). Die Kabel des Faserwegs aneinandergehängt, vereinfacht, nach WGS 84 umgerechnet und als
   GeoJSON ausgegeben, in einer Abfrage:

   ```sql
   -- $1: die Kabel-Ids des Faserwegs, in ihrer Reihenfolge
   SELECT ST_AsGeoJSON(
            ST_Transform(
              ST_SimplifyPreserveTopology(
                ST_LineMerge(ST_Collect(k.geom ORDER BY w.ord)), 0.5),
              4326),
            6)
   FROM unnest($1::int[]) WITH ORDINALITY AS w(kabel, ord)
   JOIN kabel_pfad k ON k.id = w.kabel;
   ```

   - `ST_LineMerge` fügt die Kabel an ihren gemeinsamen Schächten zusammen. Wo das nicht
     aufgeht (ein Kabel ohne Trasse, eine Lücke), kommt ein `MultiLineString` heraus. Dann
     stattdessen `ST_MakeLine` über die Punkte in Reihenfolge nehmen, oder `null` schreiben.
     Der Provisioner nimmt nur einen `LineString`.
   - `ST_LineMerge` kann ein Kabel umdrehen. Prüfen, dass der erste Punkt näher am Schacht des
     A-Endes liegt als der letzte, sonst `ST_Reverse`.
   - Vereinfachen in LV95, also in Metern, vor dem Umrechnen: 0.5 m lässt die Knicke der Trassen
     stehen und spart die Punkte dazwischen.
   - Kein Kabel des Wegs mit Trasse (`kabel_pfad` leer): `null`.

   Es geht auch in Rust mit den Geometrien aus Diesel. Die Abfrage hält aber die Umrechnung
   LV95 → WGS 84 in PostGIS, wo sie schon für die Karte liegt.
4. **Schreiben.** `serde_json::from_str::<serde_json::Value>(&geojson)` und in die Payloads
   wie oben. Bei `null` das Feld mit `Value::Null` schreiben, damit ein früherer Weg verschwindet.

### Prüfen

- Ein Unit-Test für das Aneinanderhängen und die Richtung (zwei Kabel, das zweite gegen die
  Richtung gezeichnet). Die Abfrage selbst gegen die lokale Datenbank (`local/run-local.sh`).
- Nach einem Sync den Circuit in NetBox ansehen (*Circuits → FIBER-… → Custom Fields*): ein
  `LineString`, Länge zuerst, um 8.8 und 47.4 herum (Turbenthal), nicht um 2 700 000.
- Auf der Landkarte des Provisioners folgt die Linie zwischen den beiden Sites dem Weg. Die
  Sites brauchen dafür Breite und Länge in NetBox.
- In `docs/netbox-sync.md` des cable-editors ergänzen, dass der Sync `geo_path` schreibt, und
  in dessen `CLAUDE.md` im selben Commit.
