//! The modules' glass: what it sends back and what a face sees through it.
//!
//! Every module is one slab of glass of index 1.526 under one coat of index 1.3, on both faces.
//! The indices are those of PVWatts v5's premium cover (Dobos 2014, sections 8 to 10), and the
//! formula is pvlib's `iam.physical`, which keeps the two polarizations apart and counts the light
//! bouncing between the two boundaries. Absorption is left out, as PVWatts leaves it out. What the
//! cells keep is counted against square on, since the nameplate rating already holds the loss
//! square on, and what a face sends back can land on the next row.
//!
//! Views weighted by the glass are integrals over directions, so they're tabled once per process:
//!
//! - `wedge`, for rows that never end: the cosine-weighted view of the directions from straight
//!   down a face to an angle off its normal, in the plane across the rows
//! - `slice`, for a dual-axis array's grid: the same measure along one slice through the normal

use std::f64::consts::FRAC_PI_2;
use std::sync::OnceLock;

use crate::math::{clamp, sin_deg};
use crate::pv::grid::gauss_legendre;

const N_COAT: f64 = 1.3;
const N_GLASS: f64 = 1.526;

/// Where each weight by incidence stands in what `wedge` and `slice` return: the incidence
/// modifier K, the reflectance R and R K, the share of mirrored light that then goes through
pub const K: usize = 0;
pub const R: usize = 1;
pub const RK: usize = 2;

/// Steps of each table. Read by cubic Hermite interpolation, they're within 1e-9 of the integrals
const STEPS: usize = 256;

/// Gauss-Legendre points along the rows at each angle across them, in each table step and along
/// the horizon band
const ALONG_POINTS: usize = 24;
const STEP_POINTS: usize = 4;
const BAND_POINTS: usize = 12;

/// What covers the modules' cells
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModuleCover {
    /// The coated glass on both faces, which loses light at each face and mirrors some of it on to
    /// the next row
    #[default]
    CoatedGlass,
    /// No glass at all: nothing lost at a face and nothing mirrored
    None,
}

/// Fresnel's reflectance of s and p polarized light at a boundary from index `na` into `nb`, met at
/// the cosine `ca`, and the cosine of the angle past it
fn boundary(na: f64, ca: f64, nb: f64) -> (f64, f64, f64) {
    let sine = (na / nb * (1.0 - ca * ca).max(0.0).sqrt()).min(1.0);
    let cb = (1.0 - sine * sine).sqrt();
    let rs = ((na * ca - nb * cb) / (na * ca + nb * cb)).powi(2);
    let rp = ((na * cb - nb * ca) / (na * cb + nb * ca)).powi(2);
    (rs, rp, cb)
}

/// The share of the light meeting a face at `cos_aoi` that goes through its coat into the glass:
/// each polarization through both boundaries, the light bouncing between them counted, and the two
/// averaged
fn transmittance(cos_aoi: f64) -> f64 {
    let (rs1, rp1, cos_coat) = boundary(1.0, clamp(cos_aoi, 0.0, 1.0), N_COAT);
    let (rs2, rp2, _) = boundary(N_COAT, cos_coat, N_GLASS);
    let through = |r1: f64, r2: f64| (1.0 - r1) * (1.0 - r2) / (1.0 - r1 * r2);
    0.5 * (through(rs1, rs2) + through(rp1, rp2))
}

/// The share of the light meeting a face at `cos_aoi` that it sends back
pub fn reflectance(cos_aoi: f64) -> f64 {
    1.0 - transmittance(cos_aoi)
}

/// What the cells keep of the light meeting a face at `cos_aoi`, against light square on
pub fn incidence_modifier(cos_aoi: f64) -> f64 {
    transmittance(cos_aoi) / transmittance(1.0)
}

/// K, R and R K at one angle of incidence
fn weights(cos_aoi: f64) -> [f64; 3] {
    let through = transmittance(cos_aoi);
    let modifier = through / transmittance(1.0);
    let sent_back = 1.0 - through;
    [modifier, sent_back, sent_back * modifier]
}

/// One node of a table: each weight's integral there and its slope per table step
type Node<const N: usize> = [(f64, f64); N];

struct Tables {
    wedge: Vec<Node<3>>,
    slice: Vec<Node<3>>,
    band: Vec<(f64, f64)>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        wedge: wedge_table(weights),
        slice: slice_table(weights),
        band: gauss_legendre(BAND_POINTS),
    })
}

