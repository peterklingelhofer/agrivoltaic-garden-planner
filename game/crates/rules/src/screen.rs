//! The key map and what the screen shows besides the garden, which both shells share. A key sends
//! at most one `Verb` to the rules, or changes only what the screen shows: which bed is chosen, the
//! list of crops to plant or to sow first, the field guide and which page is up. N twice on the
//! plan page starts a new garden. Whether a verb will do is for `apply` to say, and a refusal is
//! shown as the rules word it. A shell turns its own keys into `Key`, and `text` words the screen

use crate::boundary::SeasonBoundary;
use crate::day::Event;
use crate::garden::Garden;
use crate::verbs::{Outcome, Verb, apply, morning};

/// How far one press of an arrow moves the row's west edge, in meters
pub const ROW_STEP_M: f64 = 1.0;

/// The field guide's cards a page lists, one for each digit
pub const GUIDE_PAGE: usize = 9;

/// What the top line says when a key that acts on a bed finds none chosen, with the garden's
/// count of beds
pub fn no_bed(beds: usize) -> String {
    format!("No bed is chosen. 1 to {beds} chooses one")
}

/// Every key the game reads, in the order a shell handles the ones that went down together. A
/// shell reads both rows of digits as `Digit`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    /// 1 to 9. Any other figure does nothing
    Digit(u8),
    P,
    W,
    H,
    D,
    /// Lays drip on the chosen bed between seasons, or takes it off
    I,
    /// Builds the next bed between seasons
    B,
    G,
    N,
    Space,
    Enter,
    Escape,
    /// The left arrow
    Left,
    /// The right arrow
    Right,
    /// The up arrow, which adds a module column to the row between seasons
    Up,
    /// The down arrow, which takes a module column off the row between seasons
    Down,
}

impl Key {
    /// The key for a digit from 1 to 9
    pub fn digit(number: usize) -> Option<Key> {
        u8::try_from(number)
            .ok()
            .filter(|number| (1..=9).contains(number))
            .map(Key::Digit)
    }
}

/// The digit a key stands for, 1 to 9
fn digit(key: Key) -> Option<usize> {
    match key {
        Key::Digit(number @ 1..=9) => Some(usize::from(number)),
        _ => None,
    }
}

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
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub page: Page,
    /// The chosen bed, an index into `Garden::beds`, or none: a morning puts the chosen bed
    /// down, and so does the bed's own digit pressed again
    pub bed: Option<usize>,
    /// P was pressed: the top line lists the chosen bed's crops on offer and waits for a digit
    pub choosing: bool,
    /// N was pressed once on the plan page: a second N starts a new garden, and any other key
    /// cancels
    pub new_garden: bool,
    /// Why the last key did nothing, as the rules word it, or what a second N would do, shown
    /// until the next key
    pub message: Option<String>,
    /// The quiet days the last end of day passed over
    pub quiet_days: usize,
    /// The last season's close, which the plan page shows until the next one
    pub boundary: Option<Box<SeasonBoundary>>,
    /// The field guide, while it's open
    pub guide: Option<Guide>,
    /// The crops whose cards this morning announces, from the last end of day's events
    pub earned: Vec<String>,
    /// A bed was watered, harvested, planted or dug up this morning, so the morning's line says
    /// nothing else needs the player. Put down by the next morning
    pub acted: bool,
}

impl Screen {
    /// The screen over a new garden: the plan page between seasons, no bed chosen yet
    pub fn new(garden: &Garden) -> Screen {
        Screen {
            page: if garden.between_seasons {
                Page::Plan
            } else {
                Page::Day
            },
            bed: None,
            choosing: false,
            new_garden: false,
            message: None,
            quiet_days: 0,
            boundary: None,
            guide: None,
            earned: Vec::new(),
            acted: false,
        }
    }
}

