//! The chain's settings, from `src/sim/pv/chain.ts` and the labels of `src/sim/pv/losses.ts`:
//! the defaults, and the defaults on one garden's ground

use agv_sim::pv::dc::PVWATTS_GAMMA_PDC_PER_C;
use agv_sim::pv::inverter::{DEFAULT_DC_AC_RATIO, PVWATTS_INVERTER};
use agv_sim::pv::losses::{self, PVWATTS_DEFAULT_LOSSES};
use agv_sim::pv::temperature::{FAIMAN_DEFAULT, SAPM_OPEN_RACK_GLASS_GLASS};
use agv_sim::snow::snow_cover_series;

use crate::types::{
    CellTemperatureModel, FaimanCoefficients, GroundCover, InverterModel, LossComponent,
    PvChainOptions, SapmThermalCoefficients, Site, SystemLoss, WeatherYear,
};

/// The `shading` line once the layout models row-to-row shading itself
const SHADING_MODELED_LABEL: &str = "Shading: counted in the row-to-row shading line below";

/// A physics loss component's mirror and the label `PVWATTS_DEFAULT_LOSSES` gives it
fn labeled(component: losses::LossComponent) -> (LossComponent, &'static str) {
    match component {
        losses::LossComponent::Soiling => (
            LossComponent::Soiling,
            "Soiling: dust, pollen and bird droppings on the glass",
        ),
        losses::LossComponent::Shading => (
            LossComponent::Shading,
            "Shading: near obstructions and row-to-row losses",
        ),
        losses::LossComponent::Snow => {
            (LossComponent::Snow, "Snow: modules covered by settled snow")
        }
        losses::LossComponent::Mismatch => (
            LossComponent::Mismatch,
            "Mismatch: manufacturing spread between series-connected modules",
        ),
        losses::LossComponent::Wiring => (
            LossComponent::Wiring,
            "Wiring: resistive losses in DC and AC conductors",
        ),
        losses::LossComponent::Connections => (
            LossComponent::Connections,
            "Connections: resistive losses at connectors and terminals",
        ),
        losses::LossComponent::LightInducedDegradation => (
            LossComponent::LightInducedDegradation,
            "Light-induced degradation: first-hours loss in crystalline silicon",
        ),
        losses::LossComponent::Nameplate => (
            LossComponent::Nameplate,
            "Nameplate rating: measured power below the label value",
        ),
        losses::LossComponent::Age => (
            LossComponent::Age,
            "Age: cumulative degradation over the years in service",
        ),
        losses::LossComponent::Availability => (
            LossComponent::Availability,
            "Availability: time out of service for maintenance and outages",
        ),
    }
}

/// `DEFAULT_PV_CHAIN_OPTIONS`: Faiman cell temperature, the PVWatts v5 loss stack and inverter
/// (Dobos 2014), bifacial rows that shade each other, the default cover's albedo and no snow.
///
/// Every number is the physics' own default, read from `agv_sim`, and only the words live here.
/// The `shading` loss is zeroed and relabeled, because the chain models row-to-row shading from
/// the layout, and PVWatts' assumed 3% would count the same loss twice
pub fn default_pv_chain_options() -> PvChainOptions {
    PvChainOptions {
        cell_temperature_model: CellTemperatureModel::Faiman,
        faiman: FaimanCoefficients {
            u0: FAIMAN_DEFAULT.u0,
            u1: FAIMAN_DEFAULT.u1,
        },
        sapm: SapmThermalCoefficients {
            a: SAPM_OPEN_RACK_GLASS_GLASS.a,
            b: SAPM_OPEN_RACK_GLASS_GLASS.b,
            delta_t_c: SAPM_OPEN_RACK_GLASS_GLASS.delta_t_c,
        },
        gamma_pdc_per_c: PVWATTS_GAMMA_PDC_PER_C,
        losses: PVWATTS_DEFAULT_LOSSES
            .iter()
            .map(|&(component, fraction)| match labeled(component) {
                (LossComponent::Shading, _) => SystemLoss {
                    component: LossComponent::Shading,
                    fraction: 0.0,
                    label: SHADING_MODELED_LABEL.to_owned(),
                },
                (component, label) => SystemLoss {
                    component,
                    fraction,
                    label: label.to_owned(),
                },
            })
            .collect(),
        dc_ac_ratio: DEFAULT_DC_AC_RATIO,
        inverter: InverterModel {
            nominal_efficiency: PVWATTS_INVERTER.nominal_efficiency,
            reference_efficiency: PVWATTS_INVERTER.reference_efficiency,
        },
        bifacial: true,
        row_shading: true,
        ground_albedo: GroundCover::DEFAULT.albedo(),
        snow_cover: None,
    }
}

/// `chainOptionsFor`: the defaults on the plot's own ground, with the share of each hour that
/// ground spends under snow, from the site's monthly normals.
///
/// Built here for every caller, the energy panel, the design search and the season, so none of
/// them hands the defaults to a garden that has a cover and a winter. Two of them disagreeing
/// about the ground would make a suggested layout quote a different year than the same layout
/// does once applied
pub fn chain_options_for(
    site: &Site,
    weather: &WeatherYear,
    ground_cover: GroundCover,
) -> PvChainOptions {
    PvChainOptions {
        ground_albedo: ground_cover.albedo(),
        snow_cover: Some(snow_cover_series(
            &site.normals.monthly_mean_temp_c,
            &site.normals.monthly_precip_mm,
            &weather.utc_millis,
        )),
        ..default_pv_chain_options()
    }
}
