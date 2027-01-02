//! The game's first place, Amherst, read from `game/assets/places/amherst/` the way the game's
//! `rules` crate reads it, with the ported season run on its typical year and on each measured
//! year.
//!
//! The files are what `scripts/write-place.mjs` wrote from the planner's own site lookup, so these
//! hold the reader and the season to them. The place is read at run time from a path under
//! `CARGO_MANIFEST_DIR`, as an asset is, and only the catalog, the companions, the fixture plot
//! and its bed light are compiled in. A year is 8,760 hours: the planner drops February 29, so
//! every year sits on the same day grid, the typical one laid on 2024 included. The season prints
//! its outcomes per year under `cargo test -p agv-agro --test place_spec -- --nocapture`

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use agv_agro::clock::month_of_day;
use agv_agro::place::{load_place, parse_place, Place, PlaceError, PlacePart};
use agv_agro::simulation::{
    default_economy_inputs, measured_season_year, simulate_season, typical_year, SeasonInput,
    SeasonYear,
};
use agv_agro::site::{site_for_year, DEFAULT_FROST_PERCENTILE, EXCEEDANCE_PERCENTILES};
use agv_agro::types::{
    partition_companion_rules, BedLight, Crop, GardenPlot, ResolvedCompanions, WeatherSourceId,
    WeatherYear,
};
use serde::Deserialize;
use serde_json::Value;

const CATALOG: &str = include_str!("../../../data/crops.resolved.json");
const COMPANIONS: &str = include_str!("../../../data/companions.resolved.json");
const PLOT: &str = include_str!("fixtures/plot.json");
const BED_LIGHT: &str = include_str!("fixtures/bed-light.json");

const HOURS: usize = 8760;

/// The place's directory, found from this crate's as the game finds it from its own
fn amherst_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game/assets/places/amherst")
}

fn amherst() -> &'static Place {
    static PLACE: OnceLock<Place> = OnceLock::new();
    PLACE.get_or_init(|| load_place(&amherst_dir()).unwrap_or_else(|error| panic!("{error}")))
}

fn file(name: &str) -> String {
    std::fs::read_to_string(amherst_dir().join(name))
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The typical year and then each measured year, each with the name a failure prints
fn every_year(place: &Place) -> Vec<(String, &WeatherYear)> {
    std::iter::once(("the typical year".to_owned(), &place.typical))
        .chain(
            place
                .years
                .iter()
                .map(|(year, weather)| (year.to_string(), weather)),
        )
        .collect()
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

/// Each hour at which the clock changes, with the offset it changes to
fn clock_changes(offsets: &[i32]) -> Vec<(usize, i32)> {
    offsets
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0] != pair[1])
        .map(|(hour, pair)| (hour + 1, pair[1]))
        .collect()
}

/// The resolved catalog's crops, read here because the library never reads a file
#[derive(Deserialize)]
struct ResolvedCatalog {
    crops: Vec<Crop>,
}

#[test]
fn amherst_reads_with_the_label_point_and_elevation_its_site_file_holds() {
    let place = amherst();
    let raw: Value = serde_json::from_str(&file("site.json")).expect("site.json is JSON");
    assert_eq!(place.slug, "amherst");
    assert_eq!(raw["label"], place.site.label.as_str());
    assert_eq!(
        raw["location"]["latitudeDeg"],
        place.site.location.latitude_deg
    );
    assert_eq!(
        raw["location"]["longitudeDeg"],
        place.site.location.longitude_deg
    );
    assert_eq!(raw["elevationM"].as_f64(), place.site.elevation_m);
    // the temperate example garden's own site, which the lookup was run for
    assert_eq!(place.site.label, "Amherst, Massachusetts");
    assert_eq!(place.site.location.latitude_deg, 42.3736);
    assert_eq!(place.site.location.longitude_deg, -72.5199);
    assert_eq!(place.provenance.label, place.site.label);
    assert_eq!(place.provenance.location, place.site.location);
}