/// One key press. The verb it maps to goes to `apply`, and its outcome comes back. A key that
/// only changes the screen returns `None`, and a new garden returns its first morning
pub fn press(key: Key, garden: &mut Garden, screen: &mut Screen) -> Option<Outcome> {
    screen.message = None;
    let new_garden = std::mem::take(&mut screen.new_garden);
    if screen.choosing {
        return choose(key, garden, screen);
    }
    if screen.guide.is_some() {
        read_guide(key, garden, screen);
        return None;
    }
    let verb = match key {
        Key::W => Verb::Water {
            bed: chosen(garden, screen)?,
        },
        Key::H => Verb::Harvest {
            bed: chosen(garden, screen)?,
        },
        Key::D => Verb::DigUp {
            bed: chosen(garden, screen)?,
        },
        Key::I => Verb::Drip {
            bed: chosen(garden, screen)?,
        },
        Key::B => Verb::BuildBed,
        Key::Space => Verb::EndDay,
        // the plan accepted, Enter again leaves the plan page for the season's first morning
        Key::Enter if screen.page == Page::Plan && garden.accepted => {
            screen.page = Page::Day;
            return None;
        }
        Key::Enter => Verb::AcceptPlan,
        Key::Left => Verb::MoveRow {
            x_m: garden.row.footprint.x - ROW_STEP_M,
        },
        Key::Right => Verb::MoveRow {
            x_m: garden.row.footprint.x + ROW_STEP_M,
        },
        Key::Up => Verb::ResizeRow {
            columns: garden.row_columns() + 1,
        },
        Key::Down => Verb::ResizeRow {
            columns: garden.row_columns().saturating_sub(1),
        },
        Key::G => {
            screen.guide = Some(Guide::default());
            return None;
        }
        Key::N if screen.page == Page::Plan => {
            if !new_garden {
                screen.new_garden = true;
                screen.message = Some("N again starts a new garden over this one".to_owned());
                return None;
            }
            *garden = Garden::new(garden.place.clone(), garden.library.clone(), garden.seed)
                .expect("the garden's own place and tables build a garden");
            *screen = Screen::new(garden);
            return Some(Outcome::Day(morning(garden)));
        }
        Key::P => {
            let bed = chosen(garden, screen)?;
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
                // the bed's own digit again puts it down
                let bed = Some(number - 1);
                screen.bed = if screen.bed == bed { None } else { bed };
            }
            return None;
        }
    };
    Some(send(verb, garden, screen))
}

/// The chosen bed, for a key that acts on one. With none chosen the key does nothing, and the
/// top line says so until the next key
fn chosen(garden: &Garden, screen: &mut Screen) -> Option<usize> {
    if screen.bed.is_none() {
        screen.message = Some(no_bed(garden.beds.len()));
    }
    screen.bed
}

