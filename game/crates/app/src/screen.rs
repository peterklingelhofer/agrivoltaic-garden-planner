//! What the screen says and where (DESIGN.md 4.1): the morning's line at the top, a row per bed
//! at the left with one status word, and the plot at the right. On a season's first morning the
//! last season's close, the plan on offer and the two prompts take the bed rows' place. While the
//! field guide is open its list is the top line, the bed rows are at the left on either page, and
//! a card a digit opens takes the plot's place. All of it is plain values, so the screenshot check
//! lays out the same boxes the app draws.
//!
//! Every figure comes from the rules: the date, the weather, the needs, the standing, the advice,
//! the plan's dates and a card's every line. The app words the morning and the bed rows, and shows
//! the rules' own sentences as they give them, folded to the ASCII that Bevy's embedded font holds

use rules::{
    Card, Crop, Footprint, GamePlanting, Garden, Need, PlantHabit, Watercolor, day_label, morning,
};

use crate::keys::{GUIDE_PAGE, Guide, Page, Screen, label};

/// One size for all the text, in logical pixels
pub const FONT_PX: f32 = 18.0;

/// A character's width over the font size: every glyph of Bevy's embedded FiraMono subset
/// advances 600 of the font's 1000 units per em
const ADVANCE_EM: f32 = 0.6;

/// A line's height over the font size: Bevy's default `LineHeight`, which is also FiraMono's
/// ascender and descender together, so a line's glyphs stay inside its box
const LINE_EM: f32 = 1.2;

/// Around the window's edge
const MARGIN_PX: f32 = 16.0;

/// Between two paragraphs
const GAP_PX: f32 = 12.0;

/// Between the left column and the plot
const COLUMN_GAP_PX: f32 = 24.0;

/// Ground shown around the plot on each side, in meters
const PLOT_MARGIN_M: f32 = 0.8;

/// The plan page's column holds at least this many characters, so its prompts wrap in few lines,
/// and at most this many, so the plot keeps its room
const PLAN_COLUMNS: (usize, usize) = (40, 64);

/// The share of a card's width its watercolor's column takes beside the text
const PICTURE_SHARE: f32 = 0.4;

/// Between a watercolor and its credit
const CREDIT_GAP_PX: f32 = 6.0;

/// A rectangle on the window in logical pixels, from its top-left corner with `y` down
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Whether the two share any area. Edges that only touch don't count
    pub fn overlaps(&self, other: &Area) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

/// A block of text: its lines, and the box they fill at `FONT_PX`
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub name: &'static str,
    pub lines: Vec<String>,
    pub area: Area,
}

/// The screen at one window size
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The top line first
    pub paragraphs: Vec<Paragraph>,
    /// Where the plot's camera draws
    pub viewport: Area,
    /// Where the plot's ground lands inside it
    pub plot: Area,
    /// The open card, drawn in the viewport in place of the plot
    pub card: Option<CardLayout>,
}

/// A card in its box: the name, the figures, the sentence, whose words it is, and the watercolor
/// with its credit under it
#[derive(Debug, Clone, PartialEq)]
pub struct CardLayout {
    /// The plot's viewport
    pub area: Area,
    /// The credit last, where there's a picture
    pub paragraphs: Vec<Paragraph>,
    pub picture: Option<Picture>,
}

/// A watercolor fitted into its room at its own proportions
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub area: Area,
    /// Under the game's asset root
    pub path: String,
}

/// The width of a line of `chars` characters
fn text_width(chars: usize) -> f32 {
    chars as f32 * FONT_PX * ADVANCE_EM
}

/// The height of `lines` lines
fn text_height(lines: usize) -> f32 {
    lines as f32 * FONT_PX * LINE_EM
}

/// How many characters a line `width` wide holds
fn columns_in(width: f32) -> usize {
    (width / (FONT_PX * ADVANCE_EM)).floor().max(1.0) as usize
}

fn paragraph(name: &'static str, lines: Vec<String>, x: f32, y: f32) -> Paragraph {
    let chars = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let area = Area {
        x,
        y,
        width: text_width(chars),
        height: text_height(lines.len()),
    };
    Paragraph { name, lines, area }
}

