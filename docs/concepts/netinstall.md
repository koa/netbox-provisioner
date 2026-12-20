# Netinstall über den Nachbarn

Ein Gerät, das nicht mehr bootet (Boot-Loop nach einem Update, kaputter Kernel), lässt sich nur
mit Netinstall wiederbeleben: RouterBOOT holt per BOOTP und TFTP einen Installationskernel, dann
überträgt ein eigenes Protokoll von MikroTik die Pakete. Dafür braucht es L2-Kontakt zum
Boot-Port des Geräts, den der Provisioner nie hat: Er läuft in Pods, die nur L3 können (Cilium
ohne Tunnel). Der Provisioner soll das trotzdem selbst können, ohne Besuch vor Ort und ohne
`netinstall-cli`.

## Entschieden

- **L2 nur auf dem Nachbarn, L3 bis zum Provisioner** (2026-12-20): Der RouterOS-Nachbar am
  Kabel zum Boot-Port legt diesen Port mit einem VXLAN-Interface in eine eigene Bridge. VXLAN
  läuft über UDP; der Provisioner nimmt es mit einem UDP-Socket entgegen und packt die Rahmen
  selbst aus und ein (8-Byte-Kopf). Im Pod braucht es kein Kernel-VXLAN, kein TAP und keine
  Rechte. Die Router können VXLAN (RouterOS 7).
- **Gegenstelle ist die Pod-IP** (2026-12-20): Die Pods haben routingfähige Adressen, Cilium
  maskiert nicht. Der Job trägt bei jedem Lauf die Adresse ein, unter der seine API-Verbindungen
  beim Nachbarn ankommen. Ein Loadbalancer wäre möglich, bringt aber nichts, was der Job nicht
  ohnehin pro Lauf einstellt.
- **Netinstall im Provisioner selbst**, nicht `netinstall-cli` in einem Container oder auf einem
  Host: Das Protokoll ist aus zwei Mitschnitten bekannt (unten) und klein.

## Im Lab geprüft (2026-12-20)

lab-ap1 (SXT G-5HPacD, mipsbe) an lab-np2 `ether9`, gespeist über PoE:

- `boot-device=ethernet` kennt das Board nicht (RouterOS 7.25). Es gibt `preboot-etherboot` (bis
  30 s, länger lehnt RouterOS ab): Bei jedem Start fragt RouterBOOT so lange per BOOTP, dann
  bootet es normal. Das erreicht auch ein Gerät im Boot-Loop, dessen Kernel startet und
  abstürzt; `nand-if-fail-then-ethernet` fängt nur einen Flash, aus dem nichts bootet. Ändern
  lassen sich diese Einstellungen erst mit `routerboard=yes` im Geräte-Modus (Bestätigung vor
  Ort: Knopf oder Kaltstart).
- Ein Kaltstart über PoE (`/interface/ethernet/poe power-cycle`) genügt als Neustart, wenn das
  Gerät nicht antwortet.
- lab-np2: `/interface/vxlan` (VNI 100, Port 4789, `local-address` die Loopback,
  `dont-fragment=disabled`) mit `ether9` in einer Bridge, Gegenstelle ein Linux-Host mit
  `netinstall-cli` auf seinem VXLAN-Interface. Zwei Läufe gingen durch, einer mit leerer
  Konfiguration (`-e`), einer mit zwei Paketen und Start-Skript (`-s`). Mit dem Start-Skript war
  das Gerät danach sofort an seiner Kabeladresse erreichbar, ein Anwenden brachte den Rest.

## Ablauf als Job

Ein Job des Geräts (wie die Ersteinrichtung `bootstrap`, mit dem Nachbarn belegt):

1. **Prüfen:** Das Gerät hat in NetBox ein Kabel von seinem Boot-Port (meist `ether1`, pro Board
   in `hw_facts`) zu einem RouterOS-Gerät mit 7.x, das antwortet. Architektur und Pakete aus
   NetBox und `hw_facts` (Board, `needed_radio_package`), Version aus dem Kanal wie beim Update.
2. **Nachbar vorbereiten:** Watchdogs aussetzen, die das Gerät betreffen (die PoE-Überwachung
   des Ports würde dem Gerät nach `power-cycle-ping-timeout` den Strom kappen, mitten in die
   Installation; `watchdog::HELD` wie beim Update). VXLAN zur Pod-IP mit `learning=no` und
   `dont-fragment=disabled`, eine Bridge mit dem Port und dem VXLAN. Alles mit eigenem
   Kommentar, und ein Scheduler-Eintrag, der es nach einer Frist selbst wegräumt, falls der
   Provisioner es nicht tut (wie das Sicherheitsnetz der Watchdogs); die Geräteseite zeigt es
   als Rest (`leftovers`).
3. **Gerät in Etherboot:** Neustart über die API, wenn es antwortet; sonst Kaltstart über PoE,
   wenn der Nachbar es speist; sonst Hinweis „jetzt Strom aus und ein“ bzw. Reset-Knopf. Danach
   bleibt das Fenster von `preboot-etherboot` (oder die Rückfall-Logik von RouterBOOT).
