//! The shade response held to Laub et al. 2022 Table S2, Decision Records 6 and 7, and the
//! TypeScript tests it was ported with.
//!
//! Every expected figure below is a published one or a property the model fixes. Whether the Rust
//! and the TypeScript agree to the last digit is the separate claim the parity test makes, so a
//! comparison here allows for `log10` and `10^x` rounding wherever a value passes through them

use std::collections::HashSet;

use agv_agro::shade_response::land_equivalent_ratio_intervals;
use agv_agro::{
    banded, cited_derived, crop_response_contribution, estimate_yield, interpolate_laub_anchors,
    interval, land_equivalent_ratio, laub_central_relative_yield, laub_curve, laub_relative_yield,
    laub_study_count, seasonal_par_claim, Banded, Cited, DataTier, Interpolated, Interval,
    IntervalKind, LandEquivalentRatio, LaubAnchor, LaubCropGroup, LaubCurve,
    UncertaintyContribution, UncertaintySource, YieldCaveat, YieldCaveatCode, YieldEstimate,
    SEASONAL_PAR_HALF_WIDTH, WEAK_EVIDENCE_STUDY_COUNT,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

const ALL_GROUPS: [LaubCropGroup; 9] = [
    LaubCropGroup::Berries,
    LaubCropGroup::Fruits,
    LaubCropGroup::FruityVegetables,
    LaubCropGroup::Forages,
    LaubCropGroup::LeafyVegetables,
    LaubCropGroup::TubersRootCrops,
    LaubCropGroup::C3Cereals,
    LaubCropGroup::GrainLegumes,
    LaubCropGroup::CornC4,
];

/// Far below a published figure's last digit, far above what `log10` and `10^x` add
const ROUNDING: f64 = 1e-12;

/// The authors' own caveat, quoted in the Table S2 JSON
const AUTHOR_CAVEAT: &str = "uncertainties due to random plot scale effects are large, while at country or continental scales the mean response to shading, represented by the confidence intervals, is the more valid estimator.";

fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is more than {tolerance} from {expected}"
    );
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<&str> = value
        .as_object()
        .expect("a JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

fn assert_writes<T: Serialize + std::fmt::Debug>(value: T, name: &str) {
    assert_eq!(
        serde_json::to_value(&value).expect("serializes"),
        name,
        "{value:?}"
    );
}

fn round_trip<T: Serialize + DeserializeOwned>(value: &T) -> T {
    serde_json::from_value(serde_json::to_value(value).expect("serializes")).expect("deserializes")
}

/// An electricity partial unlike any crop band, so a total that leaked into it would show
fn electricity() -> Banded {
    banded(
        interval(0.7, 0.55),
        0.9,
        IntervalKind::Range,
        UncertaintySource::OpticalGeometry,
        vec![UncertaintyContribution {
            source: UncertaintySource::OpticalGeometry,
            half_width_fraction: 0.12,
            note: "the electricity term".to_owned(),
        }],
    )
}

/// Kale in two beds and beans in one
fn plot() -> Vec<YieldEstimate> {
    let leafy = laub_curve(LaubCropGroup::LeafyVegetables, None);
    let legumes = laub_curve(LaubCropGroup::GrainLegumes, None);
    vec![
        estimate_yield("kale", "bed-a", &leafy, 0.2, 0.0, false, &[], None),
        estimate_yield("bean", "bed-a", &legumes, 0.1, 0.1, false, &[], None),
        estimate_yield("kale", "bed-b", &leafy, 0.45, 0.2, false, &[], None),
    ]
}

/// Table S2's berries row at 30% RSR: 116.1% predicted, 92.2% to 146.3% at 95% confidence. The
/// anchor is the published percentage over 100 and nothing else, so it's exact
#[test]
fn berries_at_thirty_percent_reads_table_s2() {
    let curve = laub_curve(LaubCropGroup::Berries, None);
    let anchor = curve.anchors.value()[5];
    assert_eq!(anchor.rsr, 0.3);
    assert_eq!(anchor.relative_yield, 116.1 / 100.0);
    assert_eq!(anchor.ci_low, 92.2 / 100.0);
    assert_eq!(anchor.ci_high, 146.3 / 100.0);
    let read = interpolate_laub_anchors(curve.anchors.value(), 0.30);
    assert_close(read.value, 1.161, ROUNDING);
    assert_close(read.low, 0.922, ROUNDING);
    assert_close(read.high, 1.463, ROUNDING);
}

/// Corn falls from the first tabulated level, so there's no peak to report
#[test]
fn corn_starts_below_full_yield_and_has_no_peak() {
    let corn = laub_curve(LaubCropGroup::CornC4, None);
    let first = corn.anchors.value()[0];
    assert_eq!(first.rsr, 0.05);
    assert!(first.relative_yield < 1.0);
    assert!(laub_central_relative_yield(&corn, 0.05, true) < 1.0);
    assert_eq!(corn.peak_rsr, None);
}

/// Bell pepper, sweet pepper and squash, with no tomato among them (Decision Record 6)
#[test]
fn fruity_vegetables_rest_on_three_studies() {
    assert_eq!(
        laub_curve(LaubCropGroup::FruityVegetables, None).study_count,
        3
    );
    assert_eq!(laub_study_count(LaubCropGroup::FruityVegetables), 3);
}

#[test]
fn all_nine_groups_parse_with_eighteen_anchors_from_five_to_ninety_percent() {
    for group in ALL_GROUPS {
        let curve = laub_curve(group, None);
        let anchors = curve.anchors.value();
        assert_eq!(anchors.len(), 18, "{group:?}");
        assert_eq!(anchors[0].rsr, 0.05, "{group:?}");
        assert_eq!(anchors[17].rsr, 0.9, "{group:?}");
        assert!(anchors.windows(2).all(|pair| pair[0].rsr < pair[1].rsr));
        assert_eq!(curve.study_count, laub_study_count(group));
    }
}

/// Decision Record 6 quotes every group at 40% RSR, which ties each group to its own row of the
/// JSON
#[test]
fn each_group_reads_its_own_row_at_forty_percent() {
    let published = [
        (LaubCropGroup::Berries, 114.1),
        (LaubCropGroup::Fruits, 113.3),
        (LaubCropGroup::FruityVegetables, 102.5),
        (LaubCropGroup::Forages, 93.2),
        (LaubCropGroup::LeafyVegetables, 85.8),
        (LaubCropGroup::C3Cereals, 61.9),
        (LaubCropGroup::TubersRootCrops, 60.8),
        (LaubCropGroup::GrainLegumes, 50.4),
        (LaubCropGroup::CornC4, 45.3),
    ];
    for (group, percent) in published {
        let curve = laub_curve(group, None);
        let anchor = curve.anchors.value()[7];
        assert_eq!(anchor.rsr, 0.4, "{group:?}");
        assert_eq!(anchor.relative_yield, percent / 100.0, "{group:?}");
    }
}

/// Decision Record 6's peaks. The JSON's own `benefitOptimumRsrPercent` disagrees for fruits (25)
/// and leafy vegetables (none), and the curve never reads it
#[test]
fn the_peak_is_the_highest_prediction_and_never_the_first_level() {
    let published = [
        (LaubCropGroup::Berries, Some(0.30)),
        (LaubCropGroup::Fruits, Some(0.30)),
        (LaubCropGroup::FruityVegetables, Some(0.20)),
        (LaubCropGroup::Forages, Some(0.15)),
        (LaubCropGroup::LeafyVegetables, Some(0.10)),
        (LaubCropGroup::C3Cereals, None),
        (LaubCropGroup::TubersRootCrops, None),
        (LaubCropGroup::GrainLegumes, None),
        (LaubCropGroup::CornC4, None),
    ];
    for (group, peak) in published {
        assert_eq!(laub_curve(group, None).peak_rsr, peak, "{group:?}");
    }
}

#[test]
fn interpolation_at_an_anchor_returns_the_anchor() {
    for group in ALL_GROUPS {
        let curve = laub_curve(group, None);
        for anchor in curve.anchors.value() {
            let read = interpolate_laub_anchors(curve.anchors.value(), anchor.rsr);
            assert_close(read.value, anchor.relative_yield, ROUNDING);
            assert_close(read.low, anchor.ci_low, ROUNDING);
            assert_close(read.high, anchor.ci_high, ROUNDING);
        }
    }
}

/// The regression is forced through the origin, so no shade is full yield with no width
/// (Decision Record 6)
#[test]
fn interpolation_at_no_shade_is_full_yield() {
    let full = Interpolated {
        value: 1.0,
        low: 1.0,
        high: 1.0,
    };
    for group in ALL_GROUPS {
        let curve = laub_curve(group, None);
        assert_eq!(
            interpolate_laub_anchors(curve.anchors.value(), 0.0),
            full,
            "{group:?}"
        );
    }
}

/// The bounds are symmetric on the log10 scale, so halfway between two anchors is the geometric
/// mean of their values (Decision Record 7). The origin counts as the first anchor
#[test]
fn midway_between_two_anchors_is_their_geometric_mean() {
    let origin = LaubAnchor {
        rsr: 0.0,
        relative_yield: 1.0,
        ci_low: 1.0,
        ci_high: 1.0,
    };
    for group in ALL_GROUPS {
        let curve = laub_curve(group, None);
        let anchors = curve.anchors.value();
        let points: Vec<LaubAnchor> = std::iter::once(origin)
            .chain(anchors.iter().copied())
            .collect();
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let read = interpolate_laub_anchors(anchors, (a.rsr + b.rsr) / 2.0);
            assert_close(
                read.value,
                (a.relative_yield * b.relative_yield).sqrt(),
                ROUNDING,
            );
            assert_close(read.low, (a.ci_low * b.ci_low).sqrt(), ROUNDING);
            assert_close(read.high, (a.ci_high * b.ci_high).sqrt(), ROUNDING);
        }
    }
}

