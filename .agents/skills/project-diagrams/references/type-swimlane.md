# Swimlane-Referenz (`project-diagrams`)

Destilliert aus dem MIT-lizenzierten `diagram-design` (`type-swimlane.md`, Copyright 2025
Cathryn Lavery) für eigenständige Offline-SVGs via `bin/diagram-gen`.

## JSON-Format (kanonisch)

```json
{
  "type": "swimlane",
  "title": "Release-Freigabeprozess",
  "lanes": ["Produkt", "Engineering", "Betrieb"],
  "steps": [
    { "id": "s1", "lane": "Produkt",     "text": "Scope freigeben", "next": ["s2"] },
    { "id": "s2", "lane": "Engineering", "text": "Build & Test", "duration": "2w",
      "next": [{ "to": "s3", "label": "RC1", "focal": true }] },
    { "id": "s3", "lane": "Betrieb",     "text": "Prod-Deployment", "duration": "1d" }
  ]
}
```

## Pipe-Kurzsyntax (`--stdin` oder `.txt`)

```text
# type: swimlane
# title: Release-Freigabeprozess
# lanes: Produkt, Engineering, Betrieb
Produkt     | s1 | Scope freigeben |    | -> s2
Engineering | s2 | Build & Test    | 2w | -> s3:RC1!focal
Betrieb     | s3 | Prod-Deployment | 1d
```

## Regeln & Gestaltung (Editorial Skin)

- **Pflichtfelder je Schritt:** `id` (eindeutig), `lane` (Team/System), `text`.
  `duration` ist optional (erscheint als Mono-Sublabel im Schritt-Kasten).
- **Übergänge (`next`):** Azyklischer Ablauf (keine Self-Loops oder Zyklen in v1);
  kritische Übergabe über `focal: true` (`!focal`) hervorheben.
- **Orthogonale Pfeile:** Abgerundete Ecken (`r ≤ 8`), Label-Plates (`#f5f5f5`) werden
  vor den Knoten gezeichnet.
- **Lange Lanes:** Bei Breiten über `500` viewBox-Einheiten fügt `diagram-gen`
  wiederholende dezente Hintergrund-Watermarks (`aria-hidden="true"`, `opacity="0.30"`)
  ein.
- **Anti-Patterns:** Keine unbeschrifteten Lanes; kein Schritt über zwei Lanes (immer
  genau eine Verantwortung).