4. **BOOTP, TFTP, Netinstall** im Provisioner (unten), mit Fortschritt als Events wie beim Upload.
5. **Start-Skript** (`autorun.scr`) aus NetBox wie die Ersteinrichtung
   (`bootstrap::setup_commands`): Identity, Benutzer und Passwort, die Kabeladresse am Boot-Port,
   API, `/ip ssh forwarding-enabled=local`. Es wartet auf den Port, da es beim ersten Start früh
   läuft. Das Skript enthält das Passwort: nie im Log, nie in einem Event.
6. **Rückbau:** VXLAN und Bridge weg, Watchdogs zurück; dann wartet der Job, bis das Gerät an
   seiner Kabeladresse antwortet, und wendet es an (über den Nachbarn wie nach der
   Ersteinrichtung), danach den Nachbarn.

## Protokoll

Aus zwei Mitschnitten von `netinstall-cli` 7.24.8 (auf dem VXLAN-Interface des Hosts). Die
Mitschnitte enthalten den Lizenzschlüssel des Geräts und das Passwort im Start-Skript und sind
gelöscht.

- **BOOTP:** Das Gerät fragt von `0.0.0.0:68`; die Antwort gibt ihm eine Adresse und die
  Boot-Datei `/image` (der Server war `192.168.88.2`, das Gerät bekam `.3`). Dazu ARP für die
  Adresse des Servers.
- **TFTP:** `/image` mit der Option `blksize`. Das Gerät fragt zuerst 1452 an; über VXLAN wird
  ein solcher Block draussen 1550 Byte gross und wurde zerlegt, der Versuch hing 30 s. Danach
  fragt es mit 512 an (10 MB in 3,4 s). Der Server bietet höchstens 1400 an (1500 abzüglich
  VXLAN, IP, UDP, TFTP).
- **Netinstall** auf UDP-Port 5000, beide Seiten an `255.255.255.255:5000`; das Gerät sendet von
  `0.0.0.0`. Jedes Paket hat einen Kopf von 20 Byte:
  - Bytes 0–5: die MAC des Geräts, wenn es sendet, sonst Nullen; Bytes 6–11: die MAC des Geräts,
    wenn der Server sendet, sonst Nullen; Bytes 12–13: Null.
  - Bytes 14–15: Länge der Nutzdaten (little-endian); 16–17: eigene Folgenummer; 18–19: die
    zuletzt erhaltene der Gegenseite.
  - Nutzdaten, Textbefehle mit Zeilenende:
    - Gerät `DSCV`: Software-ID, Lizenzschlüssel, Board (`SXT G-5HPacD`), Architektur (`mips`),
      `0.0`, Version des Installationskernels, `no`, Grösse des Speichers (Bytes).
    - Server `OFFR`: der Schlüssel zurück, eine leere Zeile, Optionen (`removeBranding`).
    - Gerät `YACK`, Server leere Bestätigung; Gerät `STRT`, Server leer.
    - Pro Datei: Gerät `RETR`, Server `FILE\n<name>\n<grösse>\n\0`, dann je ein Block zu 1024
      Byte pro `RETR` (Stop-and-Wait, 11,4 MB in 12 s), nach dem letzten kürzeren Block ein
      leeres Paket als Dateiende. Pakete nacheinander (`routeros-…npk`, `wireless-…npk`).
    - Zuletzt `FILE\nautorun.scr\n<grösse>\n` (leer bei `-e`), dann ein leeres Paket als Ende
      der Liste; Gerät `WTRM`, Server `TERM\n\0`. Das Gerät startet neu.
- **Danach:** Das Gerät fragt beim nächsten Start wieder per BOOTP (`preboot-etherboot`); das
  darf niemand mehr beantworten, sonst installiert es in einer Schleife.

## Offen

- Woher `/image` kommt: `netinstall-cli` hat keine eigenen Kernel-Dateien neben sich; vermutlich
  aus dem `routeros`-Paket der Architektur (10 MB von 11,4 MB). Mit einem neuen Mitschnitt gegen
  das Paket vergleichen.
- Die Felder `0.0` und `no` in `DSCV`, die leere Zeile in `OFFR` (ein neuer Schlüssel?), welche
  Optionen es ausser `removeBranding` gibt. Der Schlüssel wird nur zurückgegeben, nie gespeichert.
- Ob Cilium für Ziele im eigenen Netz wirklich nicht maskiert (sonst kämen die Antworten mit der
  Adresse des Nodes, und RouterOS müsste sie von einer Adresse annehmen, die nicht als VTEP
  eingetragen ist); erst in der Zielumgebung prüfbar.
- Der Boot-Port pro Board (`hw_facts`); ein Gerät, dessen Boot-Port an keinem RouterOS-7-Gerät
  hängt, kann so nicht gerettet werden.
- Tests: Die Protokoll-Teile gegen den mitgeschnittenen Ablauf (ohne Schlüssel und Passwort
  nachgebaut). Den ganzen Weg kann die Sandbox nicht prüfen (sie erreicht das Lab nur über SSH
  und empfängt kein UDP von dort): ein Test-Build im Cluster oder ein Testprogramm auf einem Host
  wie dt01.
