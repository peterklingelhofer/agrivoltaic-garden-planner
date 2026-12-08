//! The day-of-year circle and the month tables, from `src/data/util.ts`, `src/sim/aggregate.ts`
//! and the head of `src/recommend/calendar.ts`.
//!
//! The year has 365 days and no leap day. A day of year runs 1 to 365, a day index 0 to 364, and
//! a month 1 to 12 unless its name says it counts from 0. Every date is a point on the circle and
//! every comparison is a forward distance around it, because a southern-hemisphere season runs
//! from about day 270 to day 110 and would invert every `<` written on raw day numbers

use crate::types::GrowingWindow;

pub const DAYS_PER_YEAR: u32 = 365;

/// `DAYS_PER_YEAR` as the float the circle arithmetic runs in
pub(super) const YEAR_DAYS: f64 = DAYS_PER_YEAR as f64;

/// The zero-based day index each month starts on
pub const MONTH_START_DAY: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

/// One table for the TypeScript's two: `MONTH_LENGTH_DAYS` in `src/data/util.ts` and
/// `DAYS_PER_MONTH` in `src/sim/aggregate.ts`
pub const MONTH_LENGTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// Each month's midpoint on the day-index scale, so monthly normals interpolate into a smooth
/// curve. A month with an odd length puts it on a half day, so January's is 15.5
pub const MONTH_MID_DAY: [f64; 12] = {
    let mut middles = [0.0; 12];
    let mut month = 0;
    while month < 12 {
        middles[month] = MONTH_START_DAY[month] as f64 + MONTH_LENGTH_DAYS[month] as f64 / 2.0;
        month += 1;
    }
    middles
};

pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `at` from `src/data/util.ts`: the value at `index`, or 0 past the end, where the TypeScript
/// reads `undefined ?? 0`. An `f32` widens exactly, as a `Float32Array` element does when read
pub(crate) fn at<T: Copy + Into<f64>>(values: &[T], index: usize) -> f64 {
    values.get(index).copied().map_or(0.0, Into::into)
}

/// JavaScript's `Math.round`: the nearest whole number, with a tie going toward positive
/// infinity. `f64::round` takes a tie away from zero, so the two part on a negative half such as
/// -2.5. The tie test is exact, since `value - floor` is exact for every finite double except one
/// between -0.5 and 0, where rounding can't take it below 0.5. The one difference left is the
/// sign of the zero such a value rounds to, which no caller here can see
pub fn math_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `wrapDay` from `src/data/util.ts`: the day on the 365-day circle without rounding, through
/// JavaScript's `%`, which `f64`'s `%` is. `wrap_day_of_year` below rounds first
pub fn wrap_day(day: f64) -> f64 {
    ((day - 1.0) % f64::from(DAYS_PER_YEAR)) + 1.0
}

/// The day of year a day number lands on, 1 to 365, after rounding it to a whole day the way
/// `Math.round` does. A NaN stays NaN, as it does in `wrapDayOfYear`
pub fn wrap_day_of_year(day: f64) -> f64 {
    (((math_round(day) - 1.0) % YEAR_DAYS + YEAR_DAYS) % YEAR_DAYS) + 1.0
}

/// How many days forward from `from` to `to` around the circle, at least 0 and under 365. The
/// two-step modulo keeps the answer non-negative for a pair that wraps past December
pub fn forward_days(from: f64, to: f64) -> f64 {
    ((to - from) % YEAR_DAYS + YEAR_DAYS) % YEAR_DAYS
}

/// The shorter way around: the forward distance where that's at most half a year, the backward
/// one, negative, where it's longer
pub fn signed_days(from: f64, to: f64) -> f64 {
    let forward = forward_days(from, to);
    if forward > YEAR_DAYS / 2.0 {
        forward - YEAR_DAYS
    } else {
        forward
    }
}

/// The day of year a month (1 to 12) starts on. A month outside that range reads its start as 0,
/// as `at` does, so it gives day 1
pub fn first_day_of_month(month: u32) -> u32 {
    month
        .checked_sub(1)
        .and_then(|index| MONTH_START_DAY.get(index as usize))
        .copied()
        .unwrap_or(0)
        + 1
}

/// The month (1 to 12) a zero-based day index falls in. A day before the year reads January and
/// one past it December.
///
/// One function for the TypeScript's two: `monthOfDay` in `src/data/util.ts` and the private
/// `monthOfDay` in `src/sim/growing-window.ts`. They agree on every number and part only on NaN,
/// which util's reads as January and growing-window's as December. This reads January, as util's
/// does, and no frost day that crosses the boundary as JSON can be NaN
pub fn month_of_day(day_index: f64) -> u32 {
    MONTH_START_DAY
        .iter()
        .rposition(|&start| day_index >= f64::from(start))
        .map_or(1, |index| index as u32 + 1)
}

/// The zero-based months a window covers, from its start to its end and past December where the
/// start comes after the end. `monthsInWindow` in `src/sim/aggregate.ts`, which holds each end to
/// 1 to 12 first. `monthsInWindow(start, end)` in `src/data/util.ts` lists the same months
/// counted from 1, for a window whose ends are already in that range
pub fn months_in_window(window: GrowingWindow) -> Vec<u32> {
    let start = window.start_month.clamp(1, 12);
    let end = window.end_month.clamp(1, 12);
    let mut months = Vec::new();
    let mut month = start;
    loop {
        months.push(month - 1);
        if month == end {
            return months;
        }
        month = month % 12 + 1;
    }
}

/// A day of the year the way a gardener reads it, "Dec 27", from `dayLabel` in
/// `src/data/util.ts`. It carries no year, so there's no date to build it from, only the month
/// tables
pub fn day_label(day: f64) -> String {
    let clamped = clamp_day_of_year(day);
    let month = month_of_day(f64::from(clamped - 1)) as usize;
    let date = clamped - MONTH_START_DAY[month - 1];
    format!("{} {date}", &MONTH_NAMES[month - 1][..3])
}

/// `clampDayOfYear` in `src/data/util.ts`: rounded as `Math.round` rounds, a 0 or a NaN read as
/// day 1, and held to 1 to 365
fn clamp_day_of_year(day: f64) -> u32 {
    let rounded = math_round(day);
    let rounded = if rounded == 0.0 || rounded.is_nan() {
        1.0
    } else {
        rounded
    };
    rounded.clamp(1.0, YEAR_DAYS) as u32
}
