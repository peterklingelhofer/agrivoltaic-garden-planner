//! What the screen says (DESIGN.md 4.1), which both shells show: the top line, a row per bed with
//! one status word, the plan on offer and its prompt, the last season's close, the field guide's
//! list and the keys that work right now. Where each line goes is the shell's.
//!
//! Every figure comes from the rules: the date, the weather, the needs, the standing, the advice
//! and the plan's dates. The lines keep the rules' own characters, the degree sign and the curly
//! quotes among them, and a shell whose font lacks one folds it

use agv_agro::clock::day_label;
use agv_agro::simulation::{season_line, standing_of};
use agv_agro::stages::is_perennial;
use agv_agro::types::Crop;

use crate::day::Need;
use crate::garden::Garden;
use crate::plan::Offer;
use crate::screen::{GUIDE_PAGE, Guide, Page, Screen, label};
use crate::verbs::morning;

/// The top line: the chosen bed's crops while P waits for a digit, the field guide's list while
/// it's open, a refusal until the next key, and the morning's line otherwise
pub fn top_line(garden: &Garden, screen: &Screen) -> String {
    if let (true, Some(bed)) = (screen.choosing, screen.bed) {
        let offers = garden
            .plan
            .beds
            .get(bed)
            .map_or(&[][..], |plan| &plan.offers);
        let listed: Vec<String> = offers
            .iter()
            .enumerate()
            .map(|(index, offer)| format!("{} {}", index + 1, offer.label))
            .collect();
        // a digit plants the crop on the day page and makes it the bed's first on the plan page
        let lead = match screen.page {
            Page::Plan => "First crop for",
            Page::Day => "Plant in",
        };
        return format!(
            "{lead} {}: {}. Escape cancels.",
            label(garden, bed),
            listed.join(", ")
        );
    }
    if let Some(guide) = &screen.guide {
        return guide_line(garden, guide);
    }
    if let Some(message) = &screen.message {
        return message.clone();
    }
    day_line(garden, screen)
}

/// The crop's label, or its id where the catalog has no such crop
fn crop_label<'a>(garden: &'a Garden, id: &'a str) -> &'a str {
    garden.library.crop(id).map_or(id, Crop::label)
}

/// The field guide's top line: its cards, nine to a page, each with the digit that opens it
pub fn guide_line(garden: &Garden, guide: &Guide) -> String {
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
    if cards.len() <= GUIDE_PAGE {
        format!("Field guide: {}. Escape closes.", page.join(", "))
    } else {
        format!(
            "Field guide, {} to {} of {}: {}. G turns the page, and Escape closes.",
            guide.first + 1,
            guide.first + page.len(),
            cards.len(),
            page.join(", ")
        )
    }
}

/// The morning's new cards, "Tomato joined your field guide." or "Arugula and bok choy joined your
/// field guide."
pub fn earned_words(garden: &Garden, earned: &[String]) -> String {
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
pub fn day_line(garden: &Garden, screen: &Screen) -> String {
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
        "{}{quiet}: high {} \u{b0}C, low {} \u{b0}C, {rain}.",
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
        line.push_str(if screen.acted {
            " Nothing else needs you this morning."
        } else {
            " Nothing needs you this morning."
        });
    }
    line
}

/// A temperature to the whole degree, with no negative zero
fn whole(celsius: f64) -> String {
    format!("{}", celsius.round() + 0.0)
}

