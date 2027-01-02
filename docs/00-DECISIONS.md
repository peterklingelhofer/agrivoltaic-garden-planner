# Decision record

The modeling decisions behind the app, and what each one rests on. Where another document in `docs/`
disagrees with this file, this file wins. Every source named here has an entry in the citation corpus,
`docs/CITATIONS.md`, with its machine-readable record in `docs/CITATIONS.csl.json`.

## 1. Scope

| Axis | Decision |
|---|---|
| Architecture | Static frontend plus a thin Cloudflare Worker for proxying and caching |
| Geography | Global |
| Light simulation | Full annual DLI map |
| Design scale | One garden: beds, a few dozen panels, a single site |
| Surfaces | 3D canvas, plant recommender, the layout search of record 10c |
| Catalog | A crop that's invasive or weedy in part of the US stays in unless the federal noxious weed list (7 CFR 360.200) names it, and its row comment gives each listing, its source and whether that list has regulatory force |

## 2. Physics and model choices

### 2.1 Ground shading: per-panel polygon projection

Explicit per-panel polygon projection along the solar vector is the production ground model, because
edge rows dominate at garden scale and a finite array needs the explicit projection: Zainali et al.
2023 (Applied Energy 339:120981) validate it at R^2 0.99-1.00 against PVsyst, 0.3% daily error. For
the ground, `pvlib.bifacial.infinite_sheds.vf_ground_sky_2d` is a unit-test oracle for the
degenerate infinite-row case, and no light a crop reads passes through it.

The PV chain is a separate surface and does ship an infinite-row formulation on the user path:
pvlib's infinite sheds model, ported in `crates/agv-sim/src/pv/sheds.rs`. Each face of a row, the
back standing at 180 degrees less the tilt, takes the beam and Perez's circumsolar light on the
share of it the row ahead leaves in the sun, Perez's evenly spread sky through its view of the sky
past that row, and the ground's reflected light through its view of the ground. The ground takes the
beam on its unshaded share and the sky through its own view of it. The back counts at the module's
bifaciality. In level rows that never end every point of a face stands between the facing row's
lower and upper edges, so that row hides Perez's horizon band, which pvlib's model leaves out too.
With no glass over the cells and the Hay-Davies sky in place of Perez, the Rust lands on pvlib's own
answer to 1e-9 on both faces (`tests/pvlib_infinite_sheds.rs`).

Of n rows, n - 1 have a row in front of each face, and the outer row's face looks out over open
ground, so a face's light is (n - 1)/n of a face's between rows and 1/n of an outer face's, which
sees the open sky and horizon and is shaded by nothing. Every face sees ground lit and shaded as it
is between the rows, since most of what a face sees of the ground lies close under its row. A lone
row loses nothing to neighbors. The horizon band stays hidden at any spacing between level rows.

Every module has the same glass over both faces: an index of refraction of 1.526 under an
anti-reflective coat of 1.3, PVWatts v5's premium module (Dobos 2014, sections 8 to 10). Glass lets
through less of the light that arrives at a slant. The chain takes that loss against light that
arrives square on, because a module's rating already holds the square-on loss. PVWatts applies it to
the sun's direct light, and the chain also applies it to the sky, the horizon band and the ground's
light, each averaged over the angles at which the face sees it. The cells' temperature keeps all the
light that arrives, and power falls by 0.35 percent for each degree a cell runs above 25 C, which is
the premium module's figure too. On New Brunswick's typical year the glass takes 2.5 percent of the
default array's electricity, 1.5 and 1.8 percent on RAREC's geometry at 2.09 and 4.19 m of
collector, 4.4 percent on ten vertical rows 20 ft apart, and 8.4 percent on RAREC's 2.09 m rows held
edge-on to the sun all day.

The glass mirrors what it doesn't let through, and the chain follows that light for one bounce. A
row sends part of its sunlight and skylight onto the row ahead and part down onto the ground between
the rows. On those arrays the first adds 0.03 to 0.14 percent to the year's electricity and the
second 0.02 to 0.2 percent. A dual-axis array's panels mirror light onto each other in the same way,
and what they send down onto the ground, about 0.04 percent of its year, is left out.

A dual-axis array's columns turn out of their rows, so its panels are counted where they stand on
the grid the rows and columns make (`crates/agv-sim/src/pv/grid.rs`). Every panel takes the same
pose each hour, so each neighbor is the panel's own rectangle moved by a step of that grid. The
beam's shade on a face is the union of the rectangles its neighbors cast on its plane, and the diode
factor counts the blocks the union touches, so a thin strip of shade down a module's side costs its
whole outer column of blocks. The sky, the horizon band and the ground a face sees past its
neighbors are read from slices of its view through its normal, kept on a table of poses 10 degrees
apart. The ground under the panels is lit and sees the sky as under a grid of them that never ends.
An array of up to 128 panels counts every panel. A larger one counts a sample: in each direction the
panels 0, 1, 3, 9 and 27 in from either end and the one in the middle, each against its neighbors
out to 60 m. A panel between two of them takes a mean of theirs. On arrays of 129 to 1,000 panels
that reads a year within 0.1 percent of counting every panel, and within 0.2 percent where the rows
stand 3 to 4 m apart.

The columns stand a module's width apart, so they shade each other whenever the sun is off square to
the rows. On New Brunswick's typical year the default array as dual axis, 3 rows of 12 columns,
loses 51 percent of its light to its own panels, 30 percent by shaded area alone, and makes 989 kWh
per kWp where the same array at its fixed tilt makes 1,462.

On a sloped axis the rows stand a pitch apart and level with each other across their axes, so what
they do to each other is read in the plane across the axis, at the row's turn about its axis and the
sun's angle in that plane: the row ahead's shade, the ground's lit share and what the rows hide of
each view. What a face sees with no neighbors is read at its true tilt. A backtracking row then
stands clear of the row ahead's shadow at any axis tilt. With the sun under the plane the axes lie
in, which only a sloped axis meets, no row stands between the sun and the ground under the rows. The
rows also climb along their length, so part of Perez's horizon band passes over and under the row
ahead. The share of the band a face sees is Hottel's crossed strings between the face and that row,
in the plane across the axis with its distances across the rows shrunk by the sine of the axis tilt:
all of the band with no turn, and 61 percent of it at a turn of 55 degrees on the default rows at an
axis tilt of 20 degrees. On those rows turned north to south with the axis down to the south, New
Brunswick's typical year puts backtracking 0.2 percent above plain tracking.

