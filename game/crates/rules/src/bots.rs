//! The bots that play the garden with no player (DESIGN.md 5.1). The Caretaker is here because two
//! crates play it: the rules' own bots test and the app's CI scripts, which press its verbs as keys

use crate::day::Need;
use crate::garden::Garden;
use crate::verbs::{Verb, check};

/// The Caretaker's next verb this morning, `None` when it would end the day. It accepts every
/// plan, waters every bed that wants water while the barrel holds the bed's water, and picks every
/// ripe planting, so it plays the plan as the planner offers it and answers every need but a frost,
/// an empty bed or water the barrel doesn't hold
pub fn caretaker(garden: &Garden) -> Option<Verb> {
    if garden.between_seasons && !garden.accepted {
        return Some(Verb::AcceptPlan);
    }
    garden.needs.iter().find_map(|need| match need {
        Need::Water { bed } => {
            let verb = Verb::Water { bed: *bed };
            check(garden, &verb).is_ok().then_some(verb)
        }
        Need::Harvest { bed, .. } => Some(Verb::Harvest { bed: *bed }),
        Need::Frost { .. } | Need::Plant { .. } => None,
    })
}
