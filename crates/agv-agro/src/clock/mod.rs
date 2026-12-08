//! The calendar arithmetic that needs only a site and a year: the day-of-year circle, day length
//! and the Growing Season Index, the growing window, the season's anchors, the monthly-normal
//! curve, day runs, degree-days to maturity and the frost reading off a bed's sky view factor.
//!
//! Ported from `src/sim/phenology.ts`, `src/sim/growing-window.ts`, `src/recommend/frost.ts`, the
//! site-level half of `src/recommend/calendar.ts` and the helpers they read in
//! `src/data/util.ts` and `src/sim/aggregate.ts`. Each function does the TypeScript's arithmetic
//! in the TypeScript's order, with `f64::acos`, `tan`, `sin` and `cos` for the `Math` calls and
//! the same two-step modulo for the day wrap, so the two agree to the last digit wherever they
//! reach the same math library. A day of year is an `f64`, as the frost curve that feeds the
//! anchors holds one, except in `DayRun`, the `day_runs` predicate and `first_day_of_month`,
//! where every day is whole

mod anchors;
mod frost;
mod phenology;
mod window;
mod year;

pub use anchors::{
    day_runs, first_day_at_or_above, maturity_days_from, monthly_value_on_day, season_anchors,
    season_origin, DayRun, SeasonAnchors, MIN_SEASON_GDD_PER_DAY,
};
pub use frost::{
    frost_reading, shelter_of, FrostReading, FrostShelter, OPEN_SKY_ABOVE, SHELTERED_BELOW,
};
pub use phenology::{
    day_length_hours, growing_season_index, leaf_on_months_for, spencer_declination, GSI_LEAF_ON,
    GSI_PHOTOPERIOD_MAX_H, GSI_PHOTOPERIOD_MIN_H, GSI_TMIN_MAX_C, GSI_TMIN_MIN_C, GSI_VPD_MAX_PA,
    GSI_VPD_MIN_PA, GSI_WINDOW_DAYS,
};
pub use window::growing_window_for;
pub(crate) use year::at;
pub use year::{
    day_label, first_day_of_month, forward_days, math_round, month_of_day, months_in_window,
    signed_days, wrap_day, wrap_day_of_year, DAYS_PER_YEAR, MONTH_LENGTH_DAYS, MONTH_MID_DAY,
    MONTH_NAMES, MONTH_START_DAY,
};
