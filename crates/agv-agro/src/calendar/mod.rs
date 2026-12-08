//! The crop calendar, the crop half of `src/recommend/calendar.ts`: one crop in one bed, dated
//! from the frost pair, the soil-temperature proxy and the bed's own light, with the harvest from
//! days to maturity or a run of short days, the second autumn sowing, a perennial's extension
//! harvest calendar, and the frost-free calendar that runs on day runs where the record holds no
//! frost. The site-level half, the year circle, the season's anchors, the monthly-normal curve,
//! day runs and degree-days to maturity, is `crate::clock`.
//!
//! Every date is a day of year on the 365-day circle and every comparison a forward distance from
//! the season origin, as in the clock. A day is an `f64` and a month a `u32` from 1 to 12. Each
//! function does the TypeScript's arithmetic in the TypeScript's order, `math_round` standing for
//! `Math.round`, and every note is the TypeScript's sentence word for word

mod crop;
mod notes;
mod types;
mod windows;

pub use crop::{bed_calendar, crop_calendar};
pub use notes::{
    indoor_raising_days, wet_season_note, CALENDAR_PROVENANCE_NOTE, FALL_HARVEST_NO_ROOM_NOTE,
    FROST_FREE_NOTE, SOIL_PROXY_NOTE,
};
pub use types::{
    BedCalendar, CalendarBasis, CalendarFeasibility, CropCalendar, DatedBy, FrostAnchor,
    HarvestWindow, PlantingMethod, PlantingWindow, SeasonShortfall,
};
pub use windows::{
    adequate_light_window, brightest_month, citations_for, crop_months, frost_hardy,
    short_day_harvest_lag, site_maturity_days, succession_days, LightWindow, ShortDayLag,
};
