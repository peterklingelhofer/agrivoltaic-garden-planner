//! The season, the year it runs on, the standing after the seasons and the coach's sentences, held
//! to the TypeScript they were ported from.
//!
//! Every case of `src/simulation/season.test.ts`, `year.test.ts`, `coach.test.ts` and
//! `score.test.ts` is here one to one and in their order, under its own name in snake case, except
//! the four `money` cases: `money` isn't ported, since its form is the browser's
//! `Intl.NumberFormat`, so one case holds their figures to `approx_kwh`, which shares the two
//! significant figures and the grouping. After them come a determinism check, a twelve-season
//! replay of the example plot on its saved seed, the season line and advice of three constructed
//! reports byte for byte against the TypeScript's, and a set of whole sentences and draws pinned
//! to what the TypeScript's own season printed on these fixtures.
//!
//! The crops and the rules are `data/crops.resolved.json` and `data/companions.resolved.json`, the
//! site and the example plot `tests/fixtures/site.json` and `plot.json`, and the saved seed is
//! read from `public/data/example-garden-temperate.json`, all with `include_str!` because the
//! library never reads a file. The testkit's `tmyFixture`, `syntheticYear`, `bedFixture`,
//! `bedLightFixture` and `plotFixture` are rebuilt here in their arithmetic, each hour stored in
//! `f32` as its `Float32Array` stores it. The pinned figures were printed by a one-off bun script
//! that ran the TypeScript's `simulateSeason`, `seasonLine` and `advise` on the same fixtures with
//! the physics core installed from `target/wasm32-unknown-unknown/release/agv_web.wasm`. That wasm
//! takes `log10`, `pow`, `exp` and the trigonometry from the `libm` crate where this build takes
//! the platform's, so a band or a water index read through it can sit an ulp or a few from the
//! native one. Every float pinned here is one the two builds agree on to the bit on macOS

use std::f64::consts::PI;
use std::sync::OnceLock;

use agv_agro::simulation::{
    advise, approx_kwh, approx_percent, choose_year, default_economy_inputs, hidden_truth,
    ler_words, measured_season_year, season_line, shortfall_of, simulate_season, standing_of,
    typical_year, unit, SeasonInput, SeasonResult, SeasonYear, Shortfall, FOOD_FLOOR,
    SEASONS_TO_STAND, YEAR_CHOICES,
};
use agv_agro::types::partition_companion_rules;
use agv_agro::types::{
    Bed, BedLight, Crop, EconomyInputs, ExceedancePercentile, FolkloreCompanionRule, GardenPlot,
    LightHomogeneity, OutcomeKind, PartitionedCompanionRules, PaybackYears, Planting,
    PlantingOutcome, PriceInUse, PvArray, RasterQuality, ResolvedCompanions, RetailPrice,
    SeasonEconomy, SeasonRecord, SeasonReport, SimulationState, Site, SkySubdivision, TypedCost,
    TypedPrice, UserSourceId, WeatherSourceId, WeatherYear, YearChoice, YearSummary,
};
use agv_agro::{
    banded, cited_verbatim, interval, Banded, DataTier, IntervalKind, UncertaintySource,
};
use agv_sim::geometry::{self as sim, derived_array_metrics};
use serde::Deserialize;
use serde_json::{json, Value};

const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const COMPANIONS: &str = include_str!("../../../data/companions.resolved.json");
const SITE: &str = include_str!("fixtures/site.json");
const PLOT: &str = include_str!("fixtures/plot.json");
const EXAMPLE: &str = include_str!("../../../public/data/example-garden-temperate.json");

const HOURS: usize = 8760;
/// `Date.UTC(2021, 0, 1)`, where `tmyFixture` lays its year
const START_2021: f64 = 1_609_459_200_000.0;

// fixtures

/// The resolved catalog's crops, read here because the library never reads a file
#[derive(Deserialize)]
struct ResolvedCatalog {
    crops: Vec<Crop>,
}

fn catalog() -> &'static [Crop] {
    static CROPS: OnceLock<Vec<Crop>> = OnceLock::new();
    CROPS.get_or_init(|| {
        serde_json::from_str::<ResolvedCatalog>(CATALOG)
            .expect("data/crops.resolved.json reads as the resolved catalog")
            .crops
    })
}

fn companions() -> &'static ResolvedCompanions {
    static DOCUMENT: OnceLock<ResolvedCompanions> = OnceLock::new();
    DOCUMENT.get_or_init(|| {
        serde_json::from_str(COMPANIONS)
            .expect("data/companions.resolved.json reads as the resolved companions")
    })
}

/// `partitionCompanionRules(await loadCompanionRules())`
fn rules() -> &'static PartitionedCompanionRules {
    static PARTITIONED: OnceLock<PartitionedCompanionRules> = OnceLock::new();
    PARTITIONED.get_or_init(|| partition_companion_rules(&companions().rules))
}

/// `siteFixture()`, which `tests/fixtures/site.json` is
fn site() -> &'static Site {
    static SITE_FIXTURE: OnceLock<Site> = OnceLock::new();
    SITE_FIXTURE.get_or_init(|| serde_json::from_str(SITE).expect("site.json reads as a Site"))
}

/// The temperate example garden's plot, as the restore path loads it
fn example_plot() -> GardenPlot {
    serde_json::from_str(PLOT).expect("plot.json reads as a GardenPlot")
}

/// The example garden's saved design, for its seed, frost percentile and money inputs
fn example_design() -> Value {
    serde_json::from_str::<Value>(EXAMPLE).expect("the example garden reads as JSON")["design"]
        .clone()
}

/// `tmyFixture()` from `src/recommend/testkit.ts`: a synthetic but well-formed 8760 h year with
/// no beam or diffuse split, a dew point of 8 C and 2 m/s of wind. The series names no zone, so
/// every hour sits on its fixed UTC-5
fn tmy_fixture() -> WeatherYear {
    let mut ghi_w_m2 = Vec::with_capacity(HOURS);
    let mut dry_bulb_c = Vec::with_capacity(HOURS);
    for hour in 0..HOURS {
        let hour_of_day = (hour % 24) as f64;
        let day_of_year = (hour / 24) as f64;
        let seasonal = 0.6 + 0.4 * ((2.0 * PI * (day_of_year - 172.0)) / 365.0).cos();
        let daylight = f64::max(0.0, ((PI * (hour_of_day - 6.0)) / 12.0).sin());
        ghi_w_m2.push((900.0 * daylight * seasonal) as f32);
        dry_bulb_c.push((6.0 + 16.0 * seasonal + 5.0 * daylight) as f32);
    }
    WeatherYear {
        source: WeatherSourceId::OpenMeteo,
        utc_offset_hours: -5.0,
        irradiance_offset_ms: 0.0,
        closure_component: Default::default(),
        utc_millis: (0..HOURS)
            .map(|hour| START_2021 + hour as f64 * 3_600_000.0)
            .collect(),
        ghi_w_m2,
        dni_w_m2: vec![0.0; HOURS],
        dhi_w_m2: vec![0.0; HOURS],
        dry_bulb_c,
        dew_point_c: vec![8.0; HOURS],
        wind_speed_m_s: vec![2.0; HOURS],
        pressure_mb: vec![1013.25; HOURS],
        precip_mm: None,
        offset_minutes: vec![-300; HOURS],
    }
}

/// `typicalYear(siteFixture(), tmyFixture())`
fn typical() -> &'static SeasonYear {
    static TYPICAL: OnceLock<SeasonYear> = OnceLock::new();
    TYPICAL.get_or_init(|| typical_year(site(), &tmy_fixture()))
}

/// `Date.UTC(year, 0, 1)`
fn new_year_utc_millis(year: u32) -> f64 {
    let leap = |year: u32| {
        (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
    };
    let days: u32 = (1970..year)
        .map(|year| if leap(year) { 366 } else { 365 })
        .sum();
    f64::from(days) * 86_400_000.0
}

/// `syntheticYear` from `src/data/testkit.ts` at its default swings, humid, at 42.37 N: a year
/// with a real diurnal swing and a real seasonal swing, coldest in late January and warmest in
/// late July, its minimum before dawn and its maximum mid-afternoon, with rain in every hour
fn synthetic_year(year: u32, mean_c: f64, rain_mm_per_hour: f32) -> WeatherYear {
    let start = new_year_utc_millis(year);
    let latitude = (42.37 * PI) / 180.0;
    let mut weather = WeatherYear {
        source: WeatherSourceId::OpenMeteo,
        utc_offset_hours: -5.0,
        irradiance_offset_ms: 0.0,
        closure_component: Default::default(),
        utc_millis: Vec::with_capacity(HOURS),
        ghi_w_m2: Vec::with_capacity(HOURS),
        dni_w_m2: Vec::with_capacity(HOURS),
        dhi_w_m2: Vec::with_capacity(HOURS),
        dry_bulb_c: Vec::with_capacity(HOURS),
        dew_point_c: Vec::with_capacity(HOURS),
        wind_speed_m_s: vec![2.0; HOURS],
        pressure_mb: vec![1013.25; HOURS],
        precip_mm: Some(vec![rain_mm_per_hour; HOURS]),
        offset_minutes: vec![-300; HOURS],
    };
    for hour in 0..HOURS {
        weather.utc_millis.push(start + hour as f64 * 3_600_000.0);
        let hour_of_day = (hour % 24) as f64;
        let day_of_year = (hour / 24) as f64;
        let declination =
            ((23.44 * PI) / 180.0) * ((2.0 * PI * (day_of_year - 80.0)) / 365.0).sin();
        let sin_elevation = latitude.sin() * declination.sin()
            + latitude.cos()
                * declination.cos()
                * (((hour_of_day - 12.0) * 15.0 * PI) / 180.0).cos();
        let cos_zenith = sin_elevation.max(0.0);
        let ghi = if cos_zenith > 0.0 {
            1000.0 * cos_zenith * (-0.09 / cos_zenith).exp()
        } else {
            0.0
        };
        weather.ghi_w_m2.push(ghi as f32);
        weather.dni_w_m2.push((ghi * 0.8) as f32);
        weather.dhi_w_m2.push((ghi * 0.2) as f32);
        let seasonal = -((2.0 * PI * (day_of_year - 20.0)) / 365.0).cos();
        let diurnal = -((2.0 * PI * (hour_of_day - 4.0)) / 24.0).cos();
        let temperature = mean_c + 13.0 * seasonal + 6.0 * diurnal;
        weather.dry_bulb_c.push(temperature as f32);
        weather.dew_point_c.push((temperature - 4.0) as f32);
    }
    weather
}

/// `measuredSeasonYear(siteFixture(), measuredYearFixture({ year, meanC, rainMmPerHour }))`
fn measured(year: u32, mean_c: f64, rain_mm_per_hour: f32) -> SeasonYear {
    measured_season_year(
        site(),
        year,
        &synthetic_year(year, mean_c, rain_mm_per_hour),
    )
}

/// The two years of the water case
fn dry_year() -> &'static SeasonYear {
    static DRY: OnceLock<SeasonYear> = OnceLock::new();
    DRY.get_or_init(|| measured(2018, 12.0, 0.0))
}

fn wet_year() -> &'static SeasonYear {
    static WET: OnceLock<SeasonYear> = OnceLock::new();
    WET.get_or_init(|| measured(2019, 10.0, 0.15))
}

/// The three years of `year.test.ts`, in its order
fn record_years() -> &'static [SeasonYear] {
    static YEARS: OnceLock<Vec<SeasonYear>> = OnceLock::new();
    YEARS.get_or_init(|| {
        vec![
            measured(2018, 12.0, 0.02),
            measured(2019, 8.0, 0.15),
            measured(2020, 10.0, 0.08),
        ]
    })
}

/// `planting` from `season.test.ts`, its id `${bedId}-${cropId}-${String(sowDay)}`
fn planting(
    bed_id: &str,
    crop_id: &str,
    sow_day: f64,
    harvest_start_day: f64,
    harvest_end_day: f64,
) -> Planting {
    serde_json::from_value(json!({
        "id": format!("{bed_id}-{crop_id}-{sow_day}"),
        "bedId": bed_id,
        "cropId": crop_id,
        "cultivarId": null,
        "role": "target-crop",
        "tier": "herb-ground",
        "sowDay": sow_day,
        "harvestStartDay": harvest_start_day,
        "harvestEndDay": harvest_end_day,
        "plantCount": 6,
    }))
    .expect("the test's planting reads")
}