/// Table S2 stops at 90% RSR, and the curve holds its last row past it
#[test]
fn past_the_last_anchor_the_curve_holds_it() {
    for group in ALL_GROUPS {
        let curve = laub_curve(group, None);
        let last = curve.anchors.value()[17];
        let held = Interpolated {
            value: last.relative_yield,
            low: last.ci_low,
            high: last.ci_high,
        };
        for rsr in [0.9, 0.95, 1.0] {
            assert_eq!(interpolate_laub_anchors(curve.anchors.value(), rsr), held);
        }
    }
}

/// Berries at 30% RSR predict a 16% gain. A site that isn't water-limited gets full yield at most,
/// and a water-limited one gets the published figure and bounds (Decision Record 6)
#[test]
fn berries_at_thirty_percent_gain_only_where_the_site_is_water_limited() {
    let berries = laub_curve(LaubCropGroup::Berries, None);
    let temperate = laub_relative_yield(&berries, 0.3, false);
    assert_eq!(temperate.interval.upper, 1.0);
    assert_close(temperate.interval.lower, 0.922, ROUNDING);
    assert_eq!(laub_central_relative_yield(&berries, 0.3, false), 1.0);

    let dryland = laub_relative_yield(&berries, 0.3, true);
    assert_close(
        laub_central_relative_yield(&berries, 0.3, true),
        1.161,
        ROUNDING,
    );
    assert_close(dryland.interval.upper, 1.463, ROUNDING);
    assert_close(dryland.interval.lower, 0.922, ROUNDING);
}

