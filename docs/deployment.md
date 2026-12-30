# Container, Helm-Chart und CI

Der Provisioner liefert ein OCI-Image und ein Helm-Chart. Die Konfiguration des Clusters (Argo
CD, Secrets, Gateway) macht der Betreiber von Hand.

## Das Binary

- **Ein Binary** (`binary`) mit dem Frontend als statischen Dateien (`ResourceFiles`). Das
  Frontend wird vorher gebaut (`build.sh`, `local/lab/run-provisioner.sh`, im Flake ein eigener
  Schritt); `binary/build.rs` prüft nur, dass `frontend/dist` da ist. Zum Bauen braucht es Rust
  mit dem Ziel `wasm32-unknown-unknown`, `trunk`, `dart-sass` und `wasm-bindgen-cli`.
- **Ports:** API und UI auf `server_port` (Vorgabe 8080), Management auf `server_mgmt_port`
  (Vorgabe +1000, also 9080) mit `/metrics` (Prometheus; dort auch die
  [Gerätemetriken](device-metrics.md)) und `/health`. Das Grafana-Dashboard
  der Geräteabfragen ([Gerätezustand](device-state.md#dashboard)) liegt im Chart
  ([dashboards/device-queries.json](../charts/netbox-provisioner/dashboards/device-queries.json));
  ohne Chart über Dashboards → Import, Datenquelle Prometheus wählen.
- **Konfiguration:** `config.yaml` im Arbeitsverzeichnis. Einzelne Werte übersteuern
  Umgebungsvariablen mit `__` als Trenner der Ebenen, etwa `APP_SETTINGS__NETBOX_TOKEN` für
  `settings.netbox_token` (Schlüssel kommen kleingeschrieben an). In der Datei stehen
  Geheimnisse: NetBox-Tokens, `mikrotik_credentials`, das Passwort des Management-Proxys.
- **NetBox:** `netbox_url` und `netbox_token` (lesend) braucht es immer. Schreiben dürfen die
  Helfer und Anwohner nur mit `allow_netbox_write` und `netbox_write_token`; das Journal der
  Geräte schreibt der Provisioner, sobald `netbox_write_token` gesetzt ist
  ([Protokoll](protocol.md)).
- **Updates:** `routeros_channel` wählt den Kanal vor, den die Geräteseite und der Rollout
  anbieten (`long-term`, `stable`, `testing`, `development`; ohne: `long-term`).
- **Syslog der Geräte:** `device_syslog` mit `remote` (IP), `port` (ohne: 514, UDP) und
  `topics` (eine Regel pro Topic; ohne: `info`, `warning`, `error`, `critical`). Jedes Gerät
  loggt dann im CEF-Format dorthin; ohne bleibt es bei den lokalen Regeln.
- **Passwortwechsel der Geräte (A9):** ein Eintrag von `mikrotik_credentials` hat neben
  `password` ein `previous_password` (im Chart ebenfalls `value` oder `secretKeyRef`). Für einen
  Wechsel kommt das neue nach `password`, das alte nach `previous_password`. Der Provisioner
  meldet sich zuerst mit dem neuen an, abgelehnt mit dem alten: über die API, beim SSH-Login am
  Nachbarn (Tunnel, Konsole der Ersteinrichtung) und beim mac-telnet-Login der Ersteinrichtung.
  Ein Gerät mit dem alten zeigt auf der Geräteseite eine Abweichung, sein Anwenden setzt das
  neue; es geschieht nichts von selbst. Sind alle umgestellt, fällt `previous_password` weg.
- **WebFig über HTTPS (A7):** mit `www_ca` (PEM: `certificate` die ausstellende CA, dahinter
  die über ihr; `key` ihr Schlüssel; `root` die Root-CA, ohne sie die selbst signierte aus
  `certificate`; im Chart alle als `value` oder `secretKeyRef`, `www_ca_certificate`,
  `www_ca_key`, `www_ca_root`, etwa `tls.crt`, `tls.key` und `ca.crt` des Secrets eines
  cert-manager-Certificate mit `isCA: true` und `privateKey.rotationPolicy: Never`: ein neuer
  Schlüssel hiesse neue Zertifikate auf allen Geräten) stellt der Provisioner jedem Gerät ein
  Zertifikat aus: ECDSA P-256, 397 Tage, mit allen Adressen des Geräts aus NetBox (ohne
  Link-Local) und seinem Namen, wo der ein DNS-Name ist. Jede CA ausser der Root braucht einen
  Subject Key Identifier. Das Anwenden legt es an, wenn keines passt (andere Adressen, andere
  CA, weniger als 30 Tage übrig), hängt es an `www-ssl` und entfernt ältere des Provisioners
  (`netbox-provisioner-www-<Sekunde>`), die kein anderer Dienst nennt. Die Zertifikate
  zwischen dem des Geräts und der Root legt es ohne Schlüssel und ohne Vertrauen des Geräts
  dazu (`netbox-provisioner-ca-<Sekunde>-<n>`, `trusted=no`), damit WebFig sie mitschickt;
  die einer früheren CA entfernt es. Die Root selbst kommt nicht aufs Gerät, der Browser hat
  sie. Erst dann schaltet die Konfiguration `www-ssl` ein (wie `www` auf `api_networks`
  beschränkt) und `www` aus. Sendet ein Router danach noch das alte Zertifikat (RouterOS 7.24.8
  auf arm64, [Bekannte Probleme](known-issues.md)), meldet das Anwenden, dass er einen Neustart
  braucht. Die Admins laden die Root-CA einmal vom Provisioner
  (`/www-ca.crt`, Link auf der Seite der Sites) und importieren sie im Browser als
  Zertifizierungsstelle. Ohne `www_ca` bleibt WebFig auf HTTP. Eine CA, die sich nicht lesen
  lässt, hält den Start auf.
- **Internet-Ziele:** `internet_targets`, die Adressen, die ein Gerät anpingt, um zu sehen, ob
  es das Internet über IPv4 und IPv6 erreicht ([Gemeinsam anwenden](jobs.md#gemeinsam-anwenden)
  mit dieser Bedingung, für das automatische Rollout). Eine antwortende pro Familie genügt.
  Vorgabe: die Anycast-Resolver von Cloudflare, Quad9 und Google (`1.1.1.1`, `9.9.9.9`,
  `8.8.8.8`, `2606:4700:4700::1111`, `2620:fe::fe`, `2001:4860:4860::8888`).
- **WLAN-Signal:** `wlan_signal` mit `weak` und `bad` (dBm, wie der AP den Client hört): Ein
  Client darunter ist auf der Seite „Zustand“ ein Befund, unter `weak` eine Warnung, unter
  `bad` ein Fehler. Vorgabe −75 und −80.
- **OSPF-Authentisierung** ([OSPF-Authentisierung](ospf-auth.md)): `ospf_auth` mit
  `current` (die Version, auf die Segmente wechseln, 1–255) und `secrets` (ein Geheimnis pro
  Version, im Chart jedes ein `value` oder `secretKeyRef`, als
  `APP_SETTINGS__OSPF_AUTH__SECRETS__<Version>`). Ohne `current` fasst der Provisioner keine
  Credentials an. Ein altes Geheimnis bleibt, solange Segmente seine Version haben.
- **WireGuard** ([VPNs](vpn.md#wireguard-aus-netbox)): `wireguard_secret` (ein Secret im
  Chart, `value` oder `secretKeyRef`, als `APP_SETTINGS__WIREGUARD_SECRET`), aus dem jeder
  WireGuard-Schlüssel der Tunnel in NetBox abgeleitet wird, ebenso der Pre-Shared Key eines
  GRE-Tunnels mit IPsec ([VPNs](vpn.md#gre-mit-ipsec-aus-netbox)). Ohne erzeugt der Provisioner
  keines von beiden: ein Gerät mit einem solchen Tunnel in NetBox erzeugt dann nicht
  (`NO_WIREGUARD_SECRET`, `NO_IPSEC_SECRET`). Ein neues Geheimnis gibt jedem Ende einen neuen Schlüssel, die
  beiden Enden eines Tunnels müssen also zusammen angewendet werden.
- **Webhook aus NetBox** (das [automatische Rollout](auto-rollout.md)):
  `netbox_webhook_secret` (ein Secret im Chart, `value` oder `secretKeyRef`). Ohne antwortet
  `/netbox-webhook` mit 404, mit falscher Signatur 403. In NetBox ein Webhook auf
  `https://<provisioner>/netbox-webhook`, Methode `POST`, Content-Type `application/json`, mit
  demselben Secret (NetBox signiert mit HMAC-SHA512 im Header `X-Hook-Signature`), und eine
  Event Rule, die ihn bei Erstellen, Ändern und Löschen der Objekte auslöst, die der
  Provisioner liest (Sites, Site-Gruppen, Regionen, Locations, Geräte, Device Types, Device
  Roles, Plattformen, Interfaces, Kabel, Front- und Rear-Ports, MAC-Adressen, IP-Adressen,
  Prefixe, Aggregates, IP-Ranges, VLANs, VLAN-Gruppen, Services, ASNs, WLANs, WLAN-Gruppen,
  Wireless Links, Config Contexts, Tenants, Circuits und ihre Terminations, Tunnel mit
  Terminations und IPsec-Profilen samt IKE- und IPsec-Policies und -Proposals, Owner und
  Owner-Gruppen; `local/netbox/seed-lab.py` hat die Liste).
  **Der Webhook liest NetBox auch sofort neu** (`netbox_refresh`): die Topologie und die Owner der
  Anwohner, die sonst bis zu 10 s und 30 s alt sein dürfen, gelten nach rund einer Sekunde neu
  (Aufrufe einer Änderung kommen pro Objekt, ein Import gibt hunderte: sie werden zusammengefasst,
  gelesen wird 1 s nach dem letzten, spätestens 5 s nach dem ersten). Das Lesen alle 10 s bei
  offenen Seiten bleibt, ein Webhook kann ausfallen. Ein Objekttyp, der in der Event Rule fehlt,
  zeigt sich also nach höchstens 10 s statt sofort. NetBox
  schickt Webhooks aus seinem `rqworker`, der laufen muss. Ohne Webhook rollt die Automatik
  nur alle 30 min aus. Der Zustand der Automatik liegt in `state_dir/auto_rollout.json`.
  Die **Aggregates** in NetBox sind der eigene Adressraum: Eine neue Adresse ausserhalb hält die
  Automatik an (`Outward`); ohne Aggregates hält jede neue Adresse an.
- **Zustand:** in `state_dir` nur die weiterführbaren Aufträge und der Zustand der Automatik (Vorgabe `state` neben
  `config.yaml`, mit Sperrdatei gegen eine zweite Instanz;
  [Jobs](jobs.md#weiterführen-nach-einem-neustart)). Alle anderen Jobs leben im Prozess.
- **TLS:** nur rustls (Provider aws-lc-rs), kein OpenSSL mehr seit reqwest 0.13. Die
  Wurzelzertifikate kommen aus dem System bzw. `SSL_CERT_FILE` (`rustls-native-certs`), auch
  für den Aussteller der Anmeldung (`actix-4-jwt-auth`, native roots).
- Zur Laufzeit startet der Provisioner keine Programme (`Command::new` nur in Tests; SSH über
  `russh`).
- **Öffentlich erreichbar:** Der API-Port darf ins Internet. Ohne Anmeldung gibt `/graphql` nur
  `me` und `authentication` (alles andere prüft die Rolle, [Rechte](graphql.md#rechte)), dazu
  die Seite selbst, `/www-ca.crt` und den signierten `/netbox-webhook`. Der Management-Port
  (`/metrics`, `/health`) gehört nicht nach aussen: jeder Abruf von `/metrics` liest alle
  Geräte, und die Metriken nennen Clients mit Name, IP und MAC. Gegen Missbrauch ohne
  Anmeldung (`binary`):
  - `/graphql` nimmt nur JSON, bis 1 MiB (`GRAPHQL_BODY_LIMIT`, sonst 413), keine Uploads:
    der Extraktor von async-graphql schrieb Multipart-Dateien jeder Grösse nach `/tmp`, bevor
    eine Rolle geprüft war.
  - Das Histogramm `graphql_request` nennt Operation und Benutzer nur für Admins und Anwohner;
    jeder andere hätte mit beliebigen Namen beliebig viele Zeitreihen angelegt.
  - Das Schema (Introspection) bekommt nur ein Admin, über HTTP und den WebSocket.
  - Jede Antwort hat eine Content-Security-Policy (`security_headers`): Skripte nur von der
    Seite selbst und die beiden inline (Import-Map des Etikettendruckers, Start von trunk) per
    Hash, den der Server beim Start aus dem eingebauten `index.html` berechnet;
    `'wasm-unsafe-eval'` für das wasm, Styles auch inline (Yews `style`-Attribute); Verbindungen
    nur zur Seite und zum Origin von `auth_issuer`; kein Einbetten in fremde Seiten
    (`frame-ancestors 'none'`, `X-Frame-Options: DENY`), dazu `nosniff` und
    `Referrer-Policy: same-origin`. Die Analytics-Abrufe des Brady-SDK (Brady, `ipify`) hält sie
    draussen, das SDK loggt das nur. HSTS setzt das Gateway, das TLS macht.

## Image mit Nix

`flake.nix`, `packages.image`: `pkgs.dockerTools.buildLayeredImage` packt genau die
Laufzeit-Abhängigkeiten (die Closure) des Binaries ins Image, sonst nichts: keine Shell, kein
Paketmanager, keine coreutils. Arbeitsverzeichnis `/config`, Benutzer 65532. Die Toolchain (Rust
samt wasm-Ziel über `rust-overlay`, `trunk`, `dart-sass`, `wasm-bindgen-cli` passend zu
`Cargo.lock`) ist im Ausdruck festgelegt, so bauen Lab, CI und Image gleich. Heraus kommt ein
normales OCI-Image.

- **Closure:** nur das Binary, statisch gegen musl gelinkt (`x86_64-unknown-linux-musl`, rund
  100 MiB mit dem eingebetteten Frontend); die C-Teile der Crates (aws-lc-rs, ring) baut der
  gcc von `pkgsCross.musl64`. Im Image liegen daneben nur die Zertifikate (`cacert`), keine
  libc, keine Shell. Bis 2026-11-06 war es glibc mit `gcc-lib`, OpenSSL, `libidn2` und
  `libunistring` (Image rund 50 MiB gepackt, 133 MiB entpackt). Lab-Test 2026-11-06: das
  musl-Binary mit Anmeldung, NetBox, Gerät und den RouterOS-Versionen über HTTPS.
- **Gebaut mit [crane](https://crane.dev):** Die Abhängigkeiten der Crates sind eigene
  Ableitungen, gebaut aus dem Workspace mit Attrappen statt der Quellen dieses Repositorys
  (`mkDummySrc`); sie ändern sich nur mit einem `Cargo.toml`, `Cargo.lock` oder `flake.lock`.
  Drei davon: nativ im Debug-Profil für Tests und Clippy, nativ im Release-Profil für das Binary,
  wasm für das Frontend (mit den Host-Crates seines Build-Skripts). Die beiden Bibliotheken sind
  darin ganz enthalten, weil sie sich nur mit `Cargo.lock` ändern. Das Frontend ist eine eigene
  Ableitung (`packages.frontend`), einmal gebaut für das Binary und den Clippy-Lauf des Binaries.
  Tests, Clippy und Binary übernehmen die Abhängigkeiten (`cargoArtifacts`) und bauen nur die
  eigenen Crates.
- **`checks`:** die Tests ohne CHR, die drei Clippy-Läufe mit `-D warnings` (Backend und Binary,
  Frontend für wasm), `fmt` (`cargo fmt --check`) und `only-binary`: Hält
  die Closure mehr als das Binary (eine libc, eine Shell, einen Interpreter), schlägt der Check
  fehl. So bleibt das Image so, auch wenn eine neue Abhängigkeit etwas mitbrächte.
- **Bibliotheken:** `mikrotik-model` und `mikrotik-api` sind Git-Abhängigkeiten in `Cargo.toml`
  (GitHub, Zweig `master`), festgelegt in `Cargo.lock` und mit den anderen Crates
  vendort. Eine Änderung dort kommt erst ins Image, wenn sie gepusht und
  `cargo update -p mikrotik-model` (oder `mikrotik-api`) hier committet ist. Wird eine
  Bibliothek geändert, zeigt ihre Abhängigkeit in `backend/Cargo.toml` vorübergehend auf das
  Nachbarverzeichnis:

  ```toml
  mikrotik-model = { version = "0.1.0", path = "../../mikrotik-model" }
  ```

  Bei mikrotik-api zusätzlich in `mikrotik-model/Cargo.toml` (`path = "../mikrotik-api"`),
  sonst gäbe es zwei mikrotik-api. Die Pfade und das `Cargo.lock` dazu werden nie committet.
  Zum Commit wird zuerst die Bibliothek committet und gepusht, dann die Git-Referenz
  zurückgestellt, `cargo update -p <Bibliothek>` ausgeführt und der Provisioner mit dem neuen
  `Cargo.lock` committet; die Checks laufen mit `--locked` und lehnen ein Lock mit Pfaden ab.
- `packages.provisioner` ist das Binary als `netbox-provisioner`, dazu eine `devShell`.

**Fehlersuche ohne Shell:** `kubectl debug -it <pod> --image=busybox --target=<container>`
hängt bei Bedarf einen ephemeren Debug-Container an.

## Helm-Chart

`charts/netbox-provisioner`:

- **Eine Replik** mit Strategie `Recreate`: Jobs, Leases (`device/dependency.rs`) und das Abbrechen
  leben im Prozess, zwei Repliken würden dasselbe Gerät gleichzeitig anwenden, und beim Update
  laufen nie zwei.
- **`state_dir`** ist das Volume `state` unter `/state`: `persistence.existingClaim`, sonst ein
  `emptyDir`, das einen Neustart des Containers übersteht, aber keinen neuen Pod.
- **Beenden:** Der Server lässt weiterführbare Aufträge liegen und bricht die anderen ab. Das
  dauert bis 30 s für offene Anfragen (actix) und dann bis 20 s für die abgebrochenen Aufträge;
  `terminationGracePeriodSeconds` ist 60 s.
- **Konfiguration:** Jedes Setting von `config.yaml` ist ein eigener Wert unter `settings`; das
  Chart schreibt sie ohne die Geheimnisse in eine ConfigMap. Ein Geheimnis (`netbox_token`,
  `netbox_write_token`, das `password` einer Zugangsangabe oder des Proxys) ist entweder `value`
  (das Chart legt es in ein eigenes Secret) oder `secretKeyRef` auf ein Secret des Betreibers und
  kommt als `APP_SETTINGS__…` an. Der Name einer Zugangsangabe mit geheimem Passwort muss klein
  geschrieben sein (Umgebungsvariablen kommen klein an), sonst bricht das Chart ab. Eine
  geänderte Konfiguration startet den Pod neu (Prüfsummen-Annotation).
- **Log:** `logLevel` (Vorgabe `info`) wird `LOG_LEVEL`, mit Stufen pro Modul nach env_logger
  (`info,backend::device=debug`); ohne sie loggt das Binary alles ab `debug`.
- **Netz nach innen:** Die Container-Ports folgen `server_port` und `server_mgmt_port`; ein
  `Service` für beide, `ServiceMonitor` optional, ebenso die Alarm-Regeln (`prometheusRule`, [Metriken](device-metrics.md#alarme)) und das Grafana-Dashboard
  (`grafanaDashboard`: eine ConfigMap mit dem Label, nach dem der Grafana-Sidecar sucht, Vorgabe
  `grafana_dashboard: "1"`; ein Upgrade des Charts bringt es auf den Stand). Statt Ingress eine `HTTPRoute` (Gateway API) an
  ein Gateway des Betreibers; die OIDC-Callback-URL ist ihr Host ([Login](login.md)). Der
  Server spricht nur HTTP/1.1: HTTP/2 zum Browser macht das Gateway (bei Cilium
  `gatewayAPI.enableAlpn`, danach den Operator neu starten), zum Pod bleibt es ohne `appProtocol`
  im Service bei HTTP/1.1. So laufen die WebSockets, und h2 0.3 bleibt unerreichbar (A6 in
  [done.md](done.md)).
- **Grenzen:** `/tmp` ist ein `emptyDir` mit `tmpSizeLimit` (Vorgabe 64 MiB; der Server
  braucht es nicht). `resources` setzt das Chart nicht selbst: Ein Speicherlimit
  (`limits.memory`) nach dem, was der Pod im Betrieb braucht
  (`process_resident_memory_bytes`), hält einen Pod, dem der Speicher ausgeht, vom Node fern.
- **Probes** auf `/health` am Management-Port. Das Backend lädt beim Start die OIDC-Discovery und
  startet ohne sie nicht ([Login](login.md)); die Startup-Probe braucht dafür Geduld.
- **Netz nach aussen:** Der Pod muss die Geräte erreichen, direkt oder über den Management-Proxy
  (`management_proxy`, SOCKS5 auf einem Router, der nur Quellen aus `api_networks` annimmt,
  [Firewall](firewall.md)). Mit Proxy reicht ausgehend TCP zum Proxy, zu
  NetBox und zum OIDC-Provider; eine `NetworkPolicy` kann genau das erlauben. Das Gerät des
  Proxys selbst erreicht der Provisioner unter derselben Adresse, mit API (8728) und SSH (22);
  andere Ports dort (ein SSH-Tunnel zum Gerät, das Lab aus einer Sandbox, die nur `ssh` hinaus
  lässt) gibt `management_proxy.ports` an (`api`, `ssh`).
- Nur lesbares Dateisystem, ohne Rechte.

## GitHub Actions

- **`.github/workflows/ci.yaml`:** bei jedem Push `nix flake check`, das Image und `helm lint`.
  `magic-nix-cache-action` hält den Nix-Store zwischen den Läufen im Cache von GitHub Actions,
  Pfad für Pfad (bis 10 GB pro Repository, das älteste fällt zuerst heraus): Ein Lauf baut nur,
  was sich geändert hat, ohne geänderte Abhängigkeiten also nur die eigenen Crates und das
  Frontend.
  - Ein Push auf `master` veröffentlicht einen **Snapshot**: das Image
    `ghcr.io/koa/netbox-provisioner:sha-<Commit-ID>` und das Chart in `oci://ghcr.io/koa/charts`
    als Vorabversion der nächsten Release (`version` in `Chart.yaml`), benannt nach der
    vollständigen Commit-ID (`0.1.0-snapshot.sha-<40 Zeichen>`, aus dem lokalen
    `git rev-parse HEAD`), mit dem Snapshot-Image als Vorgabe. Nach Zeit geordnet sind die
    Snapshots so nicht mehr: Helm ohne feste Version nimmt nicht den neuesten, sondern den
    lexikalisch grössten; einen Snapshot zieht man daher immer mit seiner Version.
    `cleanup.sh` wählt den neuesten nach `created_at` und bleibt richtig.
  - Ein Tag `vX.Y.Z` veröffentlicht Image und Chart als **Release** `X.Y.Z`
    (`.github/scripts/publish.sh`, mit `skopeo`, ohne Docker). Nach einer Release gehört
    `version` in `Chart.yaml` auf die nächste. Release-Images werden nie gelöscht.
- **`.github/workflows/cleanup.yaml`:** täglich; behält vom Image und vom Chart nur den neuesten
  Snapshot und löscht alle anderen samt unversionierten Resten (`.github/scripts/cleanup.sh`, von
  Hand mit `dry_run`). GHCR löscht eine Version mit allen Tags, und ein Release-Image teilt den
  Digest mit dem Snapshot seines Commits: gelöscht wird nur, was ausschliesslich Snapshot-Tags
  trägt. Derselbe Workflow löscht die Einträge des Actions-Caches ab 1 MiB, die zwei Tage kein
  Lauf benutzt hat, die grössten zuerst (`.github/scripts/cleanup-caches.sh`, Job `caches` mit
  `actions: write`). magic-nix-cache legt dort den Nix-Store Pfad für Pfad ab, und das Repository
  hat 10 GB. Jede Änderung an `Cargo.lock` hinterliess einen Satz Dependencies (Dev, Release und
  Wasm zusammen etwa 1,3 GB), den GitHub erst nach sieben Tagen ohne Zugriff verwirft. Bis dahin
  war der Cache voll (2026-12-19: 10,7 GB), die aktuellen Dependencies passten nicht mehr hinein,
  und jeder Lauf baute sie neu (gut 6 Minuten). Die vielen kleinen Pfade bleiben GitHubs eigenem
  Aufräumen überlassen: Sie einzeln zu löschen, bräuchte das API-Limit für wenig Platz.
- Die CHR-Tests (`#[ignore]`) laufen nicht in der CI: Sie brauchen KVM-lose QEMU-Läufe von
  mehreren Minuten.
- **Rollout mit Argo CD:** Argo CD deployt das Helm-Chart mit dem Image-Tag; es führt kein Nix aus.
  Prod zieht nur Release-Versionen, ein Snapshot lässt sich gezielt in eine Test-Umgebung
  ausrollen.

## Geprüft

Das Image läuft produktiv in einem Cluster. Beide Workflows laufen auf GitHub: `ci` bei jedem
Push, `cleanup` täglich (2026-11-26).
