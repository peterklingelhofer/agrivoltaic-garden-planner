//! The JSON boundary over this crate: one call by name, JSON in, JSON out.
//!
//! `agv-agro-web` reads two UTF-8 strings off the wasm heap and hands them here, so nothing in
//! this module knows about pointers, and a native caller can use it the same way. The envelope
//! is `{"ok": value}` or `{"err": "message"}`, and no input may make it panic: a panic in the wasm
//! is a trap the browser reports as a crash, where an `err` is a refusal the caller can name.
//!
//! A curve crosses as its group and note, and each call rebuilds it with `laub_curve`, so a
//! request stays small and no anchor is ever read back from text. An hourly weather year crosses
//! as `HourlySeries`, each hour carrying the clock offset its caller read off the platform's
//! time-zone database.
//!
//! Two calls are coarse, `plan_bed` and `simulate_season`: they read the catalog, the rules and the
//! native ranges that `install_static` put in place once (`statics`), and carry only what changes
//! between calls. The fine calls that read those tables too, one stage or the plan at a time, are
//! answered there as well (`statics::fine`), and the ones that read no table are answered here.
//! `src/sim/rust-agro.ts` holds the typed wrapper for every name below

mod statics;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::band::{Banded, Interval};
use crate::cited::Cited;
use crate::laub::{laub_curve, LaubCropGroup, LaubCurve};
use crate::recommend::{
    answers_in_force, default_weights, drawn_phrase, shaded_by_surroundings, surroundings_claim,
    surroundings_in_force, surroundings_note, surroundings_share, weights_claim, ScoreWeights,
    SurroundingsAnswers, SurroundingsShadeFigures, DEFAULT_TARGET_YEAR,
};
use crate::shade_response::{
    estimate_yield, land_equivalent_ratio, land_equivalent_ratio_intervals,
    laub_central_relative_yield, laub_relative_yield, seasonal_par_claim, YieldCaveat,
    YieldEstimate, SEASONAL_PAR_HALF_WIDTH, WEAK_EVIDENCE_STUDY_COUNT,
};
use crate::simulation::{
    approx_kwh, approx_percent, choose_year, ler_words, nearest_five_percent, outcome_label,
    percent, pest_yield_loss_at_full_pressure, season_line, standing_of, year_choice_label,
    SeasonYear, SEASONS_TO_STAND, YEAR_CHOICES,
};
use crate::stages::{
    max_crowding_yield_penalty, shade_benefit_bonus_claim, short_days_from,
    ShadeBenefitBonusFigures, CHILL_CEILING_C, LIMED_BED_PH_MAX, LIMED_BED_PH_MIN,
    ROOT_DEPTH_FLOOR_M,
};
use crate::types::{
    BedLight, Obstruction, OutcomeKind, PhotoperiodTrigger, SeasonReport, Site, WeatherSourceId,
    WeatherYear, YearChoice, YearSummary,
};
use crate::water::{
    canopy_cover_from_lai, daily_rainfall_from_normals, daily_weather_from_tmy,
    describe_water_limitation, dual_kc_at, effective_root_depth_m, et0_method_for,
    et0_method_label, extraterrestrial_radiation_mj_m2_day, millimeter_band, panel_rain_split,
    reference_et, run_water_balance, runoff_capture_claim, shade_benefit_scale,
    shade_benefit_status_of, shade_shortwave_factors, soil_water_capacity, stage_calendar_for,
    stage_split_claim, texture_water_claim, tracker_rain_note, water_limitation_of,
    wind_speed_at_2m, BalanceDay, BalanceOptions, BedRain, DailyWeather, Et0Method, HourlySeries,
    RunoffCapture, SoilTexture, StageCalendar, StageSplit, TextureWater, WaterLimitation,
    WaterLimitationInput, RAIN_SHADOW_CAVEAT, SHADE_ET_MEASURED_ANCHOR, SHADE_ET_NOTE,
    SHADE_ET_RELATIVE_HALF_WIDTH, SITE_REFERENCE_DEPLETION_FRACTION, SITE_REFERENCE_ROOT_DEPTH_M,
    TMY_WIND_HEIGHT_M, UNQUANTIFIED_MICROCLIMATE_CAVEAT, WATER_LIMITED_INDEX,
};

