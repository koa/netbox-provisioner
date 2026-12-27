# Werkbank

Code: `backend/src/device/bench.rs`, die Seite `frontend/src/pages/bench.rs` mit einer Karte
pro Anschluss (`components::bench`).

Auf der Werkbank wird ein Gerät für den Einsatz im Feld vorbereitet: ein neues aus dem Lager,
ein Ende einer Funkbrücke, deren ferne Seite der Provisioner erst über die Brücke selbst
erreicht, oder ein Ersatzgerät für eines, das noch läuft. NetBox hat das Gerät schon an seinem
Ort, mit allem, was seine Konfiguration braucht (Kabel, Adressen, `lo`, Funk); auf der Werkbank
bekommt es genau diese Konfiguration.

## Anschlüsse

Ein Anschluss der Werkbank ist ein freier Ethernet-Port eines RouterOS-Geräts, das der
Provisioner erreicht, in NetBox mit dem Tag `bench`. Steht der Switch nicht auf der Werkbank,
trägt die Dose davor das Tag (ein Front-Port eines Patchpanels): Anschluss ist dann der
Switch-Port, zu dem ihr Rear-Port führt (`FrontPortAccess::interface_behind`, wie bei den Dosen
der Bewohner), und die Karte nennt die Dose mit ihrem Label (sonst ihrem Namen) und ihrem
Patchpanel. Hat der Port in NetBox `poe_mode` `pse`, schaltet ein Netinstall das Gerät dort
selbst aus und ein.

Jeder Anschluss hat ein eigenes Netz `169.254.<n>.0/30`, `<n>` seine Stelle unter allen
Anschlüssen (nach Gerät und Port). Der Generator des Werkbank-Geräts setzt `.1` auf den Port;
das Werkbank-Gerät wird dafür einmal angewendet, nachdem das Tag gesetzt ist. Das Gerät auf der
Werkbank bekommt `.2`.

## Bedienung

Das Gerät steckt mit `ether1` am Anschluss (bei den meisten Boards der Port mit PoE-Eingang); hat
es keinen, mit dem Port, den NetBox in einer Bridge hat, sonst mit seinem ersten. Auf diesen
Port setzt das Zurücksetzen oder der Netinstall `.2`.

Die Seite „Werkbank“ zeigt jeden Anschluss als Karte:

- **Angeschlossen:** was das Werkbank-Gerät dort sieht (`/ip/neighbor`: Board, Version, MAC,
  Identity), alle 10 s gelesen.
- **Site**, dann **Wird zu:** das Gerät aus NetBox, das daraus werden soll, in zwei Stufen
  gewählt (zuerst die Site, dann eines ihrer RouterOS-Geräte; die Werkbänke selbst nicht): alle
  Geräte in einer Liste waren zu viele. Davor warnt die Karte, wenn das Gerät an seinem Ort antwortet (dann wird ein
  Ersatzgerät vorbereitet, siehe unten) oder das angeschlossene Board nicht NetBox' Device Type
  ist (`DeviceAccess.benchCheck`).
- **Vorbereiten** führt die Schritte nacheinander aus und zeigt sie als Stepper, darunter den
  Job des laufenden Schritts:
  1. **Anschliessen:** das Gerät kommt an den Anschluss (`benchAssign`, in
     `state_dir/bench.json`); was dort hing, geht weg.
  2. **Zurücksetzen** eines Geräts, das die Werkbank sieht: die Ersteinrichtung über mac-telnet
     mit `reset` (`bootstrap(reset: true)`). Sie meldet sich an (Werkszustand ohne Passwort,
     sonst mit den Zugangsdaten des Geräts aus NetBox), schreibt das Start-Skript eines
     Netinstalls (`netinstall::autorun`: Identity, Benutzer und Passwort, `.2` auf seinem Port,
     API, SSH-Weiterleitung) Zeile für Zeile in eine Datei (`flash/`, wo das Gerät es hat) und
     setzt das Gerät mit `/system reset-configuration no-defaults=yes run-after-reset=…` zurück.
     Danach wartet der Job bis 10 min auf die API an `.2`.
     **Netinstall** statt dessen, wenn die Werkbank nichts sieht oder das Zurücksetzen nicht
     geht (keines der Passwörter passt): am Anschluss, mit „Ersteinrichtung aus NetBox“; mit PoE
     schaltet das Werkbank-Gerät den Port aus und ein, ohne startet man das Gerät von Hand mit
     gedrücktem Reset-Knopf (die Karte sagt es).
  3. **Konfiguration laden:** das gewohnte Anwenden, mit Fallback.
  4. **Fertig:** das Gerät geht von der Werkbank (`benchRelease`). Etikette drucken folgt.

  Schlägt ein Schritt fehl, bietet die Karte an: die Konfiguration nochmals laden, mit
  Netinstall neu installieren, von der Werkbank nehmen.

