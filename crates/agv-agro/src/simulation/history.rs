//! What the ground remembers, from `src/simulation/history.ts`: the crops each earlier season grew
//! in a bed, which the rotation rule reads on a real history (Decision Record 14.2), and how many
//! seasons a family has stood in one

use std::collections::{BTreeMap, BTreeSet};

use crate::types::SeasonRecord;

/// What the rotation rule reads for one bed: every season before this one, keyed by its number,
/// with the crops that stood in the bed that season.
///
/// The season being planted isn't in it. `rotation_violation` takes the most recent key as the
/// last season anything is known about and counts the gap to the season after it, so the current
/// season's own plantings would read as a rotation of one year against themselves. An empty entry
/// for the season just gone anchors that arithmetic when the family last grew long ago.
///
/// The TypeScript returns a `Map`, which keeps its keys in insertion order, where a `BTreeMap`
/// keeps them sorted. The rotation rule sorts the keys newest first before it reads one, so the
/// two orders read the same. The crops of a season keep the order of the records
pub fn history_by_year(
    records: &[SeasonRecord],
    bed_id: &str,
    season: u32,
) -> BTreeMap<u32, Vec<String>> {
    let mut by_year: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for record in records {
        if record.bed_id != bed_id || record.season >= season {
            continue;
        }
        by_year
            .entry(record.season)
            .or_default()
            .push(record.crop_id.clone());
    }
    if season > 1 {
        by_year.entry(season - 1).or_default();
    }
    by_year
}

/// The seasons a family has been taken off a bed, for the panel to say so. A season counts once,
/// however many plantings of the family it held
pub fn seasons_on_bed(
    records: &[SeasonRecord],
    bed_id: &str,
    family_of: &dyn Fn(&str) -> Option<String>,
    family: &str,
) -> u32 {
    records
        .iter()
        .filter(|record| {
            record.bed_id == bed_id && family_of(&record.crop_id).as_deref() == Some(family)
        })
        .map(|record| record.season)
        .collect::<BTreeSet<u32>>()
        .len() as u32
}
