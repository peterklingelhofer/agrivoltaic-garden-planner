//! The coarse light against the TypeScript driver's own numbers, and the claims the driver makes.
//!
//! `fixtures/coarse-light.json` is what the coarse driver in `src/sim/testkit.ts` answers on
//! `gap.test.ts`'s own fixture: the synthetic year from `buildYear()`, the `'nrel-spa'` sun for
//! `OBSERVER`, the DIRINT split that test applies, and `ARRAY`, plus three arrays that differ in
//! tilt and pitch, one of them flat, dumped from the TypeScript by running that test's setup. The
//! weather and the sun's path are in it whole, nothing downsampled.
//!
//! Parity first, each tolerance the tightest that passes: the sun's path, the infinite-row oracle,
//! the finite-run sky view factor, every tile, the memo, the two monthly additions. Then the
//! properties the TypeScript's comments claim, and the two daily readings the game adds

use std::sync::OnceLock;

use agv_sim::coarse::{
    daily_dli_under, daily_months, daily_open_dli, mean_sky_view_factor, sky_view_factor_for_run,
    CoarseLight, Run, RunPosition, TileArray, TileLight,
};
use agv_sim::solar::{pressure_from_elevation, spa_position, Observer};
use agv_sim::units::relative_shade_ratio;
use agv_sim::viewfactor::vf_ground_sky_2d_oracle;

/// Just enough JSON for the fixture, because the crate takes no dependencies, its tests included
#[derive(Debug)]
enum Json {
    Null,
    Number(f64),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn parse(text: &str) -> Self {
        let mut reader = Reader {
            bytes: text.as_bytes(),
            at: 0,
        };
        let value = reader.value();
        reader.space();
        assert_eq!(
            reader.at,
            reader.bytes.len(),
            "text after the fixture's end"
        );
        value
    }

    fn get(&self, key: &str) -> &Self {
        match self {
            Self::Object(fields) => fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
                .unwrap_or_else(|| panic!("the fixture has no {key}")),
            other => panic!("{key} read off {other:?}"),
        }
    }

    fn number(&self) -> f64 {
        match self {
            Self::Number(value) => *value,
            other => panic!("expected a number, read {other:?}"),
        }
    }

    fn list(&self) -> &[Self] {
        match self {
            Self::List(items) => items,
            other => panic!("expected a list, read {other:?}"),
        }
    }

    fn numbers(&self) -> Vec<f64> {
        self.list().iter().map(Self::number).collect()
    }

    /// A column the TypeScript held in a `Float32Array`, which must narrow back without loss
    fn singles(&self) -> Vec<f32> {
        self.numbers()
            .into_iter()
            .map(|value| {
                let single = value as f32;
                assert_eq!(f64::from(single), value, "{value} isn't a widened f32");
                single
            })
            .collect()
    }

