# Architecture

Where this file and `docs/00-DECISIONS.md` disagree, the decision record wins.

`src/types/**` is the shared contract. A change there is a change to every module at once, so it's
made deliberately, as a change of its own.

## 1. Module boundary map

```
                          src/types/          leaf, zero runtime deps
                              |
              +---------------+----------------+
              |                                |
          src/sim/                         src/data/
     optics, geometry, DLI            network, static layers, catalog
     (framework-free)                        |
              |                          src/recommend/
              |                       gates, scoring, layout search
              +---------------+----------------+
                              |
                        src/simulation/
                 the garden run forward, season by season
                              |
                          src/state/
                       zustand store, orchestration
                              |
                          src/agent/
                    intent routing, no DOM, no GL
                              |
                +-------------+--------------+
                |                            |
            src/scene/                    src/ui/
        three.js / R3F scene graph      panels, formatting

  workers/proxy/          standalone Cloudflare Worker, imports nothing from src/
```

Dependency rule, one direction only:

```
types  ->  sim  ->  data  ->  recommend  ->  simulation  ->  state  ->  agent  ->  scene | ui
```

- `src/types/` imports nothing but `src/types/`.
- `src/sim/` imports only `src/types/` and `src/stub`.
- `src/data/` may import `types`, `sim`.
- `src/recommend/` may import `types`, `sim`, `data`.
- `src/simulation/` may import `types`, `sim`, `data`, `recommend`. It's pure: no store, no DOM, no
  GL. A season takes a value and returns a report. It runs on the same science as the
  recommendation, using the site as it was in one measured year (Decision Record 14).
- `src/state/` may import everything below it.
- `src/agent/` may import everything below it, including the store, and may import neither
  `src/scene/` nor `src/ui/`. It's the natural-language router: it turns a typed sentence into one
  of a closed list of intents and drives the store's own actions with the result. The restriction
  exists so the router stays provable without a DOM, a GL context or a mounted component, which is
  what makes the accuracy corpus in `src/agent/lexical.test.ts` runnable.
- `src/scene/` and `src/ui/` may import everything, but must not import each other's internals. They
  meet through `src/state/`.
- `workers/proxy/` is a separate TypeScript project (`tsconfig.worker.json`) and shares no code
  with the browser bundle. Duplicating the cache-key helper there is deliberate.

### 1.1 The hard rule: `src/sim/` has zero three.js and zero React

Physics must be unit-testable with no GL context and no renderer. That includes the GPU backend:
`src/sim/gpu/webgl2.ts` talks to a raw `WebGL2RenderingContext` on an `OffscreenCanvas`, and doesn't
go through three.js. The bake runs on WebGL2, and on the CPU in a browser that has none.
`src/scene/` only renders.

Two mechanisms enforce this boundary, because a lint rule alone can be silenced.

**Mechanism 1: Biome `style/noRestrictedImports`, scoped by path.** It lives in `biome.jsonc` as one
`overrides` block per layer, each carrying the message that names the rule being broken:

- `src/sim/**/*.ts` may import neither `three`, `three-*`, `@react-three/*`, `react`, `react-dom`
  nor `zustand`, and no `data`, `recommend`, `state`, `scene` or `ui` module by `@/` alias or
  relative path.
- `src/types/**/*.ts` is a leaf and may only import from `src/types`.
- `workers/**/*.ts` is standalone and may not reach into `src/`.

Biome's rule has no `allowTypeImports` escape, so `import type { Vector3 } from 'three'` is also an
error. `biome.jsonc` is where a rule is added.

**Mechanism 2: a source-scanning unit test.** `src/sim/boundary.test.ts` globs every
non-test file under `src/sim/` with Bun's `Glob`, reads each one with `node:fs`, and asserts the
extracted import specifiers contain no forbidden package and no upstream layer. It runs on every
commit with the rest of the unit suite under `bun test` and survives an inline suppression
comment. Both mechanisms fail on a planted `import * as THREE from 'three'`.

## 2. Data flow

Each hop names the module that owns it. No hop is owned by two modules.