/// Every term is listed with its own share, and the dominant one is the one that moves the band
/// most. Laub et al. 2022's curve holds no spacing term, so a crowded planting's loss shows up as
/// the crowding term
mod the_yield_band_names_its_terms {
    use super::*;

    fn estimate_at(rsr: f64, crowding_penalty: f64, water_limited: bool) -> Banded {
        estimate_yield(
            "test-crop",
            "test-bed",
            &laub_curve(LaubCropGroup::LeafyVegetables, None),
            rsr,
            crowding_penalty,
            water_limited,
            &[],
            None,
        )
        .relative_yield
    }

    fn crowding_term(band: &Banded) -> &UncertaintyContribution {
        band.contributions
            .iter()
            .find(|term| term.source == UncertaintySource::Crowding)
            .expect("a crowding term")
    }

    #[test]
    fn lists_crowding_as_its_own_term_with_the_share_it_takes() {
        let band = estimate_at(0.01, 0.37, false);
        assert_close(crowding_term(&band).half_width_fraction, 0.37, 5e-7);
        let sources: Vec<UncertaintySource> =
            band.contributions.iter().map(|term| term.source).collect();
        assert_eq!(
            sources,
            [
                UncertaintySource::CropResponse,
                UncertaintySource::SeasonalPar,
                UncertaintySource::Crowding,
            ]
        );
        assert_eq!(band.dominant_source, UncertaintySource::Crowding);
    }

    #[test]
    fn reads_at_or_near_full_yield_at_1_percent_shade_with_no_crowding_capped_at_100_percent() {
        let band = estimate_at(0.01, 0.0, false);
        assert_eq!(band.interval.upper, 1.0);
        assert!(band.interval.lower > 0.85);
        // the published interval is a hair wide there, so the PAR allowance is what moves the band
        assert_eq!(band.dominant_source, UncertaintySource::SeasonalPar);
        assert_eq!(crowding_term(&band).half_width_fraction, 0.0);
    }

    #[test]
    fn attributes_deep_shade_to_the_published_curve_whose_interval_is_widest_there() {
        let band = estimate_at(0.4, 0.0, false);
        assert_eq!(band.dominant_source, UncertaintySource::CropResponse);
        assert_eq!(band.confidence, 0.95);
        assert_eq!(band.interval_kind, IntervalKind::Confidence);
    }

    #[test]
    fn withholds_the_gain_only_where_the_site_isnt_water_limited() {
        assert!(estimate_at(0.01, 0.0, true).interval.upper > 1.0);
        assert_eq!(estimate_at(0.01, 0.0, false).interval.upper, 1.0);
    }
}