    fn count(&self) -> usize {
        let value = self.number();
        assert!(
            value >= 0.0 && value.fract() == 0.0,
            "{value} isn't a count"
        );
        value as usize
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.space();
        let found = self.bytes.get(self.at) == Some(&byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn value(&mut self) -> Json {
        self.space();
        match self.bytes[self.at] {
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                if !self.eat(b'}') {
                    loop {
                        self.space();
                        let key = self.text();
                        assert!(self.eat(b':'), "no colon at byte {}", self.at);
                        fields.push((key, self.value()));
                        if self.eat(b'}') {
                            break;
                        }
                        assert!(self.eat(b','), "no comma at byte {}", self.at);
                    }
                }
                Json::Object(fields)
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                if !self.eat(b']') {
                    loop {
                        items.push(self.value());
                        if self.eat(b']') {
                            break;
                        }
                        assert!(self.eat(b','), "no comma at byte {}", self.at);
                    }
                }
                Json::List(items)
            }
            b'"' => panic!("the fixture carries no string values, only keys"),
            b'n' => {
                assert!(self.bytes[self.at..].starts_with(b"null"), "a bare word");
                self.at += 4;
                Json::Null
            }
            _ => {
                let start = self.at;
                while self
                    .bytes
                    .get(self.at)
                    .is_some_and(|b| matches!(b, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
                {
                    self.at += 1;
                }
                let digits = std::str::from_utf8(&self.bytes[start..self.at]).expect("ascii");
                // Rust's parse is correctly rounded, so a shortest-form number reads back to its bit
                Json::Number(
                    digits
                        .parse()
                        .unwrap_or_else(|_| panic!("{digits:?} isn't a number")),
                )
            }
        }
    }

    fn text(&mut self) -> String {
        assert_eq!(self.bytes[self.at], b'"', "no string at byte {}", self.at);
        let start = self.at + 1;
        let length = self.bytes[start..]
            .iter()
            .position(|&b| b == b'"')
            .expect("an unterminated string");
        let text = std::str::from_utf8(&self.bytes[start..start + length]).expect("utf-8");
        assert!(!text.contains('\\'), "the fixture's keys carry no escapes");
        self.at = start + length + 1;
        text.to_owned()
    }
}

/// The seven figures the TypeScript's `TileLight` carries, as it printed them
struct Printed {
    annual_dli_mol_m2_day: f64,
    open_sky_dli_mol_m2_day: f64,
    beam_dli_mol_m2_day: f64,
    diffuse_dli_mol_m2_day: f64,
    sky_view_factor: f64,
    shade_fraction: f64,
    monthly_dli_mol_m2_day: Vec<f64>,
}

struct Tile {
    array: Option<TileArray>,
    run: Run,
    printed: Printed,
}

/// The same year with its irradiance standing `irradiance_offset_ms` into each hour, and the three
/// tiles the TypeScript driver answers for it
struct Shifted {
    irradiance_offset_ms: f64,
    tiles: Vec<Tile>,
}

/// The fixture's own year stands at the start of each hour, as `buildYear()` builds it
const AT_THE_START: f64 = 0.0;

struct Fixture {
    observer: Observer,
    utc_millis: Vec<f64>,
    ghi_w_m2: Vec<f32>,
    dhi_w_m2: Vec<f32>,
    apparent_elevation_deg: Vec<f32>,
    azimuth_deg: Vec<f32>,
    tiles: Vec<Tile>,
    shifted: Shifted,
    /// A call the memo must answer from a configuration it holds, and the tile it holds it for
    repeats: Vec<(Option<TileArray>, Run, usize)>,
    distinct_configurations: usize,
    sky_view_factor_for_run: Vec<(TileArray, RunPosition, usize, f64)>,
    oracle: Vec<(TileArray, usize, Vec<f32>)>,
}

fn tile_array(json: &Json) -> Option<TileArray> {
    if matches!(json, Json::Null) {
        return None;
    }
    Some(TileArray {
        collector_width_m: json.get("collectorWidthM").number(),
        pitch_m: json.get("pitchM").number(),
        tilt_deg: json.get("tiltDeg").number(),
        clearance_height_m: json.get("clearanceHeightM").number(),
        row_azimuth_deg: json.get("rowAzimuthDeg").number(),
        surface_azimuth_deg: json.get("surfaceAzimuthDeg").number(),
        transmittance: json.get("transmittance").number(),
    })
}

fn run_of(json: &Json) -> Run {
    if matches!(json, Json::Null) {
        Run::Infinite
    } else {
        Run::At(RunPosition {
            length: json.get("length").count(),
            index: json.get("index").count(),
        })
    }
}

fn tile_of(tile: &Json) -> Tile {
    let light = tile.get("light");
    Tile {
        array: tile_array(tile.get("array")),
        run: run_of(tile.get("run")),
        printed: Printed {
            annual_dli_mol_m2_day: light.get("annualDliMolM2Day").number(),
            open_sky_dli_mol_m2_day: light.get("openSkyDliMolM2Day").number(),
            beam_dli_mol_m2_day: light.get("beamDliMolM2Day").number(),
            diffuse_dli_mol_m2_day: light.get("diffuseDliMolM2Day").number(),
            sky_view_factor: light.get("skyViewFactor").number(),
            shade_fraction: light.get("shadeFraction").number(),
            monthly_dli_mol_m2_day: light.get("monthlyDliMolM2Day").numbers(),
        },
    }
}

fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let json = Json::parse(include_str!("fixtures/coarse-light.json"));
        let observer = json.get("observer");
        Fixture {
            observer: Observer {
                latitude_deg: observer.get("latitudeDeg").number(),
                longitude_deg: observer.get("longitudeDeg").number(),
                elevation_m: observer.get("elevationM").number(),
                pressure_mb: observer.get("pressureMb").number(),
                temperature_c: observer.get("temperatureC").number(),
            },
            utc_millis: json.get("utcMillis").numbers(),
            ghi_w_m2: json.get("ghiWM2").singles(),
            dhi_w_m2: json.get("dhiWM2").singles(),
            apparent_elevation_deg: json.get("apparentElevationDeg").singles(),
            azimuth_deg: json.get("azimuthDeg").singles(),
            tiles: json.get("tiles").list().iter().map(tile_of).collect(),
            shifted: Shifted {
                irradiance_offset_ms: json.get("shifted").get("irradianceOffsetMs").number(),
                tiles: json
                    .get("shifted")
                    .get("tiles")
                    .list()
                    .iter()
                    .map(tile_of)
                    .collect(),
            },
            repeats: json
                .get("repeats")
                .list()
                .iter()
                .map(|repeat| {
                    (
                        tile_array(repeat.get("array")),
                        run_of(repeat.get("run")),
                        repeat.get("sameAs").count(),
                    )
                })
                .collect(),
            distinct_configurations: json.get("distinctConfigurations").count(),
            sky_view_factor_for_run: json
                .get("svfForRun")
                .list()
                .iter()
                .map(|case| {
                    (
                        tile_array(case.get("array")).expect("an array"),
                        RunPosition {
                            length: case.get("length").count(),
                            index: case.get("index").count(),
                        },
                        case.get("samples").count(),
                        case.get("value").number(),
                    )
                })
                .collect(),
            oracle: json
                .get("oracle")
                .list()
                .iter()
                .map(|case| {
                    (
                        tile_array(case.get("array")).expect("an array"),
                        case.get("samples").count(),
                        case.get("values").singles(),
                    )
                })
                .collect(),
        }
    })
}

