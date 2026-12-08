//! What an array costs to build, what a year of its electricity is worth and how many years of it
//! the build cost comes to, from `src/data/economy.ts`.
//!
//! Decision Record 14.2 keeps this block below the standing, where neither the verdict nor any
//! score reads it. The one priced source is Horowitz et al. 2020, NREL's benchmark of a 500 kWdc
//! system averaged over eight US states in 2020 dollars. Nothing is discounted, converted or
//! projected, because no source gives a rate, and every money figure is a plain `f64` in the
//! currency it was typed or published in

use crate::band::{
    banded, interval, Banded, IntervalKind, UncertaintyContribution, UncertaintySource,
};
use crate::cited::{cited_derived, cited_verbatim, Cited, DataTier};
use crate::types::{
    EconomyInputs, PaybackYears, PriceInUse, RetailPrice, TypedCost, TypedPayback, TypedPrice,
    UserSourceId,
};
use crate::water::to_fixed;

/// The one citation every figure here carries
const HOROWITZ_2020: &str = "horowitz2020-dual-use-capital-costs";

// the caveat's text, written once so the constant and the build-cost caveat built on it share it.
// `concat!` takes only literals, so the text lives in a macro
macro_rules! horowitz_benchmark_caveat {
    () => {
        "It covers installed cost only, in 2020 US dollars, with no financing, operations or revenue. It’s a 500 kW benchmark averaged over eight US states. The smallest system it models is 200 kW, and cost per watt rises as size falls. A garden is smaller than anything on the report’s size curve, so it costs more per watt by an amount the report doesn’t give. The report calls its PV + crop inputs the most uncertain it has"
    };
}

/// What the one priced source measured, carried by every figure below.
///
/// The smallest system Horowitz et al. 2020 models anywhere is 200 kW, and its own size curve has
/// cost per watt rising as size falls, so a garden's few kilowatts sit below the bottom of that
/// curve in the expensive direction, by an amount the report never gives
pub const HOROWITZ_BENCHMARK_CAVEAT: &str = horowitz_benchmark_caveat!();

/// The three PV + crops structures of Figure 3, p. 11, in the report's own words
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropMountScenario {
    Vertical,
    TrackerStilt,
    ReinforcedRegular,
}

const fn usd_per_wdc(scenario: CropMountScenario) -> f64 {
    match scenario {
        CropMountScenario::Vertical => 1.83,
        CropMountScenario::TrackerStilt => 2.09,
        CropMountScenario::ReinforcedRegular => 2.33,
    }
}

/// `CROP_MOUNT_COST_USD_PER_WDC`: dollars per watt DC, quoted, as a function because a cited
/// record holds strings.
///
/// Tier B is what this codebase gives a national-lab engineering benchmark used as published, as
/// the PVWatts default loss stack carries it. The premium over the bare-ground baseline is
/// structural balance of system and installation labor. Modules, inverters and soft costs barely
/// move between the three
pub fn crop_mount_cost_usd_per_wdc(scenario: CropMountScenario) -> Cited<f64> {
    cited_verbatim(
        usd_per_wdc(scenario),
        DataTier::B,
        &[HOROWITZ_2020],
        Some(HOROWITZ_BENCHMARK_CAVEAT),
    )
}

/// `FIXED_TILT_BASELINE_USD_PER_WDC`, the bare-ground fixed-tilt row of the same figure, carried
/// for reference and used by nothing. It's what the three above are a premium over, and the only
/// way a reader can see that the crop-mount band is a $0.30 to $0.80 per watt adder
pub fn fixed_tilt_baseline_usd_per_wdc() -> Cited<f64> {
    cited_verbatim(
        1.53,
        DataTier::B,
        &[HOROWITZ_2020],
        Some(HOROWITZ_BENCHMARK_CAVEAT),
    )
}

const WATTS_PER_KILOWATT: f64 = 1000.0;

const CHEAPEST_USD_PER_WDC: f64 = usd_per_wdc(CropMountScenario::Vertical);
const DEAREST_USD_PER_WDC: f64 = usd_per_wdc(CropMountScenario::ReinforcedRegular);

