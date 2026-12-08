//! The game's browser boundary: the rules of `game/crates/rules` behind the same three exports
//! `agv-agro-web` has, one JSON call by name over a plain C ABI on `wasm32-unknown-unknown`, so the
//! page reuses one loader. Built to `public/agv-game.wasm`, a third file only the game's page
//! fetches, so nothing here reaches the planner's first paint.
//!
//! One garden lives in the module between calls, with the screen over it (`rules::screen`) and the
//! events of its last verb, so the page keeps none of the rules' state: it sends each key by its
//! name and prints the lines the view carries. Each op takes a JSON object and answers the
//! envelope `agv_agro::json` writes, `{"ok": ...}` or `{"err": "..."}`. A verb the rules refuse is
//! an `ok` answer whose outcome is `refused`, with the rules' sentence, and an `err` is a call that
//! couldn't run: an input that doesn't parse, a place that doesn't load, or no garden yet.
//!
//! The view is built here from the garden's and the screen's public fields, flat, with the rules'
//! own field names, and its lines are `rules::text`'s. The rules stay as they are.
//! `src/sim/rust-game.ts` is the JavaScript side, and holds the same shapes as TypeScript types

use std::sync::{OnceLock, PoisonError, RwLock};

use agv_agro::place::parse_place;
use agv_agro::simulation::{season_line, standing_of};
use agv_agro::types::SeasonReport;
use rules::screen::{press, Guide, Key, Page, Screen};
use rules::text::{
    bed_rows, bed_tip, guide_line, keys_line, plan_lines, prompt, season_lines, top_line,
};
use rules::{
    apply, day_label, legal_verbs, BedPlan, Card, DayLine, DayReport, DayWeather, Event, Figure,
    Footprint, Garden, Library, Need, Offer, Outcome, OutcomeKind, PestLoss, Verb, Watercolor,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};

/// The garden the page plays, the screen over it and the events of its last verb, `None` until
/// the first `new`
type Slot = Option<(Garden, Screen, Vec<Event>)>;

static GARDEN: RwLock<Slot> = RwLock::new(None);

/// The planner's tables every garden reads, parsed on the first call that needs them and kept
static LIBRARY: OnceLock<Library> = OnceLock::new();

const NO_GARDEN: &str = "there's no garden yet: call `new` with a place first";

/// Byte scratch for the JSON boundary, as `agv-agro-web` has it.
///
/// A `Vec` is leaked deliberately: JavaScript owns the buffer between calls, writes a call's name
/// or input into it, and gives it back through `agv_free_u8` with the same `len`, which rebuilds
/// the `Vec` at its full capacity and makes the free exact
#[no_mangle]
pub extern "C" fn agv_alloc_u8(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len);
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

/// # Safety
/// `pointer` must be one `agv_alloc_u8` or `agv_call` returned, with the length it was allocated
/// or answered with, freed once
#[no_mangle]
pub unsafe extern "C" fn agv_free_u8(pointer: *mut u8, len: usize) {
    if pointer.is_null() {
        return;
    }
    drop(Vec::from_raw_parts(pointer, 0, len));
}

/// One call into the game by name, JSON in and JSON out, answered by `call` as an `{"ok": ...}` or
/// `{"err": "..."}` envelope.
///
/// Ownership: the caller keeps the name and input buffers and frees them itself. The answer is a
/// fresh buffer leaked on purpose and sized exactly to the JSON. Its length goes to `out_len_ptr`,
/// and the caller copies the bytes out and gives the buffer back through `agv_free_u8` with that
/// length. A name or input that isn't UTF-8 is answered with an `err` envelope like any other
/// refusal, because a trap would read in the browser as a crash. A null pointer in writes nothing
/// and returns null.
///
/// # Safety
/// `name_ptr` must point at `name_len` readable bytes, `in_ptr` at `in_len`, and `out_len_ptr` at
/// four writable ones, which needn't be aligned
#[no_mangle]
pub unsafe extern "C" fn agv_call(
    name_ptr: *const u8,
    name_len: usize,
    in_ptr: *const u8,
    in_len: usize,
    out_len_ptr: *mut u32,
) -> *mut u8 {
    if name_ptr.is_null() || in_ptr.is_null() || out_len_ptr.is_null() {
        return std::ptr::null_mut();
    }
    let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len));
    let input = std::str::from_utf8(std::slice::from_raw_parts(in_ptr, in_len));
    let answer = match (name, input) {
        (Ok(name), Ok(input)) => call(name, input),
        (Err(_), _) => agv_agro::json::err("the call name isn't valid UTF-8"),
        (_, Err(_)) => agv_agro::json::err("the call input isn't valid UTF-8"),
    };
    // a boxed slice, because its allocation is exactly its length, which is the capacity
    // `agv_free_u8` rebuilds. A `String`'s spare capacity would make that free the wrong size
    let bytes = answer.into_bytes().into_boxed_slice();
    let Ok(len) = u32::try_from(bytes.len()) else {
        return std::ptr::null_mut();
    };
    // the slot comes from `agv_alloc_u8`, which promises one-byte alignment and no more
    out_len_ptr.write_unaligned(len);
    Box::into_raw(bytes).cast::<u8>()
}

/// Answers one op by name:
///
/// - `new {site, typical, years: [{year, weather}], provenance, seed}`: each file's text, which
///   `parse_place` reads, and a garden on that place in place of any before it, with a new screen
///   over it, answered with its view
/// - `press {key}`: the key by its name (`key_named`) through `rules::screen::press`, as a shell
///   hands it a key: `{outcome, view}`, the outcome `null` for a key that changed only the screen
/// - `apply {verb}`: `{outcome, view}`, the outcome `day`, `season` or `refused`. The verb goes
///   straight to the rules, for the bots and the tests, and the screen stays as it was
/// - `view {}`, `plot {}` (the planner's `GardenPlot`), `legal_verbs {}` (verb objects)
/// - `card {crop_id}`: the crop's field guide card, earned or not
/// - `save {}`: `Garden::save`'s text, and `restore {save}`: that garden back on the place `new`
///   loaded and under a new screen, since a save carries neither, answered with its view
pub fn call(name: &str, input: &str) -> String {
    let answer = match name {
        "new" => parse(name, input).and_then(new_garden),
        "press" => parse(name, input).and_then(press_key),
        "apply" => parse(name, input).and_then(apply_verb),
        "view" => parse::<NoInput>(name, input).and_then(|_| {
            with_garden(|garden, screen, events| ok(&view_of(garden, screen, events)))
        }),
        "plot" => parse::<NoInput>(name, input)
            .and_then(|_| with_garden(|garden, _, _| ok(&garden.planner_plot()))),
        "card" => parse(name, input).and_then(card),
        "legal_verbs" => parse::<NoInput>(name, input).and_then(|_| {
            with_garden(|garden, _, _| {
                let verbs: Vec<VerbJson> =
                    legal_verbs(garden).into_iter().map(Into::into).collect();
                ok(&verbs)
            })
        }),
        "save" => parse::<NoInput>(name, input)
            .and_then(|_| with_garden(|garden, _, _| ok(&garden.save()))),
        "restore" => parse(name, input).and_then(restore_garden),
        _ => Err(format!("unknown call `{name}`")),
    };
    answer.unwrap_or_else(|message| agv_agro::json::err(&message))
}