/// The driver over the fixture's year, built once, since the sun's path is 8,760 SPA calls
fn driver() -> CoarseLight {
    static DRIVER: OnceLock<CoarseLight> = OnceLock::new();
    DRIVER
        .get_or_init(|| {
            let f = fixture();
            CoarseLight::new(
                &f.utc_millis,
                AT_THE_START,
                &f.ghi_w_m2,
                &f.dhi_w_m2,
                &f.observer,
            )
        })
        .clone()
}

/// `gap.test.ts`'s `ARRAY`, the fixture's first array
fn fixture_array() -> TileArray {
    fixture().tiles[1].array.expect("the second tile is ARRAY")
}

fn relative_gap(a: f64, b: f64) -> f64 {
    if a == b {
        0.0
    } else {
        (a - b).abs() / a.abs().max(b.abs())
    }
}

/// Every parity bound, measured.
///
/// Zero where the native libm is Apple's, which is the libm the TypeScript ran on when the fixture
/// was written. There Bun's `Math` and native Rust agreed on 300,000 of 300,000 sampled calls, and
/// every figure below came out bit-equal. Another libm moves last bits: the same TypeScript run
/// under V8, whose `Math` is its own fdlibm port, moved no figure by more than 6.2e-16. So
/// elsewhere, glibc on CI included, the bound is 1e-14
const LIBM_BOUND: f64 = if cfg!(target_vendor = "apple") {
    0.0
} else {
    1e-14
};

/// The worst relative gap seen per field
#[derive(Default)]
struct Worst {
    fields: Vec<(&'static str, f64)>,
}

impl Worst {
    fn see(&mut self, name: &'static str, rust: f64, typescript: f64) {
        let gap = relative_gap(rust, typescript);
        match self.fields.iter_mut().find(|(field, _)| *field == name) {
            Some(field) => field.1 = field.1.max(gap),
            None => self.fields.push((name, gap)),
        }
    }

