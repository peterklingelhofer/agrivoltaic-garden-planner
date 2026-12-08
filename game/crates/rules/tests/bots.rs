//! Three bots over twenty seasons each on Amherst (DESIGN.md 5.1). Each is a plain function from
//! the morning to its next verb, and `None` ends the day. The Caretaker, `rules::bots::caretaker`,
//! accepts every plan, waters every `Water` need while the barrel holds the bed's water, and
//! harvests every `Harvest` need. Neglect accepts the plan and never waters or harvests. Random
//! picks any legal verb on a seeded draw.
//!
//! Of the outcome kinds the season knows, three can't occur in the game. `Refused`: the plan offers
//! only crops the ground's rotation takes on the real history, and only an offered crop can be
//! sown. `Soil`: the plan's soil stage reads the same bed soil the sowing's does. `Unlit`: every
//! bed always has its light. `Climate`, `TooDark` and `Unripe` can, through the year's own site,
//! light and heat, and the tests in `day` reach each of them, though a measured Amherst year
//! rarely moves a crop the typical year passed. Run with `--nocapture` for the counts

use std::collections::BTreeMap;

use agv_agro::simulation::unit;
use agv_agro::types::OutcomeKind;
use rules::{
    DAYS_PER_SEASON, DayReport, Event, Garden, Outcome, Verb, apply, bots, legal_verbs, morning,
};

const SEASONS: u32 = 20;

/// The Random bot's own seed, apart from the garden's
const RANDOM_SEED: i32 = 2026;

/// A morning with more verbs than this is a bot that never ends its day
const VERBS_PER_MORNING: u32 = 200;

/// What a bot does next this morning, `None` to end the day
type Bot = fn(&Garden, &DayReport, u32) -> Option<Verb>;

/// The rules' own Caretaker, which reads the morning's needs off the garden
fn caretaker(garden: &Garden, _morning: &DayReport, _step: u32) -> Option<Verb> {
    bots::caretaker(garden)
}

fn neglect(garden: &Garden, _morning: &DayReport, _step: u32) -> Option<Verb> {
    (garden.between_seasons && !garden.accepted).then_some(Verb::AcceptPlan)
}

fn random(garden: &Garden, _morning: &DayReport, step: u32) -> Option<Verb> {
    let verbs = legal_verbs(garden);
    let pick = (unit(RANDOM_SEED, step as i32, 5) * verbs.len() as f64) as usize;
    verbs
        .get(pick.min(verbs.len().saturating_sub(1)))
        .cloned()
        .filter(|verb| *verb != Verb::EndDay)
}

/// What a bot's twenty seasons came to
#[derive(Debug, Clone, Default, PartialEq)]
struct Tally {
    /// The mornings that stopped the skip, one entry a season, the boundary's own not counted
    mornings: Vec<u32>,
    kinds: BTreeMap<String, u32>,
    verbs: BTreeMap<&'static str, u32>,
    /// Mornings on which the bot watered at least one bed
    watering_mornings: u32,
    refused_verbs: u32,
    food: Option<f64>,
    ler_lower: Option<f64>,
    lines: Vec<String>,
    /// The share of each harvest the pests took, as each boundary names it
    pest_shares: Vec<f64>,
    /// The seasons whose first morning puts the pests on the plan page
    pest_lines: u32,
}

impl Tally {
    fn kind(&self, kind: OutcomeKind) -> u32 {
        self.kinds.get(&format!("{kind:?}")).copied().unwrap_or(0)
    }
}

fn verb_name(verb: &Verb) -> &'static str {
    match verb {
        Verb::Plant { .. } => "plant",
        Verb::Water { .. } => "water",
        Verb::Harvest { .. } => "harvest",
        Verb::EndDay => "end day",
        Verb::MoveRow { .. } => "move row",
        Verb::ResizeRow { .. } => "resize row",
        Verb::ChooseOffer { .. } => "choose offer",
        Verb::DigUp { .. } => "dig up",
        Verb::Drip { .. } => "drip",
        Verb::BuildBed => "build bed",
        Verb::AcceptPlan => "accept plan",
    }
}

fn play(bot: Bot, seasons: u32) -> (Garden, Tally) {
    play_and_look(bot, seasons, &mut |_, _| {})
}