/// The wedge's view from straight out to `phi`, at even steps of `phi` up to a quarter turn. Its
/// slope is cos(phi) over pi times the integral along the rows, over eta from -90 to 90 degrees, of
/// the weight at cos(phi) cos(eta) times cos^2(eta), which is cos(phi) times the mean of that
/// product over eta from 0 to 90
fn wedge_table<const N: usize>(weights: impl Fn(f64) -> [f64; N]) -> Vec<Node<N>> {
    let along = gauss_legendre(ALONG_POINTS);
    let within = gauss_legendre(STEP_POINTS);
    let slope = |phi: f64| {
        let cos_phi = phi.cos();
        let mut mean = [0.0; N];
        for &(t, w) in &along {
            let cos_eta = (t * FRAC_PI_2).cos();
            for (mean, weight) in mean.iter_mut().zip(weights(cos_phi * cos_eta)) {
                *mean += w * weight * cos_eta * cos_eta;
            }
        }
        mean.map(|mean| cos_phi * mean)
    };
    let step = FRAC_PI_2 / STEPS as f64;
    let mut value = [0.0; N];
    (0..=STEPS)
        .map(|i| {
            let phi = i as f64 * step;
            if i > 0 {
                for &(t, w) in &within {
                    for (value, slope) in value.iter_mut().zip(slope(phi - step + t * step)) {
                        *value += w * step * slope;
                    }
                }
            }
            let at = slope(phi);
            std::array::from_fn(|k| (value[k], at[k] * step))
        })
        .collect()
}

/// The slice's measure out to an angle theta off the normal, at even steps of cos(theta) from 0 to
/// 1: the integral of 2 c times the weight at c from cos(theta) to 1
fn slice_table<const N: usize>(weights: impl Fn(f64) -> [f64; N]) -> Vec<Node<N>> {
    let within = gauss_legendre(STEP_POINTS);
    let slope = |c: f64| weights(c).map(|weight| -2.0 * c * weight);
    let step = 1.0 / STEPS as f64;
    let mut value = [0.0; N];
    let mut table: Vec<Node<N>> = (0..=STEPS)
        .rev()
        .map(|i| {
            let c = i as f64 * step;
            if i < STEPS {
                for &(t, w) in &within {
                    for (value, slope) in value.iter_mut().zip(slope(c + t * step)) {
                        *value -= w * step * slope;
                    }
                }
            }
            let at = slope(c);
            std::array::from_fn(|k| (value[k], at[k] * step))
        })
        .collect();
    table.reverse();
    table
}

/// Cubic Hermite interpolation `at` table steps from the first node
fn read<const N: usize>(table: &[Node<N>], at: f64) -> [f64; N] {
    let i = (at as usize).min(STEPS - 1);
    let s = at - i as f64;
    let (s2, s3) = (s * s, s * s * s);
    let (from, to) = (&table[i], &table[i + 1]);
    std::array::from_fn(|k| {
        (2.0 * s3 - 3.0 * s2 + 1.0) * from[k].0
            + (s3 - 2.0 * s2 + s) * from[k].1
            + (3.0 * s2 - 2.0 * s3) * to[k].0
            + (s3 - s2) * to[k].1
    })
}

/// The wedge's view up to `phi` from its odd part, which the table holds: the half of the whole view
/// below the normal, and as much more or less as `phi` stands above or below it
fn read_wedge<const N: usize>(table: &[Node<N>], phi: f64) -> [f64; N] {
    let odd = read(table, (phi.abs() / FRAC_PI_2).min(1.0) * STEPS as f64);
    let half = &table[STEPS];
    std::array::from_fn(|k| {
        if phi < 0.0 {
            half[k].0 - odd[k]
        } else {
            half[k].0 + odd[k]
        }
    })
}

/// The view of the directions from straight down a face to `phi` radians off its normal, in the
/// plane across rows that never end, weighted by K, R and R K. With a weight of 1 it would be
/// (1 + sin phi) / 2, so straight down is nothing and straight up is the whole of the face's view
pub fn wedge(phi: f64) -> [f64; 3] {
    read_wedge(&tables().wedge, phi)
}

/// The same measure along one slice through a face's normal, out to the angle off it whose sine
/// squared is `sin_squared`, weighted by K, R and R K. With a weight of 1 it would be `sin_squared`
pub fn slice(sin_squared: f64) -> [f64; 3] {
    let cos = clamp(1.0 - sin_squared, 0.0, 1.0).sqrt();
    read(&tables().slice, cos * STEPS as f64)
}

