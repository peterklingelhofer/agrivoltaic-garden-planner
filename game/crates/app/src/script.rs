//! Scripted play through the keys, which the headless test, the CI run and the screenshot check
//! share. The Caretaker is the rules' own, `rules::bots::caretaker`, the bot their bots test plays:
//! it accepts every plan, waters every bed that wants water while the barrel holds its water, and
//! picks every ripe planting. Its verbs reach the garden only as the keys a player would press

use rules::bots::caretaker;
use rules::screen::{Guide, Key, ROW_STEP_M, Screen, press};
use rules::{Garden, Outcome, Verb};

/// The keys that send `verb`: a bed's digit before the verb's own key, for a planting or a bed's
/// first crop the offer's digit after P, pressed on the day page or the plan page, and an arrow a
/// module column for the row's length. `None` where no keys send it: a crop the plan doesn't offer
/// the bed, or a move of the row that isn't a whole number of steps
pub fn keys_for(verb: &Verb, garden: &Garden) -> Option<Vec<Key>> {
    let bed_key = |bed: usize| Key::digit(bed + 1);
    Some(match verb {
        Verb::EndDay => vec![Key::Space],
        Verb::AcceptPlan => vec![Key::Enter],
        Verb::Water { bed } => vec![bed_key(*bed)?, Key::W],
        Verb::Harvest { bed } => vec![bed_key(*bed)?, Key::H],
        Verb::DigUp { bed } => vec![bed_key(*bed)?, Key::D],
        Verb::Drip { bed } => vec![bed_key(*bed)?, Key::I],
        Verb::BuildBed => vec![Key::B],
        Verb::ResizeRow { columns } => {
            let now = garden.row_columns();
            let arrow = if *columns < now { Key::Down } else { Key::Up };
            vec![arrow; columns.abs_diff(now) as usize]
        }
        Verb::Plant { bed, crop_id } | Verb::ChooseOffer { bed, crop_id } => {
            let offer = garden
                .plan
                .beds
                .get(*bed)?
                .offers
                .iter()
                .position(|offer| offer.crop_id == *crop_id)?;
            vec![bed_key(*bed)?, Key::P, Key::digit(offer + 1)?]
        }
        Verb::MoveRow { x_m } => {
            let steps = (x_m - garden.row.footprint.x) / ROW_STEP_M;
            if steps.fract() != 0.0 {
                return None;
            }
            let arrow = if steps < 0.0 { Key::Left } else { Key::Right };
            vec![arrow; steps.abs() as usize]
        }
    })
}

/// The Caretaker's next verb, or the end of the day, pressed through the keys. The outcome is the
/// verb's
pub fn caretaker_step(garden: &mut Garden, screen: &mut Screen) -> Option<Outcome> {
    let verb = caretaker(garden).unwrap_or(Verb::EndDay);
    let keys = keys_for(&verb, garden).expect("the Caretaker's verbs all have keys");
    let mut outcome = None;
    for key in keys {
        outcome = press(key, garden, screen).or(outcome);
    }
    outcome
}

/// July 1, from which the mid-season frame waits for a morning with a need
pub const MID_SEASON_DAY: u32 = 182;

/// The scripts `ci/screenshot.ron` runs by name, in the order it runs them. Each frame it captures
/// is named for the script that reached it
pub const CI_SCRIPTS: [&str; 4] = ["mid-season", "card", "watercolor", "first-boundary"];

/// The card the "card" frame opens when the garden has earned none by then
pub const FALLBACK_CARD: &str = "tomato";

/// The card the "watercolor" frame opens: strawberry carries a ledger quote, a watercolor and its
/// credit, and no Amherst plan offers it, so the script opens it where no player could yet
pub const WATERCOLOR_CARD: &str = "strawberry";

/// The frame the CI run captures before any script
pub const FIRST_FRAME: &str = "first-morning";

/// Runs a CI script: the Caretaker plays through the keys up to the frame the script names, the
/// first morning on or after July 1 that needs the player, its need still unanswered, or the
/// season's close. "card" opens the field guide with G and its first card with 1, and
/// "watercolor" opens the strawberry card in place of that one. "first-boundary" closes the guide
/// with Escape before it plays
pub fn run(name: &str, garden: &mut Garden, screen: &mut Screen) {
    match name {
        "card" => {
            press(Key::G, garden, screen);
            if garden.unlocked_cards().is_empty() {
                screen.guide.get_or_insert_with(Guide::default).card =
                    Some(FALLBACK_CARD.to_owned());
            } else {
                press(Key::Digit(1), garden, screen);
            }
        }
        "watercolor" => {
            screen.guide.get_or_insert_with(Guide::default).card = Some(WATERCOLOR_CARD.to_owned());
        }
        "mid-season" => {
            while garden.between_seasons || garden.day < MID_SEASON_DAY || garden.needs.is_empty() {
                let outcome = caretaker_step(garden, screen);
                assert!(
                    !matches!(outcome, Some(Outcome::Season(_))),
                    "the season closed with no need after July 1"
                );
            }
        }
        "first-boundary" => {
            press(Key::Escape, garden, screen);
            while !matches!(caretaker_step(garden, screen), Some(Outcome::Season(_))) {}
        }
        other => panic!("no CI script is named {other}"),
    }
}

/// The frames the CI run captures, replayed from a new garden: the first morning, then each
/// script's frame
pub fn ci_frames() -> Vec<(&'static str, Garden, Screen)> {
    let mut garden = Garden::amherst().expect("Amherst's files and the planner's tables load");
    let mut screen = Screen::new(&garden);
    let mut frames = vec![(FIRST_FRAME, garden.clone(), screen.clone())];
    for name in CI_SCRIPTS {
        run(name, &mut garden, &mut screen);
        frames.push((name, garden.clone(), screen.clone()));
    }
    frames
}
