# Konzept: Firewall aus NetBox

Status: umgesetzt sind alle Schritte der [Reihenfolge](#reihenfolge), nur eigene Regeln
verwalten (A1), die Perimeter-Firewall (C1), die Freigaben aus Services (C2) und die interne
Firewall (C3), beschrieben in [firewall.md](../firewall.md). Offen ist der Rest von C3 in
[todo.md](../todo.md).

## Zwei Arten

| | Perimeter-Firewall | Interne Firewall |
|---|---|---|
| wo | jeder Router mit Zugang zum Internet | der Gateway-Router einzelner Netze |
| Pflicht | ja, ohne Ausnahme | nein, nur in Ausnahmefällen |
| NAT | IPv4-NAT (Masquerading, Port-Forwarding) | keins |
| Zweck | Netz und Router gegen das Internet schützen; SSH erreichbar, mit Bruteforce-Schutz | Gäste-Netze auf bestimmte Ziele beschränken; geschützte Netze gegen internen Zugriff sperren |

Eine interne Firewall kostet Leistung: Ihre Regeln brauchen Connection Tracking auf dem Router,
der sonst nur routet. Deshalb nur dort, wo ein Netz es verlangt, und nur auf dem Router, an dem
das Netz hängt.

## Perimeter-Firewall

Gebaut (C1, C2), beschrieben in [firewall.md](../firewall.md). Noch offen: Die von Hand gebauten
Freigaben von router-faesigrund-keller (Webserver, IPsec) können jetzt aus NetBox kommen.

## Interne Firewall

Gebaut (C3), beschrieben in [firewall.md](../firewall.md#interne-firewall): `guest` und
`protected` am Prefix, die Freigaben `guest_access`/`protected_access` und Services mit den
Tags, die Regeln am Gateway-Interface, das der Generator findet, nie an einem mit `ospf`; die
Befunde. Ein zweites Gateway im selben VLAN (asymmetrischer Weg, Connection Tracking sähe nur eine
Richtung) ist schon `VlanWithSeveralGateways`.

Noch offen:

- Die Geräteseite zeigt, dass auf dem Router eine interne Firewall läuft (sie kostet Leistung:
  Connection Tracking auf einem Router, der sonst nur routet).
- FastTrack für `established` auf solchen Routern, um die Kosten zu mildern; dazu messen, was die
  Regeln auf einem kleinen Router (hEX) kosten.
- Prüfung im Lab mit je einem Testgerät in einem `guest`- und einem `protected`-Netz.

## Reihenfolge

1. ~~Nur eigene Regeln verwalten~~ (A1, erledigt 2026-10-26).
2. ~~Perimeter-Firewall~~ (C1, erledigt 2026-10-30).
3. ~~Port-Forwarding IPv4 und IPv6-Freigaben aus Services~~ (C2, erledigt 2026-10-30).
4. ~~Interne Firewall `guest`, dann `protected`, je mit CHR-Test~~ (C3, gebaut 2026-12-08; Rest
   oben).

## Entschieden (2026-10-23)

- Eigene Regeln erkennt der Provisioner am **Kommentar-Präfix**; fremde bleiben stehen.
- Ein Interface zum Internet trägt das neue Tag **`internet`**; `nat` setzt es voraus, `nat` ohne
  `internet` ist ein Befund.
- Port-Forwarding setzt **keine Ports um**: aussen gilt derselbe Port wie innen, kein
  `public_port`.
- Freigaben der internen Firewall als **Custom Fields am Interface** (`guest_access`,
  `protected_access`), dazu Services mit Tag `guest`/`protected`. Überholt am 2026-11-23, siehe
  unten.

## Entschieden (2026-11-23)

- `guest`/`protected` und die Custom Fields `guest_access`/`protected_access` hängen **am
  Prefix**, nicht am Gateway-Interface; das Gateway findet der Generator. Ein Netz gilt als
  `guest`/`protected`, sobald eines seiner Prefixe (IPv4, IPv6) den Tag trägt; nicht vererbt.