/// The needs as plain words, one sentence for each kind, the beds of a kind together
pub fn needs_words(needs: &[Need]) -> String {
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
            "Frost tonight at {tenths:.1} \u{b0}C in {}.",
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
pub fn bed_rows(garden: &Garden, screen: &Screen) -> Vec<String> {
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
            let mark = if Some(index) == screen.bed { '>' } else { ' ' };
            format!(
                "{mark} {}  {:<width$}  {}",
                bed.label,
                crops[index],
                garden.status_word(index)
            )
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

/// A bed's crop and the rules' word for it, for a tip over the bed under the pointer: "tomato,
/// thirsty", or the word alone where the row names no crop, "empty". The same words as the bed's
/// row, so a player reads one thing in both places
pub fn bed_tip(garden: &Garden, index: usize) -> String {
    let crop = shown_crop(garden, index);
    let word = garden.status_word(index);
    if crop.is_empty() {
        word.to_owned()
    } else {
        format!("{crop}, {word}")
    }
}

/// The plan on offer, a line per bed: each crop the accepted plan sows, with the calendar's sowing
/// day, then in one clause the perennials it sows only where the player chooses one first, as in
/// "Bed 1: sow endive Apr 9, salsify Apr 9; or strawberry Apr 1 if you choose it first", or the
/// rules' line for a bed a perennial stands in. A perennial chosen first holds its bed once it's
/// in, and the plan keeps the bed's other crops for the day the bed comes free, as in "Bed 1: sow
/// strawberry Apr 1, then endive Apr 9 and salsify Apr 9 if the bed comes free". The line on pests
/// follows them where there is one
pub fn plan_lines(garden: &Garden) -> Vec<String> {
    let mut lines: Vec<String> = garden
        .beds
        .iter()
        .enumerate()
        .map(|(index, bed)| {
            if let Some(line) = garden.standing_line(index) {
                return line;
            }
            let Some(plan) = garden
                .plan
                .beds
                .get(index)
                .filter(|plan| !plan.offers.is_empty())
            else {
                return format!("{}: nothing on offer", bed.label);
            };
            let (sown, chosen_only): (Vec<&Offer>, Vec<&Offer>) = plan
                .offers
                .iter()
                .partition(|offer| plan.sows(&garden.library, offer));
            let dated = |offers: &[&Offer], joiner: &str| {
                offers
                    .iter()
                    .map(|offer| format!("{} {}", offer.label, day_label(offer.sow_day)))
                    .collect::<Vec<String>>()
                    .join(joiner)
            };
            // `sow_the_plan` sows only an empty bed, so a perennial chosen first holds it
            let held = plan.chosen
                && plan
                    .offers
                    .first()
                    .and_then(|first| garden.library.crop(&first.crop_id))
                    .is_some_and(is_perennial);
            let (sown, later) = sown.split_at(if held { 1 } else { sown.len() });
            let mut line = format!("{}: sow {}", bed.label, dated(sown, ", "));
            if !later.is_empty() {
                line.push_str(&format!(
                    ", then {} if the bed comes free",
                    dated(later, " and ")
                ));
            }
            if !chosen_only.is_empty() {
                let or = if sown.is_empty() { "" } else { "; or " };
                let which = if chosen_only.len() == 1 { "it" } else { "one" };
                line.push_str(&format!(
                    "{or}{} if you choose {which} first",
                    dated(&chosen_only, " or ")
                ));
            }
            line
        })
        .collect();
    lines.extend(garden.pest_line());
    lines
}

/// The last season's close: its line, the standing over every season so far, and the advice. A
/// screen put up over a restored garden has seen no close, so the garden's last report says them
pub fn season_lines(garden: &Garden, screen: &Screen) -> Option<[String; 3]> {
    let (report, line, verdict) = match &screen.boundary {
        Some(boundary) => (
            &boundary.report,
            boundary.line.clone(),
            boundary.standing.verdict.clone(),
        ),
        None => {
            let report = garden.reports.last()?;
            let verdict = standing_of(&garden.reports).verdict;
            (report, season_line(report), verdict)
        }
    };
    Some([
        format!("Season {} ({}): {line}.", report.season, report.year.label),
        verdict,
        report.advice.text.clone(),
    ])
}

/// The plan page's prompt, before and after the plan is accepted
pub fn prompt(garden: &Garden) -> String {
    if garden.accepted {
        "Enter again starts the season. Then 1 to 6 chooses a bed, W waters it, H harvests it, P \
         plants it, and Space ends the day. N twice starts a new garden."
            .to_owned()
    } else {
        "Enter accepts the plan. 1 to 6 chooses a bed, and P chooses its first crop. The left and \
         right arrows move the row by one meter. N twice starts a new garden."
            .to_owned()
    }
}

/// The keys that do something on the screen as it stands, for a line a shell keeps under
/// everything: P's list's, the field guide's, a day's or the plan page's, before and after the
/// plan is accepted. Before, a chosen bed with a plant standing in it has D where P would be,
/// since the plan offers that bed nothing
pub fn keys_line(garden: &Garden, screen: &Screen) -> String {
    let line = if screen.choosing {
        match screen.page {
            Page::Plan => {
                "A crop's number makes it the bed's first crop, and Escape puts the list away."
            }
            Page::Day => "A crop's number plants it, and Escape puts the list away.",
        }
    } else if screen.guide.is_some() {
        if garden.unlocked_cards().len() > GUIDE_PAGE {
            "A card's number opens it, G turns the page, and Escape closes the field guide."
        } else {
            "A card's number opens it, and Escape closes the field guide."
        }
    } else if screen.page == Page::Day {
        "1 to 6 chooses a bed, W waters it, H harvests it, P plants it, Space ends the day, and G \
         opens the field guide."
    } else if garden.accepted {
        "Enter starts the season, the left and right arrows move the row, G opens the field guide, \
         and N twice starts a new garden."
    } else if screen
        .bed
        .and_then(|bed| garden.beds.get(bed))
        .is_some_and(|bed| !bed.is_empty())
    {
        "1 to 6 chooses a bed, D digs up its plant, the left and right arrows move the row, Enter \
         accepts the plan, G opens the field guide, and N twice starts a new garden."
    } else {
        "1 to 6 chooses a bed, P chooses its first crop, the left and right arrows move the row, \
         Enter accepts the plan, G opens the field guide, and N twice starts a new garden."
    };
    line.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Key, press};
    use crate::sprite::growth;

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
            "Bed 5 is ready to pick. Beds 1 and 3 want water. Frost tonight at -1.5 \u{b0}C in \
             Beds 2 and 6. Bed 4 can be planted."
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
        assert!(line.contains(" \u{b0}C, low "), "{line}");
        assert!(line.ends_with('.'));
        // a line per bed, then the line on pests where the plan's first crops give them one
        let plan = plan_lines(&garden);
        assert_eq!(
            plan[6..],
            garden.pest_line().into_iter().collect::<Vec<String>>()
        );
        assert!(
            plan[..6]
                .iter()
                .all(|line| line.starts_with("Bed ") && line.contains(": sow "))
        );
        assert!(season_lines(&garden, &screen).is_none());
        assert!(prompt(&garden).starts_with("Enter accepts the plan"));
        assert!(prompt(&garden).ends_with("N twice starts a new garden."));
        // P's list says what a digit does on each page
        let mut listing = screen.clone();
        listing.bed = Some(0);
        listing.choosing = true;
        assert!(top_line(&garden, &listing).starts_with("First crop for Bed 1: 1 "));
        listing.page = Page::Day;
        assert!(top_line(&garden, &listing).starts_with("Plant in Bed 1: 1 "));
        // the quiet days passed over come after the date, and a refusal is shown as given
        let mut quiet = screen.clone();
        quiet.page = Page::Day;
        quiet.quiet_days = 1;
        assert!(top_line(&garden, &quiet).starts_with("Jan 1, after a quiet day: high "));
        quiet.quiet_days = 4;
        assert!(top_line(&garden, &quiet).starts_with("Jan 1, after 4 quiet days: high "));
        assert!(top_line(&garden, &quiet).ends_with(" Nothing needs you this morning."));
        // once a bed has been seen to this morning, nothing else
        quiet.acted = true;
        assert!(top_line(&garden, &quiet).ends_with(" Nothing else needs you this morning."));
        quiet.acted = false;
        quiet.message = Some("Bed 1 has nothing growing in it".to_owned());
        assert_eq!(top_line(&garden, &quiet), "Bed 1 has nothing growing in it");
    }

    #[test]
    fn the_bed_rows_mark_the_chosen_bed_and_hold_one_width() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        press(Key::Digit(3), &mut garden, &mut screen);
        let rows = bed_rows(&garden, &screen);
        assert_eq!(rows.len(), 6);
        assert!(rows[2].starts_with("> Bed 3"));
        assert!(rows[0].starts_with("  Bed 1"));
        assert!(rows.iter().all(|row| row.ends_with("empty")));
        assert!(rows.iter().all(|row| row.len() == rows[0].len()));
    }

    #[test]
    fn a_beds_tip_names_its_crop_and_its_word_as_its_row_does() {
        let mut garden = garden();
        assert!((0..6).all(|bed| bed_tip(&garden, bed) == "empty"));
        crate::apply(&mut garden, crate::Verb::AcceptPlan);
        while garden.beds.iter().all(|bed| bed.is_empty()) {
            crate::apply(&mut garden, crate::Verb::EndDay);
        }
        let index = garden
            .beds
            .iter()
            .position(|bed| !bed.is_empty())
            .expect("a bed was sown");
        let tip = bed_tip(&garden, index);
        let word = garden.status_word(index);
        let crop = tip
            .strip_suffix(&format!(", {word}"))
            .unwrap_or_else(|| panic!("{tip} ends with its word"));
        assert!(!crop.is_empty(), "{tip}");
        let row = &bed_rows(&garden, &Screen::new(&garden))[index];
        assert!(row.contains(crop) && row.ends_with(word), "{row}");
    }

    #[test]
    fn a_perennial_standing_on_reads_the_rules_line_and_draws_full_grown() {
        let mut garden = garden();
        // the plan's first sowing, read as a strawberry: sprouting until its window opens, then
        // full-grown, and full-grown all through a season it stands on into
        crate::apply(&mut garden, crate::Verb::AcceptPlan);
        while garden.beds.iter().all(|bed| bed.is_empty()) {
            crate::apply(&mut garden, crate::Verb::EndDay);
        }
        let index = garden
            .beds
            .iter()
            .position(|bed| !bed.is_empty())
            .expect("a bed was sown");
        let mut planting = garden.beds[index].plantings[0].clone();
        planting.planting.crop_id = "strawberry".to_owned();
        planting.planting.harvest_start_day = f64::from(garden.day + 1);
        assert_eq!(growth(&garden, &planting), 0.0);
        planting.planting.harvest_start_day = f64::from(garden.day);
        assert_eq!(growth(&garden, &planting), 1.0);
        planting.planting.harvest_start_day = f64::from(garden.day + 1);
        planting.seasons_stood = 1;
        assert_eq!(growth(&garden, &planting), 1.0);
        garden.beds[index].plantings = vec![planting];
        assert_eq!(
            plan_lines(&garden)[index],
            format!("Bed {}: strawberry stands, its second season", index + 1)
        );
    }

    #[test]
    fn the_plan_line_names_a_perennial_the_plan_sows_only_where_its_chosen_first() {
        let mut garden = garden();
        assert_eq!(
            plan_lines(&garden)[0],
            "Bed 1: sow endive Apr 9, salsify Apr 9; or strawberry Apr 1 if you choose it first"
        );
        // offered only perennials nobody chose, a bed sows nothing unless one is chosen
        let mut perennials = garden.clone();
        let fourth = garden.plan.beds[3].offers[2].clone();
        let strawberry = garden.plan.beds[0].offers[2].clone();
        perennials.plan.beds[0].offers = vec![strawberry, fourth.clone()];
        assert_eq!(
            plan_lines(&perennials)[0],
            format!(
                "Bed 1: sow strawberry Apr 1 or {} {} if you choose one first",
                fourth.label,
                day_label(fourth.sow_day)
            )
        );
        // chosen first, it's sown first and holds the bed, so the annuals go in only if the bed
        // comes free, and the clause on choosing is gone
        let mut screen = Screen::new(&garden);
        press(Key::Digit(1), &mut garden, &mut screen);
        press(Key::P, &mut garden, &mut screen);
        press(Key::Digit(3), &mut garden, &mut screen);
        assert_eq!(
            plan_lines(&garden)[0],
            "Bed 1: sow strawberry Apr 1, then endive Apr 9 and salsify Apr 9 if the bed comes free"
        );
        // an annual chosen first, salsify, goes in first and endive follows it, as before
        press(Key::P, &mut garden, &mut screen);
        press(Key::Digit(3), &mut garden, &mut screen);
        assert_eq!(
            plan_lines(&garden)[0],
            "Bed 1: sow salsify Apr 9, endive Apr 9; or strawberry Apr 1 if you choose it first"
        );
    }

    /// A garden whose history holds a harvest of each crop, so its field guide lists them
    fn with_cards(crops: &[&str]) -> Garden {
        let mut garden = garden();
        for crop in crops {
            garden.history.push(crate::SeasonRecord {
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
        press(Key::G, &mut garden.clone(), &mut screen);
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
        let second = Guide {
            first: GUIDE_PAGE,
            card: None,
        };
        assert!(guide_line(&twelve, &second).starts_with("Field guide, 10 to 12 of 12: 1 "));
        // the morning a card is earned, its line says so and the bed rows stay as they were
        screen.guide = None;
        screen.page = Page::Day;
        let rows = bed_rows(&garden, &screen);
        screen.earned = vec!["tomato".to_owned()];
        let line = top_line(&garden, &screen);
        assert!(line.contains(" \u{b0}C, ") && line.contains(". Tomato joined your field guide."));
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
    fn the_keys_line_names_d_while_a_bed_with_a_plant_standing_in_it_is_chosen() {
        let mut garden = crate::plan::a_perennial_standing();
        let mut screen = Screen::new(&garden);
        let dig = "1 to 6 chooses a bed, D digs up its plant, the left and right arrows move the \
                   row, Enter accepts the plan, G opens the field guide, and N twice starts a new \
                   garden.";
        // bed 1 chosen, where the perennial stands
        press(Key::Digit(1), &mut garden, &mut screen);
        assert_eq!(keys_line(&garden, &screen), dig);
        press(Key::Digit(2), &mut garden, &mut screen);
        let line = keys_line(&garden, &screen);
        assert!(line.contains(" P chooses its first crop, ") && !line.contains(" D "));
        // once the plan is accepted, D would be refused, and the line leaves it out
        press(Key::Digit(1), &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        assert!(!keys_line(&garden, &screen).contains(" D "));
    }

    #[test]
    fn a_restored_gardens_plan_page_keeps_the_last_seasons_three_lines() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        for key in [Key::Enter, Key::Enter] {
            press(key, &mut garden, &mut screen);
        }
        while garden.season == 1 {
            press(Key::Space, &mut garden, &mut screen);
        }
        let lines = season_lines(&garden, &screen);
        assert!(
            lines
                .as_ref()
                .is_some_and(|lines| lines[0].starts_with("Season 1 ("))
        );
        // the screen isn't saved, so the restored garden's new screen has seen no close
        let restored =
            Garden::restore(&garden.save(), garden.place.clone(), garden.library.clone())
                .expect("a garden's own save restores");
        let fresh = Screen::new(&restored);
        assert!(fresh.boundary.is_none());
        assert_eq!(season_lines(&restored, &fresh), lines);
    }

    #[test]
    fn the_keys_line_names_the_keys_that_work_on_the_screen_as_it_stands() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        assert!(keys_line(&garden, &screen).starts_with("1 to 6 chooses a bed, P chooses its"));
        press(Key::Digit(1), &mut garden, &mut screen);
        press(Key::P, &mut garden, &mut screen);
        assert!(keys_line(&garden, &screen).starts_with("A crop's number makes it the bed's"));
        press(Key::Escape, &mut garden, &mut screen);
        press(Key::G, &mut garden, &mut screen);
        assert_eq!(
            keys_line(&garden, &screen),
            "A card's number opens it, and Escape closes the field guide."
        );
        let crops: Vec<&str> = garden.library.crops[..12]
            .iter()
            .map(|crop| crop.id.as_str())
            .collect();
        assert!(keys_line(&with_cards(&crops), &screen).contains(", G turns the page, "));
        press(Key::Escape, &mut garden, &mut screen);
        press(Key::Enter, &mut garden, &mut screen);
        assert!(keys_line(&garden, &screen).starts_with("Enter starts the season, "));
        press(Key::Enter, &mut garden, &mut screen);
        assert!(keys_line(&garden, &screen).contains(" Space ends the day, "));
        press(Key::P, &mut garden, &mut screen);
        assert!(keys_line(&garden, &screen).starts_with("A crop's number plants it, "));
    }
}