/// The screen for a window of `window` logical pixels: the top band across the window, the
/// column under it at the left, and the plot's viewport in what's left
pub fn layout(garden: &Garden, screen: &Screen, window: (f32, f32)) -> Layout {
    let (width, height) = window;
    let full = columns_in(width - 2.0 * MARGIN_PX);
    let mut paragraphs = Vec::new();
    // the field guide keeps the bed rows at the left on either page, so a card has one box
    let page = if screen.guide.is_some() {
        Page::Day
    } else {
        screen.page
    };

    let mut band = vec![("top", top_line(garden, screen))];
    if page == Page::Plan
        && let Some(lines) = season_lines(screen)
    {
        band.extend(["season", "standing", "advice"].into_iter().zip(lines));
    }
    let mut y = MARGIN_PX;
    for (name, text) in band {
        let block = paragraph(name, wrap(&text, full), MARGIN_PX, y.round());
        y = block.area.bottom() + GAP_PX;
        paragraphs.push(block);
    }

    let column_top = y.round();
    let column = match page {
        Page::Day => vec![("beds", bed_rows(garden, screen))],
        Page::Plan => {
            let plan = plan_lines(garden);
            let longest = plan
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(0);
            let columns = longest.clamp(PLAN_COLUMNS.0, PLAN_COLUMNS.1).min(full);
            vec![
                (
                    "plan",
                    plan.iter().flat_map(|line| wrap(line, columns)).collect(),
                ),
                ("prompt", wrap(&prompt(garden), columns)),
            ]
        }
    };
    let mut y = column_top;
    let mut right = MARGIN_PX;
    for (name, lines) in column {
        let block = paragraph(name, lines, MARGIN_PX, y.round());
        y = block.area.bottom() + GAP_PX;
        right = right.max(block.area.right());
        paragraphs.push(block);
    }

    let x = (right + COLUMN_GAP_PX).round();
    let viewport = Area {
        x,
        y: column_top,
        width: (width - MARGIN_PX - x).floor().max(1.0),
        height: (height - MARGIN_PX - column_top).floor().max(1.0),
    };
    let card = screen
        .guide
        .as_ref()
        .and_then(|guide| guide.card.as_deref())
        .and_then(|crop| garden.library.card_for(crop))
        .map(|card| card_layout(&card, viewport));
    Layout {
        paragraphs,
        plot: fit(&garden.plot, viewport),
        viewport,
        card,
    }
}