/// Answers one call by name. Every arm reads its input, runs one function of this crate and
/// writes the envelope, so a call is a pure function of its name and its JSON, and a coarse call
/// of the tables installed before it too
pub fn call(name: &str, input: &str) -> String {
    match name {
        "laub_curve" => answer(name, input, |request: CurveRequest| {
            laub_curve(request.group, request.group_note.as_deref())
        }),
        "laub_relative_yield" => answer(name, input, |request: ShadeRequest| {
            laub_relative_yield(&request.curve(), request.rsr, request.water_limited)
        }),
        "laub_central_relative_yield" => answer(name, input, |request: ShadeRequest| {
            laub_central_relative_yield(&request.curve(), request.rsr, request.water_limited)
        }),
        "estimate_yield" => answer(name, input, |request: EstimateRequest| request.estimate()),
        // for a caller with hundreds to ask at once, which then pays for one crossing
        "estimate_yields" => answer(name, input, |requests: Vec<EstimateRequest>| {
            requests
                .iter()
                .map(EstimateRequest::estimate)
                .collect::<Vec<_>>()
        }),
        "land_equivalent_ratio" => answer(name, input, |request: RatioRequest| {
            land_equivalent_ratio(&request.estimates, &request.energy_ratio)
        }),
        // the same total and electricity term from each bed's bounds alone, for a caller that
        // ranks thousands of combinations by them
        "land_equivalent_ratio_intervals" => answer(name, input, |request: IntervalsRequest| {
            let partials: Vec<_> = request
                .partials
                .into_iter()
                .map(PartialRequest::bounds)
                .collect();
            land_equivalent_ratio_intervals(&partials, request.energy)
        }),
        // the shade response's fixed values in one answer, so a caller asks once and keeps it
        "yield_constants" => answer(name, input, |_: NoInput| YieldConstants {
            seasonal_par_half_width: SEASONAL_PAR_HALF_WIDTH,
            seasonal_par_claim: seasonal_par_claim(),
            weak_evidence_study_count: WEAK_EVIDENCE_STUDY_COUNT,
        }),
        // the water balance of `src/data/water.ts`, one arm for each function the app calls
        "daily_weather_from_tmy" => answer(name, input, |request: DailyWeatherRequest| {
            daily_weather_from_tmy(&request.weather, request.latitude_deg, request.elevation_m)
        }),
        "et0_method_for" => answer(name, input, |request: SeriesRequest| {
            et0_method_for(&request.weather)
        }),
        // both of the above from one crossing, for a caller that reads the days and the method
        "daily_weather_and_method" => answer(name, input, |request: DailyWeatherRequest| {
            let choice = et0_method_for(&request.weather);
            DailyWeatherAndMethod {
                days: daily_weather_from_tmy(
                    &request.weather,
                    request.latitude_deg,
                    request.elevation_m,
                ),
                method: choice.method,
                reason: choice.reason,
            }
        }),
        "reference_et" => answer(name, input, |request: ReferenceEtRequest| {
            reference_et(
                &request.days,
                request.method,
                request.fallback_reason.as_deref(),
                request.shortwave_factor_by_month.as_deref(),
            )
        }),
        "soil_water_capacity" => answer(name, input, |request: CapacityRequest| {
            soil_water_capacity(request.texture, request.root_depth_m)
        }),
        "effective_root_depth_m" => answer(name, input, |request: RootDepthRequest| {
            effective_root_depth_m(request.potential_m, request.soil_depth_m)
        }),
        "stage_calendar_for" => answer(name, input, |request: StageCalendarRequest| {
            stage_calendar_for(request.planting_day, request.season_days)
        }),
        "canopy_cover_from_lai" => answer(name, input, |request: CanopyRequest| {
            canopy_cover_from_lai(request.leaf_area_index, request.extinction_k)
        }),
        "dual_kc_at" => answer(name, input, |request: DualKcRequest| {
            dual_kc_at(
                request.day_index,
                &request.calendar,
                request.max_canopy_cover,
                request.height_m,
            )
        }),
        "run_water_balance" => answer(name, input, |request: BalanceRequest| {
            run_water_balance(&request.days, &request.options)
        }),
        "daily_rainfall_from_normals" => answer(name, input, |request: NormalsRequest| {
            daily_rainfall_from_normals(&request.monthly_precip_mm)
        }),
        "millimeter_band" => answer(name, input, |request: MillimeterBandRequest| {
            millimeter_band(request.low, request.high, &request.note)
        }),
        "water_limitation_of" => answer(name, input, |request: LimitationInputRequest| {
            water_limitation_of(&request.input)
        }),
        "shade_benefit_scale" => answer(name, input, |request: IndexRequest| {
            shade_benefit_scale(request.index)
        }),
        "shade_benefit_status_of" => answer(name, input, |request: LimitationRequest| {
            shade_benefit_status_of(&request.limitation)
        }),
        "describe_water_limitation" => answer(name, input, |request: DescribeRequest| {
            describe_water_limitation(&request.limitation, &request.band_label)
        }),
        "shade_shortwave_factors" => answer(name, input, |request: RsrRequest| {
            shade_shortwave_factors(&request.monthly_rsr)
        }),
        "panel_rain_split" => answer(name, input, |request: RainSplitRequest| {
            panel_rain_split(&request.rain, request.has_basin)
        }),
        "wind_speed_at_2m" => answer(name, input, |request: WindRequest| {
            wind_speed_at_2m(request.speed_m_s, request.height_m)
        }),
        "extraterrestrial_radiation_mj_m2_day" => {
            answer(name, input, |request: RadiationRequest| {
                extraterrestrial_radiation_mj_m2_day(request.latitude_deg, request.day_index)
            })
        }
        // every constant, claim and note `src/data/water.ts` exports, so a caller asks once
        "water_constants" => answer(name, input, |_: NoInput| water_constants()),
        // the ranking's pieces that read no table: the short-day date, the surroundings' share and
        // its sentences
        "short_days_from" => answer(name, input, |request: ShortDaysRequest| {
            short_days_from(&request.trigger, request.latitude_deg, request.from)
        }),
        "shaded_by_surroundings" => answer(name, input, |request: ShadedRequest| {
            shaded_by_surroundings(&request.light, request.share)
        }),
        "surroundings_share" => answer(name, input, |request: AnswersRequest| {
            surroundings_share(&request.answers)
        }),
        "surroundings_in_force" => answer(name, input, |request: DrawnAnswersRequest| {
            surroundings_in_force(&request.obstructions, &request.answers)
        }),
        "answers_in_force" => answer(name, input, |request: DrawnAnswersRequest| {
            answers_in_force(&request.obstructions, &request.answers)
        }),
        "drawn_phrase" => answer(name, input, |request: DrawnRequest| {
            drawn_phrase(&request.obstructions)
        }),
        "surroundings_note" => answer(name, input, |request: DrawnAnswersRequest| {
            surroundings_note(&request.answers, &request.obstructions)
        }),
        "recommend_constants" => answer(name, input, |_: NoInput| recommend_constants()),
        // the seasons' standing, the words for a ratio and a season, and the year a choice names
        "standing_of" => answer(name, input, |request: ReportsRequest| {
            standing_of(&request.reports)
        }),
        "ler_words" => answer(name, input, |request: LerRequest| ler_words(&request.ler)),
        "season_line" => answer(name, input, |request: ReportRequest| {
            season_line(&request.report)
        }),
        "choose_year" => answer(name, input, chosen_year),
        "season_constants" => answer(name, input, |_: NoInput| season_constants()),
        // the coach's number words for many values at once, which the browser's own copies, read
        // before this core lands, are held to
        "coach_formats" => answer(name, input, |request: ValuesRequest| {
            request
                .values
                .iter()
                .map(|&value| CoachFormats {
                    percent: percent(value),
                    approx_percent: approx_percent(value),
                    nearest_five_percent: nearest_five_percent(value),
                    approx_kwh: approx_kwh(value),
                })
                .collect::<Vec<_>>()
        }),
        // the tables the two coarse calls read, parsed once and kept
        "install_static" => statics::install_static(name, input),
        "plan_bed" => statics::plan_bed(name, input),
        "simulate_season" => statics::simulate_season(name, input),
        // the fine calls over those tables, which refuse an unknown name themselves
        _ => statics::fine(name, input),
    }
}

/// The refusal half of the envelope. Public so `agv-agro-web` can refuse bytes it can't hand to
/// `call`, a name or an input that isn't UTF-8, in the same shape as every other refusal
pub fn err(message: &str) -> String {
    write(&Envelope::<()>::Err(message))
}

