//! What the wildlife questions ask of a crop, from `src/recommend/wildlife.ts`, with the native
//! ranges `src/data/catalog/native-ranges.ts` reads passed in, since the library reads no file

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::{Crop, PollinatorForage};

/// Where Kew's checklist records each crop growing wild, keyed by crop id, as
/// `data/native-ranges.resolved.json` holds it. A crop's value is a list of TDWG level 3 codes, an
/// empty list where the checklist matched the crop and records it native nowhere, or `None` where
/// the checklist has no accepted name for it. The empty list and `None` are two answers and stay
/// apart: blackberry holds `None` and four citrus crops hold an empty list
pub type NativeRanges = BTreeMap<String, Option<Vec<String>>>;

/// `data/native-ranges.resolved.json`, `NATIVE_RANGES` as
/// `src/data/catalog/native-ranges.generated.ts` exports it. A caller parses the document and hands
/// `ranges` on. A key the document gains is refused until this names it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedNativeRanges {
    pub format: String,
    pub generated_from: String,
    pub ranges: NativeRanges,
}

/// What a grower asked for on the wildlife questions, and where the garden is.
///
/// `botanical_area` is a TDWG level 3 code sampled from the region grid at the site, or `None`
/// when the site isn't resolved or falls off the grid. `None` means nobody can say what is native
/// there, and `wildlife_match` treats it that way
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WildlifePreference {
    pub favor_native: bool,
    pub favor_pollinators: bool,
    pub botanical_area: Option<String>,
}

/// `NO_WILDLIFE_PREFERENCE`: neither question answered yes, and no region
pub const fn no_wildlife_preference() -> WildlifePreference {
    WildlifePreference {
        favor_native: false,
        favor_pollinators: false,
        botanical_area: None,
    }
}

/// `FORAGE_SCORE`. Forage runs on a scale and the middle of it is real: orchard blossom isn't
/// nothing
const fn forage_score(forage: PollinatorForage) -> f64 {
    match forage {
        PollinatorForage::High => 1.0,
        PollinatorForage::Some => 0.5,
        PollinatorForage::None => 0.0,
    }
}

/// `isNativeIn`, with the ranges passed in, and three answers that aren't two. `Some(true)` where
/// the crop's list holds the area, `Some(false)` where it doesn't, an empty list included, and
/// `None` for no area, a crop the ranges lack or a crop the checklist has no accepted name for.
/// Collapsing a `None` into `false` would print "not native here" over a plant nobody has checked,
/// which is a claim the checklist hasn't made. The area is matched by exact string equality, with
/// no case folding
pub fn is_native_in(
    crop_id: &str,
    area: Option<&str>,
    native_ranges: &NativeRanges,
) -> Option<bool> {
    let area = area?;
    let areas = native_ranges.get(crop_id)?.as_ref()?;
    Some(areas.iter().any(|code| code == area))
}

/// How well one crop answers the wildlife questions, 0 to 1, or `None` when neither was asked.
///
/// The mean of the terms the grower turned on, so asking for one thing isn't diluted by a second
/// they didn't ask for. A term the data can't answer, a crop the checklist has no accepted name for
/// or a garden off the region grid, is dropped from the mean, because a zero would sink a plant
/// nobody has checked below one that was checked and found to be introduced here
pub fn wildlife_match(
    crop: &Crop,
    preference: &WildlifePreference,
    native_ranges: &NativeRanges,
) -> Option<f64> {
    let mut terms: Vec<f64> = Vec::with_capacity(2);
    if preference.favor_native {
        let native = is_native_in(
            &crop.id,
            preference.botanical_area.as_deref(),
            native_ranges,
        );
        if let Some(native) = native {
            terms.push(if native { 1.0 } else { 0.0 });
        }
    }
    if preference.favor_pollinators {
        terms.push(forage_score(*crop.wildlife.forage.value()));
    }
    if terms.is_empty() {
        return None;
    }
    // folded from 0 as `reduce` folds it
    Some(terms.iter().fold(0.0, |total, term| total + term) / terms.len() as f64)
}

/// Whether either wildlife question was answered yes
pub fn asks_anything(preference: &WildlifePreference) -> bool {
    preference.favor_native || preference.favor_pollinators
}
