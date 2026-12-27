# Netinstall über den Nachbarn

Ein Gerät, das nicht mehr bootet (Boot-Loop nach einem Update, kaputter Kernel), lässt sich nur
mit Netinstall wiederbeleben: RouterBOOT holt per BOOTP und TFTP einen Installationskernel, dann
überträgt ein eigenes Protokoll von MikroTik die Pakete. Dafür braucht es L2-Kontakt zum
Boot-Port des Geräts, den der Provisioner nie hat: Er läuft in Pods, die nur L3 können (Cilium
ohne Tunnel). Er kann es trotzdem selbst, ohne Besuch vor Ort und ohne `netinstall-cli`
(`device::netinstall`).

## Bedienung

Auf der Geräteseite, Karte „Interfaces“, hat jeder Ethernet-Port eines RouterOS-Geräts
„Netinstall …“ (im Menü der Zeile und in ihren Details), egal was am Kabel hängt und was
konfiguriert ist (`DeviceAccess.netinstallPorts`). Der Dialog fragt:

- **Offline-Vorrat:** was der Provisioner für einen Netinstall ohne Internet bereithält
  (unten), und ob die letzte Prüfung bei MikroTik fehlschlug.
- **Kanal:** RouterOS 7, die neueste Version des Kanals wie beim Update.
- **Pakete:** `routeros` und das Funk-Paket (bei einem Gerät aus NetBox am Kabel das, was NetBox
  von ihm nutzt, `needed_radio_package`; sonst das des Boards, `hw_facts::radio_package`, nach
  dem Board, das der Installationskernel in `DSCV` meldet), oder nur `routeros`.
- **Konfiguration danach:** leer (wie `netinstall-cli -e`, nur per MAC erreichbar) oder die
  Ersteinrichtung aus NetBox. Diese geht nur, wo NetBox am Kabel ein RouterOS-Gerät mit einer
  IPv4-Adresse im Netz des Nachbarn hat (wie `bootstrap::plans`).
- **Neustart:** PoE am Port aus und ein (vorgewählt, wo NetBox den Port `pse` hat) oder von
  Hand.

Dann zeigt er den Job mit seinen Ereignissen und „Mitschnitt herunterladen (pcap)“. Starten
braucht `allow_apply`; es läuft ein Netinstall aufs Mal im ganzen Provisioner (der UDP-Port ist
einer, `NETINSTALL_BUSY`).

Das Gerät muss per Netzwerk starten: mit `preboot-etherboot` (RouterBOARD-Einstellung, bis 30 s)
bei jedem Start, sonst beim Einschalten mit gedrücktem Reset-Knopf, bis es per Netzwerk startet.

## Ablauf als Job

Ein Job des Nachbarn (`JobKind::Netinstall`, `device_state::NetinstallState`, [Jobs](jobs.md)):

1. **Lesen:** Verbindung zum Nachbarn, die neueste Version des Kanals. Antwortet MikroTik
   nicht innert 20 s, bei long-term die Version im Offline-Vorrat (`NetinstallOffline`).
2. **Laden:** MikroTiks `netinstall-<version>.tar.gz`. `netinstall-cli` bringt keine
   Kernel-Dateien mit: Die Kernel sind ELF-Images im Programm selbst, und das als `/image`
   gelieferte ist so ein ELF Byte für Byte (7.24.8, mipsbe: ab Byte 25102, 5216848 Bytes, mit
   dem Mitschnitt verglichen). `image` nimmt `netinstall-cli` aus dem Archiv und findet je
   Architektur das grösste ELF nach Klasse, Byte-Reihenfolge und Maschine, seine Länge bis zum
   Ende der Section-Header-Tabelle. In 7.24.8 gibt es mipsbe, mmips, arm, arm64 und tile; die
   PowerPC-Kernel braucht RouterOS 7 nicht, smips hat keinen eigenen: Ein hAP lite (RB941-2nD)
   fragt mit `Mips_boot`, bootet den mipsbe-Kernel und meldet sich in `DSCV` als `smips`
   (Produktion, 7.24.8). Die Kernel einer Version und die letzten sechs Pakete behält der
   Provisioner im Speicher (`cache`), bis zum Neustart; ein zweiter Lauf lädt nichts neu.
