//! The plot's year of electricity, from `src/sim/pv/report.ts`, with `runAnnualChain` from
//! `chain.ts` and `observerFor` from `src/sim/solar.ts`.
//!
//! Each hour is filled with the numbers `rustCore.annualChain` in `src/sim/rust-core.ts` writes
//! for it, `Float32Array` stores included, so the browser's crossing and this direct call hand
//! the chain the same doubles

use agv_sim::math::through_f32;
use agv_sim::pv::chain::{self, run_annual_chain, ChainHour};
use agv_sim::units::SOLAR_CONSTANT_W_M2;
use agv_sim::{
    decompose_with_closure, pressure_from_elevation, select_decomposition_model, spa_position,
    DecompositionSample, IrradianceComponents, Observer, SolarPosition,
};

use super::ler::{energy_ratio, EnergyRatioResult};
use super::provenance::pv_chain_provenance;
use crate::clock::at;
use crate::types::{ArrayEnergy, PvArray, PvChainOptions, PvEnergyReport, Site, WeatherYear};

/// The elevation the observer stands at where the lookup returned none. The site readout calls
/// the elevation unknown, so the assumed 0 m stays inside the physics
pub const SEA_LEVEL_M: f64 = 0.0;

/// The air temperature the observer gets at a site with no July normal
const FALLBACK_TEMPERATURE_C: f64 = 12.0;

/// `observerFor`: the one place a site's elevation enters the solar chain. The air temperature,
/// which only the SPA's refraction correction reads, is the site's July mean
pub fn observer_for(site: &Site) -> Observer {
    let elevation_m = site.elevation_m.unwrap_or(SEA_LEVEL_M);
    Observer {
        latitude_deg: site.location.latitude_deg,
        longitude_deg: site.location.longitude_deg,
        elevation_m,
        pressure_mb: pressure_from_elevation(elevation_m),
        temperature_c: site
            .normals
            .monthly_mean_temp_c
            .get(6)
            .copied()
            .unwrap_or(FALLBACK_TEMPERATURE_C),
    }
}

/// `extraterrestrialNormal`: the solar constant over the squared Earth-Sun distance, with `powi`
/// for the TypeScript's `** 2`
fn extraterrestrial_normal_w_m2(earth_radius_vector_au: f64) -> f64 {
    if earth_radius_vector_au > 0.0 {
        SOLAR_CONSTANT_W_M2 / earth_radius_vector_au.powi(2)
    } else {
        0.0
    }
}

/// `solarPositionSeries(irradianceInstants(weather), observer, 'nrel-spa')`: the SPA at every
/// instant (Decision Records 2.4 and 5b), the call the browser makes through `agv_spa_series`. The
/// instants are the moments each hour's irradiance stands for (Decision Record 2.5a). The five
/// figures the TypeScript keeps go through `f32` where `chain_hours` reads them
fn solar_position_series(instants: &[f64], observer: &Observer) -> Vec<SolarPosition> {
    instants
        .iter()
        .map(|&millis| spa_position(millis, observer))
        .collect()
}

