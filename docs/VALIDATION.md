# Validation record: what has been checked against the outside world

This file answers one question: **which numbers the app produces have been compared against
something outside the app, and which have only ever been compared against the app's own earlier
decisions.**

Four bands, from most to least externally checked. A number moves between bands only when it's
checked against something new.

## 1. Externally arbitrated: checked against a named physics oracle

Every step of the solar geometry and the PV chain is checked against a named external reference,
in a test file a reader can run.

| Step | Oracle | Test |
|---|---|---|
| Solar position | NREL/TP-560-34302 worked example, `pvlib.solarposition.spa_python` | `src/sim/solar.test.ts` (`< 0.001 deg` on every angle), `crates/agv-sim/tests/nrel_spa.rs` |
| Irradiance decomposition (Erbs, DISC, DIRINT, Engerer2) | Erbs 1982's published polynomial, `pvlib`'s published DIRINT and DISC output | `crates/agv-sim/tests/pvlib_decomposition.rs` |
| Plane-of-array transposition (Perez 1990) | `pvlib.irradiance.perez`, all eight sky-clearness bins | `crates/agv-sim/tests/pvlib_transposition.rs` (`< 0.1 W/m2`) |
| Single-axis tracker rotation, backtracking on, and the pose of a row on a level or sloped axis | `pvlib.tracking.singleaxis` (`tracker_theta`) and `pvlib.tracking.calc_surface_orientation`, level and tilted axes, three ground cover ratios | `crates/agv-sim/tests/pvlib_tracking.rs`, `src/sim/geometry.test.ts` (`< 1e-6 deg` on the rotation, `< 1e-8 deg` on the pose) |
| Both faces of rows that never end: shaded fractions, view factors, each face's light | `pvlib.bifacial.infinite_sheds.get_irradiance` (Hay-Davies) and `pvlib.bifacial.utils`, pvlib 0.16.1, with no glass over the cells | `crates/agv-sim/tests/pvlib_infinite_sheds.rs` (`1e-9`) |
| What the modules' glass lets through, at each angle and averaged over an open face's sky, horizon and ground | `pvlib.iam.physical` with an anti-reflective coat, and `pvlib.iam.marion_integrate`, pvlib 0.16.1 | `crates/agv-sim/src/pv/glass.rs` (`1e-12` and `2e-5`) |
| The row ahead's shade on a sloped axis | `pvlib.shading.shaded_fraction1d` with the axis tilt | `crates/agv-sim/src/pv/chain.rs` (`the_shade_across_a_sloped_axis_matches_pvlib_and_rays_between_two_posed_rows`, `1e-9`) |
| Shade on a module's cells behind its bypass diodes | `pvlib.shading.direct_martinez` | `crates/agv-sim/src/pv/sheds.rs` (`martinez_reduces_to_linear_with_no_shade_and_matches_pvlib_where_there_is_some`, `1e-9`) |
| Ground/module view factor (degenerate infinite-row case) | `pvlib.bifacial.utils.vf_ground_sky_2d` | `src/sim/shading.test.ts` (`vfGroundSky2dOracle`, `0.002` absolute) |
| PV chain loss stack | PVWatts v5's own documented default combined loss (14.08%) | `src/sim/pv/chain.test.ts` (`combinedLossFraction(PVWATTS_DEFAULT_LOSSES)`) |
| Module temperature, inverter clipping | Faiman 2008, King et al. 2007 (Sandia inverter model), by formula | `crates/agv-sim/tests/geometry_spec.rs` (both thermal models reduce to air temperature in the dark, and the inverter clips at its rating), cited in `PV_CHAIN_PROVENANCE` |

Two qualifications on that table:

- The view-factor oracle is a **unit-test oracle only**. Decision Record 2.1 in `00-DECISIONS.md` is
  explicit that `vf_ground_sky_2d` is valid solely for the degenerate infinite-row case, and that
  the production ground-shading path is an explicit per-panel polygon projection. Pvlib doesn't ship
  a finite-array model, so there's no pvlib equivalent to diff the production path against. The
  polygon projection is checked against PVsyst and SketchUp by Zainali et al. 2023 (R² 0.99 to 1.00,
  0.3% daily error on a clear-sky day), which is literature backing for the method. The production
  path has no oracle test of its own. The PV chain does read pvlib's infinite-row model, for both
  faces of a row, and the table's row for it holds the port to pvlib's own output. pvlib's
  `shaded_fraction1d` answers neither a sun under the plane a sloped axis's rows lie in nor a lit
  back face, so those cases are pinned to rays cast between two posed rows (`1e-4`), which is this
  project's own check. The share of the horizon band a face on a sloped axis sees is pinned the same
  way, to rays along the horizon (`1e-4`). A dual-axis array's panel grid has no pvlib counterpart:
  it's held to rays cast at the app's own panel geometry, and its ground to pvlib's closed forms
  where the panels stand square to their rows. The light the glass mirrors has none either. What it
  brings the next row, the neighbors of a panel on a grid and the ground between rows is held to
  rays traced one by one (`sheds.rs` and `grid.rs` in `crates/agv-sim/src/pv/`), and what it brings
  a bed to the spot where a flat mirror sends a low sun (`src/sim/shading.test.ts`).
- The plane-of-array transposition (Perez 1990, `crates/agv-sim/src/transposition.rs`) is checked
  by `crates/agv-sim/tests/pvlib_transposition.rs`, which diffs fourteen skies against
  `pvlib.irradiance.perez` and agrees to better than a tenth of a watt on sky diffuse figures that
  run to 360 W/m2. The cases are chosen so every one of the eight coefficient rows is exercised,
  and `bins_are_all_covered` fails if a later edit thins them out.

