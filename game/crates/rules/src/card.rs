//! The field guide's cards (DESIGN.md 4.1). A crop's card is earned at its first harvest in the
//! garden, and it has one face: the crop's name, at most five of the catalog's own figures with
//! their units and tiers, one sentence with its citation, and on the twelve fruit cards that have
//! one, a USDA pomological watercolor with the National Agricultural Library's credit.
//!
//! Nothing on a card is the game's. Every figure is the catalog's. The sentence is a quote the
//! ledger holds, chosen in a fixed order from the works the light floor and the shade ceiling cite
//! (`Library::sentence_for`), and only where none of them serves, the planner's own words on the
//! floor, marked as the planner's

use agv_agro::cited::Cited;
use agv_agro::laub::LaubCropGroup;
use agv_agro::types::{Crop, DtmReference};

use crate::citations::{LedgerQuote, Source, Tier};
use crate::library::Library;

/// A figure's number: one value, or a range from its low end to its high end
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    One(f64),
    Range(f64, f64),
}

/// One of a card's figures, the catalog's own number in its unit
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    /// "Light floor"
    pub label: &'static str,
    pub value: Value,
    /// "mol/m2/day"
    pub unit: &'static str,
    /// The tier the catalog records for the figure, `None` where its record has none: the ECOCROP
    /// rainfall and the extension's days to harvest
    pub tier: Option<Tier>,
    /// The works the catalog cites for it
    pub citation_ids: Vec<String>,
}

impl Figure {
    /// A figure the catalog records as `Cited`, with that record's tier and works
    fn cited(label: &'static str, value: Value, unit: &'static str, cited: &Cited<f64>) -> Figure {
        let tier = match cited {
            Cited::Verbatim { tier, .. }
            | Cited::Derived { tier, .. }
            | Cited::Inferred { tier, .. }
            | Cited::Computed { tier, .. } => Some(Tier::from(*tier)),
            Cited::Unsourced { .. } => None,
        };
        Figure {
            label,
            value,
            unit,
            tier,
            citation_ids: works_of(cited).to_vec(),
        }
    }

    /// What follows the label on the card: the number in its unit, then its tier where it has one,
    /// so a Tier C figure never reads as a measurement (Decision Record 23). "15 mol/m2/day, tier
    /// C", "20% shade, tier B", "600 to 1,400 mm/year"
    pub fn reading(&self) -> String {
        let number = match self.value {
            Value::One(value) => figure_text(value),
            Value::Range(low, high) => format!("{} to {}", figure_text(low), figure_text(high)),
        };
        let with_unit = if self.unit.starts_with('%') {
            format!("{number}{}", self.unit)
        } else {
            format!("{number} {}", self.unit)
        };
        match self.tier {
            Some(tier) => format!("{with_unit}, tier {}", tier.letter()),
            None => with_unit,
        }
    }
}

/// A number as a card prints it: to one decimal at most, with no trailing ".0", no negative zero,
/// and commas between the thousands, as the season line writes "8,100 kWh"
fn figure_text(value: f64) -> String {
    let tenths = (value * 10.0).round() / 10.0 + 0.0;
    let plain = if tenths.fract() == 0.0 {
        format!("{tenths:.0}")
    } else {
        format!("{tenths:.1}")
    };
    let (sign, unsigned) = match plain.strip_prefix('-') {
        Some(unsigned) => ("-", unsigned),
        None => ("", plain.as_str()),
    };
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, format!(".{fraction}")),
        None => (unsigned, String::new()),
    };
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}{fraction}")
}

/// The work a card's sentence is quoted from, as its citation line names it
#[derive(Debug, Clone, PartialEq)]
pub struct Citation {
    /// The ledger's id for the work
    pub id: String,
    /// Family names in the work's order
    pub authors: Vec<String>,
    pub year: Option<i32>,
    pub container: Option<String>,
    pub tier: Option<Tier>,
}

impl Citation {
    fn of(source: &Source) -> Citation {
        Citation {
            id: source.id.clone(),
            authors: source.authors.clone(),
            year: source.year,
            container: source.container.clone(),
            tier: source.tier,
        }
    }