/// A planting at the test's defaults: sown on day 140 and picked from day 220 to day 260
fn sown(bed_id: &str, crop_id: &str) -> Planting {
    planting(bed_id, crop_id, 140.0, 220.0, 260.0)
}

/// `bedFixture(bedId, { plantings })`: 4 by 3 m of loam on drip, 1.5 m deep and raised 0.3 m
fn bed_fixture(bed_id: &str, plantings: Vec<Planting>) -> Bed {
    let mut bed: Bed = serde_json::from_value(json!({
        "id": bed_id,
        "label": bed_id,
        "footprint": {
            "exterior": [
                { "xM": 0, "yM": 0 },
                { "xM": 4, "yM": 0 },
                { "xM": 4, "yM": 3 },
                { "xM": 0, "yM": 3 },
            ],
            "holes": [],
        },
        "areaM2": 12,
        "soil": {
            "phUnits": 6.5,
            "textureClass": "loam",
            "drainage": "well",
            "effectiveDepthM": 1.5,
            "organicMatterFraction": 0.04,
            "sourceId": "user",
        },
        "irrigation": { "method": "drip", "available": true, "appliedMmPerYear": 400 },
        "raisedHeightM": 0.3,
        "modifiers": [],
        "waterHarvesting": [],
        "plantings": [],
    }))
    .expect("the testkit's bed reads");
    bed.plantings = plantings;
    bed
}

const SUMMER_SHAPE: [f64; 12] = [
    4.0, 7.0, 12.0, 20.0, 28.0, 34.0, 36.0, 32.0, 24.0, 14.0, 6.0, 3.0,
];

/// `bedLightFixture(bedId, rsr)`: the temperate open-sky shape at its 36 mol/m2/d peak, every
/// month shaded by `rsr`, in the testkit's arithmetic
fn bed_light_fixture(bed_id: &str, rsr: f64) -> BedLight {
    let open = SUMMER_SHAPE.map(|value| (value / 36.0) * 36.0);
    let under = open.map(|value| value * (1.0 - rsr));
    BedLight {
        bed_id: bed_id.to_owned(),
        raised_height_m: 0.35,
        cell_count: 400,
        monthly_mean_dli_mol_m2_day: under,
        monthly_baked_mean_dli_mol_m2_day: under,
        monthly_min_dli_mol_m2_day: under.map(|value| value * 0.9),
        monthly_open_sky_dli_mol_m2_day: open,
        monthly_rsr: [rsr; 12],
        annual_mean_dli_mol_m2_day: under.iter().fold(0.0, |total, value| total + value) / 12.0,
        sky_view_factor: 1.0 - rsr,
        homogeneity: LightHomogeneity {
            coefficient_of_variation: 0.15,
            min_over_mean: 0.8,
        },
        at_heights: Vec::new(),
        quality: RasterQuality {
            subdivision: SkySubdivision::ReinhartMf2,
            sun_direction_count: 780,
            substeps_per_hour: 4,
            par_fraction: 0.45,
            photon_conversion_umol_per_j: 4.57,
            interreflection_applied: true,
            seasonal_par_half_width_fraction: 0.1,
        },
    }
}

/// `plotFixture(beds)`: a 20 m square on grass, no arrays
fn plot_fixture(beds: Vec<Bed>) -> GardenPlot {
    let mut plot: GardenPlot = serde_json::from_value(json!({
        "id": "test-plot",
        "siteId": "test-site",
        "label": "Test plot",
        "boundary": {
            "exterior": [
                { "xM": 0, "yM": 0 },
                { "xM": 20, "yM": 0 },
                { "xM": 20, "yM": 20 },
                { "xM": 0, "yM": 20 },
            ],
            "holes": [],
        },
        "northOffsetDeg": 0,
        "originOffsetM": { "xM": 0, "yM": 0 },
        "beds": [],
        "arrays": [],
        "obstructions": [],
        "groundCover": "grass",
    }))
    .expect("the testkit's plot reads");
    plot.beds = beds;
    plot
}

/// One bed `a` with these plantings
fn one_bed(plantings: Vec<Planting>) -> GardenPlot {
    plot_fixture(vec![bed_fixture("a", plantings)])
}

/// `arrayFixture` from `season.test.ts`: one fixed row of three 430 W glass-glass modules at 30
/// degrees, its derived metrics computed by the physics as `derivedArrayMetrics` computes them
fn array_fixture() -> PvArray {
    let mut array: PvArray = serde_json::from_value(json!({
        "id": "test-array",
        "label": "one row",
        "geometry": {
            "collectorWidthM": 2.4,
            "pitchM": 6.5,
            "rowLengthM": 6,
            "rowCount": 1,
            "modulesPerRow": 3,
            "clearanceHeightM": 2.8,
            "rowAzimuthDeg": 90,
            "originM": { "xM": 0, "yM": 0 },
        },
        "tracker": { "mode": "fixed", "tiltDeg": 30, "surfaceAzimuthDeg": 180 },
        "module": {
            "widthM": 1.13,
            "heightM": 1.72,
            "nameplateWp": 430,
            "bifacialityFactor": 0.7,
            "transmittanceFraction": 0,
            "rearReflectance": 0.05,
            "backsheet": "glass-glass",
        },
        "derived": {
            "groundCoverRatio": 0,
            "projectedGroundCoverRatio": 0,
            "maxHeightM": 0,
            "nameplateDcKw": 0,
            "nameplateAcKw": 0,
        },
    }))
    .expect("the test's array reads");
    let metrics = derived_array_metrics(&sim::PvArray::from(&array));
    array.derived.ground_cover_ratio = metrics.ground_cover_ratio;
    array.derived.projected_ground_cover_ratio = metrics.projected_ground_cover_ratio;
    array.derived.max_height_m = metrics.max_height_m;
    array.derived.nameplate_dc_kw = metrics.nameplate_dc_kw;
    array.derived.nameplate_ac_kw = metrics.nameplate_ac_kw;
    array
}

fn with_array(mut plot: GardenPlot) -> GardenPlot {
    plot.arrays = vec![array_fixture()];
    plot
}

/// `MA_PRICE`, the EIA's Massachusetts average as the test types it
fn ma_price() -> RetailPrice {
    RetailPrice {
        usd_per_kwh: cited_verbatim(
            0.3048,
            DataTier::B,
            &["eia-electric-power-monthly-5-6-a"],
            None,
        ),
        state_code: "MA".to_owned(),
        year: 2025,
        source_label: "test".to_owned(),
    }
}

/// Nasturtium beside a cabbage fires the trap-crop rules, which are the ones that ask for work
fn managed_plot() -> GardenPlot {
    one_bed(vec![sown("a", "cabbage"), sown("a", "nasturtium")])
}

fn typed(per_kwh: Option<f64>, currency: &str, installed_cost: Option<f64>) -> EconomyInputs {
    EconomyInputs {
        per_kwh,
        currency: currency.to_owned(),
        installed_cost,
    }
}

/// What `run` overrides, at the test's defaults: the typical year, a tenth of shade on every
/// bed, no history, season 1, seed 4, the 20th frost percentile, no price and nothing typed
struct Settings {
    year: &'static SeasonYear,
    bed_light: Option<Vec<BedLight>>,
    history: Vec<SeasonRecord>,
    season: u32,
    seed: u32,
    frost_percentile: ExceedancePercentile,
    retail_price: Option<RetailPrice>,
    economy_inputs: EconomyInputs,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            year: typical(),
            bed_light: None,
            history: Vec::new(),
            season: 1,
            seed: 4,
            frost_percentile: ExceedancePercentile::P20,
            retail_price: None,
            economy_inputs: default_economy_inputs(),
        }
    }
}

/// `run` from `season.test.ts`
fn run(plot: &GardenPlot, settings: Settings) -> SeasonResult {
    let bed_light = settings.bed_light.unwrap_or_else(|| {
        plot.beds
            .iter()
            .map(|bed| bed_light_fixture(&bed.id, 0.1))
            .collect()
    });
    simulate_season(&SeasonInput {
        site: site(),
        year: settings.year,
        plot,
        bed_light: &bed_light,
        catalog: catalog(),
        rules: rules(),
        rotation: &companions().rotation,
        history: &settings.history,
        season: settings.season,
        seed: settings.seed,
        frost_percentile: settings.frost_percentile,
        retail_price: settings.retail_price.as_ref(),
        economy_inputs: &settings.economy_inputs,
        functional_groups: &companions().functional_groups,
    })
}

/// `only`: the season and its first outcome
fn only(plot: &GardenPlot, settings: Settings) -> (SeasonResult, PlantingOutcome) {
    let result = run(plot, settings);
    let outcome = result.report.outcomes.first().cloned().expect("an outcome");
    (result, outcome)
}

/// `toBeCloseTo(expected, digits)`: within half a unit of the last digit asked for
fn assert_close_to(actual: f64, expected: f64, digits: i32) {
    assert!(
        (actual - expected).abs() < 10f64.powi(-digits) / 2.0,
        "{actual} isn't {expected} to {digits} digits"
    );
}

fn record(season: u32, crop_id: &str, harvested: bool) -> SeasonRecord {
    SeasonRecord {
        season,
        year: None,
        bed_id: "a".to_owned(),
        crop_id: crop_id.to_owned(),
        harvested,
    }
}

fn economy_of(result: &SeasonResult) -> &SeasonEconomy {
    result.report.economy.as_ref().expect("an economy")
}

// season.test.ts: one season of the garden, as a value

#[test]
fn harvests_a_tomato_in_a_typical_year_inside_the_literature_band_and_says_why() {
    let (result, outcome) = only(&one_bed(vec![sown("a", "tomato")]), Settings::default());
    assert_eq!(outcome.kind, OutcomeKind::Harvested);
    let band = outcome.band.as_ref().expect("a band");
    // a lone bed on bare ground is fully exposed, so the pests take their declared share
    assert_eq!(outcome.pest_pressure, 1.0);
    assert!(outcome.realized <= band.interval.upper);
    assert!(outcome.realized > band.interval.lower * 0.5);
    assert!(outcome.explanation.contains("% of full yield"));
    assert!(outcome.explanation.contains("Pests took"));
    assert_close_to(
        result.report.harvest_index.expect("a harvest index"),
        outcome.realized,
        6,
    );
    assert_eq!(result.report.energy_kwh, None);
    assert_eq!(result.report.advice.id, "pests");
    assert_eq!(result.report.advice.bed_id.as_deref(), Some("a"));
}

#[test]
fn replays_exactly_for_one_seed_and_differs_for_another() {
    let plot = one_bed(vec![sown("a", "tomato")]);
    let first = only(&plot, Settings::default()).1.realized;
    assert_eq!(only(&plot, Settings::default()).1.realized, first);
    let other = Settings {
        seed: 5,
        ..Settings::default()
    };
    assert_ne!(only(&plot, other).1.realized, first);
}

#[test]
fn kills_a_tender_crop_set_out_before_this_years_last_spring_frost() {
    // solanaceae are raised under cover for 42 days, so a day 60 sowing goes out on day 102,
    // before the fixture's day 125 last frost at the 20th percentile
    let (result, outcome) = only(
        &one_bed(vec![planting("a", "tomato", 60.0, 220.0, 260.0)]),
        Settings::default(),
    );
    assert_eq!(outcome.kind, OutcomeKind::Frosted);
    assert_eq!(outcome.realized, 0.0);
    assert!(outcome
        .explanation
        .contains("Sown under cover on day 60 and set out on day 102"));
    assert!(outcome.explanation.contains("frost-free window"));
    assert_eq!(result.report.advice.id, "frosted");
}

