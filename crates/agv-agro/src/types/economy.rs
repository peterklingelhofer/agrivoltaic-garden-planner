//! What a kilowatt-hour costs and what the grower typed about money, from
//! `src/types/economy.ts`.
//!
//! A season report carries the price it valued its electricity at, so the shapes live with the
//! other types. The EIA price is a `Cited` so its caveat travels with the number: EIA publishes
//! what a residential customer pays, and this app has no model of what an exported kilowatt-hour
//! earns. Decision Record 14.2 keeps the economy below the standing, where no score reads it

use serde::{Deserialize, Serialize};

use crate::cited::Cited;

/// The literal `'user'` a figure the grower typed carries as its `sourceId`, the stamp a typed
/// soil pH carries too
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserSourceId {
    User,
}

/// What a kilowatt-hour costs to buy where the garden is, and nothing more
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetailPrice {
    /// US dollars per kWh, converted from the cents per kWh EIA publishes. The TypeScript types it
    /// as a verbatim record, and here it's any `Cited`, as the other narrowed records are
    pub usd_per_kwh: Cited<f64>,
    /// The USPS two-letter code, which is the facet the EIA series is keyed by
    pub state_code: String,
    /// The calendar year the annual average is for, read off the answer and never assumed
    pub year: u32,
    pub source_label: String,
}

/// A tariff the grower typed, in the currency they named. It's the only price a garden outside
/// the EIA's coverage can have, and anyone who knows their own tariff may type it over the state
/// average
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedPrice {
    pub source_id: UserSourceId,
    pub per_kwh: f64,
    /// ISO 4217, three capital letters
    pub currency: String,
}

/// The price a season valued its electricity at: the EIA state average or the grower's own
/// tariff.
///
/// Untagged, as the TypeScript's union is, which tells the two apart by whether `sourceId` is
/// there. The retail shape is tried first, and the two shapes share no key, so an object reads
/// as exactly one of them
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PriceInUse {
    Retail(RetailPrice),
    Typed(TypedPrice),
}

/// What the grower typed the panels cost, installed, in the currency they named
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedCost {
    pub source_id: UserSourceId,
    pub amount: f64,
    pub currency: String,
}

/// Years of electricity until a typed cost is paid back: a point, because the cost is one
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedPayback {
    pub source_id: UserSourceId,
    pub years: f64,
}

/// What the grower has typed about money, persisted with the design. A `None` figure is one
/// nobody typed, and a typed zero counts as nothing typed. The currency covers both figures and
/// is `USD` until changed, which is what the EIA price and the NREL benchmark are in
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyInputs {
    pub per_kwh: Option<f64>,
    pub currency: String,
    pub installed_cost: Option<f64>,
}
