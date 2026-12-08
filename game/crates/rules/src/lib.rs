//! The game's rules: the planner's science run one real day at a time over one place, six beds and
//! one panel row (DESIGN.md 4.1 and 4.2). The garden is a plain value and the verbs change it, with
//! no Bevy types, so a test or a bot plays it with no engine, and a shell only draws it and turns
//! its own keys into the rules' `Key`.
//!
//! Every number is `agv-agro`'s or `agv-sim`'s: the season's year and its draw (Decision Record
//! 14), the daily light from the coarse driver, heat, the FAO-56 water balance, frost, the harvest
//! inside the literature's band, and the standing, the line and the advice at the boundary. Where
//! the game simplifies the planner it says so where the rule is: the light of one row read from the
//! coarse driver's one-row tiles in place of the bake (`light`), a frost that ignores a planting's
//! stage and a bed of one crop at a time, which no companion rule reaches (`day`), and each
//! sowing's harvest kept inside one calendar year (`plan`), with a perennial standing on from one
//! season into the next (`day::winter`).
//!
//! The field guide is here too: a card for each crop, earned at its first harvest in the garden,
//! from the catalog's figures and the citation ledger's quotes (`card`, `citations`), and the
//! sprites the plot draws each planting with, as plain shapes (`sprite`). A garden saves as JSON
//! and restores onto its place and catalog (`save`). The screen over the garden and what its keys
//! do (`screen`) and every line it shows (`text`) are here as well, so the Bevy app and the web
//! page show the same words.
//!
//! The planner's types and its day label that the garden's values carry are re-exported here, so
//! a crate that draws the garden depends on `rules` alone

pub mod bots;
mod boundary;
mod card;
mod citations;
mod day;
mod footprint;
mod garden;
mod library;
mod light;
mod plan;
mod save;
pub mod screen;
mod sprite;
pub mod text;
mod verbs;
mod water;
mod weather;

pub use boundary::{PestLoss, SeasonBoundary};
pub use card::{
    BY_ANALOGY, Card, Citation, Figure, LIBRARY_CREDIT, PLANNERS_OWN, Quote, Value, Watercolor,
};
pub use citations::{LedgerQuote, Source, Tier};
pub use day::{DayReport, Event, Need};
pub use footprint::Footprint;
pub use garden::{DAYS_PER_SEASON, GameBed, GamePlanting, Garden, ROW_MODULE_COLUMNS, SEASON_YEAR};
pub use library::{GameError, Library};
pub use light::{BACK_STRIP, FRONT_STRIP, PanelRow, Shares, Tiles, bed_light, daily_light};
pub use plan::{BedPlan, OFFERS_PER_BED, Offer, Plan, harvest_days_from, plant_count};
pub use sprite::{
    HabitGroup, MIN_WIDTH_SHARE, Mark, Paint, ROOM_M, SPROUT, Shape, SpriteSpec, growth,
    habit_group,
};
pub use verbs::{Outcome, Verb, apply, check, legal_verbs, morning};
pub use water::{balance_options, needs_water, watering_mm};
pub use weather::{DayLine, DayWeather, SeasonWeather};

pub use agv_agro::clock::day_label;
pub use agv_agro::simulation::Standing;
pub use agv_agro::types::{Advice, Crop, OutcomeKind, PlantHabit, SeasonRecord};

#[cfg(not(target_arch = "wasm32"))]
pub use garden::amherst_place;