/// The input as the op's request. A parse error is serde_json's own message after the op's name,
/// as the crop science's boundary words one
fn parse<T: DeserializeOwned>(name: &str, input: &str) -> Result<T, String> {
    serde_json::from_str(input).map_err(|error| format!("{name}: {error}"))
}

/// The `ok` half of the envelope
fn ok<T: Serialize>(value: &T) -> String {
    match serde_json::to_string(value) {
        Ok(json) => format!(r#"{{"ok":{json}}}"#),
        Err(_) => agv_agro::json::err("the answer couldn't be written as JSON"),
    }
}

/// The answer `answer` writes from the garden, its screen and its last events, or the refusal for
/// no garden
fn with_garden(
    answer: impl FnOnce(&Garden, &Screen, &[Event]) -> String,
) -> Result<String, String> {
    let slot = GARDEN.read().unwrap_or_else(PoisonError::into_inner);
    let (garden, screen, events) = slot.as_ref().ok_or_else(|| NO_GARDEN.to_owned())?;
    Ok(answer(garden, screen, events))
}

fn library() -> Result<&'static Library, String> {
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let library = Library::shipped().map_err(|error| error.to_string())?;
    Ok(LIBRARY.get_or_init(|| library))
}

fn new_garden(request: NewRequest) -> Result<String, String> {
    let years: Vec<(u32, &str)> = request
        .years
        .iter()
        .map(|file| (file.year, file.weather.as_str()))
        .collect();
    let place = parse_place(&request.site, &request.typical, &years, &request.provenance)
        .map_err(|error| error.to_string())?;
    let garden =
        Garden::new(place, library()?.clone(), request.seed).map_err(|error| error.to_string())?;
    let screen = Screen::new(&garden);
    let mut slot = GARDEN.write().unwrap_or_else(PoisonError::into_inner);
    let (garden, screen, events) = slot.insert((garden, screen, Vec::new()));
    Ok(ok(&view_of(garden, screen, events)))
}

/// The events an outcome reports, none for a refusal
fn events_of(outcome: &Outcome) -> Vec<Event> {
    match outcome {
        Outcome::Day(report) => report.events.clone(),
        Outcome::Season(boundary) => boundary.events.clone(),
        Outcome::Refused(_) => Vec::new(),
    }
}

/// A key by the name on it, as the page names it: "1" to "9", "P", "W", "H", "D", "G", "N",
/// "Space", "Enter", "Escape", "Left" or "Right"
fn key_named(name: &str) -> Option<Key> {
    Some(match name {
        "P" => Key::P,
        "W" => Key::W,
        "H" => Key::H,
        "D" => Key::D,
        "G" => Key::G,
        "N" => Key::N,
        "Space" => Key::Space,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Left" => Key::Left,
        "Right" => Key::Right,
        digit => match digit.as_bytes() {
            [figure @ b'1'..=b'9'] => Key::Digit(figure - b'0'),
            _ => return None,
        },
    })
}

/// The key goes to the screen, and the events change only where it sent a verb
fn press_key(request: PressRequest) -> Result<String, String> {
    let key =
        key_named(&request.key).ok_or_else(|| format!("press: unknown key `{}`", request.key))?;
    let mut slot = GARDEN.write().unwrap_or_else(PoisonError::into_inner);
    let (garden, screen, events) = slot.as_mut().ok_or_else(|| NO_GARDEN.to_owned())?;
    let outcome = press(key, garden, screen);
    if let Some(outcome) = &outcome {
        *events = events_of(outcome);
    }
    Ok(ok(&Pressed {
        outcome: outcome.as_ref().map(OutcomeView::of),
        view: view_of(garden, screen, events),
    }))
}

fn apply_verb(request: ApplyRequest) -> Result<String, String> {
    let mut slot = GARDEN.write().unwrap_or_else(PoisonError::into_inner);
    let (garden, screen, events) = slot.as_mut().ok_or_else(|| NO_GARDEN.to_owned())?;
    let outcome = apply(garden, request.verb.into());
    *events = events_of(&outcome);
    Ok(ok(&Applied {
        outcome: OutcomeView::of(&outcome),
        view: view_of(garden, screen, events),
    }))
}

fn restore_garden(request: RestoreRequest) -> Result<String, String> {
    let mut slot = GARDEN.write().unwrap_or_else(PoisonError::into_inner);
    let (garden, screen, events) = slot.as_mut().ok_or_else(|| NO_GARDEN.to_owned())?;
    *garden = Garden::restore(&request.save, garden.place.clone(), garden.library.clone())
        .map_err(|error| error.to_string())?;
    *screen = Screen::new(garden);
    events.clear();
    Ok(ok(&view_of(garden, screen, events)))
}

fn card(request: CardRequest) -> Result<String, String> {
    let card = library()?
        .card_for(&request.crop_id)
        .ok_or_else(|| format!("{} isn't in the catalog", request.crop_id))?;
    Ok(ok(&CardView::of(&card)))
}