#[test]
fn the_provenance_names_the_years_and_credits_every_part_the_site_holds_an_answer_from() {
    let place = amherst();
    let provenance = &place.provenance;
    assert_eq!(provenance.slug, place.slug);
    assert_eq!(provenance.script, "scripts/write-place.mjs");
    // the two sources that carry measured years, the only two the script reaches for weather
    assert!(matches!(
        provenance.weather.source,
        WeatherSourceId::OpenMeteo | WeatherSourceId::NasaPower
    ));
    let years: Vec<u32> = place.years.iter().map(|(year, _)| *year).collect();
    assert_eq!(years, (2015..=2024).collect::<Vec<_>>());
    // the typical year takes each month from one of the measured years
    let typical = &provenance.weather.typical.years_covered;
    assert_eq!(typical.len(), 12);
    assert!(
        typical.iter().all(|year| years.contains(year)),
        "{typical:?}"
    );
    for entry in &provenance.weather.years {
        assert_eq!(entry.years_covered, [entry.year]);
        assert!(entry.dataset_label.ends_with(&entry.year.to_string()));
    }
    let parts: Vec<PlacePart> = provenance
        .upstreams
        .iter()
        .map(|upstream| upstream.part)
        .collect();
    let credited = |part: PlacePart| parts.contains(&part);
    assert!(credited(PlacePart::Weather) && credited(PlacePart::FrostNormals));
    assert!(credited(PlacePart::Hardiness) && credited(PlacePart::Koppen));
    // a part with nothing behind it credits nobody: the assumed loam, an empty botanical area
    assert_eq!(credited(PlacePart::Soil), place.site.soil.is_map_soil());
    assert_eq!(
        credited(PlacePart::BotanicalArea),
        place.site.botanical_area.is_some()
    );
    for upstream in &provenance.upstreams {
        assert!(!upstream.license.is_empty() && !upstream.attribution.is_empty());
    }
}

#[test]
fn every_year_has_8760_hours_in_every_column_from_its_new_year() {
    let place = amherst();
    assert_eq!(place.years.len(), 10);
    for (name, weather) in every_year(place) {
        let columns = [
            ("utcMillis", weather.utc_millis.len()),
            ("ghiWM2", weather.ghi_w_m2.len()),
            ("dniWM2", weather.dni_w_m2.len()),
            ("dhiWM2", weather.dhi_w_m2.len()),
            ("dryBulbC", weather.dry_bulb_c.len()),
            ("dewPointC", weather.dew_point_c.len()),
            ("windSpeedMS", weather.wind_speed_m_s.len()),
            ("pressureMb", weather.pressure_mb.len()),
            (
                "precipMm",
                weather.precip_mm.as_ref().map_or(HOURS, Vec::len),
            ),
            ("offsetMinutes", weather.offset_minutes.len()),
        ];
        for (column, length) in columns {
            assert_eq!(length, HOURS, "{name}: {column}");
        }
        assert_eq!(weather.source, place.provenance.weather.source, "{name}");
    }
    // `src/data/tmy.ts` lays the typical year on 2024 and each measured year on its own
    assert_eq!(place.typical.utc_millis[0], new_year_utc_millis(2024));
    for (year, weather) in &place.years {
        assert_eq!(weather.utc_millis[0], new_year_utc_millis(*year), "{year}");
    }
}

#[test]
fn each_hours_clock_keeps_new_yorks_daylight_saving_and_changes_twice_a_year() {
    let place = amherst();
    // a zone without daylight saving would keep one offset all year. New York's changes twice
    assert_eq!(place.site.timezone, "America/New_York");
    let standard = (place.site.utc_offset_hours * 60.0) as i32;
    assert_eq!(standard, -300);
    for (name, weather) in every_year(place) {
        assert_eq!(
            weather.utc_offset_hours, place.site.utc_offset_hours,
            "{name}"
        );
        assert_eq!(
            weather.offset_minutes[0], standard,
            "{name}: January keeps standard time"
        );
        let changes = clock_changes(&weather.offset_minutes);
        let &[(spring, summer), (fall, winter)] = changes.as_slice() else {
            panic!(
                "{name}: the clock changed {} times, {changes:?}",
                changes.len()
            );
        };
        assert_eq!((summer, winter), (standard + 60, standard), "{name}");
        // on the second Sunday of March and the first of November, read on the 365-day grid
        assert_eq!(month_of_day((spring / 24) as f64), 3, "{name}: {spring}");
        assert_eq!(month_of_day((fall / 24) as f64), 11, "{name}: {fall}");
    }
}

