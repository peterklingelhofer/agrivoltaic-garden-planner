//! Numbers as JavaScript writes them. The sentences this crate builds are the TypeScript's word
//! for word, so a figure inside one has to print as `String(value)` or `value.toFixed(digits)`
//! prints it

use crate::clock::math_round;

/// `String(value)`, a number as JavaScript writes it into a sentence. Rust's shortest round-trip
/// form gives JavaScript's digits for every value from 1e-6 up to 1e21, and adding 0.0 turns a
/// negative zero into the `0` JavaScript prints. The two part outside that range, where
/// JavaScript switches to an exponent and Rust doesn't, and on the infinities, `Infinity` in
/// JavaScript and `inf` here
pub(crate) fn js_number(value: f64) -> String {
    format!("{}", value + 0.0)
}

/// JavaScript's `value.toFixed(digits)`, for the sentences this crate writes. Both round the
/// double's exact value and differ only on an exact tie, which `toFixed` takes away from zero and
/// Rust's `{:.N}` takes to the even neighbor: 652.5 prints as 653 in JavaScript and as 652 from
/// `{:.0}` alone, and 0.125 to two places as 0.13 against 0.12. A double sits on a tie only when
/// the value times 2 to the `digits` has a fractional part of exactly one half. That product is
/// exact, since it only moves the exponent, and the next double away from zero rounds the tie as
/// JavaScript does. Adding 0.0 turns a negative zero into the `0` JavaScript prints, and a value
/// just below zero keeps its sign, as `(-0.4).toFixed(0)` prints `-0`
pub(crate) fn to_fixed(value: f64, digits: usize) -> String {
    let scaled = value * 2f64.powi(digits as i32);
    let stepped = if scaled.fract().abs() == 0.5 {
        if value > 0.0 {
            value.next_up()
        } else {
            value.next_down()
        }
    } else {
        value
    };
    format!("{:.digits$}", stepped + 0.0)
}

/// `${Math.round(value * 100)}%`, a share as a whole percent. `math_round` is `Math.round`, which
/// takes a tie toward positive infinity, so 0.125 prints as 13% and -0.125 as -12%. Public, as
/// `simulation::percent`, so the panel says it the same way: "62%" beside "62 %" is the drift a
/// shared helper ends
pub fn percent(value: f64) -> String {
    format!("{}%", js_number(math_round(value * 100.0)))
}