/// The example garden's tomato is sown on day 88 for a day 130 setting out and picked from
/// September, and a frost check at sowing would read it as a seedling in frozen ground every
/// season. A class the calendar raises under cover meets the frost on the day it goes out
#[test]
fn reads_an_indoor_start_as_set_out_after_the_raising_period_and_alive_at_sowing() {
    let (_, outcome) = only(
        &one_bed(vec![planting("a", "tomato", 100.0, 220.0, 260.0)]),
        Settings::default(),
    );
    assert_eq!(outcome.kind, OutcomeKind::Harvested);
    assert_eq!(outcome.frost_cut_day, None);
}

#[test]
fn says_a_harvest_window_that_runs_past_the_first_fall_frost_was_cut_short_with_the_day() {
    let (_, outcome) = only(
        &one_bed(vec![planting("a", "tomato", 140.0, 220.0, 300.0)]),
        Settings::default(),
    );
    assert_eq!(outcome.kind, OutcomeKind::Harvested);
    // the fixture's first fall frost at the 20th percentile
    assert_eq!(outcome.frost_cut_day, Some(280.0));
    assert!(outcome.explanation.contains(
        "The harvest runs to day 300 and the first fall frost came on day 280, which cut it short"
    ));
}

#[test]
fn leaves_a_late_sowing_unripe_when_the_season_this_year_is_too_short_for_it() {
    let (_, outcome) = only(
        &one_bed(vec![planting("a", "tomato", 240.0, 275.0, 279.0)]),
        Settings::default(),
    );
    assert_eq!(outcome.kind, OutcomeKind::Unripe);
    assert!(outcome.explanation.contains("days to mature"));
    // the 50 percent season holds 1,740 degree-days in 185 days, so tomato's 800 take 86 where the
    // 20 percent season gives them in 80
    let (_, outcome) = only(
        &one_bed(vec![planting("a", "tomato", 240.0, 275.0, 279.0)]),
        Settings {
            frost_percentile: ExceedancePercentile::P50,
            ..Settings::default()
        },
    );
    assert!(
        outcome.explanation.contains("about 86 days to mature"),
        "{}",
        outcome.explanation
    );
}

#[test]
fn starves_a_bed_the_panels_have_taken_below_the_crops_own_minimum() {
    let (_, outcome) = only(
        &one_bed(vec![sown("a", "tomato")]),
        Settings {
            bed_light: Some(vec![bed_light_fixture("a", 0.8)]),
            ..Settings::default()
        },
    );
    assert_eq!(outcome.kind, OutcomeKind::TooDark);
    assert!(outcome.explanation.contains("mol/m²/d"));
}

#[test]
fn cant_say_anything_about_a_bed_whose_light_hasnt_been_computed() {
    let (_, outcome) = only(
        &one_bed(vec![sown("a", "tomato")]),
        Settings {
            bed_light: Some(Vec::new()),
            ..Settings::default()
        },
    );
    assert_eq!(outcome.kind, OutcomeKind::Unlit);
}

#[test]
fn refuses_the_family_the_ground_remembers_in_years_by_family() {
    let constraint = companions()
        .rotation
        .iter()
        .find(|entry| entry.group_ref == "Solanaceae")
        .expect("a Solanaceae constraint");
    let interval = constraint.min_interval_years.unwrap_or(0);
    assert!(interval > 1);
    let first = run(&one_bed(vec![sown("a", "tomato")]), Settings::default());
    assert_eq!(first.records, vec![record(1, "tomato", true)]);
    let pepper = one_bed(vec![sown("a", "pepper-sweet")]);
    let after = |season: u32| Settings {
        history: first.records.clone(),
        season,
        ..Settings::default()
    };
    let (too_soon, outcome) = only(&pepper, after(2));
    assert_eq!(outcome.kind, OutcomeKind::Refused);
    assert!(outcome.explanation.contains(&constraint.pathogen));
    assert!(too_soon.records.is_empty());
    assert_eq!(too_soon.report.advice.id, "refused");
    assert_eq!(only(&pepper, after(interval)).1.kind, OutcomeKind::Refused);
    assert_ne!(
        only(&pepper, after(interval + 1)).1.kind,
        OutcomeKind::Refused
    );
}

/// How a potato fares in bed `a` in season 2, after this history
fn potato_after(history: Vec<SeasonRecord>) -> OutcomeKind {
    let settings = Settings {
        history,
        season: 2,
        ..Settings::default()
    };
    only(&one_bed(vec![sown("a", "potato")]), settings).1.kind
}

/// A tomato left out for shade never went in, so once the rows are opened a potato, of the same
/// family, goes into that bed the next season
#[test]
fn takes_a_potato_the_season_after_a_tomato_was_left_out_for_shade() {
    let (first, outcome) = only(
        &one_bed(vec![sown("a", "tomato")]),
        Settings {
            bed_light: Some(vec![bed_light_fixture("a", 0.8)]),
            ..Settings::default()
        },
    );
    assert_eq!(outcome.kind, OutcomeKind::TooDark);
    assert!(first.records.is_empty());
    assert_eq!(potato_after(first.records), OutcomeKind::Harvested);
    // a tomato that grew there still blocks it
    assert_eq!(
        potato_after(vec![record(1, "tomato", true)]),
        OutcomeKind::Refused
    );
}

/// The light is asked before the year's frost and the length of its season. A tomato set out on day
/// 87 is lost to the frost of day 125 in a lit bed, and one sown on day 240 doesn't ripen there, and
/// the ground remembers each, so no potato follows it. In a bed past its light limit neither goes
/// in, whatever the year: no record holds it, and a potato is harvested there the next season
#[test]
fn leaves_out_a_planting_past_its_light_limit_whatever_the_years_frost_would_do_to_it() {
    let set_out_early = one_bed(vec![planting("a", "tomato", 45.0, 220.0, 260.0)]);
    let sown_late = one_bed(vec![planting("a", "tomato", 240.0, 275.0, 279.0)]);
    for (plot, kind_in_the_light) in [
        (set_out_early, OutcomeKind::Frosted),
        (sown_late, OutcomeKind::Unripe),
    ] {
        let under = |bed_light: Vec<BedLight>| {
            let settings = Settings {
                bed_light: Some(bed_light),
                ..Settings::default()
            };
            only(&plot, settings)
        };
        let (lit, outcome) = under(vec![bed_light_fixture("a", 0.1)]);
        assert_eq!(outcome.kind, kind_in_the_light);
        assert_eq!(lit.records, [record(1, "tomato", false)]);
        assert_eq!(potato_after(lit.records), OutcomeKind::Refused);

        let (shaded, outcome) = under(vec![bed_light_fixture("a", 0.8)]);
        assert_eq!(outcome.kind, OutcomeKind::TooDark);
        assert_eq!(
            season_line(&shaded.report),
            "about 0% of full yield, not planted, light limit (1 of 1)"
        );
        assert_eq!(shaded.report.advice.id, "too-dark");
        assert!(shaded.records.is_empty());
        assert_eq!(potato_after(shaded.records), OutcomeKind::Harvested);

        // and a bed whose light isn't simulated yet says so first
        assert_eq!(under(Vec::new()).1.kind, OutcomeKind::Unlit);
    }
}

#[test]
fn lets_shade_pay_for_itself_in_a_year_that_is_water_limited_and_not_in_one_that_is_not() {
    // a fruiting vegetable at a fifth of shade: Laub's band for the group reaches above a full
    // crop there, and whether the season is allowed to say so is exactly the water flag
    let plot = one_bed(vec![sown("a", "tomato")]);
    let shaded = |year: &'static SeasonYear| Settings {
        year,
        bed_light: Some(vec![bed_light_fixture("a", 0.2)]),
        ..Settings::default()
    };
    assert!(dry_year().summary.water_limited);
    assert!(!wet_year().summary.water_limited);
    let thirsty = only(&plot, shaded(dry_year())).1;
    let soaked = only(&plot, shaded(wet_year())).1;
    assert_eq!(thirsty.kind, OutcomeKind::Harvested);
    assert_eq!(soaked.kind, OutcomeKind::Harvested);
    // the wet year's band is capped at a full crop before the seasonal PAR term widens it, so the
    // honest comparison holds the two bands against each other
    let upper = |outcome: &PlantingOutcome| outcome.band.as_ref().map(|band| band.interval.upper);
    assert!(upper(&thirsty).unwrap_or(0.0) > upper(&soaked).unwrap_or(2.0));
    assert!(upper(&thirsty).unwrap_or(0.0) > 1.0);
}

#[test]
fn presses_less_on_a_bed_whose_neighbors_are_unrelated_and_says_so() {
    let alone = one_bed(vec![sown("a", "tomato")]);
    let mixed = plot_fixture(vec![
        bed_fixture("a", vec![sown("a", "tomato")]),
        bed_fixture("b", vec![sown("b", "carrot")]),
        bed_fixture("c", vec![sown("c", "bean-pole")]),
    ]);
    let hemmed = only(&alone, Settings::default()).1;
    let eased = only(&mixed, Settings::default()).1;
    assert!(eased.pest_pressure < hemmed.pest_pressure);
    // same seed, same planting, same shade: the only difference is what grows around it
    assert!(eased.realized > hemmed.realized);
}

#[test]
fn records_a_trial_of_an_untested_rule_the_bed_actually_ran_and_pays_it_at_most_once() {
    let result = run(
        &one_bed(vec![sown("a", "tomato"), sown("a", "carrot")]),
        Settings::default(),
    );
    assert!(result
        .tried
        .iter()
        .any(|entry| entry.rule_id == "carrots-love-tomatoes"));
    for outcome in &result.report.outcomes {
        for rule_id in &outcome.tried {
            assert!(!outcome.companions.contains(rule_id));
        }
    }
}

#[test]
fn remembers_what_stood_in_the_ground_and_not_what_the_ground_refused() {
    // a pole bean is tender, so sowing it on day 100 loses it to the spring frost. A carrot would
    // have shrugged the same frost off, which is `frost_hardy` doing its job. The bed is in the
    // open, since a tenth of shade is past a pole bean's light limit and it would never go in
    let result = run(
        &one_bed(vec![
            sown("a", "tomato"),
            planting("a", "bean-pole", 100.0, 220.0, 260.0),
        ]),
        Settings {
            bed_light: Some(vec![bed_light_fixture("a", 0.0)]),
            history: vec![record(1, "pepper-hot", true)],
            season: 2,
            ..Settings::default()
        },
    );
    let kind_of = |crop_id: &str| {
        result
            .report
            .outcomes
            .iter()
            .find(|outcome| outcome.crop_id == crop_id)
            .map(|outcome| outcome.kind)
    };
    assert_eq!(kind_of("tomato"), Some(OutcomeKind::Refused));
    assert_eq!(kind_of("bean-pole"), Some(OutcomeKind::Frosted));
    let remembered: Vec<&str> = result
        .records
        .iter()
        .map(|entry| entry.crop_id.as_str())
        .collect();
    assert_eq!(remembered, ["bean-pole"]);
    assert!(!result.records[0].harvested);
}

#[test]
fn counts_a_planting_the_ground_refused_as_a_zero_in_the_harvest_share() {
    // the standing this feeds is a land equivalent ratio, counted per bed of ground, so a bed that
    // grew nothing counts as a zero in the mean, and ignoring a rotation warning stops being free
    let result = run(
        &one_bed(vec![sown("a", "tomato"), sown("a", "carrot")]),
        Settings {
            history: vec![record(1, "pepper-hot", true)],
            season: 2,
            ..Settings::default()
        },
    );
    let by_crop = |crop_id: &str| {
        result
            .report
            .outcomes
            .iter()
            .find(|outcome| outcome.crop_id == crop_id)
            .expect("an outcome for the crop")
    };
    assert_eq!(by_crop("tomato").kind, OutcomeKind::Refused);
    let carrot = by_crop("carrot");
    assert_eq!(carrot.kind, OutcomeKind::Harvested);
    assert!(carrot.realized > 0.0);
    assert_close_to(
        result.report.harvest_index.expect("a harvest index"),
        carrot.realized / 2.0,
        6,
    );
    // and the ground still remembers only what went into it
    let remembered: Vec<&str> = result
        .records
        .iter()
        .map(|entry| entry.crop_id.as_str())
        .collect();
    assert_eq!(remembered, ["carrot"]);
}