/// The chain's hours as `runAnnualChain` builds them and `agv_annual_chain` reads them back, one
/// for each hour both the weather and the positions reach.
///
/// `positions` is the SPA at each of the weather's instants for `observer_for(site)`, one
/// `agv_sim::spa_position` call an hour, as `pv_energy_report` computes it. Five of its figures
/// pass through `f32` first, because `solarPositionSeries` stores them in `Float32Array`s and the
/// chain reads the stored values: the two elevations, the azimuth, the air mass and the
/// extraterrestrial normal irradiance, which comes from the radius vector. The weather's columns
/// are `f32` already and widen exactly, and one shorter than the rest reads 0 past its end.
///
/// The snow cover rides in the options, where the physics reads it hour by hour, so the hour
/// itself needs none
pub fn chain_hours(weather: &WeatherYear, positions: &[SolarPosition]) -> Vec<ChainHour> {
    let count = weather.ghi_w_m2.len().min(positions.len());
    let instants = weather.irradiance_instants();
    positions[..count]
        .iter()
        .enumerate()
        .map(|(i, position)| ChainHour {
            sample: DecompositionSample {
                utc_millis: at(&instants, i),
                ghi_wm2: at(&weather.ghi_w_m2, i),
                dni_wm2: at(&weather.dni_w_m2, i),
                dhi_wm2: at(&weather.dhi_w_m2, i),
                geometric_elevation_deg: through_f32(position.geometric_elevation_deg),
                apparent_elevation_deg: through_f32(position.apparent_elevation_deg),
                absolute_air_mass: through_f32(position.absolute_air_mass),
                extraterrestrial_normal_wm2: through_f32(extraterrestrial_normal_w_m2(
                    position.earth_radius_vector_au,
                )),
            },
            azimuth_deg: through_f32(position.azimuth_deg),
            dry_bulb_c: at(&weather.dry_bulb_c, i),
            wind_speed_ms: at(&weather.wind_speed_m_s, i),
        })
        .collect()
}

/// `resolveWeather` in `src/sim/decomposition.ts`: the year as the light bake reads it, its
/// components closed against the sun at the moment each hour stands for (Decision Record 2.5a).
///
/// The model is the one the hour permits, `Passthrough` for a year that carries a beam, and the
/// closure rewrites the component the year names. The columns come back narrowed to `f32`, as the
/// browser's `Float32Array`s hold what `decomposeSeries` returns
pub fn resolved_year(weather: &WeatherYear, positions: &[SolarPosition]) -> WeatherYear {
    let samples: Vec<DecompositionSample> = chain_hours(weather, positions)
        .into_iter()
        .map(|hour| hour.sample)
        .collect();
    let model = select_decomposition_model(weather.dni_w_m2.iter().any(|&dni| dni > 0.0), 60.0);
    let closed = decompose_with_closure(
        &samples,
        model,
        weather.utc_offset_hours,
        weather.closure_component.into(),
    );
    let narrowed = |pick: fn(&IrradianceComponents) -> f64, column: &[f32]| -> Vec<f32> {
        let mut out = column.to_vec();
        for (slot, hour) in out.iter_mut().zip(&closed) {
            *slot = pick(hour) as f32;
        }
        out
    };
    WeatherYear {
        ghi_w_m2: narrowed(|hour| hour.ghi_wm2, &weather.ghi_w_m2),
        dni_w_m2: narrowed(|hour| hour.dni_wm2, &weather.dni_w_m2),
        dhi_w_m2: narrowed(|hour| hour.dhi_wm2, &weather.dhi_w_m2),
        ..weather.clone()
    }
}

/// `runAnnualChain`: one array's year through the physics, with the array's id on the answer.
/// `latitude_deg` is the site's, the one `positions` were computed for
pub fn run_annual_chain_for(
    array: &PvArray,
    weather: &WeatherYear,
    positions: &[SolarPosition],
    options: &PvChainOptions,
    latitude_deg: f64,
) -> ArrayEnergy {
    let energy = run_annual_chain(
        &agv_sim::geometry::PvArray::from(array),
        &chain_hours(weather, positions),
        &chain::PvChainOptions::from(options),
        latitude_deg,
    );
    ArrayEnergy {
        array_id: array.id.clone(),
        // a count of modules, carried as an `f64` by the physics
        module_count: energy.module_count as u32,
        aperture_area_m2: energy.aperture_area_m2,
        land_area_m2: energy.land_area_m2,
        ground_cover_ratio: energy.ground_cover_ratio,
        nameplate_dc_kw: energy.nameplate_dc_kw,
        nameplate_ac_kw: energy.nameplate_ac_kw,
        dc_ac_ratio: energy.dc_ac_ratio,
        annual_poa_kwh_per_m2: energy.annual_poa_kwh_per_m2,
        bifacial_gain_fraction: energy.bifacial_gain_fraction,
        row_shading_loss_fraction: energy.row_shading_loss_fraction,
        system_loss_fraction: energy.system_loss_fraction,
        annual_dc_kwh: energy.annual_dc_kwh,
        annual_ac_kwh: energy.annual_ac_kwh,
        clipping_loss_kwh: energy.clipping_loss_kwh,
        clipping_loss_fraction: energy.clipping_loss_fraction,
        specific_yield_kwh_per_kwp: energy.specific_yield_kwh_per_kwp,
        performance_ratio: energy.performance_ratio,
        alternate_ac_kwh: energy.alternate_ac_kwh,
    }
}

