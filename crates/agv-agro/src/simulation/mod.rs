//! The season simulation, ported from `src/simulation/` and `src/data/economy.ts`: the season
//! itself from `season.ts`, the year it runs on from `year.ts`, the standing after the seasons
//! from `score.ts`, the sentences from `coach.ts` and the money from `economy.ts`, with what they
//! read: the seeded draw, the hidden truth of a folklore claim and the trial comparison from
//! `evidence.ts`, the pest terms from `pests.ts`, and what the ground remembers from
//! `history.ts`. Decision Record 14 is the mode they serve.
//!
//! Each is a plain function of its inputs, as the TypeScript's are. The draw gives the
//! TypeScript's bits, so a garden seeded in the browser replays the same seasons here

mod coach;
mod economy;
mod evidence;
mod history;
mod pests;
mod score;
mod season;
mod year;

pub use crate::text::percent;
pub use coach::{
    advise, approx_kwh, approx_percent, inches, kwh, nearest_five_percent, outcome_label,
    season_line,
};
pub use economy::{
    build_cost_usd_band, crop_mount_cost_usd_per_wdc, currency_of, default_economy_inputs,
    electricity_value, fixed_tilt_baseline_usd_per_wdc, is_currency_code, is_typed_price,
    payback_blocker, payback_of, payback_years_band, per_kwh_of, price_in_use, typed_cost_of,
    CropMountScenario, BUILD_COST_CAVEAT, HOROWITZ_BENCHMARK_CAVEAT, PAYBACK_CAVEAT,
};
pub use evidence::{
    code_of, hidden_truth, measured_effect_like, trial_comparison, unit, TrialComparison,
    TRIALS_TO_REVEAL,
};
pub use history::{history_by_year, seasons_on_bed};
pub use pests::{
    crowding_of, heat_ratio, is_pest_kind, pest_suppression, pest_yield_loss,
    pest_yield_loss_at_full_pressure, untreated_pressure, Crowding, PEST_KINDS,
};
pub use score::{
    ler_words, shortfall_of, standing_of, Shortfall, Standing, FOOD_FLOOR, SEASONS_TO_STAND,
};
pub use season::{
    draw_in_band, outcome_of, refusal, simulate_season, SeasonInput, SeasonResult, TriedRule,
    REMEMBERED,
};
pub use year::{
    choose_year, measured_season_year, typical_year, year_choice_label, SeasonYear, YEAR_CHOICES,
};