#[test]
fn leaves_a_standing_perennial_in_its_bed_and_asks_the_rotation_of_one_that_is_newly_planted() {
    // white rot never leaves an allium bed, so ramps re-sown every season would be refused their
    // own ground for forty years. Rotation is what follows a crop, and a perennial follows itself
    let plot = one_bed(vec![sown("a", "ramps")]);
    let after = |crop_id: &str| Settings {
        history: vec![record(1, crop_id, true)],
        season: 2,
        ..Settings::default()
    };
    let (stood, outcome) = only(&plot, after("ramps"));
    assert_ne!(outcome.kind, OutcomeKind::Refused);
    // the ground remembers it every season it stands
    let remembered: Vec<&str> = stood
        .records
        .iter()
        .map(|entry| entry.crop_id.as_str())
        .collect();
    assert_eq!(remembered, ["ramps"]);
    // an allium that isn't this one, last season, is a rotation question and is asked
    let planted = only(&plot, after("garlic")).1;
    assert_eq!(planted.kind, OutcomeKind::Refused);
    assert!(planted.explanation.contains("white rot"));
}

#[test]
fn counts_the_electricity_from_the_arrays_on_the_years_weather_and_reports_a_plain_season() {
    // three families that all clear their light minimum under a tenth of shade on this fixture, so
    // nothing but the panels and the pests is in the way of a plain season
    let plot = with_array(plot_fixture(vec![
        bed_fixture("a", vec![sown("a", "tomato")]),
        bed_fixture("b", vec![sown("b", "carrot")]),
        bed_fixture("c", vec![sown("c", "basil")]),
    ]));
    let result = run(&plot, Settings::default());
    assert!(result.report.energy_kwh.unwrap_or(0.0) > 0.0);
    assert_eq!(result.report.advice.id, "status");
    assert!(result.report.advice.text.contains("kWh"));
    assert!(result
        .report
        .outcomes
        .iter()
        .all(|outcome| outcome.kind == OutcomeKind::Harvested));
}

#[test]
fn has_nothing_to_say_about_an_empty_garden_but_where_to_start() {
    let result = run(&one_bed(Vec::new()), Settings::default());
    assert!(result.report.outcomes.is_empty());
    assert_eq!(result.report.harvest_index, None);
    assert_eq!(result.report.advice.id, "plant");
    assert!(result.tried.is_empty());
}

// season.test.ts: what a season costs. The economy sits below the standing and inside no score
// (Decision Record 14.2), and what's tested is which figures a season is entitled to

#[test]
fn costs_the_array_values_the_year_at_the_state_price_and_pays_it_back() {
    let result = run(
        &with_array(managed_plot()),
        Settings {
            retail_price: Some(ma_price()),
            ..Settings::default()
        },
    );
    let economy = economy_of(&result);
    let cost = economy.build_cost_usd.as_ref().expect("a build cost");
    assert!(cost.value().interval.lower > 0.0);
    assert!(cost.value().interval.upper > cost.value().interval.lower);
    assert_eq!(
        cost.value().dominant_source,
        UncertaintySource::MountStructure
    );
    // the value is the year's own kilowatt-hours at the price that was passed in, and nothing else
    let value = economy.electricity_value.expect("an electricity value");
    assert_close_to(
        value,
        result.report.energy_kwh.unwrap_or(0.0) * ma_price().usd_per_kwh.value(),
        6,
    );
    assert_eq!(economy.price, Some(PriceInUse::Retail(ma_price())));
    assert_eq!(economy.installed_cost, None);
    let Some(PaybackYears::Benchmark(payback)) = &economy.payback_years else {
        panic!("no benchmark payback: {:?}", economy.payback_years);
    };
    assert_close_to(
        payback.value().interval.lower,
        cost.value().interval.lower / value,
        6,
    );
    assert!(!economy.management_tasks.is_empty());
}

/// A typed tariff is the grower's own figure and outranks the state average, whatever the currency
#[test]
fn values_the_year_at_a_typed_tariff_over_the_state_price_stamped_as_the_growers_own() {
    let result = run(
        &with_array(managed_plot()),
        Settings {
            retail_price: Some(ma_price()),
            economy_inputs: typed(Some(0.4), "EUR", None),
            ..Settings::default()
        },
    );
    let economy = economy_of(&result);
    assert_eq!(
        economy.price,
        Some(PriceInUse::Typed(TypedPrice {
            source_id: UserSourceId::User,
            per_kwh: 0.4,
            currency: "EUR".to_owned(),
        }))
    );
    assert_close_to(
        economy.electricity_value.expect("an electricity value"),
        result.report.energy_kwh.unwrap_or(0.0) * 0.4,
        6,
    );
    // the benchmark cost is in US dollars, so a tariff in euros has nothing to pay back against
    assert_eq!(economy.payback_years, None);
}

#[test]
fn pays_a_typed_cost_back_at_a_typed_tariff_in_the_same_currency_as_a_point() {
    let result = run(
        &with_array(managed_plot()),
        Settings {
            economy_inputs: typed(Some(0.4), "EUR", Some(8000.0)),
            ..Settings::default()
        },
    );
    let economy = economy_of(&result);
    assert_eq!(
        economy.installed_cost,
        Some(TypedCost {
            source_id: UserSourceId::User,
            amount: 8000.0,
            currency: "EUR".to_owned(),
        })
    );
    // the benchmark band is still computed and kept beside the typed figure
    assert!(economy.build_cost_usd.is_some());
    let Some(PaybackYears::Typed(payback)) = economy.payback_years else {
        panic!("no typed payback: {:?}", economy.payback_years);
    };
    assert_close_to(
        payback.years,
        8000.0 / economy.electricity_value.unwrap_or(1.0),
        6,
    );
}

#[test]
fn reads_a_cleared_or_zero_field_as_nothing_typed() {
    let result = run(
        &with_array(managed_plot()),
        Settings {
            retail_price: Some(ma_price()),
            economy_inputs: typed(Some(0.0), "USD", Some(0.0)),
            ..Settings::default()
        },
    );
    let economy = economy_of(&result);
    assert_eq!(economy.price, Some(PriceInUse::Retail(ma_price())));
    assert_eq!(economy.installed_cost, None);
}

#[test]
fn costs_the_array_and_values_nothing_where_no_price_reaches_the_site() {
    let result = run(&with_array(managed_plot()), Settings::default());
    let economy = economy_of(&result);
    assert!(economy.build_cost_usd.is_some());
    assert_eq!(economy.electricity_value, None);
    assert_eq!(economy.price, None);
    // no electricity value means no payback figure
    assert_eq!(economy.payback_years, None);
    assert!(!economy.management_tasks.is_empty());
}

#[test]
fn has_jobs_and_no_money_at_all_for_a_garden_with_no_panels() {
    let result = run(
        &managed_plot(),
        Settings {
            retail_price: Some(ma_price()),
            ..Settings::default()
        },
    );
    let economy = economy_of(&result);
    assert_eq!(economy.build_cost_usd, None);
    assert_eq!(economy.electricity_value, None);
    assert_eq!(economy.payback_years, None);
    assert!(!economy.management_tasks.is_empty());
}

/// A report is written to storage and read back, so every figure in it has to be plain JSON
#[test]
fn survives_being_written_to_storage_and_read_back() {
    let result = run(
        &with_array(managed_plot()),
        Settings {
            retail_price: Some(ma_price()),
            ..Settings::default()
        },
    );
    let economy = economy_of(&result);
    let text = serde_json::to_string(economy).expect("the economy writes");
    let back: SeasonEconomy = serde_json::from_str(&text).expect("the economy reads back");
    assert_eq!(&back, economy);
}

#[test]
fn lists_each_job_once_in_the_words_of_the_rules_that_actually_applied() {
    // the same pairing in two beds is still one job to learn
    let two = plot_fixture(vec![
        bed_fixture("a", vec![sown("a", "cabbage"), sown("a", "nasturtium")]),
        bed_fixture("b", vec![sown("b", "cabbage"), sown("b", "nasturtium")]),
    ]);
    let result = run(&two, Settings::default());
    let tasks = &economy_of(&result).management_tasks;
    let mut distinct = tasks.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), tasks.len());
    let from_rules: Vec<&String> = companions()
        .rules
        .iter()
        .flat_map(|rule| &rule.core().scope().requires_management)
        .collect();
    for task in tasks {
        assert!(from_rules.contains(&task), "{task} is no rule's job");
    }
    assert!(
        tasks.contains(&"Destroy or treat infested nasturtium before aphids disperse".to_owned())
    );
    // and a garden nothing asks anything of says so with an empty list
    let plain = run(&one_bed(vec![sown("a", "tomato")]), Settings::default());
    assert!(economy_of(&plain).management_tasks.is_empty());
}

// year.test.ts: the years a season can be run on

#[test]
fn summarizes_the_typical_year_as_no_single_year_off_the_site_it_was_given() {
    let summary = &typical().summary;
    assert_eq!(summary.year, None);
    assert_eq!(summary.gdd_base_10c, site().season_gdd.p20.base_10c);
    assert_eq!(summary.water_limited, site().water_limitation.limited);
    assert!(!summary.rain_measured);
}

#[test]
fn summarizes_a_measured_year_off_the_site_as_it_was_that_year() {
    let hot = &record_years()[0];
    assert_eq!(hot.summary.year, Some(2018));
    assert_eq!(hot.summary.label, "2018");
    assert!(hot.summary.rain_measured);
    assert_close_to(hot.summary.rainfall_mm, 0.02 * 8760.0, 0);
    assert_eq!(hot.site.normals.normals_period, "2018");
}

#[test]
fn names_the_extremes_by_the_sites_own_measures() {
    let year_of = |choice: YearChoice| {
        choose_year(choice, typical(), record_years(), 0.0)
            .summary
            .year
    };
    assert_eq!(year_of(YearChoice::Hottest), Some(2018));
    // neither 2019 nor 2020 has a day above 30 C, so the season's heat tells them apart
    assert_eq!(year_of(YearChoice::Coolest), Some(2019));
    assert_eq!(year_of(YearChoice::Driest), Some(2018));
    assert_eq!(year_of(YearChoice::Wettest), Some(2019));
}

/// A warm year with one freezing night in June. Its season's heat is counted from that night, so it
/// comes to less than a cool year's, while it has more days above 30 C than any
#[test]
fn names_the_hottest_and_coolest_years_by_the_hot_days_their_cards_print() {
    let mut weather = synthetic_year(2021, 12.5, 0.08);
    weather.dry_bulb_c[160 * 24 + 4] = -1.0;
    let years = [
        record_years()[0].clone(),
        record_years()[2].clone(),
        measured_season_year(site(), 2021, &weather),
    ];
    let [warm, cool, late_frost] = years.each_ref().map(|year| &year.summary);
    assert!(late_frost.gdd_base_10c < cool.gdd_base_10c);
    assert!(late_frost.heat_days_above_30c > warm.heat_days_above_30c);
    let year_of = |choice: YearChoice| choose_year(choice, typical(), &years, 0.0).summary.year;
    assert_eq!(year_of(YearChoice::Hottest), late_frost.year);
    assert_eq!(year_of(YearChoice::Coolest), cool.year);
}

#[test]
fn draws_a_random_year_from_the_record_with_the_number_it_is_handed_and_replays_it() {
    let years = record_years();
    let year_at = |draw: f64| choose_year(YearChoice::Random, typical(), years, draw);
    assert_eq!(year_at(0.0).summary.year, Some(2018));
    assert_eq!(year_at(0.99).summary.year, Some(2020));
    assert!(std::ptr::eq(year_at(0.5), year_at(0.5)));
}

#[test]
fn falls_back_to_the_typical_year_where_the_source_kept_no_measured_ones() {
    for choice in YEAR_CHOICES {
        assert!(std::ptr::eq(
            choose_year(choice, typical(), &[], 0.3),
            typical()
        ));
    }
}

// coach.test.ts: one season in one line

fn coach_outcome(kind: OutcomeKind, index: usize) -> PlantingOutcome {
    PlantingOutcome {
        bed_id: "bed-a".to_owned(),
        planting_id: format!("p-{index}"),
        crop_id: "tomato".to_owned(),
        kind,
        band: None,
        realized: 0.0,
        pest_pressure: 0.0,
        drought_penalty: 0.0,
        companions: Vec::new(),
        tried: Vec::new(),
        explanation: String::new(),
        frost_cut_day: None,
    }
}