    fn assert_within(&self, bound: f64) {
        let over: Vec<String> = self
            .fields
            .iter()
            .filter(|(_, worst)| *worst > bound)
            .map(|(name, worst)| format!("{name}: worst {worst:e}"))
            .collect();
        assert!(over.is_empty(), "over {bound:e}:\n{}", over.join("\n"));
    }
}

/// The TypeScript's sun comes from this crate compiled to wasm and narrowed into a
/// `Float32Array`. Here it's the native build, narrowed the same way. The two targets' libms
/// differ: before the narrowing, Apple's and the wasm's put the sun up to 2.3e-13 degrees apart at
/// 2,300 hours of elevation and 1,295 of azimuth. A gap that size crosses an f32 rounding edge
/// about once in 20,000 years of hours, so the narrowed angles are held equal on every platform
#[test]
fn the_sun_path_is_the_typescript_series() {
    let f = fixture();
    assert_eq!(f.utc_millis.len(), 8_760);
    assert_eq!(f.utc_millis[0], 1_704_067_200_000.0, "2024-01-01 00:00 UTC");
    let pressure = pressure_from_elevation(f.observer.elevation_m);
    assert!(relative_gap(pressure, f.observer.pressure_mb) <= LIBM_BOUND);

    let mut differ = Vec::new();
    for (hour, &millis) in f.utc_millis.iter().enumerate() {
        let sun = spa_position(millis, &f.observer);
        let elevation = sun.apparent_elevation_deg as f32;
        let azimuth = sun.azimuth_deg as f32;
        if elevation != f.apparent_elevation_deg[hour] || azimuth != f.azimuth_deg[hour] {
            differ.push(hour);
        }
    }
    assert!(
        differ.is_empty(),
        "{} hours differ: {differ:?}",
        differ.len()
    );
}

#[test]
fn the_infinite_row_oracle_is_vf_ground_sky_2d_oracle() {
    for (array, samples, printed) in &fixture().oracle {
        let ported = vf_ground_sky_2d_oracle(
            array.collector_width_m,
            array.pitch_m,
            array.tilt_deg,
            array.clearance_height_m,
            *samples,
        );
        assert_eq!(&ported, printed, "{array:?} at {samples} samples");
    }
}

#[test]
fn the_finite_run_sky_view_factor_is_sky_view_factor_for_run() {
    let mut worst = Worst::default();
    for (array, run, samples, printed) in &fixture().sky_view_factor_for_run {
        let ported = sky_view_factor_for_run(array, *run, *samples);
        worst.see("skyViewFactorForRun", ported, *printed);
    }
    worst.assert_within(LIBM_BOUND);
}

/// The worst gap, field by field, between a driver's answer for each tile and the TypeScript's
fn worst_against(light: &mut CoarseLight, tiles: &[Tile]) -> Worst {
    let mut worst = Worst::default();
    for tile in tiles {
        let rust = light.for_tile(tile.array.as_ref(), tile.run);
        let printed = &tile.printed;
        worst.see(
            "annualDliMolM2Day",
            rust.annual_dli_mol_m2_day,
            printed.annual_dli_mol_m2_day,
        );
        worst.see(
            "openSkyDliMolM2Day",
            rust.open_sky_dli_mol_m2_day,
            printed.open_sky_dli_mol_m2_day,
        );
        worst.see(
            "beamDliMolM2Day",
            rust.beam_dli_mol_m2_day,
            printed.beam_dli_mol_m2_day,
        );
        worst.see(
            "diffuseDliMolM2Day",
            rust.diffuse_dli_mol_m2_day,
            printed.diffuse_dli_mol_m2_day,
        );
        worst.see(
            "skyViewFactor",
            rust.sky_view_factor,
            printed.sky_view_factor,
        );
        worst.see("shadeFraction", rust.shade_fraction, printed.shade_fraction);
        assert_eq!(printed.monthly_dli_mol_m2_day.len(), 12);
        for (month, &value) in printed.monthly_dli_mol_m2_day.iter().enumerate() {
            worst.see(
                "monthlyDliMolM2Day",
                rust.monthly_dli_mol_m2_day[month],
                value,
            );
        }
    }
    worst
}

#[test]
fn every_tile_is_the_typescript_drivers() {
    worst_against(&mut driver(), &fixture().tiles).assert_within(LIBM_BOUND);
}

/// A year whose irradiance stands half an hour into each hour has its sun read there (Decision
/// Record 2.5a): three tiles come out the TypeScript driver's for that year, and they differ from
/// the same tiles read at the hours' starts, which fails a driver that ignores the offset
#[test]
fn the_sun_is_read_at_the_moment_each_hour_stands_for() {
    let f = fixture();
    assert_eq!(f.shifted.irradiance_offset_ms, 1_800_000.0);
    let mut shifted = CoarseLight::new(
        &f.utc_millis,
        f.shifted.irradiance_offset_ms,
        &f.ghi_w_m2,
        &f.dhi_w_m2,
        &f.observer,
    );
    worst_against(&mut shifted, &f.shifted.tiles).assert_within(LIBM_BOUND);

    let array = Some(fixture_array());
    let moved = shifted.for_tile(array.as_ref(), Run::Infinite);
    let at_the_start = driver().for_tile(array.as_ref(), Run::Infinite);
    assert!(
        relative_gap(moved.beam_dli_mol_m2_day, at_the_start.beam_dli_mol_m2_day) > 5e-3,
        "{} against {}",
        moved.beam_dli_mol_m2_day,
        at_the_start.beam_dli_mol_m2_day
    );
}

/// Open ground ignores its run, the row azimuth isn't in the key, and a configuration asked for
/// twice is computed once, so the count after the same calls is the TypeScript's. A -0 prints as 0
/// in the TypeScript's text key, so it lands on the same entry
#[test]
fn the_memo_keys_configurations_as_the_typescript_does() {
    let f = fixture();
    let mut light = driver();
    let first: Vec<TileLight> = f
        .tiles
        .iter()
        .map(|tile| light.for_tile(tile.array.as_ref(), tile.run))
        .collect();
    for (array, run, same_as) in &f.repeats {
        assert_eq!(light.for_tile(array.as_ref(), *run), first[*same_as]);
    }
    assert_eq!(light.distinct_configurations(), f.distinct_configurations);

    let negative_zero = TileArray {
        transmittance: -0.0,
        ..fixture_array()
    };
    assert_eq!(
        light.for_tile(Some(&negative_zero), Run::Infinite),
        first[1]
    );
    assert_eq!(light.distinct_configurations(), f.distinct_configurations);
}

/// The two monthly figures the TypeScript lacks. This year's GHI is zero whenever the sun is down,
/// so every tile's open month is the open tile's month under the TypeScript, and the shade
/// fraction is the planner's ratio of the TypeScript's own two months
#[test]
fn the_monthly_additions_are_the_drivers_own_months() {
    let f = fixture();
    let open = &f.tiles[0];
    assert!(open.array.is_none());
    let mut light = driver();
    let mut worst = Worst::default();
    for tile in &f.tiles {
        let rust = light.for_tile(tile.array.as_ref(), tile.run);
        for month in 0..12 {
            let open_month = open.printed.monthly_dli_mol_m2_day[month];
            worst.see(
                "monthlyOpenDliMolM2Day",
                rust.monthly_open_dli_mol_m2_day[month],
                open_month,
            );
            worst.see(
                "monthlyShadeFraction",
                rust.monthly_shade_fraction[month],
                relative_shade_ratio(tile.printed.monthly_dli_mol_m2_day[month], open_month),
            );
        }
    }
    worst.assert_within(LIBM_BOUND);
}

#[test]
fn the_sky_view_factor_is_one_with_nothing_overhead_and_never_above_it() {
    let array = fixture_array();
    let none = RunPosition {
        length: 0,
        index: 0,
    };
    assert_eq!(sky_view_factor_for_run(&array, none, 24), 1.0);
    let lone = RunPosition {
        length: 1,
        index: 0,
    };
    assert_eq!(sky_view_factor_for_run(&array, lone, 0), 1.0);
    assert_eq!(driver().for_tile(None, Run::Infinite).sky_view_factor, 1.0);

    for tilt_deg in [0.0, 10.0, 25.0, 40.0, 60.0, 80.0] {
        for pitch_m in [3.0, 4.5, 6.5, 10.0] {
            for collector_width_m in [1.0, 2.4] {
                let array = TileArray {
                    collector_width_m,
                    pitch_m,
                    tilt_deg,
                    ..array
                };
                let infinite = mean_sky_view_factor(&array);
                assert!(infinite > 0.0 && infinite < 1.0, "{array:?}: {infinite}");
                for length in 1..=6 {
                    for index in 0..length {
                        let run = RunPosition { length, index };
                        let svf = sky_view_factor_for_run(&array, run, 24);
                        assert!(svf > 0.0 && svf < 1.0, "{array:?} at {run:?}: {svf}");
                    }
                }
            }
        }
    }
}

/// The physical claim the TypeScript pins for a finite run, on the fixture's year
#[test]
fn the_ends_of_a_run_are_brighter_than_its_middle() {
    let array = fixture_array();
    let mut light = driver();
    for length in 3..=6 {
        let mut annual = |index| {
            light
                .for_tile(Some(&array), Run::At(RunPosition { length, index }))
                .annual_dli_mol_m2_day
        };
        let first = annual(0);
        let last = annual(length - 1);
        for index in 1..length - 1 {
            let middle = annual(index);
            assert!(
                first > middle && last > middle,
                "{length} long, tile {index}"
            );
        }
    }
}

#[test]
fn a_lone_array_is_brightest() {
    let array = fixture_array();
    let mut light = driver();
    let lone = light
        .for_tile(
            Some(&array),
            Run::At(RunPosition {
                length: 1,
                index: 0,
            }),
        )
        .annual_dli_mol_m2_day;
    let open = light.for_tile(None, Run::Infinite).annual_dli_mol_m2_day;
    assert!(lone < open);
    assert!(
        lone > light
            .for_tile(Some(&array), Run::Infinite)
            .annual_dli_mol_m2_day
    );
    for length in 2..=6 {
        for index in 0..length {
            let tile = light.for_tile(Some(&array), Run::At(RunPosition { length, index }));
            assert!(
                lone > tile.annual_dli_mol_m2_day,
                "{length} long, tile {index}"
            );
        }
    }
}

#[test]
fn open_ground_has_no_shade() {
    let mut light = driver();
    for run in [
        Run::Infinite,
        Run::At(RunPosition {
            length: 3,
            index: 1,
        }),
    ] {
        let open = light.for_tile(None, run);
        assert_eq!(open.shade_fraction, 0.0);
        assert_eq!(open.annual_dli_mol_m2_day, open.open_sky_dli_mol_m2_day);
        assert_eq!(open.monthly_shade_fraction, [0.0; 12]);
        assert_eq!(
            open.monthly_dli_mol_m2_day,
            open.monthly_open_dli_mol_m2_day
        );
    }
}

/// Each day is the driver's conversion at one day, so the year's days add up to its open mean
/// times the day count, and each month's days to that month's mean times its days
#[test]
fn the_daily_open_light_adds_up_to_the_drivers_open_totals() {
    let f = fixture();
    let open = daily_open_dli(&f.utc_millis, &f.ghi_w_m2);
    let months = daily_months(&f.utc_millis);
    assert_eq!(open.len(), 365);
    assert_eq!(months.len(), open.len());

    let tile = driver().for_tile(None, Run::Infinite);
    let total: f64 = open.iter().sum();
    let gap = relative_gap(total, tile.open_sky_dli_mol_m2_day * 365.0);
    assert!(gap < 1e-9, "the year's days are {gap:e} off");

    for (month, &open_dli) in tile.monthly_open_dli_mol_m2_day.iter().enumerate() {
        let days: Vec<f64> = (0..open.len())
            .filter(|&day| months[day] == month)
            .map(|day| open[day])
            .collect();
        let sum: f64 = days.iter().sum();
        let gap = relative_gap(sum, open_dli * days.len() as f64);
        assert!(gap < 1e-12, "month {month} is {gap:e} off");
    }
}

/// A series that starts at a local midnight five hours behind UTC opens on a part day, and its
/// days still bin the way the driver counts the days of its months
#[test]
fn a_series_from_a_local_midnight_bins_as_the_driver_counts_its_months() {
    let f = fixture();
    let (utc_millis, ghi, dhi) = (&f.utc_millis[5..], &f.ghi_w_m2[5..], &f.dhi_w_m2[5..]);
    let open = daily_open_dli(utc_millis, ghi);
    let months = daily_months(utc_millis);
    assert_eq!(months.len(), open.len());

    let tile = CoarseLight::new(utc_millis, AT_THE_START, ghi, dhi, &f.observer)
        .for_tile(None, Run::Infinite);
    let total: f64 = open.iter().sum();
    let hours = utc_millis.len() as f64;
    let gap = relative_gap(total, tile.open_sky_dli_mol_m2_day * hours / 24.0);
    assert!(gap < 1e-9, "the series' days are {gap:e} off");
    for (month, &open_dli) in tile.monthly_open_dli_mol_m2_day.iter().enumerate() {
        let days: Vec<f64> = (0..open.len())
            .filter(|&day| months[day] == month)
            .map(|day| open[day])
            .collect();
        let sum: f64 = days.iter().sum();
        let gap = relative_gap(sum, open_dli * days.len() as f64);
        assert!(gap < 1e-12, "month {month} is {gap:e} off");
    }
}

#[test]
fn no_shade_leaves_the_open_days_unchanged() {
    let f = fixture();
    let open = daily_open_dli(&f.utc_millis, &f.ghi_w_m2);
    let months = daily_months(&f.utc_millis);
    assert_eq!(daily_dli_under(&open, &months, &[0.0; 12]), open);
}

/// The game's rule, the open day times one minus its month's shade fraction, gives back the
/// driver's light under the array month by month. Held on the fixture, and on the same year with
/// a glow of 1 W/m2 at every hour, so it holds where the global isn't zero with the sun down
#[test]
fn a_month_of_daily_light_under_the_array_is_the_drivers_month() {
    let f = fixture();
    let glow: Vec<f32> = f.ghi_w_m2.iter().map(|ghi| ghi + 1.0).collect();
    for ghi in [&f.ghi_w_m2, &glow] {
        let open = daily_open_dli(&f.utc_millis, ghi);
        let months = daily_months(&f.utc_millis);
        let mut light =
            CoarseLight::new(&f.utc_millis, AT_THE_START, ghi, &f.dhi_w_m2, &f.observer);
        for tile in &f.tiles {
            let rust = light.for_tile(tile.array.as_ref(), tile.run);
            let under = daily_dli_under(&open, &months, &rust.monthly_shade_fraction);
            for (month, &dli) in rust.monthly_dli_mol_m2_day.iter().enumerate() {
                let days: Vec<f64> = (0..under.len())
                    .filter(|&day| months[day] == month)
                    .map(|day| under[day])
                    .collect();
                let sum: f64 = days.iter().sum();
                let gap = relative_gap(sum, dli * days.len() as f64);
                assert!(gap < 1e-12, "{:?} month {month} is {gap:e} off", tile.run);
            }
        }
    }
}

/// "0 where open is 0": a series of January alone leaves eleven months with no light and no shade
#[test]
fn a_month_the_series_misses_reads_zero() {
    let f = fixture();
    let hours = 31 * 24;
    let mut light = CoarseLight::new(
        &f.utc_millis[..hours],
        AT_THE_START,
        &f.ghi_w_m2[..hours],
        &f.dhi_w_m2[..hours],
        &f.observer,
    );
    let tile = light.for_tile(Some(&fixture_array()), Run::Infinite);
    assert!(tile.monthly_dli_mol_m2_day[0] > 0.0 && tile.monthly_shade_fraction[0] > 0.0);
    for month in 1..12 {
        assert_eq!(tile.monthly_dli_mol_m2_day[month], 0.0);
        assert_eq!(tile.monthly_open_dli_mol_m2_day[month], 0.0);
        assert_eq!(tile.monthly_shade_fraction[month], 0.0);
    }
    assert_eq!(
        daily_open_dli(&f.utc_millis[..hours], &f.ghi_w_m2[..hours]).len(),
        31
    );
}

/// The beam is the global less the diffuse, floored at zero, so a diffuse reading above the global
/// leaves no beam at all. The fixture's DIRINT split never does this, so a year here does
#[test]
fn a_diffuse_above_the_global_leaves_no_beam() {
    let f = fixture();
    let dhi: Vec<f32> = f.ghi_w_m2.iter().map(|ghi| ghi * 1.25).collect();
    let mut light = CoarseLight::new(&f.utc_millis, AT_THE_START, &f.ghi_w_m2, &dhi, &f.observer);
    let open = light.for_tile(None, Run::Infinite);
    assert_eq!(open.beam_dli_mol_m2_day, 0.0);
    assert!(open.diffuse_dli_mol_m2_day > open.annual_dli_mol_m2_day);
    let tile = light.for_tile(Some(&fixture_array()), Run::Infinite);
    assert_eq!(tile.beam_dli_mol_m2_day, 0.0);
    assert_eq!(tile.annual_dli_mol_m2_day, tile.diffuse_dli_mol_m2_day);
}

/// `fixtures/coarse-light-rows.json`: one row and three rows of the fixture's array baked on the
/// planner's CPU reference backend, the ground one pitch either side of the middle row read with
/// the beam and the diffuse apart, and the TypeScript driver's readings of those strips.
///
/// `scripts/write-coarse-light-fixture.ts` writes it with the bake `gap.test.ts` runs, and that
/// test holds the file's bake to its own. A strip runs across the rows from `from_m` to `to_m`,
/// measured from the middle row's center line and positive behind the modules. The example
/// garden's row, the one the game reads, comes with its two `OneRow` readings and no bake
struct Rows {
    array: TileArray,
    open_sky_dli_mol_m2_day: f64,
    strips: Vec<BakedStrip>,
    readings: Vec<Reading>,
    example_array: TileArray,
    example_readings: Vec<(Run, Printed)>,
}

struct BakedStrip {
    row_count: usize,
    from_m: f64,
    to_m: f64,
    beam_dli_mol_m2_day: f64,
    diffuse_dli_mol_m2_day: f64,
}

/// The driver on one strip, as the TypeScript printed it
struct Reading {
    strip: usize,
    run: Run,
    printed: Printed,
}

/// The strips in the fixture's order, by name
const STRIPS: [&str; 3] = [
    "behind one row",
    "in front of one row",
    "behind the middle of three rows",
];
const BEHIND: usize = 0;
const IN_FRONT: usize = 1;
const MIDDLE_OF_THREE: usize = 2;

fn printed_light(light: &Json) -> Printed {
    Printed {
        annual_dli_mol_m2_day: light.get("annualDliMolM2Day").number(),
        open_sky_dli_mol_m2_day: light.get("openSkyDliMolM2Day").number(),
        beam_dli_mol_m2_day: light.get("beamDliMolM2Day").number(),
        diffuse_dli_mol_m2_day: light.get("diffuseDliMolM2Day").number(),
        sky_view_factor: light.get("skyViewFactor").number(),
        shade_fraction: light.get("shadeFraction").number(),
        monthly_dli_mol_m2_day: light.get("monthlyDliMolM2Day").numbers(),
    }
}

/// A run as the rows fixture writes it: `null`, a run position, or `{"behind": 1}` and
/// `{"behind": 0}` for a tile beside one row, since the reader takes no booleans
fn rows_run_of(json: &Json) -> Run {
    match json {
        Json::Object(fields) if fields.iter().any(|(name, _)| name == "behind") => {
            match json.get("behind").count() {
                0 => Run::OneRow { behind: false },
                1 => Run::OneRow { behind: true },
                other => panic!("behind is {other}, where 1 and 0 are written"),
            }
        }
        other => run_of(other),
    }
}

fn rows() -> &'static Rows {
    static ROWS: OnceLock<Rows> = OnceLock::new();
    ROWS.get_or_init(|| {
        let json = Json::parse(include_str!("fixtures/coarse-light-rows.json"));
        Rows {
            array: tile_array(json.get("array")).expect("an array"),
            open_sky_dli_mol_m2_day: json.get("bake").get("openSkyDliMolM2Day").number(),
            strips: json
                .get("strips")
                .list()
                .iter()
                .map(|strip| BakedStrip {
                    row_count: strip.get("rowCount").count(),
                    from_m: strip.get("fromM").number(),
                    to_m: strip.get("toM").number(),
                    beam_dli_mol_m2_day: strip.get("beamDliMolM2Day").number(),
                    diffuse_dli_mol_m2_day: strip.get("diffuseDliMolM2Day").number(),
                })
                .collect(),
            readings: json
                .get("readings")
                .list()
                .iter()
                .map(|reading| Reading {
                    strip: reading.get("strip").count(),
                    run: rows_run_of(reading.get("run")),
                    printed: printed_light(reading.get("light")),
                })
                .collect(),
            example_array: tile_array(json.get("exampleArray")).expect("an array"),
            example_readings: json
                .get("exampleReadings")
                .list()
                .iter()
                .map(|reading| {
                    (
                        rows_run_of(reading.get("run")),
                        printed_light(reading.get("light")),
                    )
                })
                .collect(),
        }
    })
}

