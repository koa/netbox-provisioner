# Konzept: Aufbau der Oberfläche nach Objekten und Views (Rest)

Stand: festgelegt 2026-12-30, gebaut 2026-12-30/31 (Schritte U1–U10, C28 in
[done.md](../done.md)). Was gebaut ist, beschreibt [ui.md](../ui.md); hier steht nur noch, was
fehlt, mit den Aufgaben in [todo.md](../todo.md). Die Entscheidungen Z72–Z76 stehen dort.

Der klickbare Prototyp mit PatternFly 6 (Design-Canvas „Provisioner-Oberfläche“,
https://claude.ai/artifact/6JWnHRx1tLSGroB1Vi6w11) bleibt die Vorlage für das Offene; eine Kopie
liegt in [ui-prototype.dc.html](ui-prototype.dc.html).

## Was fehlt

**Entwürfe (E53).** Ein Helfer öffnet schon als Karte in seiner View, und was geöffnet ist
(Titel, `HelperPreset`) steht in der Query. Noch nicht: was in sein Formular getippt ist (pro
Helfer: seine Eingaben als Felder der Query, Passwörter und Schlüssel nie), und die Helfer am
Port-Objekt selbst statt in der Ports-View seines Geräts. Reihenfolge nach Gebrauch: Netz am Port,
Verbindung, Kunden-Netz, PoE, Flags, Loopback, Umbenennen, Neues Gerät, Richtfunk und
Funkbrücke, GRE-Tunnel und Tunnel-Endpunkt, Übernahmen, Abräumen; jeder Helfer ein eigener Stand,
sein Lab-Fall in `backend/tests/lab_helpers.rs` läuft weiter.

**Anwohner (E54).** Die Pfade sind `/tenant/<owner>`. Die Ansicht selbst hat ihr eigenes,
erprobtes Entwurfsmodell über die Tabs (Entwürfe pro Element, zusammen gespeichert). Sie auf die
Bausteine der Admins und Entwürfe pro View umzubauen, ist ein Neubau des Self-Service; vorher
braucht es eine Entscheidung, ob das Sammeln über die Tabs wegfallen darf.

**Live am Gerät (E55).** Die Kennzahlen der Übersicht kommen aus dem letzten Stand; einzeln live
mit einem Spinner pro Wert (Laufzeit, CPU, RAM, Disk, Health) fehlt noch, ebenso die
Frontansicht der Ports aus dem Board-Profil.

**Live an den Objekten (E56).** VLAN „Internet“ (der Weg zum Uplink, wie `LiveState.internet`
der Anwohner), ob ein Tunnel trägt (BGP, OSPF-External, wie die Kante der Karte), die Probleme
der VLAN- und WLAN-Gruppen; als Probleme fehlen noch Nachbarn, VPNs und die Abweichung.

**Weitere Views (E57).** Netz „Aufträge“ (laufende und letzte über alle Objekte), Standort
„Dosen“ (jede Dose mit ihrem Weg zum Switch), an den NetBox-Befunden der Link, der sie behebt.

**Feinschliff (E58).** Eine View nur, wo sie etwas zeigt (WLAN bei APs und Controllern, Tunnel bei
Routern); ob der Server den „Zustand“ regelmässig selbst liest, damit die Probleme nicht so alt
sind wie das letzte Öffnen; die Köpfe des Netzes mit dem Namen „Netz“ statt dem der View.

## Abweichungen vom Prototyp

Ein Vergleich der Lab-Oberfläche mit dem Prototyp (2027-01-02) fand, was über E53–E58 hinaus
anders ist, als Aufgaben E59–E68: Namen in Befunden und der Ports-View führen nach NetBox statt
in den Provisioner (E59); die Software-View und die Geräte der Site warten auf Geräte (E60); die
beiden Gerätelisten zeigen verschiedene Spalten (E61); die Netz-Startseite hat keinen Kopf (E62);
Hinweise füllen die Probleme (E63); die Verbindungsliste (E64); Köpfe ohne „In NetBox“ oder
Zustand (E65); Standorte ohne ihre übrigen Geräte und Anwohner (E66); Aufträge im Rahmen (E67);
die Spalte „Bezüge“ fehlt überall (E68: entschieden, sie kommt nicht, Z77; dafür ist jedes genannte Objekt ein Link).
