# Bekannte Probleme

Probleme, die im Betrieb aufgetreten sind, deren Ursache nicht geklärt ist oder deren Behebung
nicht im Provisioner liegt. Jedes hat, was beobachtet wurde, was dagegen nicht hilft, was hilft,
was versucht wurde und was beim nächsten Auftreten zu sichern ist. Neue Erkenntnisse kommen in
den Eintrag; ein erledigtes Problem wandert mit Datum nach [done.md](done.md) (oder wird zur
Aufgabe in [todo.md](todo.md)).

## WebFig sendet nach dem Tausch des Zertifikats das alte (Aufgabe E52)

Stand: 2026-12-28, **offen**, dreimal aufgetreten (zweimal an router-schmidrueti), nicht
nachgestellt. Vermutlich ein Fehler von RouterOS 7.24.8 auf arm64, nicht belegt. Das Anwenden
erkennt es seit 2026-12-28 und meldet es ([unten](#möglichkeiten-ohne-die-ursache-zu-kennen)).

### Symptom

Nach einem Apply, der das WebFig-Zertifikat eines Geräts erneuert ([Deployment](deployment.md),
`www_ca`), geht HTTPS nicht mehr:

```
$ curl https://172.16.2.1/
curl: (35) TLS connect error: error:030000EA:digital envelope routines::provider signature failure
```

`openssl s_client -connect <Adresse>:443 -tls1_2` (OpenSSL 3.5.9) meldet
`EVP_DigestVerifyFinal: provider signature failure` und `tls_process_key_exchange: bad
signature`. Die Prüfung der Kette gelingt (`Verification: OK`); fehl schlägt die Signatur des
Servers beim Schlüsselaustausch. Der Router sendet **ein anderes Zertifikat, als er
konfiguriert hat, und signiert mit dem Schlüssel des konfigurierten**: Zertifikat und Schlüssel
passen nicht zusammen. Im Log des Routers steht `ssld,error ssl: fatal alert received`. Mit TLS
1.3 schlägt der Handshake mit `alert handshake failure` fehl; `www-ssl` spricht hier nur TLS 1.2,
das ist unabhängig vom Fehler.

Betroffen ist nur WebFig über HTTPS. Die API (Port 8728, ohne TLS), SSH und das Provisionieren
laufen weiter; `www` (HTTP) bleibt an.

### Auslöser

Der Provisioner trägt jede Adresse, die NetBox am Gerät hat, ins Zertifikat ein
(`www_certificate::wanted`). Ändert sich eine, stellt er ein neues aus, importiert es, hängt es
an `www-ssl` und entfernt das alte. In beiden Fällen kam mit dem ersten WireGuard-Tunnel des
Geräts eine Adresse dazu. Das gilt auch für jeden anderen Apply, der eine Adresse an einem Gerät
mit `www_ca` hinzufügt oder entfernt.

### Beobachtet

**router-loch** (RB5009UPr+S+, RouterOS 7.24.8 long-term, arm64):

| | Seriennummer | ausgestellt | SAN |
|---|---|---|---|
| konfiguriert (`netbox-provisioner-www-1797832382`) | `598100ce…` | 21.12. ~05:53 UTC | mit `172.17.0.110` |
| gesendet | `67008B0B46E9512C34C32196F57A995C2E2B27AB` | 20.12. 07:05 UTC | ohne `172.17.0.110` |

Das gesendete steht nicht mehr in `/certificate/print`. `/ip/service/print` kennt neben `www-ssl`
einen zweiten Dienst auf Port 443, `reverse-proxy` mit `certificate=none`.

**router-schmidrueti** (CCR2004-1G-12S+2XS, 7.24.8, arm64, seit 6 Tagen ohne Reboot):

| | Seriennummer | ausgestellt | SAN |
|---|---|---|---|
| konfiguriert (`netbox-provisioner-www-1797836478`) | `59411e45…` | 21.12. 08:01 (Ortszeit) | mit `172.17.0.111`, `fd7e:907d:34ab::c00:0` |
| gesendet | `3935768E3B3BE654A4B05D9A6FB345A17D41CE0F` | 21.11. | ohne diese zwei |

Am **28.12.** wieder router-schmidrueti, nach zwei Applies an einem Morgen (der Endpunkt, dann
die Adressen eines GRE-Tunnels): Gesendet wurde das Zertifikat vom 28.12. ~07:36 UTC, mit
`172.17.0.116`, aber ohne `fd7e:907d:34ab::401:0`; konfiguriert war das neuere mit dieser
Adresse. Firefox meldete `SEC_ERROR_BAD_SIGNATURE`, auch in einem frischen Profil; `vfychain`
(NSS) hielt die Kette für gut. `openssl s_client -tls1_2` scheiterte mit jedem Hash
(`ecdsa_secp256r1_sha256`, `…384`, `…512`) an `bad signature`, ein Aufruf ohne Vorgabe der
Version gelang. router-loch, am selben Morgen ebenfalls neu zertifiziert, signierte richtig.
`www-ssl` aus und ein half nicht, der Neustart schon. Auf router-schmidrueti liegt ausser dem
Zertifikat des Provisioners nur eine CA von Hand mit Schlüssel (`CA_Neu`, die des OpenVPN-Servers).

Log: `ip service changed by api:admin… (/ip service set www-ssl
certificate=netbox-provisioner-www-1797836478)`, im selben Moment die `fatal alert`-Meldungen.
`/file/print` zeigt keine Zertifikatsdateien. Kein Reboot lag zwischen Tausch und Fehler.

Der Router hält also das alte Zertifikat in einem Zwischenspeicher des TLS-Teils (im Log
`ssld`), unabhängig von der Zuordnung im Dienst.

### Was nicht hilft

- `/ip/service/set www-ssl disabled=yes`, dann `disabled=no` (router-loch).
- `/ip/service/set www-ssl certificate=none`, dann wieder das Zertifikat; mit `none` sendet der
  Router weiter das alte (router-loch, router-schmidrueti).
- Die Zuordnung neu setzen.
- Ein anderer Client oder `-k`: Es ist kein Vertrauensproblem, die Signatur selbst stimmt nicht.

### Was hilft

Ein **Neustart** des Routers (`/system/reboot`). Danach sendet er das konfigurierte Zertifikat
(router-loch geprüft). Bis dahin ist der Router über `http://`, Winbox, SSH und die API
erreichbar.

### Nachstellversuche

CHR-Test `webfig_gets_a_certificate_of_the_ca` (`backend/tests/chr_network/www_ssl.rs`, Harness
mit QEMU ohne KVM, **x86**): Er stellt ein Zertifikat aus, ruft WebFig über HTTPS ab, erneuert
es für eine neue Adresse und prüft danach per TLS (rustls gegen die Root-CA), dass der Server das
neue mit passender Signatur sendet; dann tauscht er die CA.

- CHR 7.24.6: kein Fehler.
- CHR 7.24.8: kein Fehler, auch mit einer HTTPS-Sitzung, die während des Tauschs offen bleibt
  (ein Browser, der seine Verbindung hält; auf router-loch stand eine in `/ip/service`).

Die beiden betroffenen Router sind **arm64**. Das Harness bootet nur x86; ein arm64-CHR bräuchte
`qemu-system-aarch64`, UEFI-Firmware und eine eigene Boot-Strecke im Harness.

### Offen

- Ob es ein Fehler von RouterOS ist (arm64, 7.24.8), oder ob etwas am Ablauf des Provisioners
  mitspielt: Reihenfolge (importieren, anhängen, altes entfernen), ECDSA P-256 als Schlüsseltyp,
  die Kette mit Zwischen-CA ohne Schlüssel (`netbox-provisioner-ca-…`).
- Welche Rolle der Dienst `reverse-proxy` auf Port 443 spielt (`certificate=none`, nicht
  untersucht).
- Ob der Fehler auf x86 mit einer anderen Version auftritt, oder nur auf arm64.
- Ob ein Zertifikat unter demselben Namen zu ersetzen, oder `www-ssl` vor dem Tausch auf
  `certificate=none` zu setzen, den Zwischenspeicher umgeht. Das ist auf einem arm64-Gerät noch
  nicht versucht worden; der Versuch `none` nach dem Tausch hilft nicht.

### Beim nächsten Auftreten vor dem Reboot sichern

Von einem Rechner mit OpenSSL:

```
openssl s_client -connect <Adresse>:443 -tls1_2 </dev/null 2>/dev/null \
  | openssl x509 -noout -serial -dates -ext subjectAltName
```

Auf dem Router:

```
/system/resource/print
/certificate/print detail
/ip/service/print detail where name=www-ssl
/ip/service/print detail where name=reverse-proxy
/file/print where name~"cert" or name~"pem" or name~"key"
/log/print where message~"certificate" or message~"ssl" or message~"tls"
```

Dazu: Board und Architektur, wann der Apply lief, das Ereignis `WwwCertificateInstalled` im
„Verlauf“ der Geräteseite (zeigt, ob ein neues Zertifikat ausgestellt wurde) und ob der Dienst
schon vor dem Tausch von Clients benutzt wurde. Einen Versuch lohnt es vor dem Reboot:
`/ip/service/set www-ssl certificate=none`, danach wieder die Seriennummer prüfen (bisher: sendet
weiter das alte).

### Möglichkeiten, ohne die Ursache zu kennen

- **Seltener tauschen:** Ins SAN nur Adressen, unter denen jemand WebFig öffnet (Loopback,
  Primär-IP, Uplink), nicht jede Transfer- und Tunnel-Adresse. Dann löst ein neuer Tunnel keinen
  Tausch mehr aus.
- **Es melden (gebaut, 2026-12-28):** Hängt das Anwenden ein neues Zertifikat an ein
  eingeschaltetes `www-ssl`, baut es 2 s danach eine TLS-1.2-Verbindung dorthin auf
  (`www_certificate::signs_tls12_right`, rustls nur mit TLS 1.2, über den Management-Proxy oder
  direkt; über den Tunnel eines Nachbarn nicht) und prüft allein, ob der Schlüsselaustausch mit
  dem Schlüssel des gesendeten Zertifikats signiert ist. Ist er es nicht, meldet der Job
  `WwwCertificateStale` („Angewendet, aber WebFig über HTTPS braucht einen Neustart des
  Geräts“); neu gestartet wird nicht von selbst. Der Unit-Test stellt einen Server mit fremdem
  Schlüssel nach, der CHR-Test prüft nach jedem Anhängen, dass ein CHR richtig signiert (und dass
  rustls mit dem TLS 1.2 von RouterOS spricht).
- **Ein Bericht an MikroTik:** Erst mit einer Reproduktion (arm64-CHR oder einem Gerät, das man
  gezielt neu zertifizieren darf). Die Ausgaben der beiden Router oben wären der Anhang.

Gebaut ist davon nur die Meldung.