const fn run_at(length: usize, index: usize) -> Run {
    Run::At(RunPosition { length, index })
}

/// Every figure of one reading against the TypeScript's
fn see_light(worst: &mut Worst, rust: &TileLight, printed: &Printed) {
    worst.see(
        "annualDliMolM2Day",
        rust.annual_dli_mol_m2_day,
        printed.annual_dli_mol_m2_day,
    );
    worst.see(
        "openSkyDliMolM2Day",
        rust.open_sky_dli_mol_m2_day,
        printed.open_sky_dli_mol_m2_day,
    );
    worst.see(
        "beamDliMolM2Day",
        rust.beam_dli_mol_m2_day,
        printed.beam_dli_mol_m2_day,
    );
    worst.see(
        "diffuseDliMolM2Day",
        rust.diffuse_dli_mol_m2_day,
        printed.diffuse_dli_mol_m2_day,
    );
    worst.see(
        "skyViewFactor",
        rust.sky_view_factor,
        printed.sky_view_factor,
    );
    worst.see("shadeFraction", rust.shade_fraction, printed.shade_fraction);
    assert_eq!(printed.monthly_dli_mol_m2_day.len(), 12);
    for (month, &value) in printed.monthly_dli_mol_m2_day.iter().enumerate() {
        worst.see(
            "monthlyDliMolM2Day",
            rust.monthly_dli_mol_m2_day[month],
            value,
        );
    }
}