/// The kilogram band is the relative band times the crop's full-sun yield, lower by lower and upper
/// by upper, read as a range. Its terms are the relative band's and the full-sun spread, the term
/// named is the widest of them, and a crop with no full-sun yield gets no kilogram band at all
mod the_kilogram_band {
    use super::*;

    /// A full-sun yield as `expandRow` writes one: derived, Tier B, two works behind it
    fn full_sun(lower: f64, upper: f64) -> Cited<Interval> {
        cited_derived(
            interval(lower, upper),
            DataTier::B,
            &["fixture-guide-a", "fixture-guide-b"],
            "Two guidance figures converted by the spacing or the area each source gives",
            Some("A full-sun yield from published guidance tables"),
        )
    }

    fn kale(full_sun: Option<&Cited<Interval>>) -> YieldEstimate {
        estimate_yield(
            "kale",
            "bed-a",
            &laub_curve(LaubCropGroup::LeafyVegetables, None),
            0.3,
            0.1,
            false,
            &[],
            full_sun,
        )
    }

    fn full_sun_term(band: &Banded) -> &UncertaintyContribution {
        band.contributions
            .iter()
            .find(|term| term.source == UncertaintySource::FullSunYield)
            .expect("a full-sun term")
    }

    #[test]
    fn is_the_relative_band_times_the_full_sun_yield_end_by_end() {
        let record = full_sun(3.0, 6.0);
        let estimate = kale(Some(&record));
        let relative = estimate.relative_yield.clone();
        let Some(absolute) = estimate.absolute_yield_kg_per_m2_season.clone() else {
            panic!("a crop with a full-sun yield has a kilogram band")
        };
        assert_eq!(absolute.interval.lower, relative.interval.lower * 3.0);
        assert_eq!(absolute.interval.upper, relative.interval.upper * 6.0);
        assert_eq!(absolute.interval_kind, IntervalKind::Range);
        assert_eq!(absolute.confidence, relative.confidence);
        // the relative band's own terms, then the full-sun spread, (6 - 3) / (6 + 3)
        assert_eq!(
            absolute.contributions[..relative.contributions.len()],
            relative.contributions[..]
        );
        assert_eq!(
            absolute.contributions.len(),
            relative.contributions.len() + 1
        );
        assert_close(
            full_sun_term(&absolute).half_width_fraction,
            1.0 / 3.0,
            ROUNDING,
        );
        assert_eq!(
            full_sun_term(&absolute).note,
            "The spread of the crop's published full-sun yields, lowest to highest, from 2 Tier B sources"
        );
        // the relative band is the one an estimate with no full-sun yield gives
        assert_eq!(relative, kale(None).relative_yield);
        let last = estimate.caveats.last().expect("a caveat");
        assert_eq!(last.code, YieldCaveatCode::FullSunYieldSource);
        assert_eq!(
            last.message,
            "Full-sun yield from 2 Tier B sources, converted by the spacing or the area each gives"
        );
        // the caveat counts the works, so one survey's figure reads as one source
        let survey = cited_derived(
            interval(1.0, 1.4),
            DataTier::A,
            &["fixture-survey"],
            "Three years of one survey's yields converted by its area",
            None,
        );
        let one = kale(Some(&survey));
        assert_eq!(
            one.caveats.last().map(|caveat| caveat.message.as_str()),
            Some("Full-sun yield from 1 Tier A source, converted by the spacing or the area it gives")
        );
        assert_eq!(round_trip::<YieldEstimate>(&estimate), estimate);
        let written = serde_json::to_value(&estimate).expect("serializes");
        assert_keys(
            &written["absoluteYieldKgPerM2Season"],
            &[
                "interval",
                "confidence",
                "intervalKind",
                "dominantSource",
                "contributions",
            ],
        );
        assert_eq!(
            written["absoluteYieldKgPerM2Season"]["intervalKind"],
            "range"
        );
    }

    #[test]
    fn names_the_full_sun_spread_once_it_is_the_widest_term() {
        let narrow = kale(Some(&full_sun(4.9, 5.1)))
            .absolute_yield_kg_per_m2_season
            .expect("a kilogram band");
        let widest_relative = kale(None)
            .relative_yield
            .contributions
            .iter()
            .fold(None::<&UncertaintyContribution>, |best, term| match best {
                Some(best) if best.half_width_fraction >= term.half_width_fraction => Some(best),
                _ => Some(term),
            })
            .map(|term| term.source)
            .expect("a relative term");
        assert!(full_sun_term(&narrow).half_width_fraction < 0.1);
        assert_eq!(narrow.dominant_source, widest_relative);
        assert_ne!(narrow.dominant_source, UncertaintySource::FullSunYield);

        let wide = kale(Some(&full_sun(1.0, 9.0)))
            .absolute_yield_kg_per_m2_season
            .expect("a kilogram band");
        assert_eq!(wide.dominant_source, UncertaintySource::FullSunYield);
    }