/// `play`, showing `look` the garden after every verb the rules applied and every end of day
fn play_and_look(bot: Bot, seasons: u32, look: &mut dyn FnMut(&Garden, &Verb)) -> (Garden, Tally) {
    let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
    let mut tally = Tally::default();
    tally.pest_lines += u32::from(garden.pest_line().is_some());
    let mut today = morning(&garden);
    let mut step = 0;
    let mut mornings = 0;
    while garden.season <= seasons {
        let mut verbs_this_morning = 0;
        let mut watered = false;
        while let Some(verb) = bot(&garden, &today, step) {
            step += 1;
            verbs_this_morning += 1;
            assert!(
                verbs_this_morning < VERBS_PER_MORNING,
                "a morning that never ends"
            );
            *tally.verbs.entry(verb_name(&verb)).or_default() += 1;
            watered |= matches!(verb, Verb::Water { .. });
            match apply(&mut garden, verb.clone()) {
                Outcome::Day(report) => {
                    today = report;
                    look(&garden, &verb);
                }
                Outcome::Refused(_) => tally.refused_verbs += 1,
                Outcome::Season(_) => unreachable!("only the end of a day closes a season"),
            }
        }
        tally.watering_mornings += u32::from(watered);
        step += 1;
        *tally.verbs.entry("end day").or_default() += 1;
        match apply(&mut garden, Verb::EndDay) {
            Outcome::Day(report) => {
                mornings += 1;
                today = report;
            }
            Outcome::Season(boundary) => {
                tally.mornings.push(mornings);
                mornings = 0;
                for outcome in &boundary.report.outcomes {
                    *tally
                        .kinds
                        .entry(format!("{:?}", outcome.kind))
                        .or_default() += 1;
                }
                tally.food = boundary.standing.food;
                tally.ler_lower = boundary.standing.ler.as_ref().map(|ler| ler.interval.lower);
                // the boundary names each harvest whose explanation says what the pests took
                let said = boundary
                    .report
                    .outcomes
                    .iter()
                    .filter(|outcome| outcome.explanation.contains("Pests took"))
                    .count();
                assert_eq!(boundary.pests.len(), said);
                tally
                    .pest_shares
                    .extend(boundary.pests.iter().map(|loss| loss.share));
                if garden.season <= seasons {
                    tally.pest_lines += u32::from(garden.pest_line().is_some());
                }
                tally.lines.push(format!(
                    "season {:>2} ({}): {}, advice {}",
                    boundary.report.season,
                    boundary.report.year.label,
                    boundary.line,
                    boundary.advice.id
                ));
                today = morning(&garden);
            }
            Outcome::Refused(reason) => panic!("the end of a day was refused: {reason}"),
        }
        look(&garden, &Verb::EndDay);
    }
    (garden, tally)
}

/// What a bot needs from the garden: a copy to replay from and a comparison to check the replay
fn plain_value<T: Clone + PartialEq>() {}

fn print(name: &str, tally: &Tally) {
    let per_season = |total: u32| f64::from(total) / f64::from(SEASONS);
    let shares = &tally.pest_shares;
    let (least, most) = shares
        .iter()
        .fold((f64::INFINITY, 0.0_f64), |(least, most), &share| {
            (least.min(share), most.max(share))
        });
    println!(
        "{name}: pests took {} harvests' shares, a mean of {:.3}, from {least:.3} to {most:.3}; \
         the plan page named pests on {} first mornings",
        shares.len(),
        shares.iter().sum::<f64>() / shares.len().max(1) as f64,
        tally.pest_lines,
    );
    println!(
        "{name}: harvested {}, frosted {}, too dark {}, refused {}, unripe {}, climate {}; \
         watered {} bed-mornings on {} mornings; decisions a season {:?} (mean {:.1}); \
         verbs {:?}; refused verbs {}; food {:?}; land equivalent ratio from {:?}",
        tally.kind(OutcomeKind::Harvested),
        tally.kind(OutcomeKind::Frosted),
        tally.kind(OutcomeKind::TooDark),
        tally.kind(OutcomeKind::Refused),
        tally.kind(OutcomeKind::Unripe),
        tally.kind(OutcomeKind::Climate),
        tally.verbs.get("water").copied().unwrap_or(0),
        tally.watering_mornings,
        tally.mornings,
        per_season(tally.mornings.iter().sum()),
        tally.verbs,
        tally.refused_verbs,
        tally.food,
        tally.ler_lower,
    );
    for line in &tally.lines {
        println!("  {line}");
    }
}

