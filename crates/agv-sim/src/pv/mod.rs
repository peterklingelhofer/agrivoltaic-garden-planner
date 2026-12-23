//! The photovoltaic chain, ported from `src/sim/pv/`.
//!
//! PVWatts v5 throughout, which is the choice `docs/00-DECISIONS.md` made and the reason every
//! coefficient below is a published default

pub mod chain;
pub mod dc;
pub mod glass;
pub mod grid;
pub mod inverter;
pub mod losses;
pub mod sheds;
pub mod temperature;
