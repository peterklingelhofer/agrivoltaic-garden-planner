//! The key map. A key sends at most one `Verb` to the rules, or changes only what the screen
//! shows: which bed is chosen, the list of crops to plant, the field guide and which page is up.
//! Whether a verb will do is for `rules::apply` to say, and a refusal is shown as the rules word it

use bevy::prelude::{KeyCode, Resource};
use rules::{Event, Garden, Outcome, SeasonBoundary, Verb, apply};

/// Every key the game reads, in the order a frame handles them. The digits come twice, along the
/// top row and on the numeric keypad
pub const KEYS: [KeyCode; 27] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
    KeyCode::KeyP,
    KeyCode::KeyW,
    KeyCode::KeyH,
    KeyCode::KeyG,
    KeyCode::Space,
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
];

/// How far one press of an arrow moves the row's west edge, in meters
pub const ROW_STEP_M: f64 = 1.0;

/// The field guide's cards a page lists, one for each digit
pub const GUIDE_PAGE: usize = 9;

/// The field guide while G has it open: its list on the top line, and the card a digit opened in
/// place of the plot
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guide {
    /// Where the page starts in `Garden::unlocked_cards`: 0, then 9, 18 and on
    pub first: usize,
    /// The crop whose card is open, `None` while only the list is up
    pub card: Option<String>,
}

/// The two pages the screen has
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// A season's first morning: how the last season went, if one has, and the plan on offer
    Plan,
    /// A morning in the season: its line and a row per bed
    Day,
}

/// What the screen shows besides the garden
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Screen {
    pub page: Page,
    /// The chosen bed, an index into `Garden::beds`
    pub bed: usize,
    /// P was pressed: the top line lists the chosen bed's crops on offer and waits for a digit
    pub choosing: bool,
    /// Why the last key did nothing, as the rules word it, shown until the next key
    pub message: Option<String>,
    /// The quiet days the last end of day passed over
    pub quiet_days: usize,
    /// The last season's close, which the plan page shows until the next one
    pub boundary: Option<Box<SeasonBoundary>>,
    /// The field guide, while it's open
    pub guide: Option<Guide>,
    /// The crops whose cards this morning announces, from the last end of day's events
    pub earned: Vec<String>,
}

impl Screen {
    /// The screen over a new garden: the plan page between seasons, bed 1 chosen
    pub fn new(garden: &Garden) -> Screen {
        Screen {
            page: if garden.between_seasons {
                Page::Plan
            } else {
                Page::Day
            },
            bed: 0,
            choosing: false,
            message: None,
            quiet_days: 0,
            boundary: None,
            guide: None,
            earned: Vec::new(),
        }
    }
}

/// The digit a key stands for, 1 to 9, from the top row or the keypad
pub fn digit(key: KeyCode) -> Option<usize> {
    KEYS[..18]
        .iter()
        .position(|&each| each == key)
        .map(|index| index % 9 + 1)
}

/// The top row's key for a digit from 1 to 9
pub fn digit_key(digit: usize) -> Option<KeyCode> {
    (1..=9).contains(&digit).then(|| KEYS[digit - 1])
}

/// One key press. The verb it maps to goes to `apply`, and its outcome comes back. A key that
/// only changes the screen returns `None`
pub fn press(key: KeyCode, garden: &mut Garden, screen: &mut Screen) -> Option<Outcome> {
    screen.message = None;
    if screen.choosing {
        return choose(key, garden, screen);
    }
    if screen.guide.is_some() {
        read_guide(key, garden, screen);
        return None;
    }
    let bed = screen.bed;
    let verb = match key {
        KeyCode::KeyW => Verb::Water { bed },
        KeyCode::KeyH => Verb::Harvest { bed },
        KeyCode::Space => Verb::EndDay,
        // the plan accepted, Enter again leaves the plan page for the season's first morning
        KeyCode::Enter if screen.page == Page::Plan && garden.accepted => {
            screen.page = Page::Day;
            return None;
        }
        KeyCode::Enter => Verb::AcceptPlan,
        KeyCode::ArrowLeft => Verb::MoveRow {
            x_m: garden.row.footprint.x - ROW_STEP_M,
        },
        KeyCode::ArrowRight => Verb::MoveRow {
            x_m: garden.row.footprint.x + ROW_STEP_M,
        },
        KeyCode::KeyG => {
            screen.guide = Some(Guide::default());
            return None;
        }
        KeyCode::KeyP => {
            if garden
                .plan
                .beds
                .get(bed)
                .is_some_and(|plan| !plan.offers.is_empty())
            {
                screen.choosing = true;
            } else {
                screen.message = Some(format!(
                    "The plan offers nothing for {}",
                    label(garden, bed)
                ));
            }
            return None;
        }
        key => {
            if let Some(number) = digit(key).filter(|&number| number <= garden.beds.len()) {
                screen.bed = number - 1;
            }
            return None;
        }
    };
    Some(send(verb, garden, screen))
}