/// `new`'s input: the text of each of a place's files, as `scripts/write-place.mjs` writes them
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRequest {
    site: String,
    typical: String,
    /// In the order `provenance.json` names them, oldest first
    years: Vec<YearFile>,
    provenance: String,
    seed: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YearFile {
    year: u32,
    weather: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PressRequest {
    /// One of `key_named`'s names
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyRequest {
    verb: VerbJson,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CardRequest {
    crop_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreRequest {
    /// The text `save` answered
    save: String,
}

/// The input of an op that reads nothing, an empty object
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoInput {}

/// A verb as JSON carries it, `{"kind": "plant", "bed": 0, "crop_id": "arugula"}`. A bed is its
/// index in the view's `beds`
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum VerbJson {
    Plant { bed: usize, crop_id: String },
    Water { bed: usize },
    Harvest { bed: usize },
    EndDay,
    MoveRow { x_m: f64 },
    ChooseOffer { bed: usize, crop_id: String },
    DigUp { bed: usize },
    AcceptPlan,
}

impl From<VerbJson> for Verb {
    fn from(verb: VerbJson) -> Verb {
        match verb {
            VerbJson::Plant { bed, crop_id } => Verb::Plant { bed, crop_id },
            VerbJson::Water { bed } => Verb::Water { bed },
            VerbJson::Harvest { bed } => Verb::Harvest { bed },
            VerbJson::EndDay => Verb::EndDay,
            VerbJson::MoveRow { x_m } => Verb::MoveRow { x_m },
            VerbJson::ChooseOffer { bed, crop_id } => Verb::ChooseOffer { bed, crop_id },
            VerbJson::DigUp { bed } => Verb::DigUp { bed },
            VerbJson::AcceptPlan => Verb::AcceptPlan,
        }
    }
}

impl From<Verb> for VerbJson {
    fn from(verb: Verb) -> VerbJson {
        match verb {
            Verb::Plant { bed, crop_id } => VerbJson::Plant { bed, crop_id },
            Verb::Water { bed } => VerbJson::Water { bed },
            Verb::Harvest { bed } => VerbJson::Harvest { bed },
            Verb::EndDay => VerbJson::EndDay,
            Verb::MoveRow { x_m } => VerbJson::MoveRow { x_m },
            Verb::ChooseOffer { bed, crop_id } => VerbJson::ChooseOffer { bed, crop_id },
            Verb::DigUp { bed } => VerbJson::DigUp { bed },
            Verb::AcceptPlan => VerbJson::AcceptPlan,
        }
    }
}

/// `apply`'s answer
#[derive(Serialize)]
struct Applied<'a> {
    outcome: OutcomeView<'a>,
    view: View<'a>,
}

/// `press`'s answer, its outcome `None` where the key changed only the screen
#[derive(Serialize)]
struct Pressed<'a> {
    outcome: Option<OutcomeView<'a>>,
    view: View<'a>,
}

/// The garden this morning, as the page draws it
#[derive(Serialize)]
struct View<'a> {
    season: u32,
    day: u32,
    /// `day_label`, "Apr 9"
    date: String,
    /// The year this season runs on, which its close names in `year_label`
    year: YearView<'a>,
    between_seasons: bool,
    accepted: bool,
    weather: WeatherView,
    needs: Vec<NeedView>,
    beds: Vec<BedView<'a>>,
    row: RowView,
    plot: Footprint,
    plan: Vec<BedPlanView<'a>>,
    /// The last season's close, `None` before the first one
    boundary: Option<BoundaryView<'a>>,
    /// The crops whose cards the garden has earned, in the order it earned them
    cards: Vec<&'a str>,
    /// What the last verb did, empty after `new`, `restore` and a refusal
    events: Vec<EventView<'a>>,
    /// What the screen shows besides the garden
    screen: ScreenView<'a>,
    /// What the screen says
    lines: LinesView,
}

fn view_of<'a>(garden: &'a Garden, screen: &'a Screen, events: &'a [Event]) -> View<'a> {
    let (front_strip, back_strip) = garden.row.strips();
    let tile = &garden.row.tile;
    View {
        season: garden.season,
        day: garden.day,
        date: day_label(f64::from(garden.day)),
        year: YearView {
            year: garden.year.summary.year,
            label: &garden.year.summary.label,
        },
        between_seasons: garden.between_seasons,
        accepted: garden.accepted,
        weather: garden.weather.day(garden.day).into(),
        needs: garden.needs.iter().map(NeedView::from).collect(),
        beds: garden
            .beds
            .iter()
            .enumerate()
            .map(|(index, bed)| BedView {
                id: &bed.id,
                label: &bed.label,
                footprint: bed.footprint,
                irrigated: bed.irrigated(),
                watered_mm: bed.watered_mm,
                status_word: garden.status_word(index),
                planting: bed.standing().map(|standing| {
                    let crop_id = standing.planting.crop_id.as_str();
                    PlantingView {
                        crop_id,
                        label: garden
                            .library
                            .crop(crop_id)
                            .map_or(crop_id, |crop| crop.label()),
                        sown_day: standing.sown_day,
                        set_out_day: standing.set_out_day,
                        harvest_start_day: standing.planting.harvest_start_day,
                        harvest_end_day: standing.planting.harvest_end_day,
                        ready: standing.ready,
                        gdd: standing.gdd,
                    }
                }),
            })
            .collect(),
        row: RowView {
            footprint: garden.row.footprint,
            front_strip,
            back_strip,
            span: garden.row_span(),
            collector_width_m: tile.collector_width_m,
            pitch_m: tile.pitch_m,
            tilt_deg: tile.tilt_deg,
            clearance_height_m: tile.clearance_height_m,
            row_azimuth_deg: tile.row_azimuth_deg,
            surface_azimuth_deg: tile.surface_azimuth_deg,
            transmittance: tile.transmittance,
        },
        plot: garden.plot,
        plan: garden.plan.beds.iter().map(BedPlanView::from).collect(),
        boundary: garden.reports.last().map(|report| {
            BoundaryView::of(
                report,
                season_line(report),
                standing_of(&garden.reports).verdict,
                &PestLoss::of(garden, report),
            )
        }),
        cards: garden.unlocked_cards(),
        events: events.iter().map(EventView::from).collect(),
        screen: ScreenView::of(screen),
        lines: LinesView::of(garden, screen),
    }
}

/// A season's year: the calendar year it runs on, `None` for the typical year, and its label as a
/// season's close names it, "2016" or "a typical year"
#[derive(Serialize)]
struct YearView<'a> {
    year: Option<u32>,
    label: &'a str,
}

/// `Screen`'s fields, its page `plan` or `day`. A restore starts a new screen, since the screen
/// isn't saved
#[derive(Serialize)]
struct ScreenView<'a> {
    page: &'static str,
    /// The chosen bed, an index into the view's `beds`, or null where none is chosen
    bed: Option<usize>,
    /// P was pressed, and the top line lists the chosen bed's crops on offer
    choosing: bool,
    /// N was pressed once on the plan page, and a second N starts a new garden
    new_garden: bool,
    /// Why the last key did nothing, as the rules word it, or what a second N would do
    message: Option<&'a str>,
    /// The quiet days the last end of day passed over
    quiet_days: usize,
    /// The last season's close the plan page shows, which the screen keeps from the season's
    /// outcome, so a restore leaves it out where the view's `boundary` holds it
    boundary: Option<BoundaryView<'a>>,
    guide: Option<GuideView<'a>>,
    /// The crops whose cards this morning announces
    earned: &'a [String],
}

impl<'a> ScreenView<'a> {
    fn of(screen: &'a Screen) -> ScreenView<'a> {
        ScreenView {
            page: match screen.page {
                Page::Plan => "plan",
                Page::Day => "day",
            },
            bed: screen.bed,
            choosing: screen.choosing,
            new_garden: screen.new_garden,
            message: screen.message.as_deref(),
            quiet_days: screen.quiet_days,
            boundary: screen.boundary.as_ref().map(|boundary| {
                BoundaryView::of(
                    &boundary.report,
                    boundary.line.clone(),
                    boundary.standing.verdict.clone(),
                    &boundary.pests,
                )
            }),
            guide: screen.guide.as_ref().map(GuideView::from),
            earned: &screen.earned,
        }
    }
}

/// The field guide while it's open: where its page starts in the view's `cards`, and the crop
/// whose card is open
#[derive(Serialize)]
struct GuideView<'a> {
    first: usize,
    card: Option<&'a str>,
}

impl<'a> From<&'a Guide> for GuideView<'a> {
    fn from(guide: &'a Guide) -> GuideView<'a> {
        GuideView {
            first: guide.first,
            card: guide.card.as_deref(),
        }
    }
}