/// The benchmark's caveat with the one a build cost adds: a US benchmark priced anywhere
pub const BUILD_COST_CAVEAT: &str = concat!(
    horowitz_benchmark_caveat!(),
    ". A US benchmark is applied wherever the array is, with nothing to show it holds outside the US"
);

/// What an array like this one cost to build, as a range across all three crop-mount structures.
///
/// A band, because picking one of the three from the array's clearance height and tracker mode
/// would be a modeling choice nothing here has measured. The width is the open question, so it's
/// shown
pub fn build_cost_usd_band(nameplate_dc_kw: f64) -> Cited<Banded> {
    let watts = nameplate_dc_kw * WATTS_PER_KILOWATT;
    let low = watts * CHEAPEST_USD_PER_WDC;
    let high = watts * DEAREST_USD_PER_WDC;
    let contribution = UncertaintyContribution {
        source: UncertaintySource::MountStructure,
        half_width_fraction: (high - low).abs() / 2.0 / f64::max((high + low).abs() / 2.0, 1.0),
        note: format!(
            "The three PV + crops structures are ${}, ${} and ${} per watt DC, and nothing in this app decides which one a garden array is",
            to_fixed(CHEAPEST_USD_PER_WDC, 2),
            to_fixed(usd_per_wdc(CropMountScenario::TrackerStilt), 2),
            to_fixed(DEAREST_USD_PER_WDC, 2),
        ),
    };
    cited_derived(
        banded(
            interval(low, high),
            0.8,
            IntervalKind::Range,
            UncertaintySource::MountStructure,
            vec![contribution],
        ),
        DataTier::B,
        &[HOROWITZ_2020],
        &format!(
            "{} kW DC times {} watts per kilowatt, times ${} and ${} per watt DC for the two ends",
            to_fixed(nameplate_dc_kw, 2),
            WATTS_PER_KILOWATT,
            to_fixed(CHEAPEST_USD_PER_WDC, 2),
            to_fixed(DEAREST_USD_PER_WDC, 2),
        ),
        Some(BUILD_COST_CAVEAT),
    )
}

/// `DEFAULT_ECONOMY_INPUTS`: nothing typed, and the currency the two sources on file are in. A
/// function, since the currency is a `String`
pub fn default_economy_inputs() -> EconomyInputs {
    EconomyInputs {
        per_kwh: None,
        currency: "USD".to_owned(),
        installed_cost: None,
    }
}

/// ISO 4217, three capital letters, which is all the runtime's formatter is promised to accept:
/// the TypeScript's `CURRENCY_CODE`, `/^[A-Z]{3}$/`
pub fn is_currency_code(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase())
}

/// Whether the grower typed this price, which the TypeScript reads as `'sourceId' in price`
pub fn is_typed_price(price: &PriceInUse) -> bool {
    matches!(price, PriceInUse::Typed(_))
}

pub fn per_kwh_of(price: &PriceInUse) -> f64 {
    match price {
        PriceInUse::Typed(typed) => typed.per_kwh,
        PriceInUse::Retail(retail) => *retail.usd_per_kwh.value(),
    }
}

/// The EIA series is in US dollars. A typed tariff is in whatever the grower named
pub fn currency_of(price: &PriceInUse) -> &str {
    match price {
        PriceInUse::Typed(typed) => &typed.currency,
        PriceInUse::Retail(_) => "USD",
    }
}

/// The price a season values its electricity at: the typed tariff when there's one, otherwise
/// the EIA state average, otherwise nothing. A typed zero is nothing typed, so a cleared field
/// falls back to the state average
pub fn price_in_use(typed: &EconomyInputs, retail: Option<&RetailPrice>) -> Option<PriceInUse> {
    match typed.per_kwh {
        Some(per_kwh) if per_kwh > 0.0 => Some(PriceInUse::Typed(TypedPrice {
            source_id: UserSourceId::User,
            per_kwh,
            currency: typed.currency.clone(),
        })),
        _ => retail.cloned().map(PriceInUse::Retail),
    }
}

/// The cost the grower typed, or `None`. A typed zero is nothing typed, as with the price
pub fn typed_cost_of(typed: &EconomyInputs) -> Option<TypedCost> {
    match typed.installed_cost {
        Some(amount) if amount > 0.0 => Some(TypedCost {
            source_id: UserSourceId::User,
            amount,
            currency: typed.currency.clone(),
        }),
        _ => None,
    }
}