    #[test]
    fn stays_none_for_a_crop_with_no_full_sun_yield() {
        let estimate = kale(None);
        assert_eq!(estimate.absolute_yield_kg_per_m2_season, None);
        assert!(estimate
            .caveats
            .iter()
            .all(|caveat| caveat.code != YieldCaveatCode::FullSunYieldSource));
    }
}

/// Ties go to the crop response, then to PAR. A crowding penalty equal to the PAR allowance moves
/// the band exactly as far, and the band still reads as the allowance
#[test]
fn a_tie_between_the_par_allowance_and_crowding_goes_to_par() {
    let band = estimate_yield(
        "test-crop",
        "test-bed",
        &laub_curve(LaubCropGroup::LeafyVegetables, None),
        0.01,
        SEASONAL_PAR_HALF_WIDTH,
        false,
        &[],
        None,
    )
    .relative_yield;
    assert_eq!(band.dominant_source, UncertaintySource::SeasonalPar);
}

mod estimate_yield_caveat_codes {
    use super::*;

    #[test]
    fn never_collides_the_laub_evidence_caveat_with_the_dli_tier_caveat_it_is_merged_with() {
        // 'fruity-vegetables' is a real weak-evidence group (3 studies, below the threshold), so
        // this exercises the actual merge path, needing no synthetic curve
        let curve = laub_curve(LaubCropGroup::FruityVegetables, None);
        assert!(curve.study_count <= WEAK_EVIDENCE_STUDY_COUNT);

        // mirrors exactly what pipeline.ts passes in when the crop's own DLI tier is C, so this
        // reproduces the two-emitter collision the regression guards against
        let estimate = estimate_yield(
            "test-crop",
            "test-bed",
            &curve,
            0.4,
            0.0,
            false,
            &[YieldCaveat {
                code: YieldCaveatCode::TierCInference,
                message: "The DLI threshold for this crop is inferred from its sun-hour class. Treat the number itself as provisional".to_owned(),
            }],
            None,
        );

        let codes: Vec<YieldCaveatCode> =
            estimate.caveats.iter().map(|caveat| caveat.code).collect();
        assert_eq!(codes.iter().collect::<HashSet<_>>().len(), codes.len());

        let messages: Vec<&str> = estimate
            .caveats
            .iter()
            .map(|caveat| caveat.message.as_str())
            .collect();
        assert_eq!(
            messages.iter().collect::<HashSet<_>>().len(),
            messages.len()
        );

        assert!(codes.contains(&YieldCaveatCode::TierCInference));
        assert!(codes.contains(&YieldCaveatCode::WeakEvidenceBase));
    }
}

/// A gain a site can't claim is withheld with the authors' condition for a yield increase, indirect
/// benefits of shading such as higher water use efficiency or lower transpiration (Laub et al.
/// 2022, p. 7)
#[test]
fn a_withheld_gain_gives_the_authors_condition_for_one() {
    let berries = laub_curve(LaubCropGroup::Berries, None);
    let estimate = estimate_yield("raspberry", "bed-a", &berries, 0.4, 0.0, false, &[], None);
    let gated = estimate
        .caveats
        .iter()
        .find(|caveat| caveat.code == YieldCaveatCode::WaterLimitationGated)
        .expect("a withheld gain");
    assert_eq!(
        gated.message,
        "The curve predicts a yield gain at this shade level. Its authors say a gain needs indirect benefits of shade, such as lower water loss, and this site isn't water-limited, so the gain is withheld"
    );
}

/// The three groups the meta-analysis mostly weighed fresh, and no other
#[test]
fn only_the_fresh_weighed_curves_warn_that_a_gain_can_be_water() {
    for group in ALL_GROUPS {
        let estimate = estimate_yield(
            "test-crop",
            "test-bed",
            &laub_curve(group, None),
            0.4,
            0.0,
            true,
            &[],
            None,
        );
        let warned = estimate
            .caveats
            .iter()
            .any(|caveat| caveat.code == YieldCaveatCode::FreshWeightBasis);
        let fresh = matches!(
            group,
            LaubCropGroup::Berries | LaubCropGroup::Fruits | LaubCropGroup::FruityVegetables
        );
        assert_eq!(warned, fresh, "{group:?}");
    }
}