| # | Hop | Owning module | Key export |
|---|---|---|---|
| 0 | text query -> lat/lon, place label, country code. lat/lon -> the fallback timezone where no upstream names one | `src/data/geocode.ts` | `geocode`, `timezoneFor` |
| 1 | lat/lon -> Koppen, hardiness, frost normals, soil, climate normals | `src/data/static-layers.ts` | `koppenAt`, `hardinessAt`, `frostNormalsAt`, `soilAt` |
| 2 | lat/lon -> raw TMY payload -> `TmySeries` | `src/data/tmy.ts` | `fetchTmy`, `normalizeTmy` |
| 3 | TMY -> GDD curves, chill CH/CU/CP, heat days | `src/data/agronomy.ts` | `chillAccumulation`, `seasonGdd` |
| 4 | 0-3 assembled into one `Site` | `src/data/site.ts` | `resolveSite` |
| 5 | 8760 instants, each the moment its row's irradiance stands for -> solar position, air mass, `E_0` | `src/sim/solar.ts` | `irradianceInstants`, `solarPositionSeries` |
| 6 | GHI-only source -> DNI + DHI (inert when all three present), then GHI, DNI and DHI closed against the sun for the bake, the layout search and the PV report | `src/sim/decomposition.ts` | `resolveWeather`, `decompose`, `selectDecompositionModel` |
| 7 | The light on both faces of a PV row, or of a dual-axis array's panels | `crates/agv-sim/src/transposition.rs`, `crates/agv-sim/src/pv/sheds.rs` and `crates/agv-sim/src/pv/grid.rs`, run inside `agv_annual_chain` | `perez_sky_state`, `face_light`, `PanelGrid::light` |
| 8 | `PvArray` + tracker + time -> `PanelPolygon[]` | `src/sim/geometry.ts` | `panelSnapshot` |
| 9 | sky discretization + cumulative weights + sun direction binning | `src/sim/skydome.ts` | `cumulativeSky`, `binSunDirections` |
| 10 | GPU cumulative-sky accumulation, with the light the panels' glass mirrors and each cell's sky view factor | `src/sim/backend.ts` + `src/sim/gpu/*` + `src/sim/cpu.ts`, the glass in `src/sim/glass.ts` | `SkyMatrixBackend.accumulate` |
| 11 | beam visibility, polygon shadow projection | `src/sim/shading.ts` | `beamVisibilityRaster`, `projectPanelToGround` |
| 12 | inter-reflection between the ground and the module undersides | `src/sim/viewfactor.ts` | `interreflectionGain` |
| 13 | accumulation -> `DliRaster` (annual + 12 monthly slices) | `src/sim/raster.ts` | `dliRasterFromAccumulation` |
| 14 | raster -> per-bed per-month `BedLight`, `SeasonLight`, RSR | `src/sim/aggregate.ts` | `bedLight`, `seasonLight` |
| 15 | geometry-only compliance from the raster | `src/sim/compliance.ts` | `checkMassachusettsSmart` |
| 16 | orchestration of 5-15 off the main thread | `src/sim/pipeline.ts` + `src/sim/worker/*` | `runSimulation`, `createSimClient` |
| 17 | crop catalog, ECOCROP envelopes, Laub curves, DLI class table | `src/data/crops.ts` | `loadCropCatalog`, `laubCurve` |
| 17b | CSL-JSON -> typed `CitationRecord` registry | `src/data/citations.ts` | `loadCitations` |
| 17c | ledger DOIs and URLs -> Crossref and DataCite answers and page hashes in a snapshot, which an offline test holds the ledger to | `src/data/registry.ts`, `scripts/check-sources.mjs`, `docs/CITATIONS.registry.json`, `src/data/citation-registry.test.ts` | `agreement`, `driftBetween` |
| 17d | catalog light figures, shade ceilings and Laub yield figures -> the source's own sentence for each, which an offline test holds to the ledger | `src/data/pinned-figures.ts`, `src/types/pinned.ts`, `src/data/pinned-figures.test.ts` | `PinnedNumber`, `PINNED_ROWS` |
| 18 | companion rules, rotation constraints, traditional ecological knowledge (TEK) rules | `src/data/companions.ts`, `src/data/tek.ts` | `partitionCompanionRules` |
| 19 | gates 1-6 | `src/recommend/stages/*`, facades over `crates/agv-agro/src/stages/` and `recommend/rank.rs` | `climateGate`, `lightGate`, ... , `rank` |
| 19b | two crops in one bed -> per-term compatibility verdict | `src/recommend/compatibility.ts` | `evaluatePair`, `phOverlap` |
| 20 | RSR -> banded relative yield | `src/recommend/yield.ts` | `laubRelativeYield`, `estimateYield` |
| 20b | preferences + ranked set -> ranked polyculture combinations | `src/recommend/suggest.ts` | `suggestPolycultures`, `allocateSpace` |
| 20c | plot + a measured year + what grew before -> per-planting season outcomes | `src/simulation/season.ts`, a facade over `crates/agv-agro/src/simulation/season.rs` | `simulateSeason` |
| 20d | ten measured years -> the site as it was in one | `src/data/site.ts` | `siteForYear` |
| 21 | answers + site -> up to five candidate geometries, each baked (run through the light simulation) at full quality and ranked by the grower's objective | `src/recommend/design.ts` | `suggestDesigns`, `candidatesFor` |
| 21b | shipped example asset -> `PersistedDesign` + `DliRaster` | `src/state/example.ts`, `src/data/example-raster.ts` | `loadExampleGarden`, `decodeExampleRaster` |
| 22 | everything -> store slices | `src/state/slices.ts`, `src/state/store.ts` | `useAppStore` |
| 23 | store -> scene graph | `src/scene/*` | `GardenScene` |
| 24 | store -> panels, band formatting | `src/ui/*` | `formatBandPercent`, `bandBasisLabel` |

Two Perez models exist and must not be collapsed: the 1990 model in
`crates/agv-sim/src/transposition.rs` (48-coefficient `allsitescomposite1990`, whose sky split
`perez_sky_state` feeds both faces of a PV row) and `perezSkyRadianceDistribution1993` in
`src/sim/skydome.ts` (the sky radiance dome feeding the sky patches). Decision Record 2.3 requires
PV yield and ground DLI to read one sky, and that shared sky is `CumulativeSky`.

RSR (relative shade ratio) and "shade fraction" are the same quantity. The canonical name is RSR,
and `src/sim/units.ts#relativeShadeRatio` is the single definition.