/// A year's generation valued at what that electricity would have cost to buy, in the price's
/// currency. A plain number, because the caller holds the price it came from, and the caveat that
/// matters, that a kilowatt-hour bought isn't a kilowatt-hour exported, belongs on the price
pub fn electricity_value(energy_kwh: f64, price: &PriceInUse) -> f64 {
    energy_kwh * per_kwh_of(price)
}

/// A year that earned nothing has no payback, and dividing by it would be an infinity to
/// special-case
fn earned(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value > 0.0)
}

pub const PAYBACK_CAVEAT: &str = "Simple payback: no discount rate, no panel degradation and no operations cost are applied, because no cited source gives any of the three. It uses this year’s electricity price for every year. It doesn’t count the ground the array needed";

/// A record's citations, which `Cited` holds in every provenance and offers no accessor for
fn citations_of<T>(record: &Cited<T>) -> &[String] {
    match record {
        Cited::Verbatim { citations, .. }
        | Cited::Derived { citations, .. }
        | Cited::Inferred { citations, .. }
        | Cited::Computed { citations, .. }
        | Cited::Unsourced { citations, .. } => citations,
    }
}

/// How many years of electricity at this year's rate the build cost is worth.
///
/// `None` when the year earned nothing: a garden with no priced region, no array or no sun has no
/// payback. The band's contributions ride through unchanged, because dividing both ends by one
/// number leaves the fractional half-width where it was
pub fn payback_years_band(cost: &Cited<Banded>, value_usd: f64) -> Option<Cited<Banded>> {
    earned(Some(value_usd))?;
    let band = cost.value();
    let years = interval(
        band.interval.lower / value_usd,
        band.interval.upper / value_usd,
    );
    let citations: Vec<&str> = citations_of(cost).iter().map(String::as_str).collect();
    Some(cited_derived(
        banded(
            years,
            band.confidence,
            band.interval_kind,
            band.dominant_source,
            band.contributions.clone(),
        ),
        DataTier::B,
        &citations,
        &format!(
            "The build-cost band divided by ${} of electricity in one year",
            to_fixed(value_usd, 2)
        ),
        Some(PAYBACK_CAVEAT),
    ))
}

/// The payback a season is entitled to: the typed cost over the year's value when one was typed,
/// the benchmark band over it otherwise, and `None` where the cost and the value are in different
/// currencies. The benchmark is in US dollars, so a tariff in anything else has no payback until
/// the panels' cost is typed in that currency, which `payback_blocker` says
pub fn payback_of(
    build_cost_usd: Option<&Cited<Banded>>,
    installed_cost: Option<&TypedCost>,
    value: Option<f64>,
    price: Option<&PriceInUse>,
) -> Option<PaybackYears> {
    let price = price?;
    let value = earned(value)?;
    let currency = currency_of(price);
    if let Some(installed) = installed_cost {
        return (installed.currency == currency).then(|| {
            PaybackYears::Typed(TypedPayback {
                source_id: UserSourceId::User,
                years: installed.amount / value,
            })
        });
    }
    if currency != "USD" {
        return None;
    }
    payback_years_band(build_cost_usd?, value).map(PaybackYears::Benchmark)
}

/// Why a valued year has no payback, in one sentence, or `None` when it has one or has no value
/// to pay anything back with. The two branches are the two currency mismatches `payback_of`
/// refuses
pub fn payback_blocker(
    installed_cost: Option<&TypedCost>,
    value: Option<f64>,
    price: Option<&PriceInUse>,
) -> Option<String> {
    let price = price?;
    earned(value)?;
    let currency = currency_of(price);
    match installed_cost {
        None => (currency != "USD").then(|| {
            format!(
                "Payback needs the panels' cost typed in {currency}, since the benchmark on file is in US dollars."
            )
        }),
        Some(installed) => (installed.currency != currency).then(|| {
            format!(
                "Payback needs the electricity price typed in {}, since the price on file is in US dollars.",
                installed.currency
            )
        }),
    }
}