/// A key while the field guide is open: a digit opens that card of the page, G turns to the next
/// page, back to the first after the last, Escape closes the guide, and any other key leaves it
/// up. None sends a verb
fn read_guide(key: KeyCode, garden: &Garden, screen: &mut Screen) {
    let cards = garden.unlocked_cards();
    let Some(guide) = screen.guide.as_mut() else {
        return;
    };
    match key {
        KeyCode::Escape => screen.guide = None,
        KeyCode::KeyG => {
            guide.first = if guide.first + GUIDE_PAGE < cards.len() {
                guide.first + GUIDE_PAGE
            } else {
                0
            };
        }
        key => {
            if let Some(crop) = digit(key).and_then(|number| cards.get(guide.first + number - 1)) {
                guide.card = Some((*crop).to_owned());
            }
        }
    }
}

/// A key while the chosen bed's crops are listed: a digit plants that crop, Escape puts the list
/// away, and any other key leaves it up
fn choose(key: KeyCode, garden: &mut Garden, screen: &mut Screen) -> Option<Outcome> {
    if key == KeyCode::Escape {
        screen.choosing = false;
        return None;
    }
    let bed = screen.bed;
    let crop_id = digit(key)
        .and_then(|number| garden.plan.beds.get(bed)?.offers.get(number - 1))?
        .crop_id
        .clone();
    screen.choosing = false;
    Some(send(Verb::Plant { bed, crop_id }, garden, screen))
}

/// The cards a report's events announce
fn earned_in(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::CardEarned { crop_id } => Some(crop_id.clone()),
            _ => None,
        })
        .collect()
}

/// The verb goes to the rules, and the screen follows what came back: the end of a day leaves the
/// plan page and brings the new morning's cards, a season's close puts the plan page up, a moved
/// row puts it back up because its new plan waits to be accepted, and a refusal is shown
fn send(verb: Verb, garden: &mut Garden, screen: &mut Screen) -> Outcome {
    let ends_day = verb == Verb::EndDay;
    let outcome = apply(garden, verb);
    match &outcome {
        Outcome::Day(report) => {
            if ends_day {
                screen.page = Page::Day;
                screen.quiet_days = report.skipped.len();
                screen.earned = earned_in(&report.events);
            }
            if report
                .events
                .iter()
                .any(|event| matches!(event, Event::RowMoved { .. }))
            {
                screen.page = Page::Plan;
            }
        }
        Outcome::Season(boundary) => {
            screen.page = Page::Plan;
            screen.quiet_days = 0;
            screen.earned = earned_in(&boundary.events);
            screen.boundary = Some(boundary.clone());
        }
        Outcome::Refused(reason) => screen.message = Some(reason.clone()),
    }
    outcome
}