    /// "Laub and others, 2022, Agronomy for Sustainable Development, tier A: multi-site trials or
    /// meta-analysis with a characterized mechanism." The tier's meaning is the table's in
    /// `docs/CITATIONS.md`
    pub fn line(&self) -> String {
        let authors = match self.authors.as_slice() {
            [] => None,
            [one] => Some(one.clone()),
            [one, two] => Some(format!("{one} and {two}")),
            [first, ..] => Some(format!("{first} and others")),
        };
        let parts: Vec<String> = [
            authors,
            self.year.map(|year| year.to_string()),
            self.container.clone(),
            self.tier
                .map(|tier| format!("tier {}: {}", tier.letter(), tier.meaning())),
        ]
        .into_iter()
        .flatten()
        .collect();
        format!("{}.", parts.join(", "))
    }
}

/// A card's one sentence
#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    /// Word for word as the ledger or the catalog holds it
    pub text: String,
    /// Where the words stand in their work, "p. 42", `None` for the planner's own
    pub locator: Option<String>,
    /// The work they're quoted from, `None` where they're the planner's own words on the light
    /// floor, which a card carries only where no work its floor and ceiling cite holds a quote that
    /// serves
    pub citation: Option<Citation>,
}

/// The line under a sentence that's the planner's own words
pub const PLANNERS_OWN: &str = "The planner's own words on the light floor.";

/// The planner's words on a light floor inferred from no work, rewritten for the game. The
/// catalog's basis for such a floor works it out from the crop's garden sun label and sends the
/// reader to the planner's sources step, which the game doesn't have
pub const FROM_SUN_LABEL: &str = "The light floor comes from the crop's garden sun label. No published figure for this crop yet.";

/// Laub et al. 2022, the meta-analysis 263 of the catalog's shade ceilings cite
const LAUB_2022: &str = "laub2022-shade-meta";

/// The claim of Laub et al. 2022's ledger entry whose quote is the paper's headline finding, the
/// one it states for every crop group: "all crop groups decline above ~50% RSR"
const LAUB_HEADLINE_CLAIM: u32 = 6;

/// The claim of the same entry on how the pooled yields were weighed. Its quotes name crop groups
/// and say nothing of shade, so no card takes one as its group's sentence
const LAUB_WEIGHT_BASIS_CLAIM: u32 = 11;

impl Quote {
    /// The sentence as the card prints it: in quotation marks, with its locator after it
    pub fn line(&self) -> String {
        match &self.locator {
            Some(locator) => format!("\"{}\" ({locator})", self.text),
            None => format!("\"{}\"", self.text),
        }
    }

    /// Whose words they are: the citation line, or the mark for the planner's own
    pub fn source_line(&self) -> String {
        self.citation
            .as_ref()
            .map_or_else(|| PLANNERS_OWN.to_owned(), Citation::line)
    }
}

/// The National Agricultural Library's credit line, as each watercolor's Commons record carries it
pub const LIBRARY_CREDIT: &str = "U.S. Department of Agriculture Pomological Watercolor Collection. \
                                  Rare and Special Collections, National Agricultural Library, \
                                  Beltsville, MD 20705.";

/// The twelve watercolors in `game/assets/pomological`: the crop's id, the painting's POM id in the
/// collection, and the PNG's width and height in pixels. `CREDITS.md` beside them says where each
/// came from, and a test holds the two together
const WATERCOLORS: [(&str, &str, u32, u32); 12] = [
    ("peach", "POM00005698", 437, 600),
    ("blueberry", "POM00006849", 600, 429),
    ("cranberry", "POM00007173", 396, 600),
    ("apple", "POM00001388", 414, 600),
    ("strawberry", "POM00004157", 395, 600),
    ("pear", "POM00006837", 400, 600),
    ("plum", "POM00005037", 400, 600),
    ("grape", "POM00000867", 411, 600),
    ("cherry-sour", "POM00004432", 400, 600),
    ("watermelon", "POM00007419", 407, 600),
    ("fig", "POM00001043", 393, 600),
    ("pawpaw", "POM00000862", 406, 600),
];

/// A card's watercolor
#[derive(Debug, Clone, PartialEq)]
pub struct Watercolor {
    /// Under the game's asset root, "pomological/peach.png"
    pub path: String,
    /// The painting's id in the collection, "POM00005698"
    pub pom_id: &'static str,
    /// Its page on Wikimedia Commons
    pub page: String,
    /// The PNG's size in pixels, which the card fits without stretching
    pub width: u32,
    pub height: u32,
    /// Shown under the image in full
    pub credit: &'static str,
}