/// Every line either page can show, as `rules::text` writes them with the rules' own characters,
/// whichever page is up: a shell lays out the ones its page shows
#[derive(Serialize)]
struct LinesView {
    /// `top_line`: P's list, the field guide's list, a refusal or the morning's line
    top: String,
    /// `bed_rows`, a row per bed
    beds: Vec<String>,
    /// `bed_tip`, a bed's crop and its word for a tip over the bed, one per bed
    tips: Vec<String>,
    /// `plan_lines`, a line per bed, then the line on pests where there is one
    plan: Vec<String>,
    /// `season_lines`: the last season's close, the standing and the advice, `None` before the
    /// garden's first season has closed
    season: Option<[String; 3]>,
    /// `prompt`, the plan page's
    prompt: String,
    /// `guide_line`, the top line while the field guide is open
    guide: Option<String>,
    /// `keys_line`, the keys that work on the screen as it stands
    keys: String,
    /// The card the field guide has open, as `card` answers it
    #[serde(serialize_with = "card_view")]
    card: Option<Card>,
}

impl LinesView {
    fn of(garden: &Garden, screen: &Screen) -> LinesView {
        let guide = screen.guide.as_ref();
        LinesView {
            top: top_line(garden, screen),
            beds: bed_rows(garden, screen),
            tips: (0..garden.beds.len())
                .map(|index| bed_tip(garden, index))
                .collect(),
            plan: plan_lines(garden),
            season: season_lines(garden, screen),
            prompt: prompt(garden),
            guide: guide.map(|guide| guide_line(garden, guide)),
            keys: keys_line(garden, screen),
            card: guide
                .and_then(|guide| guide.card.as_deref())
                .and_then(|crop| garden.library.card_for(crop)),
        }
    }
}

/// The open card in the `card` op's shape
fn card_view<S: Serializer>(card: &Option<Card>, serializer: S) -> Result<S::Ok, S::Error> {
    card.as_ref().map(CardView::of).serialize(serializer)
}

/// `DayWeather`, in degrees C and millimeters
#[derive(Serialize)]
struct WeatherView {
    high_c: f64,
    low_c: f64,
    rain_mm: f64,
    rain_measured: bool,
}

impl From<DayWeather> for WeatherView {
    fn from(weather: DayWeather) -> WeatherView {
        WeatherView {
            high_c: weather.high_c,
            low_c: weather.low_c,
            rain_mm: weather.rain_mm,
            rain_measured: weather.rain_measured,
        }
    }
}

/// A need as `{kind, bed}`, with `low_c` on a frost
#[derive(Serialize)]
struct NeedView {
    kind: &'static str,
    bed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    low_c: Option<f64>,
}

impl From<&Need> for NeedView {
    fn from(need: &Need) -> NeedView {
        let (kind, bed, low_c) = match *need {
            Need::Harvest { bed, .. } => ("harvest", bed, None),
            Need::Water { bed } => ("water", bed, None),
            Need::Frost { bed, low_c } => ("frost", bed, Some(low_c)),
            Need::Plant { bed } => ("plant", bed, None),
        };
        NeedView { kind, bed, low_c }
    }
}

#[derive(Serialize)]
struct BedView<'a> {
    id: &'a str,
    label: &'a str,
    footprint: Footprint,
    irrigated: bool,
    /// Water given this morning, 0 until the bed is watered
    watered_mm: f64,
    /// `Garden::status_word`, one of eight
    status_word: &'static str,
    /// The planting standing in the bed, under cover or in the ground, `None` where none does
    planting: Option<PlantingView<'a>>,
}

#[derive(Serialize)]
struct PlantingView<'a> {
    crop_id: &'a str,
    label: &'a str,
    sown_day: u32,
    set_out_day: u32,
    harvest_start_day: f64,
    harvest_end_day: f64,
    ready: bool,
    gdd: f64,
}

/// The panel row: its footprint, the two strips within one pitch of it, the span its west edge can
/// move in, and the figures the coarse driver reads of it
#[derive(Serialize)]
struct RowView {
    footprint: Footprint,
    front_strip: Footprint,
    back_strip: Footprint,
    /// `Garden::row_span`, the west end first, in meters east of the plot's corner
    span: (f64, f64),
    collector_width_m: f64,
    pitch_m: f64,
    tilt_deg: f64,
    clearance_height_m: f64,
    row_azimuth_deg: f64,
    surface_azimuth_deg: f64,
    transmittance: f64,
}

#[derive(Serialize)]
struct BedPlanView<'a> {
    bed_id: &'a str,
    /// The player chose the first offer, which sows first
    chosen: bool,
    offers: Vec<OfferView<'a>>,
}

impl<'a> From<&'a BedPlan> for BedPlanView<'a> {
    fn from(plan: &'a BedPlan) -> BedPlanView<'a> {
        BedPlanView {
            bed_id: &plan.bed_id,
            chosen: plan.chosen,
            offers: plan.offers.iter().map(OfferView::from).collect(),
        }
    }
}

#[derive(Serialize)]
struct OfferView<'a> {
    crop_id: &'a str,
    label: &'a str,
    sow_day: f64,
    score: f64,
    recommended: bool,
}

impl<'a> From<&'a Offer> for OfferView<'a> {
    fn from(offer: &'a Offer) -> OfferView<'a> {
        OfferView {
            crop_id: &offer.crop_id,
            label: &offer.label,
            sow_day: offer.sow_day,
            score: offer.score,
            recommended: offer.recommended,
        }
    }
}

/// A season's close: its year, its line, the standing's verdict over every season so far, the
/// coach's advice, and what the pests took of each harvest, with the planner's note on that figure
/// where they took any
#[derive(Serialize)]
struct BoundaryView<'a> {
    season: u32,
    year_label: &'a str,
    line: String,
    verdict: String,
    advice: &'a str,
    pests: Vec<PestLossView>,
    /// `PestLoss::NOTE`, `None` where `pests` is empty
    pest_note: Option<&'static str>,
}

impl<'a> BoundaryView<'a> {
    fn of(
        report: &'a SeasonReport,
        line: String,
        verdict: String,
        pests: &[PestLoss],
    ) -> BoundaryView<'a> {
        BoundaryView {
            season: report.season,
            year_label: &report.year.label,
            line,
            verdict,
            advice: &report.advice.text,
            pests: pests.iter().map(PestLossView::from).collect(),
            pest_note: (!pests.is_empty()).then_some(PestLoss::NOTE),
        }
    }
}

/// What the pests took of one harvest, with `PestLoss::line`, "Pests took 21% of the arugula"
#[derive(Serialize)]
struct PestLossView {
    /// The bed's index in the view's `beds`
    bed: usize,
    crop_id: String,
    label: String,
    /// The share of the harvest, 0 to 1
    share: f64,
    line: String,
}

impl From<&PestLoss> for PestLossView {
    fn from(loss: &PestLoss) -> PestLossView {
        PestLossView {
            bed: loss.bed,
            crop_id: loss.crop_id.clone(),
            label: loss.label.clone(),
            share: loss.share,
            line: loss.line(),
        }
    }
}