/// The bed's own label, "Bed 3"
pub fn label(garden: &Garden, bed: usize) -> String {
    garden
        .beds
        .get(bed)
        .map_or_else(|| format!("Bed {}", bed + 1), |each| each.label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    #[test]
    fn the_digits_choose_beds_and_change_nothing_in_the_garden() {
        let mut garden = garden();
        let before = garden.clone();
        let mut screen = Screen::new(&garden);
        assert_eq!(press(KeyCode::Digit4, &mut garden, &mut screen), None);
        assert_eq!(screen.bed, 3);
        // there's no seventh bed, so 7 keeps the choice
        press(KeyCode::Digit7, &mut garden, &mut screen);
        assert_eq!(screen.bed, 3);
        assert_eq!(garden, before);
        assert_eq!(digit_key(4), Some(KeyCode::Digit4));
        assert_eq!(digit_key(0), None);
        assert_eq!(digit_key(10), None);
        // the keypad's digits choose as the top row's do
        press(KeyCode::Numpad2, &mut garden, &mut screen);
        assert_eq!(screen.bed, 1);
        assert_eq!(digit(KeyCode::Numpad9), Some(9));
    }

    #[test]
    fn enter_accepts_the_plan_and_again_leaves_the_plan_page() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        assert_eq!(screen.page, Page::Plan);
        let accepted = press(KeyCode::Enter, &mut garden, &mut screen);
        assert!(matches!(accepted, Some(Outcome::Day(_))));
        assert!(garden.accepted);
        assert_eq!(screen.page, Page::Plan);
        let before = garden.clone();
        assert_eq!(press(KeyCode::Enter, &mut garden, &mut screen), None);
        assert_eq!(screen.page, Page::Day);
        assert_eq!(garden, before);
        // on the day page Enter asks the rules again, and their refusal is shown as given
        let again = press(KeyCode::Enter, &mut garden, &mut screen);
        assert!(matches!(again, Some(Outcome::Refused(_))));
        assert_eq!(
            screen.message.as_deref(),
            Some("This season's plan is already accepted")
        );
    }

    #[test]
    fn a_moved_row_puts_the_plan_page_back_up() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        press(KeyCode::Enter, &mut garden, &mut screen);
        press(KeyCode::Enter, &mut garden, &mut screen);
        let west = garden.row.footprint.x;
        press(KeyCode::ArrowLeft, &mut garden, &mut screen);
        assert_eq!(garden.row.footprint.x, west - ROW_STEP_M);
        assert!(!garden.accepted);
        assert_eq!(screen.page, Page::Plan);
        // the row's west end is the plot's edge, so a second step west is the rules' to refuse
        press(KeyCode::ArrowLeft, &mut garden, &mut screen);
        assert!(
            screen
                .message
                .as_deref()
                .is_some_and(|why| why.starts_with("The row's west edge stays on the plot"))
        );
    }

    #[test]
    fn g_its_digits_and_escape_open_the_guide_and_its_cards_and_send_no_verb() {
        let mut garden = garden();
        // twelve crops harvested in earlier seasons, so the guide has two pages
        let crops: Vec<String> = garden.library.crops[..12]
            .iter()
            .map(|crop| crop.id.clone())
            .collect();
        for crop in &crops {
            garden.history.push(rules::SeasonRecord {
                season: 1,
                year: Some(2022),
                bed_id: "bed-1".to_owned(),
                crop_id: crop.clone(),
                harvested: true,
            });
        }
        let before = garden.clone();
        let mut screen = Screen::new(&garden);
        for key in [KeyCode::KeyG, KeyCode::Digit3] {
            assert_eq!(press(key, &mut garden, &mut screen), None);
        }
        assert_eq!(
            screen
                .guide
                .as_ref()
                .and_then(|guide| guide.card.as_deref()),
            Some(crops[2].as_str())
        );
        // a key that would send a verb sends none while the guide is open, and a digit picks a
        // card, not a bed
        for key in [
            KeyCode::Space,
            KeyCode::KeyW,
            KeyCode::Enter,
            KeyCode::Digit1,
        ] {
            assert_eq!(press(key, &mut garden, &mut screen), None);
        }
        assert_eq!(screen.bed, 0);
        // G turns the page, a digit past the page's end does nothing, and G again comes back
        press(KeyCode::KeyG, &mut garden, &mut screen);
        assert_eq!(
            screen.guide.as_ref().map(|guide| guide.first),
            Some(GUIDE_PAGE)
        );
        press(KeyCode::Digit2, &mut garden, &mut screen);
        assert_eq!(
            screen
                .guide
                .as_ref()
                .and_then(|guide| guide.card.as_deref()),
            Some(crops[10].as_str())
        );
        press(KeyCode::Digit9, &mut garden, &mut screen);
        assert_eq!(
            screen
                .guide
                .as_ref()
                .and_then(|guide| guide.card.as_deref()),
            Some(crops[10].as_str())
        );
        press(KeyCode::KeyG, &mut garden, &mut screen);
        assert_eq!(screen.guide.as_ref().map(|guide| guide.first), Some(0));
        assert_eq!(press(KeyCode::Escape, &mut garden, &mut screen), None);
        assert_eq!(screen.guide, None);
        assert_eq!(garden, before);
    }

    #[test]
    fn p_lists_the_offers_a_digit_plants_one_and_escape_puts_them_away() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        press(KeyCode::KeyP, &mut garden, &mut screen);
        assert!(screen.choosing);
        press(KeyCode::Escape, &mut garden, &mut screen);
        assert!(!screen.choosing);
        // on the first morning no window is open, and the rules say so
        press(KeyCode::KeyP, &mut garden, &mut screen);
        let planted = press(KeyCode::Digit1, &mut garden, &mut screen);
        assert!(matches!(planted, Some(Outcome::Refused(_))));
        assert!(!screen.choosing);
        assert!(screen.message.is_some());
        // H on an empty bed sends its verb, and the rules say why it won't do
        let picked = press(KeyCode::KeyH, &mut garden, &mut screen);
        assert!(matches!(picked, Some(Outcome::Refused(_))));
        assert_eq!(
            screen.message.as_deref(),
            Some("Bed 1 has nothing growing in it")
        );
    }
}
