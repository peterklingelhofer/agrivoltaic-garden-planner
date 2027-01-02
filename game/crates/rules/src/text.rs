//! What the screen says (DESIGN.md 4.1), which both shells show: the top line, a row per bed with
//! one status word, the plan on offer and its prompt, the last season's close, the field guide's
//! list and the keys that work right now. Where each line goes is the shell's.
//!
//! Every figure comes from the rules: the date, the weather today and tomorrow, the needs, the
//! barrel's level, the standing, the advice and the plan's dates. Two are the game's own design
//! figures, unsourced: a harvest's stars (`stars`) and the season's minutes (`labor`). A harvest's
//! weight rests on the crop's published full-sun yield (`day::kilograms`), and the season's close
//! says it and the row's electricity in days by the WHO's and EIA's figures (`worth`). The lines
//! keep the rules' own characters, the degree sign and the curly quotes among them, and a shell
//! whose font lacks one folds it

use agv_agro::clock::{day_label, math_round};
use agv_agro::simulation::{nearest_five_percent, percent, season_line, standing_of};
use agv_agro::stages::is_perennial;
use agv_agro::types::{Crop, OutcomeKind};

use crate::day::Need;
use crate::garden::{DAYS_PER_SEASON, GameBed, Garden};
use crate::plan::Offer;
use crate::screen::{GUIDE_PAGE, Guide, Page, Screen, label};
use crate::verbs::morning;
use crate::weather::DayWeather;
use crate::worth::{Basis, Worth, basis};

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
/// facts, the cards the morning brings, the needs, the barrel's level where it's low and tomorrow's
/// weather. The day page says when nothing needs the player, and the plan page leaves that to its
/// prompts. The level reads to the liter below, as the water verb's refusal reads it. Tomorrow's
/// weather is the next day of the season's year, which the game plays as recorded, so it's always
/// right, and the line says it comes from the record. The season's last day has no tomorrow
pub fn day_line(garden: &Garden, screen: &Screen) -> String {
    let report = morning(garden);
    let quiet = match screen.quiet_days {
        0 => String::new(),
        1 => ", after a quiet day".to_owned(),
        days => format!(", after {days} quiet days"),
    };
    let mut line = format!(
        "{}{quiet}: {}.",
        report.date,
        weather_words(&report.weather)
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
    if garden.barrel.low() {
        line.push_str(&format!(
            " The barrel is down to {}.",
            liters_words(garden.barrel.liters.floor())
        ));
    }
    if report.day < DAYS_PER_SEASON {
        let tomorrow = garden.weather.day(report.day + 1);
        let (temperatures, rain) = weather_parts(&tomorrow);
        line.push_str(&if tomorrow.rain_measured {
            format!(" Tomorrow, by the year's record: {temperatures}, {rain}.")
        } else {
            // the year's record holds the temperatures alone, so the rain names its own source
            format!(
                " Tomorrow, by the year's record: {temperatures}. By the monthly normal, {rain}."
            )
        });
    }
    line
}

/// A day's three weather facts, "high 24 °C, low 12 °C, 3.2 mm of rain", with the monthly normal
/// named where it stands in for rain the year doesn't carry
fn weather_words(weather: &DayWeather) -> String {
    let (temperatures, rain) = weather_parts(weather);
    if weather.rain_measured {
        format!("{temperatures}, {rain}")
    } else {
        format!("{temperatures}, {rain} by the monthly normal")
    }
}

/// A day's high and low, "high 24 °C, low 12 °C", and its rain, "3.2 mm of rain"
fn weather_parts(weather: &DayWeather) -> (String, String) {
    // rain that rounds to 0.0 mm at one decimal reads as none
    let rain = if weather.rain_mm < 0.05 {
        "no rain".to_owned()
    } else {
        format!("{:.1} mm of rain", weather.rain_mm)
    };
    let temperatures = format!(
        "high {} \u{b0}C, low {} \u{b0}C",
        whole(weather.high_c),
        whole(weather.low_c),
    );
    (temperatures, rain)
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
        sentences.push(format!("{} ready to harvest.", subject(&ripe, "is", "are")));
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

/// A harvest's stars, none to three, by the share of full yield it brought in: three at 90% and
/// above, two at 70%, one at 50% and none below, as Stardew grades a harvest silver, gold or
/// iridium. The cut points are design figures with no source. The share is graded as the whole
/// percent `percent` prints beside the stars, so the two always agree, and the percent stays
/// beside the stars wherever they show, since the record forbids a figure sharper than its
/// evidence
pub fn stars(realized: f64) -> u8 {
    let whole = math_round(realized * 100.0);
    if whole >= 90.0 {
        3
    } else if whole >= 70.0 {
        2
    } else if whole >= 50.0 {
        1
    } else {
        0
    }
}

/// "three stars", "two stars", "one star" or "no stars"
fn stars_word(stars: u8) -> &'static str {
    match stars {
        0 => "no stars",
        1 => "one star",
        2 => "two stars",
        _ => "three stars",
    }
}

/// A harvest's stars as a word, its share beside them, and its weight where it has one, as
/// `weight_words` says it for its crop's basis: "two stars, 84% of full yield, 4.2 kg"
pub fn harvest_words(realized: f64, kg: Option<f64>, basis: Basis) -> String {
    format!(
        "{}, {}",
        stars_word(stars(realized)),
        yield_words(realized, kg, basis)
    )
}

/// `harvest_words` after its stars, the share and the weight, which the browser prints beside the
/// stars it draws as glyphs: "84% of full yield, 0.9 kg dry"
pub fn yield_words(realized: f64, kg: Option<f64>, basis: Basis) -> String {
    let mut words = format!("{} of full yield", percent(realized));
    if let Some(kg) = kg {
        words.push_str(", ");
        words.push_str(&weight_words(kg, basis));
    }
    words
}

/// A harvest's weight as `kg_words` says it, with the basis of its crop's figure on record where
/// that isn't a fresh weight (`worth::basis`): "4.2 kg", "0.9 kg dry" for a dried herb, and "0.2 kg
/// of seed" for caraway
pub fn weight_words(kg: f64, basis: Basis) -> String {
    match basis {
        Basis::Fresh => kg_words(kg),
        Basis::DryLeaf => format!("{} dry", kg_words(kg)),
        Basis::Seed => format!("{} of seed", kg_words(kg)),
    }
}

/// A weight as the rules say it: to a tenth of a kilogram under 10 kg, "4.2 kg", and in whole
/// kilograms from 10 kg on, "38 kg"
pub fn kg_words(kg: f64) -> String {
    let tenths = math_round(kg * 10.0) / 10.0;
    if tenths < 10.0 {
        format!("{tenths:.1} kg")
    } else {
        format!("{} kg", grouped(kg))
    }
}

/// A figure to the whole, with commas between the thousands, as the season line writes "8,100
/// kWh"
pub fn grouped(value: f64) -> String {
    let digits = format!("{}", math_round(value).abs());
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Liters to the whole, with commas between the thousands, "1,000 L"
pub fn liters_words(liters: f64) -> String {
    format!("{} L", grouped(liters))
}

/// A count of days to the whole, "95 days", or "1 day"
fn days_words(days: f64) -> String {
    match grouped(days).as_str() {
        "1" => "1 day".to_owned(),
        count => format!("{count} days"),
    }
}

/// The rules' word for a bed, and after it the harvest a done bed brought in, as in "done: two
/// stars, 84% of full yield, 4.2 kg". A bed's row and its tip both end with it
fn bed_word(garden: &Garden, index: usize) -> String {
    let word = garden.status_word(index);
    let picked = garden
        .beds
        .get(index)
        .filter(|bed| bed.is_empty())
        .and_then(|bed| bed.plantings.last())
        .and_then(|planting| {
            let outcome = planting.outcome.as_ref()?;
            let weighed = garden
                .library
                .crop(&planting.planting.crop_id)
                .map_or(Basis::Fresh, basis);
            Some((outcome, planting.kg, weighed))
        })
        .filter(|(outcome, _, _)| outcome.kind == OutcomeKind::Harvested);
    match picked {
        Some((outcome, kg, weighed)) => {
            format!("{word}: {}", harvest_words(outcome.realized, kg, weighed))
        }
        None => word.to_owned(),
    }
}

/// A row per bed: the chosen one marked, its name, "on drip" after it where drip is laid, its crop,
/// and the rules' one word for it, with a done bed's harvest after it
pub fn bed_rows(garden: &Garden, screen: &Screen) -> Vec<String> {
    let names: Vec<String> = garden.beds.iter().map(GameBed::name).collect();
    let name_width = names
        .iter()
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0);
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
        .map(|(index, _)| {
            let mark = if Some(index) == screen.bed { '>' } else { ' ' };
            format!(
                "{mark} {:<name_width$}  {:<width$}  {}",
                names[index],
                crops[index],
                bed_word(garden, index)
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
/// thirsty", "tomato, done: two stars, 84% of full yield, 4.2 kg" once it's picked, or the word
/// alone where the row names no crop, "empty". The same words as the bed's row, so a player reads
/// one thing in both places
pub fn bed_tip(garden: &Garden, index: usize) -> String {
    let crop = shown_crop(garden, index);
    let word = bed_word(garden, index);
    if crop.is_empty() {
        word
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
                return format!("{}: nothing on offer", bed.name());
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
            let mut line = format!("{}: sow {}", bed.name(), dated(sown, ", "));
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
/// screen put up over a restored garden has seen no close, so the garden's last report says them.
/// The line's share of full yield leads with its stars, and what the season's harvest and its row
/// were worth and the minutes it took follow the line (`worth_words`), where the garden kept them
pub fn season_lines(garden: &Garden, screen: &Screen) -> Option<[String; 3]> {
    let (report, line, verdict, worth) = match &screen.boundary {
        Some(boundary) => (
            &boundary.report,
            boundary.line.clone(),
            boundary.standing.verdict.clone(),
            boundary.worth,
        ),
        None => {
            let report = garden.reports.last()?;
            let verdict = standing_of(&garden.reports).verdict;
            (
                report,
                season_line(report),
                verdict,
                Worth::closed(garden, report),
            )
        }
    };
    // graded on the share as the line says it, to the nearest five, so the two agree
    let graded = report.harvest_index.map_or(String::new(), |index| {
        format!(
            "{}, ",
            stars_word(stars(nearest_five_percent(index) / 100.0))
        )
    });
    let mut close = format!(
        "Season {} ({}): {graded}{line}.",
        report.season, report.year.label
    );
    let worth = worth_words(&worth);
    if !worth.is_empty() {
        close.push(' ');
        close.push_str(&worth);
    }
    Some([close, verdict, report.advice.text.clone()])
}

/// What a season's close says its harvest and its row were worth, a sentence for each figure it
/// has, in this order: "Your beds gave 38 kg this season, 95 days of one person's vegetables and
/// fruit at the WHO's 400 g a day, and 3 kg of grain, seed and dried herb. The row's electricity
/// would run an average US home for 71 days (EIA). You spent 6.5 hours in the garden, 5.8 kg an
/// hour." The grain, pulses, seed and dried herb are their own weight, with no days
/// (`worth::weighed_apart`), and the row's kWh is the line's own, so its sentence says the days
/// alone. Where a harvest had no weight, the kilograms are those of the crops with a published
/// yield, as the first sentence says, and the rate is a floor, "at least 1.4 kg an hour", since the
/// unweighed crops' minutes count and their kilograms don't. With no kilograms, the minutes read as
/// `labor_words` says them
pub fn worth_words(worth: &Worth) -> String {
    let gave = if worth.every_harvest_weighed {
        "Your beds"
    } else {
        "The crops with a published yield"
    };
    let grain = worth
        .grain_kg
        .map(|kg| format!("{} of grain, seed and dried herb", kg_words(kg)));
    let harvest = match (worth.produce_kg.zip(worth.person_days), grain) {
        (Some((kg, days)), grain) => Some(format!(
            "{gave} gave {} this season, {} of one person's vegetables and fruit at the WHO's 400 g a day{}.",
            kg_words(kg),
            days_words(days),
            grain.map_or_else(String::new, |grain| format!(", and {grain}")),
        )),
        (None, Some(grain)) => Some(format!("{gave} gave {grain} this season.")),
        (None, None) => None,
    };
    let row = worth.home_days.map(|days| {
        format!(
            "The row's electricity would run an average US home for {} (EIA).",
            days_words(days),
        )
    });
    let floor = if worth.every_harvest_weighed {
        ""
    } else {
        "at least "
    };
    let labor = worth.labor_minutes.map(|minutes| match worth.kg_per_hour {
        Some(rate) => format!(
            "You spent {} in the garden, {floor}{} an hour.",
            spent_words(minutes),
            kg_words(rate),
        ),
        None => labor_words(minutes),
    });
    [harvest, row, labor]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(" ")
}

/// The minutes a season took, as its close says them: in minutes under an hour, "You spent 45
/// minutes in the garden this season.", and from an hour on in hours to a tenth, "You spent 4.2
/// hours in the garden this season."
pub fn labor_words(minutes: f64) -> String {
    format!(
        "You spent {} in the garden this season.",
        spent_words(minutes)
    )
}

/// "45 minutes" under an hour, and from an hour on "4.2 hours", to a tenth
fn spent_words(minutes: f64) -> String {
    if math_round(minutes) < 60.0 {
        format!("{} minutes", math_round(minutes))
    } else {
        // six minutes a tenth of an hour, rounded as the planner rounds
        format!("{:.1} hours", math_round(minutes / 6.0) / 10.0)
    }
}

/// The plan page's prompt, before and after the plan is accepted
pub fn prompt(garden: &Garden) -> String {
    let beds = garden.beds.len();
    if garden.accepted {
        format!(
            "Enter again starts the season. Then 1 to {beds} chooses a bed, W waters it, H \
             harvests it, P plants it, and Space ends the day. N twice starts a new garden."
        )
    } else {
        format!(
            "Enter accepts the plan. 1 to {beds} chooses a bed, and P chooses its first crop. B \
             builds a bed. The left and right arrows move the row by one meter, and the up and down \
             arrows add a module column to it or take one off. N twice starts a new garden."
        )
    }
}

/// The keys that do something on the screen as it stands, for a line a shell keeps under
/// everything: P's list's, the field guide's, a day's or the plan page's, before and after the
/// plan is accepted. Before, a chosen bed with a plant standing in it has D where P would be,
/// since the plan offers that bed nothing. I lays drip on the plan page before and after the plan
/// is accepted
pub fn keys_line(garden: &Garden, screen: &Screen) -> String {
    let beds = garden.beds.len();
    // the plan page's keys for the plot itself, before and after the plan is accepted
    let plot = "B builds a bed, the left and right arrows move the row, the up and down arrows \
                lengthen or shorten it";
    if screen.choosing {
        match screen.page {
            Page::Plan => {
                "A crop's number makes it the bed's first crop, and Escape puts the list away."
            }
            Page::Day => "A crop's number plants it, and Escape puts the list away.",
        }
        .to_owned()
    } else if screen.guide.is_some() {
        if garden.unlocked_cards().len() > GUIDE_PAGE {
            "A card's number opens it, G turns the page, and Escape closes the field guide."
        } else {
            "A card's number opens it, and Escape closes the field guide."
        }
        .to_owned()
    } else if screen.page == Page::Day {
        format!(
            "1 to {beds} chooses a bed or puts it down, W waters it, H harvests it, P plants it, \
             Space ends the day, and G opens the field guide."
        )
    } else if garden.accepted {
        format!(
            "Enter starts the season, 1 to {beds} chooses a bed, I lays drip on it or takes it off, \
             {plot}, G opens the field guide, and N twice starts a new garden."
        )
    } else if screen
        .bed
        .and_then(|bed| garden.beds.get(bed))
        .is_some_and(|bed| !bed.is_empty())
    {
        format!(
            "1 to {beds} chooses a bed, D digs up its plant, I lays drip on it or takes it off, \
             {plot}, Enter accepts the plan, G opens the field guide, and N twice starts a new \
             garden."
        )
    } else {
        format!(
            "1 to {beds} chooses a bed, P chooses its first crop, I lays drip on it or takes it off, \
             {plot}, Enter accepts the plan, G opens the field guide, and N twice starts a new \
             garden."
        )
    }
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
            "Bed 5 is ready to harvest. Beds 1 and 3 want water. Frost tonight at -1.5 \u{b0}C in \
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
        assert!(
            top_line(&garden, &quiet)
                .contains(" Nothing needs you this morning. Tomorrow, by the year's record: ")
        );
        // once a bed has been seen to this morning, nothing else
        quiet.acted = true;
        assert!(
            top_line(&garden, &quiet)
                .contains(" Nothing else needs you this morning. Tomorrow, by the year's record: ")
        );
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
        let dig = "1 to 6 chooses a bed, D digs up its plant, I lays drip on it or takes it off, \
                   B builds a bed, the left and right arrows move the row, the up and down arrows \
                   lengthen or shorten it, Enter accepts the plan, G opens the field guide, and N \
                   twice starts a new garden.";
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
        // four hours and twelve minutes of the season's work by hand, which the plan's sowings and
        // the garden's own picks add to as Space plays the season
        garden.labor_minutes = 252.0;
        while garden.season == 1 {
            press(Key::Space, &mut garden, &mut screen);
        }
        let lines = season_lines(&garden, &screen);
        assert!(
            lines
                .as_ref()
                .is_some_and(|lines| lines[0].starts_with("Season 1 ("))
        );
        // the season's share leads with its stars, and its minutes close the line
        let report = garden.reports.last().expect("the season's report");
        let index = report.harvest_index.expect("the plan sowed the beds");
        let graded = stars_word(stars(nearest_five_percent(index) / 100.0));
        let close = lines.as_ref().map_or("", |lines| lines[0].as_str());
        assert!(
            close.starts_with(&format!(
                "Season 1 ({}): {graded}, about ",
                report.year.label
            )),
            "{close}"
        );
        // then what the season and its row were worth, the minutes last
        let worth = Worth::closed(&garden, report);
        let minutes = worth.labor_minutes.unwrap_or_default();
        assert!(minutes > 252.0, "{minutes} minutes");
        assert_eq!(garden.closed_labor_minutes, Some(minutes));
        assert!(
            close.ends_with(&format!(". {}", worth_words(&worth))),
            "{close}"
        );
        assert!(
            close.contains(" The row's electricity would run an average US home for ")
                && close.contains(&format!(
                    " You spent {} in the garden",
                    spent_words(minutes)
                )),
            "{close}"
        );
        assert_eq!(garden.labor_minutes, 0.0);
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

    #[test]
    fn tomorrows_weather_ends_the_morning_line_by_the_years_record() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        screen.page = Page::Day;
        // Jan 2 as the record has it
        garden.weather.temperature.max_c[1] = 24.0;
        garden.weather.temperature.min_c[1] = 12.0;
        garden.weather.rain_mm[1] = 3.2;
        let line = top_line(&garden, &screen);
        assert!(line.starts_with("Jan 1: high "), "{line}");
        assert!(
            line.ends_with(
                " Nothing needs you this morning. Tomorrow, by the year's record: high 24 \u{b0}C, \
                 low 12 \u{b0}C, 3.2 mm of rain."
            ),
            "{line}"
        );
        // rain the year doesn't carry is the monthly normal's, which says so apart from the
        // year's temperatures
        garden.weather.rain_measured = false;
        assert!(top_line(&garden, &screen).ends_with(
            " Tomorrow, by the year's record: high 24 \u{b0}C, low 12 \u{b0}C. By the monthly \
             normal, 3.2 mm of rain."
        ));
        garden.weather.rain_mm[1] = 0.04;
        assert!(
            top_line(&garden, &screen)
                .ends_with(" low 12 \u{b0}C. By the monthly normal, no rain.")
        );
        // and today names the normal after its rain, none included
        garden.weather.rain_mm[0] = 0.04;
        let line = top_line(&garden, &screen);
        assert!(
            line.starts_with("Jan 1: high ") && line.contains(", no rain by the monthly normal. "),
            "{line}"
        );
        garden.weather.rain_measured = true;
        assert!(top_line(&garden, &screen).ends_with(" low 12 \u{b0}C, no rain."));
        // the cards and the needs come first, so the line opens with today
        screen.earned = vec!["tomato".to_owned()];
        let line = top_line(&garden, &screen);
        let cards = line.find(" Tomato joined your field guide.");
        assert!(
            cards.is_some() && cards < line.find(" Tomorrow, "),
            "{line}"
        );
    }

    #[test]
    fn the_morning_line_says_the_barrels_level_under_a_quarter() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        screen.page = Page::Day;
        assert!(!top_line(&garden, &screen).contains("barrel"));
        // to the liter below, after what needs the player and before tomorrow
        garden.barrel.liters = 120.9;
        let line = top_line(&garden, &screen);
        assert!(
            line.contains(
                " Nothing needs you this morning. The barrel is down to 120 L. Tomorrow, by the \
                 year's record: "
            ),
            "{line}"
        );
        // a quarter full isn't low
        garden.barrel.liters = 250.0;
        assert!(!top_line(&garden, &screen).contains("barrel"));
        assert_eq!(liters_words(1_000.0), "1,000 L");
    }

    #[test]
    fn a_bed_on_drip_says_so_in_its_row_and_its_plan_line() {
        let mut garden = garden();
        let screen = Screen::new(&garden);
        let rows = bed_rows(&garden, &screen);
        crate::apply(&mut garden, crate::Verb::Drip { bed: 2 });
        let dripped = bed_rows(&garden, &screen);
        assert!(
            dripped[2].starts_with("  Bed 3 on drip  "),
            "{}",
            dripped[2]
        );
        // the names share one width, so the crops and words still line up
        let padded = format!("{:<13}", "Bed 1");
        assert_eq!(dripped[0], rows[0].replacen("Bed 1", &padded, 1));
        assert!(dripped.iter().all(|row| row.len() == dripped[0].len()));
        // the plan names it as the row does
        let plan = plan_lines(&garden);
        assert!(plan[2].starts_with("Bed 3 on drip: sow "), "{}", plan[2]);
        assert!(plan[0].starts_with("Bed 1: sow "), "{}", plan[0]);
        // taken off, the rows are as they were
        crate::apply(&mut garden, crate::Verb::Drip { bed: 2 });
        assert_eq!(bed_rows(&garden, &screen), rows);
    }

    #[test]
    fn the_seasons_last_morning_names_no_tomorrow() {
        let mut garden = garden();
        let mut screen = Screen::new(&garden);
        screen.page = Page::Day;
        garden.between_seasons = false;
        garden.day = DAYS_PER_SEASON - 1;
        assert!(top_line(&garden, &screen).contains(" Tomorrow, by the year's record: high "));
        garden.day = DAYS_PER_SEASON;
        let line = top_line(&garden, &screen);
        assert!(line.starts_with("Dec 31: high "), "{line}");
        assert!(!line.contains("Tomorrow"), "{line}");
    }

    #[test]
    fn a_harvests_stars_grade_its_share_at_the_cut_points_as_its_percent_prints() {
        for (realized, graded) in [
            (1.0, 3),
            (0.9, 3),
            (0.894, 2),
            (0.7, 2),
            (0.694, 1),
            (0.5, 1),
            (0.494, 0),
            (0.0, 0),
            (f64::NAN, 0),
        ] {
            assert_eq!(stars(realized), graded, "{realized}");
        }
        // the whole percent printed beside the stars decides, so a harvest that prints as 90% has
        // three
        assert_eq!(percent(0.895), "90%");
        assert_eq!(stars(0.895), 3);
        let fresh = Basis::Fresh;
        assert_eq!(
            harvest_words(0.92, None, fresh),
            "three stars, 92% of full yield"
        );
        assert_eq!(
            harvest_words(0.84, None, fresh),
            "two stars, 84% of full yield"
        );
        assert_eq!(
            harvest_words(0.5, None, fresh),
            "one star, 50% of full yield"
        );
        assert_eq!(
            harvest_words(0.3, None, fresh),
            "no stars, 30% of full yield"
        );
        // and its weight after the share, where the harvest has one
        assert_eq!(
            harvest_words(0.84, Some(4.24), fresh),
            "two stars, 84% of full yield, 4.2 kg"
        );
        assert_eq!(
            harvest_words(0.92, Some(38.4), fresh),
            "three stars, 92% of full yield, 38 kg"
        );
        // a stevia harvest weighs dry leaf and a caraway one seed, as their figures on record do
        let library = crate::Library::shipped().expect("the shipped tables load");
        let weighed = |id: &str| basis(library.crop(id).expect("the crop is in the catalog"));
        assert_eq!(
            harvest_words(0.8, Some(0.94), weighed("stevia")),
            "two stars, 80% of full yield, 0.9 kg dry"
        );
        assert_eq!(
            harvest_words(0.8, Some(0.16), weighed("caraway")),
            "two stars, 80% of full yield, 0.2 kg of seed"
        );
        // the browser draws the stars as glyphs and prints the rest of the words after them
        assert_eq!(yield_words(0.84, None, fresh), "84% of full yield");
        assert_eq!(
            yield_words(0.84, Some(4.24), fresh),
            "84% of full yield, 4.2 kg"
        );
        assert_eq!(
            yield_words(0.8, Some(0.94), weighed("stevia")),
            "80% of full yield, 0.9 kg dry"
        );
    }

    #[test]
    fn a_weight_reads_to_a_tenth_under_ten_kilograms_and_whole_above() {
        let weights = [0.0, 0.04, 4.24, 4.25, 9.94, 9.96, 10.0, 38.4, 1_234.5];
        assert_eq!(
            weights.map(kg_words),
            [
                "0.0 kg", "0.0 kg", "4.2 kg", "4.3 kg", "9.9 kg", "10 kg", "10 kg", "38 kg",
                "1,235 kg",
            ]
        );
        assert_eq!(
            [0.4, 1.0, 1.4, 95.0, 1_080.0].map(days_words),
            ["0 days", "1 day", "1 day", "95 days", "1,080 days"]
        );
    }

    #[test]
    fn a_seasons_worth_says_each_figure_it_has_and_leaves_out_the_rest() {
        let harvest = "Your beds gave 38 kg this season, 95 days of one person's vegetables and \
                       fruit at the WHO's 400 g a day.";
        let row = "The row's electricity would run an average US home for 71 days (EIA).";
        let hours = "You spent 6.5 hours in the garden, 5.8 kg an hour.";
        let all = Worth::of(Some(38.0), None, true, Some(2_100.0), Some(390.0));
        assert_eq!(worth_words(&all), format!("{harvest} {row} {hours}"));
        // a harvest with no weight leaves the kilograms to the crops with a published yield
        let some = Worth::of(Some(12.0), None, false, None, None);
        assert_eq!(
            worth_words(&some),
            "The crops with a published yield gave 12 kg this season, 30 days of one person's \
             vegetables and fruit at the WHO's 400 g a day."
        );
        // and an hour's return is a floor, the unweighed crops' minutes counted and their
        // kilograms not
        assert_eq!(
            worth_words(&Worth::of(Some(14.0), None, false, None, Some(618.0))),
            "The crops with a published yield gave 14 kg this season, 35 days of one person's \
             vegetables and fruit at the WHO's 400 g a day. You spent 10.3 hours in the garden, at \
             least 1.4 kg an hour."
        );
        // with no kilograms, the minutes read as they did before harvests had a weight
        let unweighed = Worth::of(None, None, false, Some(2_100.0), Some(390.0));
        assert_eq!(
            worth_words(&unweighed),
            format!("{row} You spent 6.5 hours in the garden this season.")
        );
        assert_eq!(
            worth_words(&Worth::of(Some(38.0), None, true, None, Some(45.0))),
            format!("{harvest} You spent 45 minutes in the garden, 51 kg an hour.")
        );
        // each part alone, and none
        assert_eq!(
            worth_words(&Worth::of(Some(38.0), None, true, None, None)),
            harvest
        );
        assert_eq!(
            worth_words(&Worth::of(None, None, true, Some(2_100.0), None)),
            row
        );
        assert_eq!(
            worth_words(&Worth::of(None, None, true, None, Some(390.0))),
            labor_words(390.0)
        );
        assert_eq!(worth_words(&Worth::of(None, None, true, None, None)), "");
        // a day's worth is one day, of the home's electricity too
        assert!(
            worth_words(&Worth::of(Some(0.4), None, true, None, None))
                .starts_with("Your beds gave 0.4 kg this season, 1 day of one person's ")
        );
        assert_eq!(
            worth_words(&Worth::of(None, None, true, Some(10_791.0 / 365.0), None)),
            "The row's electricity would run an average US home for 1 day (EIA)."
        );
    }

    #[test]
    fn a_seasons_grain_and_pulses_are_their_own_weight_with_no_days() {
        // 41 kg, 3 of them grain and pulses: the days are the other 38 kg's
        assert_eq!(
            worth_words(&Worth::of(Some(41.0), Some(3.0), true, None, Some(390.0))),
            "Your beds gave 38 kg this season, 95 days of one person's vegetables and fruit at \
             the WHO's 400 g a day, and 3.0 kg of grain, seed and dried herb. You spent 6.5 hours \
             in the garden, 6.3 kg an hour."
        );
        // all of it grain and pulses, and some harvest unweighed
        assert_eq!(
            worth_words(&Worth::of(Some(3.0), Some(3.0), false, None, None)),
            "The crops with a published yield gave 3.0 kg of grain, seed and dried herb this \
             season."
        );
    }

    #[test]
    fn a_done_beds_row_and_tip_grade_its_harvest() {
        let mut garden = garden();
        crate::apply(&mut garden, crate::Verb::AcceptPlan);
        while garden.beds.iter().all(|bed| bed.is_empty()) {
            crate::apply(&mut garden, crate::Verb::EndDay);
        }
        let index = garden
            .beds
            .iter()
            .position(|bed| !bed.is_empty())
            .expect("a bed was sown");
        let planting = garden.beds[index].plantings[0].planting.clone();
        let crop = crop_label(&garden, &planting.crop_id).to_owned();
        // picked at 84% of full yield
        let mut outcome = agv_agro::simulation::outcome_of(
            &garden.planner_bed(index, true),
            &planting,
            OutcomeKind::Harvested,
            String::new(),
        );
        outcome.realized = 0.84;
        garden.beds[index].plantings[0].outcome = Some(outcome.clone());
        garden.beds[index].plantings[0].ended_on = Some(garden.day);
        let graded = "done: two stars, 84% of full yield";
        assert_eq!(bed_tip(&garden, index), format!("{crop}, {graded}"));
        let row = &bed_rows(&garden, &Screen::new(&garden))[index];
        assert!(
            row.contains(&crop) && row.ends_with(&format!("  {graded}")),
            "{row}"
        );
        // a harvest with a weight says it after the share
        garden.beds[index].plantings[0].kg = Some(4.2);
        let weighed = format!("{graded}, 4.2 kg");
        assert_eq!(bed_tip(&garden, index), format!("{crop}, {weighed}"));
        let row = &bed_rows(&garden, &Screen::new(&garden))[index];
        assert!(row.ends_with(&format!("  {weighed}")), "{row}");
        // a stevia harvest's weight is dry leaf, as its figure on record is
        garden.beds[index].plantings[0].planting.crop_id = "stevia".to_owned();
        garden.beds[index].plantings[0].kg = Some(0.9);
        let stevia = crop_label(&garden, "stevia").to_owned();
        assert_eq!(
            bed_tip(&garden, index),
            format!("{stevia}, {graded}, 0.9 kg dry")
        );
        garden.beds[index].plantings[0].planting.crop_id = planting.crop_id.clone();
        garden.beds[index].plantings[0].kg = None;
        // a bed done with no harvest, and a frosted one, keep their word alone
        for (kind, word) in [
            (OutcomeKind::Unripe, "done"),
            (OutcomeKind::Frosted, "frosted"),
        ] {
            outcome.kind = kind;
            garden.beds[index].plantings[0].outcome = Some(outcome.clone());
            assert_eq!(bed_tip(&garden, index), format!("{crop}, {word}"));
        }
    }

    #[test]
    fn the_seasons_minutes_read_in_minutes_under_an_hour_and_in_hours_from_one() {
        let spent = [0.0, 45.0, 59.0, 60.0, 252.0, 75.0].map(labor_words);
        assert_eq!(
            spent.map(|line| line.replace(" in the garden this season.", "")),
            [
                "You spent 0 minutes",
                "You spent 45 minutes",
                "You spent 59 minutes",
                "You spent 1.0 hours",
                "You spent 4.2 hours",
                // 75 minutes is 1.25 hours, a tie, which goes up as the planner's figures round
                "You spent 1.3 hours",
            ]
        );
        assert_eq!(
            labor_words(252.0),
            "You spent 4.2 hours in the garden this season."
        );
    }
}