/// A species grown in several beds contributes one partial ratio for the plot
#[test]
fn a_crop_in_two_beds_yields_one_partial_that_is_the_sum_of_both() {
    let estimates = plot();
    let ler = land_equivalent_ratio(&estimates, &electricity());
    assert_eq!(ler.partial_ler_by_crop_id.len(), 2);
    let kale = &ler.partial_ler_by_crop_id["kale"];
    let (bed_a, bed_b) = (&estimates[0].relative_yield, &estimates[2].relative_yield);
    assert_eq!(
        kale.interval.lower,
        bed_a.interval.lower + bed_b.interval.lower
    );
    assert_eq!(
        kale.interval.upper,
        bed_a.interval.upper + bed_b.interval.upper
    );
    let both: Vec<UncertaintyContribution> = bed_a
        .contributions
        .iter()
        .chain(&bed_b.contributions)
        .cloned()
        .collect();
    assert_eq!(kale.contributions, both);
    assert_eq!(kale.dominant_source, UncertaintySource::CropResponse);
}

/// Crops plus power: the total sums the electricity partial and every crop partial, and lists
/// every term it sums
#[test]
fn the_total_is_electricity_plus_every_partial() {
    let estimates = plot();
    let ler = land_equivalent_ratio(&estimates, &electricity());
    let partials = || ler.partial_ler_by_crop_id.values();
    let lower =
        ler.electricity.interval.lower + partials().map(|band| band.interval.lower).sum::<f64>();
    let upper =
        ler.electricity.interval.upper + partials().map(|band| band.interval.upper).sum::<f64>();
    assert_close(ler.total_ler.interval.lower, lower, ROUNDING);
    assert_close(ler.total_ler.interval.upper, upper, ROUNDING);

    let every_term: Vec<UncertaintyContribution> = electricity()
        .contributions
        .into_iter()
        .chain(
            estimates
                .iter()
                .flat_map(|estimate| estimate.relative_yield.contributions.clone()),
        )
        .collect();
    assert_eq!(ler.total_ler.contributions, every_term);
    assert_eq!(ler.total_ler.confidence, 0.95);
    assert_eq!(ler.total_ler.interval_kind, IntervalKind::Confidence);
    assert_eq!(
        ler.total_ler.dominant_source,
        UncertaintySource::CropResponse
    );
}

#[test]
fn the_electricity_band_comes_through_unchanged() {
    let ler = land_equivalent_ratio(&plot(), &electricity());
    assert_eq!(ler.electricity, electricity());
}

/// Both ends of an interval as bit patterns, so a comparison reaches the last bit
fn bits(bounds: Interval) -> [u64; 2] {
    [bounds.lower.to_bits(), bounds.upper.to_bits()]
}

/// The suggester's lean call answers the full ratio's two intervals to the bit, from each bed's
/// bounds alone. Kale grows in two beds of the plot, and the sweep holds 54 estimates, 27 crops in
/// two beds each, so a sum taken in any other order would show in the last bits
#[test]
fn the_lean_intervals_are_the_full_ratios_own() {
    let mut sweep = Vec::new();
    for group in ALL_GROUPS {
        let curve = laub_curve(group, None);
        for bed in 0..6 {
            sweep.push(estimate_yield(
                &format!("{}-{}", group.as_str(), bed % 3),
                &format!("bed-{bed}"),
                &curve,
                f64::from(bed) * 0.17,
                0.05 * f64::from(bed % 4),
                bed % 2 == 0,
                &[],
                None,
            ));
        }
    }
    for estimates in [plot(), sweep] {
        let partials: Vec<Interval> = estimates
            .iter()
            .map(|estimate| estimate.relative_yield.interval)
            .collect();
        let ler = land_equivalent_ratio(&estimates, &electricity());
        let lean = land_equivalent_ratio_intervals(&partials, electricity().interval);
        assert_eq!(bits(lean.total_ler), bits(ler.total_ler.interval));
        assert_eq!(bits(lean.electricity), bits(ler.electricity.interval));
    }
}

/// Key for key with `LaubCurve` in `src/types/crop.ts`
#[test]
fn a_laub_curve_writes_the_typescript_keys() {
    let curve = serde_json::to_value(laub_curve(LaubCropGroup::Berries, None)).expect("serializes");
    assert_keys(
        &curve,
        &[
            "group",
            "studyCount",
            "peakRsr",
            "groupNote",
            "intervalKind",
            "anchors",
            "coefficients",
        ],
    );
    assert_eq!(curve["group"], "berries");
    assert_eq!(curve["studyCount"], 5);
    assert_eq!(curve["peakRsr"], 0.3);
    assert_eq!(curve["groupNote"], Value::Null);
    assert_eq!(curve["intervalKind"], "confidence-95");

    let anchors = &curve["anchors"];
    assert_keys(
        anchors,
        &["provenance", "value", "tier", "citations", "caveat"],
    );
    assert_eq!(anchors["provenance"], "verbatim");
    assert_eq!(anchors["tier"], "A");
    assert_eq!(anchors["citations"], json!(["laub2022-shade-meta"]));
    assert_eq!(anchors["caveat"], AUTHOR_CAVEAT);
    assert_keys(
        &anchors["value"][0],
        &["rsr", "relativeYield", "ciLow", "ciHigh"],
    );

    let coefficients = &curve["coefficients"];
    assert_keys(
        coefficients,
        &[
            "provenance",
            "value",
            "tier",
            "citations",
            "derivation",
            "caveat",
        ],
    );
    assert_eq!(coefficients["provenance"], "derived");
    assert_eq!(coefficients["tier"], "A");
    assert_eq!(
        coefficients["citations"],
        json!(["laub2022-shade-meta", "laub2021-shade-dataset"])
    );
    assert_keys(
        &coefficients["value"],
        &["b1PerPercentRsr", "b2PerPercentRsrSquared"],
    );
    // Decision Record 6's b1 for berries and the b2 every group shares
    assert_eq!(coefficients["value"]["b1PerPercentRsr"], 4.35911e-3);
    assert_eq!(coefficients["value"]["b2PerPercentRsrSquared"], -7.3293e-5);
}