/// A total over the arrays in their order, from +0.0 as `reduce` starts, where `Iterator::sum`
/// starts from -0.0
fn sum(energies: &[ArrayEnergy], pick: impl Fn(&ArrayEnergy) -> f64) -> f64 {
    energies
        .iter()
        .fold(0.0, |total, entry| total + pick(entry))
}

/// Fractions are per array, so the plot's figure is weighted by DC nameplate
fn weighted(energies: &[ArrayEnergy], pick: impl Fn(&ArrayEnergy) -> f64) -> f64 {
    let nameplate = sum(energies, |entry| entry.nameplate_dc_kw);
    if nameplate > 0.0 {
        sum(energies, |entry| pick(entry) * entry.nameplate_dc_kw) / nameplate
    } else {
        0.0
    }
}

/// `pvEnergyReport`: every array through one year of weather, the plot's sums, the electricity
/// term of the land equivalent ratio and the provenance of each stage. A plot with no arrays gets
/// a report of zeros
pub fn pv_energy_report(
    site: &Site,
    arrays: &[PvArray],
    weather: &WeatherYear,
    options: &PvChainOptions,
) -> PvEnergyReport {
    let observer = observer_for(site);
    let positions = solar_position_series(&weather.irradiance_instants(), &observer);
    // the year the light bake reads, so the report and the bake share one sky
    let weather = &resolved_year(weather, &positions);
    let energies: Vec<ArrayEnergy> = arrays
        .iter()
        .map(|array| {
            run_annual_chain_for(
                array,
                weather,
                &positions,
                options,
                site.location.latitude_deg,
            )
        })
        .collect();

    let dc_kw = sum(&energies, |entry| entry.nameplate_dc_kw);
    let ac_kw = sum(&energies, |entry| entry.nameplate_ac_kw);
    let ac_kwh = sum(&energies, |entry| entry.annual_ac_kwh);
    let clipped_kwh = sum(&energies, |entry| entry.clipping_loss_kwh);
    let land_area_m2 = sum(&energies, |entry| entry.land_area_m2);
    let EnergyRatioResult {
        ratio, reference, ..
    } = energy_ratio(
        arrays,
        &energies,
        site.location.latitude_deg,
        weather,
        &positions,
        options,
    );

    PvEnergyReport {
        nameplate_dc_kw: dc_kw,
        nameplate_ac_kw: ac_kw,
        dc_ac_ratio: if ac_kw > 0.0 { dc_kw / ac_kw } else { 0.0 },
        annual_ac_kwh: ac_kwh,
        clipping_loss_kwh: clipped_kwh,
        clipping_loss_fraction: if ac_kwh + clipped_kwh > 0.0 {
            clipped_kwh / (ac_kwh + clipped_kwh)
        } else {
            0.0
        },
        losses: options.losses.clone(),
        system_loss_fraction: weighted(&energies, |entry| entry.system_loss_fraction),
        row_shading_loss_fraction: weighted(&energies, |entry| entry.row_shading_loss_fraction),
        bifacial_gain_fraction: weighted(&energies, |entry| entry.bifacial_gain_fraction),
        specific_yield_kwh_per_kwp: if dc_kw > 0.0 { ac_kwh / dc_kw } else { 0.0 },
        annual_ac_kwh_per_m2_land: if land_area_m2 > 0.0 {
            ac_kwh / land_area_m2
        } else {
            0.0
        },
        land_area_m2,
        reference,
        energy_ratio: ratio,
        provenance: pv_chain_provenance(),
        arrays: energies,
    }
}