/// Paragraphs one under another from `(x, y)`, a gap between each
fn stacked(blocks: Vec<(&'static str, Vec<String>)>, x: f32, y: f32) -> Vec<Paragraph> {
    let mut y = y;
    blocks
        .into_iter()
        .map(|(name, lines)| {
            let block = paragraph(name, lines, x, y.round());
            y = block.area.bottom() + GAP_PX;
            block
        })
        .collect()
}

/// A card's text in `columns` characters: its name over its Latin name, the figures with their
/// labels in one column, the sentence and whose words it is. A figure's line wraps only where it
/// can't fit whole
fn card_text(card: &Card, columns: usize) -> Vec<(&'static str, Vec<String>)> {
    let labels = card
        .figures
        .iter()
        .map(|figure| figure.label.len())
        .max()
        .unwrap_or(0);
    let figures = card
        .figures
        .iter()
        .flat_map(|figure| {
            let line = ascii(&format!("{:<labels$}  {}", figure.label, figure.reading()));
            if line.chars().count() <= columns {
                vec![line]
            } else {
                wrap(&line, columns)
            }
        })
        .collect();
    let mut heading = wrap(&ascii(&card.name), columns);
    heading.extend(wrap(&ascii(&card.latin_name), columns));
    vec![
        ("card-name", heading),
        ("card-figures", figures),
        (
            "card-sentence",
            wrap(&ascii(&card.sentence.line()), columns),
        ),
        (
            "card-source",
            wrap(&ascii(&card.sentence.source_line()), columns),
        ),
    ]
}

/// A card in its box. A card with a watercolor puts it in a column at the right with its credit
/// under it, where the figures still fit whole at the left and the text fits the box's height,
/// and under the text otherwise
fn card_layout(card: &Card, area: Area) -> CardLayout {
    let across = || stacked(card_text(card, columns_in(area.width)), area.x, area.y);
    let Some(image) = &card.image else {
        return CardLayout {
            area,
            paragraphs: across(),
            picture: None,
        };
    };
    let column = ((area.width - COLUMN_GAP_PX) * PICTURE_SHARE).floor();
    let text_columns = columns_in(area.width - COLUMN_GAP_PX - column);
    let beside = stacked(card_text(card, text_columns), area.x, area.y);
    // the figures fit whole where none of their lines wrapped
    let figures_fit = beside
        .iter()
        .find(|paragraph| paragraph.name == "card-figures")
        .is_some_and(|figures| figures.lines.len() == card.figures.len());
    let text_bottom = |text: &[Paragraph]| text.last().map_or(area.y, |last| last.area.bottom());
    let (mut paragraphs, room) = if figures_fit && text_bottom(&beside) <= area.bottom() {
        let room = Area {
            x: area.right() - column,
            y: area.y,
            width: column,
            height: area.height,
        };
        (beside, room)
    } else {
        let text = across();
        let top = (text_bottom(&text) + GAP_PX).round();
        let room = Area {
            x: area.x,
            y: top,
            width: area.width,
            height: (area.bottom() - top).max(1.0),
        };
        (text, room)
    };
    let (picture, credit) = fitted(image, room);
    paragraphs.push(credit);
    CardLayout {
        area,
        paragraphs,
        picture: Some(picture),
    }
}

/// The watercolor at the top of its room at its own proportions, never larger than its pixels, and
/// the Library's credit under it in full
fn fitted(image: &Watercolor, room: Area) -> (Picture, Paragraph) {
    let credit = wrap(&ascii(image.credit), columns_in(room.width));
    let height = (room.height - CREDIT_GAP_PX - text_height(credit.len())).max(1.0);
    let (pixels_wide, pixels_tall) = (image.width as f32, image.height as f32);
    let scale = (room.width / pixels_wide)
        .min(height / pixels_tall)
        .min(1.0);
    let area = Area {
        x: room.x,
        y: room.y,
        width: (pixels_wide * scale).round(),
        height: (pixels_tall * scale).round(),
    };
    let credit = paragraph(
        "card-credit",
        credit,
        room.x,
        (area.bottom() + CREDIT_GAP_PX).round(),
    );
    let picture = Picture {
        area,
        path: image.path.clone(),
    };
    (picture, credit)
}

/// The least the plot's camera shows, in meters: the plot and its margin
pub fn plot_view(plot: &Footprint) -> (f32, f32) {
    (
        plot.width as f32 + 2.0 * PLOT_MARGIN_M,
        plot.length as f32 + 2.0 * PLOT_MARGIN_M,
    )
}

/// Where the plot's ground lands in the viewport, centered and scaled as `ScalingMode::AutoMin`
/// fits `plot_view` to it
fn fit(plot: &Footprint, viewport: Area) -> Area {
    let (view_width, view_height) = plot_view(plot);
    let px_per_m = (viewport.width / view_width).min(viewport.height / view_height);
    let width = plot.width as f32 * px_per_m;
    let height = plot.length as f32 * px_per_m;
    Area {
        x: viewport.x + (viewport.width - width) / 2.0,
        y: viewport.y + (viewport.height - height) / 2.0,
        width,
        height,
    }
}

/// The top line: the chosen bed's crops while P waits for a digit, a refusal until the next key,
/// and the morning's line otherwise
fn top_line(garden: &Garden, screen: &Screen) -> String {
    if screen.choosing {
        let offers = garden
            .plan
            .beds
            .get(screen.bed)
            .map_or(&[][..], |plan| &plan.offers);
        let listed: Vec<String> = offers
            .iter()
            .enumerate()
            .map(|(index, offer)| format!("{} {}", index + 1, offer.label))
            .collect();
        return ascii(&format!(
            "Plant in {}: {}. Escape cancels.",
            label(garden, screen.bed),
            listed.join(", ")
        ));
    }
    if let Some(guide) = &screen.guide {
        return guide_line(garden, guide);
    }
    if let Some(message) = &screen.message {
        return ascii(message);
    }
    day_line(garden, screen)
}

/// The crop's label, or its id where the catalog has no such crop
fn crop_label<'a>(garden: &'a Garden, id: &'a str) -> &'a str {
    garden.library.crop(id).map_or(id, Crop::label)
}

/// The field guide's top line: its cards, nine to a page, each with the digit that opens it
fn guide_line(garden: &Garden, guide: &Guide) -> String {
    let cards = garden.unlocked_cards();
    if cards.is_empty() {
        return "No cards yet: a crop joins the field guide at its first harvest here. Escape \
                closes."
            .to_owned();
    }
    let page: Vec<String> = cards
        .iter()
        .skip(guide.first)
        .take(GUIDE_PAGE)
        .enumerate()
        .map(|(index, crop)| format!("{} {}", index + 1, crop_label(garden, crop)))
        .collect();
    let line = if cards.len() <= GUIDE_PAGE {
        format!("Field guide: {}. Escape closes.", page.join(", "))
    } else {
        format!(
            "Field guide, {} to {} of {}: {}. G turns the page, and Escape closes.",
            guide.first + 1,
            guide.first + page.len(),
            cards.len(),
            page.join(", ")
        )
    };
    ascii(&line)
}

/// The morning's new cards, "Tomato joined your field guide." or "Arugula and bok choy joined your
/// field guide."
fn earned_words(garden: &Garden, earned: &[String]) -> String {
    let names: Vec<&str> = earned.iter().map(|crop| crop_label(garden, crop)).collect();
    let listed = match names.as_slice() {
        [] => return String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let mut characters = listed.chars();
    let capitalized: String = characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default();
    format!("{capitalized} joined your field guide.")
}

/// The morning's line: the date, the quiet days passed over to reach it, the day's three weather
/// facts, the cards the morning brings and the needs. The day page says when nothing needs the
/// player, and the plan page leaves that to its prompts
fn day_line(garden: &Garden, screen: &Screen) -> String {
    let report = morning(garden);
    let weather = report.weather;
    let quiet = match screen.quiet_days {
        0 => String::new(),
        1 => ", after a quiet day".to_owned(),
        days => format!(", after {days} quiet days"),
    };
    // rain that rounds to 0.0 mm at one decimal reads as none
    let rain = if weather.rain_mm < 0.05 {
        "no rain".to_owned()
    } else if weather.rain_measured {
        format!("{:.1} mm of rain", weather.rain_mm)
    } else {
        format!("{:.1} mm of rain by the monthly normal", weather.rain_mm)
    };
    let mut line = format!(
        "{}{quiet}: high {} C, low {} C, {rain}.",
        report.date,
        whole(weather.high_c),
        whole(weather.low_c),
    );
    let cards = earned_words(garden, &screen.earned);
    if !cards.is_empty() {
        line.push(' ');
        line.push_str(&cards);
    }
    let needs = needs_words(&report.needs);
    if !needs.is_empty() {
        line.push(' ');
        line.push_str(&needs);
    } else if screen.page == Page::Day {
        line.push_str(" Nothing needs you this morning.");
    }
    ascii(&line)
}

/// A temperature to the whole degree, with no negative zero
fn whole(celsius: f64) -> String {
    format!("{}", celsius.round() + 0.0)
}

/// The needs as plain words, one sentence for each kind, the beds of a kind together
fn needs_words(needs: &[Need]) -> String {
    let beds = |kind: fn(&Need) -> Option<usize>| {
        let mut beds: Vec<usize> = needs.iter().filter_map(kind).collect();
        beds.sort_unstable();
        beds.dedup();
        beds
    };
    let ripe = beds(|need| match need {
        Need::Harvest { bed, .. } => Some(*bed),
        _ => None,
    });
    let dry = beds(|need| match need {
        Need::Water { bed } => Some(*bed),
        _ => None,
    });
    let frost = beds(|need| match need {
        Need::Frost { bed, .. } => Some(*bed),
        _ => None,
    });
    let free = beds(|need| match need {
        Need::Plant { bed } => Some(*bed),
        _ => None,
    });
    let mut sentences = Vec::new();
    if !ripe.is_empty() {
        sentences.push(format!("{} ready to pick.", subject(&ripe, "is", "are")));
    }
    if !dry.is_empty() {
        sentences.push(format!("{} water.", subject(&dry, "wants", "want")));
    }
    let low = needs.iter().find_map(|need| match need {
        Need::Frost { low_c, .. } => Some(*low_c),
        _ => None,
    });
    if let Some(low_c) = low {
        let tenths = (low_c * 10.0).round() / 10.0 + 0.0;
        sentences.push(format!(
            "Frost tonight at {tenths:.1} C in {}.",
            beds_named(&frost)
        ));
    }
    if !free.is_empty() {
        sentences.push(format!("{} planted.", subject(&free, "can be", "can be")));
    }
    sentences.join(" ")
}

/// "Bed 3 wants" or "Beds 3 and 5 want"
fn subject(beds: &[usize], one: &str, many: &str) -> String {
    match beds {
        [_] => format!("{} {one}", beds_named(beds)),
        _ => format!("{} {many}", beds_named(beds)),
    }
}

/// "Bed 3", "Beds 3 and 5" or "Beds 1, 2 and 6", numbered as the keys that choose them
fn beds_named(beds: &[usize]) -> String {
    let numbers: Vec<String> = beds.iter().map(|bed| (bed + 1).to_string()).collect();
    match numbers.as_slice() {
        [] => String::new(),
        [one] => format!("Bed {one}"),
        [rest @ .., last] => format!("Beds {} and {last}", rest.join(", ")),
    }
}

/// A row per bed: the chosen one marked, its crop, and the rules' one word for it
fn bed_rows(garden: &Garden, screen: &Screen) -> Vec<String> {
    let crops: Vec<String> = (0..garden.beds.len())
        .map(|index| shown_crop(garden, index))
        .collect();
    // as wide as the longest crop this season's plan can put in, so the column holds still
    let width = garden
        .plan
        .beds
        .iter()
        .flat_map(|plan| &plan.offers)
        .map(|offer| offer.label.chars().count())
        .chain(crops.iter().map(|crop| crop.chars().count()))
        .max()
        .unwrap_or(0);
    garden
        .beds
        .iter()
        .enumerate()
        .map(|(index, bed)| {
            let mark = if index == screen.bed { '>' } else { ' ' };
            ascii(&format!(
                "{mark} {}  {:<width$}  {}",
                bed.label,
                crops[index],
                garden.status_word(index)
            ))
        })
        .collect()
}

/// The crop a bed's row names: the one standing in it, or the last one if it was picked or lost
/// to frost
fn shown_crop(garden: &Garden, index: usize) -> String {
    let bed = &garden.beds[index];
    let planting = bed.standing().or_else(|| {
        bed.plantings
            .last()
            .filter(|_| matches!(garden.status_word(index), "done" | "frosted"))
    });
    planting.map_or_else(String::new, |planting| {
        let id = &planting.planting.crop_id;
        garden
            .library
            .crop(id)
            .map_or(id.as_str(), |crop| crop.label())
            .to_owned()
    })
}

/// The plan on offer, a line per bed: each crop with the calendar's sowing day
fn plan_lines(garden: &Garden) -> Vec<String> {
    garden
        .beds
        .iter()
        .enumerate()
        .map(|(index, bed)| {
            let offers = garden
                .plan
                .beds
                .get(index)
                .map_or(&[][..], |plan| &plan.offers);
            if offers.is_empty() {
                return ascii(&format!("{}: nothing on offer", bed.label));
            }
            let sowings: Vec<String> = offers
                .iter()
                .map(|offer| format!("{} {}", offer.label, day_label(offer.sow_day)))
                .collect();
            ascii(&format!("{}: sow {}", bed.label, sowings.join(", ")))
        })
        .collect()
}

/// The last season's close: its line, the standing over every season so far, and the advice
fn season_lines(screen: &Screen) -> Option<[String; 3]> {
    let boundary = screen.boundary.as_ref()?;
    Some([
        ascii(&format!(
            "Season {} ({}): {}.",
            boundary.report.season, boundary.report.year.label, boundary.line
        )),
        ascii(&boundary.standing.verdict),
        ascii(&boundary.advice.text),
    ])
}

/// The plan page's prompt, before and after the plan is accepted
fn prompt(garden: &Garden) -> String {
    if garden.accepted {
        "Enter again starts the season. Then 1 to 6 chooses a bed, W waters it, H picks it, P \
         plants it, and Space ends the day."
            .to_owned()
    } else {
        "Enter accepts the plan. The left and right arrows move the row by one meter.".to_owned()
    }
}

/// How far a planting has come toward maturity, 0 to 1: its degree-days over the crop's figure,
/// and 1 once it's ripe. A crop with no thermal figure ripens by its harvest window alone, so it
/// reads 0 until then
pub fn growth(garden: &Garden, planting: &GamePlanting) -> f32 {
    if planting.ready {
        return 1.0;
    }
    garden
        .library
        .crop(&planting.planting.crop_id)
        .and_then(|crop| crop.thermal)
        .filter(|thermal| thermal.gdd_to_maturity > 0.0)
        .map_or(0.0, |thermal| {
            (planting.gdd / thermal.gdd_to_maturity).clamp(0.0, 1.0) as f32
        })
}

/// The five groups the plot's marks take their color from, out of the catalog's twelve habits
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HabitGroup {
    Leaves,
    Upright,
    Bush,
    Vine,
    Tree,
}

pub fn habit_group(habit: PlantHabit) -> HabitGroup {
    match habit {
        PlantHabit::Rosette | PlantHabit::Groundcover => HabitGroup::Leaves,
        PlantHabit::UprightHerb | PlantHabit::ClumpingGrass | PlantHabit::Rhizomatous => {
            HabitGroup::Upright
        }
        PlantHabit::Bush | PlantHabit::Caned => HabitGroup::Bush,
        PlantHabit::ViningGround | PlantHabit::ViningTrellised => HabitGroup::Vine,
        PlantHabit::ColumnarTree | PlantHabit::VaseTree | PlantHabit::SpreadingTree => {
            HabitGroup::Tree
        }
    }
}

/// Breaks text at spaces into lines of at most `columns` characters. A figure stays on one line
/// with the word after it, its unit, and with the word before it, as in "Apr 9" or "Bed 3", and a
/// run longer than a line is cut
fn wrap(text: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(1);
    let mut runs: Vec<String> = Vec::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let joins = word.starts_with(|character: char| character.is_ascii_digit())
            || runs
                .last()
                .is_some_and(|run| run.ends_with(|character: char| character.is_ascii_digit()));
        match runs.last_mut() {
            Some(run) if joins => {
                run.push(' ');
                run.push_str(word);
            }
            _ => runs.push(word.to_owned()),
        }
    }
    // a run too long for any line goes back to its words, and only a word that long is cut
    let words = runs.iter().flat_map(|run| {
        if run.chars().count() > columns {
            run.split(' ').collect()
        } else {
            vec![run.as_str()]
        }
    });
    let mut lines = Vec::new();
    let mut line = String::new();
    for run in words {
        let mut word: Vec<char> = run.chars().collect();
        while word.len() > columns {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            lines.push(word.drain(..columns).collect());
        }
        let length = line.chars().count();
        if length > 0 && length + 1 + word.len() > columns {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.extend(word);
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// Text in the embedded font's printable ASCII. The rules write a few characters the font lacks:
/// the degree sign is dropped, so "-1.2 \u{b0}C" reads "-1.2 C", superscripts become digits,
/// curly quotes and the dashes become their ASCII forms, and anything else becomes "?"
fn ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            ' '..='~' => out.push(character),
            '\u{b0}' => {}
            '\u{b2}' => out.push('2'),
            '\u{b3}' => out.push('3'),
            '\u{2018}' | '\u{2019}' | '\u{2bc}' | '\u{2032}' => out.push('\''),
            '\u{201c}' | '\u{201d}' | '\u{2033}' => out.push('"'),
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2212}' => {
                out.push('-')
            }
            '\u{d7}' => out.push('x'),
            '\u{2026}' => out.push_str("..."),
            '\u{b7}' => out.push('.'),
            '\n' | '\t' | '\u{a0}' | '\u{2009}' | '\u{202f}' => out.push(' '),
            _ => out.push('?'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::press;
    use bevy::prelude::KeyCode;

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    #[test]
    fn the_needs_read_as_plain_words_a_sentence_a_kind() {
        let needs = [
            Need::Water { bed: 2 },
            Need::Harvest {
                bed: 4,
                planting: "bed-5:arugula:99".to_owned(),
            },
            Need::Water { bed: 0 },
            Need::Frost {
                bed: 1,
                low_c: -1.46,
            },
            Need::Frost {
                bed: 5,
                low_c: -1.46,
            },
            Need::Plant { bed: 3 },
        ];
        assert_eq!(
            needs_words(&needs),
            "Bed 5 is ready to pick. Beds 1 and 3 want water. Frost tonight at -1.5 C in Beds 2 \
             and 6. Bed 4 can be planted."
        );
        assert_eq!(
            needs_words(&[
                Need::Water { bed: 0 },
                Need::Water { bed: 1 },
                Need::Water { bed: 5 }
            ]),
            "Beds 1, 2 and 6 want water."
        );
        assert_eq!(needs_words(&[]), "");
    }

    #[test]
    fn the_first_morning_reads_its_date_and_weather_and_the_plan() {
        let garden = garden();
        let screen = Screen::new(&garden);
        let line = top_line(&garden, &screen);
        assert!(line.starts_with("Jan 1: high "), "{line}");
        assert!(line.ends_with('.'));
        assert_eq!(plan_lines(&garden).len(), 6);
        assert!(
            plan_lines(&garden)
                .iter()
                .all(|line| line.starts_with("Bed ") && line.contains(": sow "))
        );
        assert!(season_lines(&screen).is_none());
        assert!(prompt(&garden).starts_with("Enter accepts the plan"));
    }

    #[test]
    fn the_bed_rows_mark_the_chosen_bed_and_hold_one_width() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        press(KeyCode::Digit3, &mut garden, &mut screen);
        let rows = bed_rows(&garden, &screen);
        assert_eq!(rows.len(), 6);
        assert!(rows[2].starts_with("> Bed 3"));
        assert!(rows[0].starts_with("  Bed 1"));
        assert!(rows.iter().all(|row| row.ends_with("empty")));
        assert!(rows.iter().all(|row| row.len() == rows[0].len()));
    }

    #[test]
    fn wrapping_keeps_words_whole_and_lines_inside_their_columns() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 10), [""]);
        for line in wrap(&"word ".repeat(40), 23) {
            assert!(line.chars().count() <= 23);
        }
        // a figure keeps its unit and its month on its line wherever the run fits one
        for columns in 15..40 {
            for line in wrap("The panels made about 8,100 kWh by Apr 9.", columns) {
                assert!(line.chars().count() <= columns);
                assert!(!line.starts_with("kWh") && !line.starts_with('9'), "{line}");
            }
        }
        assert_eq!(
            wrap("made about 8,100 kWh", 12),
            ["made about", "8,100 kWh"]
        );
    }

    #[test]
    fn the_rules_characters_fold_to_the_fonts_ascii() {
        assert_eq!(
            ascii(
                "The night before May 3 fell to -1.2 \u{b0}C, and basil doesn\u{2019}t tolerate frost"
            ),
            "The night before May 3 fell to -1.2 C, and basil doesn't tolerate frost"
        );
        assert_eq!(ascii("12 mol/m\u{b2}/d"), "12 mol/m2/d");
        assert_eq!(ascii("\u{2212}3"), "-3");
        assert!(ascii("caf\u{e9}").is_ascii());
    }

    #[test]
    fn no_two_boxes_overlap_and_none_reaches_the_plot() {
        let garden = garden();
        let mut screen = Screen::new(&garden);
        for window in [(1280.0, 720.0), (900.0, 600.0), (1920.0, 1080.0)] {
            for page in [Page::Plan, Page::Day] {
                screen.page = page;
                let layout = layout(&garden, &screen, window);
                let areas: Vec<Area> = layout
                    .paragraphs
                    .iter()
                    .map(|paragraph| paragraph.area)
                    .collect();
                for (index, area) in areas.iter().enumerate() {
                    assert!(!area.overlaps(&layout.viewport), "{area:?} {window:?}");
                    for other in &areas[index + 1..] {
                        assert!(!area.overlaps(other), "{area:?} and {other:?}");
                    }
                }
                assert!(layout.plot.x >= layout.viewport.x);
                assert!(layout.plot.bottom() <= layout.viewport.bottom() + 0.01);
            }
        }
        // a long refusal wraps inside the window
        screen.message = Some("word ".repeat(80));
        let layout = layout(&garden, &screen, (1280.0, 720.0));
        assert!(layout.paragraphs[0].lines.len() > 1);
        assert!(layout.paragraphs[0].area.right() <= 1280.0 - MARGIN_PX);
    }

    /// A garden whose history holds a harvest of each crop, so its field guide lists them
    fn with_cards(crops: &[&str]) -> Garden {
        let mut garden = garden();
        for crop in crops {
            garden.history.push(rules::SeasonRecord {
                season: 1,
                year: Some(2022),
                bed_id: "bed-1".to_owned(),
                crop_id: (*crop).to_owned(),
                harvested: true,
            });
        }
        garden
    }

    #[test]
    fn the_guide_lists_its_cards_by_digit_and_the_morning_announces_new_ones() {
        let garden = with_cards(&["tomato", "basil", "arugula"]);
        let mut screen = Screen::new(&garden);
        press(KeyCode::KeyG, &mut garden.clone(), &mut screen);
        assert_eq!(
            top_line(&garden, &screen),
            "Field guide: 1 tomato, 2 basil, 3 arugula. Escape closes."
        );
        let empty = Garden::amherst().expect("Amherst loads");
        assert!(top_line(&empty, &screen).starts_with("No cards yet"));
        // twelve cards make two pages
        let crops: Vec<&str> = empty.library.crops[..12]
            .iter()
            .map(|crop| crop.id.as_str())
            .collect();
        let twelve = with_cards(&crops);
        assert!(top_line(&twelve, &screen).starts_with("Field guide, 1 to 9 of 12: 1 "));
        assert!(top_line(&twelve, &screen).ends_with(". G turns the page, and Escape closes."));
        // the morning a card is earned, its line says so and the bed rows stay as they were
        screen.guide = None;
        screen.page = Page::Day;
        let rows = bed_rows(&garden, &screen);
        screen.earned = vec!["tomato".to_owned()];
        let line = top_line(&garden, &screen);
        assert!(line.contains(" C, ") && line.contains(". Tomato joined your field guide."));
        assert_eq!(bed_rows(&garden, &screen), rows);
        screen.earned = vec![
            "arugula".to_owned(),
            "bok-choy".to_owned(),
            "kale".to_owned(),
        ];
        assert!(
            top_line(&garden, &screen)
                .contains("Arugula, bok choy and kale joined your field guide.")
        );
    }

    #[test]
    fn every_card_of_the_catalog_fits_its_box_at_1280_by_720() {
        // the guide's top line at its longest: a page of the nine longest labels
        let base = garden();
        let mut longest: Vec<&Crop> = base.library.crops.iter().collect();
        longest.sort_by_key(|crop| std::cmp::Reverse(crop.label().len()));
        let crops: Vec<&str> = longest
            .iter()
            .take(12)
            .map(|crop| crop.id.as_str())
            .collect();
        let garden = with_cards(&crops);
        let mut screen = Screen::new(&garden);
        let mut beside = 0;
        let mut pictures = 0;
        for page in [Page::Plan, Page::Day] {
            screen.page = page;
            for crop in &garden.library.crops {
                screen.guide = Some(Guide {
                    first: 0,
                    card: Some(crop.id.clone()),
                });
                let layout = layout(&garden, &screen, (1280.0, 720.0));
                let card = layout.card.as_ref().expect("an open card");
                assert_eq!(card.area, layout.viewport);
                let mut boxes: Vec<(&str, Area)> = card
                    .paragraphs
                    .iter()
                    .map(|paragraph| (paragraph.name, paragraph.area))
                    .collect();
                if let Some(picture) = &card.picture {
                    pictures += 1;
                    boxes.push(("picture", picture.area));
                    let image = garden
                        .library
                        .watercolor_for(&crop.id)
                        .expect("a watercolor");
                    // fitted, never stretched: its proportions are the PNG's to the rounding
                    let drawn = picture.area.width / picture.area.height;
                    let own = image.width as f32 / image.height as f32;
                    assert!((drawn / own - 1.0).abs() < 0.01, "{} is stretched", crop.id);
                    assert!(
                        picture.area.height >= 150.0,
                        "{} is {:?}",
                        crop.id,
                        picture.area
                    );
                    let credit = card.paragraphs.last().expect("the credit");
                    assert_eq!(credit.name, "card-credit");
                    assert!(credit.area.y >= picture.area.bottom());
                    assert_eq!(credit.lines.join(" "), rules::LIBRARY_CREDIT);
                    beside += usize::from(picture.area.x > card.area.x);
                }
                for (index, (name, area)) in boxes.iter().enumerate() {
                    assert!(
                        area.x >= card.area.x
                            && area.y >= card.area.y
                            && area.right() <= card.area.right() + 0.5
                            && area.bottom() <= card.area.bottom() + 0.5,
                        "{}: {name} {area:?} leaves {:?}",
                        crop.id,
                        card.area
                    );
                    for (other, next) in &boxes[index + 1..] {
                        assert!(!area.overlaps(next), "{}: {name} overlaps {other}", crop.id);
                    }
                }
                for paragraph in &layout.paragraphs {
                    assert!(!paragraph.area.overlaps(&card.area), "{}", paragraph.name);
                }
                assert!(
                    card.paragraphs
                        .iter()
                        .all(|paragraph| paragraph.lines.iter().all(|line| line.is_ascii()))
                );
            }
        }
        assert_eq!(pictures, 24, "twelve watercolors on each page");
        assert_eq!(beside, 24, "each fits beside its text");
    }
}