3. **Watchdogs aussetzen:** Hat NetBox am Kabel ein RouterOS-Gerät, die Watchdogs, die
   anschlagen könnten, während es weg ist (`Watchers::of`, wie beim Update).
4. **Nachbar vorbereiten** (`neighbor`): eine Bridge `netinstall` mit dem Port und einem
   VXLAN `netinstall-vxlan` zum Provisioner. Ein Port in einer Bridge bekommt dort seinen
   Eintrag abgeschaltet und einen in `netinstall` (RouterOS nimmt einen zweiten Eintrag für
   einen Port, solange der erste aus ist; lab-np2 7.24.6). Die PoE-Überwachung des Ports
   (`power-cycle-ping`) geht aus, sie würde dem Gerät mitten in der Installation den Strom
   kappen. Vorher ein Scheduler-Eintrag `netbox-provisioner-netinstall`, der alles nach einer
   Stunde selbst wegräumt, falls der Provisioner es nicht tut. Alles mit dem Kommentar
   `netbox-provisioner: netinstall`; was ein früherer Lauf liegen liess, räumt der Job zuerst
   weg (mit dem Skript seines Eintrags).
5. **Neustart:** PoE am Port 5 s aus, oder das Ereignis „jetzt neu starten“. Dann wartet er auf
   BOOTP: 3 min nach dem Kaltstart, 15 min von Hand.
6. **Boot-Kernel, Installieren** (`server`): BOOTP, TFTP und das Netinstall-Protokoll im
   Provisioner (unten). Die Pakete lädt er, sobald BOOTP die Architektur nennt (`routeros`) und
   der Installationskernel sein Board (das Funk-Paket); die Architektur der Pakete ist die, die
   der Installationskernel in `DSCV` nennt (`smips` nach dem mipsbe-Kernel), wenn nötig lädt er
   `routeros` dann neu. Bis sie da sind, bleibt `DSCV` unbeantwortet, das Gerät fragt wieder. Ist das Gerät einmal da, darf es 2 min still sein, die
   Installation 40 min dauern; das gilt auch, wenn es ohne BOOTP gleich mit `DSCV` kommt (der
   Installationskernel läuft schon, nach einem abgebrochenen Job oder per Reset-Taste).
7. **Nachbar aufräumen**, was der Job auch erreichte: das Skript des Scheduler-Eintrags mit
   `/execute`, dann liest er nach, was noch da ist (`NetinstallTornDown`). Reisst die
   Verbindung in der langen Zeit ab, eine neue.
8. **Watchdogs zurück**, dann mit der Ersteinrichtung aus NetBox: Warten, bis das Gerät antwortet
   (über den Nachbarn an seiner Adresse am Kabel, wie nach der Ersteinrichtung). Das Anwenden
   bleibt beim Admin.

Abbrechen geht ausser beim Vorbereiten und Aufräumen sofort; aufgeräumt wird immer. Nach einem
Neustart des Provisioners ist der Job unterbrochen, der Scheduler-Eintrag räumt den Nachbarn.
Bis dahin zeigt die Seite des Nachbarn ihn unter „Liegengebliebenes“, mit „Jetzt wegräumen“.

## Offline-Vorrat

Netinstall ist der Weg zurück für ein Gerät, das nicht mehr startet, und das kann gerade das
sein, das den Standort ans Internet bringt. Darum hält der Provisioner die Dateien vorab bereit
(`store`, `netinstall.store_dir`): von der neuesten long-term-Version das Archiv mit den
Boot-Kerneln und für jede Architektur mit Kernel (mipsbe, smips, mmips, arm, arm64, tile)
`routeros`, `wireless`, `wifi-qcom` und `wifi-qcom-ac`, wo MikroTik sie hat (7.20.8: 19
Dateien, rund 160 MB).

- Alle 6 h fragt er MikroTik nach der neuesten long-term-Version und lädt, was fehlt; schlägt
  das fehl, nach 15 min wieder. Eine Version gilt erst als Vorrat (`<dir>/long-term`), wenn alle
  ihre Dateien da sind; dann gehen die älteren. Während eine neue lädt, bleibt die alte.