/// The year `coach.test.ts` writes its reports in, 2018 with 400 mm of rain
fn coach_year() -> YearSummary {
    YearSummary {
        year: Some(2018),
        label: "2018".to_owned(),
        rainfall_mm: 400.0,
        rain_measured: true,
        reference_et_mm: 900.0,
        water_index: 0.6,
        water_limited: true,
        gdd_base_10c: 1800.0,
        frost_free_days: 150.0,
        last_spring_freeze: 120.0,
        first_fall_freeze: 280.0,
        heat_days_above_30c: 20.0,
    }
}

fn coach_report(
    kinds: &[OutcomeKind],
    harvest_index: Option<f64>,
    energy_kwh: Option<f64>,
) -> SeasonReport {
    SeasonReport {
        season: 1,
        year: coach_year(),
        outcomes: kinds
            .iter()
            .enumerate()
            .map(|(index, &kind)| coach_outcome(kind, index))
            .collect(),
        harvest_index,
        energy_kwh,
        energy_share: None,
        advice: agv_agro::types::Advice {
            id: "status".to_owned(),
            text: String::new(),
            bed_id: None,
        },
        economy: None,
    }
}

#[test]
fn gives_the_harvest_the_electricity_and_what_didnt_come_in() {
    use OutcomeKind::{Frosted, Harvested};
    let line = season_line(&coach_report(
        &[Harvested, Frosted, Frosted],
        Some(0.42),
        Some(3900.0),
    ));
    assert_eq!(
        line,
        "about 40% of full yield, about 3,900 kWh, lost to frost (2 of 3)"
    );
}

#[test]
fn names_the_commonest_reason_and_not_every_reason() {
    use OutcomeKind::{Frosted, TooDark};
    let line = season_line(&coach_report(&[TooDark, TooDark, Frosted], Some(0.1), None));
    assert!(line.contains("not planted, light limit (2 of 3)"));
    assert!(!line.contains("frost"));
}

#[test]
fn says_nothing_about_panels_there_are_none_of_or_losses_there_were_none_of() {
    let line = season_line(&coach_report(&[OutcomeKind::Harvested], Some(0.9), None));
    assert_eq!(line, "about 90% of full yield");
}

#[test]
fn reads_as_a_sentence_for_the_kinds_whose_label_is_a_clause() {
    use OutcomeKind::{Climate, Harvested};
    let line = season_line(&coach_report(
        &[Climate, Climate, Harvested],
        Some(0.3),
        None,
    ));
    assert_eq!(
        line,
        "about 30% of full yield, not planted, climate limit (2 of 3)"
    );
}

#[test]
fn doesnt_report_a_harvest_from_a_season_with_nothing_in_the_ground() {
    let line = season_line(&coach_report(&[], None, Some(1200.0)));
    assert_eq!(line, "nothing in the ground, about 1,200 kWh");
}

// coach.test.ts: money, said as loosely as it's known. The browser's `money` writes the currency's
// symbol through `Intl.NumberFormat`, and the four cases of its own are its figures: two
// significant figures, thousands grouped, no cents, 0 for a figure that isn't one, and the code
// before the figure where the runtime has no format. `approx_kwh` rounds and groups the same way

/// The figures of the four `money` cases ("rounds to two figures so a guess never reads as a
/// quote", "separates thousands and never shows cents", "writes a typed currency in its own
/// symbol, to the same two figures" and "falls back to the code before the figure when the
/// runtime has no format for it"), each the TypeScript's expected text without its symbol
#[test]
fn money_rounds_to_two_figures_and_groups_thousands_as_approx_kwh_does() {
    for (amount, figure) in [
        (4712.0, "4,700"),
        (5981.44, "6,000"),
        (365.76, "370"),
        (14.3, "14"),
        (1_234_567.0, "1,200,000"),
        (0.0, "0"),
        (f64::NAN, "0"),
        (1234.0, "1,200"),
    ] {
        assert_eq!(
            approx_kwh(amount),
            format!("about {figure} kWh"),
            "{amount}"
        );
    }
}

#[test]
fn says_a_harvest_share_to_the_nearest_five_with_about() {
    assert_eq!(approx_percent(0.62), "about 60%");
    assert_eq!(approx_percent(0.42), "about 40%");
}

#[test]
fn says_a_year_of_electricity_to_the_same_two_figures_with_about() {
    assert_eq!(approx_kwh(37_850.0), "about 38,000 kWh");
    assert_eq!(approx_kwh(4_120.0), "about 4,100 kWh");
    assert_eq!(approx_kwh(985.0), "about 990 kWh");
    assert_eq!(approx_kwh(0.0), "about 0 kWh");
}

// score.test.ts: where the garden stands

fn band_of(lower: f64, upper: f64) -> Banded {
    banded(
        interval(lower, upper),
        0.95,
        IntervalKind::Confidence,
        UncertaintySource::CropResponse,
        Vec::new(),
    )
}

/// A full-yield harvest by default: the filler that costs a shortfall scenario nothing
fn score_outcome(kind: OutcomeKind) -> PlantingOutcome {
    PlantingOutcome {
        bed_id: "bed-1".to_owned(),
        planting_id: "planting-1".to_owned(),
        crop_id: "crop-1".to_owned(),
        kind,
        band: None,
        realized: if kind == OutcomeKind::Harvested {
            1.0
        } else {
            0.0
        },
        pest_pressure: 0.0,
        drought_penalty: 0.0,
        companions: Vec::new(),
        tried: Vec::new(),
        explanation: String::new(),
        frost_cut_day: None,
    }
}

fn harvested(realized: f64, pest_pressure: f64, drought_penalty: f64) -> PlantingOutcome {
    PlantingOutcome {
        realized,
        pest_pressure,
        drought_penalty,
        ..score_outcome(OutcomeKind::Harvested)
    }
}

/// Left unsaid, the outcomes are one harvested planting at the given share, carrying a published
/// band a tenth either side of it, so a standing read off these reports has a ratio band to read
fn score_report(
    season: u32,
    harvest_index: Option<f64>,
    energy_share: Option<f64>,
    outcomes: Option<Vec<PlantingOutcome>>,
) -> SeasonReport {
    let outcomes = outcomes.unwrap_or_else(|| match harvest_index {
        None => Vec::new(),
        Some(index) => vec![PlantingOutcome {
            band: Some(band_of(index - 0.1, index + 0.1)),
            ..harvested(index, 0.0, 0.0)
        }],
    });
    SeasonReport {
        season,
        year: YearSummary {
            year: None,
            label: "a typical year".to_owned(),
            rainfall_mm: 900.0,
            rain_measured: false,
            reference_et_mm: 700.0,
            water_index: 0.2,
            water_limited: false,
            gdd_base_10c: 1600.0,
            frost_free_days: 155.0,
            last_spring_freeze: 125.0,
            first_fall_freeze: 280.0,
            heat_days_above_30c: 12.0,
        },
        outcomes,
        harvest_index,
        energy_kwh: energy_share.map(|_| 1000.0),
        energy_share,
        advice: agv_agro::types::Advice {
            id: "status".to_owned(),
            text: String::new(),
            bed_id: None,
        },
        economy: None,
    }
}

fn seasons(food: Option<f64>, energy: Option<f64>, count: u32) -> Vec<SeasonReport> {
    (1..=count)
        .map(|season| score_report(season, food, energy, None))
        .collect()
}

/// The same outcomes, repeated across every one of the seasons the standing is read from
fn seasons_with_outcomes(outcomes: &[PlantingOutcome]) -> Vec<SeasonReport> {
    (1..=SEASONS_TO_STAND)
        .map(|season| score_report(season, Some(0.4), Some(0.6), Some(outcomes.to_vec())))
        .collect()
}

fn ler_of(standing: &agv_agro::simulation::Standing) -> &Banded {
    standing.ler.as_ref().expect("a land equivalent ratio")
}

/// Whether the text holds a figure with two decimals, `/\d\.\d\d/`
fn has_two_decimals(text: &str) -> bool {
    text.as_bytes().windows(4).any(|window| {
        window[0].is_ascii_digit()
            && window[1] == b'.'
            && window[2].is_ascii_digit()
            && window[3].is_ascii_digit()
    })
}

#[test]
fn reads_nothing_into_fewer_seasons_than_the_rule_asks_for() {
    let standing = standing_of(&seasons(Some(0.8), Some(0.6), SEASONS_TO_STAND - 1));
    assert!(!standing.complete);
    assert!(standing.verdict.contains("of 5 seasons"));
    assert_close_to(ler_of(&standing).interval.lower, 1.3, 6);
    assert_close_to(ler_of(&standing).interval.upper, 1.5, 6);
}

#[test]
fn sums_the_crop_partial_and_the_electricity_partial_the_way_the_planner_does() {
    let standing = standing_of(&seasons(Some(0.7), Some(0.8), SEASONS_TO_STAND));
    assert_close_to(standing.food.expect("a food term"), 0.7, 6);
    assert_close_to(standing.energy.expect("an energy term"), 0.8, 6);
    // the published band a tenth either side of 0.7, plus the electricity term
    assert_close_to(ler_of(&standing).interval.lower, 1.4, 6);
    assert_close_to(ler_of(&standing).interval.upper, 1.6, 6);
    assert!(standing.food_floor_held);
    assert!(standing.verdict.contains("share the ground"));
    assert!(standing
        .verdict
        .contains("Land equivalent ratio 1.4 to 1.6 (Dupraz et al. 2011)"));
    assert!(!has_two_decimals(&standing.verdict));
}

#[test]
fn bands_the_ratio_from_the_published_bands_the_seasons_carried_with_the_draws_left_out() {
    let outcomes = [
        PlantingOutcome {
            band: Some(band_of(0.5, 0.9)),
            ..harvested(0.6, 0.0, 0.0)
        },
        // never grew, so it carries no band and counts as zero at both bounds
        score_outcome(OutcomeKind::Refused),
    ];
    // `seasons_with_outcomes` fixes the electricity share at 0.6
    let standing = standing_of(&seasons_with_outcomes(&outcomes));
    let ler = ler_of(&standing);
    assert_close_to(ler.interval.lower, (0.5 + 0.0) / 2.0 + 0.6, 6);
    assert_close_to(ler.interval.upper, (0.9 + 0.0) / 2.0 + 0.6, 6);
    assert_eq!(ler.confidence, 0.95);
    assert_eq!(ler.interval_kind, IntervalKind::Confidence);
    assert_eq!(ler.dominant_source, UncertaintySource::CropResponse);
}

#[test]
fn says_the_ratio_to_one_decimal_as_a_range_and_as_one_figure_where_the_bounds_meet() {
    assert_eq!(ler_words(&band_of(1.1234, 1.4321)), "1.1 to 1.4");
    assert_eq!(ler_words(&band_of(1.04, 1.06)), "1.0 to 1.1");
    assert_eq!(ler_words(&band_of(0.6, 0.6)), "0.6");
}

#[test]
fn refuses_to_let_a_solar_farm_win_by_taking_every_bed() {
    let standing = standing_of(&seasons(
        Some(FOOD_FLOOR - 0.1),
        Some(1.3),
        SEASONS_TO_STAND,
    ));
    assert!(ler_of(&standing).interval.lower > 1.0);
    assert!(!standing.food_floor_held);
    assert!(standing.verdict.contains("shade the beds too much"));
}

#[test]
fn has_no_ratio_to_offer_an_ordinary_garden_or_an_empty_one() {
    let ordinary = standing_of(&seasons(Some(0.9), None, SEASONS_TO_STAND));
    assert_eq!(ordinary.ler, None);
    assert!(ordinary
        .verdict
        .contains("no land equivalent ratio to report"));
    let bare = standing_of(&seasons(None, Some(0.9), SEASONS_TO_STAND));
    assert_eq!(bare.food, None);
    assert!(bare.verdict.contains("nothing in the ground"));
    assert_eq!(standing_of(&[]).seasons, 0);
}