/// A crop's card
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub crop_id: String,
    /// The crop's label as the card's heading, "Tomato"
    pub name: String,
    /// The catalog's accepted name, "Solanum lycopersicum"
    pub latin_name: String,
    /// At most five, in this order and only where the catalog has the figure: the light floor,
    /// the shade ceiling, the rainfall the crop does best on, the days to harvest and how cold it's
    /// hardy to
    pub figures: Vec<Figure>,
    pub sentence: Quote,
    pub image: Option<Watercolor>,
}

/// The catalog's own figures for a crop, in the card's order
fn figures_of(crop: &Crop) -> Vec<Figure> {
    let light = &crop.light;
    let mut figures = vec![
        Figure::cited(
            "Light floor",
            Value::One(*light.dli_min_mol_m2_day.value()),
            "mol/m2/day",
            &light.dli_min_mol_m2_day,
        ),
        // the season's share of the open sky's light the panels may take, as a percent of shade
        Figure::cited(
            "Shade ceiling",
            Value::One(light.max_design_rsr.value() * 100.0),
            "% shade",
            &light.max_design_rsr,
        ),
    ];
    // ECOCROP's optimum range: water a player can read, where the root depletion fraction is a
    // figure only the water balance reads
    let rain = &crop.envelope.annual_rainfall_mm;
    if rain.optimum_max > 0.0 {
        figures.push(Figure {
            label: "Best rainfall",
            value: Value::Range(rain.optimum_min, rain.optimum_max),
            unit: "mm/year",
            tier: None,
            citation_ids: crop.envelope.citations.clone(),
        });
    }
    if let Some(thermal) = crop.thermal {
        figures.push(Figure {
            label: "To harvest",
            value: Value::One(thermal.days_to_maturity),
            // the planner's own words for the two references, as its crop table prints them
            unit: match thermal.dtm_reference {
                DtmReference::Sow => "days",
                DtmReference::Transplant => "days from transplant",
            },
            tier: None,
            citation_ids: Vec::new(),
        });
    }
    if let Some(hardiness) = &crop.cold_hardiness_min_c {
        figures.push(Figure::cited(
            "Hardy to",
            Value::One(*hardiness.value()),
            "C",
            hardiness,
        ));
    }
    figures
}

/// The works a cited figure names
fn works_of(cited: &Cited<f64>) -> &[String] {
    match cited {
        Cited::Verbatim { citations, .. }
        | Cited::Derived { citations, .. }
        | Cited::Inferred { citations, .. }
        | Cited::Computed { citations, .. }
        | Cited::Unsourced { citations, .. } => citations,
    }
}

/// The catalog's own words on how it set a figure: an inference's basis, a derivation, a model,
/// an unsourced figure's justification, or a verbatim figure's caveat
fn planners_words(cited: &Cited<f64>) -> &str {
    match cited {
        Cited::Inferred { basis, .. } => basis,
        Cited::Derived { derivation, .. } => derivation,
        Cited::Computed { model, .. } => model,
        Cited::Unsourced { justification, .. } => justification,
        Cited::Verbatim { caveat, .. } => caveat.as_deref().unwrap_or_default(),
    }
}

/// Whether the text holds `value` as one of its numbers: a run of digits, with a decimal point or
/// thousands commas inside it, so "15" holds 15 and "2015" and "1.5" don't
fn holds_number(text: &str, value: f64) -> bool {
    let mut number = String::new();
    for character in text.chars().chain([' ']) {
        let inside =
            character.is_ascii_digit() || (!number.is_empty() && matches!(character, '.' | ','));
        if inside {
            number.push(character);
            continue;
        }
        let digits = number.trim_end_matches(['.', ',']).replace(',', "");
        if digits.parse::<f64>().is_ok_and(|found| found == value) {
            return true;
        }
        number.clear();
    }
    false
}

/// Whether the text mentions light, shade or DLI: a word that starts with "light", "shad" or
/// "DLI", in any case, so "lighting", "shading" and "DLIs" count
fn mentions_light(text: &str) -> bool {
    text.split(|character: char| !character.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .any(|word| {
            word.starts_with("light") || word.starts_with("shad") || word.starts_with("dli")
        })
}

/// The names each of Laub et al. 2022's nine crop groups goes by in the ledger: its note on the
/// paper names the groups, the C4 one as corn, and its quote on that group calls it maize
fn laub_names(group: LaubCropGroup) -> &'static [&'static str] {
    match group {
        LaubCropGroup::Berries => &["berries"],
        LaubCropGroup::Fruits => &["fruits"],
        LaubCropGroup::FruityVegetables => &["fruity vegetables"],
        LaubCropGroup::Forages => &["forages"],
        LaubCropGroup::LeafyVegetables => &["leafy vegetables"],
        LaubCropGroup::TubersRootCrops => &["tubers and root crops"],
        LaubCropGroup::C3Cereals => &["C3 cereals"],
        LaubCropGroup::GrainLegumes => &["grain legumes"],
        LaubCropGroup::CornC4 => &["corn", "maize"],
    }
}