Hängt an einem Anschluss noch ein Gerät aus einer früheren Vorbereitung (die Seite wurde
geschlossen), zeigt die Karte es mit „Konfiguration laden“ und „Von der Werkbank nehmen“.

## Wie der Provisioner das Gerät erreicht

Solange ein Gerät an einem Anschluss hängt:

- erreicht der Provisioner es nur über die Werkbank (`DeviceAccess::find_way`): über einen
  SSH-Tunnel zum Werkbank-Gerät, von `.1` zu `.2`, wie bei der Ersteinrichtung über einen
  Nachbarn (`bootstrap::plans` nimmt die Werkbank zuerst). Bei einem Ersatzgerät läuft das
  Original weiter an seiner Primary IP; der Provisioner erreicht es während der Vorbereitung
  nicht.
- behält der Generator `.2` auf dem Gerät, auf der Bridge, in die sein Port kommt
  (`keep_bench_addresses`), und lässt API und WebFig auch aus dem Netz des Anschlusses zu (mit
  `api_networks`): sonst nähme das Anwenden seinen eigenen Weg weg.
- nimmt ein Netinstall am Anschluss das Gerät der Werkbank für sein Start-Skript, nicht das,
  was NetBox am Kabel hat.
- setzt die Ersteinrichtung die PoE-Watchdogs der Speiser aus NetBox nicht aus: diese speisen
  den Ort des Geräts, nicht die Werkbank.

Von der Werkbank genommen, nimmt das nächste Anwenden am Ort `.2` weg.

Jeder Befehl in der mac-telnet-Sitzung tut auf dem Werkbank-Gerät nichts
(`netboxProvisionerNeighbor`, wie bei jeder Ersteinrichtung): endet die Sitzung früh, landet
auch das Zurücksetzen nicht auf der Werkbank.

## Geprüft

- CHR (`mac_telnet_reset_sets_the_device_up_again`): ein CHR mit Passwort und eigener Adresse
  über mac-telnet zurückgesetzt, danach über den Tunnel des Nachbarn an `169.254.1.2` mit dem
  neuen Passwort und der Identity des Skripts erreicht, die alte Adresse weg.
- Lab (2026-12-27): die Seite mit lab-np2 `ether3` und `ether9` als Anschlüsse; deren
  Adressen aus dem Tag (Diff leer). Eine Dose vor `ether10` (ein Patchpanel, vorübergehend
  angelegt, mit Tag an der Dose): als dritter Anschluss „Dose W1 (lab-werkbank-panel), über
  ether10 an lab-np2“ mit `169.254.3.1/30`, die lab-np2 im Diff setzte. Eine Dose vor einem
  Gerät ohne RouterOS (lab-keller-switch) ist keiner. Eine erste Fassung (Zuordnung von Hand, Ersteinrichtung über
  mac-telnet, Anwenden) richtete zwei wAP 60G über lab-np2 ein: Strecke verbunden.
- Nicht geprüft: Netinstall über die Werkbank (die Sandbox bekommt kein UDP aus dem Lab,
  [netinstall.md](netinstall.md)) und der ganze Ablauf der Seite an einem Gerät.