#[test]
fn averages_only_the_seasons_that_had_the_term_to_average() {
    let mixed = [
        score_report(1, Some(0.8), None, None),
        score_report(2, None, Some(0.7), None),
        score_report(3, Some(0.6), Some(0.5), None),
    ];
    let standing = standing_of(&mixed);
    assert_close_to(standing.food.expect("a food term"), 0.7, 6);
    assert_close_to(standing.energy.expect("an energy term"), 0.6, 6);
}

// score.test.ts: shortfall_of, what each cause cost, pooled over the reports

#[test]
fn reads_a_share_of_every_planned_planting_for_the_causes_that_never_grew() {
    let outcomes = vec![
        score_outcome(OutcomeKind::Refused),
        score_outcome(OutcomeKind::Refused),
        score_outcome(OutcomeKind::Frosted),
        score_outcome(OutcomeKind::Harvested),
    ];
    let shortfall = shortfall_of(&[score_report(1, Some(0.5), Some(0.5), Some(outcomes))]);
    assert_close_to(shortfall.rotation, 0.5, 6);
    assert_close_to(shortfall.frost, 0.25, 6);
    assert_eq!(shortfall.climate_soil, 0.0);
    assert_eq!(shortfall.unripe, 0.0);
    assert_eq!(shortfall.shade, 0.0);
}

#[test]
fn reads_pests_drought_and_the_rest_off_only_the_harvested_plantings() {
    let outcomes = vec![
        harvested(0.6, 0.5, 0.1),
        score_outcome(OutcomeKind::Refused),
    ];
    let shortfall = shortfall_of(&[score_report(1, Some(0.5), Some(0.5), Some(outcomes))]);
    // pest_yield_loss(0.5) is 0.5 times the app's own pest-loss-at-full-pressure scale, 0.4: 0.2
    assert_close_to(shortfall.pests, 0.2, 6);
    assert_close_to(shortfall.drought, 0.1, 6);
    // shortfall 1 - 0.6 = 0.4, minus 0.2 pests minus 0.1 drought leaves 0.1 for the shade band
    assert_close_to(shortfall.light, 0.1, 6);
}

#[test]
fn is_all_zero_with_nothing_planned() {
    assert_eq!(
        shortfall_of(&[score_report(1, None, None, Some(Vec::new()))]),
        Shortfall {
            rotation: 0.0,
            climate_soil: 0.0,
            frost: 0.0,
            unripe: 0.0,
            shade: 0.0,
            pests: 0.0,
            drought: 0.0,
            light: 0.0,
        }
    );
}

// score.test.ts: the failing verdict names its largest cause

fn many(kind: OutcomeKind, count: usize) -> Vec<PlantingOutcome> {
    vec![score_outcome(kind); count]
}

#[test]
fn names_the_rotation_rule_when_refusals_are_what_cost_the_most() {
    let outcomes = [
        many(OutcomeKind::Refused, 12),
        many(OutcomeKind::Harvested, 21),
    ]
    .concat();
    let standing = standing_of(&seasons_with_outcomes(&outcomes));
    assert!(standing.verdict.contains("rotation rule"));
    assert!(standing
        .verdict
        .contains("12 of 33 plantings a season on average"));
}

#[test]
fn names_frost_when_frost_is_what_cost_the_most() {
    let outcomes = [
        many(OutcomeKind::Frosted, 15),
        many(OutcomeKind::Harvested, 18),
    ]
    .concat();
    let standing = standing_of(&seasons_with_outcomes(&outcomes));
    assert!(standing.verdict.contains("Most of the loss was frost"));
}

#[test]
fn names_crops_that_ran_out_of_season_when_that_is_what_cost_the_most() {
    let outcomes = [
        many(OutcomeKind::Unripe, 10),
        many(OutcomeKind::Harvested, 5),
    ]
    .concat();
    let standing = standing_of(&seasons_with_outcomes(&outcomes));
    assert!(standing.verdict.contains("ran out of season"));
}

#[test]
fn names_pests_when_the_harvested_plantings_lost_most_of_their_yield_to_pests() {
    let outcomes = vec![harvested(0.6, 1.0, 0.0); 10];
    let standing = standing_of(&seasons_with_outcomes(&outcomes));
    assert!(standing.verdict.contains("Most of the loss was pests"));
}

#[test]
fn names_dry_soil_when_the_harvested_plantings_lost_most_of_their_yield_to_drought() {
    let outcomes = vec![harvested(0.5, 0.0, 0.5); 10];
    let standing = standing_of(&seasons_with_outcomes(&outcomes));
    assert!(standing.verdict.contains("Most of the loss was dry soil"));
}

#[test]
fn falls_back_to_the_panels_sentence_for_shade_and_for_a_climate_or_soil_gate() {
    let shaded = standing_of(&seasons_with_outcomes(&many(OutcomeKind::TooDark, 10)));
    assert!(shaded.verdict.contains("shade the beds too much"));
    let gated = standing_of(&seasons_with_outcomes(&many(OutcomeKind::Climate, 10)));
    assert!(gated.verdict.contains("shade the beds too much"));
}

// beyond the TypeScript's cases: the same seed and garden give the same season, twelve seasons of
// the example plot replay the TypeScript's, and the coach and the season say what it said

/// What the example garden saved: its simulation state, frost percentile and money inputs
struct Saved {
    simulation: SimulationState,
    frost_percentile: ExceedancePercentile,
    economy_inputs: EconomyInputs,
}

fn saved() -> Saved {
    let design = example_design();
    Saved {
        simulation: serde_json::from_value(design["simulation"].clone())
            .expect("the saved simulation reads as a SimulationState"),
        frost_percentile: serde_json::from_value(design["frostPercentile"].clone())
            .expect("the saved frost percentile reads"),
        economy_inputs: serde_json::from_value(design["economyInputs"].clone())
            .expect("the saved money inputs read"),
    }
}

/// Season `season` of the example plot after `history`, as `src/state/store.ts` runs one: the
/// year drawn with `unit(seed, season, 11)` from the measured years, of which there are none
/// here, so the typical year, at the saved frost percentile and money inputs. Every bed sits under
/// a tenth of shade on the testkit's site, as the TypeScript's replay ran it
fn example_season(
    saved: &Saved,
    plot: &GardenPlot,
    history: &[SeasonRecord],
    season: u32,
    seed: u32,
) -> SeasonResult {
    let bed_light: Vec<BedLight> = plot
        .beds
        .iter()
        .map(|bed| bed_light_fixture(&bed.id, 0.1))
        .collect();
    let year = choose_year(
        saved.simulation.year_choice,
        typical(),
        &[],
        unit(seed as i32, season as i32, 11),
    );
    simulate_season(&SeasonInput {
        site: site(),
        year,
        plot,
        bed_light: &bed_light,
        catalog: catalog(),
        rules: rules(),
        rotation: &companions().rotation,
        history,
        season,
        seed,
        frost_percentile: saved.frost_percentile,
        retail_price: None,
        economy_inputs: &saved.economy_inputs,
        functional_groups: &companions().functional_groups,
    })
}

#[test]
fn gives_the_same_season_for_the_same_seed_and_garden_and_moves_a_draw_for_another_seed() {
    let saved = saved();
    let plot = example_plot();
    let seed = saved.simulation.seed;
    let first = example_season(&saved, &plot, &[], 1, seed);
    assert_eq!(example_season(&saved, &plot, &[], 1, seed), first);
    // the next season reads the first one's records, so the rotation and the standing perennials
    // replay too
    let second = example_season(&saved, &plot, &first.records, 2, seed);
    assert_eq!(
        example_season(&saved, &plot, &first.records, 2, seed),
        second
    );
    let reseeded = example_season(&saved, &plot, &[], 1, seed + 1);
    assert_eq!(reseeded.report.outcomes.len(), first.report.outcomes.len());
    assert!(first
        .report
        .outcomes
        .iter()
        .zip(&reseeded.report.outcomes)
        .any(|(one, other)| one.realized != other.realized));
}

/// The example plot with the ten plantings it held when the TypeScript ran it, since a new bake of
/// the example garden can move a date or change a crop
fn replayed_plot() -> GardenPlot {
    let mut plot = example_plot();
    let ran: [&[(&str, f64, f64, f64)]; 4] = [
        &[
            ("tomato", 88.0, 249.0, 305.0),
            ("lablab", 130.0, 263.0, 305.0),
            ("napa-cabbage", 93.0, 163.0, 177.0),
        ],
        &[
            ("brussels-sprouts", 132.0, 277.0, 291.0),
            ("lentil", 93.0, 193.0, 207.0),
        ],
        &[
            ("ramps", 87.0, 113.0, 119.0),
            ("teaberry", 91.0, 244.0, 274.0),
        ],
        &[
            ("tomatillo", 88.0, 249.0, 305.0),
            ("chervil", 93.0, 143.0, 157.0),
            ("aronia", 91.0, 245.0, 266.0),
        ],
    ];
    assert_eq!(plot.beds.len(), ran.len());
    for (bed, crops) in plot.beds.iter_mut().zip(ran) {
        bed.plantings = crops
            .iter()
            .map(|&(crop_id, sow, start, end)| Planting {
                id: format!("{}:{crop_id}:{sow}", bed.id),
                ..planting(&bed.id, crop_id, sow, start, end)
            })
            .collect();
    }
    plot
}