/// The strips lie one pitch either side of the middle row of `gap.test.ts`'s `ARRAY`, and every
/// reading of them is the Rust driver's within the parity bound, the two-tile runs and `OneRow`
/// among them, and so are the example garden's row's two `OneRow` readings
#[test]
fn the_rows_fixture_reads_as_the_rust_driver_does() {
    let rows = rows();
    assert_eq!(rows.array, fixture_array());
    let pitch = rows.array.pitch_m;
    let strips: Vec<(usize, f64, f64)> = rows
        .strips
        .iter()
        .map(|strip| (strip.row_count, strip.from_m, strip.to_m))
        .collect();
    assert_eq!(strips, [(1, 0.0, pitch), (1, -pitch, 0.0), (3, 0.0, pitch)]);

    let mut light = driver();
    let mut worst = Worst::default();
    for reading in &rows.readings {
        assert!(reading.strip < rows.strips.len());
        let rust = light.for_tile(Some(&rows.array), reading.run);
        see_light(&mut worst, &rust, &reading.printed);
    }
    let one_row = [Run::OneRow { behind: true }, Run::OneRow { behind: false }];
    let example_runs: Vec<Run> = rows.example_readings.iter().map(|(run, _)| *run).collect();
    assert_eq!(example_runs, one_row);
    for (run, printed) in &rows.example_readings {
        let rust = light.for_tile(Some(&rows.example_array), *run);
        see_light(&mut worst, &rust, printed);
    }
    worst.assert_within(LIBM_BOUND);
}

