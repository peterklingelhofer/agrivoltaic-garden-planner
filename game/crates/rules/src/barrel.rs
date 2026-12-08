//! The rain barrel at the panel row's low edge, which makes water one of the things the game keeps
//! scarce (DESIGN.md decision 5): the rain the row catches fills it, and the water verb and the drip
//! on a bed draw on it

use serde::{Deserialize, Serialize};

/// What the barrel holds when it's full, in liters: one intermediate bulk container, the 1,000 L
/// tote a garden often keeps rainwater in. A design figure with no source
pub const CAPACITY_L: f64 = 1_000.0;

/// The share of the rain on the panel row that runs off into the barrel: the runoff coefficient
/// of a roof by Table 2 of the University of Arizona's "Harvesting Rainwater for Landscape Use",
/// `waterfall2006-harvesting-rainwater-landscape` in the ledger, "RUNOFF COEFFICIENTS HIGH LOW
/// ROOF Metal, gravel, asphalt, 0.95 0.90 shingle, fiber glass, mineral paper". The table has no
/// row for glass, and the game takes the high figure for a panel's, since by the text "The higher
/// numbers represent a smoother, less absorbent surface"
pub const RUNOFF_COEFFICIENT: f64 = 0.95;

/// The rain barrel: the liters it holds and the most it can hold. A new garden's starts full, and
/// so does the barrel of a save from before it (`Default`), so that garden plays on
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Barrel {
    pub liters: f64,
    pub capacity_l: f64,
}

impl Default for Barrel {
    fn default() -> Barrel {
        Barrel {
            liters: CAPACITY_L,
            capacity_l: CAPACITY_L,
        }
    }
}

impl Barrel {
    /// A day's rain on the row: the row's area seen from above, `row_m2`, times the day's rain
    /// times the runoff coefficient. What the barrel can't hold overflows
    pub fn catch(&mut self, row_m2: f64, rain_mm: f64) {
        let inflow = liters_for(rain_mm.max(0.0), row_m2) * RUNOFF_COEFFICIENT;
        self.liters = (self.liters + inflow).min(self.capacity_l);
    }

    /// Takes `liters` out where the barrel holds them, and says whether it did. A barrel that holds
    /// less gives none
    pub fn draw(&mut self, liters: f64) -> bool {
        let enough = self.liters >= liters;
        if enough {
            self.liters -= liters;
        }
        enough
    }

    /// Under a quarter full, where the morning's line says the level. The quarter is a design
    /// figure
    pub fn low(&self) -> bool {
        self.liters < self.capacity_l / 4.0
    }
}

/// The liters `mm` of water make over `area_m2`, since a millimeter on a square meter is a liter
pub fn liters_for(mm: f64, area_m2: f64) -> f64 {
    mm * area_m2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_days_rain_runs_off_the_row_into_the_barrel_up_to_its_capacity() {
        let mut barrel = Barrel {
            liters: 0.0,
            capacity_l: CAPACITY_L,
        };
        // 10 mm on 20 m² is 200 L, of which 95% runs off
        barrel.catch(20.0, 10.0);
        assert!((barrel.liters - 190.0).abs() < 1e-9, "{}", barrel.liters);
        // no rain adds nothing, and what the barrel can't hold overflows
        barrel.catch(20.0, 0.0);
        assert!((barrel.liters - 190.0).abs() < 1e-9);
        barrel.catch(20.0, 100.0);
        assert_eq!(barrel.liters, CAPACITY_L);
        assert_eq!(Barrel::default(), barrel);
    }

    #[test]
    fn the_barrel_gives_what_it_holds_and_none_where_it_holds_less() {
        let mut barrel = Barrel {
            liters: 100.0,
            capacity_l: CAPACITY_L,
        };
        assert!(barrel.draw(60.0));
        assert_eq!(barrel.liters, 40.0);
        assert!(!barrel.draw(65.0));
        assert_eq!(barrel.liters, 40.0);
        // a quarter of the capacity is the line between low and not
        assert!(barrel.low());
        barrel.liters = CAPACITY_L / 4.0;
        assert!(!barrel.low());
        assert_eq!(liters_for(40.0, 3.6), 144.0);
    }

    #[test]
    fn the_runoff_coefficient_is_the_figure_its_ledger_entry_quotes() {
        let library = crate::Library::shipped().expect("the shipped tables load");
        let source = library
            .source("waterfall2006-harvesting-rainwater-landscape")
            .expect(
                "waterfall2006-harvesting-rainwater-landscape is in data/citations.resolved.json",
            );
        assert!(
            source.quotes.iter().any(|quote| quote
                .text
                .contains("ROOF Metal, gravel, asphalt, 0.95 0.90")),
            "the ledger quotes the roof row"
        );
        assert_eq!(RUNOFF_COEFFICIENT, 0.95);
    }
}
