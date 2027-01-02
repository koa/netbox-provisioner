# Geräteseite

Die Seite eines Geräts (`frontend/src/pages/site/device/show.rs`) trennt, was man liest (Zustand),
was man tun kann (Aktionen) und was gerade passiert (Job): ein Kopf mit Zustand und Aktionen,
darunter der Job und sechs Tabs, jeder eine Route (`…/overview`, `…/ports`, `…/vpn`, `…/changes`,
`…/software`, `…/history`; [Oberfläche](ui.md)). Der Kopf liest das Gerät selbst, nur aus der
Route ([Rahmen](ui.md#rahmen)). Jeder Tab wartet nur auf das, was er
vom Gerät braucht: oben in der Übersicht stehen sofort die eigenen Probleme
(`components::problems`) und der **letzte Stand** (`components::device::last_state`, aus
`DeviceAccess.lastState`: erreicht und wann, RouterOS, Board, Laufzeit, CPU, RAM, Disk, wie alt),
„Zuletzt“ und „Ports“ lesen für sich, und wo das Gerät gebraucht wird, steht ein Spinner, bis
es antwortet. In der Übersicht steht „Zuletzt“ auf breiten
Bildschirmen neben den Karten, auf dem Telefon darunter. Lange Werte (Pakete, OSPF-Nachbarn)
brechen um; ein Skript scrollt in seiner Box waagrecht, die Seite selbst nie. Die Helfer öffnen auf
dem Telefon über die ganze Breite, ihre Schritte stehen auch dort in einer Zeile (senkrecht nahmen
sie ein Drittel der Höhe), und nur der Helfer darunter scrollt; die Auswahlen öffnen unter dem Feld
in der Breite des Dialogs (im Lab bei 390 px geprüft).

## Aufbau

Von oben nach unten (die Punkte 3 bis 8 sind die Tabs: 3 und 4 mit „Zuletzt“ in **Übersicht**,
6 in **Ports**, „Änderungen“ aus 7 in **Abweichung** (bei einem nicht erreichten Gerät, mit
Grund, Ersteinrichtung und Zugang, auch in der Übersicht), „Gerät“ aus 7 in **Software**, der
Verlauf und 8 in **Verlauf**):

1. **Sperre:** Ist Schreiben auf Geräte gesperrt (`allow_apply`), sagt ein Hinweis, wo es
   freigegeben wird.
2. **Kopf** (`components::device::head`): der Name mit ▾ zu den anderen Geräten der Site, zur
   Site und zu ihrer Karte; daneben der Zustand als Label (Entspricht NetBox, Änderungen offen,
   Keine Konfiguration erzeugt, Gerät nicht erreichbar, Auftrag läuft); rechts „Neu laden“,
   „Anwenden“ (nur mit etwas zu tun, ohne laufenden Job und mit `allow_apply`) und ⋮ mit
   „Umbenennen“, „Board erfassen“ (nur solange das Gerät erreichbar ist), „Etikett drucken“ (nur wo der Browser Web Bluetooth kann, siehe
   [Etikettendruck](#etikett-drucken)), „Zugang ändern“ und „Update, Neustart“ (zum Tab
   RouterOS). Darunter die Site,
   das Board mit seinem `board-name` aus dem letzten Stand wie in den Listen („hEX“; ohne ihn
   das Modell von `/system/routerboard`; eine Warnung, wenn das Modell nicht das `model` des
   Device Types in NetBox ist,
   `DeviceStats.boardMatches`, `hw_facts::same_board`), „Verbunden mit“ (Adresse, Nachbar,
   Identity; eine Warnung, wenn die Identity nicht der Name in NetBox ist), „Zugang“ (siehe
   unten) und, wo das Gerät Gateway eines Netzes mit [interner Firewall](firewall.md#interne-firewall)
   ist, „Interne Firewall“ mit dem Interface und der Art jedes Netzes („ether3 (Gäste)“,
   `DeviceAccess.internalFirewall`, aus NetBox; der Tooltip sagt, dass Connection Tracking den
   Router Leistung kostet). Ein Teil, der sich nicht lesen liess (die neueste RouterOS-Version, das Log: ein
   Fehler unter `access`), steht als Warnung oben im Tab RouterOS, nicht als Fehler über der
   Seite.
3. **Liegengebliebenes:** eine Warnung, wenn ein Auftrag etwas auf dem Gerät zurückgelassen hat
   (`components::device::leftovers`, `AccessibleDevice.leftovers`): Fallback des Anwendens mit
   „Fallback stoppen“ und „Jetzt zurück“, Fallback des Updates, ausgesetzte Watchdogs, das
   Sicherheitsnetz eines Netinstall über das Gerät, ein noch laufendes
   Apply-Skript, hochgeladene Pakete. Jeder Rest hat seinen Knopf, nichts wird von selbst
   weggeräumt. Während ein Job auf dem Gerät läuft, sind die Knöpfe gesperrt; Watchdogs, die ein
   laufender Auftrag ausgesetzt hält, gelten nicht als liegengeblieben
   ([Jobs](jobs.md#was-auf-dem-gerät-liegen-bleibt)).
4. **Was fehlt noch:** der Weg des Geräts in vier Stufen, alle zugleich sichtbar, erledigt
   oder nicht (kein Wizard, `components::device::open_steps`):
   - **In NetBox:** die Fehler und Warnungen der Interface-Ansicht (`DeviceAccess.openSteps`,
     Hinweise nicht), zuerst die Loopback mit den Befunden über das ganze Gerät, dann die
     Zeilen nach Aufgabe (Direkt, Richtfunk, Kunden, Unbekannt; innerhalb einer in der
     Reihenfolge von NetBox), zuletzt die Befunde an keinem Interface. Jede Stelle mit ihren
     Befunden und dem Lösungsvorschlag ihrer Zeile als Knopf, der den Helfer öffnet wie in
     den Interfaces.
   - **Erreichbar:** sonst „Zur Ersteinrichtung“ (zur Karte „Änderungen“, die sie hat).
   - **Angewendet:** das Gerät entspricht NetBox, sonst „Zu den Änderungen“; offen, solange
     es nicht antwortet.
   - **Live geprüft:** die Zeilen, deren Live-Prüfung einen Fehler oder eine Warnung hat
     (`LiveRow.severities`, dieselbe Bewertung wie in den Interfaces), mit ihren
     Lösungsvorschlägen (Kabel übernehmen, Adresse übernehmen …), und die Zahl der Befunde
     an keinem Interface.

   Sind alle vier erledigt, ist die Karte eine Zeile „Gerät vollständig“.
5. **Job:** der laufende oder letzte Job des Geräts mit seinem Zustand und seinen Events.
6. **Interfaces:** die [Interfaces nach Aufgabe](interface-view.md) mit Prüfungen, Befunden und
   den Helfern pro Port. Die Befunde des Geräts stehen dort an den Zeilen, die sie betreffen (die
   über das ganze Gerät beim Loopback), nicht in einer eigenen Liste.
7. **Gerät** und **Änderungen**, nebeneinander:
   - **Gerät:** RouterOS (Version, Pakete, Kanal, „Aktualisieren“, „Downgrade“, vor einem Update
     die Warnung zu den Watchdogs, die währenddessen auslösen könnten, siehe
     [Watchdog](watchdog.md#updates)), Device-Mode, Partitionen, „Neu starten“ und „Strom aus und
     ein“ ([Update-Fallback](update-fallback.md)). Seltene oder gefährliche Aktionen
     (Partitionieren, Device-Mode anpassen, von einer Partition starten) brauchen eine
     Bestätigung.
   - **Änderungen:** die Warnungen zum Anwenden und das Skript („Anwenden“ steht im Kopf),
     darunter „Gemeinsam anwenden“ mit den anderen Enden der Funkstrecken und der Tunnel (WireGuard, GRE;
     markiert „Funkstrecke“ oder „VPN-Tunnel“) vorgewählt und den Geräten der Sites zum
     Dazunehmen (`DeviceAccess.batchCandidates`); dort zeigt jedes Gerät der Auswahl, dieses
     zuerst, die Änderungen, die es mit den anderen bekäme (`generateCfg(together:)`: OSPF-Segmente
     mit allen Enden in der Auswahl wechseln die Credentials, [OSPF-Authentisierung](ospf-auth.md)),
     neu geladen bei jeder Änderung der Auswahl. Ist das Skript leer: „Gerät entspricht NetBox“.
     Der Diff steht in Tabs (`components::diff_view`, ebenso beim gemeinsamen Anwenden, in der
     Vorschau der Helfer und im Popup „Details“ von „Abweichung von NetBox“ der Site, dort ohne
     die Übersicht, die daneben steht): **Übersicht** zuerst, die
     Änderungen gezählt, je Tabelle hinzugefügt, geändert, entfernt, und was genauer anzusehen
     ist (entfernte Adressen und statische Leases, OSPF, Bridge-Ports); darunter **In Worten**
     jede Änderung als Zeile („neu: Adresse address=192.168.102.1/24“, „geändert: Bridge
     name=bridge (multicast-querier)“), die Tabelle mit ihrem deutschen Namen, ein Eintrag mit
     dem Schlüssel des Skripts (ein neuer mit seinem ersten Namensfeld), eine Änderung mit den
     Feldern, die sie setzt; die genauer anzusehenden zuerst und mit „genau ansehen“ markiert,
     nach zwölf Zeilen der Rest aufklappbar. Was genauer anzusehen ist, sagt das Backend pro
     Eintrag (`EntryChange.concern`, `DiffConcern`); **Felder**; **Skript**;
     **Zurück**, das Skript, das das Anwenden von
     Hand rückgängig machte (jede Änderung umgekehrt, die letzte zuerst: ein Neues entfernt
     über alle seine Felder, ein Entferntes mit seinen Feldern wieder angelegt, ein Geändertes
     auf die alten Werte, ein umbenannter Eintrag unter dem neuen Namen gefunden; eine geänderte
     Reihenfolge stellt es nicht wieder her, ein Kommentar sagt das). Ausgeführt wird es nie,
     nach einem gescheiterten Anwenden lädt der Fallback die Sicherung. **Felder**: jeder
     Eintrag mit Tabelle, Art (neu, geändert, entfernt, umgestellt) und wie das Skript ihn
     findet, darunter jedes Feld mit Wert vorher und nachher, alle in einer Tabelle, damit die
     Spalten untereinander stehen (`GeneratedCfg.diff`, ein
     `CfgDiff` mit `tables`, `entries`, `script`, `revertScript`; `device::ros::diff_view` aus
     `ResourceMutation::before` von mikrotik-model).
     Ging das Login nur mit dem vorherigen Passwort der Zugangsdaten (`previous_password`), steht
     darüber „Das Gerät hat noch das vorherige Passwort“, und „Anwenden“ geht auch ohne Skript:
     Es setzt am Schluss das aktuelle über die API (Event `PasswordSet`), nie im Skript, das
     Seite und Auftrag zeigen. Erst nach dem Fallback, dessen Backup das alte zurückbrächte, und
     vor der Kopie auf die andere Partition. „Abweichung von NetBox“ zählt es als Änderung in
     `user`. Gemeinsam angewendet setzt es nur ein Gerät mit Änderungen; eines ohne ist kein
     Mitglied und wird einzeln angewendet.
     Mit einer CA für WebFig (`www_ca`) und ohne passendes Zertifikat am Gerät steht dort „WebFig
     über HTTPS braucht ein Zertifikat“, und „Anwenden“ geht auch ohne Skript: Es stellt eines
     aus und legt es vor dem Plan an, der dann `www-ssl` ein- und `www` ausschaltet.
     „Abweichung von NetBox“ zählt es als Änderung in `certificate`.
8. **Log des Geräts:** die Einträge aus `/log`, eingeklappt. Darüber der **Verlauf**: die Einträge
   des Provisioners im Journal des Geräts in NetBox, einer pro Zeile mit dem Link ins Journal;
   in der Übersicht als „Zuletzt“ die neuesten drei mit „Alle“ zum Tab.

## Nicht erreichbar

Antwortet das Gerät nicht, steht statt der Änderungen die Meldung „Gerät nicht erreichbar“ mit
dem Grund. Darin:

- die **Ersteinrichtung** über mac-telnet vom Nachbarn (dem ersten am Kabel, dessen API
  antwortet), mit den MACs, die der Nachbar an seinem
  Port sieht, oder einer eingegebenen (auch zur Rettung eines Geräts, das nach einem Update seine
  Adresse verloren hat), oder warum es keine gibt;
- das Formular für einen anderen **Zugang**.

## Zugang

Statt der Primary IP aus NetBox eine andere Adresse, und statt der Zugangsdaten des Tenants
(`mikrotik_credentials`) ein anderer benannter Eintrag oder Benutzer und Passwort ad hoc. Das
braucht es, solange in NetBox eine Primary IP fehlt oder falsch ist, oder ein Gerät noch ein
anderes Passwort hat (für einen Passwortwechsel siehe `previous_password` in
[Betrieb](deployment.md)). Das Formular steht in der Meldung „nicht erreichbar“ und, für ein
erreichbares Gerät, im Kopf über ⋮ „Zugang ändern“. Der Kopf zeigt immer, welcher Zugang gilt, damit niemand
vergisst, dass er nicht über NetBox zugreift.

**Einheitlich in der Sitzung, ohne Ausnahme** (2027-01-01, `session_access`): Der gewählte Zugang
gilt für jeden Zugriff auf das Gerät aus dieser Sitzung, nicht nur für die Geräteseite: die
Live-Prüfungen, die Helfer beim Planen („Board erfassen“ liest das Board) und in der Vorschau,
„Strecke prüfen“, der Netzplan, die Abweichung einer Site und die Jobs, die die Sitzung startet
(Anwenden, Update, Neustart, auch „Gemeinsam anwenden“). Das Frontend schickt die Wahl jedes Geräts
mit jeder Anfrage mit, als GraphQL-Extension `deviceAccess` (auch über den WebSocket);
`DeviceAccess::connect` liest sie aus dem Rahmen der Anfrage, kein Feld nimmt mehr ein eigenes
`target`. Vorher nahm „Board erfassen“ den Weg aus NetBox und lief gegen die Primary IP, während
die Seite das Gerät über die eingetragene Adresse erreichte. Die Wahl liegt nur im Speicher des
Browsers, Passwörter ad hoc eingeschlossen; der Server hält nichts davon. Was ohne Sitzung läuft
(Metriken, automatischer Rollout, Watchdogs, ein nach einem Neustart wieder aufgenommener Job mit
seinen gespeicherten Zugangsdaten), nimmt den Weg aus NetBox. Nur die Wahl eines Admins gilt: eine
Adresse eines Anwohners liesse den Provisioner sich dort mit den Zugangsdaten des Geräts anmelden.

Geht die Anmeldung an einer eingetragenen Adresse, die NetBox für das Gerät nicht hat, merkt sich
der Provisioner sie (`device::manual_address`, `state_dir/manual_addresses.json`): Jeder Zugriff
ohne eigene Adresse probiert sie dann neben der Primary IP (die Netz-Ansicht, die Metriken, der
Rollout, die automatische Runde), nicht nur diese Seite. Ein Router mit einer Konfiguration von
Hand und ohne die Loopback aus NetBox (442 bis 444, 2026-12-20) war vorher nur für die eine
Abfrage erreichbar, alles andere fiel auf die Primary IP zurück, die nicht antwortete. Der Weg,
der zuletzt ging, kommt zuerst, so bleibt die Adresse, solange sie antwortet. Solange die
Verbindungen über sie gehen, versucht der Provisioner höchstens alle 5 Minuten im Hintergrund die
Primary IP; antwortet sie (das Gerät läuft mit der Konfiguration aus NetBox), vergisst er die
Adresse. „Verbunden mit“ im Kopf nennt die Art des Wegs (primäre IP, Adresse aus NetBox,
eingetragene Adresse, Tunnel über den Nachbarn, `Connected.way`) und bei der gemerkten Adresse
„gemerkt“ mit dem Knopf „vergessen“ (`forgetDeviceAddress`).

## Etikett drucken

„Etikett drucken“ im ⋮ des Kopfes (C26, `components::label_printer`) druckt ein Etikett mit dem
Namen des Geräts auf einem Brady-Etikettendrucker (M211 im Einsatz) per Bluetooth. Es gibt es nur
für Admins und nur in Browsern mit Web Bluetooth (Chrome, Edge; nicht Firefox, Safari, iOS) über
HTTPS. Der Knopf schreibt nichts in NetBox und startet keinen Job.

- **Statusleiste** unten auf jeder Seite der Admins (`PrinterStatusBar`): „Etikettendrucker
  verbinden“ öffnet die Geräteauswahl des Browsers (das verlangt einen Klick), danach stehen dort
  Drucker, eingelegtes Band und Akku, „Etikettendrucker trennen“. Die Verbindung gehört dem
  `BradyProvider` um die Seiten und bleibt beim Seitenwechsel.
- **Dialog:** Auswahl des Etiketts, Vorschau und „Etikett drucken“. Zur Wahl stehen, soweit
  bekannt: „Name“; „Name und Ort“, darunter der Standort in NetBox, sonst die Site; „Name und
  Adressen“, oben Name und primäre IPv4, darunter die primäre IPv6 (`primaryIpv4`/`primaryIpv6`,
  nur die bekannten; höchstens zwei Zeilen); und
  „QR-Code“: links ein QR-Code, rechts der Name. Der Code enthält die Adresse des Provisioners,
  bei dem gedruckt wurde, mit der Geräte-ID allein (`/device/<id>`, `texts::device_url`). Die
  Adresse ist die Geräteseite selbst, ohne View öffnet sie die Übersicht (`routes.rs`); so bleibt
  der Code gültig, wenn das Gerät umbenannt wird oder an eine andere Site kommt. Ein Gerät, das NetBox nicht (mehr) hat, gibt „Gerät nicht gefunden“. Das
  Layout kommt live aus dem Status des Druckers: Breite des eingelegten Bandes, Kopfbreite und
  Vorschub je Modell (`layout`, M211: 0,63 Zoll Kopf, 22 mm Vorschub), Auflösung. Wechselt der
  Admin die Kassette, folgt die Vorschau. Ohne Verbindung, ohne Band oder mit Stanzetiketten
  zeigt der Dialog das, statt einer Vorschau; bei getrenntem Drucker verbindet er dort selbst.
  Eine Zeile allein ist so gross, wie die Druckzone erlaubt (80 % der Bandbreite); zwei Zeilen
  teilen sich diese Höhe mit einem Viertel Zeilenhöhe Abstand, beide gleich hoch (gemessen an
  `Hg`). Der QR-Code nimmt die ganze Bandbreite in ganzen Punkten je Modul (Fehlerkorrektur L,
  damit die Module gross bleiben; ein 12-mm-Band bei 203 dpi gibt etwa 3 Punkte, 0,4 mm, je
  Modul), mit zwei Modulen Rand davor und vor dem Text; ob das Band ausserhalb der Druckzone als
  Ruhezone quer zum Band reicht und das Handy den Code liest, ist mit dem M211 zu prüfen.
- **Technik:** die Rechnung (`layout.rs`) ist reines Rechnen und nativ getestet; das Canvas
  (`render.rs`, Schrift Barlow aus `@fontsource/barlow`) und der Druck (`brady-web-sdk`, das JS-SDK
  `@bradycorporation/brady-web-sdk` über die Import-Map in `index.html`) brauchen Browser und
  Drucker und sind nur dort zu prüfen. Das Feld `locationPath` von `DeviceAccess` gibt den Pfad
  des Standorts.
- Kabel, Ports und Dosen sind eine spätere Option, siehe das
  [Konzept](concepts/etikettendruck.md).
