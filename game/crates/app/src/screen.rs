//! What the screen says and where (DESIGN.md 4.1): the morning's line at the top, a row per bed
//! at the left with one status word, and the plot at the right. On a season's first morning the
//! last season's close, the plan on offer and the two prompts take the bed rows' place. While the
//! field guide is open its list is the top line, the bed rows are at the left on either page, and
//! a card a digit opens takes the plot's place. All of it is plain values, so the screenshot check
//! lays out the same boxes the app draws.
//!
//! Every line comes from the rules, `rules::text`'s and a card's, shown as they give them, folded
//! to the ASCII that Bevy's embedded font holds

use rules::screen::{Page, Screen};
use rules::text::{bed_rows, plan_lines, prompt, season_lines, top_line};
use rules::{Card, Footprint, Garden, Watercolor};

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
pub(crate) fn text_width(chars: usize) -> f32 {
    chars as f32 * FONT_PX * ADVANCE_EM
}

/// The height of `lines` lines
pub(crate) fn text_height(lines: usize) -> f32 {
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

    let mut band = vec![("top", ascii(&top_line(garden, screen)))];
    if page == Page::Plan
        && let Some(lines) = season_lines(garden, screen)
    {
        band.extend(
            ["season", "standing", "advice"]
                .into_iter()
                .zip(lines.map(|line| ascii(&line))),
        );
    }
    let mut y = MARGIN_PX;
    for (name, text) in band {
        let block = paragraph(name, wrap(&text, full), MARGIN_PX, y.round());
        y = block.area.bottom() + GAP_PX;
        paragraphs.push(block);
    }

    let column_top = y.round();
    let column = match page {
        Page::Day => vec![("beds", folded(bed_rows(garden, screen)))],
        Page::Plan => {
            let plan = folded(plan_lines(garden));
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
                ("prompt", wrap(&ascii(&prompt(garden)), columns)),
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

/// The rules' lines, each folded to the font's ASCII
fn folded(lines: Vec<String>) -> Vec<String> {
    lines.iter().map(|line| ascii(line)).collect()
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
pub(crate) fn ascii(text: &str) -> String {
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
    use rules::Crop;
    use rules::screen::Guide;

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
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