Hop 2, `fetchWeather`, asks four sources in turn: Open-Meteo's ten-year hourly archive, then PVGIS,
then NASA POWER, then NSRDB. Open-Meteo has 8 s to start answering. Past that, the sources behind it
are asked in the same order while its request stays out, and the first whole year wins (`hedged` in
`src/data/hedged.ts`). Once its response has started to arrive it's waited for, so a slow connection
still gets the ten measured years. PVGIS comes second because it answers its whole typical year in
about 4 s where POWER's hourly endpoint is five sequential two-year chunks at up to 12 s each. The
cost is that PVGIS gives a typical year with no measured years behind it, and the season simulation
tells the user so. The weather's dataset label carries the radiation database PVGIS chose for the
place (`PVGIS-ERA5` at Amherst, `PVGIS-SARAH3` on the Meteosat disk). A source whose year can't have
happened (`implausibleWeather`) counts as failed and the chain moves on.

### Hop 23: what owns the pointer in Move mode, and why `dragging` exists

Two things in the scene take the pointer for a drag: the plot's corner handles in
`scene/PlotBoundary.tsx` (spheres, shown only in Move mode) and `useGroundDrag` in
`scene/useGroundDrag.ts`, which moves a bed with its plants, a row of panels or a corner across the
ground while the camera holds still, and writes the store once on release. A corner drag on a
rectangle holds the opposite corner and resizes (`movedCorner` in `src/state/geom.ts`). Decision
Record 22 gives the reasons for choosing this over a `TransformControls` gizmo.

A gizmo shows why `dragging` exists. r3f's raycast passes straight through a gizmo's arrows to the
ground behind, so pressing an arrow reaches `Ground.onPointerDown` first, which calls
`selectBed(null)`, which unmounts the gizmo in the same tick it grabbed the axis. The arrows draw,
the controls report the correct axis, and nothing moves. The corner handles sit over that same
ground, so they face the same problem.

`AppState.dragging` carries the rule. Three things about it are load-bearing:

- While it's raised, a direct-manipulation handle owns the pointer.
- The handle raises it on the press and lowers it on release. `useGroundDrag` also captures the
  pointer, so a drag keeps going after the pointer leaves the object it started on.
- `Ground`, `BedMesh`, `PlantInstances`, `HouseMesh`, `TreeMesh` and `PvArrayMesh` all consult it
  before treating a press as a click. Another click target added to the scene must do the same.
  Otherwise a drag over it clears the selection, and the cause sits in a file that never mentions
  `dragging`.

### Hops 13-15 describe one arrangement, and must record which

`DliRaster`, `BedLight` and the compliance checks are all functions of a particular arrangement of
panels and beds. Nothing recomputes them when that arrangement changes, so an edit leaves every one
of them describing a garden that is no longer on screen. Without a guard, dragging a panel moves the
panel, leaves the ground colors, the crop ranking and the checks where they were, and the editor
goes on reporting `Simulation: ready`.

`src/state/light-freshness.ts` is the answer, and its shape is the part worth preserving.
`lightGeometryKey(plot)` serializes what hop 13 reads. **A bed is its outline and nothing else.**
Its plants, its name, its soil and its water use the light answer and don't change it, so planting a
bed or typing its pH must not send a grower back to the simulation, or throw away a light that took
a minute. A bake stamps that key onto `lightGeometry`, and `lightIsStale(state)` compares it against
the plot as it stands.

The key is derived from the plot on purpose. A `lightStale` flag set by each editing action is the
design to avoid: a one-shot boolean that the next code path forgets to set fails silently and looks
like a different bug. Every field on an array or an obstruction joins the key by being spread, so a
geometry field added later is covered without a second edit. The ranking's own key, `autoRunKey` in
`src/ui/useAutoRecommend.ts`, takes each bed whole, because its soil and its water move the ranking.

`src/ui/useAutoLight.ts` closes the loop by re-running the bake once the geometry stops changing. It
debounces on the key, for the same reason: a boolean goes true on the first nudge and stays true, so
a timer keyed on it fires part-way through the third adjustment when it should fire after the last
one.

### Hop 22: the session's history, and what a restore keeps

`src/state/history.ts` keeps undo and redo for the session in a store of its own, outside
`AppState`, so a reload starts with nothing to undo. It steps over `HISTORY_KEYS`, the design the
grower authored, and leaves out what they only looked at and the seasons that were run. `location`
is out too. Putting a place back takes a fresh lookup, and a lookup writes onto the plot in ways a
restore wouldn't repeat, so a change of coordinates empties the history and an undo never crosses a
town. Edits less than `WRITE_DELAY_MS` apart make one step, the last 500 steps are kept, and
`clearDesign` and `resetAppStore` empty them. A step comes back through `restoreDesign`, which
settles each derived slice the way an edit of the same field does. The raster stays, and each bed's
reading is taken off it again, when its `lightGeometry` stamp equals the key of the plot coming
back, so undoing a move made since the last bake costs no bake. Any other stamp sends the bake back
to idle, and `useAutoLight` computes it again.

On a laptop the toolbar holds the Undo and Redo buttons. At 760px and below they sit in the bottom
bar of `src/ui/MobileTabs.tsx`, in a named region beside the tabs, because that bar is the one
strip of controls on screen on both tabs. Both pairs go `aria-disabled` when they have nothing to do. A
button pressed down to its last step then keeps the focus that press gave it, and each ignores a
press in that state. `useEditKeys` answers the keys that do the same at every width, and exports
the `aria-keyshortcuts` strings both pairs announce.

## 3. Uncertainty is a type-system requirement

