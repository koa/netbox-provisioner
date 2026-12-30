# Konzept: Konten auf den Geräten und Notzugang

Stand: Entwurf (2026-12-30). Das Verhalten von RouterOS ist auf einem CHR 7.24.6 geprüft (siehe
„Geprüft“); Token, Browser und Winbox sind noch offen (siehe „Noch zu prüfen“). Aufgabe C27 in
[todo.md](../todo.md). **Vor der Umsetzung wird die Oberfläche überarbeitet**; die Seiten hier
(Notzugang, WebFig öffnen, Schlüssel) richten sich dann nach der neuen Oberfläche.

## Ziel

- Aus dem Internet kommt man nur noch mit einem SSH-Schlüssel auf ein Gerät, nie mit einem
  Passwort.
- Kein Passwort gilt auf mehr als einem Gerät. Wer eines kennt oder abgreift, kommt nur auf
  dieses eine.
- Ein Mensch kommt im Alltag ohne bekanntes Passwort auf WebFig.
- Im Notfall kommt man **lokal** auf jedes Gerät, auch ohne Provisioner, ohne Server und ohne
  IP-Verbindung. Das Passwort dafür wird nach dem Gebrauch ausgetauscht.
- Den Notzugang entsperrt ein FIDO-Token (USB oder NFC am Telefon), nicht ein getipptes
  Passwort.

## Heute

- Pro Credential-Satz (`mikrotik_credentials`) **ein** Konto, `user` (Standard `admin`) mit einem
  Passwort, das auf allen Geräten dieses Satzes gleich ist. Der Provisioner meldet sich damit an,
  Menschen auch. Wechseln geht über `previous_password` (A9).
- Vom Uplink lässt die Perimeter-Firewall ([Firewall](../firewall.md)) nur SSH herein, gebremst
  durch die Bruteforce-Stufen; API und WebFig (`www-ssl`) hören nur auf `api_networks`.
- Der Provisioner meldet sich auch per SSH mit dem Passwort an: Upload beim Update (SCP) und
  Login am Nachbarn bei der Ersteinrichtung. Hat das Konto einen SSH-Schlüssel, schaltet er dafür
  `/ip ssh password-authentication` kurz von `yes-if-no-key` auf `yes`
  (`update::allow_password_login`). Bei `no` schaltet er nicht, das Update scheiterte.
