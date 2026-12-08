# Aufbau der Oberfläche

Wie die Seiten der Admins aufgebaut sind, nach dem Entwurf vom 2026-12-08 (Geräteseite mit Tabs,
Site-Seite mit Gerätetabelle, alles mit Bausteinen von PatternFly 6 und patternfly-yew 0.8).
Umgesetzt wird er Schritt für Schritt; [Stand](#stand) sagt, was schon so ist.

## Rahmen

Zwei Ebenen, jede mit einer Aufgabe:

- **Kopfleiste** (`components/frame/masthead.rs`): wählt den Bereich. Sites, Netzwerkkarte,
  Zustand, Updates, Anwohner; eine Site und ihre Geräte zählen zu „Sites“. Rechts das
  Benutzermenü mit dem Namen aus dem ID-Token, dem Download der Root-CA von WebFig (nur mit
  `www_ca`) und „Abmelden“. Sieht auf jeder Seite gleich aus.
- **Seitenkopf**: sagt, welches Objekt man vor sich hat. Der Name mit ▾ führt zu den
  Geschwistern (`components/frame/switch.rs`): an einer Site zu den anderen Sites, an einem
  Gerät zu den anderen Geräten seiner Site, zur Site und zu ihrer Karte. Dazu der Zustand und die
  Aktionen.

Der Grund der Seiten ist PatternFlys sekundäres Grau (`pf-m-secondary` am Seitenbereich), die
Karten stehen einzeln weiss darauf, über die ganze Breite; die Hülle um den Seitenbereich ist über
ihre eigenen Variablen unsichtbar (`local.css`, `.app-page`).

Brotkrumen gibt es nicht mehr: Sie wiederholten den Bereich der Kopfleiste. Ein Anwohner sieht
die Kopfleiste nicht, nur seine eigene Seite.

„Updates“ heisst der Bereich der RouterOS-Updates über mehrere Sites (`/rollout`, früher „Netz
aktualisieren“). „Rollout“ meint im Programm das automatische Ausrollen der Konfiguration pro
Site, das auf der Site-Seite steht.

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
  Umgesetzt: Kopf mit „Karte“, die Befunde (Fehler und Warnungen offen, die Hinweise
  eingeklappt, die Zahlen neben dem Titel), die Geräte als Tabelle (Name, Adresse, erreichbar
  per Ping, Board und Seriennummer, wie das Gerät sie meldet, Befunde; ein Ping, den der
  Provisioner nicht schicken kann, ist „nicht gepingt“ mit dem Grund als Tooltip, kein roter
  Block), dann Rollout, „Abweichung von NetBox“ und „Vergleich mit den Geräten“.
- **Sites:** die Sites als Tabelle (Geräte, Befunde).
- **Gerät:** Kopf mit Zustand, „Anwenden“ und ⋮ (Neu laden, Gemeinsam anwenden, Umbenennen,
  Zugang, Update, Neustart, Strom). Ein laufender Auftrag unter dem Kopf. Tabs: Übersicht
  (Änderungen, Was fehlt noch, Eckdaten, zuletzt), Interfaces, RouterOS (mit Partitionen),
  Verlauf & Log. Nebenfehler (eine nicht abrufbare Version) als kleine Zeile, nicht als Alert über
  der Seite.
- **Netzwerkkarte:** die Karte über die ganze Fläche, ein Klick auf einen Knoten zeigt ihn in einem
  Drawer mit dem Link zur Geräteseite, Export im ⋮.
- **Zustand:** zuerst die Befunde, dann die Router als sortierbare Tabelle mit eigenen Spalten.
- **Updates:** Auswahl, Plan als Tabelle in Update-Reihenfolge, Ausführen.
- **Anwohner:** die Wahl des Anwohners als Name mit ▾, „Support-Ansicht“ als Label.

## Stand

| Schritt | Stand |
|---|---|
| Rahmen: Kopfleiste, Benutzermenü, ▾ an Site und Gerät, Kopf der Site-Seiten | umgesetzt 2026-12-08 |
| Geräteseite | umgesetzt 2026-12-08 (E44) |
| Site-Seite und Sites | umgesetzt 2026-12-08 (E45); ohne die Zahlen-Kacheln, „Alle Geräte prüfen“ und „Nachbarn lesen“ bleiben Karten unter der Tabelle (ihre Ergebnisse stehen dort) |
| Netzwerkkarte, Zustand, Updates, Anwohner | offen (E46) |