A shaded front loses more than its shaded share, because a bypass diode switches off the whole block
of cells it protects. The front's beam and circumsolar light are cut by Martinez-Moreno et al.
2010's factor as `pvlib.shading.direct_martinez` has it, `(1 - f)(1 - shaded blocks / (blocks +
1))`, f being the shaded share. Every module is taken as half-cut with three diodes, laid out as
pvlib's notes lay one out: 3 blocks across and 2 up a module in portrait, 2 across and 3 up one in
landscape. The blocks are counted on one column of the module stack, where a long string would lose
slightly more. The back takes its shaded share alone. On three rows of RAREC's geometry at 2.09 and
4.19 m of collector, and on rows 6.1 m apart at 2.03 m, New Brunswick's typical year puts
backtracking 0.5 to 1.1 percent above plain tracking.

Against the chain it replaced, whose back face caught only ground-reflected light and whose row
ahead took only the beam, by its shaded share, and with no glass in either, the same year gives ten
vertical rows facing east and west, 20 ft apart, 40 percent more electricity and the shipped default
array 1.2 percent less. The replaced chain put backtracking 0.3 to 1.1 percent below plain tracking
on those tracker rows. The default array as dual axis reads 33 percent less, since the replaced
chain faced it one way all day and counted no shade between its columns. The default array's rows
turned north to south on an axis 20 degrees down to the south read 8.7 percent more, since the
replaced chain posed a sloped axis as a level one.

A fixed row stands on its lower edge, which sits at the clearance height. A tracking row turns about
its torque tube, so in every tracking mode the clearance height is the axis. A single-axis tracker's
module plane stands above that axis: 0.1 m for one module up the slope and 0.2 m for two or more,
worked out from the dimensions on the side views in Arctech's SkyLine II and SkySmart II datasheets
(102 and 195 mm), unless the array stores its own figure. At a rotation theta the plane's middle
stands `d cos theta` above the axis, d being that height, the lower edge dips `(W/2) sin theta`
below the middle and the upper edge rises as far above it, W being the collector width. A tilted
single axis slopes along its row, posed as pvlib's `calc_surface_orientation` poses it: the axis
descends toward its azimuth, its low end stands at the clearance height, and the row's length on the
ground is its length times the cosine of the axis tilt. A dual-axis array faces the sun, each column
of modules turning about its own center at the clearance height, out to its stop and down to its
lowest elevation, below which it rests level. The Massachusetts tracker floor is measured at the
horizontal position, which this checks at the axis, 0.1 to 0.2 m under the modules' lowest edge. The
editor, the saved-design loader and the agent keep a tracker's axis at least as high as its lower
edge dips at the stop and its pitch at least the collector width, since its rows pass through flat.

### 2.2 Ray tracing: a validation reference only

`bifacial_radiance` takes 12.7 to 88 h against 2 to 4 min for view factors, with no gain in
annual-aggregate accuracy (Grommes et al. 2023, EPJ PV 14:11). Radiance and Ladybug are validation
references and stay out of the runtime.

### 2.3 One sky model for the PV plane and the ground

Perez et al. 1990 (`allsitescomposite1990`) transposes irradiance to the plane of array, chosen
because it's the sky model behind Radiance `gendaymtx`. PV yield and the ground DLI map read one sky
radiance distribution.

### 2.4 Solar position: NREL SPA, with SunCalc for UI chrome

SPA (Reda & Andreas 2008, NREL/TP-560-34302) is ported from `pvlib/spa.py` (BSD-3) and validated to
under 0.001 deg. Accuracy is the justification: a 0.05 deg declination error moves a 4 m structure's
shadow tip about 0.4 m at 5 deg elevation, three cells on a 12 cm raster. One SPA evaluation costs about
6 us, so a year of 8760 takes about 51 ms, baked once into a Float32Array.

SunCalc covers sunrise, sunset, twilight and moon chrome only, exposing no air mass, radius vector or
refraction control. Geometric elevation (shadow casting) and refracted elevation (horizon UI) stay
separate values, and azimuth uses the `atan2` form, which keeps afternoon shadows on the correct side.

### 2.5 Decomposition as an optional adapter

Open-Meteo, PVGIS, NSRDB and CAMS all ship GHI, DNI and DHI (global horizontal, direct normal and
diffuse horizontal irradiance). A year that carries none of the beam is split by DIRINT (Perez et
al. 1992) at an hourly step and by Engerer2 with Bright & Engerer 2019 coefficients below it. Erbs
et al. 1982 stays in the engine for a caller that names it, and `selectDecompositionModel` never
picks it. A year that carries all three components keeps them and is closed (2.5a): the diffuse is
rewritten where GHI = DNI cos z + DHI misses by 5 W/m2 or more, and PVGIS's beam is rewritten in
3,551 hours of the Amherst answer.

### 2.5a An hourly row is read at the moment it stands for

An hourly row's irradiance stands for one moment, and the engine reads the sun there. A series
carries the figure as `irradianceOffsetMs`, the milliseconds from the start of the row's UTC hour to
that moment, set in `pack` (`src/data/tmy.ts`) where the series is built. `irradianceInstants`
(`src/sim/solar.ts`) turns a series into the instants its sun is read at, and everything that pairs
a row's irradiance with a sun position takes them from it: the decomposition and its closure of GHI
= DNI cos z + DHI, the Perez sky of each hour (one evaluation an hour, on the sun at that moment),
the peak-hour search, the PV report, the layout search and the coarse tile driver
(`createCoarseLight` in `src/sim/testkit.ts`, `CoarseLight` in `crates/agv-sim`, which the game
reads). The coarse driver keeps each hour's month and day on the hour's own start. The Rust side
adds the same offset through `irradiance_instants` in `crates/agv-sim`, which `WeatherYear` in
`crates/agv-agro` and `CoarseLight` both call, and a year that lacks the field fails to read, so
every year carries the moment its source documents.

The beam's sub-steps are the centers of equal parts of the hour, around that same moment. With four
sub-steps and a moment at :30 they read :07.5, :22.5, :37.5 and :52.5. With one sub-step they read
the moment, and their mean is the moment in every case. Sub-steps that started at the top of the hour
put their mean 7.5 minutes before the hour's middle, and the hourly sun sat half an hour before it.

NSRDB stamps its hourly rows at :30. On a 2022 NSRDB typical-year file for New Brunswick, NJ,
converted to UTC, the file's own GHI = DNI cos z + DHI holds to 5 W/m2 in all 4,369 sunlit hours at
the :30 sun and fails in 2,699 of 4,400 at the start of the hour, where the engine read it. The
closure moved that miss into the diffuse, so June diffuse came out 2,805.5 Wh/m2 a day against the
file's 2,769.0. At the :30 sun it comes out 2,769.0 and no hour misses.

Each source's figure, where its rows sit and where the figure comes from. The numbers in the last
column are the sources listed under the table.

| Source | Row layout | The values stand for | Offset | Sources and flags |
|---|---|---|---|---|
| `nsrdb-psm3` | file order on UTC hours 0 to 8,759, stamps ignored. The request asks for UTC | the middle of the hour, stamped :30 | +30 min | 1, 2, 3. NSRDB's own data pages that could be read don't define the hourly stamp, so the figure rests on NREL's SAM team and on the file: its Minute column holds 30 and its components close at the :30 sun. Flagged |
| `user-upload` | as NSRDB | as NSRDB | +30 min, -30 min where the irradiance column is Open-Meteo's `shortwave_radiation`, 0 where it is its `shortwave_radiation_instant` | The upload goes through the NSRDB parser, and the parser's header reading picks the figures. Open-Meteo's column is a mean over the hour before its stamp (7, 8, 9), so it takes Open-Meteo's offset and its late-row flag. Its `_instant` twin is a sample at the stamp, so the row's moment is the stamp. PVGIS's `G(h)` column takes PVGIS's beam closure, below. Any other layout stamped at the top of the hour reads half an hour late. Flagged |
| `nasa-power` | key `YYYYMMDDHH`, UTC, on that hour | the mean over the hour from the key to the next | +30 min | 4, 5. POWER's own pages don't say what hour 00 marks, so the figure rests on the CERES hour box under its solar fluxes. Flagged. On 21 June 2023 at 51.5 N, 0 E its key HH follows Open-Meteo's stamp HH+1 hour for hour (46, 155, 285 and 442 W/m2 against 34, 153, 276 and 391 for the first four), and its components close best 30 minutes into the hour (mean miss 8.6 W/m2, against 25.5 at the key's start) |
| `pvgis-sarah3` | file order on UTC hours, stamps ignored | irradiance of HH:30 for ERA5 or HH:MM for SARAH, stamped HH:00 | the answer's `irradiance_time_offset` (0.5 h for ERA5), +30 min where it has none | 6. The header gained the offset in December 2024, so an older answer has none. Flagged: its `Gb(n)` closes GHI at the HH:00 sun, so its closure rewrites the beam, below |
| `open-meteo` | stamp T on UTC hour T | the mean over the hour before T | -30 min | 7, 8, 9. Flagged: the row is laid an hour late, below |

1. [NREL SAM forum, "CSP models and NSRDB data time convention"](https://sam.nlr.gov/forum/forum-general/4391-csp-models-and-nsrdb-data-time-convention.html): "The hourly irradiance data in the NSRDB represents the solar irradiance in W/m2 available at the midpoint of the hour."
2. [NREL SAM forum, "Time conventions in SAM"](https://sam.nlr.gov/forum/forum-general/4015-time-conventions-in-sam.html): the weather file's minute column is 30 for NSRDB hourly data.
3. [SAM help, "Time and Sun Position"](https://samrepo.nlr.gov/help/weather_time_convention.html): "For hourly data with no Minute column, the sun position is for the midpoint of the hour", and SAM's concentrating solar power models take each DNI value as the average over the time step and its sun angles at the midpoint.
4. [NASA POWER hourly API](https://power.larc.nasa.gov/docs/services/api/temporal/hourly/): "Provides parameters by hour with average values", with `time-standard=UTC`.
5. [CERES SYN1deg Ed4A data quality summary](https://ceres.larc.nasa.gov/documents/DQ_summaries/CERES_SYN1deg_Ed4A_DQS.pdf): the hour index is in GMT and "0 to 1 GMT is defined as the first hourbox", and for shortwave fluxes the midpoint of an hour box is where "the integrated cosine of the solar zenith angle" falls.
6. [PVGIS TMY generator](https://joint-research-centre.ec.europa.eu/photovoltaic-geographical-information-system-pvgis/using-pvgis-5/pvgis-5-tools/pvgis-typical-meteorological-year-tmy-generator_en): the timestamp is HH:00 and the values correspond to the PVGIS-SARAH (HH:MM) or ERA5 (HH:30) timestamps, "For ERA5 it is fixed at 0.500 h (30 minutes)", and the offset "should be applied if calculating the corresponding sun height".
7. [Open-Meteo historical weather API](https://open-meteo.com/en/docs/historical-weather-api): "Shortwave solar radiation as average of the preceding hour", and the same for the direct normal and diffuse variables.
8. [Open-Meteo, "Improved solar radiation forecast"](https://openmeteo.substack.com/p/improved-solar-radiation-forecast): "The value at 6:00 UTC is therefore the average radiation between 5:00 and 6:00."
9. [ECMWF, ERA5 data documentation](https://confluence.ecmwf.int/display/CKB/ERA5%3A+data+documentation): for the reanalysis, "accumulations are over the hour ... ending at the validity date/time".

These are web pages and forum replies, so they sit here as links and have no entry in the citation
corpus.

**Open-Meteo's rows are laid an hour late.** `normalizeWeather` lays row i on UTC hour i, so the row
stamped T sits on the hour from T to T+1 and its values are the mean over the hour from T-1 to T.
The offset puts the sun where the data is. The rows stay where they are, so a row's month, day and
local clock hour run an hour late until they move. Four measurements agree on the hour:

- The live archive answer for 51.5 N, 0 E on 21 June 2023 (sunrise 03:50 UTC, sunset 20:14 UTC) has
  `shortwave_radiation` 0.0 at 04:00 and 34.0 at 05:00, then 1.0 at 21:00 and 0.0 at 22:00. A stamp
  that opened its hour can't read 1.0 at 21:00, with the sun below the horizon from 20:14.
- GHI = DNI cos z + DHI misses in 86 to 137 of about 4,394 sunlit hours at the sun 30 minutes before
  the stamp, and in 2,767 to 3,135 at the stamp and at 30 minutes after it (Amherst years 2015, 2019
  and 2023, from `game/assets/places/amherst`).
- The correlation of a row's GHI with clear-sky GHI over a year peaks for the hour before the stamp.
  The row stands at -25.9 minutes, spread 1.1 minutes over ten Amherst years, where NSRDB stands at
  +28.7 and +31.9 minutes and PVGIS-ERA5 at +35 to +41.
- NASA POWER's key HH follows this series' stamp HH+1, as the table says.

**PVGIS's irradiance and its `Gb(n)` stand at different moments.** The irradiance stands at HH:30,
which the correlation measure confirms (+35 to +41 minutes). PVGIS computed `Gb(n)` at the HH:00
sun. On three saved PVGIS-ERA5 answers, for Amherst, Denver and Chicago, GHI = DNI cos z + DHI
misses in 79 to 229 of about 4,400 sunlit hours at HH:00 and in 2,347 to 3,609 at HH:30. Closed at
HH:30 into the diffuse, as every other source is, the saved Amherst answer loses 5.0% of its annual
diffuse (468.9 kWh/m2 against the file's 493.7) and gains 2.6% on its horizontal beam (954.6 against
the file's 930.8).

So the closure of a PVGIS series rewrites the beam. `ClosureComponent::Beam` in
`crates/agv-sim/src/decomposition.rs` keeps the file's GHI and DHI and derives DNI = (GHI - DHI) /
cos z at the sun of the moment the irradiance stands for. `pack` sets it for this source alone
(`TmySeries.closureComponent`), and `decompose` reads it, so the rule sits where the sun is known
and no other source's closure changes. An hour falls back to the closure every source uses, the miss
going into the diffuse, where the sun is lower than a zenith cosine of 0.065 (about 86 degrees, the
floor the clearness index keeps), where the diffuse is above the global, or where the quotient is
above the extraterrestrial normal irradiance. On the Amherst answer 4,128 of the 4,393 sunlit hours
derive a beam and 265 fall back, 42 of which rewrite the diffuse. The diffuse is rewritten in 42
hours where it was in 2,889. The annual diffuse is 493.6 kWh/m2, 0.03% under the file's, and the
annual horizontal beam is 930.2, 0.07% under the file's.

The closure holds the file's global and diffuse in every sunlit hour but two kinds: the 42 guarded
hours, where the diffuse is rewritten, and the hours where the sun is below the horizon at the
documented moment. The closure zeroes those hours, 220 in the Amherst answer (173 of them holding
more than 0.5 W/m2), which takes 0.05% from the annual global, 1,424.5 to 1,423.8 kWh/m2.

Measured on the engine before and after, in Wh/m2 a day, on the open sky of a plot with no arrays
(`runSimulation`, Reinhart MF:2, four sub-steps):

| Case | Hours the file misses GHI = DNI cos z + DHI | June diffuse | Annual open sky |
|---|---|---|---|
| NSRDB 2022, New Brunswick NJ | 2,699 of 4,400 to 0 of 4,369 | 2,805.5 to 2,769.0 (file 2,769.0) | 4,084.6 to 4,075.2 (file's GHI 4,084.5) |
| Open-Meteo, Amherst 2023 (`game/assets/places/amherst`) | 2,797 of 4,405 to 86 of 4,394 | 2,374.6 to 2,403.5 (file 2,406.6) | 3,846.6 to 3,887.4 (file's GHI 3,889.8) |
| Open-Meteo, Amherst typical year (the same place) | 2,968 of 4,402 to 148 of 4,393 | 2,239.3 to 2,252.3 (file 2,255.3) | 3,892.5 to 3,929.5 (file's GHI 3,932.4) |
| PVGIS-ERA5, Amherst, beam closure | 97 of 4,402 to 2,890 of 4,393 | 2,006.9 to 2,004.1 (file 2,006.9) | 3,956.7 to 3,892.3 (file's GHI 3,902.7) |

The PV report reads the series the light bake reads. `pvEnergyReport` (`src/sim/pv/report.ts`)
takes its irradiance from `resolveWeather` (`src/sim/decomposition.ts`), the call the bake and the
layout search make, and `pv_energy_report` in `crates/agv-agro` does the same through
`resolved_year`, so one rule decides which series the three read and which component the closure
rewrites. A year that carries no beam or diffuse is split by the model its timestep permits, where
the report read zeros before. The bake and the layout search read such a year the same way now,
where they closed all of it into the diffuse: on Amherst 2023 with its DNI and DHI removed the
horizontal beam is 56% of the annual global, where it was 0% (the file's own components give 64%).
Annual AC of one fixed array in kWh, as the planner printed it before the timing fix and after it,
on the PV chain of that time (2.1 gives what the chain's replacement moved): PVGIS-ERA5 Amherst
45,806.4 and 45,844.7 (+0.08%), NSRDB 2022 New Brunswick 46,100.2 and 46,391.7 (+0.63%), and the
Open-Meteo Amherst typical year 46,451.1 and 46,563.1 (+0.24%).

The coarse tile driver is held to a year with a nonzero offset: `coarse-light.json` carries three
tiles the TypeScript driver answers for the fixture year standing half an hour into each hour, and
`coarse_spec.rs` checks the Rust driver against them. The game's own year, Amherst's Open-Meteo
hours at -30 minutes, reaches the driver through the same offset (`Tiles::of` in
`game/crates/rules/src/light.rs`).

**A core is checked against its page.** The decomposition export gained the closure's code, and the
cores keep their file names while the bundle is content-hashed, so a page loaded before a deploy
can fetch a core built after it and call an export that has another shape. Each core now exports
`agv_abi_version`, which answers `WASM_ABI_VERSION` in `crates/agv-sim`, and the loader
(`src/sim/rust-core-load.ts`) compares it with the page's own before it uses the core. A core from
another build, or one built before the check, makes the load reject with a sentence that says to
reload, and the entry shows it behind the boundary's reload press. A page from before the check
doesn't compare versions, so the export was renamed with the change, from `agv_decompose_series`
to `agv_decompose_series_with_closure`, and such a page fails on a missing export instead of
reading a buffer nothing wrote. Raise both numbers with any change to an export or to a field a
core requires. `public/_headers` has the browser check each core against the server on every load,
so the HTTP cache is never the way an old core arrives.

### 2.6 DLI as the primary plant filter

USDA zones encode winter minimum temperature alone, a category error for annual vegetables.
Hardiness gates perennials, chill gates fruit, and growing degree days against season length gate
annuals. DLI gates everything, and it's the discriminating variable this app computes.

### 2.7 Under-panel air and soil temperature: not modeled

No under-panel air or canopy temperature is derived, and no crop gate reads one. The measured effects
run from about one degree to three and differ in shape by site.

| Site | Air temperature under the array |
|---|---|
| Arizona, semi-arid | about 1 C cooler by day, 0.5 C warmer at night (Barron-Gafford et al. 2019) |
| Germany, temperate | daily mean about 1.1 C lower both years, most in summer, higher on 7 days in 2017 and 18 in 2018 (Weselek et al. 2021) |
| Oregon, temperate | significant at 1.2 m and 2.0 m, while "magnitudes smaller" than the 3 to 5 C some simulations predicted (Hassanpour Adeh et al. 2018) |
| Israel, semi-arid | 2.5 to 3.0 C lower under the panels than in the middle of the aisle (Ben Naim et al. 2025) |

Soil cooling in summer is the one consistent result. The effect on soil water changes sign by site,
which Weselek attributes to the Arizona and Oregon sites being irrigated. An effect of one to three
degrees whose shape changes by site can't stand behind a planting date.

Two consequences run against intuition. An array cuts daytime warming along with night-time cooling,
reducing degree-days and DLI together. So fewer frosts don't buy a longer, warmer season or let any
region finish a crop it couldn't finish before. `src/recommend/frost.ts` is worded and tested to
refuse that inference. Milder nights also reduce chill, which `chillGate` reads for perennials, so a
"panels keep it warmer" adjustment would quietly fail the fruit trees. A measured frost-margin or
degree-day figure for a bed under an array would change this, and no accessible source gives one, in
degrees or in damage incidence.

### 2.7a Sky view factor: reported, with nothing derived from it

The bake (the annual light simulation over the ground grid) computes a per-cell sky view factor for
the diffuse light and the ground-to-module inter-reflection. It's aggregated onto `BedLight` and
read by `src/recommend/frost.ts`, whose on-screen sentence states the geometry and names the
direction: less sky in view is less longwave loss on a still clear night, the mechanism Oke 1981
establishes for street canyons and the one a frost cloth uses. That sentence says explicitly that
this is no help against advective frost (Snyder & de Melo-Abreu 2005) and claims no temperature.
Site frost dates, degree-days and chill are untouched.

### 2.8 Electrical and grid modeling: out of scope

No grid, inverter-sizing or interconnection model is built. The energy side stops at the PV chain's
annual yield and at the electricity term of the land equivalent ratio (LER), whose formulation
follows Dupraz et al. 2011.

That term's denominator is stated verbatim in `REFERENCE_DEFINITION` (`src/sim/pv/ler.ts`): a
sole-use monoculture-equivalent fixed-tilt plant on the same land, GCR 0.40 with 0.35-0.45 as band
width, equator-facing, tilt equal to site latitude clamped to 10-35 deg, DC:AC 1.20, and modules,
inverter and loss stack identical to the agrivoltaic array, with numerator and denominator both in
annual AC kWh per m2 of land, where land is module aperture over GCR. A row on a sloped axis covers
less ground than its length, so its land is that figure times the cosine of the axis tilt. Identical
hardware isolates the design decision of pitch, tilt, clearance and tracking.

## 3. Physics constants and formulas

- PAR fraction of GHI: 0.45 by energy, inside the 0.42-0.50 the literature gives (Meek et al. 1984,
  Britton & Dodd 1976, Jacovides et al. 2004 measured 0.451-0.456, to 0.501 hourly under overcast).
- Photon conversion: 4.57 umol/J in-band (McCree 1971), about 2.06 umol/J composite on broadband.
- `DLI (mol/m2/d) ~= GHI (MJ/m2/d) x 2.06`, or `x 7.4` for kWh/m2/d.
- Module-to-ground inter-reflection: `E / (1 - rho_g (1 - SVF) rho_m)`, an instance of the two-surface
  enclosure radiosity result `B = (I - rho F)^-1 E`. The mathematics is standard and the form is this
  app's own derivation: pvlib's `infinite_sheds`, Marion et al. 2017, the Sandia PVPMC ground-reflected
  page and PVsyst all carry single-bounce terms only. The 3-8% magnitude quoted for white backsheets is
  unverifiable and labeled as such, since no source states it and the published figures that resemble
  it measure other quantities.
- Module glass sends back 2.3 percent of the light that arrives square on, 3.0 percent at 45 degrees
  and 34 percent at 80. That's coated glass with Record 2.1's two indices, the two polarizations
  averaged and the light bouncing inside the coat counted, as pvlib's `iam.physical` has it. The
  glass is taken to absorb nothing.
- Penumbra, derived from geometry with no citation to make. Across the ray the width is `d *
  tan(0.533 deg)` at slant distance `d`, and 0.533 deg, the Sun's mean angular diameter (31.99
  arcmin, 0.524-0.542 deg over the year), is the full limb-to-limb angle, so the formula takes no
  factor of 2. The width is 3.72 cm at 4 m overhead, 7.4 cm at the 8 m slant of a 4 m edge at 30 deg
  elevation. On the ground along the sun's azimuth it is `h * tan(0.533 deg) / sin^2(alpha)`, which
  at h = 4 m gives 3.7 cm at the zenith, 4.5 at 65 deg, 9.0 at 40 and 14.9 at 30. That sits under
  the 12 cm cell near noon and exceeds one cell below about 33 deg, where the hours carry little
  energy, so annual DLI ignores it. Ignoring the penumbra is valid for the annual integral only, and
  any instantaneous or edge-detail rendering needs it.

## 4. Resolution requirements

- Timestep 15 min or finer, 5-10 min preferred. Beam shadow bands sweep about 0.25 deg/min, and
  hourly steps smear cell-level extremes.
- Ground grid 0.25 m or finer cross-row, 0.1 m at bed scale.
- Weather input is a **TMY** (typical meteorological year), because the sign of the shade effect
  flips between normal and drought years and a single year carries one sign. Weselek et al. 2021
  measured potato at -18.2% (p = 0.005) and winter wheat at -18.7% (p = 0.03) in 2017, against a
  potato gain of +11% (p = 0.034) and a wheat gain of +2.7% that is not significant (p = 0.78) in
  the 2018 drought year. Amaducci et al. 2018 found corn gains only under rainfed stress.

## 5. GPU pipeline

Cumulative-sky daylight coefficients, the Radiance and Ladybug method, factorize time-invariant
visibility from space-invariant weather.

- Reinhart MF:4 gives 2,305 sky patches. A plot with a dual-axis array is cast in MF:2's 577,
  because its panels take up to 60 poses and the finer sky moved its beds by 0.08 percent for four
  times the time. The Tregenza 1987 145-patch dome stays in `skydome.ts` for tests that run coarse.
- The sun directions are a separate set, and the beam is never binned into 6 deg patches.
- 8760 h x 4 sub-steps dedupe onto a 2 deg grid, which yields 2,244 unique directions on New
  Brunswick's typical year.
- At 0.12 m cells the starting plot (267 by 260 cells, 3 rows of panels) makes 4,549 passes, those
  directions plus 2,305 patches. On WebGL2 on an M3 Max its bake takes 0.5 s the first time at a
  place, most of it working out the place's suns and skies on the CPU, and 0.15 s from then on.
- A tracking array adds 2,305 passes for each sky pose (Record 5b), up to 19 with the level pose, so
  three of RAREC's rows following the sun take 1.1 s. Arrays that point different ways or use
  different settings multiply the poses, so a bake casts at most 64, the level one included (Record
  5b): three trackers on three schedules take 7.8 s, and a dual-axis array takes 6.0 s.
- A row is cast as one quad. Its panels lie edge to edge in one plane, so one quad shades as they
  do. A dual-axis array's columns turn apart, so each of its panels stays a quad of its own.
- A bed's light is the mean over the cells it covers, each weighted by the share of it inside the
  bed, at the ground and on the planes a crop's own height is read from (Record 33).
- The precise light check is a button in the editor and never runs by itself. It lifts the limits
  the light check takes for speed: suns every 5 minutes in 1 degree bins, no cap on sky poses, and
  2,305 patches under a dual axis. Where at most one array turns, the cells are 0.06 m, or as fine
  as 1,024 of them along the plot's longer side allow, and the poses 36. Where several turn, their
  poses multiply, so they keep 0.12 m cells and 18 steps. The light check's light stays on screen
  until it lands, and a change to the garden ends it. On twelve gardens on New Brunswick's typical
  year, the two checks' beds differ by at most 0.24 percent over April to September. On WebGL2 on an
  M3 Max the precise one takes 1 to 8 s with fixed rows or one tracker, 12 to 75 s with two or three
  trackers and one to two minutes with a dual axis.
- 512^2 RGBA32F accumulation, where twelve monthly targets are nearly free.
- The bake runs on WebGL2, and on the CPU in a browser that has none.

## 5b. Pipeline formulas and disclosed approximations

- The shade-free backtracking criterion is `acos(min(1, (P/W) sin psi))`, with P the row pitch, W
  the collector width and psi the sun's profile angle. Deriving it from the shadow-width expression
  gives `sin psi`, which matches pvlib's `cos(tracker rotation)` because rotation = 90 - psi. A `cos
  psi` form fails both checks. A single-axis tracker set to backtrack turns back from its ideal
  rotation by that amount before its stop applies, the order pvlib's `tracking.singleaxis` uses.
  The editor's switch for it is on by default.
- A tracking array's sky is cast in 18 poses, or in fewer where 18 would pass the cap below. The
  daylight-coefficient factorization needs geometry that holds still, so `groupSkyHours`
  (`src/sim/sky-poses.ts`) cuts each tracking array's swing over the year into 18 equal steps of
  rotation and groups the sky hours by the step the panels stand in, by every array's step at once
  where there are several. A dual-axis array turns two ways, so its year is cut into the same number
  of steps of tilt and of the direction its panels face, and its hours are grouped by both. Counted
  on New Brunswick's typical year, one dual-axis array needs 117 poses at 18 steps, so the cap gives
  it 11 (60 poses). Each group's sky patches are cast against the panels posed at the group's hour
  nearest its DHI-weighted mean rotation, weighted by the Perez sky of that group's hours alone. The
  beam half poses every 2 degree sun bin. The sky view factor is read with the panels level, as they
  rest at night, which takes a cast of its own when no group stands within half a degree of level.
  Fixed rows make a single group, which casts the year's sky once.
- Measured on three rows of RAREC's geometry (10.36 m apart, axis 2.44 m up, a 60 degree stop,
  backtracking) on New Brunswick's typical year, at 2.09 and 4.18 m of collector, under
  sun-following and under "Before 11 and after 3", "Mornings until 10" and "All day", against
  288 poses (steps of about 0.4 degrees): 18 poses put every bed's season light within 0.1 percent.
  One pose, at the year's highest sun, was off by up to 7.7 percent, 5 poses by 1.0, 9 by 0.3, 36 by
  0.03 and 72 by 0.01.
- Against that single pose, a sun-following tracker's aisles read 4 to 6 percent less diffuse light
  under the Perez sky. A panel facing the sun intercepts the bright sky around it the way it
  intercepts the beam, and the patches within 25 degrees of the sun carry 53 to 74 percent of the
  fall. Panels standing edge-on intercept less of it: on "All day" the aisles' diffuse light rises
  by 6 to 12 percent.
- Tracking arrays that point different ways or use different settings need a pose for each
  combination of steps their panels stand in at the same hour, so a bake casts at most 64 poses, the
  level one included. Where 18 steps would need more, every array's step count drops to the largest
  that needs 64 poses or fewer. Counted on RAREC's rows on New Brunswick's typical year, two
  sun-following arrays keep 18 steps with their axes 7 degrees apart (62 poses) and get 9 with them
  at right angles (63). Three with axes 45 degrees apart get 5 (56), four get 4 (51), six at 30
  degree steps get 3 (64) and eight at 22.5 degree steps get 2 (13). Three north-south arrays under
  sun-following, "Before 11 and after 3" and "All day" get 13 (60). Against every daylight hour in
  its own pose, the cap leaves every bed's season light within 0.16 percent with two to four such
  arrays on a plot and with one dual-axis array, and within 0.72 percent with six or eight. A bed's
  worst single month is within 0.8 and 2.0 percent. The precise light check lifts the cap (Record
  5). Where even 2 steps would need more than 64 poses, every array takes 1 step. On one array, 1
  step put every bed's season light within 11.5 percent of 288 poses, and in five of the eight cases
  measured it came closer than the single pose at the year's highest sun.
- The panels' glass mirrors part of the light down onto the beds, and the bake counts it. A panel is
  a flat mirror on both faces with the glass of Record 3. For each direction of sun and sky, a
  ground cell follows the mirrored ray to the nearest panel and on toward that direction, and takes
  the glass's share of its light where nothing stands in the way of either part. Light is mirrored
  once. Houses and trees mirror none and can stand in the way. The sky view factor keeps the sky
  itself, and the Massachusetts window leaves the mirrored light out (Record 8). On New Brunswick's
  typical year this adds 0.9 to 3.1 percent to the season's light in beds 1 to 3 m from vertical
  rows 20 ft apart, 0.1 to 0.3 and 0.2 to 1.1 percent on RAREC's rows one and two modules high, and
  0.3 to 1.3 percent there with the panels edge-on to the sun all day.
- Engerer2 reads Haurwitz clear-sky GHI. Ineichen-Perez with Linke turbidity is the upgrade path.
- `'nrel-spa'` and `'michalsky'` are the real solar-position modes. `'psa'` and `'grena3'` throw,
  because a throw is safer than unvalidated physics.

## 6. Crop response model

Yield follows season-cumulative relative shade ratio (RSR), through the nine crop-group non-linear
curves of Laub et al. 2022 (Agron. Sustain. Dev. 42:51, 58 studies, 428 points). Instantaneous PPFD
never enters the yield term. So the same share of light lost reads the same at a bright site and a
dim one. Laub et al. looked for an effect of the light level with a stand-in, each site's average
annual radiation from a solar atlas, because many of the studies hadn't measured their own, and the
"absolute level of radiation did not significantly affect the response curves" (p. 6). A stand-in
that shows no effect leaves room for one the data couldn't resolve, so treating a bright site and a
dim one alike is a limit of this model.

- RSR^2 is significant (p = 0.0015), so a linear "% shade = % yield loss" is statistically wrong.
- RSR x crop type is significant (p < 0.0001), so crop group is a required input.
- Shade type (panels, cloth, nets) isn't significant, so shade-cloth studies stand in for panels
  here. Two of the studies tested more than one kind at the same site, and the authors ask whether
  the result comes from too little data.
- Yield at 40% RSR, from Table S2: berries 114.1%, fruits 113.3%, fruity vegetables 102.5%, forages
  93.2%, leafy vegetables 85.8%, C3 cereals 61.9%, tubers and roots 60.8%, grain legumes 50.4%, corn
  45.3%.
- The yields are commonly dry matter for legumes, corn and cereals and mostly fresh weight for
  berries, fruits and fruity vegetables (p. 8). For leafy vegetables and roots the paper doesn't
  say, and for forages it gives dry matter in the two studies it describes. The authors would rather
  have dry matter throughout, so that a gain in fruit isn't just more water (p. 9). A predicted gain
  for berries, fruits and fruity vegetables can be partly water.

### Model form and coefficient provenance

`log10(Y/100) = b1*RSR + b2*RSR^2`, RSR in percent, forced through the origin so that 0% RSR gives
100% yield and the intercept is structurally zero for every group. Table 1's reduced model eliminates
the RSR^2 x crop-type interaction (p = 0.3932), so b2 is shared across all nine groups and only b1
varies by group.

b2 = -7.3293e-05 per (%RSR)^2. b1 per %RSR: berries +4.35911e-03, fruits +4.28533e-03, fruity
vegetables +3.19481e-03, forages +2.16180e-03, leafy vegetables +1.27197e-03, C3 cereals
-2.27979e-03, tubers and roots -2.47235e-03, grain legumes -4.50551e-03, corn -5.65256e-03.

These coefficients are **derived**, cited as derived from Laub et al. 2022, because Laub publishes none in the article, the supplement or the Zenodo dataset. They were recovered
algebraically from the 162 published Table S2 points plus the verbatim model specification, reproduce
every point to within 0.07 pp, and an independent per-group fit of b2 returns -7.33e-05 for all nine.
The data carries this distinction and the UI shows it.

### Shade benefit

`laub.generated.ts` carries two quantities generated from Table S2: `benefitPeakRsrPercent`, the RSR
of the highest tabulated prediction, and `benefitPhaseEndRsrPercent`, the last level the table
classes as benefiting. Generating both from the table keeps the paper's prose figure for fruits out
of either field. The paper's own Table S2 contradicts that figure by five RSR points. C3 cereals
never benefit. They're tolerant to 50% RSR in the paper's sense, which is losing less yield than
light: the table leaves 50.4% of the yield at 50% shade.

| Group | Peak %RSR | Benefit phase ends at %RSR |
|---|---|---|
| Berries | 30 | 55 |
| Fruits | 30 | 55 |
| Fruity vegetables | 20 | 40 |
| Forages | 15 | 25 |
| Leafy vegetables | 10 | 15 |

Any "shade improves yield" pathway is gated on two flags.

- **Water limitation**, because the published gains in this corpus cluster at hot, dry or
  irrigated-arid sites: Barron-Gafford's Sonoran plot, Amaducci's rainfed drought simulations,
  Weselek's 2018 drought year. One small plot in Chiba, Japan, reports 5.6 percent more corn under
  the sparser of two layouts (Sekiyama & Nagashima 2019). Zhang et al. 2025 find the same clustering
  across 20 countries, where the climates reporting an increase "share some main features: hot
  summers, limited precipitation and (semi-) arid conditions". No published work stratifies a
  shade-response curve by water status, and none can be built from this literature, since Laub et
  al. 2022 excluded every trial that gave the shaded plot a second treatment the control didn't get,
  reduced irrigation included. The pooled curves are blind to the interaction, so the 100% yield
  ceiling on a site without water limitation is the cautious choice this evidence supports: it
  predicts no gain where the mechanism the literature names is absent, and claims no size for the
  gain where it's present. The ceiling can do nothing for corn or grain legumes at any shade level,
  because neither curve reaches 100%, a property `docs/VALIDATION.md` section 3 measures.
- **The shade the bed has.** `shadeBenefitBonus` scales with `cumulativeRsr`, the axis the Laub
  curves and `maxDesignRsr` are both written on, so the bonus grows with the same measure of shade
  as the yield response it stands for. Scaling on site heat and the water-limitation index alone
  would hand the full bonus to every shade-tolerant crop standing in open sun.

### The fruity-vegetables curve is three studies

Bell pepper under nets, sweet pepper under cloth, both subtropical, and squash. No tomato is in it
and none of the three is under panels, so the +8% it predicts at 20% RSR for a tomato is an analogy.
Two field trials in the corpus measured the other direction: Mata et al. 2026 at Bridgeton found
yield lower in every row nearest the array, and Ben Naim et al. 2025 found a significant tomato
yield loss at 16.5% and 19.3% season shading with none at 8.6% and 11.9%. Those are each row
against the brightest row. The paper also prints each row against the open field beside the array,
24.9% and 20.8% for the two rows that lost yield, and the two series can't both be right: one row
reads 11.9% against the brightest row and 10.9% against the brighter field. The losses fall under
the 20% ceiling the catalog gives tomato on the first series and over it on the second. The
catalog's tomato, pepper and cucumber rows carry the two trials as a caveat on their light floor,
and its tomato, pepper and eggplant rows carry them as a caveat on the yield figure itself.

### DLI thresholds (mol/m2/d, min -> target, max design RSR)

A class groups crops by their light figures, so it spans families and growth habits, and its name
says what it holds.

| Class | Min | Target | Max RSR |
|---|---|---|---|
| Shade herbs and woodland greens | 2-4 | 4-10 | 60-75% |
| Leafy greens, herbs and flowers | 6 | 12-17 | 40-50% (tipburn >17 for a month) |
| Cover crops, forages, millets and meadow flowers | - | - | 45-50% (the catalog applies 10% to grain sorghum, the millets and teff) |
| Berries, orchard fruit, nuts and vines | 15 | - | 30-35% |
| Strawberry | 25 | - | 10-30% (Widmer's own range, collapsed to 10%) |
| Brassicas | - | 12-17 (inferred) | 30-40% |
| Roots and tubers | none established | - | 15-25% |
| Tomatoes, peppers and eggplant | 10-12 (the catalog applies 14-15) | 20-30 | 20-25% temperate, to 40% arid (the catalog applies 20% everywhere) |
| Cucurbits and other fruiting plants | - | 20-30 | 20-30% |
| Alliums | none established | - | <=15% (bulb thickening light-limited) |
| Beans, peas and other legumes | - | - | <=10% |
| Cereals, pseudocereals and oilseeds | - | - | <=15% |
| Corn and sugarcane | - | - | <=10% |

Strawberry is split from Laub's lumped berry group on the authority of Widmer et al. 2026, a 21-site
Swiss study and the only source expressing agrivoltaic limits directly as DLI.

A crop row's DLI figures, shade ceiling and survival ceiling each carry an evidence tier
(`DataTier`), set per field in `src/data/catalog/rows.ts` and `schema.ts`. Tier A rests on per-crop
DLI trials (leaf lettuce, head lettuce and basil), and Tier B on a shade, field or agrivoltaic study
of the crop or of crops pooled: strawberry on Widmer et al. 2026, potato on Weselek et al. 2021 and
Laub et al. 2022, the 20% ceiling below on Zhang et al. 2025 and wild ginger's survival ceiling on
Nelson et al. 2007. Tier C is this app's own figure, such as one worked out from the crop's garden
sun label, or one read from an extension or greenhouse table that cites no trial for it, and the app
labels it provisional and never shows it as a measurement (Record 23).

The 20% ceiling on Solanaceae and cucurbits rests at Tier B on Zhang et al. 2025, whose segmented
regression finds no statistically significant yield difference from the control below 20% shading
(p = 0.084), lower yield from 20% to 30% (p < 0.01), and recommends shading from PV "preferably not
exceed 20%". That regression pools crops, and its crop-resolved fits are corn, beans and lettuce, so it
supports a design figure across crops and resolves no Solanaceae of its own.

## 7. Uncertainty policy

The dominant error is agronomic. Laub's 95% **confidence** interval for fruity vegetables at 40% RSR
spans 67.2-156.1% around a 102.5% point estimate, so an optics model accurate to 1% feeding it is false
precision.

Table S2 tabulates 95% confidence intervals. Laub computes prediction intervals and draws them only
as gray lines in Fig. 3, so this app doesn't hold them, and every band in the UI is labeled a
confidence interval. The authors' caveat is that plot-scale uncertainty is large and the confidence
intervals are the more valid estimator at country or continental scale. A single-garden user sits at
that plot scale, and the UI says so. CIs are symmetric on the log10 scale, so bands interpolate in
log space.

- Every yield number renders with its band.
- The UI attributes the band to the crop term explicitly.
- Seasonal cumulative PAR carries +/-10%.
- Most per-crop DLI values are Tier C inferences from a garden sun label. They separate a crop that
  needs full sun from one that takes shade, and the absolutes are provisional and labeled as such.

### What the DLI gate rests on

12 of 18 crops checked have no mol/m2/d figure in any accessible peer-reviewed or Extension source:
all seven temperate tree fruits, plus melon, watermelon, tomatillo, winter squash and pumpkin. Okra
has a treatment level and no target. Orchard literature gives light only as a percentage of full sun
or as instantaneous PPFD. Three consequences reach the UI.

1. Those values are class-level inferences, marked Tier C, uncited because no source exists. FAO
   ECOCROP holds no DLI values, and Faust & Logan 2018, which maps the United States in 5 mol/m2/d
   bins from 0-5 through 60-65 and reviews crops in prose, holds no per-crop table, so no threshold
   cites either.
2. Purdue's 10-15 and 15-20 mol/m2/d ranges (Torres & Lopez, HO-238-W) are greenhouse plug production
   figures, and the 10-12 minimum traces there too, so they guide no mature garden plant.
3. Runkle 2011 is the source of the figure of 15 for vine crops that the tomato, pepper and cucumber
   rows cite, and Runkle 2019 writes "in my opinion, there is no such thing as a DLI requirement",
   since guidelines are subjective, situational and vary with shade tolerance. DLI is this app's
   primary gate, so the disclosure is on screen and cites him. Thresholds are design guidance.

`src/ui/dli.ts` reads the evidence of the applied threshold off the crop's own `Cited` record, so each
readout marks whether the number that excluded a crop was measured or inferred.

The gate has a floor and almost no ceiling. Lettuce is the only crop with a published tipburn
figure: Cornell's CEA handbook reports tipburn as light-limited at 12 to 17 mol/m2/d depending on
cultivar and airflow (Brechner & Both 2013, Both et al. 1997). The model carries 17 as
`dliMaxBeforeDisorderMolM2Day`. A whole month above it is flagged, since monthly light can't test a
rule counted in days. The light score doesn't read it: 17 is the level that worked best for one
cultivar in a greenhouse with fans, and in the field trial of Marrou et al. 2013 lettuce in full sun
grew "close to their potential" while light was the main limit under the panels (p. 59). One other
crop has a bound from above, western wild ginger, whose survival ceiling is described under Decision
Record 23. Some sources say certain crops, such as ginger, do best in part shade. Where they say how
much, it's in hours of sun or a share of shade, never in mol/m²/d. `dliTargetHigh` is a range top:
tomato's 15/20/30 renders Runkle's "15, preferably >20". A shade-tolerant crop scoring well on a
bright bed is no error in the light term, and the climate envelope is what rules a woodland
perennial out of a desert garden. Ramps are the case in point: the USDA National Agroforestry
Center's forest-farming note (Chamberlain et al. 2014) has them needing sun early in the season and
liking shade once their season is over, with no DLI figure. The DLI evidence panel shows both
limits: almost no ceiling on the gate, and a shade plant scoring well on a bright bed.

The "at least 22 mol/m2/d" tomato figure is ReduSystems vendor marketing, republished uncited by
hydroponics and LED vendors, and appears nowhere in the catalog. Some base temperatures still trace to
secondary sources, while sweet corn's 10/30 C is confirmed against NDSU NDAWN and the cool archetype's
4.4 C base is defensible.

## 8. Compliance overlays

Every overlay is an estimate, and the types make a determination unrepresentable: `Verifiability`
has the single value `'estimate-only'`, criterion outcomes are `meets`, `misses`, `estimate` and
`not-applicable`, an `approximate` outcome carries a window disclaimer, and a regime verdict is
`meets-expedited-parameters`, `requires-exception-request` or `indeterminate`. A test pins that no
rendered string says compliant, non-compliant, pass, fail, approved or rejected. Verdicts read
"Meets every fast-track limit", "Misses a limit, so it would need an exception" or "Can't be
checked from the layout alone".

**Massachusetts SMART 3.0**, 225 CMR 28.00, term of art Dual-use Agricultural STGU (Solar Tariff
Generation Unit). Parameters verbatim from 28.07(5)(b)3.b:

| Parameter | Threshold |
|---|---|
| Sunlight | at most 50% reduction of baseline field conditions, on every square foot beneath, behind and adjacent to the design, wider than the array footprint |
| Fixed tilt | 8 ft minimum height at the lowest panel point |
| Tracking | 10 ft at the horizontal position, 8 ft where the sunlight test is met in all tilt positions and the farm operator controls the tracker |
| Capacity | 5,000 kW AC, DC at most twice AC and at most 7,500 kW DC |
| Window | Growing Season Hours (28.02): April to September 9 AM to 6 PM, March and October 10 AM to 5 PM, half-open bounds |

Three facts each make it an estimate. DOER, the Massachusetts Department of Energy Resources,
mandates its own Shading Analysis Tool, so an independent engine's result has no standing. The
regulation leaves open whether the 50% is cumulative over the window or applies at the worst single
instant. Every parameter is waivable under 28.07(5)(b)3.b.iv, so a miss becomes an exception
request, and the outcome doesn't follow from geometry alone.

The raster accumulates the window at the bake's timestep on the local clock (15 minutes in the light
check, 5 in the precise one), daylight saving included where the weather series names the site's
zone, and reports the worst cell of the cumulative window. It counts the light that gets past the
panels and leaves out what their glass mirrors, because the rule limits the panels' shade and the
state's own tool counts shadows alone. The clock basis is an explicit assumption, since the
regulation's "9 AM" names a wall clock, and a `'solar'` basis measures the other reading. A raster
baked without the window falls back to those months with no hour restriction, over-counting early
and late daylight, and says so. `nameplateDcKw` is a DC quantity from module watt-peak, branded
`KilowattsDc`: the AC cap and the 2:1 DC:AC ratio are `not-applicable` for want of an inverter
model, and the 7,500 kW DC ceiling is a real check.

**DIN SPEC 91434:2021-05**, against the full 26-page text: 66% of reference yield (5.2.10), 2.10 m
clearance for Category I only (6.4.2), none for Category II (5.2.2), usable-area loss to structures at
most 10% Category I and 15% Category II (5.2.3), reference yield a three-year average or three rotation
cycles for arable rotations (5.2.11). Category I is elevated with crops under the panels, Category II
near-ground with crops between rows. It sets no numeric light-homogeneity threshold (3.8 is
qualitative, 5.2.5 asks only for homogeneity "as high as possible"), no GCR cap and no minimum row
spacing, which 6.4.4 disclaims outright.

| Regime | Thresholds |
|---|---|
| Japan MAFF | 80% of regional average yield, 2 m clearance |
| Italy DM 436/2023 | at least 70% of area agricultural, 2.1 m for crops, 60% producibility ratio, with no LER > 1 requirement |
| France décret 2024-318 | 90% of the yield of a control zone of at least 5% of area capped at 1 ha, 40% maximum coverage |

Every yield threshold here is defined on measured agricultural yield, which geometry can't
establish, so each such criterion is labeled as requiring field agronomy.

## 9. Data chain

Open-Meteo is the first source for hourly weather, the one global, keyless, CC BY 4.0 source
returning GHI, DNI and DHI. The Worker proxies it, with PVGIS v5.3 (which forbids AJAX by written
policy), NREL NSRDB (for key secrecy, at `developer.nlr.gov` as GOES TMY v4.0.0), Nominatim, Photon
and SoilGrids (ISRIC's fair-use limit is 5 calls a minute and the API is a beta with no uptime
guarantee). It caches weather by latitude and longitude rounded to 0.01 deg, and soil to
0.001 deg because the soil map's pixels are 250 m across. NASA POWER and Overpass stay
browser-direct, CORS verified.

NASA POWER is the first source for a place's thirty years of daily weather, 1991 to 2020, which the
frost dates, the monthly temperatures and the rain come from. At nine US towns that freeze nearly
every year, its last spring frost is 8 days from the weather station's on average and its first fall
frost 10 days. Open-Meteo's are 15 and 19 days away. NASA POWER's temperatures stand for a cell
about 50 km across, so it can miss by more in the mountains: in Logan, Utah and Fort Collins,
Colorado, Open-Meteo is closer. It's closer in Phoenix too, which rarely freezes.

Open-Meteo supplies the time zone, which NASA POWER doesn't name, and the winter minimum where the
USDA grid has no coverage. Compared with that grid at 41 US points, its coldest nights are a full
zone or more too mild at 4 and NASA POWER's at 11. Both requests go straight from the browser first.
Open-Meteo serves a caller one request at a time, and behind the Worker all visitors are one caller,
so there they'd wait for the ten years of hours. Where a direct request fails, the Worker is asked.

Open-Meteo's archive answers from ERA5 up to 2016, with the air temperature from ERA5-Land, and from
ECMWF's 9 km IFS model from 2017, so a typical year drawn from 2015 to 2024 can hold months of both.

Bundled static, detailed in `docs/STATIC-LAYERS.md`: the official 2023 USDA PRISM hardiness grid, the
published 5 arcmin Köppen aggregate (Beck et al. 2018), NRCan's 4th edition Canadian zones under the
Open Government Licence Canada, FAO ECOCROP at about 2568 species, and frost normals. No official USDA
hardiness API exists. The EIA's average residential electricity price of each US state ships as a
table in `src/data/retail-price.ts`, read again once a year.

PFAF and Permapeople are CC BY-SA, which is viral, so each is isolated behind a boundary or
excluded, and Trefle is unusable after repeated shutdowns. No open, well-licensed horticultural
attribute database exists, so the roughly 200-crop table curated from public-domain Extension
publications is the one data set this app owns.

### 9a. Hardiness schemes are never crosswalked

A USDA zone is one variable, the mean annual extreme minimum temperature. An NRCan zone is a score on
a seven-variable index (Ouellet & Sherk 1967, reinterpolated by McKenney et al. 2001 and 2025) that
includes frost-free period, summer rainfall, maximum snow depth and maximum wind gust. The two
disagree in both directions depending on which term dominates locally, so no table maps one onto the
other and none may be written.

The type enforces this. `HardinessRating` is a discriminated union where `TemperatureHardinessRating`
carries `extremeMinTempC` and `CompositeHardinessRating` declares `extremeMinTempC?: never` and carries
the zone plus the index terms the source supplies, so assigning a temperature to an NRCan rating is a
compile error, pinned by a `@ts-expect-error` in the type tests.

Deriving a winter minimum from the weather archive for a Canadian point is no crosswalk, because it
measures the quantity USDA measures, and it's what the code does wherever the PRISM grid has no
coverage. So a Canadian site carries two independent ratings. The derived temperature rating gates,
because `siteExtremeMinC` reads only temperature schemes. The NRCan zone is shown for information as
its own readout, with copy saying the two aren't comparable.

### 9b. Elevation read from the weather record

A site's height above sea level comes from the weather record the site already fetches. Open-Meteo's
archive body names its `elevation`, PVGIS names it under the location it echoes back, NASA POWER
writes it as the third coordinate of the point it answered for, and an NSRDB or uploaded CSV names
it in the metadata header, so `elevationOfPayload` reads whichever spelling the source used. It's
null where a body names none. The site readout then says so, and the solar position falls back to
the sea-level reference. A genuine 0 m stays 0 m. One fetch carrying the weather and the elevation
means a fresh lookup needs no elevation service: a separate digital elevation model (DEM) API inside
the same `Promise.all` as the weather would fail every fresh lookup whenever that one host is
unreachable.

## 10. Recommendation pipeline

0. Site resolution (geocode -> lat/lon -> elevation, climate normals, TMY)
1. Hard climate gate: hardiness (perennials), chill portions (fruit), GDD against the season
   (annuals), day length (short-day crops, record 29)
2. **Light gate**: per crop x bed x month, against the crop's own growing window, with a bonus where
   a shade-benefiting crop meets many heat days
3. Soil and water
4. Mature-footprint fit
5. Interactions: rotation as a hard constraint, companions as a soft score
6. Rank, always exposing the limiting factor

Chilling Hours, Utah Chill Units and Dynamic Chill Portions are computed separately, because
Luedeling & Brown 2010 find the Dynamic model the strongest and the three not interconvertible, with
the CH/CP ratio spanning 0 to 34. ECOCROP suitability uses trapezoidal membership with a minimum
across parameters, which yields the limiting factor for free. Soil pH is left out of that minimum:
it's a fact about a bed, and the soil stage scores it against the bed's own soil.

### 10b. Crop-vs-crop compatibility and polyculture suggestions

Stages 1 to 6 compare one crop against the site. `src/recommend/compatibility.ts` compares two crops
proposed for one bed, so the tool won't co-plant blueberry with broccoli, which optimizes at pH 6.0 to 6.8. It runs
after the per-crop pipeline and never re-gates a crop. Eight terms, each from data already held,
each with its own verdict, citations and grade:

| Term | Source | Hard conflict when |
|---|---|---|
| Soil pH | the two ECOCROP `soilPh` trapezoids intersected | tolerated ranges disjoint, or optima disjoint and either span within `HARD_PH_ENVELOPE_WIDTH` |
| Water regime | FAO-56 Table 22 depletion fraction `p`, plus `droughtPenaltyFor` | never: one bed, one schedule, so a wide gap is a management warning |
| Root stratification | `RootProfile` depth and stratum | never |
| Canopy tier | `assignCanopyTier` | never |
| Light overtopping | Beer-Lambert on the taller crop's LAI and k, by bed area share, against the shorter crop's `dliMin` | the shorter crop falls below its own DLI minimum |
| Shared pest or pathogen | `RotationConstraint` by family | the shared family carries a rotation constraint |
| Documented companion | `ScorableCompanionRule`, via `ruleAppliesInContext` and `ruleEffect` | never |
| Allelopathy | grade C, D and E rules of an allelopathy kind | never: it warns without scoring |

Disjoint optimum bands are reconciled with a compromise soil pH only where both envelopes are
preferences. Blueberry's envelope is physiology: section 3 of `crates/agv-agro/src/stages/soil_water.rs`
reads its span of 4.0 to 6.0 that way. So blueberry beside broccoli is refused outright, and the
refusal names the pH 5.8 compromise at which neither crop is at its best. Two optimum bands that
meet at one pH, blueberry's top of 5.5 and the 5.5 at which ECOCROP starts 83 crops' optima, share
no band, so that pair is refused too.

`src/recommend/suggest.ts` takes required, preferred, avoided and excluded crops as a
`PreferenceSet` and returns ranked combinations. Space is a hard constraint: every crop gets one
plant's worth of bed at catalog spacing before anything gets a second, and a combination whose
floor exceeds the bed is reported as not fitting, with the shortfall in square meters. A required
crop the bed can't grow refuses the whole set and names its limiting factor. Yields stay banded,
only the ranking scalar collapses a band, and `src/ui/point-estimate.test.ts` pins the modules
allowed to do that.

The canopy-tier term carries rule 1 of the traditional ecological knowledge (TEK) rules, with its
attribution inside the term, and rule 7 supplies the LER weighting (record 12).

### 10c. Array design suggestion: the layout search

`suggestDesigns(answers)` turns `OnboardingAnswers` into a ranked `ScenarioSet`, because tilt,
pitch, clearance, row count and tracking are settings a novice has no way to hand-pick.

#### Candidates

Five archetypes in a fixed order: `food-first`, `balanced`, `energy-first`, `vertical-east-west`,
`no-array-control`. `mounting` filters the offered set and names every archetype it drops, and
`no-array-control` is always offered. Nothing is swept around the five, because each candidate costs
a full annual bake: a five-scenario run measures 0.8 s on a 10 x 7 m plot and 3.0 s on 30 x 20 m on
an M-series GPU, about 3 s a candidate on the CPU rasterizer. `ScenarioSet.notConsidered` says so in
its first line.

#### Derived geometry

Geometry is derived from the answers and the plot.

- Tilt, clamped to 10 to 35 degrees (`REFERENCE_MIN_TILT_DEG`, `REFERENCE_MAX_TILT_DEG`). `balanced`
  takes 0.75 of the site latitude, anchored on the energy rule of thumb near 0.85 of latitude and
  held below it because shadow length matters. `food-first` takes the tilt putting the least panel
  over the plot from overhead, arithmetic with no simulation in it (`groundLightPlan`, record 21).
  `energy-first` is the argmax of `runAnnualChain` over whole degrees of the band, so no other
  archetype can beat it on tilt, and it tracks only when tracking wins. Its full shade budget gives
  it the tightest spacing of the three. Where the same rows fit at a wider spacing, the wider one
  makes more, so it also measures `balanced` and `food-first` as built and takes the spacing,
  headroom and modules up the slope of one that beats it. The sweep costs one PV chain run per tilt
  and no light bake, and ties go to the lower tilt.
- Azimuth is equator-facing, from the hemisphere. `rowAzimuthDeg` is the direction the rows run
  (record 21).
- Shade. `AMBITION_SHADE_BUDGET` is 0.45 leafy, 0.30 mixed and 0.18 fruiting, off the max design RSR
  column of record 6, the fruiting figure set by strawberry, the tightest class it covers.
  `SiteExposure` scales it down, since a site already shaded has less to spend on panels. The budget
  is read as projected ground coverage. Each archetype spends a share, 0.55 food-first, 0.80
  balanced, 1.00 energy-first, and that coverage with the collector width gives the pitch.
- Rows and row length come from the plot. `maxHeightM` is a hard limit. A design meets it by giving
  up, in the order that costs the grower least, modules up the slope, then tilt, then headroom, and
  the rationale names each step. Lowering the tilt to meet a cap costs winter electricity: on a bare
  plane at 42.37 N, pvlib puts 35 degrees ahead of 10 degrees by 14% over the year and 48% over
  December to February, which is what the cap's copy rests on.
- Clearance floors are DIN SPEC 91434 Category I (2.10 m) and the Massachusetts expedited 8 ft and
  10 ft, read from `src/sim/compliance.ts`.

The budget is spent on the footprint and then checked against the bake. `ScenarioFlags.shade`
carries the budget, the measured season-cumulative RSR and whether the one is inside the other, and
the card reports it either way. A projected coverage is an infinite-row figure, so a design sized
inside its budget can still be flagged on what its plot measures.

#### Evaluation

Every candidate is baked at `FINAL_OPTIONS`, the light check's quality, with the Growing Season
Hours window as one extra weight vector on the shared direction set, so the Massachusetts figure is
the regulated quantity. `siteSkyFor` in `src/sim/pipeline.ts` computes the solar positions,
decomposition and sky set once for all five bakes, and `MAX_RAY_TESTS_PER_DRAW` caps each WebGL2
draw so no command buffer outlives the GPU watchdog. The discretization, 2,305 patches, 2 degree sun
bins and 0.12 m cells, is the light check's, so a gap the search reports is the gap the light check
shows and the ranking carries no tie band.

`landEquivalentRatio` is a portfolio sum over a fixed six-crop basket (`DESIGN_BASKET_SIZE`) of the
scenario's top-ranked admissible crops plus the electricity term, TEK rule 7's convention, and must
never be rendered as a two-term Dupraz ratio. `GeneratedBed.lostToShade` compares each bed against
the brightest bed of its own plot, minus that bed's own light-gate refusals, so it needs no second
bake and works on a hand-drawn garden. `cropsLostToShade` compares against the open-sky control,
baked first, so a crop the site refuses in full sun is never charged to the panels. `confidence`
never reaches `high`, because every path rests on the Tier C crop DLI absolutes of record 7, and it
falls to `low` where a scenario adds an approximation of its own: shade past the 40 percent level
Laub et al. 2022 tabulate, a water-limited site, or a basket whose thresholds are all class
inferences. A tracked array doesn't lower it, since its sky is cast within 0.2 percent of one pose
an hour (Record 5b).

#### Ranking

Four raw terms are min-max normalized across the set and combined with the `DesignObjective` weights
that the answers set: crop retention with light kept, annual AC kWh, the water the layout's own beds
save, and structural simplicity. An exact tie goes to the archetype named for the answers
(`namesakeOf`), then to archetype order. No band is collapsed, so `design.ts` stays off the
`unsafeBandMidpoint` allowlist.

The water term is `1 - under / open`, where each side is the water balance's unirrigated deficit at
the middle of the soil's available-water range, area-weighted over the placed beds. The deficit
under the array reads the rain field under the site's rain-hour wind rose and the balance's monthly
shade factors. A shade proxy would credit spring and autumn shade on ground that is dry in July. The
term takes no water-limitation weighting, since a low index cancels it and a high one already agrees
with shade.

#### Where a bed sits

Each bed slides onto the rain the rows shed, one at a time along the cross-row axis, to where the
balance says its plants would go short least (`slideBeds` in `layout.ts`). It stays within the room
that its light band, the working margin, the array's feet and its neighbors leave it. A bed keeps
the place the light gave it unless the move cuts the shortfall by a tenth or more
(`SLIDE_WORTH_FRACTION`), below which the balance's inputs can't tell two positions apart. The step
is 0.1 m (`SLIDE_STEP_M`), half a drip strip's width in still air. Each position is scored by the
water term's own balance on the FAO-56 reference crop, since a bed being placed carries no planting.
Where a site's rain arrives along the rows, no bed's room reaches a strip. Choosing which piece of a
shaded band a bed goes in, by the strip that piece holds, isn't built.

### 10d. Planting every bed: bed space and what blocks it

`rankingChain` and `rankingRequirement` in `src/ui/requirement.ts` chain site, beds, light and
ranking, and `firstUnmet` offers a reader the first thing they can act on. `RequirementNotice` holds
the sentence and the button that settles it as one element, and the plants step shows it where its
cards would be while anything in that chain is unmet.

Applying a layout from the search and pressing "Plant every bed" (`plantEveryBed`) both plant
through one function, `plantBeds` in `src/state/store.ts`. Each bed takes a combination from
`suggestPolycultures`, sized by `allocateSpace`, the one-plant-each rule of 10b, splitting the
surplus evenly. A combination whose floor exceeds the bed doesn't fit and reports its shortfall
(`suggest.test.ts`).

The beds are planted in turn, each with the others in view. Among the combinations that fit a
bed, `plantBeds` takes the one that places the most liked crops no bed holds yet, then the one
that repeats the fewest crops already growing in another bed, and it passes over a combination
another bed took while a different one fits. Solving each bed alone would give beds with the same
light the same crops.

## 11. Companion planting: evidence grades A to E

**A** = multi-site trials or meta-analysis with a characterized mechanism. **B** = replicated
trials, context-dependent or carrying management preconditions. **C** = single study or lab-only.
**D** = traditional, plausible, untested. **E** = no evidence, or contradicted.

Only A and B score. C renders as "experimental". D and E render only in a clearly labeled folklore
panel, and never affect layout.

| Claim | Grade | Note |
|---|---|---|
| Intercropping LER | A | 1.22-1.32 |
| Crop rotation | A | |
| Insectary strips | A for enemy abundance, B for pest suppression | |
| Marigold against root-knot nematode | A as a full-season cover crop, E as interplanted individuals | |
| Push-pull | A outcome, non-transferable | Erdei et al. 2024 (eLife 13:e88695) measured no adult repellency, and first-instar larvae preferred *Desmodium* tissue with none surviving to pupation on its silica-fortified hooked trichomes. The mechanism is interception and larval death, scoped to stemborers and fall armyworm. Striga is a different guild and chemistry, so the mechanism doesn't carry across to it |
| Trap cropping | B | About 10 of some 100 systems succeed commercially, retention is the limiting step, and an untended trap crop is a pest nursery |
| Legume N transfer | B | Under 15% in the same season |
| Biofumigation | B | Only with maceration, under 1% ITC conversion otherwise |
| Juglone | C | Lab yes, landscape evidence weak |
| "Aromatic herbs repel pests" | E | Contradicted (Finch et al. 2003, Uvah & Coaker 1984). The mechanism is green surface area |
| Blueberry with lingonberry or the acid guild | D | Traditional. Its defensible content is the shared acid envelope, already the pH term, so the rule adds no second bonus for it |
| Sweetfern fixes nitrogen for a neighboring blueberry | D | Ziegler & Hüser 1963 measure fixation in the nodule, and Snyder's 1993 FEIS review reports an apparent effect on neighboring little bluestem. Neither measures transfer to a blueberry, and Fabaceae figures don't carry to an actinorhizal shrub |

## 12. TEK-derived design rules

Seven rules of traditional ecological knowledge (TEK) from more than 20 documented systems, each
named and individually attributed in `src/data/tek.ts`.

| Rule | What it requires | Attributed to |
|---|---|---|
| 1 Vertical stratification | Two to four canopy tiers, each keyed to the modeled DLI at its height | Chagga home gardens of Mt Kilimanjaro and Javanese pekarangan gardens (Fernandes et al. 1984, Kumar & Nair 2004) |
| 2 Nurse plants | A data-model role of its own for a species grown for the microclimate it provides | Sahelian and Sudanian parkland communities, for Faidherbia albida and its reverse phenology (Roupsard et al. 1999) |
| 3 Wind and thermal buffering | Adjacent water, stone and hedge sized as first-class microclimate modifiers | Tiwanaku-era and pre-Inca waru waru builders, and the Aymara and Quechua using the revived technique (Kolata & Ortloff 1989) |
| 4 Water-harvesting geometry | A sunken basin and inert mulch per plant, beds sited on the array's drip line and runoff shadow | Zuni (A:shiwi) waffle gardens and Mossi zai pits, with Yacouba Sawadogo credited for the zai revival (Elamri et al. 2018) |
| 5 Temporal succession | Each crop growth stage paired against the array's seasonal and diurnal shade | Japanese communities practicing solar sharing, with Akira Nagashima its named inventor (Sekiyama & Nagashima 2019) |
| 6 Landraces | Named landraces as distinct plantable entities with their own trait annotations | Sidama, Wolaita, Kambata and Gurage peoples of the southern Ethiopian highlands (Mueller 2025) |
| 7 Portfolio yield | A plan scored on aggregate output and a land-equivalent ratio, labor cost beside it | Haudenosaunee (Iroquois) nations, and Quechua and Aymara communities for the historical vertical archipelago (Mt. Pleasant & Burt 2010) |

The dehesa and montado distance gradient, the change in light and soil moisture with distance from
the trunk in these Iberian oak pastures, is a geometry-derived stand-in for modeling by distance
from a panel edge. Montero, Moreno & Bertomeu 2008 (Agroforestry Systems 73:233-244) fitted
intercepted light against distance from the trunk as a logistic curve, R^2 above 0.88, with
radiation constant beyond 20 m. Their coefficients are paywalled, so the paper is cited for the
shape of the light half alone. Every magnitude is this app's own: the endpoints follow the published
direction, the ten intermediate samples are interpolated, and `DEHESA_GRADIENT_CAVEAT` says so on
screen. The soil-moisture half rests on no distance function, since that literature reports discrete
beneath-canopy and beyond-canopy zones (Moreno & Pulido 2009 and Simionesei et al. 2018 carry the
endpoints).

### Attribution rules (hard product constraints)

- Attribute to specifically named peoples.
- Distinguish a historical or archaeological system from living practice.
- Credit named individual innovators (Nagashima, Sawadogo, Khan) separately from communities.
- Never claim a community endorsement that wasn't sought.
- Ship no merged, unattributed "ancient wisdom presets" feature. Pan-indigenous generalization is
  the named failure mode, and a Zuni water rule and a Chagga tier rule aren't interchangeable.
- Published literature is citable under normal scholarly norms. The CARE Principles and the Nagoya
  Protocol bind an app encoding community-held seed genetics or ceremonial calendars. This app holds
  only published trait descriptions.

## 13. Stack

three 0.185.1 / @react-three/fiber 9.6.1 (v10 is alpha) / @react-three/drei 10.7.7 / three-mesh-bvh
0.9.13 / three-bvh-csg 0.0.18 / suncalc 2.0.1 / zustand 5.0.14 / immer 11.1.15. Vite + React 19 + TS
strict. One Cloudflare Worker serves the static build as assets and proxies the upstreams. The
physics is a Rust core compiled to wasm (`crates/agv-sim`, exported through `crates/agv-web`; the
crop science ships as a second file through `crates/agv-agro-web`, loaded after the first paint), on
unless `VITE_RUST_CORE=off`, which leaves a build that computes nothing.

`src/sim/` is framework-free: zero three.js and zero React imports, so the physics is unit-testable
with no GL context. That boundary is hard, and `src/sim/boundary.test.ts` enforces it.

Testing: `bun test` for pure math, the bulk of coverage, on every commit.
`@react-three/test-renderer` for the scene graph, asserting primitives because object identity is
unstable across renders (vitest#4207). Playwright for e2e, naming its GL backend explicitly,
swiftshader on a CI runner and metal on darwin, since GPU rendering isn't deterministic across
drivers.

## 14. The simulation mode of the planner

The planner answers "what is the best layout for this site", and the simulation, a mode of the
planner, answers "what happens if I try this here", one season at a time. What keeps the two from
disagreeing about one garden is that **the simulation calls the functions the recommendation
calls**, on a `Site` computed for the year (`siteForYear`), with each bed's record of what grew in
it in earlier seasons. `src/simulation/` is a pure layer between `recommend` and `state`.

### 14.1 A measured year drives a simulated season

Record 4 holds for the planner: its input is a TMY and its yield bands come from one. The
simulation runs on a measured year, because the sign of the shade effect flips between normal and
drought years (Weselek et al. 2021 on potato, Amaducci et al. 2018 on corn). The measured years are
the ten the TMY was assembled from, kept beside it by `normalizeWeather` with the rain that fell in
them. A `SeasonReport` names its year and is never a recommendation. Light stays the typical-year
bake, because a season's shade ratio comes from the geometry. The year varies frost, heat, rain and
evaporative demand through `siteForYear`.

### 14.2 What a season may invent

- The realized harvest is a seeded draw inside the crop-response band, Record 7's confidence
  interval, uniform in log space, and a garden replays from its seed. The harvest share is the mean
  over every planting planned, a refused one counting zero like a frosted one, because the standing,
  the land equivalent ratio the garden reaches over its seasons, is per bed of ground.
- Pests: the spatial term is the `undersown-cover-host-finding` mechanism, in which non-host green
  area dilutes host finding. The year term is the year's degree-days over the typical year's. The
  share of a harvest lost at full pressure is the mode's one unsourced number, declared through
  `unsourcedClaim`.
- Water, frost and season length: the drought penalty uses the year's water index with the bed's
  irrigation, and the year's two frost dates are checked against the planting's dates and
  `siteMaturityDays`, through `seasonAnchors` and `frostHardy`.
- Rotation: `rotationViolation` on a real history, by family. A standing perennial is checked only
  in the season it is planted.
- Companions: `ruleAppliesInContext` at every grade. A and B rules apply as measured, minus their
  competition penalty. C rules change no number. D and E rules are hypotheses (14.3).

The economy sits in its own block below the standing, and neither the verdict nor any score reads
it. Money is rounded to two significant figures, and nothing is discounted, converted or projected,
because no source gives a rate. Build cost is a band across the three PV + crops structures Horowitz
et al. 2020 benchmarks, since nothing here measures which one a garden array is:

| PV + crops structure | $ per watt DC |
|---|---|
| Vertical mount | 1.83 |
| Tracker stilt mount | 2.09 |
| Reinforced regular mount | 2.33 |

That's installed cost only, 2020 US dollars, a 500 kW benchmark over eight US states, no financing,
operations or revenue. Its smallest modeled system is 200 kW and cost per watt rises as size falls,
so a garden sits below the smallest size on its curve, and costs more per watt by an unstated
amount. A year's electricity value is the season's AC generation at the residential retail price of
the site's US state (the EIA's average for the newest full year, from the table in Record 9), null
wherever no price reaches, which is everywhere outside the United States. A grower may type a tariff
and an installed cost in the currency they name. Payback is the cost divided by one year's electricity
value, undiscounted, null where either side is missing or the currencies differ. A retail price is a
buying price, and with net metering, time-of-use rates and export tariffs unmodeled the value
assumes each kilowatt-hour displaces one bought. Labor is a count of the applied rules'
`requiresManagement` tasks.

### 14.3 The one place a folklore claim acts

Record 11 and `docs/ARCHITECTURE.md` 3.4 stand: grade D and E rules can't move a layout, a score or
a recommendation, and the types enforce it. The simulation is the one place they act, and only on a
`PlantingOutcome`, which no score consumes. Whether a claim is true in a garden is a seeded draw at
even odds, made once and never shown, and a contradicted claim is false in every garden. Where a
claim is true, its size is the median measured effect of the A and B rules of the same interaction
kind, so no effect size is invented. After three seasons of a trial the literature is offered. The
outcome is labeled a simulated hypothesis wherever it shows, because blurring "tested here" with
"endorsed" would claim an endorsement nobody sought, which Record 12 forbids. A trial is read
against the harvested plantings of the same seasons that didn't run the rule, and where every bed
ran it the panel says so.

### 14.4 Units and names

A season is a year's growing season, and rotation intervals, trials and the ground's history are
counted in seasons. The mode is called the simulation, in code and on screen. `src/sim/` is the
physics of one year's light and `src/simulation/` is the garden over years, and both names stay
because renaming the physics would cost more than the confusion.

### 14.5 The picture follows the season

A season moves the scene's clock to the year that was run, keeping the grower's day and hour, and a
reset puts it back. The plants' age is the greater of the `plantYear` slider and the seasons run,
bounded by `MAX_PLANT_YEAR` and derived where the scene reads it (`gardenAge`). A season leaves the
light alone, as 14.1 sets out: its shade ratio comes from the geometry and the typical year, so
moving the clock is a calendar move that computes no new light. The sun over a given day hardly
moves between years, so the calendar move is a small approximation.

Pressing Run sweeps the clock from the year's last spring frost to the day the grower was on, over
three and a half seconds, and the outcome lands when it ends (`ui/useSeasonSweep.ts`). Nothing is
re-baked, and `prefers-reduced-motion` lands the outcome at once. The light overlay is hidden while
the seasons step is open, because it buries the plants, and the grower's setting is untouched. The
scene draws the outcome: a frosted planting lies flat and bleached, a refused one isn't drawn, and a
bed short of water shows paler, warmer topsoil (`driedBy`), every tint a multiplier on a
reflectance.

The scene shows the recorded weather, and only on the seasons step. After a season has run, the
scene shows that year's own weather. Its cloud is read over the fortnight around the clock's day, as
the measured sun over the sun outside the atmosphere (`src/sim/clearness.ts`). It's drawn on the sky
dome, and an overcast fortnight takes half the key light's intensity at most. The season plays 25
calendar steps a second, and an hour's cloud would flip the light between full and off on every
one, a flash WCAG 2.3.1 limits to three a second. Read over a fortnight, the key light moves by a
thirtieth of its clear intensity at most for each day a step covers, so playback can only drift
it. Rain is drawn as a point cloud at the hour's own rate, and snow comes from that year's monthly
normals. Off the step all three revert and the sky's cloud stays at zero, because the planner's
picture claims nothing about an hour's weather.

## 15. The test runner and the rules it imposes

`bun test` runs the suite, and every `package.json` script passes `--parallel`, which implies
`--isolate`: without it one module registry is shared, so the panel tests' refusal of the embedding
module leaks into `embedding.test.ts`. `test:dom` preloads `test/dom.ts`, because react-dom caches
at module load whether it's in a browser, and a late import leaves controlled inputs silently
ignoring typing. The preload also binds the jsdom window's three `EventTarget` methods onto
`globalThis`. The `src/scene/` tests run in a second pass with no DOM, because
`@react-three/test-renderer` patches `getContext` wherever `HTMLCanvasElement` exists. Under bun's
fake timers a reference captured before `useFakeTimers` never fires, so progress rides the microtask
queue (`test/vi.ts`). `test/setup.ts` prints through `reportError`, since bun rethrows what a React
boundary caught, and redirects `@huggingface/transformers` to the web build wherever the weights are
absent, since its `node` condition dlopens native addons. The two agent panel tests stub
`@huggingface/transformers` with a module that throws, and the holdout tests keep the native build.
`test/bun-test.d.ts` widens three matchers, since bun types `expect(x).toBe(y)` against the type of
`x` and the ids here are branded. `REQUIRE_AGENT_MODEL` is opt-in and never inferred from `CI`.

## 16. Root depth limits a crop

`roots.maxEffectiveDepthM` is FAO-56 Table 22's Zr (Allen et al. 1998), the effective rooting depth
the water balance works from, whose note says the smaller values apply in restricted soils. It's no
minimum soil depth, so a bed shallower than Zr limits a crop: `spaceStage` passes it with a
`limiting` factor (`cause: root-depth`, membership `depth / Zr`, "Roots would reach X m in deep soil
and this bed offers Y m, so it will need watering more often"), and `pipeline.ts` carries that
factor into the marginal chain beside the light and soil ones. The plants step's raised-bed remedy
reads a marginal verdict as well as an exclusion. Below `ROOT_DEPTH_FLOOR_M` (0.20 m) the crop is
excluded.

## 17. One column of guided questions

There's one flow: the sidebar stepper, ten steps whose titles are the questions, one open at a time,
each ending in `Next: <the next question>`, and a first visit opens on step 1. On a phone the column
is the Plan tab, the 3D view is the Garden tab, and a pinned strip on Garden says which step Plan is
on. A second surface over the same garden would give a second answer to the same question.

The place resolves when a result is chosen. The light computation runs after the place resolves and
after every settled geometry change (`useAutoLight`). The ranking follows the light and holds while
one is computing, so a guided planting is ranked once, against the finished light. A combination
prints what it planted, or why it planted nothing, beneath its own button, and the old ranking stays
up while the next one runs (`ranking` on the slice).

Most growers reach the plants step with every bed planted, so it leads with one card per bed (the
mix, the counts, a confidence word and two buttons), then the chips for what you like to eat, the
combinations for the selected bed, and folds for "Pick plants one at a time" and "Every crop ranked,
and why". `plantEveryBed` plants the plot through the code a guided apply uses, and no bed repeats
another's combination.

Combinations lead with food: the crop each combination starts from is a food crop (`role === null`),
and the answer to "What would you like to grow?" reaches the suggester and the ranking as a
preference for the classes it names (`ambitionPreferences`). Plot size has one source, the plot
boundary. The answers and the open step persist with the design.

Known limits: the layout search places beds only in the bright strips when the plot is narrow, so a
plot can come back with no shaded bed. The frost headline at the 50th percentile reads three weeks
earlier than the extension date growers use. The pair reasoning prints the same soil-pH sentence for
nearly every pair.

## 18. A bake upload names its texture unit

`uploadTexture` in `src/sim/gpu/webgl2.ts` names the unit it binds on. Binding on whichever unit is
active would let sky directions be read as `uPanels`, so the shading would follow the panel count.
The WebGL2 and CPU backends agree to the digit. The parity test in `src/sim/gpu/webgl2.test.ts` is
skipped wherever WebGL2 is absent, so `scripts/probe-bake-backends.mjs` is the check after any
change to the GPU path.

## 19. A tall perennial waits to be asked for

A perennial (life cycle `perennial` or `woody-perennial`) whose typical height is above
`BED_PERENNIAL_HEIGHT_M` (2 m) is orchard scale. It joins a combination only when the grower names
it, through a `prefer` or `require` entry, and its refusal says so where a card folds ("hops grows
to 6 m and stays for years, so it joins a bed only when you ask for it"). The growing answer's lean
(`ambitionPreferences`) leaves such crops out, so a `prefer` entry can only be the grower's. Without
this rule, the stratification term would reward a combination for holding a tall tier over a low
one, and hops stands 6 m on a permanent trellis, three years to a first harvest. Blackberry and
aronia (2 m) stay, the smaller berries fall under the line, and sunflower, sweet corn and pole bean
are annuals and untouched. The per-crop ranking and the one-at-a-time picker still offer them all.
Height is the test because `yearsToMature` can't answer: the catalog defaults every perennial to
three years, so chives and mint match hops.

## 20. Fall-harvest dating, and weeks of picking

A crop marked `fallHarvest` in the catalog (brussels sprouts) is dated from the autumn end. Its
one sowing is the latest that finishes its harvest by the first fall freeze at the chosen
exceedance, the indoor start counts back from that, and no spring sowing is offered. Where the fall
sowing would land before the earliest spring planting date, the spring dates stand and a note says
so. Peppers and eggplant carry their own soil floor of 18 °C (`minSoilTempC`), which overrides the
warm archetype's 13 °C. The fruiting annuals carry their weeks of picking as `harvestDays`: tomato,
the peppers, eggplant, tomatillo and okra 60, summer squash 50, cucumber and pole bean 45, cowpea
30, bush bean 21. A tender crop's harvest is cut at the first fall freeze. The winter squashes,
melons and pumpkins keep the catalog's default two weeks: they're cut once.

**Heat and days to maturity.** A crop's days to maturity are the catalog's, and a site cooler than
the trials those days come from stretches them. The crop's need is its catalog days times the heat
one such day holds, and the site divides that need by the heat of its own average frost-free day.
The frost-free days run between the frost dates at the risk the grower sets, and the season gate
reads the heat of the same days. A warm crop's catalog day is a day at 20 °C: in the trials behind
Oregon State's degree-day models (`andrews2021-osu-em9305-gdd`, Tables 2 to 6) tomato, sweet pepper,
cucumber, snap bean and sweet corn gathered 9.2 to 15.5 degree-days a day over bases of 11.1 to 4.4
°C, each a day at 20.0 to 20.3 °C. Eggplant, okra, melon, watermelon and sweet potato are read the
same way over their own base of 12.8 °C. The other hot crops keep 14 degree-days a day, a day at
26.8 °C, and the cool crops 9 over 4.4 °C: no trial here measured either. Sweet corn carries its
trial figure, 1,030 degree-days over 6.7 °C.

**Limits.** The heat is averaged over the whole frost-free season, so a crop that grows in its warm
middle can read a little late in a cool-summer place. A harvest can't come before the catalog's
days. The season gate holds a hot crop's need against heat counted over 10 °C, with the gap between
the two bases added for each of the crop's days. Garlic is planted in October and lifted in July,
through months the frost-free season leaves out, so the gate holds it to that season's warmth a day
over garlic's own 270 days. The grower's frost risk moves neither date, so garlic's season is always
read at the default 20 percent.

Known limits: every cool-season crop shares the archetype's spring offset, so an April in a cold
climate has a dozen jobs on one day. The succession schedule sows peas into June.

A perennial's harvest can also come from an extension harvest calendar, and 64 perennials carry a
figure from one. Of these, 47 carry an offset in days from the source region's median last spring
freeze, and the length of that region's median frost-free season (`seasonDays`), both from NOAA's
1991-2020 climate normals: an offset inside the source's season lands at the same share of the
site's median season, an offset before it counts back from the site's spring freeze unscaled, and
one past it counts on from the site's fall freeze unscaled. Picking then runs for the source's
stated season (`harvestDays`), unscaled. The other 17 are picked right through the growing season,
where the source names no narrower window. The figures count from a median, so the harvest sits on
the site's median season whatever frost risk the grower sets, since that setting moves planting and
leaves ripening alone. A perennial planted inside its own picking season is picked from the day it
goes in. Teaberry, highbush cranberry, oregano, hyssop, good king henry, jerusalem artichoke,
murnong, crabapple and avocado carry no such figure and keep the catalog window, along with the
tropical perennials and the support plants. A frost-free site moves only a whole-season crop's
harvest, to the bed's own longest growing run: an after-freeze figure has no freeze there to count
from, so it keeps the catalog window too. One limit remains: the picking length isn't scaled, so
apple's 122 days from a 212-day source season still run about two weeks past the first fall freeze
in a 185-day season (median April 20 to October 22: picked from July 7 to November 6).

## 21. Row azimuth is the direction the rows run

`rowAzimuthDeg` is the direction the rows run, everywhere. A fixed row facing the equator runs east
to west (90). A north-south tracker axis and a vertical east-west-facing wall both run north to
south (0). The beds are laid across (cos, -sin) of it. Every candidate's rows sit inside the plot
(`design.test.ts`).

A single-axis tracker's torque tube lies along its rows, so its axis follows them. When the row
direction is edited, a level axis lands on the new direction in the sense it already ran along the
rows (`withAxisAlongRows` in `src/state/derive.ts`), and a sloped axis lands with its low end the
way along the rows that looks to the equator, since the editor has no field for which end is low.
Rows that run east to west look to the equator neither way, and a sloped axis on them has its low
end the way the number typed points. A design saved with its axis off its rows keeps that axis until
its rows are next edited.

A fixed row's panels face straight across it. The light check lays each panel along its row and up
its slope, so the two directions turn together: a facing the grower types turns the rows under it,
and after any other edit the facing follows the rows, on the side that looks to the equator. A
design saved with its panels off square keeps them so until its array is next edited.

Measured on the CPU reference backend at 42.4 N with ground rows, season RSR falls as tilt rises at
a fixed row count: 0.255, 0.240 and 0.211 on 16 by 12 m at 10, 20 and 35 degrees. On 30 by 60 m, the
flattest tilt fits four rows at 0.219, and 20 degrees fits five at 0.258. Each row's overhead
footprint, `collectorWidth * cos(tilt)`, is nearly the whole of the effect, and the height a steeper
panel adds is a small term.

`groundLightPlan` minimizes that overhead, with nothing simulated. The panel over the plot from
overhead is `rows(tilt) * cos(tilt)`, and it's not monotonic: the row count falls with a flatter
tilt as the pitch opens, while each row widens. The band is walked a degree at a time and the least
overhead wins, with ties going to the flatter tilt. The rationale sentences say what the arithmetic
does, and the figure to read is the measured light beside the design.

The sizing footprint (`GCR * cos(tilt)`, an infinite-row figure) bounds nothing a finite plot
measures, from either side: the 12 m test plot measures 0.212 against a footprint of 0.165.
`flags.shade` reads the measured ratio, and sizing the pitch to a measured target isn't built.

## 22. Move is a mode, and an option carries a figure

Four toolbar modes: Select looks around and picks, Move drags beds, panel rows and plot corners with
the camera holding still (zoom stays), and Draw plot and Draw bed draw the plot boundary and a bed.
The plot's corner handles exist only in Move mode, because a hand reaching for the camera can grab a
corner, and `patchBoundary` reads a boundary edit as a size edit, dropping a finished layout search.
A bed and its plants move together (`useGroundDrag`), the store is written once on release, and
`dragging` keeps a drag from clearing the selection. A corner drag on a rectangle resizes it with
the opposite corner held (`movedCorner`), so "This boundary is not a plain rectangle" is only ever
true of a hand-drawn shape. The selected bed wears a white outline, and a bed label hides behind a
nearer one (`BedLabels`).

Each option on the wants step carries "Room for N rows of panels" from the `candidatesFor` the
search starts with (`option-rows.ts`). Rows are one array, so dragging a single row apart from its
neighbors isn't offered, and nor is rotating a bed by hand.

## 23. What every light figure in the catalog rests on

ECOCROP holds no daily light integral, its light field being a descriptor, so no row cites
`fao-ecocrop` for one and the schema default cites nothing. Against Torres et al. 2010 (Purdue
HO-238-B-W) and Stallknecht 2025 (Virginia Cooperative Extension, VCE SPES-720NP), each of the 259
Tier C rows is in one of three states. The three Tier A and two Tier B rows cite work on the crop
itself and are set out under the tiers below.

1. **Printed for this crop**, six rows: tomato and cucumber on VCE Table 3's "Tomato 20-30" and
   "Cucumber 20-30", spinach on its "Spinach 14-20", both peppers on Purdue's Capsicum bands,
   raspberry on the 15 that Widmer et al. 2026 print. Spinach cites VCE alone and raspberry cites
   Widmer alone. Tomato and both peppers cite VCE, Purdue and Runkle 2011, and cucumber cites VCE
   and Runkle: the 15 at the foot of all four is Runkle's figure for vine crops as a group, and the
   peppers' 20 to 30 is the range VCE prints for tomato. Every row but hot pepper carries a comment
   naming the row or the band.
2. **Printed nowhere**, 243 rows. They cite nothing for light and carry one sentence: "It's worked
   out from the crop's garden sun label, and the sources step lists it as a gap. It tells a crop
   that needs full sun from one that takes shade. Treat the number itself as provisional." The
   sources step lists every one, as the sentence says.
3. **Contradicting the cited document**, ten rows: cilantro at 10 to 16 where VCE prints 15 to 20,
   summer squash at 18 to 25 where VCE prints "Zucchini 20-30", parsley at 10 to 16 where VCE prints
   10 to 15, and seven rows set above the Purdue chart's grades for a greenhouse pot: thyme and
   lavender at 12 and 18 to 25 where the chart marks Thymus and Lavendula at 8 to 10 for minimum
   acceptable quality, 12 to 16 for good and 18 to 30 for high, the two marigolds, lanceleaf
   coreopsis and echinacea at 10 and 16 to 24 against the same bands for Tagetes, Coreopsis and
   Echinacea, and sweet alyssum at 6 and 12 to 18 where Lobularia reads 6 to 8, 10 to 12 and 14 to
   30. Each row keeps its number and cites nothing for light, and its comment names the difference,
   since a citation that doesn't hold its number fails any spot check.

On screen an inferred figure reads "no cited work measured it for this crop", because "nothing was
measured for this crop" would be untrue of spinach.

**The tiers.** 3 A, 2 B and 259 C, and a Tier C figure is never shown as a measurement. A is leaf
lettuce, head lettuce and basil, on per-crop trials: Both et al. 1997 for Cornell's 17 mol/m2/d,
read in Brechner and Both 2013, Kelly et al. 2020 (lettuce at 6.9, 10.4, 15.6), Pennisi et al. 2020
(lettuce and basil 5.8 to 17.3, optimum 14.4), Dou et al. 2018 (basil 9.3 to 17.8, 12.9 for
production), Walters and Currey 2018 (basil at about 7 against about 15). None places a failure
point, so a Tier A minimum is the lowest level at which a cited trial still grew the crop, or the
level one of those trials recommends for production, carried on the row as its verbatim caveat
(`dliCaveat`) beside the number. Lettuce is 5.8 / 14.4-17 on both rows, basil 12.9 / 14.4-17.8, and
the polyculture engine's measured floor is lettuce's 5.8.

Spinach is C at 6 / 14-20 on VCE alone: Gao et al. 2020's 11.5 to 20.2 with an optimum at 17.3 is a
plant-factory range that bounds nothing a spring bed offers, so the 6 is this app's own. B is potato
and strawberry. Potato rests on Weselek et al. 2021 at about 30 percent shade and the tuber curve of
Laub et al. 2022, neither printing a light integral, so its 12 and 18 to 25 are this app's own band.
Strawberry is at 25 / 25-30 on Widmer et al. 2026, four years and 21 cases in the row's unit.
Strawberry's two sources measure different quantities: the Ohio State Kubota Lab's greenhouse
guidance gives 12 as a greenhouse-productivity minimum, 20 to 25 as the optimum and stress above 30,
and Widmer's 25 maintains trial-average yield under agrivoltaic cover. The gate takes Widmer's for
being the agrivoltaic one, and the OSU 30 tops the band.

The yield band names its study count beside the citation, "dominated by crop response: the leafy
vegetables curve, 4 studies (Laub et al. 2022)", from `cropResponseLabel`, so a reader sees 78
greens sitting on a four-study curve without opening a file.

**Constants with no source.** The water model's basal coefficient is FAO-56 chapter 9 equations 97
and 98 (Allen et al. 1998), with one departure: the catalog's per-habit extinction coefficient
replaces FAO-56's single 0.7. That coefficient and the per-habit leaf area index reach the sources
ledger through `HABIT_CANOPY_CLAIM`, and the ranking weights (light 0.35, climate 0.25, soil 0.15,
companion interaction 0.1, crowding 0.1, preference 0.05), which sum to 1, reach it through
`WEIGHTS_CLAIM`.

**Tropical and subtropical staples.** Cassava, taro, greater yam, plantain, upland rice, lemon,
mango, papaya, pigeon pea, sesame and moringa. Every envelope is transcribed from the crop's ECOCROP
data sheet at `dataSheet?id=<EcoPort code>`, the code named in the row. `coldC` is the sheet's
killing temperature during rest, omitted where the sheet has none, and the Köppen list is the
sheet's zones read through a stated Trewartha table (Ar is Af and Am, and so on). Each row names the
extension sheet its growth figures come from, among UF/IFAS, NC State, Purdue NewCROP, the
Alternative Field Crops Manual, USDA NRCS, WARDA, CTAHR, IRETA and UC ANR. Rooting depths for
cassava, rice, sesame, plantain and lemon are FAO-56 Table 22 midpoints, and native ranges come from
the WCVP archive (Govaerts et al. 2021). Three figures are this app's own and say so: papaya's 3 m
picking height, moringa's 3 m pruned height, sesame's 0.3 m spread.

**A survival ceiling for one crop.** Western wild ginger is excluded outright where a bed's
growing-season mean DLI reaches 36.4 mol/m2/d. Nelson, Halpern and Antos 2007 tagged Asarum
caudatum ramets in old-growth Douglas-fir forest and the clearcut beside it in Washington.
Growing-season PPFD averaged 36.4 mol/m2/d in the clearcut against 8.6 in the forest, and clearcut
ramet survival fell to about 30 percent of the forest's in year one, staying depressed for this
species into year two even as its surviving ramets grew faster. The comparison holds two light
levels only, and mid-summer heat and soil dryness also ran higher in the clearcut, so the figure
carries light, heat and drought together. The catalog carries the plant as a native evergreen
groundcover, a support plant never offered as food, because the FDA lists Asarum caudatum among
botanicals known or suspected to contain aristolochic acid, which damages the kidneys (Import
Alert 54-10).

The catalog's other two forest-floor perennials carry no such rule. Ramps point the other way:
Dion, Bussieres and Lapointe 2017 (Botany 95: 457-467) found more spring light grows a bigger bulb,
Davis and Greenfield 2002 lost open-field seedlings in a shade-cloth trial to dry, exposed ground,
and a Laval thesis (Bernatchez 2012) describes ramps grown in the open with irrigation. Heat and dry
soil carry the risk for this crop, and watering addresses both. No located study gives teaberry a
light figure, so there's no number to set a ceiling from.

## 24. License, the site's own season and clock, banded figures

**License.** Code is Apache-2.0, docs and data CC BY 4.0, third-party data under its own terms
(`LICENSE`, `LICENSE-DOCS`, `NOTICE`, `CITATION.cff`). Open core stays possible, since the copyright
holder can sell a closed tier on top. The choice also lets a competitor host the public part closed,
and lets outside contributions arrive usable without a contributor agreement. Its one consequence in
code: the Dynamic chill model is written from Fishman, Erez and Couvillon 1987 with the paper's own
symbols, so no GPL-3 port of chillR sits in the tree.

**The season and the clock are the site's.** The bed-light word, the plan's shade figures, the
compliance estimates and the layout search read `growingWindowFor(site, percentile)`: last spring
frost to first autumn frost at the chosen exceedance percentile, wrapping the year end in the south,
the whole year where the record holds no frost, the three warmest months where no frost-free stretch
exists. Regimes with statutory months (Massachusetts, March to October) keep their own, and a fixed
April to September (`SIM_GROWING_WINDOW`) is the fallback only before a site resolves, since a fixed
northern window would summarize a Melbourne garden over its winter. A one-day request to Open-Meteo
with `timezone=auto` names the site's IANA zone. Where it has no answer within 10 s, the zone of the
nearest city in the time zone database stands in, which is an hour out in 20 of 52 US towns, and the
place step says so. NASA POWER counts its days in local solar time, so a night's minimum is one
reading on one date. `utcOffsetMinutesAt` reads the offset for each instant through `Intl`, cached
per day, in the water balance, the skydome windows and the compliance clock. A longitude rounded to
whole hours is half an hour out in India and an hour or more across Spain, France and western China,
so it stands only where no zone is known. The Rust decomposition takes one standard offset at its
boundary.

**A default says it is one.** A failed SoilGrids lookup returns pH 6.5 loam whose source is
`'default'`, and the bed panel reads "Assumed pH 6.5 loam: the soil map has no answer for this place
yet." Hardiness computed from the weather record reads "USDA-style, computed from the weather
record". The place step goes further, saying whether the map held no reading near the point or was
never reached.

**A map pH lowers, a typed pH refuses.** A pH read off the soil map is the native soil's estimate on
a 250 m pixel, often sampled kilometers away, and a vegetable bed is usually limed to 6 to 7. So a
map pH never refuses a crop: it lowers the soil term through the same trapezoid, the crop carries a
soil-ph limiting factor that says so, and the place step says what the map read. A pH the visitor
typed keeps the refusals, the hard envelope (blueberry's) and the zero membership both.

**Normals fall back and the cache is global.** The visitor's own browser asks NASA POWER for the
daily normals, all thirty years in one request. Where NASA POWER refuses, or hasn't started to
answer after 5 s, Open-Meteo is asked for them as well. The first whole answer is used and named as
the source, so a successful hourly leg is kept. Open-Meteo's allowance is pooled across every
visitor behind the Worker: about 235 weighted calls per fresh place, against 10,000 a day. An edge
cache is per data center, so a KV namespace (`WEATHER_CACHE`) is the second tier, written only on a
2xx that reached the upstream. One town then costs the allowance once for the whole deployment. The
NSRDB upstream needs an email the client never sends, so the Worker injects `NSRDB_EMAIL` the way it
injects the key. The proxy refuses more than 120 requests a minute from one address, and four
security headers ride every response and `public/_headers`.

**The picture is the plot.** The bake's extent takes in the whole plot ring, and the overlay is the
plot's own shape with UVs into the raster, discarded where the raster has nothing, so the map covers
the plot's edges and spills past none. A preflight replaces the canvas where a browser lacks WebGL2
or WebAssembly, and an error boundary replaces a blank page with a sentence and a Reload button. The
canvas is named for a screen reader, the mode buttons say which is pressed, arrow keys nudge a
selection in Move mode, and a rectangular bed takes width and length.

**No figure sharper than its evidence.** The land equivalent ratio is a band built from the
per-planting published bands, harvests read "about 60% of full yield" beside their published range,
and energy and money read to two significant figures. Electricity prices exist only for US states,
so a typed tariff and currency carry the economy block anywhere. Outside US dollars the installed
cost is typed too, since the cost benchmark on file is in 2020 US dollars. Each typed figure is
stamped `'user'` like a typed pH. The app is in English only, and it has no field validation against
a real garden.

## 25. Surroundings dim the light, and a place reports itself

**The surroundings answer dims the light every bed is judged by.** One table serves both the bed
light and the layout search (`crates/agv-agro/src/recommend/surroundings.rs`): a space shaded part of the day loses
three tenths of the open-sky light before any panel does, one in shade most of the day six tenths.
Both are this app's own reading of a three-answer question, declared unsourced on the sources step.
Every bed's under-array figures are dimmed by that share and the open-sky reference is left alone,
so the dimmed light carries the shade of the panels and the surroundings together. The daily light
minimums read its figures, the yield curve reads its shade, the layout search judges its candidates
on it, and the ranking re-runs when the answer changes. The design ceiling for shade-sensitive
crops and the layout search's shade budget read the bake's own share, the panels and anything
drawn, before the surroundings answer. The ceiling's source limits the shading caused by PV systems
(Record 6), and a fence isn't a panel. The light step says what was taken off, and that the ground
map shows the panels' shade alone. The search's shade budget is scaled by one minus the
surroundings share.

**A plant recorded wild only where winters are cold needs a cold winter.** Ramps, western wild
ginger and eastern teaberry carry `coldWinterOnly` on their recorded ranges (Chamberlain et al.
2014, FEIS, WCVP), and a gate refuses them where the coldest month averages above 7.2 C, the top of
the chilling band and the figure the chilling-hours metric counts under. Their cool-perennial
envelope is met every month at a highland tropical site, and the hardiness gate asks only whether
winter is too cold. The gate runs last, so a desert July still refuses ramps on the envelope, and
the winter is named only where the envelope would have admitted the plant anyway. The place step's
verdict counts these under "colder winters".

**A weak climate fit holds a crop back on its own.** The score is a weighted sum, so on its own it
would let light and soil outvote a climate fit of 0.05 and carry a crop to Recommended. Liebig's law
sets both the gate and the verdict: the row reads Limited and names the limb of the envelope that
limits the crop. Where crops tie on score, the ones whose light threshold was measured come before
the class-level inferences, and the tie note says so.

**A place says how it grows.** Under the frost sentence on the place step, two sentences from
figures the app already has: how much of the catalog passes the climate gate, graded most, about
half or few, with the count and what the rest would need, and rain against what a garden would use,
from the FAO-56 balance. Light isn't in it, because light is a fact about a bed. The starting array
faces south, so when a place resolves south of the equator, an array still facing due south or due
north, the two starting directions, is turned to face the equator, and an array added there starts
out facing it. An array somebody pointed by hand keeps its direction.

**Eight more staples.** Pearl millet, grain sorghum, mung bean, teff, olive, avocado, arabica coffee
and dessert banana, transcribed from their FAO ECOCROP sheets at Tier C like the other tropical
rows. Olive carries a chill figure of 150 hours, cited to De Melo-Abreu et al. 2004 and Sahli et al.
2012.

**Where a service has no answer.** Where the weather service names no zone, the clock is the nearest
tzdb zone to the point, inside the country the geocoder named where it named one: tzdb holds one
point for all of India, so without the country the nearest point to Mumbai is Karachi's. The place
step says which basis the clock has. Where SoilGrids answers nothing at the point, as at the center
of nearly every town, a ring of four points three kilometers out is asked one point at a time, the
walk stops at the first plausible reading, and the reading says how far away it was taken. A
request that gets no answer is another case. At the point the ring isn't asked, at a ring point the
walk ends there, and either way the soil is the assumed loam, marked as out of reach. That keeps a
lookup to five calls at most, against ISRIC's fair-use limit of five a minute. The rainy-season
sentence names every run of wet months, so Nairobi's two rains are both named, and a sowing window
spanning the year reads "any time of year". The store's lookup carries a token and drops an answer
that lands after a later lookup began, so two lookups in flight can't leave one town's ground under
another's weather.

## 26. Houses and trees shade the bake

A flat surroundings share is wrong in sign and in season. A house north of the beds shades nothing
in the northern hemisphere and would still cost them a third of their light, and a house south of
them shades in winter and little while crops are in the ground: at Amherst a 6 m eave throws 13 m at
noon in December and 2 m in June, where a flat share takes 30% off June. So what stands around a
garden is drawn on the ground, and the bake shades with it.

**What is drawn.** Two kinds of obstruction, each a box. A house is an opaque ground rectangle with
a wall height. A tree is a crown box between a canopy base height and a top, on a trunk the bake
ignores, with one transmittance in leaf, another leafless, and a switch for a tree that keeps its
leaves. A box may stand anywhere on the scene's 240 m ground, inside the boundary or outside it,
because the building that shades a garden is mostly next door. Both are added from the ground step
beside the surroundings question, then moved in Move mode the way a bed is, corner-dragged as a
rectangle (Record 22), nudged with arrow keys, or typed as a center, two sides, heights and a turn.
The defaults are this app's own: a house 10 by 8 m and 6 m to the eaves, 2 m outside the boundary on
the equator-facing side so its shadow crosses the plot when the sun is low, and a crown 5 by 5 m
from 2 m up to 7 m, deciduous, 8 m east of it.

**How the bake sees it.** A house becomes five quads, the top and four walls (`houseQuads` in
`src/sim/obstruction.ts`), appended to the list the panels already travel in, which is typed as four
corners and nothing else (`Occluder`). All three kernels, the CPU reference, the Rust one it is held
to and the WebGL2 ray-quad loop, already treat a panel as opaque, so a house needs no new physics.
Beam, diffuse and sky-view factor share one visibility test, so a wall darkens all three at once.
The open-sky reference stays the closed form over no occluders: a house's shade lands in the
under-array layer, the shade ratio compounds house and panels, and the shade budget checks the
crop's total shade against its tolerance. The layout search sees a house because it reads the baked
raster.

A crown's transmittance is the one new thing in the kernels. Every quad may carry one, a blocked
sample keeps the smallest transmittance among the quads that block it, and a ray through both faces
of one crown counts once. A crown is six faces carrying the tree's pair. Panels and house faces
carry 0, so the min rule collapses to the opaque test wherever every quad is opaque.

**When a crown is in leaf.** The bake accumulates by month, so the leafless season is a set of
months. A deciduous crown is in leaf where the Growing Season Index of Jolly, Nemani and Running
2005 (`src/sim/phenology.ts`) averages above 0.5. The index is the product of three daily
indicators, each running 0 to 1: the day's minimum temperature, 0 at -2 C and 1 at 5 C, its vapor
pressure deficit, 1 at 900 Pa and 0 at 4100 Pa, and its day length, 0 at 10 hours and 1 at 11, from
the declination the solar geometry already carries. A drawn tree holds the deficit term at 1,
because the paper takes dry air as a surrogate for soil water that natural vegetation can't reach,
and a garden tree stands where the beds are watered. A month is in leaf where the index's 21-day
mean, centered on each day so the paper's rule gains no added lag, passes 0.5 on the month's 15th.
Each month's light takes the crown's in-leaf figure or its bare one, and the annual is the sum of
the months. The sky-view factor and the time windows read the in-leaf figure whatever the month, a
declared approximation, since the one window shipped is the growing season. All three backends carry
the seasonal pair, and a bake with no crown in it runs the opaque test alone.

**What it replaces.** With no house and no tree, the surroundings share of Record 25 applies. Once
one is drawn the share applies nowhere, the drawn geometry being the answer: every reader goes
through `answersInForce`, so the bed light, the layout search and the shade budget agree. The
question is disabled with a sentence saying why, the light step's note names what was drawn, and the
plan card says so. The question stays for anyone who won't draw, and the share table keeps its
unsourced claim. A house keeps beds and rows out: the layout search places neither inside one, and a
hand placement that overlaps gets a sentence on the check step, with drags never blocked. A tree
restricts no placement: a bed may stand under a crown.

**A typed figure.** Beside the three answers, a grower who knows how much shade the space gets can
type it as the share of full sun lost over the growing season, and the figure stands in for the
answers while it's set. It works like the answers: it dims every bed's light before the ranking
reads it, and the design ceiling never reads it. A drawn house or tree sets it aside the way it
sets the answers aside.

**Where it lives.** `GardenPlot.obstructions` (schema 5) holds both kinds in one list, and it's
empty for every garden saved at schema 4 and for the three shipped examples. A house needs four
corners and a positive height, and a tree needs a crown above its base and two figures between 0
and 1. `lightGeometryKey` and the worker's memo key both carry the list, so a moved or altered box
re-bakes by itself. `HouseMesh` and `TreeMesh` draw the boxes the bake shades with (Record 14.5), a
house casting the scene's live shadow like a panel, and a crown's opacity is one minus the
transmittance the bake applies in the month the scene clock shows, dithered to that density because
a shadow map casts all or nothing.

**The figures and their sources.** A house has no figure. A tree's defaults, editable on its card
with the source beside them, are 0.033 in leaf and 0.46 leafless, the midpoints of Konarska et al.
2014's five street trees in Göteborg, at 1.3 to 5.3 percent foliated and 40.2 to 51.9 percent
defoliated. Heisler 1986 cross-checks them: a mid-sized sugar maple cut the irradiance on a wall in
its shade by about 80% in leaf and nearly 40% leafless, a wall figure that also counts sky and
reflected light. Canham et al. 1994 is the closed-canopy comparison, under 2% of full sun beneath
beech and hemlock and over 5% beneath red oak and ash. The figures are direct-beam transmissivity
applied to beam, diffuse and sky view alike through a solid box, which the entries' caveats say.
Three readings of the index are this app's own and the card says so: the 15th standing for the whole
month, the 21-day mean centered on each day, and the deficit term held at its moist value.

A compass in the view's bottom-right corner, and in the top bar on a phone, turns with the camera,
and on a touch screen a tap within 24 screen px of a bed's projected footprint selects the nearest
bed, measured on the screen so a tap on a bed's floating label selects the bed under it.

## 27. The interface is set in Ubuntu Sans

The interface and its figures are set in Ubuntu Sans and Ubuntu Sans Mono, the faces Ubuntu 24.04
ships, so screenshots from a Mac, a Windows laptop and a phone read as one product. The files are
served from this origin under the Ubuntu Font Licence (`public/fonts/`), the same stance the
rendered docs take on third-party requests. The latin subset is preloaded, and latin-ext loads only
where a source's author needs it. Bed names in the view are drawn onto their textures once the face
has loaded (`BedLabel.tsx`). The classic Ubuntu face was passed over for its missing 600 weight.

## 28. Rain follows the array's plan geometry

The share of rain a bed loses to the panels and the water the panels' drip lines bring it are
computed from the array's plan geometry (`src/recommend/rain.ts`), because the bed's solar relative
shade ratio stands for neither. A fixed row keeps its tilt and drips from its low edge. A tracker is
taken at rest in rain, as it's parked at night. On a level axis it lies flat and sheds to both long
edges, half each. On a sloped axis it's level across its row and still slopes along its axis, so
each module sheds all its rain off its low end. Rotating a tracker out of the rain, Elamri's remedy,
is a schedule no tracker here runs, and a note says so.

**The rose and the projection.** The weather record carries the direction the wind blows from
(`windDirectionDeg`, from Open-Meteo, NASA POWER, PVGIS and NSRDB alike). The rain field, the rain
reaching each ground cell as a multiple of open ground, runs on the site's rain-hour wind rose:
twelve 30 degree bins, each weighted by the rain that fell with the wind from it and carrying that
rain's mean speed. A record with no direction falls back to the equal twelve-way rose at the
rain-hour mean, a special case of the same model. Each panel is projected to the ground along each
bin's rain, every corner by its own height times the rain's angle off vertical (Elamri et al. 2018
Eq. 1: tan αR is the wind speed over a raindrop's fall speed). The projected quad is the panel's
rain shadow in that bin and its area is the panel's catchment, their Eq. 4 in geometric form: a row
facing the rain intercepts more than its plan area, one turned from it less, and a tilted row's high
edge throws further. The panel's mid-height wind carries every corner, a declared approximation
within about 13 percent of an integrated lagged fall for a row 2.5 to 5 m up.

**The rain's own drops.** The field sizes its drops from the hourly rain rate through Best 1950's
distribution (its Eq. 3) and reads their fall speed from Gunn and Kinzer 1949. Best's distribution
is the water held in the air, and the rain reaching the ground weights every size by its own fall
speed, so the field builds that flux-weighted distribution, splits it into three equal thirds and
gives each third the harmonic mean of its own fall speeds, 3.3, 5.5 and 6.9 m/s at 2 mm/h. Three
thirds carry the mean shift exactly, and five would cut the edge-step error by about two points for
seventy percent more quads. The wind-speed spread inside a 30 degree bin is the larger unresolved
source. Each third projects its own shadow, so a shadow's downwind edge is soft.

**The drip strip.** 0.2 m wide in still air, moved downwind by the drift. The width is this app's
own derivation from Elamri et al. 2018 Eq. 5, since the paper gives no landing width: the runoff
film leaves the low edge at under 0.2 m/s at a Manning n of 0.01 on glass, so from a garden-height
edge the drops land within a hand's width of the edge's vertical. Elamri et al.'s own 20 cm is the
width of the outlet along the edge. Below 5 degrees of tilt about 90 percent of a 1 m module's water
leaves through 20 cm of it. That figure says how concentrated a flat panel's strip is, and the
tracker note carries it. The drift is computed for a 3.8 mm drop, the mass mode of the drops the
paper measured leaving a panel edge, with its fall speed read off Gunn and Kinzer's Table 2,
integrated from rest under quadratic drag along the drop's velocity relative to the wind, through
the site's own wind profile: 0.059 m at 1 m/s, 0.24 m at 3, 0.69 m at 6. Gunn and Kinzer measured
their largest drops reaching terminal speed only after about 12 m, and Wang and Pruppacher 1977 put
the fall to 99 percent of terminal at 9.5 m for a 2 mm drop and 14 m for a 4 mm one, and a test
checks the drip's fall from rest against those distances.

**The wind's height.** The NSRDB's wind is MERRA-2's 2 m surface wind where every other source
reports 10 m. NREL's own NSRDB builder documents `wind_speed` as "Wind speed at 2 meters above the
surface", computed from MERRA-2's U2M and V2M. An NSRDB typical year matches MERRA-2's own 2 m wind
hour by hour at a correlation of 0.994, so the record is scaled up to 10 m at ingest by the same
FAO-56 profile that ET0 uses to bring 10 m wind down to 2 m. Over cells the reanalysis treats as
forest, that 2 m wind runs near zero, Amherst averaging 0.16 m/s with 4,649 of 8,760 hours at
exactly 0 where PVGIS reads 2.1 m/s at the same point, so a year whose mean falls under 1 m/s takes
FAO-56's own default of 2 m/s and says so on its label.

**What a bed keeps.** A plain bed keeps half of the water its strip brings, and a bed with a basin
or swale along the strip keeps four fifths, both declared modeling assumptions with Elamri et al.'s
event 07 as the nearest anchor: the top meter under the drip edge held 6.7 of the 24.0 mm that
landed on it. A flat tracker's half to each long edge is the expected value over an unknown lean,
since the paper says a nominally flat panel sends all of it to one outlet, so the notes say the
strip is either twice what the field draws or nothing. Whether a bed catches a strip is the
geometry's answer, and the bed's own switch adds the basin. The ground overlay carries the field as
a channel, and every bed's water panel names the row that drips on it and the side it drips along,
or says the row sheds across the bed where its modules shed off their low ends. In the layout search
the water term is the balance's own deficit saving on the placed beds, unweighted by the site's
water limitation, which canceled it at both sites measured, and each bed slides onto a strip within
the room its light band leaves it, where the balance says its plants would go short less
(Record 10c).

**What it costs, and where the numbers live.** The field is built only where it's looked at, the
rain channel, the water panel and a bed's panel. Its cell coarsens past 3,000 m² of extent, 0.2 m at
a hectare, with the strip never narrower than a cell so no water is lost to the grid, and its margin
comes from the rose's own largest drift, so a tall row's runoff is never dropped off the edge. The
field costs 6 to 7 ms on the starting plot. Every number it takes from a paper lives in
`src/recommend/rain-sources.ts` with its citation, its locator and the sentence the bibliography
uses for it, and a test holds the three together, alongside tests of Eq. 4's catchment identity,
Best's round trip and Lacy's 4.5 m/s mean fall speed. Elamri et al. give their anemometer's height
and their collectors' readings only in figures, so the model is compared with their rig and no
parameter is fitted to it. Blocken and Carmeliet 2004 carry the same physics from Lacy's relation,
which ISO 15927-3 codifies. They define the flux-weighted distribution the field uses, and they
recommend Gunn and Kinzer's own drag coefficients over sphere formulas. The drip's drag is matched
to those coefficients.

## 29. Short days gate a short-day crop

A crop whose flowering, or whose harvested root or tuber, starts only once days shorten has to reach
that point and then a harvest before the fall freeze. `photoperiodGate` in
`crates/agv-agro/src/stages/climate.rs` finds the first day past midsummer (June 21 in the north,
December 21 in the south) that starts a run of days shorter than the crop's critical length, a run
that lasts the crop's days to a first harvest. It adds those days, and refuses the crop when that
lands after the site's first fall freeze at the chosen percentile. A crop with no day-length figures
passes, and so does a frost-free site whose days get short enough. Where days never stay that short
for the crop's days to a harvest, the crop is refused, frost or not.

**Winged bean is the one crop gated.** UF/IFAS HS561 says most varieties "need short days to
initiate flowering", and NRC 1981 says good harvests come in south Florida "but almost nowhere else
in the continental United States". Each figure rests on one source and one step of arithmetic:
- **12.75 hours.** Tribhuvan et al. 2026 sowed 81 accessions over three years at one site. Plants
  under natural days of 11.5 to 12.5 hours flowered, and 76 of the 81 didn't flower under days of
  13.0 to 14.2 hours. The critical length lies between, and the gate takes the midpoint.
- **70.5 days.** Nakamura and Abe 1989 sowed into days shorter than 12 hours at 24°N. UPS-31 first
  flowered 57 days after germination, and green pods were picked 12 to 15 days after flowering, so
  the figure is 57 days plus the 13.5-day midpoint. The count starts at germination, so for a
  plant already growing when days shorten it overstates the wait, and the gate errs toward
  refusing.

At Amherst, 42.4°N, days get shorter than 12.75 hours on September 8, and a first green pod would
come in mid-November, after the frost, so the gate refuses winged bean there. A frost-free South
Florida site keeps it.

**The day length.** `dayLengthHours` in `src/sim/phenology.ts` is the geometric day, with no
refraction and no twilight. Tribhuvan et al. give natural day lengths, a few minutes from the
geometric day. Nakamura and Abe's photoperiods include civil twilight, about an hour more, and the
gate takes only their day counts.

**The calendar.** A short-day crop's first harvest is the later of two days, both counted from its
sowing: its days to maturity, and its short-day date. That's the first run of days shorter than
its critical length, at or after the sowing, that lasts its days to a harvest, plus those days.
Sown in spring, it waits for autumn's run. Sown inside a run that lasts, it counts from the
sowing. The gate and the calendar share one function, `shortDaysFrom`, so a crop the gate admits
gets a harvest date before the frost, and every such date names its day-length sources. Where the
gate refuses the crop, its calendar gives no dates and carries the gate's own sentence.

**What stays ungated.**
- Roselle. One experiment stands behind every later figure: McClelland 1924, at the Porto Rico
  station, grew seedlings under an 11-hour day and a 13⅓-hour day. The short-day plants "showed
  buds at 4 weeks after planting", carried large red fruits at 10 weeks and seed at 14, and the
  long-day plants showed no sign of a flower in five and a half months. Crane 1949 reads that as
  a 13-hour threshold, and the extension sheets say 12. The ten weeks count from seed sown into
  short days, so for a plant already grown they overstate the wait, and the retail cultivar
  overturns them: Thai Red, transplanted in June in southern New Jersey, budded in early
  September under days longer than 13 hours (Rutgers, SARE ONE11-151), a month ahead of the
  types the Rutgers sheet grew, which flower from late September and set no fruit outdoors
  there. One critical length can't stand for both, so roselle stays ungated. Calyces are ready
  "two weeks after flowering" (UF/IFAS HS1517), the one roselle figure its sources agree on.
- Jicama. Zinsou and Venthou-Dumaine 1988 put tuber bulking in Guadeloupe under "day length
  inferior to 12 hours", and Paull, Chen and Fukuda 1988 found in Hawaii that "Tuberous root
  development was initiated by decreasing day length at time of planting", with the critical
  length at 11 to 12 hours. Both spans to a harvest are for seed sown into short days: Zinsou's
  cycle "not longer than 5 months", and Paull's plantings, every one of them "harvested 5 months
  after planting", with September to October the planting dates that filled that span. A plant
  sown in spring and grown large before the days shorten bulks faster, and no source says by how
  much, so a gate built on five months would date a south Florida harvest in late February, where
  UF/IFAS HS615 has roots five to nine months after a spring sowing, and refuse jicama at every
  site with a fall frost. Its row's season length refuses it where the warm season is short.
- Oca. NRC 1989 says the common Andean types need days "shorter than 12 hours to initiate tuber
  formation", and the New Zealand lines it calls "apparently unrestricted by daylength" are
  measured at about 12 hours by the seller that grows them, who knows no day-neutral oca. No
  source of the catalog's classes gives the days from short days to a harvest, and oca's tubers
  are dug after the frost has killed the tops, which the gate's rule, a harvest before the first
  freeze, can't say. Its row's season length refuses it where the season is short.
- Pigeon pea and lablab. NRCS names a day-neutral pigeon pea, 'Amarillo', and CTAHR says of lablab
  that "Both short-day and long-day varieties are known".
- Soybean, sorghum, upland rice and sesame. Seed sold at a latitude is bred or matched for it,
  which makes this a cultivar matter.
- Long-day responses, onion bulbing and spinach or cilantro bolting, belong to the calendar.

**Not modeled.** Temperature holds winged bean back as well. NRC 1981: "Continuous day
temperatures higher than 32°C or lower than 18°C inhibit flowering even under otherwise suitable
short-day conditions." The gate reads day length alone, so it's lenient where an autumn turns cool
before the frost.

## 30. The catalog's soil pH ranges come from ECOCROP

A crop's soil pH trapezoid came from one of two places: a range transcribed from an FAO ECOCROP
data sheet, which 50 rows carry, or the catalog's default of 5, 6, 7.2 and 8, which the other 214
carried. The default made most of the catalog indifferent to soil, so a typed pH moved few verdicts
and said nothing about the crop. A row with no range of its own now reads ECOCROP's four cutoffs,
the absolute and optimal minimum and maximum, from the copy of ECOCROP's parameter table that the
Recocrop R package ships. A crop is matched by botanical name: its binomial, then a catalog synonym,
then a hand map for renamed taxa and for the species ECOCROP splits into varieties, where the
catalog's crop is one variety (dent maize for grain corn, the garden beet, the western radish).
`docs/ecocrop-ph.json` records each match, its route and its four values, and
`scripts/generate-ecocrop.mjs` writes the table the catalog reads from it. 170 rows read ECOCROP,
50 keep their own transcription, and 44 keep the default: the crops ECOCROP doesn't hold, the ones
it holds only a genus neighbor of, and the Brassica rapa types it doesn't split out.

**A row's own range wins.** Six transcriptions differ from Recocrop's copy by more than half a
unit at a cutoff (lowbush blueberry and cranberry on purpose, moringa, finger millet, avocado and
vanilla from FAO's online sheets), and each stands until the sheet is read again.

**What moved.** On the test fixture in open sun at a typed pH of 6.5, one crop of 264 changed its
verdict: arugula, whose ECOCROP row (Eruca sativa) runs 7 to 8.5, a span narrow enough for the
soil stage to read as physiology. Garden arugula grows nearer neutral, so its row carries UT
Extension's 6 to 6.8 as its own optimum, and the counts stand. ECOCROP starts the optimum of 83
crops at pH 5.5, where blueberry's ends, so the compatibility rule now reads two optimum bands
that meet at one pH as sharing no band (record 10b), and 33 crops share blueberry's.

## 31. A crop's kilograms come from published full-sun yields

A harvest was a share of full yield and nothing more: the yield curves give a relative figure, and
the kilogram field of every estimate stayed empty. A crop now carries a full-sun yield per square
meter where a published figure exists for it, and the estimate multiplies its relative band by that
figure's interval, lower by lower and upper by upper, into a kilogram band. A surveyed statistic,
USDA NASS's yield per acre or FAOSTAT's kilograms per hectare, is Tier A. A published guidance
figure is Tier B: a state extension planting guide's approximate yield per 10 ft of row with the
between-row spacing printed beside it, a crop profile's pounds per acre, a handbook entry's tons per
hectare, a field trial's yield. Each figure is read from the source's own text, the row's words are
a quote in the ledger with a receipt, and the conversion to kilograms per square meter happens in
one generator and nowhere else: a per-row figure by the spacing the same table prints (or the
catalog's between-row spacing, recorded as such), a per-plant figure by the table's own density, a
per-area figure by the area. A few figures are dry leaf or seed weights, all their sources print.
Where the page should say so, every figure of the crop carries a `basis` field, `dried leaf` or
`seed`, and the crop's kilograms on the page say it.

**A crop's band runs from its lowest figure to its highest.** Sources disagree, and the spread
between them is the band's width. A crop with one figure has no spread of its own, so its band is
that figure plus or minus the median half-width over the midpoint among the crops with two or more
figures, this app's own allowance, named in the crop's derivation. The kilogram band keeps the
relative band's confidence, is labeled a range, adds the full-sun spread as a term of its own, and
names the widest term. A crop with no figure shows no kilograms.
`docs/crop-yields.json` records each figure, its source and its locator, and
`scripts/generate-yields.mjs` writes the table the catalog reads from it.

## 32. A tracker can stand edge-on to the sun for part of the day

"Single axis, crop-favoring hours" is a level single-axis tracker, its axis along its rows, that
follows the sun between two solar hours and turns edge-on to it for the rest of the day, as far as
its stop allows. Edge-on, the panels lie parallel to the sun's rays, and its direct light passes
between them to the beds. The setting takes the place of "Agro optimized", which followed the sun
to its stop with no backtracking and read its rotation off a north-south axis whichever way the
rows ran. It also stored a ground light target that nothing read.

**The hours.** The default is the controlled tracking of Valle et al. 2017
(`valle2017-controlled-tracking`, p. 1496, section 2.2): "The CT mode was achieved by moving PVPs
parallel to sunrays (90° away from the position of PVPs in ST mode), excepting from 11 a.m. to
3 p.m. (solar time) when control of PVPs shifted to solar tracking for 4 h". The menu holds two
more schedules, which rest on no source: "Mornings until 10" turns edge-on until 10 and follows
the sun from then on, and "All day" turns edge-on from sunrise to sunset. A design stores the two
solar hours the panels track between (11 and 15, 10 and 24, or 12 and 12), and they track while the
solar time is at or past the first and before the second.

**The pose.** θ is the rotation about the axis that faces the sun squarely, as "Single axis,
horizontal" computes it.

- In tracking hours the pose is that mode's own: θ, turned back by backtracking where it's on, then
  held at the stop. Both modes run the same code (`trackerRotationDeg` in `src/sim/geometry.ts`,
  `tracker_rotation_deg` in `crates/agv-sim/src/geometry.rs`).
- In edge-on hours the pose is θ - 90° sign(θ), the edge-on pose nearer level, then held at the
  stop, with no backtracking. The stop binds while the sun stands within 90 degrees less the stop
  of overhead, measured across the rows. The panel then holds the stop on the side away from the
  sun, and the sun grazes its face. On north-south rows at RAREC's latitude at midsummer, a 60
  degree stop binds from 9:51 to 14:09 solar time. On "All day" that's 4.3 of the day's 14.8
  hours, and at noon the panel catches 48 percent of the direct beam a panel facing the sun would.
  On the default hours the panels follow the sun from 11, so the stop binds from 9:51 to 11:00
  only, and the panel catches up to 26 percent.

**Solar time comes from the sun's direction.** The beam bake poses trackers once per sun-direction
bin, so the pose is a function of where the sun stands at the site and of nothing else. With the
sun at s = (cos el sin az, cos el cos az, sin el) in east, north and up, at latitude φ, the hour
angle is h = atan2(-s_E, s_U cos φ - s_N sin φ) and the solar time is 12 + h/15 hours.
`solarTimeHours` and `solar_time_hours` are that one function in each language, and the bake, the
PV chain and the 3D view all pose through it. Read back off the sun's position at every hour of a
year, at a northern and a southern site, it meets the hour angle the sun-position code reports
within 1e-12 hours. A switch between the two poses is as sharp as the model's steps. The light check
gives every sun in a bin, 2 degrees of elevation by 2 of azimuth, the pose of the bin's mean
direction, and the sun crosses a bin in under 13 minutes. The PV chain poses once for each weather
hour, at the sun of the moment that hour's irradiance stands for.

**The trade at RAREC 2024.** `bun scripts/rarec-2024.mjs --law=st,ct --limit=60` bakes the Rutgers
trial's plot (three north-south rows 10.36 m apart on an axis 2.44 m up, a 60 degree stop,
backtracking on, Open-Meteo's historical weather for 2024) under plain tracking and under the
default hours, on its 2.09 m rows and its 4.19 m rows. A bed's light is its season's, June 10 to
October 18, as a percent of the open field's 5,347 mol/m2, with the west and east beds averaged. The
electricity is the PV chain's over the whole year, as a percent of what the same rows make under
plain tracking.

| Bed, ft from the central row | 2.09 m rows, tracking | 2.09 m rows, default hours | 4.19 m rows, tracking | 4.19 m rows, default hours |
|---|---|---|---|---|
| 6.75 | 72.6 | 89.7 | 48.6 | 73.7 |
| 12.25 | 82.4 | 96.6 | 67.1 | 90.3 |
| 17.25 | 85.0 | 97.7 | 71.7 | 93.9 |
| 22.25 | 82.2 | 96.4 | 66.7 | 89.7 |
| 27.25 | 73.2 | 89.7 | 50.0 | 74.0 |
| All ten beds | 79.1 | 94.0 | 60.8 | 84.3 |
| The year's electricity, percent of tracking's | 100.0 | 52.5 | 100.0 | 55.1 |

Every bed gains light, and the electricity falls by 47 and 45 percent. The ten beds' light rises by
19 percent on the narrow rows and 39 percent on the wide ones. Valle et al., whose light at the crop
is ray-traced and checked against sensors, report that controlled tracking "resulted in a
substantially higher fraction of transmitted radiation by about 30% compared to ST" (p. 1498,
section 3.2.1), on strips 1.98 m wide and 6.4 m apart with a 50 degree stop, a ground cover ratio
between the two here.

A row's two sides differ under the default hours, which the averages don't show. The panels follow
the sun from one hour before solar noon to three after it, so a tracking panel's shadow falls east
of its row for three of the four hours. On the 2.09 m rows the beds 2 m west of a row read 97.2 and
97.3 percent, and the beds 2 m east of one read 82.2 and 82.1.

The menu's two other schedules, run with `--law=ct --limit=60 --hours=10-24` and with
`--hours=12-12`, fall to either side of the default. Each row gives the ten beds' light as a
percent of the open field's, and the year's electricity as a percent of what tracking made in the
first run.

| Hours | 2.09 m rows, light | 2.09 m rows, electricity | 4.19 m rows, light | 4.19 m rows, electricity |
|---|---|---|---|---|
| Tracking | 79.1 | 100.0 | 60.8 | 100.0 |
| "Mornings until 10" | 86.9 | 75.7 | 73.0 | 77.0 |
| "Before 11 and after 3" | 94.0 | 52.5 | 84.3 | 55.1 |
| "All day" | 97.6 | 27.5 | 95.6 | 28.3 |

**The sky half is cast in 18 poses.** Record 5b gives the method: each tracking array's swing is cut
into 18 equal steps, and each hour's sky is cast against the panels in the pose of its step. The
tables above use it. Against a single pose at the year's highest sun, posing the sky moves a bed's
season light on the default hours by +0.2 to +2.7 percent on the 2.09 m rows and by +1.1 to +6.2
percent on the 4.19 m rows, and the ten beds' mean by +1.0 and +2.7 percent. The beds 2 m west of a
row gain the most. Under plain tracking it moves a bed by -1.9 to -0.1 percent on the 2.09 m rows
and by -2.5 to +0.7 percent on the 4.19 m rows, the ten beds' mean by -1.3 and -1.2 percent. A panel
facing the sun intercepts the bright sky around it, which a panel close to level, as at the year's
highest sun, lets through.

On "All day" the panels face west all morning and east all afternoon. A single pose at RAREC's
highest hourly sun, 27 minutes after solar noon, faces them east all year, and there the beds 2 m
east of a row read 6 and 9 percent more light than their twins 2 m west of one. Cast in 18 poses,
the twins read within 0.1 percent of each other, and the ten beds' mean rises by 1.8 and 2.8
percent.

**Saved designs.** The schema is 7. A design saved on "Agro optimized" loads on the new setting
with the default hours, its old stop and its axis along its rows. Backtracking stays off, as the
old setting ran. Every other design loads as it was saved.

## 33. A crop is judged on the light at its own height

The light under an array changes with height. Right under a row it falls on the way up, because the
panels fill more of the sky a leaf can see. Between the rows it rises, because the panels stand
lower in the sky of a leaf that's higher up. The ground's figure is the light a seedling gets, and a
tomato's leaves stand a meter above it.

**What the bake reads.** The light check reads the ground and four level planes, at 0.5, 1, 1.5 and
2 m, in the same pass over the sun and the sky. The planes cover the rectangle around the beds, in
the ground's own squares. Where a row's low edge stands under 2 m, a plane at that edge joins the
four. Each month's light at a crop's height lies on the straight line between the planes above and
below it, and a crop taller than 2 m reads the 2 m plane.

On a large plot the planes together hold no more squares than the largest ground map, so where the
rectangle around the beds is over about 3,000 m2 their squares are wider than the ground's. At twice
the width a bed's season light moves by 0.1 points of the open sky on average beside fixed rows and
by 0.3 under a tracker, and by 2.6 and 4 at most.

**A crop's height** is its typical height in the catalog, on top of the bed's soil. Trees and shrubs
keep their height from year to year, so they're read at all of it. Everything else grows up from the
soil each season and is read at three quarters of its height. A top that climbs evenly from June to
the start of August and stands through September gets the light of that height, over the season, to
within a point of the open sky's. Where the climb runs through August it can be 3 points off.

**Under a row.** The app takes a plant under the panels to be no taller than their low edge. From
that edge up, the part of each square that lies under a row keeps the light at the edge, and the
rest keeps its own. A bed 1.2 m wide that lies across a row's edge reads within 0.3 points of a run
on squares a quarter as wide beside fixed rows, and within 0.5 under a tracker.

**What stays at the ground:** the map, "Light in each bed" with its word for each bed and a bed's
table of months, the layout search's shade budget, light figures and bed places, a bed's water
balance and the Massachusetts test, which is written for the land under and around the panels. The
search's count of beds with enough light for at least one crop judges each crop at its own height.

**What it changes.** On three north-south tracker rows 10.36 m apart, at the Rutgers trial's
geometry (Decision Record 32), the ten beds' season light in percent of the open field's:

| Bed, ft from the central row | 2.09 m rows, ground | 2.09 m rows, 1 m up | 4.19 m rows, ground | 4.19 m rows, 1 m up |
|---|---|---|---|---|
| 6.75 | 72.6 | 75.2 | 48.6 | 49.4 |
| 12.25 | 82.4 | 88.6 | 67.1 | 75.4 |
| 17.25 | 85.0 | 91.1 | 71.7 | 80.2 |
| 22.25 | 82.2 | 88.1 | 66.7 | 74.4 |
| 27.25 | 73.2 | 75.6 | 50.0 | 50.0 |
| All ten beds | 79.1 | 83.7 | 60.8 | 65.9 |

`bun scripts/rarec-2024.mjs --law=st --limit=60 --height=1` prints the columns at 1 m. The beds in
the middle of the aisle gain the most. The ones 2 m from a row stand partly under the wide panels
while those lie flat, so they gain little or nothing.

**Checks.** Light that passes between the rows crosses every level plane below them, so in the
middle of a field of long rows its mean across one row spacing can't depend on the height. On 21
fixed rows 120 m long, 2 m wide and 6 m apart, tilted 25 degrees with their low edge 3 m up, in the
Rutgers site's typical year, that mean reads 61.3 to 61.8 percent of the open sky on every plane
from the ground to 2 m, and under trackers of that size with a 55 degree stop and their axis 3.5 m
up 56.1 to 56.5. Three fixed rows 12 m long let light in past their ends, and there it falls from 68
to 63 percent between the ground and 2 m. The graphics card and the CPU give the same light on every
plane to 0.1 percent.
`docs/VALIDATION.md` compares the reading at 0.8 m with sensors under a tomato trial's panels.

**Limits.** One height stands for a crop's whole season. The leaves below its top get less light
than the top does, and the crop's own shade isn't counted. A bed's figure is the mean over its
cells, so a plant at the edge nearest a row gets less than the bed's mean. The light kept under a
row is mixed square by square, so a bed that ends right at a row's edge can read up to about 3
points off. Under a tracker the light is kept at the height of the panels' low edge at their
steepest, and the turning panels leave more room near the axis, so a tall crop there can read 3
points bright.