**A year of light between rows, against another model.** The National Laboratory of the Rockies,
formerly NREL, publishes hourly light at ten points between panel rows across the United States,
worked out with its System Advisor Model
([U.S. Agrivoltaics Irradiance Database](https://doi.org/10.25984/3363762), CC BY 4.0). No
measurement stands behind it, so it's a second opinion, and no test in the suite reruns the
comparison. The table gives the app's light over the year against the database's, on the database's
own weather and sun, at Amherst MA, Phoenix AZ and Bridgeton NJ.

| Layout | Average across the row spacing | Single points |
|---|---|---|
| Single-axis tracker, axis 1.5 m up, rows 5 m apart | -0.6 to +0.3% | -1.3 to +2.7% |
| Fixed tilt, low edge 2.4 m up, rows 3.8 to 5.3 m apart | 0.0 to +0.4% | -2.2 to +6.0% |
| Vertical, facing east, rows 8.7 m apart | +0.4 to +1.1% | -0.9 to +4.5% |

The differences come from what each model takes in. The app spreads the glow around the sun over the
sky, where the database's model keeps it at the sun, so the darkest strip under fixed rows reads 3
to 6 percent brighter here. Under clear skies the app's sky is also brighter toward the horizon,
which the rows hide, and that takes 0.5 to 0.9 points of open light off the average. The app counts
the light the panels' glass mirrors, 3.3 to 3.5 points beside a vertical row. The database's panels
let 1.3 percent of the direct sun through, worth 0.2 to 0.5 points, and the app's let none through.
That model also looks at the sky through three gaps between the rows and takes one sun an hour, and
the app counts light bounced between the ground and the panels, each worth 0.3 points or less on the
average.

With all of these set aside, the app's shadow casting stays within 0.2 points of the closed formulas
for rows that never end, at every point over the year. In a single month it's up to 3 points off at
a shadow's edge, where the light check's 2-degree grouping of the sun shows. The database pairs
weather that stands for half past each hour with the sun on the hour, and the table gives the app
that same sun. With both at the weather's own moment the row averages differ by -0.5 to +1.2
percent.

**The two air-mass conventions in the chain are not interchangeable.** Perez 1990 is fitted against
the sea-level air mass, DISC and DIRINT want the pressure-corrected one. Kasten-Young is the formula
behind both, so one air-mass field feeding the whole chain looks harmless. Measured against pvlib
over a clear-sky year, this is the error in annual plane-of-array global irradiance when the
transposition gets the pressure-corrected series, on a fixed 30-degree south array and on a vertical
east-west one:

  | Site | Elevation | Fixed 30 south | Vertical east |
  |---|---|---|---|
  | New Brunswick NJ | 26 m | +0.003% | +0.013% |
  | Tucson AZ | 728 m | +0.047% | +0.215% |
  | Boulder CO | 1,830 m | +0.297% | +1.012% |
  | Leadville CO | 3,094 m | +0.507% | +1.771% |

At the elevation where this tool is most likely to be used, the error is negligible, and at a
mountain site with vertical panels it reaches 1.8%. That's smaller than the model's own uncertainty,
but no reader of the output could find its cause. So the chain recomputes the sea-level air mass
from the zenith, the field on `TranspositionInput` is named for the convention it wants, and
`src/sim/pv/chain.test.ts` pins that the pressure-corrected series can't reach the transposition.

These checks cover the physics only. A perfectly placed shadow says nothing about whether the plant
under it fruits, and the rest of this file is about crop response.

## 2. Checked against published trials

`src/recommend/shade-validation.test.ts` is the external check on `src/recommend/`. It drives the
same functions `season.ts` calls in production (`laubCurve`, `laubCentralRelativeYield`,
`laubRelativeYield`) at a real trial's shade level, for the crop the trial grew, and compares the
prediction against what the trial measured. `yield.test.ts`, in the same directory, guards narrower
properties, such as that no two caveat codes collide.

**The Laub et al. 2022 anchor data itself** (`laub2022-shade-meta`, the meta-analysis this app's
whole shade-response model is built on) is checked against the open-access PDF. Seven of the nine
crop groups' figures at 40% relative shade ratio (RSR), three groups' benefit-optimum RSR, and the
full ANOVA table (every degrees-of-freedom, F and p value) match the paper's own printed numbers to
within one percentage point, and most match exactly. The other two groups (tubers and root crops, C3
cereals) appear only in the paper's supplementary Table S2. The app's curves reproduce all 162
points of that table to within 0.07 percentage points (Decision Record 6).

| Trial | Crop(s) | Site, water status | Shade level | Trial finding | This app predicts | Agreement |
|---|---|---|---|---|---|---|
| Marrou et al. 2013a (`marrou2013-lettuce-rue`) | Lettuce | Montpellier FR, irrigated, **not** water-limited by design | RSR 30% and 50% | 81% of control in 2010 and 99% in 2011 at RSR 30%, 58% in 2010 and 79% in 2011 at RSR 50%. The paper's headline is the inequality: relative yield >= relative available radiation at both levels | 94% at 30% RSR (band 72.5 to 100), 76% at 50% RSR (band 49.8 to 100) | **In sample.** All four measured yields fall inside the published band, and the trial is one of the four studies Laub's leafy-vegetables curve is fitted on (Table S1, listed as "Marrou et al., 2013b" with this paper's DOI), so it checks the curve against one of its own inputs |
| Barron-Gafford et al. 2019 (`barron-gafford2019-arizona`) | Chiltepin pepper, jalapeno, cherry tomato | Biosphere 2, Tucson AZ, irrigated desert, water-limited | Not stated numerically in the paper (Fig. 2A shows PAR roughly halved, graphically only) | Chiltepin 3x control, cherry tomato 2x control (both P<0.01), jalapeno statistically unchanged | At most 108% central, 161% at the top of its own 95% band, at any RSR the app defines, water-limited gate open | **Agrees on direction** (shade can help), **disagrees on magnitude by roughly 2 to 3x**. Laub's meta-analysis pools mostly non-desert sites, so it can't see the size of relief a semi-arid, high-VPD, irrigated site gets. That site is this trial's least generalizable feature |
| Weselek et al. 2021 (`weselek2021-potato`) | Potato | Heggelbach DE, ~30% RSR, 2018 drought year read as water-limited | RSR ~30% | 23.6 against 28.8 t/ha in 2017, **-18.2%, p = 0.005**, so 81.8% of the reference. 25.5 against 23.0 t/ha in the 2018 drought year, **+11%, p = 0.034** | 72% central regardless of the water-limitation flag, 103% at the top of the water-limited 95% band | **Agrees in the normal year**: 81.8% sits inside the published band at 30% RSR (50.7 to 100), 9 points above the central estimate. The drought year is the disagreement, and section 3 below says why |
| Weselek et al. 2021 (`weselek2021-potato`) | Winter wheat (catalog stand-in: spring wheat, same species) | Heggelbach DE, ~30% RSR, 2018 drought year read as water-limited | RSR ~30% | 4.6 against 5.7 t/ha in 2017, **-18.7%, p = 0.03**, so 81.3% of the reference. 4.7 against 4.6 t/ha in the 2018 drought year, **+2.7%, not significant, p = 0.78** | 73% central regardless of the water-limitation flag, 88% at the top of the water-limited 95% band | **Agrees in the normal year**: 81.3% is inside Laub's c3-cereals interval at 30% RSR (61.5 to 87.6). The drought-year gain the app can't reach is one the trial didn't establish either |

**Looked for, and couldn't use.** Marrou et al. 2013b (`marrou2013-microclimate`), the companion
cucumber trial, reports growth-rate differences confined to the juvenile phase and no final per-area
yield ratio, so it can't be reduced to the yield-ratio comparison this file makes for the other
trials. Amaducci et al. 2018 (`amaducci2018-corn`), the rainfed-corn paper Decision Record 6
itself cites, is a simulation: a coupled radiation and shading model driving the GECROS crop model
over a 40-year climate record, with no field trial of its own. It reports that shaded corn yield
was "higher and more stable" under drought stress, without a comparison yield ratio a test could
pin. Laub's inclusion criteria exclude modeling work, so the paper sits outside the meta-analysis
as well as outside this table. It appears below as a qualitative check.

**Mata et al. 2026 (`mata2026-rutgers-solanaceous`)** reports the first season of the Rutgers
trial at Bridgeton NJ: eggplant, bell pepper and fresh-market tomato in drip-irrigated beds 2.1 to
8.3 m from a north-south single-axis tracker row, pivot 2.44 m, rows 10.36 m apart, under single or
double portrait modules. Every crop yielded less under the trackers than in the open plot, less
under double modules than under single, and least in the beds beside a row. The fruity-vegetables
curve these crops read keeps its central estimate above 100% up to about 44% RSR, so wherever the
single-module rows cast less shade than that, the trial measured a loss where the curve's center
predicts a gain. The catalog's tomato and pepper rows carry that as their caveat, and
`docs/00-DECISIONS.md` says why in its fruity-vegetables section. The paper prints its yields only
as fitted curves in a figure marked preliminary, measured no light and ran one block, so no shade level
can be paired with a yield ratio and the trial has no row in the table above. Decision Records 32
and 33 give the light this app computes for the trial's beds, at the ground and 1 m up. The authors
offer the data on request.

**Light under panels, against sensors.** Ben Naim et al. 2025 (`bennaim2025-tomato-shade`) grew
seven rows of tomato between two rows of single-axis trackers at Bar-Ilan University, Israel, with
light sensors in every row 0.8 m above the ground. The table gives the light each row lost against
the open field over the 2023 season. The app's figures come from its own light check on Open-Meteo's
historical weather for those months.

| Row | T1 | T2 | T3 | T4 | T5 | T6 | T7 |
|---|---|---|---|---|---|---|---|
| Measured, percent | 93 | 21 | 11 | 2 | 10 | 25 | 91 |
| This app at 0.8 m | 93 | 27 | 12 | 8 | 11 | 26 | 93 |
| This app at the ground | 61 | 34 | 20 | 16 | 20 | 34 | 60 |

At the sensors' height the app is 3 points off on average (root mean square), and at the ground it's
19 off. It reads as dark as the sensors or darker in every row. The paper gives the panels' height
and doesn't give the trackers' stop or, consistently, the row spacing. This run takes a 50 degree
stop, panel rows 8.05 m apart and tomato rows 1.15 m apart, from 20 rows across the 23 m plot. The
two outer rows stand 0.58 m from a tracker's axis, inside the panels' low edge at the stop, so their
match rests on that layout: with the panel rows 8.77 m apart, the paper's own ground cover, they
stand 0.94 m out, past that edge, and the app misses them by 31 and 33 points, while the five inner
rows stay 4 points off. Stops of 45 and 60 degrees, and panel and tomato rows both 9 percent wider,
put the miss between 3 and 5 points. The arrays along the plot's fences and the field's white
plastic mulch are left out.

**What a sensor reads that this model leaves out.** Several things brighten a sensor that stands
clear of the leaves: light that passes between the cells of glass-backed modules and through the
racking's gaps, light scattered off white module backs, and the sky's light, which carries more
photons per joule than the one conversion the app uses for sun and sky alike. Each is worth about a
point of open light on a tracker trial's beds, and together they put such a sensor about 2 to 4
points above the app's figure. In the table above the app is never brighter than the sensors. Leaves
over a sensor, the crop's own or a taller neighbor's, dim it by far more.

## 3. What the water-limitation gate can and can't do

Decision Record 6 gates the shade-benefit pathway on water limitation. It cites Barron-Gafford's
Arizona gains as the reason the gate exists, and the Amaducci-vs-Laub tension over corn as part of
the motivation. `laubRelativeYield` implements the gate as a single ceiling: at a non-water-limited
site the predicted band is clipped so it can never exceed 100%, and at a water-limited site the clip
lifts and the raw Laub curve passes through unchanged.

That's the whole mechanism, and it has one consequence: **the clip can only matter for a crop group
whose raw curve rises above 100% somewhere in its own range.** Checked directly against the shipped
data across every RSR the app defines (5% to 90%):

- **Berries, fruits, fruity vegetables, forages and leafy vegetables** rise above 100% in the
  published central estimate at low RSR: berries and fruits through 55%, fruity vegetables through
  40%, forages through 25% and leafy vegetables through 15%, peaking at 116.1%, 115.5%, 108.3%,
  103.7% and 101.3%. For these five groups the gate does what Decision Record 6 describes: a
  water-limited site can show a modeled benefit, and a non-water-limited site is held at parity.
  Leafy vegetables is the one to watch, because it holds 78 of the 264 catalog rows and its
  upper 95% bound exceeds 100% from 5% to 65% RSR, so the gate moves its band across most of the
  usable range.
- **Corn and grain legumes** never rise above 100% at any RSR, central estimate or 95% upper bound.
  For these two groups, water limitation changes nothing: `shade-validation.test.ts` asserts the two
  bands are bit-for-bit identical at every RSR level. So the gate moves this app no closer to
  Amaducci's rainfed-corn finding, because the curve never reaches the ceiling the gate lifts.
- **Tubers/root crops and C3 cereals** sit in between: the central estimate never exceeds 100%, but
  the *upper* 95% bound briefly does. So the gate doesn't move potato and wheat's central
  predictions either, which is the Weselek drought-year gap in the table above. For tubers the upper
  bound exceeds 100% from 5% to 35% RSR and reaches 106.1%. For C3 cereals it does so at one level,
  100.3% at 5% RSR. That's why the water-limited potato band's top edge (103%) lands closer to
  Weselek's +11% than the corn case gets to Amaducci's finding, though it still falls short.

The arithmetic behind the cap is applied correctly and consistently. The gap is between what the
decision record's prose implies the gate can do and what it can produce. The prose implies the gate
can move this app toward Amaducci's corn finding, and by extension toward Weselek's drought-year
potato and wheat. A ceiling-only gate on Laub's *pooled, mostly non-water-limited* curves can't
produce a benefit for crop groups whose pooled curve never predicted one. Closing that gap would
mean sourcing a response curve specific to water-limited sites for corn, grain legumes, tubers and
C3 cereals (a search found none, since Laub's meta-analysis doesn't stratify by water status), or
moving the gate from a ceiling to a shift. Both are modeling decisions. This file states them and
leaves them open.

## 4. Internally consistent only: no external oracle exists

These rest on this project's own decisions, checked against each other and against internal
regression tests, and nowhere else:

- **The crop ranking and scoring weights** in `src/recommend/stages/rank.ts` and the design-search
  scoring in `src/recommend/design.ts` (`DEFAULT_WEIGHTS`, the min-max normalized score terms).
  Nothing in the literature ranks agrivoltaic garden layouts, so these are this app's own trade-off
  choices. The tests cover internal properties only: determinism, and the order holding when the
  bake (the light simulation) gets finer.
- **The polyculture and companion-planting rules**, graded A through E in `docs/00-DECISIONS.md`
  section 11. Grades A and B carry a real citation and a measured effect size. C is a single study
  or lab-only result, rendered as "experimental". D and E are folklore, rendered only in a labeled
  panel and never scored. The grading itself, and which claim gets which grade, is this app's own
  reading of the cited papers, and no outside body has checked the classification.
- **Pest pressure and suppression** in `src/simulation/pests.ts`. Decision Record 14.2 says "the
  share of a harvest lost at full pressure is the mode's one unsourced number". That number goes
  through `unsourcedClaim`, so the provenance ledger shows it as unsourced. The spatial dilution
  mechanism has a named source (`undersown-cover-host-finding`), and the magnitude has none.
- **The drought penalty inside a season** (`soilWaterStage`, `droughtPenalty`) is this app's own
  FAO-56 water-balance implementation, a real, cited method. The specific yield penalty it imposes
  for a given depletion has never been checked against a field trial's drought-year yield loss the
  way section 2 checks the shade curve.
- **The seeded random draw** a season takes inside a crop's Laub band (`drawInBand` in
  `src/simulation/season.ts`) is a modeling choice (uniform in log space, because the confidence
  interval is symmetric in log space) with no external check possible: a trial reports a mean and
  an interval across replicate plots, and comparing a draw would need the single-season realization
  a trial never publishes.
- **The DLI gate** that decides whether a crop can grow in a bed is a different mechanism from the
  shade-yield curve this file checks, and it rests on thinner evidence. 259 of the 264 per-crop DLI
  rows are Tier C. 253 of them cite nothing for light: the figure is the crop's garden sun label,
  converted into a band by the app's own arithmetic, and the row says so. The other six cite the
  documents their numbers come from: tomato, both peppers, cucumber and spinach cite the Virginia
  Cooperative Extension (VCE), Purdue and Runkle greenhouse guidance, and raspberry cites the Widmer
  et al. 2026 agrivoltaic trial. The three Tier A rows (leaf and head lettuce, basil) are read from
  per-crop trials that don't locate the DLI below which the crop fails, and the rows say so
  (Decision Record 23). Two more rows are Tier B: potato, citing an agrivoltaic potato trial, and
  strawberry, citing a four-year, 21-site agrivoltaic trial that states its figure in the app's own
  unit. The gate also has a floor and almost no ceiling, so a shade-loving crop scores as well on
  light in a full-sun desert bed as a sun crop does. Western wild ginger is refused from 36.4
  mol/m2/d, a survival figure from a field study. For lettuce, Cornell's controlled-environment
  agriculture (CEA) handbook puts the tipburn ceiling at 12 to 17 mol/m2/d, depending on cultivar
  and airflow. The model carries 17 as `dliMaxBeforeDisorderMolM2Day`: a whole month above it is
  flagged on a crop that still passes, and the light score doesn't read it. The shade test doesn't
  touch the DLI gate. A crop that clears it can still have its realized yield checked here, and
  whether it clears the gate is a separate, thinner claim.

## 5. Unvalidated: measured in no garden

No number in this app has been compared against an actual garden's harvest. Every trial in section 2
is a research field plot: fenced, instrumented, replicated, run by agronomists. None is a home
garden, and none matches the scale, management style or climate range this app targets.

## The one-line answer

Solar position, irradiance decomposition and the plane-of-array energy chain are checked against
named physics oracles (pvlib, NREL, PVWatts v5) in the test suite. The shade-to-yield curve is
checked against three published field trials. It agrees with the lettuce trial that helped fit the
curve, and agrees on direction and falls short on magnitude with the Arizona trial. It agrees with
the German trial in its ordinary year, and can't reach the drought-year gain that trial measured for
potato and didn't establish for wheat. The crop ranking, the polyculture rules, the pest and drought
terms and the DLI gate that decides whether a crop can grow in a bed rest on this app's own reading
of the literature, with nothing outside it to check them against. The light under the panels is
checked against the sensors of one published trial. Nothing in the app has been compared against a
real garden's harvest.