#[test]
fn each_measured_year_gives_a_site_with_finite_frost_dates_and_degree_days() {
    let place = amherst();
    for (year, weather) in &place.years {
        let site = site_for_year(&place.site, *year, weather);
        assert_eq!(site.normals.normals_period, year.to_string());
        assert!(!site.frost.is_empty(), "{year}");
        for curve in &site.frost {
            for percentile in EXCEEDANCE_PERCENTILES {
                let dates = [
                    *curve.last_spring_freeze.at(percentile),
                    *curve.first_fall_freeze.at(percentile),
                    *curve.frost_free_days.at(percentile),
                ];
                assert!(
                    dates.iter().all(|day| day.is_finite()),
                    "{year} at {} C: {dates:?}",
                    curve.threshold_c
                );
            }
        }
        // a year's own freezing dates, the same at every percentile, fall where a Massachusetts
        // year's do: the last in spring between March and June, the first between September and
        // November
        let freezing = &site.frost[0];
        let spring = *freezing.last_spring_freeze.at(DEFAULT_FROST_PERCENTILE);
        let fall = *freezing.first_fall_freeze.at(DEFAULT_FROST_PERCENTILE);
        assert!((59.0..181.0).contains(&spring), "{year}: {spring}");
        assert!((243.0..334.0).contains(&fall), "{year}: {fall}");
        let gdd = *site.season_gdd.at(DEFAULT_FROST_PERCENTILE);
        assert!(
            gdd.base_4c.is_finite() && gdd.base_10c.is_finite(),
            "{year}"
        );
        assert!(
            gdd.base_4c > gdd.base_10c && gdd.base_10c > 0.0,
            "{year}: {gdd:?}"
        );
    }
}

#[test]
fn the_season_runs_on_the_typical_year_and_on_every_measured_year_with_every_planting() {
    let place = amherst();
    let catalog = serde_json::from_str::<ResolvedCatalog>(CATALOG)
        .expect("data/crops.resolved.json reads as the resolved catalog")
        .crops;
    let companions: ResolvedCompanions = serde_json::from_str(COMPANIONS)
        .expect("data/companions.resolved.json reads as the resolved companions");
    let rules = partition_companion_rules(&companions.rules);
    let plot: GardenPlot = serde_json::from_str(PLOT).expect("plot.json reads as a GardenPlot");
    let light: BedLight =
        serde_json::from_str(BED_LIGHT).expect("bed-light.json reads as a BedLight");
    let bed_light: Vec<BedLight> = plot
        .beds
        .iter()
        .map(|bed| BedLight {
            bed_id: bed.id.clone(),
            ..light.clone()
        })
        .collect();
    let economy_inputs = default_economy_inputs();
    let planted: usize = plot.beds.iter().map(|bed| bed.plantings.len()).sum();

    let typical = typical_year(&place.site, &place.typical);
    let measured: Vec<SeasonYear> = place
        .years
        .iter()
        .map(|(year, weather)| measured_season_year(&place.site, *year, weather))
        .collect();
    for year in std::iter::once(&typical).chain(&measured) {
        let result = simulate_season(&SeasonInput {
            site: &place.site,
            year,
            plot: &plot,
            bed_light: &bed_light,
            catalog: &catalog,
            rules: &rules,
            rotation: &companions.rotation,
            history: &[],
            season: 1,
            seed: 1,
            frost_percentile: DEFAULT_FROST_PERCENTILE,
            retail_price: None,
            economy_inputs: &economy_inputs,
            functional_groups: &companions.functional_groups,
        });
        let report = &result.report;
        let label = &report.year.label;
        assert_eq!(report.outcomes.len(), planted, "{label}");
        // the plot's one array makes power on any year's sun
        assert!(
            report.energy_kwh.is_some_and(|kwh| kwh > 0.0),
            "{label}: {:?}",
            report.energy_kwh
        );
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for outcome in &report.outcomes {
            *counts.entry(format!("{:?}", outcome.kind)).or_default() += 1;
        }
        println!(
            "{label}: {counts:?}, harvest index {:?}, {:?} kWh",
            report.harvest_index, report.energy_kwh
        );
    }
}

#[test]
fn a_place_refuses_years_the_provenance_doesnt_name_and_names_the_file_that_doesnt_parse() {
    let place = amherst();
    let (site, typical, provenance) = (
        file("site.json"),
        file("typical.json"),
        file("provenance.json"),
    );
    let texts: Vec<(u32, String)> = place
        .years
        .iter()
        .map(|(year, _)| (*year, file(&format!("years/{year}.json"))))
        .collect();
    let years: Vec<(u32, &str)> = texts
        .iter()
        .map(|(year, text)| (*year, text.as_str()))
        .collect();
    let parsed =
        parse_place(&site, &typical, &years, &provenance).unwrap_or_else(|error| panic!("{error}"));
    assert!(
        parsed == *place,
        "the files parse as the place load_place read"
    );

    let short = parse_place(&site, &typical, &years[1..], &provenance).err();
    assert!(
        matches!(&short, Some(PlaceError::Years { given, named }) if given.len() + 1 == named.len()),
        "{short:?}"
    );
    let broken = parse_place("{}", &typical, &years, &provenance).err();
    assert!(
        matches!(&broken, Some(PlaceError::Parse { file, .. }) if file == "site.json"),
        "{broken:?}"
    );
}