/// Whether the text names the phrase as whole words, in any case, so "fruits" isn't found in
/// "fruity"
fn names(text: &str, phrase: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let phrase = phrase.to_ascii_lowercase();
    text.match_indices(&phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// The first of the quotes whose words serve
fn first<'a>(
    quotes: &[(&'a Source, &'a LedgerQuote)],
    serves: impl Fn(&str) -> bool,
) -> Option<(&'a Source, &'a LedgerQuote)> {
    quotes
        .iter()
        .copied()
        .find(|(_, quote)| serves(&quote.text))
}

/// Which step of the order chose a card's sentence, in the order they're tried
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    /// A quote from the light floor's works that holds the floor's own number
    FloorNumber,
    /// One from the floor's works that mentions light, shade or DLI
    FloorLight,
    /// One from the shade ceiling's works that names the crop's group in Laub et al. 2022
    CeilingGroup,
    /// Laub et al. 2022's headline finding, where the ceiling cites the paper
    Headline,
    /// The planner's own words on the floor
    PlannersWords,
}

/// The planner's own words on how it set the floor, as the game prints them: `FROM_SUN_LABEL` for
/// a floor inferred from no work, and the catalog's words for any other
fn floor_basis(floor: &Cited<f64>) -> String {
    match floor {
        Cited::Inferred { citations, .. } if citations.is_empty() => FROM_SUN_LABEL.to_owned(),
        _ => planners_words(floor).to_owned(),
    }
}