/// The season outcome's close, with what happened after the last morning and the quiet days
/// passed over to the year's end
#[derive(Serialize)]
struct SeasonView<'a> {
    #[serde(flatten)]
    close: BoundaryView<'a>,
    events: Vec<EventView<'a>>,
    skipped: Vec<DayLineView<'a>>,
}

/// A morning as the rules report it
#[derive(Serialize)]
struct ReportView<'a> {
    season: u32,
    day: u32,
    date: &'a str,
    weather: WeatherView,
    needs: Vec<NeedView>,
    events: Vec<EventView<'a>>,
    /// The quiet days passed over to reach this morning, oldest first
    skipped: Vec<DayLineView<'a>>,
}

impl<'a> From<&'a DayReport> for ReportView<'a> {
    fn from(report: &'a DayReport) -> ReportView<'a> {
        ReportView {
            season: report.season,
            day: report.day,
            date: &report.date,
            weather: report.weather.into(),
            needs: report.needs.iter().map(NeedView::from).collect(),
            events: report.events.iter().map(EventView::from).collect(),
            skipped: report.skipped.iter().map(DayLineView::from).collect(),
        }
    }
}

#[derive(Serialize)]
struct DayLineView<'a> {
    day: u32,
    date: &'a str,
    weather: WeatherView,
}