- Jede Datei wird geprüft, bevor sie bleibt: das Archiv muss alle Kernel enthalten, ein Paket
  mit `1e f1 d0 ba` beginnen und so lang sein, wie sein Kopf sagt. Geschrieben unter einem
  temporären Namen, dann umbenannt. Wo MikroTik eine Datei nicht hat (404, oder eine leere
  Antwort mit 200 wie für `wifi-qcom-ac-7.24.8-arm64.npk`), steht `<name>.absent`. Vorher
  brach die leere Antwort jede Füllung als „not a package“ ab, und der Vorrat wurde nie
  vollständig.
- Ein Job liest zuerst aus dem Speicher (`cache`), dann aus dem Vorrat, erst dann von MikroTik.
  Ohne Internet läuft ein Netinstall so mit long-term ganz aus dem Vorrat; ein anderer Kanal
  geht dann nicht.
- Helm-Chart: das Volume `netinstall` unter `/netinstall` (`persistence.netinstall`). Am besten
  ein Claim von 1 GiB (`existingClaim`): Ein emptyDir ist in jedem neuen Pod leer, bis MikroTik
  wieder erreichbar ist, und das ist genau, was ausfallen kann. Ohne `store_dir` kein Vorrat;
  der Dialog sagt das.
- Im Lab geprüft (2026-12-21): Die Sandbox erreicht MikroTik nicht, wie ohne Internet. Mit dem
  Archiv 7.24.8 im Vorrat nahm der Job long-term 7.24.8 und die Kernel daraus.

## Tunnel

Der Nachbar legt den Port mit einem VXLAN-Interface in eine eigene Bridge. VXLAN läuft über
UDP; der Provisioner nimmt es mit einem UDP-Socket entgegen und packt die Rahmen selbst aus und
ein (`wire`, 8-Byte-Kopf). Im Pod braucht es kein Kernel-VXLAN, kein TAP und keine Rechte.

- RouterOS kennt keinen Port pro VTEP: `port` des VXLAN ist der, an dem es lauscht und an den es
  sendet. Der Provisioner lauscht darum am selben Port, `netinstall.port` (Vorgabe 4789,
  Helm-Chart: `settings.netinstall`, im Deployment als UDP-Port `netinstall`).
- Gegenstelle ist die Adresse des Pods: die, von der er zum Nachbarn sendet (Cilium maskiert
  nicht), oder `netinstall.address`. Der Nachbar sendet von seiner Primary IPv4 (sonst IPv6,
  dann mit `vteps-ip-version=ipv6`), auch wenn der
  Provisioner ihn sonst über den Management-Proxy erreicht (im Lab über einen SSH-Tunnel an
  `127.0.0.1`: so stand die erst im VXLAN). Über den SOCKS-Proxy geht das nicht:
  das VXLAN muss direkt zwischen Pod und Nachbar geroutet werden, und eine Firewall dazwischen
  muss UDP an diesen Port durchlassen.
- `learning=no`: der eine VTEP bekommt jeden Rahmen. `dont-fragment=disabled`: ein Rahmen von
  1500 Byte passt mit VXLAN nicht in 1500, zerlegt kommt er trotzdem an.
- Eine VNI ab 16770001, die auf dem Nachbarn frei ist.

## Protokoll

Aus zwei Mitschnitten von `netinstall-cli` 7.24.8 (lab-ap1, SXT G-5HPacD, an lab-np2 `ether9`,
2026-12-20); die Tests (`device::netinstall::test`) spielen den Ablauf mit einem nachgebauten
Gerät durch.

- **BOOTP** (`bootp`): Das Gerät fragt von `0.0.0.0:68` an die Broadcast-Adresse, ohne
  DHCP-Nachrichtentyp, die Architektur in der Vendor Class (Option 60: `Mips_boot`,
  `MMipsBoot`, `ARM__boot`, `ARM64__boot`, `tile_boot`). Die Antwort geht an die Broadcast-Adresse:
  das Gerät bekommt `192.168.88.3`, der Server ist `192.168.88.2` (`siaddr`), Boot-Datei
  `/image`, nach dem Cookie nur das Ende. Eine Anfrage mit DHCP-Typ bekommt Offer bzw. Ack in
  derselben Form. Beantwortet wird das erste Gerät mit einer bekannten Architektur; ARP für die
  Adresse des Servers auch.