/// Externally tagged, which is the `{"ok": ...}` or `{"err": ...}` object as serde writes it
#[derive(Serialize)]
pub(super) enum Envelope<'a, T> {
    #[serde(rename = "ok")]
    Ok(&'a T),
    #[serde(rename = "err")]
    Err(&'a str),
}

/// Written by hand for the one case serde_json can't write: a value it refuses. Nothing this
/// crate returns is such a value, and this keeps the answer an envelope if one ever is
const UNWRITABLE: &str = r#"{"err":"the answer couldn't be written as JSON"}"#;

pub(super) fn write<T: Serialize>(envelope: &Envelope<'_, T>) -> String {
    serde_json::to_string(envelope).unwrap_or_else(|_| UNWRITABLE.to_owned())
}

/// Parses the input as the call's request, runs it and wraps the answer. A parse error is
/// serde_json's own message, which names the field, the variant or the position that failed
fn answer<I, O>(name: &str, input: &str, run: impl FnOnce(I) -> O) -> String
where
    I: DeserializeOwned,
    O: Serialize,
{
    match serde_json::from_str::<I>(input) {
        Ok(request) => write(&Envelope::Ok(&run(request))),
        Err(error) => err(&format!("{name}: {error}")),
    }
}

/// The curve as the catalog names it: the crop's Laub group and, where the group is an analogy
/// for the crop, the crop's own note. Unknown fields are refused so a caller that sends a whole
/// curve hears about it, since only these two fields would be read
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CurveRequest {
    group: LaubCropGroup,
    group_note: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShadeRequest {
    group: LaubCropGroup,
    group_note: Option<String>,
    rsr: f64,
    water_limited: bool,
}

impl ShadeRequest {
    fn curve(&self) -> LaubCurve {
        laub_curve(self.group, self.group_note.as_deref())
    }
}

/// `estimate_yield`'s arguments by name, the curve as its group and note. The request names no
/// crop record, so it carries no full-sun yield and the estimate's kilogram band stays `None`: the
/// plan and the season read the full-sun yield off the installed crop
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EstimateRequest {
    crop_id: String,
    bed_id: String,
    group: LaubCropGroup,
    group_note: Option<String>,
    rsr: f64,
    crowding_penalty: f64,
    water_limited: bool,
    caveats: Vec<YieldCaveat>,
}

impl EstimateRequest {
    fn estimate(&self) -> YieldEstimate {
        estimate_yield(
            &self.crop_id,
            &self.bed_id,
            &laub_curve(self.group, self.group_note.as_deref()),
            self.rsr,
            self.crowding_penalty,
            self.water_limited,
            &self.caveats,
            None,
        )
    }
}

/// The estimates and the energy band arrive as the browser wrote them. serde_json's
/// `float_roundtrip` feature, set in the workspace manifest, is what reads each of their numbers
/// back to the bit the browser held
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RatioRequest {
    estimates: Vec<YieldEstimate>,
    energy_ratio: Banded,
}

/// One bed's crop band as its two bounds. The sum runs in the order the beds arrive, so the crop's
/// id never enters it and doesn't cross
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartialRequest {
    lower: f64,
    upper: f64,
}

impl PartialRequest {
    /// The bounds as sent, unsorted, the way the full ratio reads an estimate's
    fn bounds(self) -> Interval {
        Interval {
            lower: self.lower,
            upper: self.upper,
        }
    }
}

/// A bed's bounds where the full ratio's request carries the whole estimate, and the energy band's
/// interval where it carries the whole band
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IntervalsRequest {
    partials: Vec<PartialRequest>,
    energy: Interval,
}

/// `yield_constants` and `water_constants` read nothing, so the one input they take is an empty
/// object
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoInput {}

/// The shade response's fixed values the TypeScript reads: the PAR allowance with the claim that
/// declares it unsourced, and the study count at or below which a curve's evidence base is weak
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YieldConstants {
    seasonal_par_half_width: f64,
    seasonal_par_claim: Cited<f64>,
    weak_evidence_study_count: u32,
}

// Each water request holds its function's arguments under their names, in camelCase. A nested
// value is the water module's own type, which reads the TypeScript's shape, and an `Option`
// argument reads `null` as `None`

/// `elevation_m` is `None` where the elevation lookup found nothing, and sea level stands in
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DailyWeatherRequest {
    weather: HourlySeries,
    latitude_deg: f64,
    elevation_m: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeriesRequest {
    weather: HourlySeries,
}

/// `daily_weather_and_method`'s answer: the days `daily_weather_from_tmy` reduces the year to,
/// beside the method and reason `et0_method_for` reads off the same year
#[derive(Serialize)]
struct DailyWeatherAndMethod {
    days: Vec<DailyWeather>,
    method: Et0Method,
    reason: Option<String>,
}

/// `shortwave_factor_by_month` is `None` for open sky, and a month past its end reads 0
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReferenceEtRequest {
    days: Vec<DailyWeather>,
    method: Et0Method,
    fallback_reason: Option<String>,
    shortwave_factor_by_month: Option<Vec<f64>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CapacityRequest {
    texture: SoilTexture,
    root_depth_m: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RootDepthRequest {
    potential_m: f64,
    soil_depth_m: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StageCalendarRequest {
    planting_day: f64,
    season_days: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CanopyRequest {
    leaf_area_index: f64,
    extinction_k: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DualKcRequest {
    day_index: f64,
    calendar: StageCalendar,
    max_canopy_cover: f64,
    height_m: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BalanceRequest {
    days: Vec<BalanceDay>,
    options: BalanceOptions,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NormalsRequest {
    monthly_precip_mm: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MillimeterBandRequest {
    low: f64,
    high: f64,
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitationInputRequest {
    input: WaterLimitationInput,
}

/// `shade_benefit_scale` asks for the index alone, where the TypeScript takes `{ index }`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IndexRequest {
    index: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitationRequest {
    limitation: WaterLimitation,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DescribeRequest {
    limitation: WaterLimitation,
    band_label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RsrRequest {
    monthly_rsr: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RainSplitRequest {
    rain: BedRain,
    has_basin: bool,
}

/// `speed_m_s` reads the TypeScript's `speedMS`
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WindRequest {
    speed_m_s: f64,
    height_m: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RadiationRequest {
    latitude_deg: f64,
    day_index: f64,
}

/// The water module's fixed values the TypeScript reads, under the camelCase of their TypeScript
/// names: five constants, the three unsourced claims, the method labels, and the caveats and notes
/// the water panel prints. The rest stay in this crate, which reads them itself
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WaterConstants {
    tmy_wind_height_m: f64,
    texture_water_claim: Cited<TextureWater>,
    stage_split_claim: Cited<StageSplit>,
    site_reference_root_depth_m: f64,
    site_reference_depletion_fraction: f64,
    water_limited_index: f64,
    et0_method_label: Et0MethodLabels,
    unquantified_microclimate_caveat: &'static str,
    shade_et_note: &'static str,
    shade_et_measured_anchor: &'static str,
    shade_et_relative_half_width: f64,
    runoff_capture_claim: Cited<RunoffCapture>,
    rain_shadow_caveat: &'static str,
    tracker_rain_note: String,
}

/// The record `et0MethodLabel` in `src/data/water.ts` answers, keyed by each method's own string
#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct Et0MethodLabels {
    fao56_penman_monteith: &'static str,
    hargreaves_samani: &'static str,
}

fn water_constants() -> WaterConstants {
    WaterConstants {
        tmy_wind_height_m: TMY_WIND_HEIGHT_M,
        texture_water_claim: texture_water_claim(),
        stage_split_claim: stage_split_claim(),
        site_reference_root_depth_m: SITE_REFERENCE_ROOT_DEPTH_M,
        site_reference_depletion_fraction: SITE_REFERENCE_DEPLETION_FRACTION,
        water_limited_index: WATER_LIMITED_INDEX,
        et0_method_label: Et0MethodLabels {
            fao56_penman_monteith: et0_method_label(Et0Method::Fao56PenmanMonteith),
            hargreaves_samani: et0_method_label(Et0Method::HargreavesSamani),
        },
        unquantified_microclimate_caveat: UNQUANTIFIED_MICROCLIMATE_CAVEAT,
        shade_et_note: SHADE_ET_NOTE,
        shade_et_measured_anchor: SHADE_ET_MEASURED_ANCHOR,
        shade_et_relative_half_width: SHADE_ET_RELATIVE_HALF_WIDTH,
        runoff_capture_claim: runoff_capture_claim(),
        rain_shadow_caveat: RAIN_SHADOW_CAVEAT,
        tracker_rain_note: tracker_rain_note(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShortDaysRequest {
    trigger: PhotoperiodTrigger,
    latitude_deg: f64,
    from: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShadedRequest {
    light: BedLight,
    share: f64,
}

/// The two answers to what already surrounds the space, a card and a typed figure over it
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswersRequest {
    answers: SurroundingsAnswers,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DrawnAnswersRequest {
    obstructions: Vec<Obstruction>,
    answers: SurroundingsAnswers,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DrawnRequest {
    obstructions: Vec<Obstruction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportsRequest {
    reports: Vec<SeasonReport>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportRequest {
    report: SeasonReport,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LerRequest {
    ler: Banded,
}

/// `choose_year` reads each year's summary and nothing else, so a request sends the summaries and
/// one site, never a year's weather
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChooseYearRequest {
    choice: YearChoice,
    site: Site,
    typical: YearSummary,
    years: Vec<YearSummary>,
    draw: f64,
}

/// The place in `years` of the year a choice names, or `None` for the typical year. Each year is
/// built around its summary with the request's site and an empty weather year, which the choice
/// never reads, and the one it returns is found by address
fn chosen_year(request: ChooseYearRequest) -> Option<usize> {
    let empty = WeatherYear {
        source: WeatherSourceId::OpenMeteo,
        utc_offset_hours: 0.0,
        irradiance_offset_ms: 0.0,
        closure_component: Default::default(),
        utc_millis: Vec::new(),
        ghi_w_m2: Vec::new(),
        dni_w_m2: Vec::new(),
        dhi_w_m2: Vec::new(),
        dry_bulb_c: Vec::new(),
        dew_point_c: Vec::new(),
        wind_speed_m_s: Vec::new(),
        pressure_mb: Vec::new(),
        precip_mm: None,
        offset_minutes: Vec::new(),
    };
    let year_of = |summary: YearSummary| SeasonYear {
        site: request.site.clone(),
        weather: empty.clone(),
        summary,
    };
    let typical = year_of(request.typical.clone());
    let years: Vec<SeasonYear> = request.years.iter().cloned().map(year_of).collect();
    let chosen = choose_year(request.choice, &typical, &years, request.draw);
    years.iter().position(|year| std::ptr::eq(year, chosen))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ValuesRequest {
    values: Vec<f64>,
}

/// The coach's words for one value, under the names of the TypeScript functions held to them
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CoachFormats {
    percent: String,
    approx_percent: String,
    nearest_five_percent: f64,
    approx_kwh: String,
}

/// The ranking's fixed values the TypeScript reads: the default weights and the chill ceiling its
/// own copies are held to, the four unsourced claims the sources step lists, and the figures its
/// sentences name
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecommendConstants {
    default_weights: ScoreWeights,
    weights_claim: Cited<ScoreWeights>,
    default_target_year: f64,
    surroundings_claim: Cited<SurroundingsShadeFigures>,
    shade_benefit_bonus_claim: Cited<ShadeBenefitBonusFigures>,
    max_crowding_yield_penalty: Cited<f64>,
    root_depth_floor_m: f64,
    limed_bed_ph_min: f64,
    limed_bed_ph_max: f64,
    chill_ceiling_c: f64,
}

fn recommend_constants() -> RecommendConstants {
    RecommendConstants {
        default_weights: default_weights(),
        weights_claim: weights_claim(),
        default_target_year: DEFAULT_TARGET_YEAR,
        surroundings_claim: surroundings_claim(),
        shade_benefit_bonus_claim: shade_benefit_bonus_claim(),
        max_crowding_yield_penalty: max_crowding_yield_penalty(),
        root_depth_floor_m: ROOT_DEPTH_FLOOR_M,
        limed_bed_ph_min: LIMED_BED_PH_MIN,
        limed_bed_ph_max: LIMED_BED_PH_MAX,
        chill_ceiling_c: CHILL_CEILING_C,
    }
}

/// Every way a planting's season ends, for the labels' table
const OUTCOME_KINDS: [OutcomeKind; 8] = [
    OutcomeKind::Refused,
    OutcomeKind::Climate,
    OutcomeKind::Soil,
    OutcomeKind::Frosted,
    OutcomeKind::Unripe,
    OutcomeKind::TooDark,
    OutcomeKind::Unlit,
    OutcomeKind::Harvested,
];

/// The seasons' fixed values the TypeScript reads: the year choices with their labels, the
/// seasons a standing waits for, the words for each outcome, and the pest scale the seasons panel
/// words a pest share with
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SeasonConstants {
    year_choices: [YearChoice; 6],
    year_choice_label: serde_json::Map<String, serde_json::Value>,
    seasons_to_stand: u32,
    outcome_label: serde_json::Map<String, serde_json::Value>,
    pest_yield_loss_at_full_pressure: Cited<f64>,
}

/// A table keyed by each value's own string, as the TypeScript's records are
fn labels_by<K: Serialize + Copy>(
    keys: &[K],
    label: impl Fn(K) -> &'static str,
) -> serde_json::Map<String, serde_json::Value> {
    keys.iter()
        .filter_map(|&key| match serde_json::to_value(key) {
            Ok(serde_json::Value::String(name)) => Some((name, label(key).into())),
            _ => None,
        })
        .collect()
}

fn season_constants() -> SeasonConstants {
    SeasonConstants {
        year_choices: YEAR_CHOICES,
        year_choice_label: labels_by(&YEAR_CHOICES, year_choice_label),
        seasons_to_stand: SEASONS_TO_STAND,
        outcome_label: labels_by(&OUTCOME_KINDS, outcome_label),
        pest_yield_loss_at_full_pressure: pest_yield_loss_at_full_pressure(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::band::{banded, interval, IntervalKind, UncertaintySource};
    use crate::shade_response::YieldCaveatCode;
    use crate::water::{DripCrossing, DripSide};

    const ALL_GROUPS: [LaubCropGroup; 9] = [
        LaubCropGroup::Berries,
        LaubCropGroup::Fruits,
        LaubCropGroup::FruityVegetables,
        LaubCropGroup::Forages,
        LaubCropGroup::LeafyVegetables,
        LaubCropGroup::TubersRootCrops,
        LaubCropGroup::C3Cereals,
        LaubCropGroup::GrainLegumes,
        LaubCropGroup::CornC4,
    ];

    type Checked = Result<(), serde_json::Error>;

    pub(super) fn ok_of(answer: &str) -> Result<Value, serde_json::Error> {
        let envelope: Value = serde_json::from_str(answer)?;
        assert!(envelope.get("err").is_none(), "{answer}");
        Ok(envelope.get("ok").cloned().unwrap_or(Value::Null))
    }

    pub(super) fn err_of(answer: &str) -> Result<String, serde_json::Error> {
        let envelope: Value = serde_json::from_str(answer)?;
        assert!(envelope.get("ok").is_none(), "{answer}");
        Ok(envelope
            .get("err")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    fn electricity() -> Banded {
        banded(
            interval(0.61, 0.83),
            0.9,
            IntervalKind::Range,
            UncertaintySource::OpticalGeometry,
            Vec::new(),
        )
    }

    #[test]
    fn each_call_answers_what_the_function_returns() -> Checked {
        let curve = laub_curve(LaubCropGroup::Berries, Some("A stand-in"));
        assert_eq!(
            ok_of(&call(
                "laub_curve",
                r#"{"group":"berries","groupNote":"A stand-in"}"#
            ))?,
            serde_json::to_value(&curve)?
        );
        let shade = r#"{"group":"berries","groupNote":"A stand-in","rsr":0.3,"waterLimited":true}"#;
        assert_eq!(
            ok_of(&call("laub_relative_yield", shade))?,
            serde_json::to_value(laub_relative_yield(&curve, 0.3, true))?
        );
        assert_eq!(
            ok_of(&call("laub_central_relative_yield", shade))?,
            json!(laub_central_relative_yield(&curve, 0.3, true))
        );
        let caveats = vec![YieldCaveat {
            code: YieldCaveatCode::TierCInference,
            message: "Inferred".to_owned(),
        }];
        let estimate = estimate_yield("kale", "bed-1", &curve, 0.3, 0.1, false, &caveats, None);
        let request = json!({
            "cropId": "kale",
            "bedId": "bed-1",
            "group": "berries",
            "groupNote": "A stand-in",
            "rsr": 0.3,
            "crowdingPenalty": 0.1,
            "waterLimited": false,
            "caveats": caveats,
        });
        assert_eq!(
            ok_of(&call("estimate_yield", &request.to_string()))?,
            serde_json::to_value(&estimate)?
        );
        assert_eq!(
            ok_of(&call(
                "estimate_yields",
                &json!([request, request]).to_string()
            ))?,
            serde_json::to_value([&estimate, &estimate])?
        );
        let ratio = json!({ "estimates": [estimate], "energyRatio": electricity() });
        assert_eq!(
            ok_of(&call("land_equivalent_ratio", &ratio.to_string()))?,
            serde_json::to_value(land_equivalent_ratio(
                std::slice::from_ref(&estimate),
                &electricity()
            ))?
        );
        Ok(())
    }

    /// The keys `rustYieldConstants` in `src/sim/rust-agro.ts` reads, each holding this crate's own
    /// value, so the TypeScript keeps no copy of a text or a number the Rust owns
    #[test]
    fn yield_constants_answers_the_crates_own_values() -> Checked {
        assert_eq!(
            ok_of(&call("yield_constants", "{}"))?,
            json!({
                "seasonalParHalfWidth": SEASONAL_PAR_HALF_WIDTH,
                "seasonalParClaim": seasonal_par_claim(),
                "weakEvidenceStudyCount": WEAK_EVIDENCE_STUDY_COUNT,
            })
        );
        let extra = err_of(&call("yield_constants", r#"{"group":"berries"}"#))?;
        assert!(extra.contains("unknown field"), "{extra}");
        Ok(())
    }

    /// Kale in two beds and beans in one, sent as each bed's bounds, read back as the full
    /// ratio's own two intervals. A partial that carries its crop's id or the whole estimate is
    /// refused
    #[test]
    fn the_ratio_intervals_answer_the_full_ratios_two() -> Checked {
        let leafy = laub_curve(LaubCropGroup::LeafyVegetables, None);
        let legumes = laub_curve(LaubCropGroup::GrainLegumes, None);
        let estimates = [
            estimate_yield("kale", "bed-a", &leafy, 0.2, 0.0, false, &[], None),
            estimate_yield("bean", "bed-a", &legumes, 0.1, 0.1, false, &[], None),
            estimate_yield("kale", "bed-b", &leafy, 0.45, 0.2, true, &[], None),
        ];
        let partials: Vec<Value> = estimates
            .iter()
            .map(|estimate| json!(estimate.relative_yield.interval))
            .collect();
        let request = json!({ "partials": partials, "energy": electricity().interval });
        let full = land_equivalent_ratio(&estimates, &electricity());
        assert_eq!(
            ok_of(&call(
                "land_equivalent_ratio_intervals",
                &request.to_string()
            ))?,
            json!({
                "totalLer": full.total_ler.interval,
                "electricity": full.electricity.interval,
            })
        );
        let bounds = &estimates[0].relative_yield.interval;
        let named = json!({ "cropId": "kale", "lower": bounds.lower, "upper": bounds.upper });
        for partial in [named, json!(estimates[0])] {
            let request = json!({ "partials": [partial], "energy": electricity().interval });
            let extra = err_of(&call(
                "land_equivalent_ratio_intervals",
                &request.to_string(),
            ))?;
            assert!(extra.contains("unknown field"), "{extra}");
        }
        Ok(())
    }

    /// Two days of hours on a clock five hours behind UTC, with a diurnal swing in sun and heat
    fn hourly_series(hours: usize) -> HourlySeries {
        let column = |base: f32, swing: f32| -> Vec<f32> {
            (0..hours)
                .map(|hour| base - swing * ((hour % 24) as f32 - 12.0).abs())
                .collect()
        };
        HourlySeries {
            utc_millis: (0..hours).map(|hour| hour as f64 * 3_600_000.0).collect(),
            ghi_w_m2: column(720.0, 60.0),
            dry_bulb_c: column(24.0, 0.5),
            dew_point_c: column(9.0, 0.0),
            wind_speed_m_s: column(2.5, 0.0),
            pressure_mb: column(1012.0, 0.0),
            source: "open-meteo".to_owned(),
            offset_minutes: vec![-300; hours],
        }
    }

    /// One request per water call, with the keys `src/sim/rust-agro.ts` sends, each answered with
    /// what the function itself returns
    #[test]
    fn each_water_call_answers_what_the_function_returns() -> Checked {
        let weather = hourly_series(48);
        let days = daily_weather_from_tmy(&weather, 42.37, Some(20.0));
        let factors = shade_shortwave_factors(&[0.3; 12]);
        let et0 = reference_et(&days, Et0Method::Fao56PenmanMonteith, None, Some(&factors));
        let normals = [
            70.0, 65.0, 80.0, 85.0, 95.0, 90.0, 95.0, 90.0, 85.0, 75.0, 80.0, 75.0,
        ];
        let input = WaterLimitationInput {
            et0: et0.clone(),
            monthly_precip_mm: normals.to_vec(),
            texture: SoilTexture::Sand,
            soil_depth_m: 0.5,
        };
        let limitation = water_limitation_of(&input);
        let calendar = stage_calendar_for(120.0, 95.0);
        let balance_days: Vec<BalanceDay> = (0..30)
            .map(|day| BalanceDay {
                et0_mm: 4.0 + f64::from(day % 5),
                rainfall_mm: if day % 7 == 0 { 12.0 } else { 0.0 },
                irrigation_mm: 0.0,
                kcb: 0.9,
                canopy_cover_fraction: 0.7,
            })
            .collect();
        let options = BalanceOptions {
            total_available_water_mm: 80.0,
            depletion_fraction: 0.5,
            total_evaporable_mm: 20.0,
            readily_evaporable_mm: 8.0,
            auto_irrigate: true,
        };
        let rain = BedRain {
            bed_id: "bed-1".to_owned(),
            sheltered_fraction: 0.4,
            drip_multiple: 1.8,
            crossings: vec![DripCrossing {
                array_id: "array-1".to_owned(),
                row_index: 0,
                row_count: 3,
                side: DripSide::North,
                strip_width_m: 0.3,
                across_row: false,
            }],
        };
        let rsr = [0.1, 0.5, 1.2, -0.1];
        let checks = [
            (
                "daily_weather_from_tmy",
                json!({ "weather": weather, "latitudeDeg": 42.37, "elevationM": 20.0 }),
                serde_json::to_value(&days)?,
            ),
            (
                "et0_method_for",
                json!({ "weather": weather }),
                serde_json::to_value(et0_method_for(&weather))?,
            ),
            (
                "reference_et",
                json!({
                    "days": days,
                    "method": "fao56-penman-monteith",
                    "fallbackReason": null,
                    "shortwaveFactorByMonth": factors,
                }),
                serde_json::to_value(&et0)?,
            ),
            (
                "reference_et",
                json!({
                    "days": days,
                    "method": "hargreaves-samani",
                    "fallbackReason": "No humidity",
                    "shortwaveFactorByMonth": null,
                }),
                serde_json::to_value(reference_et(
                    &days,
                    Et0Method::HargreavesSamani,
                    Some("No humidity"),
                    None,
                ))?,
            ),
            (
                "soil_water_capacity",
                json!({ "texture": "silty-clay-loam", "rootDepthM": 0.45 }),
                serde_json::to_value(soil_water_capacity(SoilTexture::SiltyClayLoam, 0.45))?,
            ),
            (
                "effective_root_depth_m",
                json!({ "potentialM": 0.6, "soilDepthM": 0.35 }),
                json!(effective_root_depth_m(0.6, 0.35)),
            ),
            (
                "stage_calendar_for",
                json!({ "plantingDay": 120.0, "seasonDays": 95.0 }),
                serde_json::to_value(calendar)?,
            ),
            (
                "canopy_cover_from_lai",
                json!({ "leafAreaIndex": 3.2, "extinctionK": 0.55 }),
                json!(canopy_cover_from_lai(3.2, 0.55)),
            ),
            (
                "dual_kc_at",
                json!({
                    "dayIndex": 150.0,
                    "calendar": calendar,
                    "maxCanopyCover": 0.85,
                    "heightM": 0.7,
                }),
                serde_json::to_value(dual_kc_at(150.0, &calendar, 0.85, 0.7))?,
            ),
            (
                "run_water_balance",
                json!({ "days": balance_days, "options": options }),
                serde_json::to_value(run_water_balance(&balance_days, &options))?,
            ),
            (
                "daily_rainfall_from_normals",
                json!({ "monthlyPrecipMm": normals }),
                json!(daily_rainfall_from_normals(&normals)),
            ),
            (
                "millimeter_band",
                json!({ "low": 140.0, "high": 95.0, "note": "Two ends" }),
                serde_json::to_value(millimeter_band(140.0, 95.0, "Two ends"))?,
            ),
            (
                "water_limitation_of",
                json!({ "input": input }),
                serde_json::to_value(&limitation)?,
            ),
            (
                "shade_benefit_scale",
                json!({ "index": 0.6 }),
                json!(shade_benefit_scale(0.6)),
            ),
            (
                "shade_benefit_status_of",
                json!({ "limitation": limitation }),
                serde_json::to_value(shade_benefit_status_of(&limitation))?,
            ),
            (
                "describe_water_limitation",
                json!({ "limitation": limitation, "bandLabel": "Range" }),
                serde_json::to_value(describe_water_limitation(&limitation, "Range"))?,
            ),
            (
                "shade_shortwave_factors",
                json!({ "monthlyRsr": rsr }),
                json!(shade_shortwave_factors(&rsr)),
            ),
            (
                "panel_rain_split",
                json!({ "rain": rain, "hasBasin": true }),
                serde_json::to_value(panel_rain_split(&rain, true))?,
            ),
            (
                "wind_speed_at_2m",
                json!({ "speedMS": 3.0, "heightM": 10.0 }),
                json!(wind_speed_at_2m(3.0, 10.0)),
            ),
            (
                "extraterrestrial_radiation_mj_m2_day",
                json!({ "latitudeDeg": 42.37, "dayIndex": 180.0 }),
                json!(extraterrestrial_radiation_mj_m2_day(42.37, 180.0)),
            ),
        ];
        for (name, request, expected) in checks {
            assert_eq!(
                ok_of(&call(name, &request.to_string()))?,
                expected,
                "{name}"
            );
        }
        Ok(())
    }

    /// One crossing of a year answers what the two single calls answer for it, a humid year at a
    /// known elevation and a dry one with none, and refuses a key neither of them reads
    #[test]
    fn the_days_and_the_method_answer_the_two_single_calls() -> Checked {
        let humid = hourly_series(48);
        let mut dry = hourly_series(48);
        dry.dew_point_c = vec![0.0; 48];
        for (weather, elevation_m) in [(humid, Some(20.0)), (dry, None)] {
            let choice = et0_method_for(&weather);
            let request = json!({
                "weather": weather,
                "latitudeDeg": 42.37,
                "elevationM": elevation_m,
            });
            assert_eq!(
                ok_of(&call("daily_weather_and_method", &request.to_string()))?,
                json!({
                    "days": daily_weather_from_tmy(&weather, 42.37, elevation_m),
                    "method": choice.method,
                    "reason": choice.reason,
                })
            );
        }
        let request = json!({
            "weather": hourly_series(2),
            "latitudeDeg": 42.37,
            "elevationM": null,
            "method": "hargreaves-samani",
        });
        let extra = err_of(&call("daily_weather_and_method", &request.to_string()))?;
        assert!(extra.contains("unknown field"), "{extra}");
        Ok(())
    }

    /// The keys `rustWaterConstants` in `src/sim/rust-agro.ts` reads, each holding the water
    /// module's own value, so the TypeScript keeps no second copy once its bodies go
    #[test]
    fn water_constants_answers_the_modules_own_values() -> Checked {
        assert_eq!(
            ok_of(&call("water_constants", "{}"))?,
            json!({
                "tmyWindHeightM": TMY_WIND_HEIGHT_M,
                "textureWaterClaim": texture_water_claim(),
                "stageSplitClaim": stage_split_claim(),
                "siteReferenceRootDepthM": SITE_REFERENCE_ROOT_DEPTH_M,
                "siteReferenceDepletionFraction": SITE_REFERENCE_DEPLETION_FRACTION,
                "waterLimitedIndex": WATER_LIMITED_INDEX,
                "et0MethodLabel": {
                    "fao56-penman-monteith": "FAO-56 Penman-Monteith",
                    "hargreaves-samani": "Hargreaves-Samani",
                },
                "unquantifiedMicroclimateCaveat": UNQUANTIFIED_MICROCLIMATE_CAVEAT,
                "shadeEtNote": SHADE_ET_NOTE,
                "shadeEtMeasuredAnchor": SHADE_ET_MEASURED_ANCHOR,
                "shadeEtRelativeHalfWidth": SHADE_ET_RELATIVE_HALF_WIDTH,
                "runoffCaptureClaim": runoff_capture_claim(),
                "rainShadowCaveat": RAIN_SHADOW_CAVEAT,
                "trackerRainNote": tracker_rain_note(),
            })
        );
        let extra = err_of(&call("water_constants", r#"{"group":"berries"}"#))?;
        assert!(extra.contains("unknown field"), "{extra}");
        Ok(())
    }

    /// A typed array as `JSON.stringify` writes it, an object keyed by index, is refused, which is
    /// why the wrapper sends each column through `Array.from`. So is a fractional clock offset
    #[test]
    fn each_water_refusal_names_its_problem() -> Checked {
        let texture = err_of(&call(
            "soil_water_capacity",
            r#"{"texture":"peat","rootDepthM":0.5}"#,
        ))?;
        assert!(
            texture.starts_with("soil_water_capacity: unknown variant `peat`"),
            "{texture}"
        );
        let mut weather = serde_json::to_value(hourly_series(2))?;
        weather["dryBulbC"] = json!({ "0": 12.5, "1": 13.0 });
        let typed = err_of(&call(
            "et0_method_for",
            &json!({ "weather": weather }).to_string(),
        ))?;
        assert!(typed.contains("invalid type: map"), "{typed}");
        let mut weather = serde_json::to_value(hourly_series(2))?;
        weather["offsetMinutes"] = json!([-300.5, -300]);
        let request = json!({ "weather": weather, "latitudeDeg": 42.37, "elevationM": null });
        let offset = err_of(&call("daily_weather_from_tmy", &request.to_string()))?;
        assert!(offset.contains("invalid type: floating point"), "{offset}");
        Ok(())
    }

    #[test]
    fn a_missing_note_reads_as_none() -> Checked {
        assert_eq!(
            ok_of(&call("laub_curve", r#"{"group":"corn-c4"}"#))?,
            serde_json::to_value(laub_curve(LaubCropGroup::CornC4, None))?
        );
        Ok(())
    }

    #[test]
    fn an_empty_batch_is_an_empty_answer() -> Checked {
        assert_eq!(ok_of(&call("estimate_yields", "[]"))?, json!([]));
        Ok(())
    }

    #[test]
    fn each_refusal_names_its_problem() -> Checked {
        assert_eq!(
            err_of(&call("laub_curves", "{}"))?,
            "unknown call `laub_curves`"
        );
        let group = err_of(&call("laub_curve", r#"{"group":"beans","groupNote":null}"#))?;
        assert!(
            group.starts_with("laub_curve: unknown variant `beans`"),
            "{group}"
        );
        let malformed = err_of(&call("laub_relative_yield", r#"{"group":"berries","#))?;
        assert!(
            malformed.starts_with("laub_relative_yield: "),
            "{malformed}"
        );
        let missing = err_of(&call("laub_relative_yield", r#"{"group":"berries"}"#))?;
        assert!(missing.contains("missing field `rsr`"), "{missing}");
        let whole_curve = serde_json::to_value(laub_curve(LaubCropGroup::Fruits, None))?;
        let extra = err_of(&call("laub_curve", &whole_curve.to_string()))?;
        assert!(extra.contains("unknown field"), "{extra}");
        Ok(())
    }

    /// Inputs a broken caller could send. Each one has to come back as an envelope
    /// A season report as the browser holds one: a year of 1,800 degree days, the given outcomes
    /// on bed-1, the given harvest share and electricity
    fn report(kinds: &[&str], harvest_index: Option<f64>, energy_kwh: Option<f64>) -> Value {
        let outcomes: Vec<Value> = kinds
            .iter()
            .enumerate()
            .map(|(index, kind)| {
                json!({
                    "bedId": "bed-1",
                    "plantingId": format!("p-{index}"),
                    "cropId": "tomato",
                    "kind": kind,
                    "band": null,
                    "realized": 0.6,
                    "pestPressure": 0,
                    "droughtPenalty": 0,
                    "companions": [],
                    "tried": [],
                    "explanation": "",
                })
            })
            .collect();
        json!({
            "season": 1,
            "year": summary(Some(2018), 0.6, 1800.0),
            "outcomes": outcomes,
            "harvestIndex": harvest_index,
            "energyKwh": energy_kwh,
            "energyShare": energy_kwh.map(|_| 0.9),
            "advice": { "id": "status", "text": "", "bedId": null },
        })
    }

    fn summary(year: Option<u32>, water_index: f64, gdd: f64) -> Value {
        json!({
            "year": year,
            "label": year.map_or("a typical year".to_owned(), |year| year.to_string()),
            "rainfallMm": 400,
            "rainMeasured": year.is_some(),
            "referenceEtMm": 900,
            "waterIndex": water_index,
            "waterLimited": water_index > 0.35,
            "gddBase10C": gdd,
            "frostFreeDays": 150,
            "lastSpringFreeze": 120,
            "firstFallFreeze": 280,
            "heatDaysAbove30C": 20,
        })
    }

    /// The surroundings, the standing, the season's words, the year choice and the constants, each
    /// answered with what the crate's own function returns
    #[test]
    fn each_ranking_and_season_call_answers_what_the_function_returns() -> Checked {
        use crate::simulation::standing_of as standing;
        let site: Site = serde_json::from_str(include_str!("../tests/fixtures/site.json"))?;
        let light: BedLight =
            serde_json::from_str(include_str!("../tests/fixtures/bed-light.json"))?;
        let catalog: Value =
            serde_json::from_str(include_str!("../../../data/crops.resolved.json"))?;
        let crops: Vec<crate::types::Crop> = serde_json::from_value(catalog["crops"].clone())?;

        let trigger = crops.iter().find_map(|crop| crop.photoperiod.clone());
        let Some(trigger) = trigger else {
            panic!("some crop waits on short days");
        };
        for latitude in [42.37, -42.37, 0.0] {
            assert_eq!(
                ok_of(&call(
                    "short_days_from",
                    &json!({ "trigger": trigger, "latitudeDeg": latitude, "from": 150 })
                        .to_string()
                ))?,
                json!(short_days_from(&trigger, latitude, 150.0))
            );
        }

        let house = json!({
            "kind": "house",
            "id": "house-1",
            "label": "House",
            "footprint": { "exterior": [{ "xM": 0, "yM": 0 }, { "xM": 5, "yM": 0 }, { "xM": 5, "yM": 5 }], "holes": [] },
            "heightM": 6,
        });
        let drawn: Vec<Obstruction> = serde_json::from_value(json!([house]))?;
        for answers in [
            json!({ "exposure": "partly-sheltered", "surroundingsShadePercent": null }),
            json!({ "exposure": "overshadowed", "surroundingsShadePercent": 45.4 }),
            json!({ "exposure": "open", "surroundingsShadePercent": null }),
        ] {
            let held: SurroundingsAnswers = serde_json::from_value(answers.clone())?;
            for obstructions in [Vec::new(), drawn.clone()] {
                let request = json!({ "obstructions": obstructions, "answers": answers });
                assert_eq!(
                    ok_of(&call("surroundings_in_force", &request.to_string()))?,
                    json!(surroundings_in_force(&obstructions, &held))
                );
                assert_eq!(
                    ok_of(&call("answers_in_force", &request.to_string()))?,
                    serde_json::to_value(answers_in_force(&obstructions, &held))?
                );
                assert_eq!(
                    ok_of(&call("surroundings_note", &request.to_string()))?,
                    json!(surroundings_note(&held, &obstructions))
                );
                assert_eq!(
                    ok_of(&call(
                        "drawn_phrase",
                        &json!({ "obstructions": obstructions }).to_string()
                    ))?,
                    json!(drawn_phrase(&obstructions))
                );
            }
            assert_eq!(
                ok_of(&call(
                    "surroundings_share",
                    &json!({ "answers": answers }).to_string()
                ))?,
                json!(surroundings_share(&held))
            );
            let share = surroundings_share(&held);
            assert_eq!(
                ok_of(&call(
                    "shaded_by_surroundings",
                    &json!({ "light": light, "share": share }).to_string()
                ))?,
                serde_json::to_value(shaded_by_surroundings(&light, share))?
            );
        }

        let reports = vec![
            report(
                &["harvested", "frosted", "frosted"],
                Some(0.42),
                Some(3900.0),
            ),
            report(&["too-dark", "too-dark", "frosted"], Some(0.1), None),
            report(&[], None, Some(1200.0)),
        ];
        let typed: Vec<SeasonReport> = serde_json::from_value(json!(reports))?;
        for (sent, held) in reports.iter().zip(&typed) {
            assert_eq!(
                ok_of(&call("season_line", &json!({ "report": sent }).to_string()))?,
                json!(season_line(held))
            );
        }
        let five: Vec<Value> = (0..5).map(|_| reports[0].clone()).collect();
        for sent in [json!(reports), json!(five)] {
            let held: Vec<SeasonReport> = serde_json::from_value(sent.clone())?;
            let answer = ok_of(&call(
                "standing_of",
                &json!({ "reports": sent }).to_string(),
            ))?;
            assert_eq!(answer, serde_json::to_value(standing(&held))?);
            if let Some(ler) = answer.get("ler").filter(|ler| !ler.is_null()) {
                let band: Banded = serde_json::from_value(ler.clone())?;
                assert_eq!(
                    ok_of(&call("ler_words", &json!({ "ler": ler }).to_string()))?,
                    json!(ler_words(&band))
                );
            }
        }

        let years = vec![
            summary(Some(2018), 0.8, 2100.0),
            summary(Some(2019), 0.2, 1500.0),
            summary(Some(2020), 0.5, 1800.0),
        ];
        let typical = summary(None, 0.5, 1800.0);
        for (choice, draw, expected) in [
            ("typical", 0.0, None),
            ("driest", 0.0, Some(0)),
            ("wettest", 0.0, Some(1)),
            ("hottest", 0.0, Some(0)),
            ("coolest", 0.0, Some(1)),
            ("random", 0.99, Some(2)),
            ("random", -1.0, None),
        ] {
            let request = json!({ "choice": choice, "site": site, "typical": typical, "years": years, "draw": draw });
            assert_eq!(
                ok_of(&call("choose_year", &request.to_string()))?,
                json!(expected),
                "{choice} at {draw}"
            );
        }
        let none =
            json!({ "choice": "driest", "site": site, "typical": typical, "years": [], "draw": 0 });
        assert_eq!(ok_of(&call("choose_year", &none.to_string()))?, Value::Null);

        let constants = ok_of(&call("recommend_constants", "{}"))?;
        assert_eq!(constants["defaultWeights"], json!(default_weights()));
        assert_eq!(constants["weightsClaim"], json!(weights_claim()));
        assert_eq!(constants["surroundingsClaim"], json!(surroundings_claim()));
        assert_eq!(constants["defaultTargetYear"], json!(DEFAULT_TARGET_YEAR));
        assert_eq!(constants["rootDepthFloorM"], json!(ROOT_DEPTH_FLOOR_M));
        let seasons = ok_of(&call("season_constants", "{}"))?;
        assert_eq!(
            seasons["yearChoices"],
            json!(["typical", "driest", "wettest", "hottest", "coolest", "random"])
        );
        assert_eq!(
            seasons["yearChoiceLabel"]["driest"],
            json!("Driest year for the plants")
        );
        assert_eq!(
            seasons["outcomeLabel"]["too-dark"],
            json!("not planted, light limit")
        );
        assert_eq!(
            seasons["outcomeLabel"]
                .as_object()
                .map(serde_json::Map::len),
            Some(8)
        );
        assert_eq!(seasons["seasonsToStand"], json!(5));
        let formats = ok_of(&call("coach_formats", r#"{"values":[0.62,37850,0]}"#))?;
        assert_eq!(formats[0]["approxPercent"], json!("about 60%"));
        assert_eq!(formats[1]["approxKwh"], json!("about 38,000 kWh"));
        assert_eq!(formats[2]["percent"], json!("0%"));
        Ok(())
    }

    #[test]
    fn no_input_panics() -> Checked {
        let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
        let inputs = [
            "",
            " ",
            "null",
            "[]",
            "{}",
            "\"berries\"",
            "1e400",
            r#"{"group":"berries","rsr":1e400,"waterLimited":true}"#,
            r#"{"group":"berries","rsr":"0.3","waterLimited":true}"#,
            r#"{"group":"berries","rsr":-1e308,"waterLimited":true}"#,
            r#"{"group":"berries","rsr":1e308,"crowdingPenalty":-1e308,"waterLimited":true,"cropId":"a","bedId":"b","caveats":[]}"#,
            r#"[{"cropId":"a"}]"#,
            r#"{"estimates":[{}],"energyRatio":{}}"#,
            r#"{"weather":{"utcMillis":[],"ghiWM2":[3e38],"dryBulbC":[-3e38],"dewPointC":[1e39],"windSpeedMS":[3e38],"pressureMb":[-1],"source":"","offsetMinutes":[2147483647,-2147483648]},"latitudeDeg":1e308,"elevationM":-1e308}"#,
            r#"{"dayIndex":1e308,"calendar":{"plantingDay":-1e308,"initialDays":0,"developmentDays":-4,"midSeasonDays":0,"lateSeasonDays":0},"maxCanopyCover":2,"heightM":-5}"#,
            r#"{"days":[{"et0Mm":1e308,"rainfallMm":-1e308,"irrigationMm":0,"kcb":5,"canopyCoverFraction":-3}],"options":{"totalAvailableWaterMm":-1,"depletionFraction":9,"totalEvaporableMm":0,"readilyEvaporableMm":1e308,"autoIrrigate":true}}"#,
            r#"{"plantingDay":1e308,"seasonDays":-1e308}"#,
            "\u{0}",
            deep.as_str(),
        ];
        let names = [
            "laub_curve",
            "laub_relative_yield",
            "laub_central_relative_yield",
            "estimate_yield",
            "estimate_yields",
            "land_equivalent_ratio",
            "land_equivalent_ratio_intervals",
            "yield_constants",
            "daily_weather_from_tmy",
            "et0_method_for",
            "daily_weather_and_method",
            "reference_et",
            "soil_water_capacity",
            "effective_root_depth_m",
            "stage_calendar_for",
            "canopy_cover_from_lai",
            "dual_kc_at",
            "run_water_balance",
            "daily_rainfall_from_normals",
            "millimeter_band",
            "water_limitation_of",
            "shade_benefit_scale",
            "shade_benefit_status_of",
            "describe_water_limitation",
            "shade_shortwave_factors",
            "panel_rain_split",
            "wind_speed_at_2m",
            "extraterrestrial_radiation_mj_m2_day",
            "water_constants",
            "install_static",
            "plan_bed",
            "simulate_season",
            "rule_effect",
            "short_days_from",
            "shaded_by_surroundings",
            "surroundings_share",
            "surroundings_in_force",
            "answers_in_force",
            "drawn_phrase",
            "surroundings_note",
            "recommend_constants",
            "standing_of",
            "ler_words",
            "season_line",
            "choose_year",
            "season_constants",
            "coach_formats",
            "run_recommendation_pipeline",
            "auto_recommend",
            "climate_gate",
            "photoperiod_gate",
            "season_gdd_available",
            "light_gate",
            "season_light_for",
            "light_for_crop",
            "soil_water_stage",
            "drought_penalty_for",
            "hard_ph_envelope",
            "assign_canopy_tier",
            "mature_width_at",
            "wildlife_match",
            "rules_apply",
            "",
        ];
        for name in names {
            for input in inputs {
                let envelope: Value = serde_json::from_str(&call(name, input))?;
                assert!(
                    envelope.get("ok").is_some() || envelope.get("err").is_some(),
                    "{name} on {input:.40}"
                );
            }
        }
        Ok(())
    }

    /// The land equivalent ratio reads numbers the browser wrote, and the browser writes the
    /// shortest text that reads back to its own bits. serde_json's default parser reads about one
    /// such number in eight back 1 ULP off, so without `float_roundtrip` this sum drifts from the
    /// one computed on the values themselves
    #[test]
    fn numbers_written_shortest_read_back_to_the_bit() -> Checked {
        let mut estimates = Vec::new();
        for (index, group) in ALL_GROUPS.into_iter().enumerate() {
            let curve = laub_curve(group, None);
            for step in 0..=200 {
                let rsr = f64::from(step) / 200.0;
                estimates.push(estimate_yield(
                    &format!("crop-{index}"),
                    "bed",
                    &curve,
                    rsr,
                    0.1,
                    step % 2 == 0,
                    &[],
                    None,
                ));
            }
        }
        let text = json!({ "estimates": estimates, "energyRatio": electricity() }).to_string();
        let read: RatioRequest = serde_json::from_str(&text)?;
        for (sent, received) in estimates.iter().zip(&read.estimates) {
            let (a, b) = (
                &sent.relative_yield.interval,
                &received.relative_yield.interval,
            );
            assert_eq!(a.lower.to_bits(), b.lower.to_bits(), "{}", a.lower);
            assert_eq!(a.upper.to_bits(), b.upper.to_bits(), "{}", a.upper);
        }
        assert_eq!(
            ok_of(&call("land_equivalent_ratio", &text))?,
            serde_json::to_value(land_equivalent_ratio(&estimates, &electricity()))?
        );
        Ok(())
    }
}
