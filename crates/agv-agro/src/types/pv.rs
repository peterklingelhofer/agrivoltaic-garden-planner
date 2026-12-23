//! A photovoltaic array as the planner draws it, and the quad the light bake ray-tests, from
//! `src/types/pv.ts`

use agv_sim::geometry as sim;
use agv_sim::pv::{chain, glass, inverter, losses, sheds, temperature};
use serde::{Deserialize, Serialize};

use super::energy::{CellTemperatureModel, LossComponent, PvChainOptions};
use super::geo::{Polygon3D, Vec2M};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backsheet {
    GlassGlass,
    White,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleSpec {
    pub width_m: f64,
    pub height_m: f64,
    pub nameplate_wp: f64,
    pub bifaciality_factor: f64,
    pub transmittance_fraction: f64,
    pub rear_reflectance: f64,
    pub backsheet: Backsheet,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowGeometry {
    pub collector_width_m: f64,
    pub pitch_m: f64,
    pub row_length_m: f64,
    pub row_count: u32,
    pub modules_per_row: u32,
    pub clearance_height_m: f64,
    pub row_azimuth_deg: f64,
    pub origin_m: Vec2M,
}

/// How the rows face the sun, tagged by `mode`. The two single-axis modes are the TypeScript's
/// one `SingleAxisTracking` interface, so they carry the same fields, and the crop-favoring mode
/// carries those and its two solar hours.
///
/// `panels_above_axis_m` is how far a single-axis tracker's module plane stands above its axis,
/// along the plane's normal. Absent means the default for the module stack, which the conversion
/// to the physics' own array resolves (`default_panels_above_axis_m`)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum TrackerConfig {
    Fixed {
        tilt_deg: f64,
        surface_azimuth_deg: f64,
    },
    SingleAxisHorizontalNs {
        axis_tilt_deg: f64,
        axis_azimuth_deg: f64,
        max_rotation_deg: f64,
        backtracking: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panels_above_axis_m: Option<f64>,
    },
    SingleAxisTilted {
        axis_tilt_deg: f64,
        axis_azimuth_deg: f64,
        max_rotation_deg: f64,
        backtracking: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panels_above_axis_m: Option<f64>,
    },
    DualAxis {
        max_rotation_deg: f64,
        min_elevation_deg: f64,
    },
    /// `CropFavoringTracking`: a level single-axis tracker that follows the sun from one solar
    /// hour until another and stands edge-on to it the rest of the day. Its axis tilt is always 0
    SingleAxisCropFavoring {
        axis_tilt_deg: f64,
        axis_azimuth_deg: f64,
        max_rotation_deg: f64,
        backtracking: bool,
        track_from_solar_hour: f64,
        track_until_solar_hour: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panels_above_axis_m: Option<f64>,
    },
}

impl TrackerConfig {
    /// `isSingleAxisTracker`: the modes that turn about one axis along their rows, the only ones
    /// that can backtrack
    pub fn is_single_axis_tracker(&self) -> bool {
        matches!(
            self,
            Self::SingleAxisHorizontalNs { .. }
                | Self::SingleAxisTilted { .. }
                | Self::SingleAxisCropFavoring { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedArrayMetrics {
    pub ground_cover_ratio: f64,
    pub projected_ground_cover_ratio: f64,
    pub max_height_m: f64,
    pub nameplate_dc_kw: f64,
    /// Inverter AC rating at the default DC:AC ratio, the figure an AC cap is measured against
    pub nameplate_ac_kw: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PvArray {
    pub id: String,
    pub label: String,
    pub geometry: RowGeometry,
    pub tracker: TrackerConfig,
    pub module: ModuleSpec,
    pub derived: DerivedArrayMetrics,
}

/// A quad the light bake ray-tests: a panel, or a face of a drawn house or tree
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occluder {
    pub corners: Polygon3D,
    /// The share of light that passes this quad. Absent means the kernel's own scalar
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transmittance: Option<f64>,
    /// The share that passes leafless. Absent means the same as `transmittance`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leafless_transmittance: Option<f64>,
}

/// The physics' own array, so a stage asks `agv-sim` about an array without a second geometry.
///
/// The fields map as `flattenArray` in `src/sim/rust-core.ts` packs them and `agv-web` unpacks
/// them, so a figure read here is the one the browser gets. The two single-axis modes become one
/// `SingleAxis`, told apart by `horizontal_ns`. The physics has no use for the id, the label, the
/// backsheet, the crop-favoring mode's axis tilt, which is always 0, or the derived metrics, which
/// it computes. A tracker that stores no height for its module plane above the axis takes the
/// default for its module stack, as the browser resolves it before it sends the array
impl From<&PvArray> for sim::PvArray {
    fn from(array: &PvArray) -> Self {
        let g = &array.geometry;
        let default_plane_m =
            sim::default_panels_above_axis_m(g.collector_width_m, array.module.height_m);
        let tracker = match array.tracker {
            TrackerConfig::Fixed {
                tilt_deg,
                surface_azimuth_deg,
            } => sim::Tracker::Fixed {
                tilt_deg,
                surface_azimuth_deg,
            },
            TrackerConfig::SingleAxisHorizontalNs {
                axis_tilt_deg,
                axis_azimuth_deg,
                max_rotation_deg,
                backtracking,
                panels_above_axis_m,
            } => sim::Tracker::SingleAxis {
                horizontal_ns: true,
                axis_tilt_deg,
                axis_azimuth_deg,
                max_rotation_deg,
                backtracking,
                panels_above_axis_m: panels_above_axis_m.unwrap_or(default_plane_m),
            },
            TrackerConfig::SingleAxisTilted {
                axis_tilt_deg,
                axis_azimuth_deg,
                max_rotation_deg,
                backtracking,
                panels_above_axis_m,
            } => sim::Tracker::SingleAxis {
                horizontal_ns: false,
                axis_tilt_deg,
                axis_azimuth_deg,
                max_rotation_deg,
                backtracking,
                panels_above_axis_m: panels_above_axis_m.unwrap_or(default_plane_m),
            },
            TrackerConfig::DualAxis {
                max_rotation_deg,
                min_elevation_deg,
            } => sim::Tracker::DualAxis {
                max_rotation_deg,
                min_elevation_deg,
            },
            TrackerConfig::SingleAxisCropFavoring {
                axis_azimuth_deg,
                max_rotation_deg,
                backtracking,
                track_from_solar_hour,
                track_until_solar_hour,
                panels_above_axis_m,
                ..
            } => sim::Tracker::CropFavoring {
                axis_azimuth_deg,
                max_rotation_deg,
                backtracking,
                track_from_solar_hour,
                track_until_solar_hour,
                panels_above_axis_m: panels_above_axis_m.unwrap_or(default_plane_m),
            },
        };
        Self {
            geometry: sim::RowGeometry {
                collector_width_m: g.collector_width_m,
                pitch_m: g.pitch_m,
                row_length_m: g.row_length_m,
                row_count: g.row_count as usize,
                modules_per_row: g.modules_per_row as usize,
                clearance_height_m: g.clearance_height_m,
                row_azimuth_deg: g.row_azimuth_deg,
                origin_m: agv_sim::geom::Vec2M {
                    x_m: g.origin_m.x_m,
                    y_m: g.origin_m.y_m,
                },
            },
            tracker,
            module: sim::ModuleSpec {
                width_m: array.module.width_m,
                height_m: array.module.height_m,
                nameplate_wp: array.module.nameplate_wp,
                bifaciality_factor: array.module.bifaciality_factor,
                transmittance_fraction: array.module.transmittance_fraction,
                rear_reflectance: array.module.rear_reflectance,
            },
        }
    }
}

/// The physics' own chain options, the mapping `flattenChainOptions` in `src/sim/rust-core.ts`
/// packs and `agv-web` unpacks. The losses cross as `(component, fraction)` pairs in their order,
/// since the stack is a product of fractions, and the labels stay here. A missing snow series
/// becomes an empty one, which the physics reads as the bare cover every hour, the same albedo the
/// zeros the browser sends in its place give
impl From<&PvChainOptions> for chain::PvChainOptions {
    fn from(options: &PvChainOptions) -> Self {
        Self {
            cell_temperature_model: match options.cell_temperature_model {
                CellTemperatureModel::Faiman => temperature::CellTemperatureModel::Faiman,
                CellTemperatureModel::Sapm => temperature::CellTemperatureModel::Sapm,
            },
            faiman: temperature::FaimanCoefficients {
                u0: options.faiman.u0,
                u1: options.faiman.u1,
            },
            sapm: temperature::SapmThermalCoefficients {
                a: options.sapm.a,
                b: options.sapm.b,
                delta_t_c: options.sapm.delta_t_c,
            },
            gamma_pdc_per_c: options.gamma_pdc_per_c,
            losses: options
                .losses
                .iter()
                .map(|entry| (physics_loss(entry.component), entry.fraction))
                .collect(),
            dc_ac_ratio: options.dc_ac_ratio,
            inverter: inverter::InverterModel {
                nominal_efficiency: options.inverter.nominal_efficiency,
                reference_efficiency: options.inverter.reference_efficiency,
            },
            bifacial: options.bifacial,
            row_shading: options.row_shading,
            // the JSON options have no bypass-diode field either, so the default stands
            direct_light: sheds::DirectLightModel::default(),
            // nor one for the modules' cover, so the coated glass stands
            cover: glass::ModuleCover::default(),
            ground_albedo: options.ground_albedo,
            snow_cover: options.snow_cover.clone().unwrap_or_default(),
        }
    }
}

/// A loss component as the physics names it
fn physics_loss(component: LossComponent) -> losses::LossComponent {
    match component {
        LossComponent::Soiling => losses::LossComponent::Soiling,
        LossComponent::Shading => losses::LossComponent::Shading,
        LossComponent::Snow => losses::LossComponent::Snow,
        LossComponent::Mismatch => losses::LossComponent::Mismatch,
        LossComponent::Wiring => losses::LossComponent::Wiring,
        LossComponent::Connections => losses::LossComponent::Connections,
        LossComponent::LightInducedDegradation => losses::LossComponent::LightInducedDegradation,
        LossComponent::Nameplate => losses::LossComponent::Nameplate,
        LossComponent::Age => losses::LossComponent::Age,
        LossComponent::Availability => losses::LossComponent::Availability,
    }
}