/// A key while the field guide is open: a digit opens that card of the page, G turns to the next
/// page, back to the first after the last, Escape closes the guide, and any other key leaves it
/// up. None sends a verb
fn read_guide(key: Key, garden: &Garden, screen: &mut Screen) {
    let cards = garden.unlocked_cards();
    let Some(guide) = screen.guide.as_mut() else {
        return;
    };
    match key {
        Key::Escape => screen.guide = None,
        Key::G => {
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

/// A key while the chosen bed's crops are listed: a digit plants that crop on the day page and
/// makes it the bed's first crop on the plan page, Escape puts the list away, and any other key
/// leaves it up
fn choose(key: Key, garden: &mut Garden, screen: &mut Screen) -> Option<Outcome> {
    if key == Key::Escape {
        screen.choosing = false;
        return None;
    }
    let Some(bed) = screen.bed else {
        screen.choosing = false;
        return None;
    };
    let crop_id = digit(key)
        .and_then(|number| garden.plan.beds.get(bed)?.offers.get(number - 1))?
        .crop_id
        .clone();
    screen.choosing = false;
    let verb = match screen.page {
        Page::Plan => Verb::ChooseOffer { bed, crop_id },
        Page::Day => Verb::Plant { bed, crop_id },
    };
    Some(send(verb, garden, screen))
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
/// plan page and brings the new morning's cards, a season's close puts the plan page up, a moved,
/// longer or shorter row or a new bed puts it back up because its new plan waits to be accepted,
/// and a refusal is shown
fn send(verb: Verb, garden: &mut Garden, screen: &mut Screen) -> Outcome {
    let ends_day = verb == Verb::EndDay;
    let acts = matches!(
        verb,
        Verb::Water { .. } | Verb::Harvest { .. } | Verb::Plant { .. } | Verb::DigUp { .. }
    );
    let outcome = apply(garden, verb);
    match &outcome {
        Outcome::Day(report) => {
            if ends_day {
                screen.page = Page::Day;
                screen.quiet_days = report.skipped.len();
                screen.earned = earned_in(&report.events);
                // the morning puts the chosen bed down, so the next key names the bed it means
                screen.bed = None;
                screen.acted = false;
            } else if acts {
                screen.acted = true;
            }
            if report.events.iter().any(|event| {
                matches!(
                    event,
                    Event::RowMoved { .. } | Event::RowResized { .. } | Event::BedBuilt { .. }
                )
            }) {
                screen.page = Page::Plan;
            }
        }
        Outcome::Season(boundary) => {
            screen.page = Page::Plan;
            screen.quiet_days = 0;
            screen.earned = earned_in(&boundary.events);
            screen.boundary = Some(boundary.clone());
            screen.bed = None;
            screen.acted = false;
        }
        Outcome::Refused(reason) => screen.message = Some(reason.clone()),
    }
    outcome
}

/// The bed's own label, "Bed 3"
pub(crate) fn label(garden: &Garden, bed: usize) -> String {
    garden
        .beds
        .get(bed)
        .map_or_else(|| format!("Bed {}", bed + 1), |each| each.label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::Need;

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    #[test]
    fn the_digits_choose_beds_and_change_nothing_in_the_garden() {
        let mut garden = garden();
        let before = garden.clone();
        let mut screen = Screen::new(&garden);
        assert_eq!(press(Key::Digit(4), &mut garden, &mut screen), None);
        assert_eq!(screen.bed, Some(3));
        // there's no seventh bed, so 7 keeps the choice, and a figure past 9 is no key
        press(Key::Digit(7), &mut garden, &mut screen);
        assert_eq!(screen.bed, Some(3));
        for figure in [0, 10] {
            assert_eq!(press(Key::Digit(figure), &mut garden, &mut screen), None);
            assert_eq!(screen.bed, Some(3));
        }
        assert_eq!(garden, before);
        assert_eq!(Key::digit(4), Some(Key::Digit(4)));
        assert_eq!(Key::digit(0), None);
        assert_eq!(Key::digit(10), None);
    }

    #[test]
    fn a_verb_done_this_morning_is_remembered_until_the_next_morning() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        press(Key::Enter, &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        assert!(!screen.acted);
        // on to the first morning a bed wants water or is ripe, which a refusal doesn't bring
        let mut mornings = 0;
        let (bed, key) = loop {
            let need = garden.needs.iter().find_map(|need| match need {
                Need::Water { bed } => Some((*bed, Key::W)),
                Need::Harvest { bed, .. } => Some((*bed, Key::H)),
                _ => None,
            });
            if let Some(found) = need {
                break found;
            }
            assert!(mornings < 300, "a season with nothing to water or pick");
            mornings += 1;
            press(Key::Space, &mut garden, &mut screen);
            assert!(!screen.acted);
        };
        press(
            Key::Digit(u8::try_from(bed + 1).expect("a digit")),
            &mut garden,
            &mut screen,
        );
        let done = press(key, &mut garden, &mut screen);
        assert!(matches!(done, Some(Outcome::Day(_))), "{done:?}");
        assert!(screen.acted);
        press(Key::Space, &mut garden, &mut screen);
        assert!(!screen.acted);
    }

    #[test]
    fn b_and_the_up_and_down_arrows_change_the_plot_and_put_the_plan_page_back_up() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        // the plan accepted and its page left, each key brings it back with a plan to accept
        for key in [Key::Up, Key::Down, Key::B] {
            press(Key::Enter, &mut garden, &mut screen);
            press(Key::Enter, &mut garden, &mut screen);
            assert_eq!(screen.page, Page::Day);
            assert!(matches!(
                press(key, &mut garden, &mut screen),
                Some(Outcome::Day(_))
            ));
            assert_eq!(screen.page, Page::Plan, "{key:?}");
            assert!(!garden.accepted);
        }
        assert_eq!((garden.row_columns(), garden.beds.len()), (6, 7));
        // a refusal says why on the top line
        for _ in 0..4 {
            press(Key::Down, &mut garden, &mut screen);
        }
        assert_eq!(garden.row_columns(), 2);
        press(Key::Down, &mut garden, &mut screen);
        assert_eq!(
            screen.message.as_deref(),
            Some("The row is 2 module columns at its shortest")
        );
    }

    #[test]
    fn a_beds_digit_again_puts_it_down_and_so_does_a_morning() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        assert_eq!(screen.bed, None);
        assert_eq!(press(Key::Digit(1), &mut garden, &mut screen), None);
        assert_eq!(screen.bed, Some(0));
        assert_eq!(press(Key::Digit(1), &mut garden, &mut screen), None);
        assert_eq!(screen.bed, None);
        // with no bed chosen a key that acts on one does nothing and says so
        let before = garden.clone();
        for key in [Key::W, Key::H, Key::D, Key::I, Key::P] {
            assert_eq!(press(key, &mut garden, &mut screen), None);
            assert_eq!(screen.message, Some(no_bed(6)));
            assert!(!screen.choosing);
        }
        assert_eq!(garden, before);
        press(Key::Digit(3), &mut garden, &mut screen);
        assert_eq!(screen.bed, Some(2));
        // the plan accepted and the season started, the bed stays chosen until a morning passes
        press(Key::Enter, &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        assert_eq!(screen.bed, Some(2));
        assert!(matches!(
            press(Key::Space, &mut garden, &mut screen),
            Some(Outcome::Day(_))
        ));
        assert_eq!(screen.bed, None);
    }

    #[test]
    fn enter_accepts_the_plan_and_again_leaves_the_plan_page() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        assert_eq!(screen.page, Page::Plan);
        let accepted = press(Key::Enter, &mut garden, &mut screen);
        assert!(matches!(accepted, Some(Outcome::Day(_))));
        assert!(garden.accepted);
        assert_eq!(screen.page, Page::Plan);
        let before = garden.clone();
        assert_eq!(press(Key::Enter, &mut garden, &mut screen), None);
        assert_eq!(screen.page, Page::Day);
        assert_eq!(garden, before);
        // on the day page Enter asks the rules again, and their refusal is shown as given
        let again = press(Key::Enter, &mut garden, &mut screen);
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
        press(Key::Enter, &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        let west = garden.row.footprint.x;
        press(Key::Left, &mut garden, &mut screen);
        assert_eq!(garden.row.footprint.x, west - ROW_STEP_M);
        assert!(!garden.accepted);
        assert_eq!(screen.page, Page::Plan);
        // the row's west end is the plot's edge, so a second step west is the rules' to refuse
        press(Key::Left, &mut garden, &mut screen);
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
            garden.history.push(crate::SeasonRecord {
                season: 1,
                year: Some(2022),
                bed_id: "bed-1".to_owned(),
                crop_id: crop.clone(),
                harvested: true,
            });
        }
        let before = garden.clone();
        let mut screen = Screen::new(&garden);
        for key in [Key::G, Key::Digit(3)] {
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
        for key in [Key::Space, Key::W, Key::Enter, Key::Digit(1)] {
            assert_eq!(press(key, &mut garden, &mut screen), None);
        }
        assert_eq!(screen.bed, None);
        // G turns the page, a digit past the page's end does nothing, and G again comes back
        press(Key::G, &mut garden, &mut screen);
        assert_eq!(
            screen.guide.as_ref().map(|guide| guide.first),
            Some(GUIDE_PAGE)
        );
        press(Key::Digit(2), &mut garden, &mut screen);
        assert_eq!(
            screen
                .guide
                .as_ref()
                .and_then(|guide| guide.card.as_deref()),
            Some(crops[10].as_str())
        );
        press(Key::Digit(9), &mut garden, &mut screen);
        assert_eq!(
            screen
                .guide
                .as_ref()
                .and_then(|guide| guide.card.as_deref()),
            Some(crops[10].as_str())
        );
        press(Key::G, &mut garden, &mut screen);
        assert_eq!(screen.guide.as_ref().map(|guide| guide.first), Some(0));
        assert_eq!(press(Key::Escape, &mut garden, &mut screen), None);
        assert_eq!(screen.guide, None);
        assert_eq!(garden, before);
    }

    #[test]
    fn p_lists_the_offers_a_digit_plants_one_and_escape_puts_them_away() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        // bed 1 chosen, since a new screen chooses none
        press(Key::Digit(1), &mut garden, &mut screen);
        press(Key::P, &mut garden, &mut screen);
        assert!(screen.choosing);
        press(Key::Escape, &mut garden, &mut screen);
        assert!(!screen.choosing);
        // on the plan page a digit makes that crop the bed's first
        let second = garden.plan.beds[0].offers[1].crop_id.clone();
        press(Key::P, &mut garden, &mut screen);
        let chosen = press(Key::Digit(2), &mut garden, &mut screen);
        assert!(matches!(chosen, Some(Outcome::Day(_))));
        assert_eq!(garden.plan.beds[0].offers[0].crop_id, second);
        assert!(!screen.choosing);
        // on the day page it plants, and on the first morning no window is open, which the
        // rules say
        press(Key::Enter, &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        assert_eq!(screen.page, Page::Day);
        press(Key::P, &mut garden, &mut screen);
        let planted = press(Key::Digit(1), &mut garden, &mut screen);
        assert!(matches!(planted, Some(Outcome::Refused(_))));
        assert!(!screen.choosing);
        assert!(screen.message.is_some());
        // H on an empty bed sends its verb, and the rules say why it won't do
        let picked = press(Key::H, &mut garden, &mut screen);
        assert!(matches!(picked, Some(Outcome::Refused(_))));
        assert_eq!(
            screen.message.as_deref(),
            Some("Bed 1 has nothing growing in it")
        );
    }

    #[test]
    fn d_on_the_plan_page_digs_up_the_chosen_beds_plant() {
        // bed 1's third crop, a perennial, chosen with P and 3, the plan accepted and the season
        // played on Space alone, so the perennial stands in bed 1 on the next plan page
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        for key in [Key::Digit(1), Key::P, Key::Digit(3), Key::Enter, Key::Enter] {
            press(key, &mut garden, &mut screen);
        }
        while garden.season == 1 {
            press(Key::Space, &mut garden, &mut screen);
        }
        assert_eq!(screen.page, Page::Plan);
        assert!(!garden.beds[0].is_empty());
        press(Key::Digit(2), &mut garden, &mut screen);
        assert!(matches!(
            press(Key::D, &mut garden, &mut screen),
            Some(Outcome::Refused(_))
        ));
        assert_eq!(
            screen.message.as_deref(),
            Some("Bed 2 has nothing to dig up")
        );
        press(Key::Digit(1), &mut garden, &mut screen);
        let dug = press(Key::D, &mut garden, &mut screen);
        assert!(matches!(dug, Some(Outcome::Day(ref report))
            if matches!(report.events.as_slice(), [Event::DugUp { .. }])));
        assert!(garden.beds[0].is_empty());
        assert!(!garden.plan.beds[0].offers.is_empty());
        assert_eq!(screen.page, Page::Plan);
    }

    #[test]
    fn i_on_the_plan_page_lays_drip_on_the_chosen_bed_and_takes_it_off() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        assert!(garden.beds.iter().all(|bed| !bed.drip()));
        press(Key::Digit(3), &mut garden, &mut screen);
        let laid = press(Key::I, &mut garden, &mut screen);
        assert!(matches!(laid, Some(Outcome::Day(ref report))
            if report.events == [Event::Drip { bed: 2, on: true }]));
        assert!(garden.beds[2].drip());
        assert_eq!(screen.page, Page::Plan);
        // again, it comes off
        let lifted = press(Key::I, &mut garden, &mut screen);
        assert!(matches!(lifted, Some(Outcome::Day(ref report))
            if report.events == [Event::Drip { bed: 2, on: false }]));
        assert!(!garden.beds[2].drip());
        // laid once more, it stays through the accepted plan into the season, where I is refused
        press(Key::I, &mut garden, &mut screen);
        for key in [Key::Enter, Key::Enter, Key::Space, Key::Digit(3)] {
            press(key, &mut garden, &mut screen);
        }
        assert!(matches!(
            press(Key::I, &mut garden, &mut screen),
            Some(Outcome::Refused(_))
        ));
        assert_eq!(
            screen.message.as_deref(),
            Some("Drip goes on or comes off a bed between seasons")
        );
        assert!(garden.beds[2].drip());
    }

    #[test]
    fn n_twice_on_the_plan_page_starts_a_new_garden_and_another_key_cancels() {
        let mut garden = garden();
        let new = garden.clone();
        let mut screen = Screen::new(&garden);
        // bed 3 chosen and its second crop made its first
        for key in [Key::Digit(3), Key::P, Key::Digit(2)] {
            press(key, &mut garden, &mut screen);
        }
        assert_ne!(garden, new);
        assert_eq!(press(Key::N, &mut garden, &mut screen), None);
        assert_eq!(
            screen.message.as_deref(),
            Some("N again starts a new garden over this one")
        );
        // another key cancels, and the next N asks again
        press(Key::Digit(1), &mut garden, &mut screen);
        assert!(!screen.new_garden && screen.message.is_none());
        assert_eq!(press(Key::N, &mut garden, &mut screen), None);
        let started = press(Key::N, &mut garden, &mut screen);
        assert!(matches!(started, Some(Outcome::Day(_))));
        assert_eq!(garden, new);
        assert_eq!(screen, Screen::new(&garden));
        // on the day page N does nothing
        press(Key::Enter, &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        let before = garden.clone();
        for _ in 0..2 {
            assert_eq!(press(Key::N, &mut garden, &mut screen), None);
        }
        assert_eq!(garden, before);
        assert_eq!(screen.message, None);
    }
}
