//! The citation ledger as the field guide reads it: `data/citations.resolved.json`, which
//! `scripts/generate-citations-resolved.mjs` writes from `docs/CITATIONS.csl.json`. Each work keeps
//! its authors' family names, its year, where it appeared, its evidence tier and the quotes the
//! ledger holds from it, word for word

use agv_agro::cited::DataTier;
use serde::Deserialize;

/// The evidence tiers of `docs/CITATIONS.md`, A the strongest
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Tier {
    A,
    B,
    C,
    D,
    E,
}

impl Tier {
    /// The tier's one-line meaning, from the table in `docs/CITATIONS.md`
    pub fn meaning(self) -> &'static str {
        match self {
            Tier::A => "multi-site trials or meta-analysis with a characterized mechanism",
            Tier::B => "replicated trials, context-dependent or with management preconditions",
            Tier::C => "single study or lab-only",
            Tier::D => "traditional, plausible, untested",
            Tier::E => "no evidence, or directly contradicted",
        }
    }

    pub fn letter(self) -> char {
        match self {
            Tier::A => 'A',
            Tier::B => 'B',
            Tier::C => 'C',
            Tier::D => 'D',
            Tier::E => 'E',
        }
    }
}

impl From<DataTier> for Tier {
    fn from(tier: DataTier) -> Self {
        match tier {
            DataTier::A => Tier::A,
            DataTier::B => Tier::B,
            DataTier::C => Tier::C,
        }
    }
}

/// A quote as the ledger holds it: the work's own words and where they stand in it
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LedgerQuote {
    pub text: String,
    /// "p. 42", "Table 3, p. 3"
    pub locator: String,
    /// Which of the ledger entry's claims the words back, an index into its `backsClaims`
    pub claim: u32,
}

/// One work of the ledger
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Source {
    pub id: String,
    /// Family names in the work's order, an organization by its whole name
    pub authors: Vec<String>,
    pub year: Option<i32>,
    pub title: String,
    /// The journal, book or series it appeared in, or its publisher where the ledger names none
    pub container: Option<String>,
    #[serde(default)]
    pub doi: Option<String>,
    /// Its address, written only where it has no DOI
    #[serde(default)]
    pub url: Option<String>,
    /// `None` for a work the tiers don't apply to: physics, geodata and software
    pub tier: Option<Tier>,
    pub quotes: Vec<LedgerQuote>,
}

/// The one shape of the file this reader was written for
#[derive(Deserialize)]
enum Format {
    #[serde(rename = "agv-citations-resolved/1")]
    First,
}

#[derive(Deserialize)]
struct Resolved {
    /// Read so that a file of another shape fails to parse
    #[serde(rename = "format")]
    _format: Format,
    citations: Vec<Source>,
}

/// Every work of the resolved file, in the ledger's order
pub(crate) fn read_citations(text: &str) -> Result<Vec<Source>, serde_json::Error> {
    serde_json::from_str::<Resolved>(text).map(|resolved| resolved.citations)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_another_shape_doesnt_read() {
        assert!(
            read_citations(r#"{"format": "agv-citations-resolved/1", "citations": []}"#).is_ok()
        );
        assert!(
            read_citations(r#"{"format": "agv-citations-resolved/2", "citations": []}"#).is_err()
        );
    }

    #[test]
    fn a_work_reads_with_its_doi_or_its_url() {
        let works = read_citations(
            r#"{"format": "agv-citations-resolved/1", "citations": [
                {"id": "a", "authors": ["Laub"], "year": 2022, "title": "T", "container": "J",
                 "doi": "10.1/x", "tier": "A", "quotes": [{"text": "q", "locator": "p. 6", "claim": 5}]},
                {"id": "b", "authors": [], "year": null, "title": "U", "container": null,
                 "url": "https://example.org", "tier": null, "quotes": []}
            ]}"#,
        )
        .expect("both works read");
        assert_eq!(works[0].doi.as_deref(), Some("10.1/x"));
        assert_eq!(works[0].url, None);
        assert_eq!(works[0].tier, Some(Tier::A));
        assert_eq!(works[0].quotes[0].locator, "p. 6");
        assert_eq!(works[1].url.as_deref(), Some("https://example.org"));
        assert_eq!((works[1].year, works[1].tier), (None, None));
    }
}