- **TFTP** (`tftp`): `/image` mit der Option `blksize`. Das Gerät fragt zuerst 1452 an; über
  VXLAN wird ein solcher Block draussen 1550 Byte gross, wurde zerlegt, und der Versuch hing
  30 s, bis es mit 512 neu fragte. Der Server bietet darum höchstens 1400 an (1500 abzüglich
  VXLAN, IP, UDP, TFTP). Er antwortet von Port 69 selbst wie `netinstall-cli`, Block um Block
  nach der Bestätigung, nach 1 s ohne erneut, nach 8 Versuchen gibt er auf (das Gerät fragt neu).
- **Netinstall** (`protocol`) auf UDP-Port 5000, beide Seiten an `255.255.255.255:5000`; das
  Gerät sendet von `0.0.0.0`. Jedes `DSCV` schickt ein hAP lite zudem an einen zufälligen Port
  (von und an denselben, etwa 59813); der Server beachtet nur Port 5000. Jedes Paket hat einen
  Kopf von 20 Byte:
  - Bytes 0–5: die MAC des Geräts, wenn es sendet, sonst Nullen; Bytes 6–11: die MAC des Geräts,
    wenn der Server sendet, sonst Nullen; Bytes 12–13: Null.
  - Bytes 14–15: Länge der Nutzdaten; 16–17: eigene Folgenummer; 18–19: beim Gerät die zuletzt
    erhaltene des Servers, beim Server die des Geräts weniger eins (alles little-endian). Die
    Nummern des Servers beginnen bei 1.
  - Das Gerät führt, der Server beantwortet jedes Paket mit einem: `DSCV` (Software-ID,
    Lizenzschlüssel, Board, Architektur des Installationskernels, `0.0`, seine Version, `no`,
    Speicher in Bytes) mit `OFFR\n<Schlüssel>\n\nremoveBranding\n\0`; `YACK` und `STRT` mit
    einem leeren Paket; jedes `RETR` mit dem nächsten Stück: pro Datei
    `FILE\n<name>\n<grösse>\n\0`, ihre Daten in Blöcken zu 1024 Byte, ein leeres Paket als ihr
    Ende; nach der letzten (`autorun.scr`) ein weiteres leeres als Ende der Liste. `WTRM` bekommt
    `TERM\n\0`, das Gerät startet neu. Ein Paket, das das Gerät nochmals schickt (dieselbe
    Folgenummer und Bestätigung), bekommt dieselbe Antwort nochmals.
- **Danach:** Das Gerät fragt beim nächsten Start wieder per BOOTP (`preboot-etherboot`); der
  Server beantwortet es nicht mehr, sonst installierte es in einer Schleife. Er bleibt nach
  `TERM` noch 3 s für ein verlorenes `TERM`.

## Start-Skript

`autorun.scr` läuft einmal beim ersten Start nach der Installation. Mit der Ersteinrichtung aus
NetBox (`autorun`) tut es, was die Ersteinrichtung über mac-telnet tut: Identity, Benutzer und
Passwort, die Adresse am Kabel zum Nachbarn auf dem Port (nach seinem Werksnamen), API und
`/ip ssh forwarding-enabled=local` für den Tunnel über den Nachbarn. Es wartet bis 60 s auf
seinen Port, da es früh läuft (lab-ap1 war damit gleich nach der Installation an seiner
Kabeladresse erreichbar). Es enthält das Passwort: nie im Log, in einem Ereignis oder im
Mitschnitt. Ohne Ersteinrichtung ist es leer.

## Diagnose

Den ganzen Weg prüft nur ein Lauf in der Zielumgebung, darum sagt der Job, was er sieht:

- `NetinstallPrepared`: die beiden Enden des Tunnels (Adresse und Port des Nachbarn und des
  Provisioners), VNI, Version, ob die PoE-Überwachung aus ist.
- `NetinstallHeard`: der erste Rahmen jeder Quelle (bis 16) und was er war (ARP, BOOTP,
  `UDP 5678`, `EtherType 0x86dd`): Kommt der Nachbar selbst an, trägt der Tunnel.
- `NetinstallBooting`: jede BOOTP-Anfrage einmal pro Gerät, mit der Vendor Class roh, der
  Architektur, ob beantwortet.
- `NetinstallTransfer`: der Boot-Kernel über TFTP (Blockgrösse, wiederholte Blöcke, Aufgeben)
  und jede Datei über Netinstall, je Viertel.
