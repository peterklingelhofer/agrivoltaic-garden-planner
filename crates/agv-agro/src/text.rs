//! Numbers as JavaScript writes them. The sentences this crate builds are the TypeScript's word
//! for word, so a figure inside one has to print as `String(value)` prints it. `toFixed` is
//! `water::to_fixed`

use crate::clock::math_round;

/// `String(value)`, a number as JavaScript writes it into a sentence. Rust's shortest round-trip
/// form gives JavaScript's digits for every value from 1e-6 up to 1e21, and adding 0.0 turns a
/// negative zero into the `0` JavaScript prints. The two part outside that range, where
/// JavaScript switches to an exponent and Rust doesn't, and on the infinities, `Infinity` in
/// JavaScript and `inf` here
pub(crate) fn js_number(value: f64) -> String {
    format!("{}", value + 0.0)
}

/// `${Math.round(value * 100)}%`, a share as a whole percent. `math_round` is `Math.round`, which
/// takes a tie toward positive infinity, so 0.125 prints as 13% and -0.125 as -12%. Public, as
/// `simulation::percent`, so the panel says it the same way: "62%" beside "62 %" is the drift a
/// shared helper ends
pub fn percent(value: f64) -> String {
    format!("{}%", js_number(math_round(value * 100.0)))
}