#[test]
fn three_bots_play_twenty_seasons_and_replay_them_exactly() {
    plain_value::<Garden>();
    let (caretaker_garden, caretaker_tally) = play(caretaker, SEASONS);
    let (neglect_garden, neglect_tally) = play(neglect, SEASONS);
    let (random_garden, random_tally) = play(random, SEASONS);
    print("Caretaker", &caretaker_tally);
    print("Neglect", &neglect_tally);
    print("Random", &random_tally);

    // the field guide over the twenty seasons
    for (name, garden) in [
        ("Caretaker", &caretaker_garden),
        ("Neglect", &neglect_garden),
        ("Random", &random_garden),
    ] {
        let cards = garden.unlocked_cards();
        println!("{name}: {} cards, {}", cards.len(), cards.join(", "));
    }
    assert!(caretaker_garden.unlocked_cards().len() >= 3);

    // sixty seasons ran to their end
    for garden in [&caretaker_garden, &neglect_garden, &random_garden] {
        assert_eq!(garden.reports.len(), SEASONS as usize);
        assert_eq!(garden.season, SEASONS + 1);
    }

    // the same seed and the same verbs replay to the same garden, bit for bit
    assert_eq!(
        play(caretaker, SEASONS),
        (caretaker_garden, caretaker_tally.clone())
    );
    assert_eq!(
        play(neglect, SEASONS),
        (neglect_garden, neglect_tally.clone())
    );
    assert_eq!(play(random, SEASONS), (random_garden, random_tally.clone()));

    // tending pays: the Caretaker stands at least as high and harvests more
    let food = |tally: &Tally| tally.food.expect("twenty seasons of food");
    assert!(food(&caretaker_tally) >= food(&neglect_tally));
    assert!(
        caretaker_tally.kind(OutcomeKind::Harvested) > neglect_tally.kind(OutcomeKind::Harvested)
    );

    // a season is a few dozen decisions. Six beds of different crops want water on different
    // mornings, so the drawn plans stop the skip about fifty times a season
    assert!(caretaker_tally.mornings.iter().all(|&count| count < 80));

    // every verb a bot sends is one the rules accept
    for tally in [&caretaker_tally, &neglect_tally, &random_tally] {
        assert_eq!(tally.refused_verbs, 0);
    }
    // the Random bot reaches every verb
    for verb in [
        "plant",
        "water",
        "harvest",
        "end day",
        "move row",
        "resize row",
        "choose offer",
        "dig up",
        "drip",
        "build bed",
        "accept plan",
    ] {
        assert!(
            random_tally.verbs.contains_key(verb),
            "Random never sent {verb}"
        );
    }

    // the outcomes the game reaches, and none it can't
    let seen = |kind: OutcomeKind| {
        [&caretaker_tally, &neglect_tally, &random_tally]
            .iter()
            .map(|tally| tally.kind(kind))
            .sum::<u32>()
    };
    for kind in [OutcomeKind::Harvested, OutcomeKind::Frosted] {
        assert!(seen(kind) > 0, "no bot met {kind:?}");
    }
    for kind in [OutcomeKind::Refused, OutcomeKind::Soil, OutcomeKind::Unlit] {
        assert_eq!(seen(kind), 0, "{kind:?} can't occur in the game");
    }
}