/// Key for key with `YieldEstimate` in `src/types/recommend.ts`, with no absolute yield
#[test]
fn a_yield_estimate_writes_the_typescript_keys() {
    let estimate = estimate_yield(
        "kale",
        "bed-a",
        &laub_curve(LaubCropGroup::LeafyVegetables, None),
        0.2,
        0.1,
        false,
        &[],
        None,
    );
    let estimate = serde_json::to_value(estimate).expect("serializes");
    assert_keys(
        &estimate,
        &[
            "cropId",
            "bedId",
            "laubGroup",
            "seasonCumulativeRsr",
            "relativeYield",
            "absoluteYieldKgPerM2Season",
            "waterLimited",
            "caveats",
        ],
    );
    assert_eq!(estimate["absoluteYieldKgPerM2Season"], Value::Null);
    assert_eq!(estimate["laubGroup"], "leafy-vegetables");

    let band = &estimate["relativeYield"];
    assert_keys(
        band,
        &[
            "interval",
            "confidence",
            "intervalKind",
            "dominantSource",
            "contributions",
        ],
    );
    assert_keys(&band["interval"], &["lower", "upper"]);
    assert_eq!(band["intervalKind"], "confidence");
    assert_keys(
        &band["contributions"][0],
        &["source", "halfWidthFraction", "note"],
    );
    assert_eq!(band["contributions"][0]["source"], "crop-response");

    // four studies is a weak evidence base, and 99.1% at 20% RSR is no gain to withhold
    assert_keys(&estimate["caveats"][0], &["code", "message"]);
    let codes: Vec<&Value> = estimate["caveats"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|caveat| &caveat["code"])
        .collect();
    assert_eq!(
        codes,
        [&json!("weak-evidence-base"), &json!("proxy-shade-cloth")]
    );
}

/// `unsourcedClaim` writes `tier: null` and `citations: []`
#[test]
fn the_unsourced_claim_writes_a_null_tier_and_no_citations() {
    let claim = serde_json::to_value(seasonal_par_claim()).expect("serializes");
    assert_keys(
        &claim,
        &[
            "provenance",
            "value",
            "tier",
            "citations",
            "justification",
            "caveat",
        ],
    );
    assert_eq!(claim["provenance"], "unsourced");
    assert_eq!(claim["value"], 0.1);
    assert_eq!(claim["tier"], Value::Null);
    assert_eq!(claim["citations"], json!([]));
    assert_eq!(claim["caveat"], Value::Null);
}

#[test]
fn the_land_equivalent_ratio_writes_the_typescript_keys() {
    let ler =
        serde_json::to_value(land_equivalent_ratio(&plot(), &electricity())).expect("serializes");
    assert_keys(&ler, &["totalLer", "partialLerByCropId", "electricity"]);
    assert_keys(&ler["partialLerByCropId"], &["bean", "kale"]);
}

