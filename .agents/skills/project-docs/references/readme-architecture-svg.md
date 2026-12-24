# Editorial Architecture SVG Specification (Main `README.md`)

Distilled from the MIT-licensed `diagram-design` skill (v2.6) for standalone, offline,
high-clarity architecture SVGs embedded in every project's root `README.md`.

- **Path:** `docs/diagrams/architecture.svg`
- **Embedding in root `README.md`:**
  ```markdown
  ## Architecture

  ![Architecture](docs/diagrams/architecture.svg)
  ```
- **Role vs. `architecture-diagrams` (D2 / Structurizr):**
  - `docs/diagrams/architecture.svg` is the single high-level **hero architecture snapshot**
    in root `README.md` (max 9 nodes, editorial clarity, zero build-tool dependency).
  - Detailed D2 (`docs/architecture/*.d2`/`.svg`) and Structurizr C4 views live in
    `docs/architecture/` and illustrate `docs/arc42.md`. Both must stay factually consistent.

---

## 1. Accessible & Offline SVG Contract

- Root `<svg>` carries `viewBox="0 0 W H"`, `xmlns="http://www.w3.org/2000/svg"`,
  `role="img"`, `aria-labelledby="<prefix>-title <prefix>-desc"`, with `<title>` and
  `<desc>` as the first children.
- **Strictly offline / self-contained:** no external URLs, no Google Fonts `<link>` or
  `@import`, no external images. (`grep -E 'https?://' docs/diagrams/architecture.svg`
  must match only the SVG XML namespace.)
- **Language (mandatory):** Always **English** for `<title>`, `<desc>`, zone eyebrows, node labels/sublabels, arrow labels, and legend text — even when surrounding docs are written in German.
- **No drop shadows.** Borders and subtle fills carry hierarchy.

## 2. Design System (Default Light Editorial Skin)

| Role | Hex / Value | Usage |
|---|---|---|
| `paper` | `#f5f5f5` | Canvas background, node masks, label masks |
| `paper-2` | `#ececec` | Secondary surface / store fill |
| `ink` | `#2d3142` | Primary text, primary strokes |
| `muted` | `#4f5d75` | Sublabels, default internal arrows |
| `soft` | `#5a6580` | Zone eyebrows, arrow labels (WCAG ≥ 4.5:1 on `#f5f5f5`) |
| `rule` | `rgba(45,49,66,0.12)` | Subtle borders, zone outlines |
| `rule-solid` | `#bfc0c0` | Stronger baselines, legend divider |
| `accent` | `#bf4520` | **Max 1–2 focal nodes / primary paths** (editorial highlight, never a blanket flag) |
| `accent-tint` | `rgba(191,69,32,0.08)` | Fill for focal accent-bordered boxes |
| `link` | `#2e5aa8` | HTTP/API, external systems, cross-boundary calls |

### Typography (system-safe stacks)

- **Node name:** `font-family="'Geist', system-ui, -apple-system, sans-serif"`, `font-size="12"`, `font-weight="600"`, `fill="#2d3142"`
- **Sublabel (technical):** `font-family="'Geist Mono', ui-monospace, Menlo, monospace"`, `font-size="9"`, `fill="#4f5d75"`
- **Zone eyebrow / type tag:** `font-family="'Geist Mono', ui-monospace, Menlo, monospace"`, `font-size="7.5"` (tag `7`), `letter-spacing="0.14em"` (tag `0.08em`), UPPERCASE, `fill="#5a6580"`
- **Arrow label:** `font-family="'Geist Mono', ui-monospace, Menlo, monospace"`, `font-size="8"`, `letter-spacing="0.06em"`, UPPERCASE, `≤14 chars`, `fill="#5a6580"`
- Budget `0.62em` per mono character and `0.60em` per sans character so labels never clip under system font fallbacks.

## 3. Complexity Budget & Layout

- **4px grid:** node origins (`x`, `y`), widths, heights, gaps, and padding divide by 4.
- **Max 9 nodes**, **max 12 arrows**, **max 2 coral (`accent`) focal elements**, **max 3 flat zones**.
- Primary flow runs consistently **left → right** (or **top → down**).
- **Paint order (z-order):**
  1. Canvas `<rect width="100%" height="100%" fill="#f5f5f5"/>` (optional subtle dot grid `opacity="0.6"`)
  2. Zones (`rx="8"`, `fill="rgba(45,49,66,0.02)"`, `stroke="rgba(45,49,66,0.14)"`, `stroke-width="0.8"`), with eyebrow on `#f5f5f5` mask (`≥16px` above first enclosed node)
  3. Arrows (`<path>` / `<line>` with `marker-end="url(#arrow|arrow-accent|arrow-link)"`)
  4. Arrow label masks (`fill="#f5f5f5"`, `rx="2"`) + arrow label `<text>`
  5. Nodes: opaque `#f5f5f5` mask rect (`rx="6"`), styled box (`rx="6"`, `stroke-width="1"`), rectangular type tag (`rx="2"`, never a pill), node name, mono sublabel
  6. Horizontal **legend strip** at the bottom (~56–64px band outside the diagram area)

## 4. Six Mandatory Connector Rules

1. **Orthogonal only:** Rounded right-angle elbows (`r=8`, min `r=6`); plain `<line>` only when endpoints share `x` or `y`. **Never diagonal.** Connectors leave/enter perpendicular to a box edge, at least `8px` from any corner, and never ride along a box border.
2. **Label gap (`6–10px`):** Every arrow label sits on an opaque `#f5f5f5` mask rect with a visible `6–10px` gap from its stroke (above horizontal segments, beside vertical segments; never `writing-mode: vertical`).
3. **No overlapping strokes:** Offset parallel paths by `≥12px`. At an unavoidable orthogonal crossing, add an `8px` semicircular bridge/hop (`a 8,8 0 0,1 16,0` or `a 8,8 0 0,0 0,16`) on the less important/dashed arrow.
4. **Fan attach points on shared edges:** Multiple connectors on one edge get distinct ports spaced `≥12px` apart (`8px` on very small boxes), distributed evenly at `L * k / (N + 1)`.
5. **No transit behind non-endpoint boxes:** Reroute around intervening nodes. Only if geometrically unavoidable: dashed (`stroke-dasharray="4,3"`), label at visible end, no arrowhead on intervening box.
6. **Mask before node:** No arrow-label mask may overlap a node drawn after it.

## 5. Verification (Mandatory Before Finishing)

```sh
python3 .agents/skills/project-docs/scripts/verify_geometry.py docs/diagrams/architecture.svg
grep -En 'https?://' docs/diagrams/architecture.svg   # only xmlns="http://www.w3.org/2000/svg"
```

- `verify_geometry.py` must report **0 findings**.
- Verify every component and flow in the SVG against the real code (never invent modules or protocols).