- MAC-Telnet und die Neighbor Discovery laufen auf der Liste `maintenance`: Ports zu Geräten mit
  RouterOS, Funkstrecken und alle freien Ethernet-Ports
  ([Update-Fallback](../update-fallback.md#mac-server-auf-den-wartungs-ports)). Vor Ort kommt man
  also mit einem Notebook an einem freien Port per MAC-Telnet oder MAC-Winbox auf das Gerät.

## Die Konten

| Konto | Wer | Anmeldung | Herkunft (`address`) | Gruppe |
|---|---|---|---|---|
| `netbox-provisioner` | der Provisioner | API mit Passwort, SSH/SCP mit eigenem Schlüssel | leer | `netbox-provisioner` |
| `<person>`, z. B. `akoenig` | eine Person | SSH mit Schlüssel, von überall | leer | `netbox-person` |
| `<person>-local` | dieselbe Person, im Notfall | Notfallpasswort: SSH, WebFig, Winbox aus dem eigenen Netz; MAC-Telnet, MAC-Winbox, RoMON | eigene Netze und `fe80::/10` | `netbox-person` |
| `<person>-web` | eine Person, befristet | WebFig mit Zufallspasswort | `api_networks` | `full` oder `read` |
| `admin` | niemand mehr | – | – | `disabled=yes` |

### `netbox-provisioner`

- Passwort **pro Gerät**, abgeleitet aus einem Geheimnis der Konfiguration wie die WireGuard-
  Schlüssel (`wireguard_secret`): `HMAC(secret, Geräte-ID)`. Kein Mensch kennt es.
- Eigener SSH-Schlüssel (ed25519, in der Konfiguration), für Update-Upload und Nachbar-Login.
  Damit braucht der Provisioner kein Passwort mehr über SSH und schaltet
  `password-authentication` nicht mehr um.
- Eigene Gruppe ohne `web`, `winbox`, `telnet` und `rest-api`: Sein Passwort taugt für WebFig
  und Winbox nichts. API, SSH und SCP gehen damit (CHR).

### Persönliche Konten: zwei pro Person

Lokales SSH mit Passwort bleibt (Z69): Es rettete schon, wo MAC-Telnet von einem Router zum
nächsten nicht durchkam. Ein Konto allein kann aber nicht „Schlüssel von überall, Passwort nur
lokal“: `address` gilt auch für die Anmeldung mit Schlüssel (CHR). Darum zwei Konten:

**`<person>`, mit Schlüssel**

- Die Personen und ihre öffentlichen SSH-Schlüssel stehen in der Konfiguration (eine Liste pro
  Person, ed25519 oder ed25519-sk). Jedes Anwenden gleicht `/user` und `/user/ssh-keys` damit ab:
  Fehlende kommen dazu, entfernte verschwinden.
- `address` bleibt **leer**: SSH mit Schlüssel geht von überall.
- Das Passwort ist zufällig und niemandem bekannt. Mit `password-authentication=yes-if-no-key`
  (bleibt, wie es ist) kommt das Konto per SSH nie mit Passwort herein, weil es Schlüssel hat.

**`<person>-local`, mit dem Notfallpasswort**

- Kein Schlüssel, das Passwort ist das **Notfallpasswort** dieses Geräts (siehe unten).
- `address`: die eigenen Netze (die obersten Prefixe der Organisation aus NetBox, IPv4 und IPv6)
  und `fe80::/10`. SSH von Router zu Router geht so über eine Transfer- oder Loopback-Adresse und
  auch über Link-Local (`/system ssh address=fe80::…%ether2`), wenn die IP-Konfiguration kaputt
  ist (CHR). Aus dem Internet wird es abgewiesen, obwohl die Perimeter-Firewall SSH vom Uplink
  hereinlässt.
- MAC-Telnet, MAC-Winbox und SSH über RoMON beachten `address` nicht (CHR, MAC-Winbox noch zu
  prüfen) und gehen damit immer, sobald man an einem Port der Liste `maintenance` hängt.
- WebFig hört nur auf `api_networks`; Winbox ist heute in allen inneren Netzen offen
  (`setup_services` schränkt es nicht ein) und bekäme dieselbe Einschränkung wie WebFig.

Gruppe `netbox-person` für beide: alles ausser `api` und `rest-api`, damit kein Passwort einer
Person für Skripte über die API taugt. Bewohner bekommen ihre Konten auf demselben Weg, mit
weniger Rechten (Z70; welche, ist noch auszuarbeiten).

### Befristete WebFig-Konten

Für den Alltag, damit das Notfallpasswort im Notfall bleibt:

1. Der Admin klickt auf der Geräteseite „WebFig öffnen“ (angemeldet über Keycloak, dort mit
   WebAuthn).
2. Der Provisioner legt `<person>-web` mit einem Zufallspasswort an, `address` auf
   `api_networks`, Gruppe `full` oder auf Wunsch `read`, und einen Scheduler-Eintrag
   `netbox-provisioner-expire-<person>-web`, der das Konto nach der Frist (Standard 8 h) entfernt,
   seine Sitzungen beendet und sich selbst löscht. Rechte des Eintrags:
   `read,write,policy,sensitive,reboot` (`/user active remove` braucht `reboot`, CHR).
3. Die Seite zeigt das Passwort mit Kopierknopf und öffnet WebFig.
4. Nach der Frist oder auf „Zugang beenden“ entfernt der Provisioner Konto, Sitzungen
   (`/user/active/remove`) und Eintrag selbst. Der Eintrag auf dem Gerät tut es auch ohne ihn.
5. Der Provisioner protokolliert, wer wann welchen Zugang angefordert hat.

### `admin`

Erst wenn auf einem Gerät `netbox-provisioner` und mindestens ein `<person>-local` mit
bestätigtem Notfallpasswort da sind, wird `admin` gesperrt (`disabled=yes`, nicht entfernt: ein
Reset bringt es ohnehin zurück). Die Ersteinrichtung bleibt, wie sie ist: Sie setzt das Passwort
von `admin`, das erste Anwenden legt die Konten an.

## Notfallpasswort

### Berechnet, nicht gespeichert

Jede Person hat einen **Hauptschlüssel** K (256 Bit, zufällig, einmal erzeugt). Das
Notfallpasswort eines Geräts ist:

```
Notfallpasswort = Kodierung(HMAC-SHA256(K, "netbox-provisioner emergency v1" 0x00 Geräte-ID 0x00 Generation))
```

- **Geräte-ID** ist die NetBox-ID, nicht der Name: Ein Umbenennen ändert das Passwort nicht. Die
  Liste der Geräte (ID, Name, Site, Standort) liegt bei der App; vor Ort findet man das Gerät
  über den Namen (Identity), den MAC-Winbox und MAC-Telnet vor der Anmeldung zeigen.
- **Generation** zählt pro Gerät hoch, wenn ein Notfallpasswort ersetzt wird.
- **Kodierung:** 20 Zeichen aus Kleinbuchstaben und Ziffern ohne Verwechsler (ohne `0 o 1 l i`,
  31 Zeichen, rund 99 Bit), in Gruppen zu vier: `k7fm-q3xa-pw9d-h2nc-t6rb`. Auf dem Telefon wird
  kopiert, abgetippt wird nur zur Not. RouterOS nimmt das über API und SSH an (CHR, auch 200
  Zeichen und Sonderzeichen).

### Die Schlösser

K liegt nirgends im Klartext, sondern verschlüsselt (AES-256-GCM) in einer **Schlüsseldatei**,
einmal pro Schloss:

- jeder FIDO-Token der Person, über die WebAuthn-Erweiterung PRF (CTAP `hmac-secret`; beide
  geprüften Tokens haben es);
- eine Passphrase (Argon2id), nur als letzte Rettung, wenn alle Tokens weg sind. Eine falsche
  Passphrase meldet GCM sofort.

Ohne Token oder Passphrase ist die Datei wertlos. Sie darf deshalb an mehreren Orten liegen: in
der App, auf dem Provisioner, auf einem USB-Stick, als QR-Code auf Papier. Dazu gehören die
Geräteliste und pro Gerät die bestätigte Generation, beides nicht geheim.

**Domain:** WebAuthn bindet einen Token-Schlüssel an die RP-ID (eine Domain). Die RP-ID ist
standardmässig die übergeordnete Domain des Provisioners, nicht sein Hostname, damit ein Umzug
auf einen anderen Hostnamen darunter die Schlüssel nicht entwertet; die Konfiguration kann sie
überschreiben (Z71).

### Die App für den Notzugang

Ein eigener, kleiner Teil des Frontends unter der Adresse des Provisioners, als PWA mit eigenem
Service Worker, getrennt von der übrigen Oberfläche: Ein Update der grossen Oberfläche darf ihn
nicht brechen, und offline braucht es nur:

1. Geräteliste mit Suche (Name, Site, Standort).
2. Entsperren: Token einstecken oder ans Telefon halten. K bleibt entsperrt, bis die App
   geschlossen wird oder einige Minuten nichts geschieht.
3. Gerät antippen: Das Passwort der bestätigten Generation erscheint mit Kopierknopf, das Gerät
   ist **dirty**. Läuft ein Austausch noch (siehe unten), stehen beide Generationen da, die neue
   zuerst. Ist der Stand der App alt, zeigt sie dazu die nächste Generation.
4. Online gleicht sie Geräteliste und Generationen mit dem Provisioner ab und zeigt das Alter
   ihres Stands.

Der Speicher des Browsers wird mit `navigator.storage.persist()` angefordert; geht er doch
verloren, kommt die Schlüsseldatei von einem der anderen Orte zurück.

### Ohne Browser: Kommandozeile

WebAuthn geht nicht aus einer lokalen Datei (`file://`). Für den Fall, dass weder App noch
Provisioner da sind, gibt es ein Kommandozeilen-Werkzeug (Rust, libfido2), das den Token direkt
anspricht, dieselbe RP-ID angibt und dasselbe Passwort rechnet. Laut Spezifikation ist der Salt
für `hmac-secret` bei PRF `SHA-256("WebAuthn PRF" 0x00 Eingabe)`; das Werkzeug macht dasselbe
(vor dem Bau mit beiden Tokens zu prüfen). Es liegt neben der Schlüsseldatei auf dem USB-Stick.

### Welche Generation gilt: der Kommentar am Konto

Ein Passwort lässt sich aus RouterOS nicht lesen. Der Provisioner schreibt deshalb im selben
Schritt wie das Passwort den Kommentar des Kontos:

```
netbox-provisioner: emergency key <Schlüssel-Nr.> generation <n>
```

Passwort und Kommentar kommen beim Fallback (Backup laden) **gemeinsam** zurück, und nach einem
Reset sind beide weg (CHR). Weicht der Kommentar von der App ab, gilt das Gerät.

### Austausch (Rotation)

Pro Gerät, unabhängig von den anderen. Ein unerreichbares Gerät bleibt dirty, bis es erreichbar
ist; bis dahin gilt sein altes Notfallpasswort weiter, aber nur lokal.

1. Ein Gerät wird dirty, wenn die App sein Passwort zeigt, oder wenn der Provisioner eine
   Anmeldung von `<person>-local` findet: Jede ist eine mit dem Notfallpasswort, denn das Konto
   hat keinen Schlüssel. Er sieht sie an `last-logged-in` (übersteht den Neustart) und im Log
   (Weg und Herkunft, geht beim Neustart verloren; CHR).
2. Sobald App (mit entsperrtem K), Provisioner und Gerät verbunden sind, rechnet die App das
   Passwort der Generation n+1 und merkt sich „Austausch auf n+1 läuft“ (in der Schlüsseldatei,
   auch beim Provisioner).
3. Der Provisioner setzt Passwort und Kommentar, nach dem Ende eines Fallbacks, wie heute
   `set_current_password` im Schritt `Finishing`. Er speichert das Passwort nicht.
4. Meldet er Erfolg, wird n+1 die bestätigte Generation, das Gerät ist sauber.

Der Provisioner kennt so nie ein Notfallpasswort, sondern reicht es nur durch.

**Neues Gerät:** Es hat noch kein `<person>-local`. Das legt der Provisioner bei der nächsten
Gelegenheit mit App an (Generation 1); bis dahin bleibt `admin` aktiv.

**Hauptschlüssel wechseln** (Token verloren, K kompromittiert): neuer K mit den verbliebenen
Schlössern, die Geräte wechseln einzeln (Schlüssel-Nr. im Kommentar), der alte K bleibt in der
Datei, bis das letzte Gerät gewechselt hat; die App zeigt, welche fehlen. Ein Gerät, das nie mehr
auftaucht, kommt aus NetBox heraus.

## Geprüft (CHR 7.24.6, 2026-12-30)

- **`address` am Konto** gilt für API, SSH mit Passwort **und mit Schlüssel** und WebFig, nicht für
  MAC-Telnet und nicht für SSH über RoMON. Es nimmt IPv4- und IPv6-Netze gemischt
  (`10.0.2.0/24,fd00::/8`). Mit `192.168.77.0/30,fe80::/10` kommt ein Konto ohne Schlüssel per
  SSH vom Nachbarn herein, über dessen Adresse am Kabel und über Link-Local
  (`/system ssh address=fe80::…%ether2`), von anderswo nicht.
- **`/ip ssh password-authentication`**: `yes`, `yes-if-no-key` (Standard), `no`.
  - `yes-if-no-key`: Ein Konto mit Schlüssel kommt per SSH (auch über RoMON) nicht mit Passwort
    herein; MAC-Telnet und WebFig gehen mit Passwort.
  - `no`: SSH mit Passwort geht für niemanden, auch nicht über RoMON; mit Schlüssel geht es, SCP
    mit Schlüssel auch; API, WebFig und MAC-Telnet mit Passwort gehen weiter.
- **Schlüssel:** `ed25519-sk` wird importiert (`key-type=ed25519-sk`), `ecdsa-sk` nicht.
  `publickey-authentication-options`: `none`, `touch-required` oder `verify-required` (nur
  einer); normale ed25519-Schlüssel gehen mit jedem davon.
- **`/user`**: `name`, `group`, `password`, `address`, `comment`, `disabled`,
  `inactivity-timeout`, `inactivity-policy`; gelesen `last-logged-in` und `expired`. **Keine
  Ablaufzeit.** `last-logged-in` ändert sich bei jeder erfolgreichen Anmeldung (API, SSH, WebFig,
  MAC-Telnet) und übersteht den Neustart.
- **Konto entfernen** beendet seine WebFig-Sitzung, eine offene SSH-Sitzung nicht.
  `/user/active/remove` beendet sie („logout requested“). Ein Scheduler braucht dafür das Recht
  `reboot` (mit `read,write,policy,sensitive` allein: „not enough permissions“).
- **Gruppe ohne `web`, `winbox`, `telnet`, `rest-api`**: API, SSH und SCP gehen, WebFig weist ab.
- **Backup laden** bringt Passwort und Kommentar des Kontos gemeinsam zurück.
- **Log**: `user <name> logged in from <IP oder MAC> [by romon <id>] via api|ssh|web|mac-telnet`,
  `login failure for user <name> from … via …`; `extra-info` mit `app`, `duser`, `outcome`, `src`.
- **Passwörter** mit 24 (gruppiert), 64 und 200 Zeichen und mit `$ " \ ; [ ] { } ? = # '`, Leerzeichen
  gehen über API und SSH.

## Noch zu prüfen

Vor dem Bau, mit dem Besitzer der Tokens:

- PRF mit beiden Tokens per USB in Firefox und Chrome, per NFC auf dem Telefon (Betriebssystem
  und Browser offen); dafür eine Testseite im Provisioner.
- Die PWA: installieren, offline starten, `persist()` gewährt.
- Keycloak mit WebAuthn, zuerst im Lab.
- Das Kommandozeilen-Werkzeug rechnet mit beiden Tokens dasselbe wie der Browser.

Im Lab, mit Winbox (in der Sandbox gibt es keinen Client):

- Winbox und MAC-Winbox mit einem Konto mit `address`: Gilt es für Winbox, wie für WebFig, und für
  MAC-Winbox nicht, wie für MAC-Telnet?
- RoMON über Winbox mit einem Konto mit `address`.
- MAC-Telnet auf echter Hardware an einem Port der Liste `maintenance`.

## Entschieden (2026-12-30)

- **Z69** Lokales SSH mit dem Notfallpasswort bleibt: zwei Konten pro Person, `<person>` mit
  Schlüssel und `<person>-local` mit dem Notfallpasswort und `address` auf die eigenen Netze.
- **Z70** Bewohner mit eigenen Credentials bekommen persönliche Konten wie die Admins, wohl mit
  weniger Rechten; welche, ist noch auszuarbeiten.
- **Z71** Die RP-ID für WebAuthn ist standardmässig die übergeordnete Domain des Hostnamens,
  unter dem der Provisioner läuft, in der Konfiguration überschreibbar. Ein späterer Wechsel auf
  eine ganz andere Domain ist nicht fatal: Das Kommandozeilen-Werkzeug ist an keine Domain
  gebunden, entsperrt die Schlüsseldatei weiter und verschlüsselt sie für die neue neu; die
  Passphrase geht auch.

## Schritte

Jeder Schritt mit CHR-Test und im Lab, bevor der nächste kommt:

1. **Konto des Provisioners:** `netbox-provisioner` mit abgeleitetem Passwort pro Gerät und
   eigener Gruppe; der Wechsel von `admin` mit dem Mechanismus von `previous_password`.
2. **SSH-Schlüssel des Provisioners** für Update und Nachbar-Login; `allow_password_login`
   entfällt.
3. **Persönliche Konten** `<person>` mit den Schlüsseln aus der Konfiguration, Gruppe
   `netbox-person`, Zufallspasswort.
4. **Befristete WebFig-Konten.**
5. **Notzugang:** `<person>-local` mit `address`, Schlüsseldatei, PRF, App (PWA), Kommentar und
   Generation, dirty aus App, `last-logged-in` und Log, Austausch.
6. **Kommandozeilen-Werkzeug.**
7. **`admin` sperren**, Gerät für Gerät, sobald die Konten bestätigt sind.