/// What the TypeScript's twelve seasons of the example plot printed, season by season: the
/// harvest index and the season line
const REPLAY: [(f64, &str); 12] = [
    (
        0.6724276527653408,
        "about 65% of full yield, about 32,000 kWh, not planted, light limit (2 of 10)",
    ),
    (
        0.3244368145790925,
        "about 30% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.3206096459501457,
        "about 30% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.7085114799082642,
        "about 70% of full yield, about 32,000 kWh, not planted, light limit (2 of 10)",
    ),
    (
        0.33764621418438573,
        "about 35% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.3327609765011852,
        "about 35% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.6773975207132837,
        "about 70% of full yield, about 32,000 kWh, not planted, light limit (2 of 10)",
    ),
    (
        0.3350808790004586,
        "about 35% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.3260237446408964,
        "about 35% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.6600820070831585,
        "about 65% of full yield, about 32,000 kWh, not planted, light limit (2 of 10)",
    ),
    (
        0.3427853566922053,
        "about 35% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
    (
        0.33018757399045784,
        "about 35% of full yield, about 32,000 kWh, not planted, rotation rule (4 of 10)",
    ),
];

/// The outcomes of a season where every family may go in. Lablab and lentil never clear their
/// light limit under a tenth of shade
const OPEN_SEASON: [(&str, OutcomeKind); 10] = [
    ("bed-1:tomato:88", OutcomeKind::Harvested),
    ("bed-1:lablab:130", OutcomeKind::TooDark),
    ("bed-1:napa-cabbage:93", OutcomeKind::Harvested),
    ("bed-2:brussels-sprouts:132", OutcomeKind::Harvested),
    ("bed-2:lentil:93", OutcomeKind::TooDark),
    ("bed-3:ramps:87", OutcomeKind::Harvested),
    ("bed-3:teaberry:91", OutcomeKind::Harvested),
    ("bed-4:tomatillo:88", OutcomeKind::Harvested),
    ("bed-4:chervil:93", OutcomeKind::Harvested),
    ("bed-4:aronia:91", OutcomeKind::Harvested),
];

/// The two seasons after an open one, while the Solanaceae and the brassicas wait out their three
/// years
const ROTATION_SEASON: [(&str, OutcomeKind); 10] = [
    ("bed-1:tomato:88", OutcomeKind::Refused),
    ("bed-1:lablab:130", OutcomeKind::TooDark),
    ("bed-1:napa-cabbage:93", OutcomeKind::Refused),
    ("bed-2:brussels-sprouts:132", OutcomeKind::Refused),
    ("bed-2:lentil:93", OutcomeKind::TooDark),
    ("bed-3:ramps:87", OutcomeKind::Harvested),
    ("bed-3:teaberry:91", OutcomeKind::Harvested),
    ("bed-4:tomatillo:88", OutcomeKind::Refused),
    ("bed-4:chervil:93", OutcomeKind::Harvested),
    ("bed-4:aronia:91", OutcomeKind::Harvested),
];

/// The jobs the trap crop and the undersown cover ask for in an open season, in the order the
/// rules were met
const OPEN_SEASON_TASKS: [&str; 4] = [
    "Destroy, vacuum or treat the trap crop at a defined pest density",
    "Site the trap crop at the plot edge, away from the main crop",
    "Undersow with a low non-host cover such as white clover",
    "Raise irrigation and fertility to offset cover-crop competition",
];

const SOLANACEAE_REFUSED: &str = "This crop family grew here too recently and the soil still carries Verticillium and Fusarium wilts, early blight, bacterial canker. The family needs 3 years off this bed (Verticillium and Fusarium wilts, early blight, bacterial canker)";
const BRASSICA_REFUSED: &str = "This crop family grew here too recently and the soil still carries clubroot. The family needs 3 years off this bed (Plasmodiophora brassicae (clubroot))";
const TOO_DARK: &str = "Panels and anything drawn take 10 percent of the light at this crop's height over the season, above the 10 percent limit set for this kind of crop";
const FROST_CUT_AT_305: &str = "The harvest runs to day 305 and the first fall frost came on day 295, which cut it short. The yield drawn still counts the whole harvest window, with nothing taken off for the days lost";
const STOOD: &str =
    "This perennial stood in the bed from last season, so the rotation rule doesn't apply to it";

/// A harvest's explanation: the draw's sentence for a tenth of shade, then the rest
fn drawn(share: &str, rest: &[&str]) -> String {
    [format!(
        "about {share} of full yield: a random draw within the published range for 10% shade"
    )]
    .into_iter()
    .chain(rest.iter().map(|&part| part.to_owned()))
    .collect::<Vec<_>>()
    .join(". ")
}

/// Native libm differs by platform in the last place, so the replay matches the TypeScript to 12
/// digits, and exactly on macOS. The harvest index and the year's electricity both go through it
fn assert_replayed(got: Option<f64>, wanted: f64, season: u32) {
    assert!(
        got.is_some_and(|index| (index - wanted).abs() <= wanted.abs() * 1e-12),
        "season {season}: got {got:?}, wanted {wanted}"
    );
}

/// Twelve seasons of the example plot on its saved seed, the way the store runs them, with the
/// ground remembering. Every season's records are the plantings that went into the ground,
/// harvested or lost, and the history grows by exactly those, while a planting refused or left out
/// leaves no trace. The TypeScript ran the same twelve seasons on the same fixtures, and every
/// kind, draw, line, advice, job and count below is what it printed, to the bit, with two
/// exceptions. The chain now counts both faces of a row and the sky and ground the next row hides,
/// so the year's kilowatt-hours are the chain's own. And a planting past its light limit is left
/// out now, where the TypeScript counted it as grown, so its words are newer and no record holds it
#[test]
fn replays_twelve_seasons_of_the_example_plot_on_its_saved_seed_as_the_typescript_did() {
    use OutcomeKind::{Harvested, Refused, TooDark};
    let saved = saved();
    assert_eq!(saved.simulation.seed, 1);
    assert_eq!(saved.simulation.year_choice, YearChoice::Typical);
    assert_eq!(saved.frost_percentile, ExceedancePercentile::P50);
    let plot = replayed_plot();
    let seed = saved.simulation.seed;
    let mut history: Vec<SeasonRecord> = Vec::new();
    let mut tally = [(Harvested, 0), (TooDark, 0), (Refused, 0)];
    for (season, (harvest_index, line)) in (1..).zip(REPLAY) {
        let result = example_season(&saved, &plot, &history, season, seed);
        let report = &result.report;
        let went_in: Vec<&PlantingOutcome> = report
            .outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome.kind,
                    Harvested | OutcomeKind::Frosted | OutcomeKind::Unripe | OutcomeKind::Unlit
                )
            })
            .collect();
        assert_eq!(result.records.len(), went_in.len(), "season {season}");
        for (record, outcome) in result.records.iter().zip(&went_in) {
            assert_eq!(record.season, season);
            assert_eq!(record.year, report.year.year);
            assert_eq!(record.bed_id, outcome.bed_id);
            assert_eq!(record.crop_id, outcome.crop_id);
            assert_eq!(record.harvested, outcome.kind == Harvested);
        }
        let before = history.len();
        history.extend(result.records.iter().cloned());
        assert_eq!(history.len(), before + went_in.len());

        let open = season % 3 == 1;
        let kinds: Vec<(&str, OutcomeKind)> = report
            .outcomes
            .iter()
            .map(|outcome| (outcome.planting_id.as_str(), outcome.kind))
            .collect();
        assert_eq!(
            kinds,
            if open { OPEN_SEASON } else { ROTATION_SEASON },
            "season {season}"
        );
        for outcome in &report.outcomes {
            for (kind, count) in &mut tally {
                *count += usize::from(outcome.kind == *kind);
            }
        }
        assert_replayed(report.harvest_index, harvest_index, season);
        assert_eq!(season_line(report), line, "season {season}");
        assert_replayed(report.energy_kwh, 31652.41910864249, season);
        assert_replayed(report.energy_share, 0.9654202823958695, season);
        assert_eq!(
            result.tried.len(),
            if open { 18 } else { 9 },
            "season {season}"
        );
        let tasks = &economy_of(&result).management_tasks;
        if open {
            assert_eq!(tasks, &OPEN_SEASON_TASKS);
            assert_eq!(report.advice.id, "too-dark");
            assert_eq!(
                report.advice.text,
                "2 plantings were left out because their beds are past the crops' light limits. Choose a more shade-tolerant crop, or space the panel rows wider."
            );
        } else {
            assert!(tasks.is_empty(), "season {season}");
            assert_eq!(report.advice.id, "refused");
            assert_eq!(
                report.advice.text,
                format!("A rotation rule blocked a planting in Bed 1. {SOLANACEAE_REFUSED}. Move that crop family to another bed, or plant an unrelated family there.")
            );
        }
        assert_eq!(report.advice.bed_id.as_deref(), Some("bed-1"));

        let explanations: Vec<&str> = report
            .outcomes
            .iter()
            .map(|outcome| outcome.explanation.as_str())
            .collect();
        let suppressed = |share: &str| {
            format!("A companion planting cut pest pressure to {share} of the untreated level")
        };
        if season == 1 {
            assert_eq!(
                explanations,
                [
                    drawn(
                        "80%",
                        &[FROST_CUT_AT_305, "Pests took 5%", &suppressed("70%")]
                    ),
                    TOO_DARK.to_owned(),
                    drawn("90%", &["Pests took 4%", &suppressed("50%")]),
                    drawn("85%", &["Pests took 4%", &suppressed("50%")]),
                    TOO_DARK.to_owned(),
                    drawn("80%", &["Pests took 5%"]),
                    drawn("90%", &["Pests took 5%"]),
                    drawn("85%", &[FROST_CUT_AT_305, "Pests took 7%"]),
                    drawn("65%", &["Pests took 3%"]),
                    drawn("90%", &["Pests took 3%"]),
                ]
            );
        }
        if season == 2 {
            assert_eq!(
                explanations,
                [
                    SOLANACEAE_REFUSED.to_owned(),
                    TOO_DARK.to_owned(),
                    BRASSICA_REFUSED.to_owned(),
                    BRASSICA_REFUSED.to_owned(),
                    TOO_DARK.to_owned(),
                    drawn("80%", &["Pests took 5%", STOOD]),
                    drawn("90%", &["Pests took 5%", STOOD]),
                    SOLANACEAE_REFUSED.to_owned(),
                    drawn("65%", &["Pests took 3%"]),
                    drawn("90%", &["Pests took 3%", STOOD]),
                ]
            );
        }
    }
    // the 64 harvests are remembered, and the 24 plantings left out for light and the 32 refusals
    // aren't
    assert_eq!(tally, [(Harvested, 64), (TooDark, 24), (Refused, 32)]);
    assert_eq!(history.len(), 64);
}

/// A report as the TypeScript probe built them: a tomato in each outcome, half a crop where it
/// was harvested, in season 3
fn probe_outcome(kind: OutcomeKind, bed_id: &str, index: usize) -> PlantingOutcome {
    PlantingOutcome {
        bed_id: bed_id.to_owned(),
        realized: if kind == OutcomeKind::Harvested {
            0.5
        } else {
            0.0
        },
        explanation: format!("planting {index}"),
        ..coach_outcome(kind, index)
    }
}

fn pressed(outcome: PlantingOutcome, pest_pressure: f64, drought_penalty: f64) -> PlantingOutcome {
    PlantingOutcome {
        pest_pressure,
        drought_penalty,
        ..outcome
    }
}

fn probe_report(
    outcomes: Vec<PlantingOutcome>,
    harvest_index: f64,
    energy_kwh: Option<f64>,
    year: YearSummary,
) -> SeasonReport {
    SeasonReport {
        season: 3,
        outcomes,
        harvest_index: Some(harvest_index),
        energy_kwh,
        year,
        ..coach_report(&[], None, None)
    }
}

/// Three reports built to reach the branches a tie or a threshold decides: two kinds tied for the
/// commonest loss, frost ranked over shade, the first of two equally thirsty beds, a pest pressure
/// and a water shortage exactly at their thresholds, a bed that is no longer on the plot, and the
/// rain written in inches. The strings are what the TypeScript's `seasonLine` and `advise` printed
#[test]
fn says_the_line_and_the_advice_of_three_reports_byte_for_byte_as_the_typescript_does() {
    use OutcomeKind::{Frosted, Harvested, TooDark, Unlit};
    let labeled = |id: &str, label: &str| Bed {
        label: label.to_owned(),
        ..bed_fixture(id, Vec::new())
    };
    let plot = plot_fixture(vec![
        labeled("bed-a", "East bed"),
        labeled("bed-b", "North bed"),
    ]);
    let cases = [
        (
            probe_report(
                vec![
                    probe_outcome(TooDark, "bed-a", 1),
                    probe_outcome(Frosted, "bed-b", 2),
                    probe_outcome(Frosted, "bed-b", 3),
                    probe_outcome(TooDark, "bed-a", 4),
                    probe_outcome(Harvested, "bed-c", 5),
                ],
                0.6249,
                Some(4120.0),
                coach_year(),
            ),
            "about 60% of full yield, about 4,100 kWh, not planted, light limit (2 of 5)",
            "frosted",
            "2 plantings lost to frost. The last spring frost fell on day 120 of the year and the first fall frost on day 280. Sow later, harvest earlier, or choose a frost-hardy crop.",
            Some("bed-b"),
        ),
        (
            probe_report(
                vec![
                    pressed(probe_outcome(Harvested, "bed-a", 1), 0.5, 0.0),
                    pressed(probe_outcome(Harvested, "bed-b", 2), 0.2, 0.15),
                    pressed(probe_outcome(Harvested, "bed-c", 3), 0.0, 0.15),
                ],
                0.875,
                None,
                YearSummary {
                    rainfall_mm: 1098.4,
                    reference_et_mm: 230.2,
                    ..coach_year()
                },
            ),
            "about 90% of full yield",
            "thirsty",
            "North bed ran short of water in the dry spells between rains. Over the year 1098 mm (43 in) of rain fell against 230 mm (9.1 in) of evaporative demand. The soil holds only so much of a downpour, so the bed dried out between rains. Water it, or move it under the panels, which cut that demand.",
            Some("bed-b"),
        ),
        (
            probe_report(
                vec![
                    pressed(probe_outcome(Harvested, "bed-a", 1), 0.6, 0.1),
                    probe_outcome(Unlit, "bed-gone", 2),
                    probe_outcome(Harvested, "bed-b", 3),
                ],
                0.3333,
                Some(37_850.0),
                YearSummary {
                    year: None,
                    label: "a typical year".to_owned(),
                    ..coach_year()
                },
            ),
            "about 35% of full yield, about 38,000 kWh, light not simulated yet (1 of 3)",
            "status",
            "2 of 3 plantings harvested in a typical year, averaging about 35% of full yield across all 3. The panels made about 38,000 kWh.",
            None,
        ),
    ];
    for (report, line, id, text, bed_id) in cases {
        assert_eq!(season_line(&report), line);
        let advice = advise(
            &report.outcomes,
            &report.year,
            &plot,
            report.harvest_index,
            report.energy_kwh,
        );
        assert_eq!(advice.id, id);
        assert_eq!(advice.text, text);
        assert_eq!(advice.bed_id.as_deref(), bed_id);
    }
}