- `NetinstallDiscovered`: was der Installationskernel meldet, ohne den Lizenzschlüssel.
- `NetinstallOffline`: MikroTik nicht erreicht, warum, und welche Version aus dem Vorrat kommt.
- `NetinstallUnexpected`: ein Installationskernel anderer Architektur, ein Befehl ausser der
  Reihe, eine unbekannte Datei, VXLAN von einer anderen Adresse als der des Nachbarn (NAT
  dazwischen).
- `NetinstallTraffic`, am Ende und bei Zeitüberschreitung: Rahmen empfangen und gesendet,
  Datagramme ohne passendes VXLAN, unbeantwortete des Geräts nach der Installation, Rahmen im
  Mitschnitt. Kam nichts an, sagt es das.
- `NETINSTALL_TIMEOUT` nennt, wo es stand (keine BOOTP-Anfrage, beim TFTP, Kernel geladen und
  stumm, beim Laden der Pakete, beim Übertragen) und wie viele Rahmen ankamen.
- **Mitschnitt** (`capture`, `Job.netinstallCapture`, pcap in Base64): jeder Rahmen des Tunnels
  in beide Richtungen, für Wireshark. Ohne den Lizenzschlüssel (`DSCV`, `OFFR` mit `x`
  überschrieben, auf jedem Port), ohne die Daten der Dateien (das Start-Skript enthält das Passwort; vom Paket
  bleibt der Kopf), bei TFTP-Blöcken nur ihr Kopf; jeder Rahmen höchstens 256 Byte, höchstens
  40000 Rahmen. Der Provisioner behält die der letzten fünf Netinstalls, bis zum Neustart.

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
- Mit `netinstall-cli` auf einem Linux-Host als Gegenstelle des VXLAN gingen zwei Läufe durch,
  einer mit leerer Konfiguration, einer mit zwei Paketen und Start-Skript; aus ihren
  Mitschnitten ist das Protokoll oben.
- Aufbau und Abbau auf lab-np2 von Hand (an einem freien Port in einer Bridge): der zweite
  Bridge-Eintrag, der VTEP geht mit dem VXLAN, `[find .id=*N]` im Skript des Schedulers.
- Der Job selbst am freien `ether10` von lab-np2 (2026-12-21, Neustart von Hand, das Archiv
  lokal, da die Sandbox MikroTik nicht erreicht): Bridge, VXLAN mit VTEP, Bridge-Ports und
  Scheduler-Eintrag wie oben angelegt; abgebrochen beim Warten auf BOOTP, danach war auf
  lab-np2 nichts mehr davon (`NetinstallTornDown` ohne Rest).

Der Provisioner selbst konnte den ganzen Weg im Lab nicht gehen: Die Sandbox erreicht das Lab
nur über SSH und empfängt kein UDP von dort.

## In Produktion (2026-12-21)

- Ein erster Lauf ging durch.
- Ein zweiter an einem hAP lite (RB941-2nD) blieb nach dem Boot-Kernel stehen: TFTP lief
  sauber (mipsbe, 5216848 Bytes in 2,8 s), dann fragte der Installationskernel jede Sekunde mit
  `DSCV` als `smips`, und der Server liess es als „andere Architektur“ unbeantwortet. Behoben:
  Der mipsbe-Kernel gilt auch für `smips`, die Pakete nach der Architektur aus `DSCV`. Im
  Mitschnitt stand der Schlüssel aus der Kopie an den zufälligen Port ungeschwärzt; auch das ist
  behoben.
- Der nächste Lauf am hAP lite ging durch.

## Offen

- Weitere Architekturen in der Zielumgebung (arm, arm64, mmips). Dass der Tunnel zum Pod trägt,
  zeigte der erste Lauf; der hAP lite lief nach der Korrektur durch.
- Der Offline-Vorrat in der Zielumgebung: die erste Füllung von MikroTik (im Lab nicht möglich,
  die Sandbox erreicht MikroTik nicht) und der Claim.
- Die Felder `0.0` und `no` in `DSCV`, die leere Zeile in `OFFR`, welche Optionen es ausser
  `removeBranding` gibt. Der Schlüssel wird nur zurückgegeben, nie gespeichert.
