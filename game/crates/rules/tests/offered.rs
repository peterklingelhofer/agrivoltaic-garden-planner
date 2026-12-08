//! A probe, ignored by default: the crops the plan offers and the Caretaker sows and harvests on
//! Amherst over twenty seasons, written to a file, so the yields record's coverage can be checked
//! against what the game shows a player. Run with
//! `cargo test -p rules --test offered -- --ignored --nocapture`, and set `OFFERED_OUT` to a path
//! for the list

use std::collections::BTreeMap;

use rules::{Garden, Outcome, Verb, apply, bots};

const SEASONS: u32 = 20;

#[test]
#[ignore = "a probe that writes a list, run by hand"]
fn the_crops_amherst_offers_sows_and_harvests_over_twenty_seasons() {
    let mut garden = Garden::amherst().expect("Amherst and the shipped tables load");
    let mut offered: BTreeMap<String, u32> = BTreeMap::new();
    let mut sown: BTreeMap<String, u32> = BTreeMap::new();
    let mut harvested: BTreeMap<String, u32> = BTreeMap::new();
    let mut counted_plan = 0;
    while garden.season <= SEASONS {
        if garden.plan.season != counted_plan {
            counted_plan = garden.plan.season;
            for bed in &garden.plan.beds {
                for offer in &bed.offers {
                    *offered.entry(offer.crop_id.clone()).or_default() += 1;
                }
            }
        }
        while let Some(verb) = bots::caretaker(&garden) {
            if let Outcome::Season(_) = apply(&mut garden, verb) {
                unreachable!("only the end of a day closes a season");
            }
        }
        match apply(&mut garden, Verb::EndDay) {
            Outcome::Day(_) | Outcome::Refused(_) => {}
            Outcome::Season(boundary) => {
                for outcome in &boundary.report.outcomes {
                    let id = outcome.crop_id.clone();
                    *sown.entry(id.clone()).or_default() += 1;
                    if format!("{:?}", outcome.kind) == "Harvested" {
                        *harvested.entry(id).or_default() += 1;
                    }
                }
            }
        }
    }
    let label = |id: &str| {
        garden
            .library
            .crop(id)
            .map_or_else(|| id.to_owned(), |crop| crop.label().to_owned())
    };
    let mut out = String::new();
    out.push_str(
        "# Amherst, the Caretaker, twenty seasons: crop id | label | offered | sown | harvested\n",
    );
    let mut ids: Vec<&String> = offered.keys().chain(sown.keys()).collect();
    ids.sort();
    ids.dedup();
    for id in ids {
        out.push_str(&format!(
            "{id} | {} | {} | {} | {}\n",
            label(id),
            offered.get(id).copied().unwrap_or(0),
            sown.get(id).copied().unwrap_or(0),
            harvested.get(id).copied().unwrap_or(0)
        ));
    }
    println!("{out}");
    if let Ok(path) = std::env::var("OFFERED_OUT") {
        std::fs::write(&path, out).expect("the list is written");
    }
}