/// Total, beam, diffuse and shade: the driver's share of its own open sky less the bake's share of
/// its own, in percentage points, as `gap.test.ts` computes them
fn gaps_against_the_bake(tile: &TileLight, strip: &BakedStrip, open_sky_dli: f64) -> [f64; 4] {
    let driver_share = |dli: f64| 100.0 * dli / tile.open_sky_dli_mol_m2_day;
    let baked_share = |dli: f64| 100.0 * dli / open_sky_dli;
    let baked_total = strip.beam_dli_mol_m2_day + strip.diffuse_dli_mol_m2_day;
    [
        driver_share(tile.annual_dli_mol_m2_day) - baked_share(baked_total),
        driver_share(tile.beam_dli_mol_m2_day) - baked_share(strip.beam_dli_mol_m2_day),
        driver_share(tile.diffuse_dli_mol_m2_day) - baked_share(strip.diffuse_dli_mol_m2_day),
        100.0 * tile.shade_fraction - (100.0 - baked_share(baked_total)),
    ]
}

/// Each reading's gaps within one point of the pinned ones, which are `gap.test.ts`'s
fn assert_pinned(pins: &[(usize, Run, [f64; 4])]) {
    let rows = rows();
    let mut light = driver();
    for &(strip, run, pinned) in pins {
        let tile = light.for_tile(Some(&rows.array), run);
        let measured =
            gaps_against_the_bake(&tile, &rows.strips[strip], rows.open_sky_dli_mol_m2_day);
        let terms = ["total", "beam", "diffuse", "shade"];
        for ((term, gap), pin) in terms.into_iter().zip(measured).zip(pinned) {
            assert!(
                (gap - pin).abs() <= 1.0,
                "{}, {run:?}, {term}: {gap:.2} points where {pin} is pinned",
                STRIPS[strip]
            );
        }
    }
}