/// The mean modifier of Perez's horizon band, a line of light along the horizon, on a face tilted
/// `tilt_deg` that sees `share` of it: the direction `psi` off the face's azimuth meets it at a
/// cosine of sin(tilt) cos(psi), and the face collects it in proportion to cos(psi). A row ahead
/// hides the directions nearest straight ahead first, so what's left is `psi` past `psi_c` either
/// side, with sin(psi_c) = 1 - share, the grazing ones, where the glass keeps less. That's an
/// approximation: against rays traced to the horizon it reads up to 0.02 low on an axis sloped 20
/// degrees, 0.06 low at 5 (`sheds.rs`) and 0.2 low at 2, where the band carries little light
pub fn horizon_modifier(tilt_deg: f64, share: f64) -> f64 {
    // no band to see, no band to weigh
    if share <= 0.0 {
        return 0.0;
    }
    let sine = sin_deg(tilt_deg).abs();
    let from = (1.0 - share).asin();
    let span = FRAC_PI_2 - from;
    let mean: f64 = tables()
        .band
        .iter()
        .map(|&(t, w)| {
            let cos_psi = (from + t * span).cos();
            w * incidence_modifier(sine * cos_psi) * cos_psi
        })
        .sum();
    mean * span / share
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{cos_deg, DEG_TO_RAD};

    /// Angle of incidence in degrees, the share the glass sends back and the modifier. The modifier
    /// is pvlib 0.16.1's `iam.physical` at n 1.526, K 0 and n_ar 1.3
    const GLASS: [(f64, f64, f64); 9] = [
        (0.0, 0.023193612302699, 1.000000000000000),
        (15.0, 0.023247531994982, 0.999944800020800),
        (30.0, 0.024228472230843, 0.998940568017186),
        (45.0, 0.030423466396761, 0.992598477871234),
        (60.0, 0.060573897051576, 0.961732145469486),
        (70.0, 0.130922360904877, 0.889713304541205),
        (80.0, 0.340103113589012, 0.675565695231183),
        (85.0, 0.575542857736107, 0.434535592323979),
        (89.0, 0.893573149768508, 0.108953884384786),
    ];

    /// Tilt in degrees, then the modifier averaged over an open face's sky, horizon and ground:
    /// pvlib 0.16.1's `iam.marion_integrate` on a grid 10 times its default, the horizon as a line
    const OPEN_FACE: [(f64, f64, f64, f64); 7] = [
        (10.0, 0.958431, 0.573489, 0.454920),
        (25.0, 0.965044, 0.852914, 0.742230),
        (45.0, 0.967670, 0.946445, 0.878463),
        (60.0, 0.966118, 0.966295, 0.920069),
        (90.0, 0.954606, 0.975674, 0.954606),
        (120.0, 0.920069, 0.966295, 0.966118),
        (155.0, 0.742230, 0.852914, 0.965044),
    ];

    #[test]
    fn the_glass_sends_back_and_lets_through_what_pvlib_has_it_do() {
        for (angle, sent_back, modifier) in GLASS {
            let cos_aoi = cos_deg(angle);
            assert!(
                (reflectance(cos_aoi) - sent_back).abs() < 1e-12,
                "{angle}: {} against {sent_back}",
                reflectance(cos_aoi)
            );
            assert!(
                (incidence_modifier(cos_aoi) - modifier).abs() < 1e-12,
                "{angle}: {} against {modifier}",
                incidence_modifier(cos_aoi)
            );
        }
        // edge-on, everything goes back and the cells keep nothing
        assert_eq!(reflectance(0.0), 1.0);
        assert_eq!(incidence_modifier(0.0), 0.0);
    }

    /// An open face sees the sky above its horizon, the horizon band and the ground below it, and
    /// through its glass it keeps Marion's averages of the modifier over each
    #[test]
    fn an_open_face_keeps_marions_average_modifier_of_its_sky_horizon_and_ground() {
        for (tilt, sky, horizon, ground) in OPEN_FACE {
            let below = wedge((tilt - 90.0) * DEG_TO_RAD)[K];
            let got = [
                (wedge(FRAC_PI_2)[K] - below) / ((1.0 + cos_deg(tilt)) / 2.0),
                horizon_modifier(tilt, 1.0),
                below / ((1.0 - cos_deg(tilt)) / 2.0),
            ];
            for (name, got, want) in [
                ("sky", got[0], sky),
                ("horizon", got[1], horizon),
                ("ground", got[2], ground),
            ] {
                assert!(
                    (got - want).abs() < 2e-5,
                    "tilt {tilt}, {name}: {got} against {want}"
                );
            }
        }
    }

    /// A face that sees none of the band keeps none of it, one that sees more of it keeps a higher
    /// share, since the hidden directions are the ones it meets most squarely, and a face that sees
    /// all of it keeps the open face's figure
    #[test]
    fn the_band_modifier_grows_with_the_share_from_nothing_to_the_open_faces() {
        for tilt in [0.0, 30.0, 90.0, 150.0, 180.0] {
            assert_eq!(horizon_modifier(tilt, 0.0), 0.0, "tilt {tilt}");
            let kept = [1e-12, 0.01, 0.2, 0.5, 0.9, 1.0 - 1e-15, 1.0]
                .map(|share| horizon_modifier(tilt, share));
            assert!(
                kept.windows(2).all(|pair| pair[0] <= pair[1] + 1e-12),
                "tilt {tilt}: {kept:?}"
            );
            assert!((kept[5] - kept[6]).abs() < 1e-12, "tilt {tilt}: {kept:?}");
        }
    }

    /// The tables, read between their nodes, are the integrals they hold: with a weight of 1 the
    /// wedge is (1 + sin phi) / 2 and the slice sin^2, and with the glass's weights both are a
    /// quadrature of their own, on other points
    #[test]
    fn the_tables_read_between_their_nodes_what_their_integrals_are() {
        let plain_wedge = wedge_table(|_| [1.0]);
        let plain_slice = slice_table(|_| [1.0]);
        for i in 0..=1000 {
            let phi = FRAC_PI_2 * (f64::from(i) / 500.0 - 1.0);
            let got = read_wedge(&plain_wedge, phi)[0];
            assert!((got - (1.0 + phi.sin()) / 2.0).abs() < 1e-9, "{phi}: {got}");
            let sin_squared = f64::from(i) / 1000.0;
            let got = read(&plain_slice, (1.0 - sin_squared).sqrt() * STEPS as f64)[0];
            assert!((got - sin_squared).abs() < 1e-9, "{sin_squared}: {got}");
        }

        let along = gauss_legendre(64);
        let across = gauss_legendre(32);
        // composite Gauss-Legendre from `low` to `high`
        let integral = |low: f64, high: f64, weight: &dyn Fn(f64) -> [f64; 3]| {
            let mut sum = [0.0; 3];
            let width = (high - low) / 8.0;
            for piece in 0..8 {
                for &(t, w) in &across {
                    let at = weight(low + (f64::from(piece) + t) * width);
                    for (sum, at) in sum.iter_mut().zip(at) {
                        *sum += w * width * at;
                    }
                }
            }
            sum
        };
        let across_weight = |phi: f64| {
            let mut sum = [0.0; 3];
            for &(t, w) in &along {
                let eta = FRAC_PI_2 * (2.0 * t - 1.0);
                let at = weights(phi.cos() * eta.cos());
                for (sum, at) in sum.iter_mut().zip(at) {
                    // the weights of nodes on [0, 1] span 180 degrees
                    *sum += w * std::f64::consts::PI * at * eta.cos().powi(2);
                }
            }
            sum.map(|sum| sum * phi.cos() / std::f64::consts::PI)
        };
        for phi in [-1.55, -1.2, -0.6, -0.05, 0.3, 0.9, 1.4, 1.57] {
            let got = wedge(phi);
            let want = integral(-FRAC_PI_2, phi, &across_weight);
            for k in [K, R, RK] {
                assert!(
                    (got[k] - want[k]).abs() < 1e-7,
                    "wedge {phi}, weight {k}: {} against {}",
                    got[k],
                    want[k]
                );
            }
        }
        for sin_squared in [1e-4, 0.02, 0.4, 0.75, 0.97, 0.9999, 1.0] {
            let got = slice(sin_squared);
            let low = (1.0_f64 - sin_squared).sqrt();
            let want = integral(low, 1.0, &|c| weights(c).map(|weight| 2.0 * c * weight));
            for k in [K, R, RK] {
                assert!(
                    (got[k] - want[k]).abs() < 1e-7,
                    "slice {sin_squared}, weight {k}: {} against {}",
                    got[k],
                    want[k]
                );
            }
        }
    }
}