/// The outcomes the replay never meets, in the words the TypeScript's season printed on these
/// fixtures, with the two tomato draws of the seed case and the advice of four plain seasons. The
/// status line's kilowatt-hours are the chain's own, which now counts both faces of a row
#[test]
fn says_what_the_typescripts_season_said_on_these_fixtures_word_for_word() {
    let tomato = one_bed(vec![sown("a", "tomato")]);
    let tomato_at =
        |sow: f64, start: f64, end: f64| one_bed(vec![planting("a", "tomato", sow, start, end)]);
    let said = |plot: &GardenPlot, settings: Settings| only(plot, settings).1.explanation;
    let after = |crop_id: &str| Settings {
        history: vec![record(1, crop_id, true)],
        season: 2,
        ..Settings::default()
    };
    assert_eq!(
        said(&tomato_at(60.0, 220.0, 260.0), Settings::default()),
        "Sown under cover on day 60 and set out on day 102, outside this year's frost-free window from day 125 to day 280. tomato doesn't tolerate frost"
    );
    // in the open, since a tenth of shade is past a pole bean's light limit
    assert_eq!(
        run(
            &one_bed(vec![sown("a", "tomato"), planting("a", "bean-pole", 100.0, 220.0, 260.0)]),
            Settings {
                bed_light: Some(vec![bed_light_fixture("a", 0.0)]),
                ..after("pepper-hot")
            },
        )
        .report
        .outcomes[1]
            .explanation,
        "Sown on day 100, outside this year's frost-free window from day 125 to day 280. pole bean doesn't tolerate frost"
    );
    assert_eq!(
        said(&tomato_at(240.0, 275.0, 279.0), Settings::default()),
        "tomato needs about 80 days to mature here and this sowing had 40 before the first fall frost"
    );
    assert_eq!(
        said(&tomato_at(140.0, 220.0, 300.0), Settings::default()),
        "about 60% of full yield: a random draw within the published range for 10% shade. The harvest runs to day 300 and the first fall frost came on day 280, which cut it short. The yield drawn still counts the whole harvest window, with nothing taken off for the days lost. Pests took 40%"
    );
    assert_eq!(
        said(
            &tomato,
            Settings {
                bed_light: Some(vec![bed_light_fixture("a", 0.8)]),
                ..Settings::default()
            },
        ),
        "Only 5.6 mol/m²/d reaches this crop's height in May, under the floor of 15.0 the planner sets for it"
    );
    assert_eq!(
        said(
            &tomato,
            Settings {
                bed_light: Some(Vec::new()),
                ..Settings::default()
            },
        ),
        "The light in this bed hasn't been simulated yet. Run the light simulation first"
    );
    // a pathogen no rest period clears, with the rule's own control in the sentence
    assert_eq!(
        said(&one_bed(vec![sown("a", "ramps")]), after("garlic")),
        "white rot survives in this soil for 20 to 40 years, and no rest period clears it. Exclusion only: clean sets, clean tools, no soil movement. Experimentally, diallyl disulfide germination stimulants deplete sclerotia in the absence of a host (Sclerotium cepivorum (white rot))"
    );

    assert_eq!(
        only(&tomato, Settings::default()).1.realized,
        0.5837147846736943
    );
    let reseeded = Settings {
        seed: 5,
        ..Settings::default()
    };
    assert_eq!(only(&tomato, reseeded).1.realized, 0.5396550848753046);

    let advice_of = |plot: &GardenPlot| {
        let advice = run(plot, Settings::default()).report.advice;
        (advice.id, advice.text, advice.bed_id)
    };
    assert_eq!(
        advice_of(&tomato),
        (
            "pests".to_owned(),
            "Pest pressure reached 100% in a. Too much of this plot is one crop family. Plant an unrelated family in the beds around it, or undersow it.".to_owned(),
            Some("a".to_owned()),
        )
    );
    assert_eq!(
        advice_of(&plot_fixture(vec![
            bed_fixture("a", vec![sown("a", "tomato")]),
            bed_fixture("b", vec![sown("b", "carrot")]),
            bed_fixture("c", vec![sown("c", "bean-pole")]),
        ])),
        (
            "too-dark".to_owned(),
            "1 planting was left out because its bed is past the crop's light limit. Choose a more shade-tolerant crop, or space the panel rows wider.".to_owned(),
            Some("c".to_owned()),
        )
    );
    assert_eq!(
        advice_of(&with_array(plot_fixture(vec![
            bed_fixture("a", vec![sown("a", "tomato")]),
            bed_fixture("b", vec![sown("b", "carrot")]),
            bed_fixture("c", vec![sown("c", "basil")]),
        ]))),
        (
            "status".to_owned(),
            "3 of 3 plantings harvested in a typical year, averaging about 60% of full yield across all 3. The panels made about 1,200 kWh.".to_owned(),
            None,
        )
    );
    assert_eq!(
        advice_of(&one_bed(Vec::new())),
        (
            "plant".to_owned(),
            "Nothing is planted. Put a crop in a bed, then run a season.".to_owned(),
            None,
        )
    );
}

/// The standing's four verdicts whole: before the fifth season, after five with nothing planted,
/// and with the yield floor held and missed. None names an interface, so the planner and the game
/// print the same words
#[test]
fn says_the_standing_in_words_that_name_no_interface() {
    let verdict = |food: Option<f64>, energy: Option<f64>, count: u32| {
        standing_of(&seasons(food, energy, count)).verdict
    };
    assert_eq!(
        verdict(Some(0.8), Some(0.6), SEASONS_TO_STAND - 1),
        "4 of 5 seasons run. After 5 seasons the standing says whether beds and panels together beat either one alone."
    );
    assert_eq!(
        verdict(None, Some(0.9), SEASONS_TO_STAND),
        "5 seasons run with nothing in the ground. Plant something, then run another season."
    );
    assert_eq!(
        verdict(Some(0.7), Some(0.8), SEASONS_TO_STAND),
        "Over 5 seasons the beds averaged about 70% of full yield. The panels made 80% of the electricity a solar farm on this land would. Land equivalent ratio 1.4 to 1.6 (Dupraz et al. 2011). The beds stayed above the 50% yield floor, so the panels share the ground."
    );
    assert_eq!(
        verdict(Some(FOOD_FLOOR - 0.1), Some(1.3), SEASONS_TO_STAND),
        "Over 5 seasons the beds averaged about 40% of full yield, below the 50% yield floor. The panels made 130% of the electricity a solar farm on this land would. The panels shade the beds too much: open the rows, or move the beds out from under them."
    );
}

// what a true folklore claim borrows: a size only from a measured rule that moves a harvest the way
// its valence says, no more than that rule does to a harvest, and nothing where the claim's notes
// say it adds no bonus

fn folklore(id: &str) -> &'static FolkloreCompanionRule {
    rules()
        .folklore
        .iter()
        .find(|rule| rule.id == id)
        .unwrap_or_else(|| panic!("no folklore rule {id}"))
}

/// The shipped rules with one claim changed by `edit`
fn rules_with(
    claim_id: &str,
    edit: impl Fn(&mut FolkloreCompanionRule),
) -> PartitionedCompanionRules {
    let mut edited = rules().clone();
    let claim = edited
        .folklore
        .iter_mut()
        .find(|rule| rule.id == claim_id)
        .unwrap_or_else(|| panic!("no folklore rule {claim_id}"));
    edit(claim);
    edited
}

/// A claim a paper contradicts, which is false in every garden
fn contradicted(rule: &mut FolkloreCompanionRule) {
    rule.contradicted_by = vec!["a-paper".to_owned()];
}

/// The blueberry's outcome in one bed of acid soil, which it needs, beside `neighbor`, under these
/// rules at seed 0, where both blueberry claims are true
fn blueberry_beside(neighbor: &str, rules: &PartitionedCompanionRules) -> PlantingOutcome {
    let mut bed = bed_fixture("a", vec![sown("a", "blueberry"), sown("a", neighbor)]);
    bed.soil.ph_units = 5.0;
    let plot = plot_fixture(vec![bed]);
    let bed_light = vec![bed_light_fixture("a", 0.1)];
    let result = simulate_season(&SeasonInput {
        site: site(),
        year: typical(),
        plot: &plot,
        bed_light: &bed_light,
        catalog: catalog(),
        rules,
        rotation: &companions().rotation,
        history: &[],
        season: 1,
        seed: 0,
        frost_percentile: ExceedancePercentile::P20,
        retail_price: None,
        economy_inputs: &default_economy_inputs(),
        functional_groups: &companions().functional_groups,
    });
    let blueberry = result
        .report
        .outcomes
        .into_iter()
        .find(|outcome| outcome.crop_id == "blueberry")
        .expect("the blueberry has an outcome");
    assert_eq!(blueberry.kind, OutcomeKind::Harvested);
    blueberry
}

/// Sweetfern fixes nitrogen, and the one measured rule of its kind measures the share of a legume's
/// nitrogen a neighbor takes up, 0.05 to 0.15. That isn't a harvest, and read as one it would cut
/// the blueberry by nine tenths, so it lends nothing. The true claim is a trial that changes no
/// number, and the harvest is the one a garden where a paper contradicts the claim gets
#[test]
fn a_true_sweetfern_claim_leaves_the_blueberry_harvest_as_it_is() {
    let claim = "sweetfern-nitrogen-to-blueberry";
    assert!(hidden_truth(folklore(claim), 0));
    let true_here = blueberry_beside("sweetfern", rules());
    let false_here = blueberry_beside("sweetfern", &rules_with(claim, contradicted));
    assert!(true_here.tried.iter().any(|id| id == claim));
    assert_eq!(true_here.realized, false_here.realized);
    assert_eq!(true_here.explanation, false_here.explanation);
    assert!(!true_here.explanation.contains("multiplied the yield"));
}

/// The acid guild's notes say the acid soil its two shrubs share is already a pH term, so the rule
/// adds no second bonus, and a true claim borrows nothing. Its median peer is the three sisters'
/// LER of 1.2, which would beat the 0.9 that rule nets in a bed. The harvest is the one a garden
/// where a paper contradicts the claim gets
#[test]
fn a_true_acid_guild_claim_adds_nothing_to_the_blueberry_harvest() {
    let claim = "acid-guild-blueberry-lingonberry";
    assert!(hidden_truth(folklore(claim), 0));
    let true_here = blueberry_beside("lingonberry", rules());
    let false_here = blueberry_beside("lingonberry", &rules_with(claim, contradicted));
    assert!(true_here.tried.iter().any(|id| id == claim));
    assert_eq!(true_here.realized, false_here.realized);
    assert_eq!(true_here.explanation, false_here.explanation);
    assert!(!true_here.explanation.contains("multiplied the yield"));
}

/// Without the acid guild's notes the claim borrows, from the measured rules of its kind that raise
/// a harvest once their competition is paid. The cereal and legume LER nets 1.27 less 0.25, which
/// is 1.02, and the three sisters' nets 1.2 less 0.3, which cuts a harvest and can't lend. So a
/// true claim multiplies the blueberry by 1.02, what the rule it borrows from does in a bed
#[test]
fn a_true_claim_does_to_a_harvest_what_the_rule_it_borrows_from_does() {
    let claim = "acid-guild-blueberry-lingonberry";
    let unnoted = |rule: &mut FolkloreCompanionRule| rule.notes = None;
    let true_here = blueberry_beside("lingonberry", &rules_with(claim, unnoted));
    let false_here = blueberry_beside(
        "lingonberry",
        &rules_with(claim, |rule| {
            unnoted(rule);
            contradicted(rule);
        }),
    );
    assert!(true_here
        .explanation
        .contains("The companion rules that applied multiplied the yield by 1.02"));
    assert_close_to(true_here.realized / false_here.realized, 1.27 - 0.25, 12);
}