Decision Record 7 says never render a single-point yield number. The types enforce that.

`src/types/brand.ts` declares one phantom symbol:

```ts
declare const phantom: unique symbol
export type Brand<T, Tag extends string> = T & { readonly [phantom]: Tag }
export type Sealed<Tag extends string> = { readonly [phantom]: Tag }
```

`phantom` is `declare`d, so it has no runtime existence: branded values survive `postMessage`
structured clone unchanged, which matters because rasters and estimates cross the worker boundary.
It's not exported, so no module outside `src/types/` can produce a `[phantom]` key. Sealing
therefore gives nominal typing.

`src/types/band.ts` builds on it:

```ts
export interface Interval<T extends number> extends Sealed<'Interval'> { lower: T; upper: T }
export interface Banded<T extends number> extends Sealed<'Banded'> {
  interval: Interval<T>
  confidence: ConfidenceLevel
  dominantSource: UncertaintySource
  contributions: readonly UncertaintyContribution[]
}
```

Consequences, all verified by `@ts-expect-error` assertions in `src/types/contract.test.ts` (a
directive that stops erroring is itself a compile error, so the invariants can't silently rot):

1. `const y: Banded<Fraction> = 0.86` doesn't compile. A number isn't a band.
2. An object literal `{ interval: { lower, upper } }` doesn't compile. Only `banded()` and
   `interval()`, exported from `src/types/band.ts`, can mint one.
3. `YieldEstimate.relativeYield` is `Banded<Fraction>` and `absoluteYieldKgPerM2Season` is
   `Banded<KgPerM2Season> | null`. There's no scalar yield field anywhere in the type graph, so
   `const n: number = estimate.relativeYield` doesn't compile.
4. `Banded` carries `dominantSource: UncertaintySource` and an itemized `contributions` list. The UI
   formatter `src/ui/format.ts#attributionLabel` consumes it, so Decision Record 7's requirement to
   attribute the band to the crop term is met by a field on the type.
5. Collapsing a band is possible only through `unsafeBandMidpoint`, which returns
   `PointEstimate<T>` (a distinct brand). No formatter in `src/ui/format.ts` accepts a
   `PointEstimate`, so a collapsed value has nowhere to be rendered.

Where the band is computed: `laub_relative_yield` in `crates/agv-agro/src/shade_response.rs`,
reached from `src/recommend/yield.ts#laubRelativeYield` over the wasm boundary, is the only producer
of a yield band. It interpolates the Laub 95% **confidence** intervals (`LaubCurve.anchors`, per the
nine crop groups) and `estimate_yield` widens with the +/-10% seasonal cumulative PAR term. Optics
tolerance is one contribution, and `dominantSource` is `'crop-response'` for every yield band, as
Decision Record 7 requires.

`RasterQuality.seasonalParHalfWidthFraction` carries the optical +/-10% down from `src/sim` so the
recommender doesn't hard-code it.

### 3.1 Interval kind is a typed field

`Banded<T>` carries `intervalKind: 'confidence' | 'prediction' | 'tolerance' | 'range'` and
`banded()` requires it. `src/ui/format.ts#intervalNoun` is the only place that turns that into
English, so no renderer can name an interval type in a hardcoded string. A hardcoded noun is how a
confidence interval comes to be labeled a prediction interval.

`LaubCurve.intervalKind` goes further and is pinned to the literal `'confidence-95'`: Laub
tabulates only confidence intervals (Decision Record 7), so the wrong value is unrepresentable.

### 3.2 Provenance: an uncited scientific value is unrepresentable

`docs/CITATIONS.csl.json` (153 CSL-JSON entries) is the single source of truth for every
bibliographic field. No author, title, year, DOI or URL string may be written in TypeScript.

- `scripts/generate-citations.mjs` (`bun run generate`) reads the CSL-JSON and emits
  `src/types/citation-ids.generated.ts`, a `CITATION_IDS` const array plus `type CitationId =
  (typeof CITATION_IDS)[number]`. `CitationId` is therefore a **literal union of the 153 real
  citekeys**, so a typo is a compile error and a work that doesn't exist can't be referenced.
  `src/data/citations.test.ts` pins the union to the JSON.
- `src/data/citations.ts` is the single loader. It dynamically imports the CSL-JSON (Vite splits
  it into its own ~37 kB gzipped chunk), validates every id against the generated union and
  projects each entry into a `CitationRecord`. Everything else in the tree refers to works by
  `CitationId` alone.

`src/types/cited.ts` mirrors the `Banded` technique. `Cited<T>` is a `Sealed<'Cited'>`
discriminated union on `provenance`:

| Variant | Meaning | Extra obligation |
|---|---|---|
| `verbatim` | quoted from the source | `citations: NonEmpty<CitationId>` |
| `derived` | algebraically recovered, e.g. the Laub b1/b2 coefficients | `derivation: string` |
| `inferred` | Tier C class-level inference, most per-crop DLI values | `basis: string`, `tier` pinned to `'C'` |
| `computed` | produced by this app's own model | `model: string` |
| `unsourced` | explicitly acknowledged as having no backing | `justification: string`, `citations: readonly []` |

`NonEmpty<T> = readonly [T, ...T[]]`, so `citations: []` doesn't compile on any cited variant. The
seal means only the factories in `src/types/cited.ts` can mint one. `SourcedCited<T>` excludes the
unsourced variant, so a function that requires backing simply takes `SourcedCited<T>` and an
unsourced value is rejected at compile time. Verified by seven `@ts-expect-error` assertions in
`src/types/cited.test.ts`.

Applied at: `LightRequirement.dliMinMolM2Day`/`dliTargetMolM2Day`/`maxDesignRsr` (all
`SourcedCited`), `Crop.coldHardinessMinC`, `LaubCurve.anchors` (`VerbatimCited`),
`LaubCurve.coefficients` (**`DerivedCited`** as a static type, so the recovered coefficients can
never be presented as Laub's own published values), and `DistanceGradientTemplate.samples` (`Cited`,
because the middle points of the dehesa gradient are interpolated).

`src/data/catalog/schema.ts` maps Decision Record 7 directly onto the type: a Tier C row becomes
`citedInferred`, and only tier A and B rows may claim `citedVerbatim`.

### 3.3 Every `unsourced` value is registered and shown

Three mechanisms, each enforced in code:

1. `unsourcedClaim(value, justification)` is the only constructor and the justification is required.
2. `src/data/gaps.test.ts` globs the whole `src` tree and asserts that the set of files calling
   `unsourcedClaim(` equals a declared allowlist. A new uncited claim fails the build until it's
   registered.
3. `src/data/gaps.ts#provenanceLedger()` walks the shipped catalog, companion rules, TEK rules and
   distance gradients and returns every gap. The ledger is **derived from the data**, and
   `src/ui/SourcesPanel.tsx` renders it to users next to the full reference list with DOI links,
   access level and peer-review status.

Companion rules follow the same rule: `ScorableCompanionRule.citations` is `NonEmpty<CitationId>`,
so a grade A or B rule that can't cite a verified work doesn't typecheck. Three rules whose only
sources are absent from the corpus (`marigold-cover-nematode`, `biofumigation-macerated`,
`sorghum-residue-weed-suppression`) are grade C experimental and appear in the gaps ledger, where
they move no scores.

### 3.4 Companion evidence: D and E are unscorable by construction

`src/types/companion.ts` is a discriminated union on `grade`:

- `ScorableCompanionRule` has `grade: 'A' | 'B'` and is the only variant with `effect: Banded<Ratio>`,
  `effectMetric`, `studyCount` and `competitionPenalty`.
- `ExperimentalCompanionRule` has `grade: 'C'` and `display: 'experimental'`.
- `FolkloreCompanionRule` has `grade: 'D' | 'E'`, `display: 'folklore-panel'` and `contradictedBy`.

Every scoring signature takes `readonly ScorableCompanionRule[]`. Passing `CompanionRule[]`,
`ExperimentalCompanionRule[]` or `FolkloreCompanionRule[]` is a compile error, so the only route
into scoring is `src/data/companions.ts#partitionCompanionRules`, which returns three separately
typed arrays. Grade D/E rules can only reach `src/ui/FolklorePanel.tsx`, which accepts exactly
`FolkloreCompanionRule[]`. "Aromatic herbs repel pests" is grade E and is structurally incapable of
moving a layout.

`src/types/evidence.ts` also carries the orthogonal per-field data tier (`DataTier = 'A' | 'B' | 'C'`,
Decision Record 7: most per-crop DLI values are Tier C). `Sourced<T>` wraps a value with its tier
and citations, and `Crop.light` uses it on every DLI field.

### 3.5 Units

Every numeric field either names its unit in the property (`clearanceHeightM`, `dliMinMolM2Day`,
`monthlyPrecipMm`) or carries a branded type from `src/types/units.ts`. Angles and irradiance are
always branded, because those are the mixing bugs that actually happen:

`Degrees`, `Radians`, `DegreesLatitude`, `DegreesLongitude`, `WattsPerM2`, `WattsPerM2Sr`,
`MegajoulesPerM2Day`, `KwhPerM2Day`, `MicromolPerM2Sec`, `MolPerM2Day`, plus `Meters`, `Celsius`,
`Millibars`, `Fraction`, `Ratio`, `ChillHours`, `UtahChillUnits`, `ChillPortions`, `DegreeDaysC`,
`KgPerM2Season`, and the rest.

Brands are erased at runtime, so `Float32Array` payloads stay plain. Constructors (`degrees(x)`,
`molPerM2Day(x)`) are unchecked casts by design: validation belongs at the data boundary, where a value
enters once. `Radians` and `Degrees` are mutually unassignable, which is the whole reason
`toRadians`/`toDegrees` exist in `src/sim/units.ts`.

Discriminated unions replace optional-field soup throughout: `TrackerConfig` (four variants),
`CriterionResult` (meets/misses/approximate/estimate/not-applicable), `RecommendationVerdict`
(recommended/marginal/excluded), `LimitingFactorKind`, `AsyncState<T>`, `CompanionRule`.

## 4. Workers

Two unrelated things are called "worker". They share no code.

### 4.1 Cloudflare Worker edge proxy (`workers/proxy/`)

Responsibilities, and nothing else:

1. Proxy **PVGIS v5.3**, which forbids AJAX by written policy (Decision Record 9).
2. Proxy **NREL NSRDB**, to keep the API key server-side. Host is an env binding, so a host change
   such as `developer.nrel.gov` -> `developer.nlr.gov` is a config change. The route paths live in
   `workers/proxy/routes.ts` and have to be edited when the dataset changes. The dataset is GOES TMY
   v4.0.0.
3. Proxy **Open-Meteo**, which needs no credential and is here so the cache absorbs repeat requests.
   An optional `OPEN_METEO_API_KEY` secret moves it to the paid `customer-` host with the key as
   `apikey`. Deleting the secret (`bun run secret:open-meteo-delete`) puts it back on the free host.
   Once the plan ends that is cleanup, because a key the paid host refuses falls back to the free
   host on its own.
4. Proxy **SoilGrids**, which needs no credential and is here for its fair-use limit and its lack of
   an uptime guarantee, under a finer cache key than the rest.
5. Cache each of them aggressively at the edge.
6. Emit CORS headers scoped to the configured origins.

**The two reasons are different and must not be confused.** PVGIS and NSRDB are here because a
browser can't hold the credential or the policy exemption. Open-Meteo is here because it's free,
unauthenticated and rate limited per IP unless the optional paid key is set, and called on **every**
site resolve: one developer reloading a handful of times in a minute earns a 429, and a lecture hall
opening the app at once is thirty identical requests from thirty addresses for a town. Behind the
cache that's one upstream request per town per year. When adding another upstream, decide which
reason applies. Routing something through for neither reason burns the free tier for nothing.

SoilGrids is here for Open-Meteo's reason and two more. ISRIC publishes a fair-use limit of 5 calls
a minute for the API and describes it as a beta with no uptime guarantee. A lookup asks it up to
five times, the point and then a ring of four that stops at the first reading, and every page load
asked again. Behind the cache a place costs ISRIC its calls once a year however many visitors ask
about it, and a stalled answer costs the visitor one 15 s wait.

The site's height above sea level comes with the weather, from the archive body's own `elevation`
field, so there's no elevation upstream to proxy. Decision Record 9b has the reason.

The Worker does **not** proxy NASA POWER or Overpass. Those stay browser-direct (CORS verified).
NASA POWER is asked first for a place's thirty years of daily weather. It answers a browser's
preflight with a 404, so a direct request carries no header but `Accept`. Two small requests to
Open-Meteo go straight from the browser first: the day that names the time zone and the thirty years
of nightly lows. Open-Meteo serves a caller one request at a time, and behind the Worker all
visitors are one caller, so there they'd wait for the ten years of hours. Where Open-Meteo refuses
the browser, the Worker is asked, so a classroom that has spent its shared address's allowance reads
the cache. Nominatim and Photon are proxied and held for a week (`TTL_GEOCODE_SECONDS`): a place
name is a text search against a live index, so its answer is good for days where a TMY's is good for
a year. A place-name lookup carries its own key, separate from the coordinate key below.

It doesn't transform payloads. Normalization into `TmySeries` happens in
`src/data/tmy.ts#normalizeTmy`, in the browser, where it's unit-testable.

**Cache key scheme** (`workers/proxy/cache.ts`):

```
v{schemaVersion}/{upstream}/{lat}/{lon}/{dataset}/{variant}
```

- `lat`/`lon` quantized to 0.01 deg by default (Decision Record 9) and rendered with `toFixed(2)`,
  so `42.3736` and `42.3701` collapse to the same key. At mid-latitudes 0.01 deg is ~1.1 km, well
  inside TMY spatial resolution.
- A route whose upstream resolves finer sets `Route.coordinateDecimals`, and `buildCacheKey` keeps
  that many places. SoilGrids sets 3 (0.001 deg, ~110 m). Its pixels are 250 m across and a miss
  forwards the caller's exact point upstream, so an entry holds the answer for whichever point asked
  first. At ~1.1 km that answer would go to every garden in the square. A route that sets nothing
  keeps the two-decimal key it always had.
- `dataset` distinguishes e.g. `tmy` from `seriescalc`, `upstream` is one of the ones above.
- `variant` is every other parameter of the query, sorted and encoded, so an option the app never
  sends gets an entry of its own. **Open-Meteo serves the 1991-2020 climate normals and the
  2015-2024 hourly record from one path**, `/v1/archive`, distinguished only by the `daily=` or
  `hourly=` parameter, so a key built from path and location alone would answer a request for 8,760
  hourly records with thirty years of daily means, and nothing would catch the mistake. The location
  stays out of it: the coordinates are already in the key, quantized, and folding the raw pair back
  in would give every visitor an entry of their own and cache nothing.
- `Route.about` names the parameters that say what a request is about: the point, by the names its
  upstream reads, or the words of a search. A request has to carry each of them once. The key is
  read from the same names, so an answer is filed under the place it's about.
- `schemaVersion` is the manual cache-bust. Bump it when a normalizer changes meaning.
- The client's URL and the Worker's allowlist are checked against each other in
  `src/data/http.test.ts`, with no hardcoded copy on either side. A path that drifted on either side
  causes a silent outage: nothing in the client can tell a blocked path from a dead upstream.
- Key is materialized as a synthetic `https://cache.invalid/{key}` request for the Cache API.

TTLs: `TTL_TMY_SECONDS` is one year (a TMY for a fixed point doesn't change), and so is
`TTL_SOIL_SECONDS` (a release of the soil map doesn't change). `TTL_ERROR_SECONDS` is 60 for a 4xx
and `TTL_OUTAGE_SECONDS` is 10 for a 5xx, so an upstream outage isn't pinned for a year, or for the
minute the client waits before it asks again. Held for a minute, a 502 would answer the client's
first scheduled retry with the failure it had already read. A 200 that carries a web page is a
failed answer: a service in maintenance can redirect to a notice page. The Worker answers 502 in its
place and keeps it out of both tiers, and a page that a tier already holds reads as a miss. A 429 is
forwarded and held for the full 60 s, which turns a stampede into one upstream request a minute.
`withRetry` in `src/data/http.ts` correspondingly does **not** retry a 429, because the backoff
there is a quarter of a second and a retry spends two more of the requests the limit is counting.
The client's deadline for the response headers is `RESPONSE_DEADLINE_MS` (12 s) on an upstream it
reaches itself and `PROXIED_DEADLINE_MS` (20 s) through the Worker. The Worker bounds its own wait
for an upstream at `UPSTREAM_TIMEOUT_MS` (15 s) and answers 504 past it, so the client outlasts it
and reads either the upstream's answer or the 504. The client's retries, a quarter of a second and
then half a second behind a 504, land on the held failure and read it at once, so a stalled upstream
costs the browser the Worker's 15 s once. For the hourly record, `hedged` asks the next source after
8 s, before those 15 s are up. The browser then hangs up on Open-Meteo, and the Worker holds that
request in `waitUntil`, so the answer still reaches both tiers for the next visitor. For the daily
normals NASA POWER is asked first, and Open-Meteo after 5 s.

`bun run dev` has no Worker behind it, so `dev-proxy.ts` sends `/api/proxy/open-meteo/*`,
`/api/proxy/soilgrids/*` and the two geocoders straight to their upstreams. PVGIS and NSRDB can fall
back silently when nothing is on `:8787`, because both have fallbacks. The weather has none, and
without its rule the soil would read as out of reach on every lookup. `wrangler dev` fetches from
the developer's own IP, so the rate-limit relief the Worker exists for can't be shown locally.

### 4.2 Simulation web worker (`src/sim/worker/`)

A bake must not block the main thread. `createSimClient()` owns a dedicated worker, and
`handleSimRequest` runs `runSimulation` inside it.

- Protocol is `SimRequest` / `SimResponse` in `src/sim/worker/protocol.ts`, a discriminated union on
  `type`. `run` carries a `cacheKey`, `cancel` carries the request id.
- Results come back with `Float32Array` buffers in the `transfer` list
  (`src/sim/raster.ts#rasterTransferables`), which moves each buffer without a copy.
- Client-side memo key is `src/sim/worker/client.ts#simCacheKey(site, plot, weather, options)`,
  hashing site coordinates, the plot's outline, array geometry, bed footprints, TMY provenance and
  simulation options. Moving the camera, changing the month overlay or reranking crops must leave it
  valid. Changing tilt, pitch, clearance height, tracking mode or cell size must invalidate it.
- A new `run` cancels the one in flight. Progress is reported per chunk so the UI can show a
  progressive raster.
- The precise light check (Decision Record 5) runs in the same worker with the same batches, so the
  page stays usable through it. A cancel, an edit to the garden or a new place ends it at the next
  batch.

If `OffscreenCanvas` or its WebGL2 is unavailable, `createBackend` falls back to `'cpu-reference'`
and the same protocol is used, only the wall clock changes. The precise light check stops there with
a message, because the CPU would take minutes to hours over it.

## 5. Performance budget

The starting plot's bake makes 4,549 passes (Decision Record 5). Measured on WebGL2 on an M3 Max, it
takes **0.5 s** the first time at a place and **0.15 s** from then on, since the place's suns and
skies are kept. Where the first one's time goes:

| Subsystem | Owner | Budget | Note |
|---|---|---|---|
| SPA, 8760 h + 4 sub-steps | `src/sim/solar.ts` | 150 ms | kept for the place |
| Decomposition adapter | `src/sim/decomposition.ts` | 2 ms | on NSRDB, which ships all three components. Kept for the place |
| Sky patch build + cumulative weights + sun binning | `src/sim/skydome.ts` | 220 ms | 2,305 patches, 2,244 sun directions on a 2 deg grid. Kept for the place |
| Panel polygon generation | `src/sim/geometry.ts` | 4 ms | once per snapshot |
| **GPU accumulation** | `src/sim/gpu/webgl2.ts` | **125 ms** | 4,549 passes, in batches of 8 ms of GPU time paced by fences, one draw capped by `MAX_RAY_TESTS_PER_DRAW`, with the readback |
| `DliRaster` assembly and per-bed aggregation | `src/sim/raster.ts`, `src/sim/aggregate.ts` | 20 ms | 267 by 260 cells |
| **Total bake** | | **520 ms** | fixed rows. Three of RAREC's rows following the sun take 1.1 s, and a bake casts at most 64 poses |

Separate budgets outside the bake:

| Path | Budget | Note |
|---|---|---|
| Interactive sun scrub | 16.6 ms/frame | one shadow map per frame, `src/scene/SunRig.tsx` |
| A year of electricity | 50 to 150 ms for rows, 400 to 1,600 ms for a dual-axis array | runs on the main thread through the physics wasm |
| Recommendation pipeline, 264 crops x 4 beds | 18 ms | runs on the main thread through the crop-science wasm (`auto_recommend`, about 4 ms a bed, an 816 kB answer). A worker would need its own copy of the installed tables, 266 kB of brotli, so the main thread keeps it |
| Layout search | five candidate bakes at the light check's quality, 0.8 to 3.0 s on an M-series GPU for plots from 10 x 7 m to 30 x 20 m (Decision Record 10c), the site's sky computed once for all five | reports progress per candidate through `DesignProgress` |
| Site resolution | network-bound | show partial `Site` as fields land, and keep the canvas responsive |
| Crop catalog | 600 KB gzipped | columnar JSON, lazy-loaded after first paint |

The frame rate during a bake was measured in headless Chromium on Metal, with an M-series GPU, a 120
Hz display, the starting plot and two runs, as `requestAnimationFrame` gaps on the main thread. The
scene keeps the display's cadence through the GPU work: while the draws run, the median gap is 8.3
ms and no gap passes 18 ms, for the first light bake and for the layout search's five bakes alike.
The frame where a light check lands takes 17 to 25 ms, and the one where a precise check on 0.06 m
squares lands takes about 125 ms. Three things keep the frame rate steady. The bake runs in a Worker
on an `OffscreenCanvas`, so its JavaScript never holds the thread that draws. A draw is capped at
`MAX_RAY_TESTS_PER_DRAW` cell-direction-panel tests, three for a panel that mirrors light
(`src/sim/gpu/webgl2.ts`), about 20 ms of GPU, because the GPU's watchdog judges command buffers.
And the loop paces itself on the GPU's own progress: a fence sync after every batch of draws, polled
between tasks, at most `IN_FLIGHT` batches submitted ahead of the fences that settle them, each
batch sized in whole draws to `frameBudgetMs` of GPU time from the cost per direction the fences
measure, and the readback issued only once the last fence has signaled.
`AccumulationRequest.passesPerFrame` is the first batch's size, before anything has been measured.

The `IN_FLIGHT` depth sets the balance between the bake's speed and the scene's frame rate. The
scene's frames share the GPU with the bake, and a frame waits behind any bake work already committed
to the GPU. `IN_FLIGHT` is four, so a frame waits at most four batches of 8 ms. At six, a fifth of
the layout search's frames stretch past 20 ms, and at twelve, half do. With the whole of a tracker's
bake queued at once, the scene freezes for up to 650 ms with the page's main thread idle throughout:
the worker's `readPixels` waits for the backlog inside the GPU process, and the compositor waits
behind it. A bake takes up to a tenth longer than it would with the whole of it queued, and that is
the GPU time the scene's frames get while it runs.

The frames that do stretch are on the main thread, where a result lands: two hitches of 25 and
33 ms in the first 150 ms of the first bake as the site and its weather land, and 100 to 260 ms once
per candidate during the layout search as each one is evaluated, plus four of 60 to 90 ms at the
search's start (the solar year and the tilt sweep `design.ts` runs before the first bake, eight
plans at a time). Those are the figures to hold the budget table above against.

The bake runs on WebGL2, and on the CPU in a browser that has none.

## 6. Resolution and correctness constants

Fixed by the Decision Record, and encoded as constants so code review doesn't reopen them:

- `src/sim/skydome.ts`: `REINHART_MF4_PATCH_COUNT = 2305`, `REINHART_MF2_PATCH_COUNT = 577`,
  `TREGENZA_PATCH_COUNT = 145`, `DEFAULT_SUBSTEPS_PER_HOUR = 4`, `DEFAULT_SUN_BINNING_DEG = 2`. The
  beam is never binned into sky patches.
- `src/sim/solar.ts`: `irradianceInstants` is the one place a weather row meets the sun (Decision
  Record 2.5a). A row's irradiance stands for `TmySeries.irradianceOffsetMs` after the start of its
  hour, and the hourly sun, the closure of the components, the Perez sky, the peak-hour pose, the PV
  report, the layout search, the coarse tile driver and the Rust energy report all read the sun
  there. The beam's sub-steps sit at the centers of equal parts of the hour around that moment: four
  of them around :30 read :07.5, :22.5, :37.5 and :52.5, and one reads the moment itself. The
  closure of the components rewrites the diffuse for every source but PVGIS, whose beam it rewrites
  (`TmySeries.closureComponent`). `resolveWeather` in `src/sim/decomposition.ts` hands the bake, the
  layout search and the PV report that one closed series, and `resolved_year` in
  `crates/agv-agro/src/energy/report.rs` hands it to the Rust report.
- `src/sim/units.ts`: `PAR_FRACTION_DEFAULT = 0.45`, `PHOTON_CONVERSION_UMOL_PER_J = 4.57`,
  `BROADBAND_UMOL_PER_J = 2.06`, `SOLAR_CONSTANT_W_M2 = 1361.1`.
- `src/sim/pipeline.ts`: `FINAL_OPTIONS`, the light check's cell size, sky, suns and poses, and
  `preciseOptionsFor`, the precise light check's (Decision Record 5).
- Ground shading is explicit per-panel polygon projection
  (`src/sim/shading.ts#projectPanelToGround`). `vfGroundSky2dOracle` in
  `src/sim/viewfactor.ts` exists solely as a unit-test oracle for the degenerate infinite-row case
  and must never appear on a user path.
- The planner runs on the typical year. A season in the simulation mode runs on a measured calendar
  year, whose `WeatherProvenance.isTypicalMeteorologicalYear` is false and whose `datasetLabel`
  names the year, or on the typical year where the grower picks it or the source has no measured
  years (Decision Record 14.1).
