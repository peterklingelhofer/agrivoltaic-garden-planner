//! View factors: crossed strings, and the two terms the PV chain's rear side reads,
//! inter-reflection and rear-side POA

use crate::math::clamp;

/// Hottel's crossed strings, between two zenith angles
pub fn crossed_strings_view_factor(start_zenith_rad: f64, end_zenith_rad: f64) -> f64 {
    (end_zenith_rad.sin() - start_zenith_rad.sin()) / 2.0
}

/// Two-surface enclosure, `E / (1 - rho_g (1 - SVF) rho_m)`.
///
/// The geometric series is already summed, so no iteration is needed (Decision Record section 3)
pub fn interreflection_gain(
    sky_view_factor: f64,
    ground_albedo: f64,
    module_underside_reflectance: f64,
) -> f64 {
    let loss =
        ground_albedo * (1.0 - clamp(sky_view_factor, 0.0, 1.0)) * module_underside_reflectance;
    if loss >= 1.0 {
        1.0
    } else {
        1.0 / (1.0 - loss)
    }
}

/// The module rear sees the ground through `1 - SVF_rear`, the reciprocal of the ground kernel
pub fn rear_side_poa(
    ground_irradiance: &[f64],
    ground_albedo: f64,
    rear_sky_view_factor: f64,
    bifaciality_factor: f64,
) -> f64 {
    let mean = if ground_irradiance.is_empty() {
        0.0
    } else {
        ground_irradiance.iter().sum::<f64>() / ground_irradiance.len() as f64
    };
    bifaciality_factor * ground_albedo * mean * (1.0 - clamp(rear_sky_view_factor, 0.0, 1.0))
}

/// Rows either side of a ground point that `vf_ground_sky_2d_oracle` sums over, standing in for
/// rows that never end
const VF_GROUND_SKY_2D_MAX_ROWS: i32 = 10;

/// The ground's sky view factor under rows that never end, at `samples` points across one pitch,
/// ported from `vfGroundSky2dOracle` in `src/sim/viewfactor.ts`.
///
/// Each row blocks an angular band in the cross-row plane, and a ground point sees the sky through
/// the gap between each pair of neighbors, `(cos a - cos b) / 2` in crossed strings, summed out to
/// ten rows either side. Each sample is narrowed to `f32`, because the TypeScript fills a
/// `Float32Array` and the coarse driver's mean is a sum of the narrowed values
pub fn vf_ground_sky_2d_oracle(
    collector_width_m: f64,
    pitch_m: f64,
    tilt_deg: f64,
    clearance_height_m: f64,
    samples: usize,
) -> Vec<f32> {
    use crate::math::{cos_deg, sin_deg};

    let height = clearance_height_m + 0.5 * collector_width_m * sin_deg(tilt_deg);
    let gcr = collector_width_m / pitch_m;
    let half_width = (gcr * pitch_m) / 2.0;
    let dy = half_width * sin_deg(tilt_deg);
    let dx = half_width * cos_deg(tilt_deg);
    let span = 2 * VF_GROUND_SKY_2D_MAX_ROWS as usize + 1;
    let mut lower = vec![0.0f64; span];
    let mut upper = vec![0.0f64; span];
    (0..samples)
        .map(|i| {
            let x = i as f64 / samples as f64;
            for (idx, k) in (-VF_GROUND_SKY_2D_MAX_ROWS..=VF_GROUND_SKY_2D_MAX_ROWS).enumerate() {
                let distance = (f64::from(k) - x) * pitch_m;
                let phi_a = (height + dy).atan2(distance + dx);
                let phi_b = (height - dy).atan2(distance - dx);
                lower[idx] = phi_a.min(phi_b);
                upper[idx] = phi_a.max(phi_b);
            }
            let mut vf = 0.0;
            for (high, low) in upper.iter().skip(1).zip(&lower) {
                vf += (high.cos() - low.cos()).max(0.0);
            }
            (vf / 2.0) as f32
        })
        .collect()
}
