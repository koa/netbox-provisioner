# Self-Service für Anwohner

Was davon gebaut ist; der Rest steht im [Konzept](concepts/self-service.md).

## Besitz

Ein Anwohner ist ein NetBox-Owner. Er bekommt Geräte, Ports fremder Geräte und VLANs über das
Feld `owner` ([netbox-modeling.md](netbox-modeling.md#besitz-anwohner)). Daraus folgt
(`topology::ownership`, `Topology::owned_by`):

- die Ports seiner Geräte,
- die WLANs auf seinen VLANs,
- die WLAN-Gruppen dieser WLANs.

Die Konfiguration der Geräte hängt nicht davon ab.

## Rollen

Der Provisioner entscheidet bei jeder Abfrage, wer der angemeldete Benutzer ist (`role`):

- **Admin:** `sub` in `auth_users` oder die Gruppe `admin` im Claim `groups`. Nur Admins
  dürfen die Wurzelfelder der Admins aufrufen, sonst `NOT_ALLOWED` ([Rechte](graphql.md#rechte)).
- **Anwohner:** sonst ein Benutzer, den NetBox als Mitglied eines Owners kennt. Gesucht wird
  mit `owner_list(filters: {users: {username: …}})` und dem Claim `preferred_username`, für
  30 s gemerkt. So wirkt eine Änderung der Mitglieder in NetBox spätestens nach 30 s.
- **Niemand:** weder das eine noch das andere, auch wenn NetBox nicht antwortet (mit Warnung
  im Log).

## Schnittstelle der Anwohner

Die Anwohner fragen dasselbe Schema wie die Admins (`/graphql`), aber nur seine Wurzelfelder
der Anwohner (`graphql::resident`, Guard `ResidentOrAdmin`). Die zeigen schlichte Objekte, nie
die Zugriffstypen der Admins. „Niemand“ bekommt nur seine Rolle (`me`, für jeden offen), damit
das UI sagen kann, woran es liegt.

- `me { role }`: `ADMIN`, `RESIDENT` oder `NOBODY`.
- `residents`: ein Anwohner bekommt sich selbst, ein Admin jeden Owner, den NetBox an einem
  Gerät, Port oder VLAN nennt (für die Support-Ansicht). Jeder mit:
  - **Ports**, nach Site, Gerät und Portname: die ihm gegebenen Ports fremder Geräte und die
    Ethernet-Ports seiner Geräte, ohne `lo`, Funk und Bridges. Zu jedem Port:
    - sein VLAN, wenn es ihm gehört;
    - ob dort ein fremdes VLAN liegt, ohne dessen Namen;
    - die Enden des Kabels (Gerät, Port, ob eigen).
  - **Netze:** seine VLANs mit VID, den Netzen der Adressen, die NetBox auf dem VLAN hat, und
    seinen WLANs (SSID, Passwort bei WPA, Zahl der APs der Gruppe). Ein WLAN einer Gruppe ohne
    `controller` fehlt, wie in der Konfiguration.

### Geräte im Netz

`networkDevices(resident, vlan)` (`graphql::resident::live`, die Leases und WLAN-Clients des
Konzepts in einer Abfrage) liest live, was in einem eigenen Netz hängt:

- die gebundenen Leases (`/ip/dhcp-server/lease`) der Router mit einem DHCP-Server im VLAN
  (ein Interface, das das VLAN ist, mit `dhcp`), nur Adressen in dessen IPv4-Netzen; der Name
  ist der des DHCP-Clients bis zum ersten Steuerzeichen;
- die Clients der WLANs auf dem VLAN, beim Controller ihrer Gruppe (sein CAPsMAN führt auch die
  Clients der CAPs), mit Access Point und Signal; das Band fehlt noch;
- beide über die MAC zusammengeführt, nach Adresse sortiert, Clients ohne Lease zuletzt.

Jedes Gerät wird einmal gelesen, Tabellen bis 10 s alt, alle Geräte zugleich. Wer nicht
antwortet, steht in `unreachable`: Seine Geräte fehlen, und das UI sagt das. Im Anwohner-UI
liest „Geräte im Netz“ in der Karte des Netzes auf Klick. Im Lab geprüft (2026-11-20) als `meier` und `huber`: Das Lab hat weder einen DHCP-Server noch
WLAN-Clients. Gelesen wurde lab-np2 als Controller (ein Login), die Liste war zu Recht leer; das
Zusammenführen ist mit Unit-Tests geprüft.

### Ändern

Jede Änderung ist der Plan eines Helfers (`graphql::resident::change`), erlaubt nur an
eigenen Objekten: ein Anwohner für seine Owner, ein Admin für jeden (Support-Ansicht). Sonst
lehnt der Server mit `NOT_OWNED` ab (`what`: `RESIDENT`, `DEVICE`, `PORT`, `SOCKET`, `VLAN`,
`WLAN` oder `LOCATION`, `id`: die NetBox-ID).

Gespeichert werden die Entwürfe des UI zusammen: `changes` ist eine Liste, jede Änderung
(`ResidentChange`, ein `@oneOf`) eine von:

- `wlan: { wlan, ssid, psk, enabled }`: Name, Passwort, ein/aus eines eigenen WLANs;
- `portVlan: { port, kind, vlan }`: eines seiner VLANs untagged an einem eigenen Port
  (`kind: INTERFACE`) oder einer eigenen Dose (`SOCKET`: der Switch-Port hinter der Wand, den
  die Dose zeigt), oder `vlan: null` für keines;
- `connectDevice: { device, port, kind, devicePort }`: eines seiner RouterOS-Geräte an einen
  eigenen Port, eine eigene Dose oder einen Port eines anderen eigenen Geräts;
  `devicePort` ist der Port des Geräts, ohne ihn sein Anschluss. Die Verbindung ist geroutet
  und wird an beiden Enden eingerichtet: Ein Port eines Geräts ohne RouterOS, bei einer Dose
  der Switch dahinter, nimmt keines (`NO_ROUTEROS` mit seinem Namen; `ResidentPort.routeros`);
- `disconnectDevice: <Gerät>`: eines seiner Geräte abhängen;
- `deviceRoom: { device, location }`: der Raum (NetBox-Location) eines seiner Geräte.

Die Abfragen:

- `changePlan(resident, changes)`: was gespeichert würde, für die Vorschau. Der Server plant
  die Änderungen in der Reihenfolge der Liste, jede auf dem Stand, den die vorherigen in NetBox
  lassen (`helper::sequence`), zu einem Plan. Die Vorschau nennt die Änderungen (ohne die
  Passwörter, nur dass es ein neues gibt) und die RouterOS-Geräte, deren Konfiguration sich
  ändert: die Geräte der Änderungen (ausser beim Raum) und der Schritte, bei einem WLAN die APs
  der Gruppe, bei einem Port mit einem VLAN über VXLAN die anderen Geräte mit diesem VLAN, wenn
  das Gerät dazukommt oder wegfällt (ihre VTEPs). Das ist eine Näherung (E33). Ein Switch ohne
  RouterOS ändert nur NetBox.
- `saveChange(resident, changes, fingerprint)`: schreibt den Plan, wenn er noch der gezeigte
  ist, in einem `NetboxWrite`-Job auf dem Gerät der ersten Änderung (wie die Helfer der Admins,
  mit Rückgängig dort).
  Im NetBox-Changelog steht „WLAN lab-wlan (Hans Meier für Familie Meier)“, im Journal
  „Gestartet von Hans Meier für Familie Meier“.
- `savedChange(job)`: wie das Speichern steht (`SAVING`, `SAVED`, `FAILED` mit dem Fehler), nur
  für den Anwohner des Jobs oder einen Admin.

Die Regeln des Helfers „WLAN ändern“ (`helper::wlan`, auch im Admin-Schema als `Helper.wlan`):

- SSID: 1 bis 32 Bytes, ohne Leerzeichen am Rand, in der WLAN-Gruppe eindeutig (gegen alle
  WLANs der Gruppe, auch fremde);
- Passwort: 12 bis 63 druckbare ASCII-Zeichen, nur für ein WLAN mit WPA-Passwort (die
  Sicherheit eines WLANs ändert ein Admin);
- ein- oder ausschalten: der Status `active` oder `disabled` am Wireless LAN; ausgeschaltet
  bleibt es in der Ansicht des Anwohners und zählt für eindeutige SSIDs mit;
- nichts geändert ist ein Fehler (`NOTHING_TO_CHANGE`).

Die Regeln für ein Netz am Port (der Helfer „VLAN am Port“, `helper::port_vlan`, dazu):

- der Port ist ein Ethernet-Port ohne Bridge, Adresse, Uplink und Kabel zu einem RouterOS-Gerät:
  den Port, an dem sein eigenes Gerät angebunden ist, stellt `connectDevice` um
  (`DEVICE_AT_PORT` mit dem Gerät);
- an seinem Kabel hängen nur Geräte des Anwohners (auch durch die Dose), sonst
  `FOREIGN_DEVICE_AT_PORT` mit dem fremden Gerät: ein anderes Netz schnitte ab, was dort hängt;
- eine Dose, deren Rear-Port zu keinem Switch-Port führt, ist `SOCKET_WITHOUT_PORT`;
- ohne VLAN ist es kein Mode und kein VLAN; ein Port ohne VLAN bekommt keines
  (`NOTHING_TO_CHANGE`).

Der **Anschluss** eines Geräts (`helper::connect_device::uplink_port`) ist sein Ethernet-Port
mit Kabel in einem Netz mit seinem Vorgänger im Management-Baum (`ManagementTree`, wie die
Watchdogs), ohne Vorgänger sein erster freier Ethernet-Port (ohne Kabel, Bridge, Adresse).
`residents` gibt ihn mit jedem Gerät, dazu seine Ethernet-Ports (`devices { routeros uplink
ports }`).

**Anschluss ändern** ist `connectDevice` an denselben Port mit `devicePort`: Der Plan räumt den
alten Link ab und legt ihn an den anderen Port des Geräts. Steckt das Kabel an einem anderen
Port als dem Anschluss von NetBox, sagt es `seenUplinks(resident)`: Der Router am anderen Ende
des NetBox-Kabels sieht das Gerät in seinen Nachbarn (`/ip/neighbor`, `neighbors::evaluate`)
mit dem Port, über den es sendet; ein NetBox-Port des Geräts, der nicht sein Anschluss ist, ist
ein Treffer. Jeder Router wird einmal gelesen (höchstens 10 s alt), alle zugleich; einer, der
nicht antwortet, steht in `unreachable`. Das UI zeigt beim Gerät „Das Kabel steckt an ether1,
nicht an ether2“ mit „ether1 übernehmen“; von selbst geschieht nichts. Ein Gerät ohne Kabel in NetBox hat keinen
Router zum Fragen: Es wird von Hand angeschlossen.

Gerät anschliessen (`helper::connect_device`, nur für Anwohner):

- an einem eigenen Port, einer eigenen Dose (dann der Switch-Port dahinter, das neue Kabel geht
  von der Front der Dose zum Gerät) oder einem Port eines anderen eigenen Geräts;
- was im Weg ist, geht zuerst, nacheinander auf dem Stand, den das davor lässt: die bisherige
  Verbindung des Geräts an seinem Port und am alten Anschluss („Verbindung abräumen“), was am
  Port oder in der Dose steckt, dort nur Geräte des Anwohners (sonst `FOREIGN_DEVICE_AT_PORT`),
  die Bridge, in der der Port des Routers oder der des Geräts ist („Aus Bridge lösen“ mit dessen
  VLANs; eine Verbindung braucht den Port für sich, die Bridge und ihre anderen Ports bleiben),
  und das VLAN des Ports (eine Verbindung hat Adressen, kein VLAN);
- dann „Verbindung“ (Kabel, `/31` des Transfer-Pools, `ospf`, MTU, Labels) und, wo es fehlt,
  „Loopback“; jeder Teil auf der Vorschau der davor gerechnet, seine Schritte dahinter
  (`NetboxPlan::append`);
- ein Gerät ohne Port für den Anschluss ist `NO_UPLINK_PORT`;
- zwei Geräte an denselben Port in einem Speichern sind `TWO_DEVICES_AT_PORT` (ein Kabel pro
  Port; sonst nähme das zweite dem ersten unbemerkt den Platz). Die Oberfläche lässt das gar
  nicht erst zu: ein Port, zu dem ein Entwurf ein Gerät bringt, bietet kein weiteres an, und ein
  Entwurf eines zweiten Geräts dorthin nimmt den des ersten weg.

Gerät abhängen ist „Verbindung abräumen“ an seinem Anschluss, geschrieben vom Router am anderen
Ende. Abgelehnt wird es, solange an einem anderen Port des Geräts ein fremdes Gerät hängt (es
speist es oder erreicht es über ihn): `FOREIGN_DEVICE_BEHIND`. Das Gerät bleibt in NetBox und gehört
weiter dem Anwohner.

Der **Raum** eines Geräts (`helper::device_location`, der Helfer „Raum eines Geräts“) ist seine
NetBox-Location. `residents` gibt die Locations aller Sites, in denen der Anwohner Ports, Dosen
oder Geräte hat (`locations`, nach Site und in der Reihenfolge des Gebäudes), und die Location
jedes Geräts (`devices { location }`). Eine Location einer anderen Site ist `NOT_OWNED`. Ein
RouterOS-Gerät ohne eigenen Tenant hat die Zugangsdaten vom Tenant seiner Location: Eine
Location, die ihm andere gäbe, ist `OTHER_CREDENTIALS`, sonst käme der Provisioner nicht mehr
darauf. Der Raum ändert nur NetBox, an keinem Gerät die Konfiguration. Wie die Ansicht ein
Gerät in einem anderen Raum als seine Dose zeigt, steht unter [Anwohner-UI](#anwohner-ui). Im Lab geprüft (2026-11-20): lab-wap
nach „1. OG › Wohnung Meier“, dann nach „1. OG“, meier-pc nach „1. OG › Wohnung Meier“; das
Rollout danach hatte nichts zu tun.

Ob eine Änderung erlaubt ist (eigene Objekte, was im Weg ist), prüft jede auf ihrem Stand.
Ob Geräte abgeschnitten werden, prüft der ganze Plan, denn die Geräte bekommen ihn auf einmal:
Ein RouterOS-Gerät, das vorher eine Wurzel des Management-Baums erreicht, erreicht danach auch
eine. Ist es fremd, ist das `FOREIGN_DEVICE_CUT_OFF`. Ist es ein eigenes, ist es `CUT_OFF`,
ausser es wird abgehängt oder erreicht seine Wurzel über ein abgehängtes Gerät. Geprüft wird
bei `changePlan` und noch einmal bei `saveChange`. Die Vorschau nennt die Kabel, die wegkommen und dazukommen
(`cablesRemoved`, `cablesAdded`), die Geräte, die bis zum Ausrollen weg sind (`cutOff`), und
die RouterOS-Geräte, an denen ein Schritt etwas ändert.

Im Lab geprüft (2026-11-20, noch mit einer Änderung pro Speichern): Meier hängte lab-wap von
lab-np2 ether3 ab und wieder an. Danach legte er dessen Anschluss in NetBox auf ether2, das
Kabel blieb an ether1. Die Seite zeigte „Das Kabel von lab-wap steckt an ether1“, und „ether1
übernehmen“ wurde gespeichert. Der Batch
(neue `/31`, neue OSPF-Schlüssel beider Enden) lief mit leerem Diff danach durch. Dabei
verliert ein Port, der eine Zeit lang Anschluss war, sein Label: Die Verbindung benennt ihn nach
dem Gerät am anderen Ende, das Abräumen leert es. So gewollt (E31, 2026-11-25): Ein Label, das
nicht zum Kabel passt, wiegt schwerer als ein verlorenes.
Beim ersten Durchgang: NetBox
bekam den neuen Link (`/31`, Kabel, `ospf`, Labels), der alte ging weg; der Batch beider Geräte
lief mit leerem Diff danach durch, die OSPF-Authentisierung blieb. Gefunden und behoben wurden
dabei zwei Fehler, die jedes Umnummerieren eines Links trifft: die verlorenen OSPF-Zugangsdaten
([OSPF-Authentisierung](ospf-auth.md)) und das Ping-Ziel des PoE-Ports
([Watchdog](watchdog.md)). Offen ist das Wartefenster danach (E30).

Die Passwörter stehen weder im Fingerprint noch im Job-Log (`•••`); das alte bleibt für
Rückgängig nur im Speicher, NetBox-Jobs werden nicht auf die Platte geschrieben. Auf die Geräte
kommt die Änderung über das automatische Rollout (C20); ein Gerät, das nicht selbst ausrollt,
wartet auf die Freigabe eines Admins.

Im Lab geprüft (2026-11-18, Keycloak und Lab-NetBox mit `local/netbox/seed-residents.py`):

- `meier` und `huber` sehen nur ihr Eigenes.
- `admin` sieht beide.
- `reader` bekommt die Rolle `NOBODY` und keinen Anwohner.
- `meier` bekommt an `/graphql` ebenfalls `403`.

## Anwohner-UI

Nach dem Login fragt das UI zuerst `me { role }` am Endpunkt der Anwohner (`app::RoleGate`):

- Ein **Admin** bekommt die Seiten der Admins und dazu in der Kopfleiste „Anwohner“ (`/tenant`, ein Anwohner
  `/tenant/<owner>`, gewählt im Kopf mit ▾; die alten Pfade `/residents` und `/resident/<owner>`
  leiten weiter):
  die Support-Ansicht mit der Wahl des Anwohners und der Ansicht, wie er sie sieht.
- Ein **Anwohner** bekommt nur „Mein Netz“ (`pages::residents`), ohne Kopfleiste und ohne
  Routen der Admins. Hat er mehrere Owner, steht jeder mit seinem Namen da.
- **Niemand** bekommt den Hinweis, dass ein Admin ihn bei seinem Haushalt eintragen muss.

Die Ansicht (`components::resident`) hat drei Tabs nach dem Prototyp. Geändert wird direkt
in den Karten; jede Änderung ist ein **Entwurf** (`drafts`, einer pro Element): Die Karte trägt
„ungespeichert“ und „Zurücksetzen“, oben steht mitscrollend „n ungespeicherte Änderungen“ mit
„Vorschau und speichern“ und „Alle verwerfen“; jeder Tab trägt die Zahl seiner Entwürfe als
Badge. Eine Auswahl, die dem gespeicherten Stand entspricht, ist kein Entwurf.

- **Dosen und Geräte:** nach Site gruppiert, darin ein Rahmen pro Raum (die Location samt
  ihren übergeordneten, „1. OG › Wohnung Meier“). Jede Zeile zeigt links die Dose oder den
  Port: das Label, sonst Wand und Buchse („Büro Ecke links“) oder den Port-Namen, darunter
  „Dose …“, „Port … von …“ oder „Port … an …“. Dann folgt das Kabel, rechts das Gerät am
  anderen Ende (bei einer Dose: was eingesteckt ist). Ohne Kabel steht rechts das Netz des
  Ports, „Netz des Betreibers“ oder gestrichelt „Kein Netz“. Links lässt sich wählen:
  - „Netz“ (eines seiner Netze oder „Kein Netz“), wo nur eigene Geräte ohne Anbindung am
    Kabel hängen;
  - „Oder Gerät anschliessen“ an einem freien Port mit RouterOS (bei einer Dose: am Switch
    dahinter); sonst sagt die Zeile „Hier kann kein Gerät angeschlossen werden“ und warum;
  - „Gerät entfernen“, wo ein angebundenes eigenes Gerät hängt.

  Die Karte eines eigenen Geräts hat neben dem Namen „Raum ändern“ (ein Dialog „Wo steht …?“;
  steht es woanders als die Dose: „in …“). Ein RouterOS-Gerät zeigt dort „Angeschlossen an“
  (die freien Ports und Dosen, „Nicht angeschlossen“) und seinen „Anschluss“ (seine Ports).
  Sieht der Router das Kabel an einem anderen Port, kommt eine Warnung mit „… übernehmen“.

  Steht ein Gerät in einem anderen Raum als die Dose, verweist die Dose nur dorthin („Steht in
  …, siehe dort“). Das Gerät hat dann im eigenen Raum eine Zeile („Patchkabel von …“, bei einem
  Port „Kabel von …“). Eine eigene Zeile hat auch ein RouterOS-Gerät ohne Anbindung („Nicht
  angeschlossen“) oder eines am Port des Betreibers. Keine Zeile hat der Port, über den ein
  eigenes Gerät angebunden ist (sein Anschluss, oder sein Port in einer eigenen Dose): Dieses
  Kabel zeigt die Karte des Geräts. Auf dem Telefon stapeln sich die Karten, das Kabel steht
  senkrecht.
- **Netze:** eine Karte „Netz …“ pro VLAN (mit der SSID in Klammern, wo sie abweicht), darin
  der Schalter „WLAN „…““ und, eingeschaltet:
  - Name und Passwort, je mit „Ändern“ und „Übernehmen“ (geprüft wie im Backend);
  - das Passwort zeigen oder „Zufällig erzeugen“ (16 Zeichen aus der Zufallsquelle des
    Browsers, ohne 0, O, 1, l und I);
  - „QR-Code zum Verbinden“: ein Dialog mit dem Code für die Kamera eines Telefons
    (`WIFI:T:WPA;S:…;P:…;;`, ein offenes WLAN mit `T:nopass`, Sonderzeichen maskiert; gezeichnet
    mit der Crate `qrcode`), dem Namen und dem Passwort. Mit einem Entwurf zeigt er den Entwurf
    und warnt, dass der Code erst gilt, wenn die Änderung auf den Geräten ist;
  - die Zahl der Access Points.

  Ausgeschaltet steht „Aus: Das Netz gibt es nur per Kabel.“ Darunter „Per Kabel an“: eine
  Tabelle der Dosen und Ports des Anwohners mit dem Netz, wie gespeichert und so benannt wie im
  Tab „Dosen und Geräte“, daneben was am anderen Ende ihres Kabels hängt (an einer Dose das
  eingesteckte Gerät). Dann die „Geräte im Netz“ als Tabelle: das Gerät mit seiner Adresse
  darunter, und wo es im WLAN ist, der Access Point mit Band und Signal darunter. Beide
  Tabellen haben zwei Spalten und stehen bündig mit dem Text der Karte, so passen sie auch auf
  ein Telefon (die Karten sind auch auf breiten Bildschirmen schmal); vorher waren die Dosen
  eine Zeile mit Kommas und die Geräte eine Liste, beides bei vielen Einträgen unübersichtlich.

- **Änderungen** (`changes`): jede gespeicherte Änderung, die neueste zuerst, mit wann und
  von wem, „n von m Geräten haben sie“ und pro Gerät ein Label („ausgerollt“, „wird
  ausgerollt“, „wartet“, „wartet auf einen Admin“ mit dem Grund (bei Richtfunk: eine komplexe Anpassung, die
  nicht automatisch ausgerollt werden kann und die der Support übernimmt, Z58), „wartet, Gerät nicht
  erreichbar“, „nicht ausgerollt“, „wird von einem Admin angewendet“), alle 15 s neu gelesen;
  aus dem [Stand pro Änderung](auto-rollout.md#stand-pro-änderung).

Die **Vorschau** („Das ändert sich“, `save_dialog`) plant alle Entwürfe zusammen (`changePlan`
mit einer Liste). Sie sagt in Worten, was sich ändert, warnt vor Geräten, die bis zum
Ausrollen weg sind, nennt die Geräte mit neuer Konfiguration und sagt, was Geräte daran
merken. „Speichern“ schreibt alles in einem Job, wartet darauf und sagt dann „In NetBox
gespeichert“, ohne zu behaupten, dass es schon ausgerollt ist. Das UI schickt die Entwürfe in
der Reihenfolge, in der jede Änderung NetBox so vorfindet, wie sie es braucht
(`Drafts::changes`): erst Geräte abhängen und anschliessen (beides macht die Ports frei, die
sie verlassen), dann Netze von Ports, Räume, WLANs. Ein Gerät, das an einen Port kommt, nimmt
dessen Netz weg; ein Netz-Entwurf dort entfällt, und die Wahl des Netzes fehlt, solange es
kommt. Ein Port nimmt nur ein Gerät: ist eines unterwegs dorthin, bietet er kein weiteres an
(„doch nicht“ nimmt es weg), und ein Entwurf eines zweiten dorthin ersetzt den ersten.

Der Tab „Änderungen“ zeigt jede gespeicherte Änderung mit dem Stand pro Gerät
([Stand pro Änderung](auto-rollout.md#stand-pro-änderung)). „Zurücknehmen“ an einer Änderung
holt deren Stand davor (`undoChange`) und macht daraus Entwürfe, wie sie eine Bearbeitung von
Hand machte (ein Teil, der schon so ist, entfällt), und öffnet die Vorschau; gespeichert wird
es wie jede Änderung und lässt sich selbst wieder zurücknehmen. Ein zurückgenommener
Anschluss gibt dem Port auch sein Netz von davor zurück (der Anschluss hat es weggenommen, auch
aus einer Bridge); nicht das des Betreibers, und nicht wo davor ein eigenes Gerät hing (das
kommt mit seinem Anschluss zurück). In die Bridge kommt der Port nicht zurück: das Netz liegt
als VLAN am Port an. Ist schon alles wie davor,
sagt das UI das. Auch eine nicht ausgerollte Änderung lässt sich zurücknehmen: Sie steht in
NetBox, bis jemand sie ändert.

Geräte pro Port aus den Leases und die Status-Labels (C21) beschreibt das
[Konzept](concepts/self-service.md#anwohner-ui).

Die folgenden Lab-Tests bis 2026-11-20 liefen noch mit dem UI davor (ein Dialog pro
Änderung, „WLAN ändern“, „Netz ändern“) und mit einer Änderung pro Speichern.

Geprüft mit Playwright im Lab (2026-11-18) als `meier` (auch in Telefonbreite), `huber`,
`reader` und `admin`; die Dosen (`wohnung-meier`, `wohnung-huber` hinter `lab-keller-switch`, Geräte ohne
RouterOS, in den Locations „1. OG › Wohnung …“) am 2026-11-19 als `meier` und `huber`.

„WLAN ändern“ im Lab geprüft (2026-11-19) als `meier`, auch in Telefonbreite: `lab-wlan` mit
`lab-np2` als Controller (das Custom Field `controller` der Gruppe zeigte seit 2026-10-31 auf ein
gelöschtes Gerät). Ein zufälliges Passwort und die SSID hin und zurück gespeichert; nach der
Freigabe des Admins rollte das automatische Rollout lab-np2 aus, danach war sein Diff leer.
lab-wap ist nicht in der Gruppe: ihm fehlt das Paket `wireless` für einen CAP. Ebenso
`lab-wlan` aus- und wieder eingeschaltet: ausgeschaltet nahm das Rollout die Konfiguration
`lab-wlan` und VLAN 104 von der Bridge von lab-np2, `lab-gast` blieb allein mit seiner VLAN im
Datapath der CAPs; eingeschaltet kam alles zurück, beide Male danach ein leerer Diff.

„Netz ändern“ im Lab geprüft (2026-11-20) als `meier` in Telefonbreite: lab-wap `ether2`
(„Kunde“) von keinem Netz auf `lab-wlan` und zurück. Die Vorschau nannte lab-wap und lab-np2
(sein VTEP zu lab-wap); lab-np2 hielt das automatische Rollout an, bis der Admin freigab, dann
rollte es beide zusammen aus (lab-wap bekam Bridge und VXLAN zu lab-np2), danach waren beide
Diffs leer. Für Meiers Dose (hinter `lab-keller-switch` ohne RouterOS) sagt die Vorschau, dass
sich nur NetBox ändert. `ether3` von lab-crs125 blieb ungetestet: Dort baute `lab-wlan` mit
seinem VXLAN die Switch-Tabellen des CRS125 auf VLAN-Filtering der Bridge um.

Die Entwürfe im Lab geprüft (2026-11-21) als `meier`, auch in Telefonbreite: meier-pc in
einen anderen Raum und Meiers Dose auf „Kein Netz“, zusammen in einem Job gespeichert und
zusammen wieder zurück. Dazwischen zeigte die Ansicht meier-pc als „Patchkabel von
Wohnzimmer“ im anderen Raum; lab-np2 hatte einen Diff (die Bridge-VLAN zum Switch), danach
wieder keinen. Raum-Dialog, „Gerät entfernen“, ein Netz an „Kunde“ und der WLAN-Name sind nur
bis zur Vorschau geprüft.