/// The crop's label with its first letter capitalized, as a heading starts it
fn sentence_case(label: &str) -> String {
    let mut characters = label.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

impl Library {
    /// The card for a crop of the catalog. Earning it is the garden's business,
    /// `Garden::unlocked_cards`
    pub fn card_for(&self, crop_id: &str) -> Option<Card> {
        let crop = self.crop(crop_id)?;
        Some(Card {
            crop_id: crop.id.clone(),
            name: sentence_case(crop.label()),
            latin_name: crop.taxonomy.accepted_name.clone(),
            figures: figures_of(crop),
            sentence: self.sentence_for(crop).0,
            image: self.watercolor_for(crop_id),
        })
    }

    /// The crop's watercolor, on the twelve fruit cards that have one
    pub fn watercolor_for(&self, crop_id: &str) -> Option<Watercolor> {
        WATERCOLORS.iter().find(|(crop, ..)| *crop == crop_id).map(
            |&(crop, pom_id, width, height)| Watercolor {
                path: format!("pomological/{crop}.png"),
                pom_id,
                page: format!(
                    "https://commons.wikimedia.org/wiki/File:Pomological_Watercolor_{pom_id}.jpg"
                ),
                width,
                height,
                credit: LIBRARY_CREDIT,
            },
        )
    }

    /// The card's sentence and the step that chose it. The order, each step tried only where the
    /// ones before it found nothing, over the quotes the ledger holds from the works a figure cites,
    /// in the order the figure names its works and the ledger its quotes:
    ///
    /// 1. from the light floor's works, a quote that holds the floor's own number, since a work's
    ///    first quote can be about another crop: the one quote the ledger holds from Virginia
    ///    Cooperative Extension's table is its spinach row, which tomato, both peppers and cucumber
    ///    cite for their floor of 15
    /// 2. from the floor's works, one that mentions light, shade or DLI, which passes over potato's
    ///    first, on air temperature under the panels
    /// 3. from the shade ceiling's works, one that names the crop's group in Laub et al. 2022, or,
    ///    where the ceiling cites that paper and no quote names the group, its headline finding
    /// 4. the planner's own words on the floor, with no locator or citation
    fn sentence_for(&self, crop: &Crop) -> (Quote, Step) {
        let floor = &crop.light.dli_min_mol_m2_day;
        let ceiling = &crop.light.max_design_rsr;
        let quotes_of = |cited: &Cited<f64>| -> Vec<(&Source, &LedgerQuote)> {
            works_of(cited)
                .iter()
                .filter_map(|id| self.source(id))
                .flat_map(|source| source.quotes.iter().map(move |quote| (source, quote)))
                .collect()
        };
        let floor_quotes = quotes_of(floor);
        let ceiling_quotes: Vec<(&Source, &LedgerQuote)> = quotes_of(ceiling)
            .into_iter()
            .filter(|(source, quote)| {
                source.id != LAUB_2022 || quote.claim != LAUB_WEIGHT_BASIS_CLAIM
            })
            .collect();
        let names_group = |text: &str| {
            laub_names(crop.laub_group)
                .iter()
                .any(|name| names(text, name))
        };
        let headline = || {
            if !works_of(ceiling).iter().any(|id| id == LAUB_2022) {
                return None;
            }
            let laub = self.source(LAUB_2022)?;
            laub.quotes
                .iter()
                .find(|quote| quote.claim == LAUB_HEADLINE_CLAIM)
                .map(|quote| (laub, quote))
        };
        let chosen = first(&floor_quotes, |text| holds_number(text, *floor.value()))
            .map(|found| (found, Step::FloorNumber))
            .or_else(|| first(&floor_quotes, mentions_light).map(|found| (found, Step::FloorLight)))
            .or_else(|| {
                first(&ceiling_quotes, names_group).map(|found| (found, Step::CeilingGroup))
            })
            .or_else(|| headline().map(|found| (found, Step::Headline)));
        match chosen {
            Some(((source, quote), step)) => (
                Quote {
                    text: quote.text.clone(),
                    locator: Some(quote.locator.clone()),
                    citation: Some(Citation::of(source)),
                },
                step,
            ),
            None => (
                Quote {
                    text: floor_basis(floor),
                    locator: None,
                    citation: None,
                },
                Step::PlannersWords,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        Library::shipped().expect("the shipped tables parse")
    }

    /// A figure as the catalog's own fields give it: its label, value, unit, tier and works
    type Expected<'a> = (&'a str, Value, &'a str, Option<Tier>, &'a [String]);

    fn assert_figures(card: &Card, expected: &[Expected]) {
        assert_eq!(card.figures.len(), expected.len(), "{}", card.crop_id);
        for (figure, (label, value, unit, tier, works)) in card.figures.iter().zip(expected) {
            assert_eq!(figure.label, *label);
            assert_eq!(figure.value, *value, "{}: {label}", card.crop_id);
            assert_eq!(figure.unit, *unit);
            assert_eq!(figure.tier, *tier, "{}: {label}", card.crop_id);
            assert_eq!(figure.citation_ids, *works, "{}: {label}", card.crop_id);
        }
    }

    #[test]
    fn tomato_kale_and_blueberry_carry_the_catalogs_own_figures() {
        let library = library();
        for id in ["tomato", "kale", "blueberry"] {
            let crop = library.crop(id).expect("in the catalog");
            let card = library.card_for(id).expect("a card");
            let light = &crop.light;
            let rain = &crop.envelope.annual_rainfall_mm;
            let mut expected: Vec<Expected> = vec![
                (
                    "Light floor",
                    Value::One(*light.dli_min_mol_m2_day.value()),
                    "mol/m2/day",
                    Some(Tier::C),
                    works_of(&light.dli_min_mol_m2_day),
                ),
                (
                    "Shade ceiling",
                    Value::One(light.max_design_rsr.value() * 100.0),
                    "% shade",
                    Some(if id == "tomato" { Tier::B } else { Tier::C }),
                    works_of(&light.max_design_rsr),
                ),
                (
                    "Best rainfall",
                    Value::Range(rain.optimum_min, rain.optimum_max),
                    "mm/year",
                    None,
                    &crop.envelope.citations,
                ),
            ];
            if let Some(thermal) = crop.thermal {
                let unit = if id == "tomato" {
                    "days from transplant"
                } else {
                    "days"
                };
                expected.push((
                    "To harvest",
                    Value::One(thermal.days_to_maturity),
                    unit,
                    None,
                    &[],
                ));
            }
            if let Some(hardiness) = &crop.cold_hardiness_min_c {
                expected.push((
                    "Hardy to",
                    Value::One(*hardiness.value()),
                    "C",
                    Some(Tier::C),
                    works_of(hardiness),
                ));
            }
            assert_figures(&card, &expected);
            assert_eq!(card.latin_name, crop.taxonomy.accepted_name);
        }
        // the numbers as the catalog holds them on 2026-10-30, read as the card prints them
        let readings = |id: &str| -> Vec<String> {
            library
                .card_for(id)
                .expect("a card")
                .figures
                .iter()
                .map(Figure::reading)
                .collect()
        };
        assert_eq!(
            readings("tomato"),
            [
                "15 mol/m2/day, tier C",
                "20% shade, tier B",
                "600 to 1,400 mm/year",
                "80 days from transplant"
            ]
        );
        assert_eq!(
            readings("kale"),
            [
                "6 mol/m2/day, tier C",
                "40% shade, tier C",
                "500 to 1,200 mm/year",
                "60 days"
            ]
        );
        assert_eq!(
            readings("blueberry"),
            [
                "12 mol/m2/day, tier C",
                "30% shade, tier C",
                "600 to 1,600 mm/year",
                "-29 C, tier C"
            ]
        );
        assert_eq!(library.card_for("tomato").expect("a card").name, "Tomato");
    }

    #[test]
    fn a_crop_without_a_hardiness_figure_shows_four_and_one_with_every_figure_five() {
        let library = library();
        let tomato = library.card_for("tomato").expect("a card");
        assert!(
            library
                .crop("tomato")
                .expect("tomato")
                .cold_hardiness_min_c
                .is_none()
        );
        assert_eq!(tomato.figures.len(), 4);
        assert!(
            tomato
                .figures
                .iter()
                .all(|figure| figure.label != "Hardy to")
        );
        let every = library
            .crops
            .iter()
            .find(|crop| crop.thermal.is_some() && crop.cold_hardiness_min_c.is_some())
            .expect("a crop with every figure");
        let card = library.card_for(&every.id).expect("a card");
        let labels: Vec<&str> = card.figures.iter().map(|figure| figure.label).collect();
        assert_eq!(
            labels,
            [
                "Light floor",
                "Shade ceiling",
                "Best rainfall",
                "To harvest",
                "Hardy to"
            ]
        );
    }

    #[test]
    fn tomatos_sentence_is_a_quote_the_ledger_holds_for_one_of_its_light_works() {
        let library = library();
        let tomato = library.crop("tomato").expect("tomato");
        let card = library.card_for("tomato").expect("a card");
        let citation = card.sentence.citation.as_ref().expect("a quoted work");
        let works = works_of(&tomato.light.dli_min_mol_m2_day);
        assert!(works.contains(&citation.id), "{}", citation.id);
        let source = library.source(&citation.id).expect("in the ledger");
        assert!(
            source
                .quotes
                .iter()
                .any(|quote| quote.text == card.sentence.text
                    && Some(&quote.locator) == card.sentence.locator.as_ref()),
            "the sentence is the ledger's, word for word"
        );
        // Runkle's floor for vine crops, the source of tomato's 15, over Virginia Cooperative
        // Extension's one quoted row, which is spinach's
        assert_eq!(citation.id, "runkle2011-vegetable-dli");
        assert!(card.sentence.text.contains("at least 15"));
        assert_eq!(
            card.sentence.source_line(),
            "Runkle, 2011, GPN (Greenhouse Product News), tier C: single study or lab-only."
        );
        // spinach's own quote is the row that names it
        let spinach = library.card_for("spinach").expect("a card");
        assert!(spinach.sentence.text.ends_with("Spinach 14-20"));
    }

    #[test]
    fn a_card_whose_light_works_hold_no_quote_quotes_its_shade_ceilings_work() {
        let library = library();
        let kale = library.crop("kale").expect("kale");
        assert!(works_of(&kale.light.dli_min_mol_m2_day).is_empty());
        let card = library.card_for("kale").expect("a card");
        let citation = card.sentence.citation.as_ref().expect("a quoted work");
        assert_eq!(citation.id, LAUB_2022);
        assert_eq!(
            card.sentence.text,
            "For leafy vegetables the estimate for 40% RSR is 86% (CI 61 to 120%)."
        );
        assert_eq!(card.sentence.locator.as_deref(), Some("p. 6"));

        // with no quote from its floor's works and no ceiling work to quote, the card carries the
        // planner's words, rewritten for the game and still marked as the planner's
        let mut bare = kale.clone();
        match &mut bare.light.max_design_rsr {
            Cited::Verbatim { citations, .. }
            | Cited::Derived { citations, .. }
            | Cited::Inferred { citations, .. }
            | Cited::Computed { citations, .. }
            | Cited::Unsourced { citations, .. } => citations.clear(),
        }
        let (sentence, step) = library.sentence_for(&bare);
        assert_eq!(step, Step::PlannersWords);
        assert_eq!(sentence.text, FROM_SUN_LABEL);
        assert_eq!(sentence.source_line(), PLANNERS_OWN);
        assert_eq!((sentence.locator, sentence.citation), (None, None));
    }

    #[test]
    fn every_crop_has_a_card_of_at_most_five_figures_and_one_sentence() {
        let library = library();
        let mut steps: std::collections::BTreeMap<Step, usize> = Default::default();
        for crop in &library.crops {
            let card = library.card_for(&crop.id).expect("every crop has a card");
            assert!(
                (3..=5).contains(&card.figures.len()),
                "{}: {} figures",
                crop.id,
                card.figures.len()
            );
            assert!(
                !card.sentence.text.is_empty(),
                "{} has no sentence",
                crop.id
            );
            let (sentence, step) = library.sentence_for(crop);
            assert_eq!(sentence, card.sentence);
            *steps.entry(step).or_default() += 1;
            // a quoted sentence is the ledger's, word for word, from a work the floor or the
            // ceiling cites
            if let Some(citation) = &sentence.citation {
                let cited = works_of(&crop.light.dli_min_mol_m2_day)
                    .iter()
                    .chain(works_of(&crop.light.max_design_rsr))
                    .any(|id| *id == citation.id);
                assert!(cited, "{} quotes {}", crop.id, citation.id);
                let source = library.source(&citation.id).expect("in the ledger");
                assert!(
                    source
                        .quotes
                        .iter()
                        .any(|quote| quote.text == sentence.text)
                );
            }
            // a ceiling that cites Laub et al. 2022 always has its headline to fall back on
            if works_of(&crop.light.max_design_rsr)
                .iter()
                .any(|id| id == LAUB_2022)
            {
                assert!(step <= Step::Headline, "{} falls past Laub", crop.id);
            }
        }
        println!("the steps that chose the sentences: {steps:?}");
        assert_eq!(steps.values().sum::<usize>(), library.crops.len());
        assert!(library.card_for("no-such-crop").is_none());
    }

    #[test]
    fn the_sentence_order_takes_the_number_then_light_then_the_crops_group_then_the_headline() {
        let library = library();
        let chosen = |id: &str| {
            let crop = library.crop(id).expect("in the catalog");
            library.sentence_for(crop)
        };
        // the floor's own number: Runkle's 15 for vine crops
        let (tomato, step) = chosen("tomato");
        assert_eq!(step, Step::FloorNumber);
        assert!(tomato.text.contains("at least 15"));
        // potato's floor works hold no 12, and the first of their quotes is about air temperature,
        // so the first that mentions shade is Laub's
        let (potato, step) = chosen("potato");
        assert_eq!(step, Step::FloorLight);
        assert!(!potato.text.contains("air temperature"), "{}", potato.text);
        assert!(potato.text.contains("shading"));
        assert_eq!(
            potato.citation.map(|citation| citation.id).as_deref(),
            Some(LAUB_2022)
        );
        // lettuce's floor of 5.8 is in none of its quotes, and the first about light is Cornell's
        let (lettuce, step) = chosen("lettuce-leaf");
        assert_eq!(step, Step::FloorLight);
        assert!(lettuce.text.starts_with("A supplemental light intensity"));
        // a group a quote names, the C4 group by the name its quote gives it
        let (corn, step) = chosen("sweet-corn");
        assert_eq!(step, Step::CeilingGroup);
        assert!(corn.text.starts_with("For maize,"));
        let (apple, step) = chosen("apple");
        assert_eq!(step, Step::CeilingGroup);
        assert!(apple.text.contains("berries, fruits and fruity vegetables"));
        // barley's C3 cereals are in no quote the ledger holds, so the headline stands in
        let (barley, step) = chosen("barley");
        assert_eq!(step, Step::Headline);
        assert_eq!(
            barley.text,
            "At around 50% of shading, all crops show susceptibility."
        );
        assert_eq!(barley.locator.as_deref(), Some("p. 7"));
    }

    #[test]
    fn every_floor_inferred_from_no_work_comes_from_the_garden_sun_label() {
        // `FROM_SUN_LABEL` restates the catalog's basis for such a floor, which this holds it to
        let library = library();
        let mut from_label = 0;
        for crop in &library.crops {
            if let floor @ Cited::Inferred { citations, .. } = &crop.light.dli_min_mol_m2_day
                && citations.is_empty()
            {
                from_label += 1;
                assert!(
                    planners_words(floor).starts_with(
                        "It\u{2019}s worked out from the crop\u{2019}s garden sun label"
                    ),
                    "{}: {}",
                    crop.id,
                    planners_words(floor)
                );
            }
        }
        assert!(from_label > 0);
    }

    #[test]
    fn a_quote_mentions_light_by_its_words_and_names_a_group_whole() {
        assert!(mentions_light("used for shading."));
        assert!(mentions_light("daily light integral (DLI; mol/m2/d)"));
        assert!(mentions_light("12.9 mol/m2/d, a DLI"));
        assert!(!mentions_light(
            "daily mean air temperature was lower under AV"
        ));
        assert!(!mentions_light("the deadline"));
        assert!(names(
            "berries, fruits and fruity vegetables benefit",
            "fruits"
        ));
        assert!(names(
            "For leafy vegetables the estimate",
            "Leafy Vegetables"
        ));
        assert!(!names("fruity vegetables benefit", "fruits"));
        assert!(!names("strawberries", "berries"));
        assert!(!names("popcorn", "corn"));
    }

    #[test]
    fn a_legume_card_takes_no_sentence_on_how_yields_were_weighed() {
        // the ledger's quote on weight basis names grain legumes and says nothing of shade
        let library = library();
        let basis = library
            .source(LAUB_2022)
            .expect("in the ledger")
            .quotes
            .iter()
            .find(|quote| quote.claim == LAUB_WEIGHT_BASIS_CLAIM)
            .expect("a quote on the weight basis");
        assert!(names(&basis.text, "grain legumes"), "{}", basis.text);
        let card = library.card_for("bean-bush").expect("in the catalog");
        assert!(
            card.sentence
                .text
                .starts_with("At around 50% of shading, all crops"),
            "{}",
            card.sentence.text
        );
    }

    #[test]
    fn a_citation_reads_its_authors_year_container_and_tier() {
        let library = library();
        let laub = library
            .source("laub2022-shade-meta")
            .expect("in the ledger");
        assert_eq!(
            Citation::of(laub).line(),
            "Laub and others, 2022, Agronomy for Sustainable Development, tier A: multi-site \
             trials or meta-analysis with a characterized mechanism."
        );
        let two = Citation {
            id: "x".to_owned(),
            authors: vec!["Brechner".to_owned(), "Both".to_owned()],
            year: None,
            container: None,
            tier: None,
        };
        assert_eq!(two.line(), "Brechner and Both.");
    }

    #[test]
    fn a_number_is_found_whole_and_printed_plainly() {
        assert!(holds_number(
            "at least 15 (and preferably more than 20) mol/m2/d",
            15.0
        ));
        assert!(holds_number("a DLI of 12.9 mol/m2/d", 12.9));
        assert!(holds_number("ends at 25.", 25.0));
        assert!(holds_number("about 1,015 mm", 1015.0));
        assert!(!holds_number("in 2015 and 1.5 and 150", 15.0));
        assert!(!holds_number("(n = 112 days)", 12.0));
        assert_eq!(figure_text(15.000000000000002), "15");
        assert_eq!(figure_text(12.9), "12.9");
        assert_eq!(figure_text(1400.0), "1,400");
        assert_eq!(figure_text(-29.0), "-29");
        assert_eq!(figure_text(-0.01), "0");
        assert_eq!(figure_text(12345.6), "12,345.6");
    }

    #[test]
    fn the_twelve_watercolors_are_on_disk_at_their_sizes_and_in_the_credits() {
        let library = library();
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/pomological");
        let credits = std::fs::read_to_string(format!("{folder}/CREDITS.md")).expect("CREDITS.md");
        assert_eq!(credits.matches(LIBRARY_CREDIT).count(), WATERCOLORS.len());
        for (crop, ..) in WATERCOLORS {
            assert!(library.crop(crop).is_some(), "{crop} isn't in the catalog");
            let image = library.watercolor_for(crop).expect("a watercolor");
            let png = std::fs::read(format!("{folder}/{crop}.png")).expect("the PNG");
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
            let read =
                |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
            assert_eq!((read(16), read(20)), (image.width, image.height), "{crop}");
            assert_eq!(image.width.max(image.height), 600, "{crop}");
            let section = format!(
                "## {crop}.png\n\n- POM id: {}\n- Commons page: {}\n- Library's line: {}\n",
                image.pom_id, image.page, image.credit
            );
            assert!(
                credits.contains(&section),
                "CREDITS.md has no section for {crop}"
            );
            assert_eq!(library.card_for(crop).expect("a card").image, Some(image));
        }
        assert!(library.watercolor_for("tomato").is_none());
    }
}