/// One row read three ways. The lone run keeps the beam the row takes, and two tiles get the beam
/// within about two points, but in front of the row their second tile stands a row the plot
/// doesn't have at the strip's outer edge. Endless rows are pessimistic on both, so two tiles
/// read closest behind the row and the lone run in front of it
#[test]
fn one_row_against_the_bake() {
    assert_pinned(&[
        (BEHIND, run_at(1, 0), [9.2, 8.1, 1.1, -9.2]),
        (BEHIND, run_at(2, 1), [-3.4, -2.1, -1.3, 3.4]),
        (BEHIND, Run::Infinite, [-14.2, -3.5, -10.7, 14.2]),
        (IN_FRONT, run_at(1, 0), [-5.3, 1.7, -7.0, 5.3]),
        (IN_FRONT, run_at(2, 0), [-13.6, 0.4, -14.0, 13.6]),
        (IN_FRONT, Run::Infinite, [-28.7, -9.9, -18.8, 28.7]),
    ]);
}

/// The middle tile of three rows, the strip from the middle row to the one behind it, which a run
/// of three reads within a point
#[test]
fn three_rows_against_the_bake() {
    assert_pinned(&[
        (MIDDLE_OF_THREE, run_at(3, 1), [0.6, -0.4, 1.0, -0.6]),
        (MIDDLE_OF_THREE, Run::Infinite, [-1.9, -0.4, -1.5, 1.9]),
    ]);
}

/// The beam of two tiles with the sky of the one row, mirrored in front of it, which reads one row
/// within about a point of the bake on either side
#[test]
fn one_row_reads_within_a_point_on_either_side() {
    let behind = Run::OneRow { behind: true };
    let in_front = Run::OneRow { behind: false };
    assert_pinned(&[
        (BEHIND, behind, [-1.0, -2.1, 1.1, 1.0]),
        (IN_FRONT, in_front, [-0.2, 0.4, -0.6, 0.2]),
    ]);
}