impl<'a> From<&'a DayLine> for DayLineView<'a> {
    fn from(line: &'a DayLine) -> DayLineView<'a> {
        DayLineView {
            day: line.day,
            date: &line.date,
            weather: line.weather.into(),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum OutcomeView<'a> {
    Day { report: ReportView<'a> },
    Season { boundary: SeasonView<'a> },
    Refused { reason: &'a str },
}

impl<'a> OutcomeView<'a> {
    fn of(outcome: &'a Outcome) -> OutcomeView<'a> {
        match outcome {
            Outcome::Day(report) => OutcomeView::Day {
                report: report.into(),
            },
            Outcome::Season(boundary) => OutcomeView::Season {
                boundary: SeasonView {
                    close: BoundaryView::of(
                        &boundary.report,
                        boundary.line.clone(),
                        boundary.standing.verdict.clone(),
                        &boundary.pests,
                    ),
                    events: boundary.events.iter().map(EventView::from).collect(),
                    skipped: boundary.skipped.iter().map(DayLineView::from).collect(),
                },
            },
            Outcome::Refused(reason) => OutcomeView::Refused { reason },
        }
    }
}

/// An event as `{kind, ...}`. A planting's end is flat: the planting, its crop, how it ended (the
/// planner's `OutcomeKind`), the share of a full crop it brought in and the rules' explanation
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum EventView<'a> {
    Sown {
        bed: usize,
        planting: &'a str,
        indoors: bool,
    },
    SetOut {
        bed: usize,
        planting: &'a str,
    },
    Watered {
        bed: usize,
        mm: f64,
    },
    Ended {
        bed: usize,
        planting: &'a str,
        crop_id: &'a str,
        outcome: OutcomeKind,
        realized: f64,
        explanation: &'a str,
    },
    RowMoved {
        x_m: f64,
    },
    OfferChosen {
        bed_id: &'a str,
        crop_id: &'a str,
    },
    DugUp {
        bed_id: &'a str,
        crop_id: &'a str,
    },
    PlanAccepted,
    CardEarned {
        crop_id: &'a str,
    },
}

impl<'a> From<&'a Event> for EventView<'a> {
    fn from(event: &'a Event) -> EventView<'a> {
        match event {
            Event::Sown {
                bed,
                planting,
                indoors,
            } => EventView::Sown {
                bed: *bed,
                planting,
                indoors: *indoors,
            },
            Event::SetOut { bed, planting } => EventView::SetOut {
                bed: *bed,
                planting,
            },
            Event::Watered { bed, mm } => EventView::Watered { bed: *bed, mm: *mm },
            Event::Ended { bed, outcome } => EventView::Ended {
                bed: *bed,
                planting: &outcome.planting_id,
                crop_id: &outcome.crop_id,
                outcome: outcome.kind,
                realized: outcome.realized,
                explanation: &outcome.explanation,
            },
            Event::RowMoved { x_m } => EventView::RowMoved { x_m: *x_m },
            Event::OfferChosen { bed_id, crop_id } => EventView::OfferChosen { bed_id, crop_id },
            Event::DugUp { bed_id, crop_id } => EventView::DugUp { bed_id, crop_id },
            Event::PlanAccepted => EventView::PlanAccepted,
            Event::CardEarned { crop_id } => EventView::CardEarned { crop_id },
        }
    }
}

/// A field guide card as the rules build it: each figure's reading with its tier, the sentence as
/// the card prints it, whose words they are, and the watercolor on the twelve fruit cards with one
#[derive(Serialize)]
struct CardView<'a> {
    crop_id: &'a str,
    name: &'a str,
    latin_name: &'a str,
    figures: Vec<FigureView<'a>>,
    /// `Quote::line`, in quotation marks with its locator after it
    sentence: String,
    /// `Quote::source_line`, the citation line or the mark for the planner's own words
    source_line: String,
    watercolor: Option<WatercolorView<'a>>,
}

impl<'a> CardView<'a> {
    fn of(card: &'a Card) -> CardView<'a> {
        CardView {
            crop_id: &card.crop_id,
            name: &card.name,
            latin_name: &card.latin_name,
            figures: card.figures.iter().map(FigureView::from).collect(),
            sentence: card.sentence.line(),
            source_line: card.sentence.source_line(),
            watercolor: card.image.as_ref().map(WatercolorView::from),
        }
    }
}

#[derive(Serialize)]
struct FigureView<'a> {
    label: &'a str,
    /// `Figure::reading`, "15 mol/m2/day, tier C"
    reading: String,
    /// The tier's letter, `None` where the catalog records none
    tier: Option<char>,
}

impl<'a> From<&'a Figure> for FigureView<'a> {
    fn from(figure: &'a Figure) -> FigureView<'a> {
        FigureView {
            label: figure.label,
            reading: figure.reading(),
            tier: figure.tier.map(|tier| tier.letter()),
        }
    }
}

/// The watercolor's file under the game's asset root, its page on Wikimedia Commons, its size in
/// pixels and the credit shown under it in full
#[derive(Serialize)]
struct WatercolorView<'a> {
    path: &'a str,
    pom_id: &'a str,
    page: &'a str,
    width: u32,
    height: u32,
    credit: &'a str,
}

impl<'a> From<&'a Watercolor> for WatercolorView<'a> {
    fn from(watercolor: &'a Watercolor) -> WatercolorView<'a> {
        WatercolorView {
            path: &watercolor.path,
            pom_id: watercolor.pom_id,
            page: &watercolor.page,
            width: watercolor.width,
            height: watercolor.height,
            credit: watercolor.credit,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    const AMHERST: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../game/assets/places/amherst"
    );

    /// What `callJson` in `src/sim/rust-core.ts` does, from buffers this side allocates: copy the
    /// name and input in, call, read the length slot, copy the answer out, free all four
    fn through_abi(name: &[u8], input: &[u8]) -> Option<String> {
        unsafe {
            let name_ptr = agv_alloc_u8(name.len());
            name_ptr.copy_from_nonoverlapping(name.as_ptr(), name.len());
            let in_ptr = agv_alloc_u8(input.len());
            in_ptr.copy_from_nonoverlapping(input.as_ptr(), input.len());
            let slot = agv_alloc_u8(4);
            let out = agv_call(name_ptr, name.len(), in_ptr, input.len(), slot.cast());
            let answer = if out.is_null() {
                None
            } else {
                let len = slot.cast::<u32>().read_unaligned() as usize;
                let text = String::from_utf8_lossy(std::slice::from_raw_parts(out, len));
                let text = text.into_owned();
                agv_free_u8(out, len);
                Some(text)
            };
            agv_free_u8(name_ptr, name.len());
            agv_free_u8(in_ptr, input.len());
            agv_free_u8(slot, 4);
            answer
        }
    }

    fn ok_of(answer: &str) -> Value {
        let envelope: Value = serde_json::from_str(answer).expect("an envelope is JSON");
        assert!(envelope.get("err").is_none(), "{answer}");
        envelope.get("ok").cloned().unwrap_or(Value::Null)
    }

    fn err_of(answer: &str) -> String {
        let envelope: Value = serde_json::from_str(answer).expect("an envelope is JSON");
        assert!(envelope.get("ok").is_none(), "{answer}");
        envelope["err"].as_str().unwrap_or_default().to_owned()
    }

    /// `new`'s input for Amherst, from its files as `rust-game.ts`'s `placeFromFiles` builds it
    fn amherst(seed: u32) -> String {
        let read = |file: &str| {
            std::fs::read_to_string(format!("{AMHERST}/{file}"))
                .unwrap_or_else(|_| panic!("{file}"))
        };
        let provenance = read("provenance.json");
        let named: Value = serde_json::from_str(&provenance).expect("provenance.json parses");
        let years: Vec<Value> = named["weather"]["years"]
            .as_array()
            .expect("the provenance names its years")
            .iter()
            .map(|entry| {
                let year = &entry["year"];
                json!({"year": year, "weather": read(&format!("years/{year}.json"))})
            })
            .collect();
        json!({
            "site": read("site.json"),
            "typical": read("typical.json"),
            "years": years,
            "provenance": provenance,
            "seed": seed,
        })
        .to_string()
    }

    /// The Caretaker's next verb over the view: water a thirsty bed, pick a ripe planting
    fn caretaker(view: &Value) -> Option<Value> {
        view["needs"]
            .as_array()?
            .iter()
            .find_map(|need| match need["kind"].as_str() {
                Some(kind @ ("water" | "harvest")) => {
                    Some(json!({"kind": kind, "bed": need["bed"]}))
                }
                _ => None,
            })
    }

    fn apply_json(verb: &Value) -> Value {
        ok_of(&call("apply", &json!({ "verb": verb }).to_string()))
    }

    fn press_json(key: &str) -> Value {
        ok_of(&call("press", &json!({ "key": key }).to_string()))
    }

    /// The screen over a garden a `new`, a `restore` or N twice has just put up
    fn new_screen(page: &str) -> Value {
        json!({
            "page": page,
            "bed": null,
            "choosing": false,
            "new_garden": false,
            "message": null,
            "quiet_days": 0,
            "boundary": null,
            "guide": null,
            "earned": [],
        })
    }

    fn line(view: &Value, name: &str) -> String {
        view["lines"][name].as_str().unwrap_or_default().to_owned()
    }

    /// The only test that touches the module's garden, so the test threads never share one
    #[test]
    fn twenty_days_play_through_call_strings() {
        assert_eq!(err_of(&call("view", "{}")), NO_GARDEN);
        assert_eq!(
            err_of(&call("apply", r#"{"verb":{"kind":"end_day"}}"#)),
            NO_GARDEN
        );
        assert_eq!(err_of(&call("save", "{}")), NO_GARDEN);
        assert_eq!(err_of(&call("restore", r#"{"save":"{}"}"#)), NO_GARDEN);
        assert_eq!(err_of(&call("press", r#"{"key":"Space"}"#)), NO_GARDEN);

        let first = ok_of(&call("new", &amherst(1)));
        assert_eq!(
            (first["season"].as_u64(), first["day"].as_u64()),
            (Some(1), Some(1))
        );
        assert_eq!(first["date"], "Jan 1");
        // the year the season runs on, a measured one or the typical one
        assert!(first["year"]["year"].is_u64() || first["year"]["year"].is_null());
        assert!(first["year"]["label"].is_string());
        assert_eq!(first["between_seasons"], true);
        assert_eq!(first["accepted"], false);
        assert_eq!(first["beds"].as_array().map(Vec::len), Some(6));
        assert_eq!(first["plan"].as_array().map(Vec::len), Some(6));
        assert_eq!(first["beds"][0]["label"], "Bed 1");
        assert_eq!(first["beds"][0]["status_word"], "empty");
        assert!(first["beds"][0]["planting"].is_null());
        assert!(first["boundary"].is_null());
        assert_eq!(first["events"], json!([]));
        assert!(first["row"]["span"][1].as_f64() > first["row"]["span"][0].as_f64());
        // the screen a new garden starts on, and its lines as the rules write them
        assert_eq!(first["screen"], new_screen("plan"));
        assert!(line(&first, "top").starts_with("Jan 1: high "));
        assert!(line(&first, "top").contains(" \u{b0}C, low "));
        assert_eq!(first["lines"]["beds"].as_array().map(Vec::len), Some(6));
        assert_eq!(
            first["lines"]["tips"],
            json!(["empty"; 6].map(str::to_owned))
        );
        assert!(line(&first, "prompt").starts_with("Enter accepts the plan."));
        assert!(line(&first, "keys").starts_with("1 to 6 chooses a bed, P chooses its"));
        for empty in ["season", "guide", "card"] {
            assert!(first["lines"][empty].is_null(), "{empty}");
        }
        // a line per bed, then the line on pests where the plan's first crops give them one
        let plan = first["lines"]["plan"].as_array().expect("the plan's lines");
        assert!((6..=7).contains(&plan.len()), "{plan:?}");
        for (index, line) in plan[..6].iter().enumerate() {
            let bed = format!("Bed {}: ", index + 1);
            assert!(line.as_str().is_some_and(|line| line.starts_with(&bed)));
        }
        // bed 1's third offer is strawberry, which the plan sows only where it's chosen first
        assert!(plan[0]
            .as_str()
            .is_some_and(|line| line.ends_with("; or strawberry Apr 1 if you choose it first")));

        // a refused verb carries the rules' sentence and changes nothing
        let bare = apply_json(&json!({"kind": "harvest", "bed": 0}));
        assert_eq!(
            bare["outcome"],
            json!({"kind": "refused", "reason": "Bed 1 has nothing growing in it"})
        );
        assert_eq!(bare["view"], first);

        let legal = ok_of(&call("legal_verbs", "{}"));
        let legal = legal.as_array().expect("a list of verbs");
        assert!(legal.contains(&json!({"kind": "accept_plan"})));
        assert!(legal.contains(&json!({"kind": "end_day"})));
        assert!(legal.iter().all(|verb| verb["kind"].is_string()));

        let accepted = apply_json(&json!({"kind": "accept_plan"}));
        assert_eq!(accepted["outcome"]["kind"], "day");
        assert_eq!(accepted["view"]["accepted"], true);
        assert!(accepted["view"]["events"]
            .as_array()
            .is_some_and(|events| events.contains(&json!({"kind": "plan_accepted"}))));

        let mut view = accepted["view"].clone();
        for _ in 0..20 {
            for _ in 0..12 {
                let Some(verb) = caretaker(&view) else { break };
                let answered = apply_json(&verb);
                assert_eq!(answered["outcome"]["kind"], "day", "{verb} gave {answered}");
                view = answered["view"].clone();
            }
            let before = view["day"].as_u64().unwrap_or_default();
            let ended = apply_json(&json!({"kind": "end_day"}));
            view = ended["view"].clone();
            match ended["outcome"]["kind"].as_str() {
                Some("day") => {
                    let report = &ended["outcome"]["report"];
                    assert!(report["day"].as_u64() > Some(before), "{report}");
                    assert_eq!(report["day"], view["day"]);
                    assert_eq!(report["events"], view["events"]);
                }
                Some("season") => {
                    let close = &ended["outcome"]["boundary"];
                    assert!(close["line"].as_str().is_some_and(|line| !line.is_empty()));
                    assert_eq!(view["boundary"]["line"], close["line"]);
                }
                other => panic!("end_day answered {other:?}"),
            }
        }
        assert!(
            view["day"].as_u64() > Some(20),
            "twenty mornings reach past day 20"
        );
        assert_eq!(view["year"], first["year"]);

        // a save restores this morning, after the garden has moved on, with no events to show.
        // The screen isn't saved, so a new one comes up, on the day page in mid-season, and the
        // lines it words differently are the top line and the keys
        let save = ok_of(&call("save", "{}"));
        let save = save.as_str().expect("a save is text");
        apply_json(&json!({"kind": "end_day"}));
        let restored = ok_of(&call("restore", &json!({ "save": save }).to_string()));
        assert_eq!(restored["screen"], new_screen("day"));
        assert!(line(&restored, "top").starts_with(&format!(
            "{}: high ",
            view["date"].as_str().unwrap_or_default()
        )));
        assert!(line(&restored, "keys").contains(" Space ends the day, "));
        let mut expected = view.clone();
        expected["events"] = json!([]);
        expected["screen"] = new_screen("day");
        for worded in ["top", "keys"] {
            expected["lines"][worded] = restored["lines"][worded].clone();
        }
        assert_eq!(restored, expected);
        let broken = err_of(&call("restore", r#"{"save":"not a garden"}"#));
        assert!(
            broken.starts_with("the save didn't read as a garden"),
            "{broken}"
        );
        assert_eq!(
            ok_of(&call("view", "{}")),
            expected,
            "a refused restore changes nothing"
        );

        let plot = ok_of(&call("plot", "{}"));
        assert_eq!(plot["beds"].as_array().map(Vec::len), Some(6));
        assert_eq!(plot["arrays"].as_array().map(Vec::len), Some(1));
        assert!(plot["siteId"].is_string());

        // a card the garden earned at a harvest, or the first crop on offer where none was earned
        let crop = match &view["cards"][0] {
            Value::Null => view["plan"][0]["offers"][0]["crop_id"].clone(),
            earned => earned.clone(),
        };
        let card = ok_of(&call("card", &json!({ "crop_id": crop }).to_string()));
        assert_eq!(card["crop_id"], crop);
        assert!(card["sentence"]
            .as_str()
            .is_some_and(|text| text.starts_with('"')));
        assert!(card["source_line"]
            .as_str()
            .is_some_and(|text| !text.is_empty()));
        assert!(card["figures"]
            .as_array()
            .is_some_and(|figures| !figures.is_empty()));

        // the keys by name, on a new garden: Enter accepts the plan, and again leaves the plan
        // page, which changes only the screen
        let first = ok_of(&call("new", &amherst(1)));
        let accepted = press_json("Enter");
        assert_eq!(accepted["outcome"]["kind"], "day");
        assert_eq!(accepted["view"]["accepted"], true);
        assert!(line(&accepted["view"], "prompt").starts_with("Enter again starts the season."));
        let day = press_json("Enter");
        assert!(day["outcome"].is_null());
        assert_eq!(day["view"]["screen"]["page"], "day");
        assert_eq!(day["view"]["events"], accepted["view"]["events"]);
        // with no bed chosen, a key that acts on one does nothing and says so until the next key
        let none = press_json("H");
        assert!(none["outcome"].is_null());
        assert_eq!(
            line(&none["view"], "top"),
            "No bed is chosen. 1 to 6 chooses one"
        );
        // a refusal is the top line until the next key
        press_json("1");
        let bare = press_json("H");
        assert_eq!(
            bare["outcome"],
            json!({"kind": "refused", "reason": "Bed 1 has nothing growing in it"})
        );
        assert_eq!(
            line(&bare["view"], "top"),
            "Bed 1 has nothing growing in it"
        );
        let chosen = press_json("3");
        assert!(chosen["outcome"].is_null());
        assert_eq!(chosen["view"]["screen"]["bed"], 2);
        assert!(chosen["view"]["screen"]["message"].is_null());
        assert!(chosen["view"]["lines"]["beds"][2]
            .as_str()
            .is_some_and(|row| row.starts_with("> Bed 3 ")));
        // P lists the bed's crops, and Escape puts them away
        let listed = press_json("P");
        assert!(line(&listed["view"], "top").starts_with("Plant in Bed 3: 1 "));
        assert_eq!(press_json("Escape")["view"]["screen"]["choosing"], false);
        // G opens the field guide, whose list is the top line
        let guide = press_json("G");
        assert_eq!(
            guide["view"]["screen"]["guide"],
            json!({"first": 0, "card": null})
        );
        assert_eq!(
            guide["view"]["lines"]["guide"],
            guide["view"]["lines"]["top"]
        );
        assert!(line(&guide["view"], "keys").ends_with("Escape closes the field guide."));
        assert!(press_json("Escape")["view"]["screen"]["guide"].is_null());
        // Space ends the day and the quiet days after it, which the screen counts
        let ended = press_json("Space");
        assert_eq!(ended["outcome"]["kind"], "day");
        let skipped = ended["outcome"]["report"]["skipped"]
            .as_array()
            .map(Vec::len);
        assert_eq!(
            ended["view"]["screen"]["quiet_days"].as_u64(),
            skipped.map(|days| days as u64)
        );
        assert_eq!(
            ended["view"]["events"],
            ended["outcome"]["report"]["events"]
        );
        // N twice on the plan page starts over on the garden `new` made
        call("new", &amherst(1));
        let asked = press_json("N");
        assert_eq!(
            line(&asked["view"], "top"),
            "N again starts a new garden over this one"
        );
        assert_eq!(asked["view"]["screen"]["new_garden"], true);
        press_json("Enter");
        press_json("N");
        let started = press_json("N");
        assert_eq!(started["outcome"]["kind"], "day");
        assert_eq!(started["view"], first);

        // bed 1's third crop, strawberry, a perennial, chosen with P and 3, holds the bed, so its
        // line keeps the bed's annuals for the day the bed comes free
        press_json("1");
        press_json("P");
        let pressed = press_json("3");
        let chosen = pressed["view"]["lines"]["plan"][0]
            .as_str()
            .unwrap_or_default();
        assert!(
            chosen.starts_with("Bed 1: sow strawberry Apr 1, then "),
            "{chosen}"
        );
        assert!(chosen.ends_with(" if the bed comes free"), "{chosen}");
        // the plan accepted and the season played on Space alone, so it stands in bed 1 on the
        // next plan page
        for key in ["Enter", "Enter"] {
            press_json(key);
        }
        let close = loop {
            let pressed = press_json("Space");
            if pressed["outcome"]["kind"] == "season" {
                break pressed["outcome"]["boundary"].clone();
            }
        };
        // the close names the year the season ran on, the one the view carried all season
        assert_eq!(close["year_label"], first["year"]["label"]);
        let view = ok_of(&call("view", "{}"));
        assert_eq!(view["beds"][0]["status_word"], "standing");
        assert_eq!(view["beds"][0]["planting"]["crop_id"], "strawberry");
        // what the pests took of each harvest, in the season's words, on every close the view
        // carries, with the planner's note on the figure
        let pests = close["pests"]
            .as_array()
            .expect("the close lists the pests");
        assert!(!pests.is_empty());
        for loss in pests {
            let line = loss["line"].as_str().unwrap_or_default();
            assert!(line.starts_with("Pests took "), "{loss}");
        }
        assert_eq!(close["pest_note"], PestLoss::NOTE);
        for boundary in [&view["boundary"], &view["screen"]["boundary"]] {
            assert_eq!(boundary["pests"], close["pests"]);
            assert_eq!(boundary["pest_note"], close["pest_note"]);
        }
        // the dig-up is a legal verb for bed 1 alone, and D sends it
        let legal = ok_of(&call("legal_verbs", "{}"));
        let digs: Vec<&Value> = legal
            .as_array()
            .expect("a list of verbs")
            .iter()
            .filter(|verb| verb["kind"] == "dig_up")
            .collect();
        assert_eq!(digs, [&json!({"kind": "dig_up", "bed": 0})]);
        let empty = apply_json(&json!({"kind": "dig_up", "bed": 1}));
        assert_eq!(
            empty["outcome"],
            json!({"kind": "refused", "reason": "Bed 2 has nothing to dig up"})
        );
        let crop = view["beds"][0]["planting"]["crop_id"].clone();
        // the season's close put the chosen bed down, so 1 chooses bed 1 again before D
        assert_eq!(press_json("1")["view"]["screen"]["bed"], 0);
        let dug = press_json("D");
        assert_eq!(dug["outcome"]["kind"], "day");
        assert_eq!(
            dug["view"]["events"],
            json!([{"kind": "dug_up", "bed_id": "bed-1", "crop_id": crop}])
        );
        assert_eq!(dug["view"]["beds"][0]["status_word"], "empty");
        assert_eq!(
            dug["view"]["plan"][0]["offers"].as_array().map(Vec::len),
            Some(3)
        );
    }

    #[test]
    fn a_call_that_cant_run_is_an_err_envelope() {
        assert_eq!(
            err_of(&call("no_such_op", "{}")),
            "unknown call `no_such_op`"
        );
        let save = err_of(&call("restore", r#"{"save":{}}"#));
        assert!(save.starts_with("restore: invalid type: map"), "{save}");
        assert_eq!(
            err_of(&call("card", r#"{"crop_id":"no-such-crop"}"#)),
            "no-such-crop isn't in the catalog"
        );
        let verb = err_of(&call("apply", r#"{"verb":{"kind":"dig","bed":0}}"#));
        assert!(verb.starts_with("apply: unknown variant `dig`"), "{verb}");
        let extra = err_of(&call(
            "apply",
            r#"{"verb":{"kind":"water","bed":0,"mm":5}}"#,
        ));
        assert!(extra.starts_with("apply: unknown field `mm`"), "{extra}");
        let place = err_of(&call(
            "new",
            r#"{"site":"{}","typical":"{}","years":[],"provenance":"{}","seed":1}"#,
        ));
        assert!(place.starts_with("provenance.json doesn't read"), "{place}");
        // a key goes by the name on it, so the refusal comes before any garden is asked for
        for name in ["0", "10", "p", "ArrowLeft", ""] {
            let input = json!({ "key": name }).to_string();
            assert_eq!(
                err_of(&call("press", &input)),
                format!("press: unknown key `{name}`")
            );
        }
        let extra = err_of(&call("press", r#"{"key":"P","shift":true}"#));
        assert!(extra.starts_with("press: unknown field `shift`"), "{extra}");
    }

    #[test]
    fn every_key_has_its_name() {
        let names = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "P", "W", "H", "D", "G", "N", "Space",
            "Enter", "Escape", "Left", "Right",
        ];
        let keys: Vec<Key> = names.iter().filter_map(|name| key_named(name)).collect();
        assert_eq!(keys.len(), names.len());
        assert_eq!(keys[..9], (1..=9).map(Key::Digit).collect::<Vec<Key>>());
        let mut distinct = keys.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(distinct.len(), names.len());
    }

    #[test]
    fn the_exports_answer_as_the_crop_sciences_do() {
        assert_eq!(
            through_abi(b"", b"").as_deref(),
            Some(r#"{"err":"unknown call ``"}"#)
        );
        assert_eq!(
            through_abi(b"view", b"{\"x\":\"\xff\"}").as_deref(),
            Some(r#"{"err":"the call input isn't valid UTF-8"}"#)
        );
        assert_eq!(
            through_abi(b"vi\xc3", b"{}").as_deref(),
            Some(r#"{"err":"the call name isn't valid UTF-8"}"#)
        );
        let bytes = b"{}";
        let mut slot = [0xAB_u8; 4];
        let slot_ptr = slot.as_mut_ptr().cast::<u32>();
        unsafe {
            assert!(agv_call(std::ptr::null(), 0, bytes.as_ptr(), 2, slot_ptr).is_null());
            assert!(agv_call(bytes.as_ptr(), 2, std::ptr::null(), 0, slot_ptr).is_null());
            assert!(agv_call(bytes.as_ptr(), 2, bytes.as_ptr(), 2, std::ptr::null_mut()).is_null());
            agv_free_u8(std::ptr::null_mut(), 8);
        }
        assert_eq!(slot, [0xAB; 4]);
    }
}