/// Each enum writes the string its TypeScript union spells, which is what the browser matches on
#[test]
fn every_enum_writes_the_typescript_string() {
    let groups = [
        "berries",
        "fruits",
        "fruity-vegetables",
        "forages",
        "leafy-vegetables",
        "tubers-root-crops",
        "c3-cereals",
        "grain-legumes",
        "corn-c4",
    ];
    for (group, name) in ALL_GROUPS.into_iter().zip(groups) {
        assert_writes(group, name);
        assert_eq!(group.as_str(), name);
    }
    for (source, name) in [
        (UncertaintySource::CropResponse, "crop-response"),
        (UncertaintySource::SeasonalPar, "seasonal-par"),
        (UncertaintySource::OpticalGeometry, "optical-geometry"),
        (UncertaintySource::WeatherTmy, "weather-tmy"),
        (UncertaintySource::SoilWater, "soil-water"),
        (UncertaintySource::MountStructure, "mount-structure"),
        (UncertaintySource::Crowding, "crowding"),
        (UncertaintySource::FullSunYield, "full-sun-yield"),
    ] {
        assert_writes(source, name);
    }
    for (kind, name) in [
        (IntervalKind::Confidence, "confidence"),
        (IntervalKind::Prediction, "prediction"),
        (IntervalKind::Tolerance, "tolerance"),
        (IntervalKind::Range, "range"),
    ] {
        assert_writes(kind, name);
    }
    for (code, name) in [
        (YieldCaveatCode::TierCInference, "tier-c-inference"),
        (YieldCaveatCode::TipburnNote, "tipburn-note"),
        (YieldCaveatCode::ProxyShadeCloth, "proxy-shade-cloth"),
        (YieldCaveatCode::FreshWeightBasis, "fresh-weight-basis"),
        (YieldCaveatCode::GroupIsAProxy, "group-is-a-proxy"),
        (
            YieldCaveatCode::WaterLimitationGated,
            "water-limitation-gated",
        ),
        (YieldCaveatCode::PaywalledSource, "paywalled-source"),
        (YieldCaveatCode::WeakEvidenceBase, "weak-evidence-base"),
        (YieldCaveatCode::FullSunYieldSource, "full-sun-yield-source"),
    ] {
        assert_writes(code, name);
    }
    for (tier, name) in [(DataTier::A, "A"), (DataTier::B, "B"), (DataTier::C, "C")] {
        assert_writes(tier, name);
    }
}

/// The browser hands these shapes back as well as reading them, so each one reads back what it
/// wrote
#[test]
fn every_shape_reads_back_what_it_wrote() {
    let curve = laub_curve(
        LaubCropGroup::FruityVegetables,
        Some("No tomato is in the group's three studies"),
    );
    let estimate = estimate_yield("tomato", "bed-a", &curve, 0.25, 0.1, false, &[], None);
    let ler = land_equivalent_ratio(std::slice::from_ref(&estimate), &electricity());
    let claim = seasonal_par_claim();
    assert_eq!(round_trip::<LaubCurve>(&curve), curve);
    assert_eq!(round_trip::<YieldEstimate>(&estimate), estimate);
    assert_eq!(round_trip::<LandEquivalentRatio>(&ler), ler);
    assert_eq!(round_trip::<Cited<f64>>(&claim), claim);
}

/// The strings the reader sees, composed the way the TypeScript composes them: the study count as
/// an integer, the group by its planner name, the crop's note after the authors' caveat, and
/// curly apostrophes exactly where the TypeScript has them
#[test]
fn the_composed_messages_read_as_the_typescript_writes_them() {
    let berries = laub_curve(LaubCropGroup::Berries, None);
    assert_eq!(
        laub_relative_yield(&berries, 0.3, false).contributions[0].note,
        format!(
            "{}. Crop group berries, n=5 studies",
            crop_response_contribution().note
        )
    );

    let group_note = "No tomato is in the group's three studies";
    let fruity = laub_curve(LaubCropGroup::FruityVegetables, Some(group_note));
    let Cited::Verbatim { caveat, .. } = &fruity.anchors else {
        panic!("the anchors are verbatim")
    };
    assert_eq!(
        caveat.as_deref(),
        Some(format!("{AUTHOR_CAVEAT} {group_note}").as_str())
    );
    let estimate = estimate_yield("tomato", "bed-a", &fruity, 0.4, 0.0, true, &[], None);
    let caveats: Vec<(YieldCaveatCode, &str)> = estimate
        .caveats
        .iter()
        .map(|caveat| (caveat.code, caveat.message.as_str()))
        .collect();
    assert_eq!(
        caveats,
        [
            (
                YieldCaveatCode::WeakEvidenceBase,
                "The fruity-vegetables curve rests on only 3 studies, among the thinnest evidence bases of the nine groups",
            ),
            (
                YieldCaveatCode::ProxyShadeCloth,
                "The meta-analysis found no significant difference between kinds of shade, though only two of its studies tested more than one at the same site. Shade-cloth trials are pooled with panel trials",
            ),
            (
                YieldCaveatCode::FreshWeightBasis,
                "The trials behind this curve mostly weighed fresh fruit. Shaded fruit can hold more water, so its dry weight can fall further than this shows",
            ),
            (YieldCaveatCode::GroupIsAProxy, group_note),
        ]
    );

    let Cited::Unsourced { justification, .. } = seasonal_par_claim() else {
        panic!("the PAR allowance is unsourced")
    };
    assert!(justification.contains("a season\u{2019}s total PAR"));
    assert!(justification.contains("this app\u{2019}s own figure"));
    let note = crop_response_contribution().note;
    assert!(note.contains("The crop group's 95 percent"));
    assert!(note.contains("the paper\u{2019}s Fig. 3 and aren't tabulated"));
}