/// The crops of the cards a report announces
fn earned(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::CardEarned { crop_id } => Some(crop_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_caretaker_earns_its_first_seasons_cards_on_the_mornings_after_their_harvests() {
    let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
    let offered: Vec<String> = garden
        .plan
        .beds
        .iter()
        .flat_map(|plan| plan.offers.iter().map(|offer| offer.crop_id.clone()))
        .collect();
    let mut today = morning(&garden);
    // each crop's first harvest day, read off the beds after every verb
    let mut first_harvests: Vec<(String, u32)> = Vec::new();
    // each announced card, the morning that announced it and the shown morning before that one
    let mut announced: Vec<(String, u32, u32)> = Vec::new();
    let note_harvests = |garden: &Garden, first_harvests: &mut Vec<(String, u32)>| {
        for planting in garden.beds.iter().flat_map(|bed| &bed.plantings) {
            let harvested = planting
                .outcome
                .as_ref()
                .is_some_and(|outcome| outcome.kind == OutcomeKind::Harvested);
            let crop = &planting.planting.crop_id;
            if harvested && !first_harvests.iter().any(|(known, _)| known == crop) {
                let day = planting.ended_on.expect("an ended planting has its day");
                first_harvests.push((crop.clone(), day));
            }
        }
    };
    loop {
        while let Some(verb) = caretaker(&garden, &today, 0) {
            match apply(&mut garden, verb) {
                Outcome::Day(report) => {
                    assert!(
                        earned(&report.events).is_empty(),
                        "a card waits for the morning"
                    );
                    today = report;
                }
                other => panic!("the Caretaker's verb gave {other:?}"),
            }
            note_harvests(&garden, &mut first_harvests);
        }
        let before = today.day;
        note_harvests(&garden, &mut first_harvests);
        match apply(&mut garden, Verb::EndDay) {
            Outcome::Day(report) => {
                announced.extend(
                    earned(&report.events)
                        .into_iter()
                        .map(|crop| (crop, report.day, before)),
                );
                note_harvests(&garden, &mut first_harvests);
                today = report;
            }
            Outcome::Season(boundary) => {
                // the next season's first morning
                announced.extend(
                    earned(&boundary.events)
                        .into_iter()
                        .map(|crop| (crop, DAYS_PER_SEASON + 1, before)),
                );
                break;
            }
            Outcome::Refused(reason) => panic!("{reason}"),
        }
    }
    println!("season 1 announced {announced:?}");
    println!("season 1 harvested first {first_harvests:?}");

    // every crop harvested earns its card once, in the order of the first harvests, a day's in
    // bed order, and the card comes with the first morning shown after the harvest
    let crops: Vec<&str> = announced.iter().map(|(crop, ..)| crop.as_str()).collect();
    assert_eq!(crops, garden.unlocked_cards());
    assert_eq!(crops.len(), first_harvests.len());
    for (crop, morning, shown_before) in &announced {
        let (_, harvested) = first_harvests
            .iter()
            .find(|(known, _)| known == crop)
            .expect("an announced crop was harvested");
        assert!(
            *shown_before <= *harvested && *harvested < *morning,
            "{crop}, picked on day {harvested}, was announced on day {morning}, the morning \
             after day {shown_before}"
        );
    }
    // a first season earns three or more, each a crop its plan offered
    assert!(
        crops.len() >= 3,
        "the Caretaker's first season earned {} cards",
        crops.len()
    );
    assert!(crops.iter().all(|crop| offered.iter().any(|id| id == crop)));
}

#[test]
fn a_saved_garden_restores_to_itself_through_the_bots_seasons() {
    let restores = |garden: &Garden| {
        let restored =
            Garden::restore(&garden.save(), garden.place.clone(), garden.library.clone())
                .expect("a garden's own save restores");
        // a garden prints megabytes, so the message names the morning
        assert!(
            restored == *garden,
            "season {}, day {}: the restored garden differs",
            garden.season,
            garden.day
        );
    };
    restores(&Garden::amherst().expect("Amherst and the shipped tables load"));
    for (name, bot) in [
        ("Caretaker", caretaker as Bot),
        ("Neglect", neglect),
        ("Random", random),
    ] {
        // every season's first morning, its first morning on or after July 1, and its first plan
        // edited by a chosen crop, which only Random chooses
        let mut points: BTreeMap<&str, u32> = BTreeMap::new();
        let mut last_looked = (0, "");
        play_and_look(bot, SEASONS, &mut |garden, verb| {
            let point = if matches!(verb, Verb::ChooseOffer { .. }) {
                "edited plan"
            } else if garden.between_seasons && *verb == Verb::EndDay {
                "boundary"
            } else if !garden.between_seasons && garden.day >= 182 {
                "mid-season"
            } else {
                return;
            };
            if last_looked == (garden.season, point) {
                return;
            }
            last_looked = (garden.season, point);
            restores(garden);
            *points.entry(point).or_default() += 1;
        });
        println!("{name}: restored at {points:?}");
        assert_eq!(points.get("boundary"), Some(&SEASONS));
        assert_eq!(points.get("mid-season"), Some(&SEASONS));
    }
}
