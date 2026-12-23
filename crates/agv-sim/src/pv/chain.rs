//! One year of the single-node PV chain, ported from `src/sim/pv/chain.ts`.
//!
//! Perez sky split -> both faces of a row in rows that never end, or of a dual-axis array's panels
//! on their grid -> cell temperature -> PVWatts DC -> loss stack -> inverter with clipping. Solar
//! position is never re-derived here: it arrives already computed by the SPA.
//!
//! Every module has coated glass on both faces (`glass.rs`). The cell temperature reads the light
//! that arrives at the glass, as PVWatts section 9 does, and the DC power the light that goes
//! through it, as section 10 does

use crate::decomposition::DecompositionSample;
use crate::geometry::{
    aperture_area_m2, axis_slope_deg, ground_cover_ratio, ideal_rotation_deg, module_count,
    module_stack_count, nameplate_dc_kw, row_center_height_m, surface_orientation, PvArray,
    SurfaceOrientation, Tracker,
};
use crate::math::{cos_deg, normalize_degrees};
use crate::pv::dc::{pvwatts_dc, PVWATTS_GAMMA_PDC_PER_C};
use crate::pv::glass::ModuleCover;
use crate::pv::grid::PanelGrid;
use crate::pv::inverter::{
    inverter_dc_rating_kw, nameplate_ac_kw, pvwatts_ac, InverterModel, DEFAULT_DC_AC_RATIO,
    PVWATTS_INVERTER,
};
use crate::pv::losses::{loss_derate_factor, LossComponent, PVWATTS_DEFAULT_LOSSES};
use crate::pv::sheds::{
    face_light, sloped_face_light, AcrossAxis, DirectLightModel, Face, FaceViews, Ground,
    RowSpacing, SkyLight, Sun,
};
use crate::pv::temperature::{
    cell_temperature, CellTemperatureModel, FaimanCoefficients, SapmThermalCoefficients,
    FAIMAN_DEFAULT, SAPM_OPEN_RACK_GLASS_GLASS,
};
use crate::snow::albedo_under_snow;
use crate::solar::relative_air_mass;
use crate::transposition::{perez_sky_state, TranspositionInput};

const WH_TO_KWH: f64 = 1000.0;

#[derive(Debug, Clone)]
pub struct PvChainOptions {
    pub cell_temperature_model: CellTemperatureModel,
    pub faiman: FaimanCoefficients,
    pub sapm: SapmThermalCoefficients,
    pub gamma_pdc_per_c: f64,
    pub losses: Vec<(LossComponent, f64)>,
    pub dc_ac_ratio: f64,
    pub inverter: InverterModel,
    pub bifacial: bool,
    pub row_shading: bool,
    /// What the row ahead's shade costs the front face in direct light. The back face always
    /// pays the linear share, which is all pvlib's infinite sheds has
    pub direct_light: DirectLightModel,
    /// The modules' glass, which loses light at each face and mirrors some of it on to the next row
    pub cover: ModuleCover,
    pub ground_albedo: f64,
    /// One fraction per hour, or empty for a site with no winter to model
    pub snow_cover: Vec<f32>,
}

impl Default for PvChainOptions {
    /// The chain's defaults, with the `shading` loss zeroed.
    ///
    /// Zeroed outright: the row ahead is modeled here, hiding beam, sky and ground from each
    /// face by the layout's pitch and heights, so PVWatts' assumed 3% would be counting the same
    /// loss twice
    fn default() -> Self {
        Self {
            cell_temperature_model: CellTemperatureModel::Faiman,
            faiman: FAIMAN_DEFAULT,
            sapm: SAPM_OPEN_RACK_GLASS_GLASS,
            gamma_pdc_per_c: PVWATTS_GAMMA_PDC_PER_C,
            losses: crate::pv::losses::override_loss(
                PVWATTS_DEFAULT_LOSSES,
                LossComponent::Shading,
                0.0,
            ),
            dc_ac_ratio: DEFAULT_DC_AC_RATIO,
            inverter: PVWATTS_INVERTER,
            bifacial: true,
            row_shading: true,
            direct_light: DirectLightModel::default(),
            cover: ModuleCover::default(),
            ground_albedo: 0.2,
            snow_cover: Vec::new(),
        }
    }
}

/// Everything about one hour that the chain reads.
///
/// `DecompositionSample` carries the irradiance and the solar geometry already, and reusing it
/// keeps one field order across the two ABI calls
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainHour {
    pub sample: DecompositionSample,
    pub azimuth_deg: f64,
    pub dry_bulb_c: f64,
    pub wind_speed_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrayEnergy {
    pub module_count: f64,
    pub aperture_area_m2: f64,
    pub land_area_m2: f64,
    pub ground_cover_ratio: f64,
    pub nameplate_dc_kw: f64,
    pub nameplate_ac_kw: f64,
    pub dc_ac_ratio: f64,
    /// The front face's light plus the back's, the back counted at the module's bifaciality, as it
    /// arrives at the glass
    pub annual_poa_kwh_per_m2: f64,
    /// The back's light, at the module's bifaciality, over the front's, both as they arrive
    pub bifacial_gain_fraction: f64,
    /// The share of the array's light, the front plus the back at the module's bifaciality, that
    /// its rows, or a dual-axis array's panels, take from each other, against the same faces with no
    /// neighbors over the same ground: the beam and circumsolar light the neighbors shade (and the
    /// diodes' share under the bypass-diode model), and the sky, horizon band and ground they hide,
    /// net of the light their glass mirrors back to each other. It reads the light as it arrives
    pub row_shading_loss_fraction: f64,
    pub system_loss_fraction: f64,
    pub annual_dc_kwh: f64,
    pub annual_ac_kwh: f64,
    pub clipping_loss_kwh: f64,
    pub clipping_loss_fraction: f64,
    pub specific_yield_kwh_per_kwp: f64,
    pub performance_ratio: f64,
    /// The same year's AC through the other cell-temperature model, from the same light, which the
    /// energy ratio reads to measure what the choice of model moves
    pub alternate_ac_kwh: f64,
}

/// One face's light this hour, W/m2, each at or above zero
#[derive(Debug, Clone, Copy, Default)]
struct Lit {
    /// What arrives at the face's glass
    arriving: f64,
    /// What goes through it
    through: f64,
}

fn fraction_of(part: f64, whole: f64) -> f64 {
    if whole > 0.0 {
        part / whole
    } else {
        0.0
    }
}

/// The faces' views of their surroundings, which depend on the row's tilt and layout and on
/// nothing about the hour. A fixed row stands at one tilt all year, so these are computed once
/// and read back every hour after. A tracker's change with its pose. On a sloped axis the views
/// also read the row's turn across the axis, which keys them beside the tilt
struct PoseViews {
    tilt_deg: f64,
    /// The row's turn across a sloped axis, None on every other row
    turn_deg: Option<f64>,
    rows: Option<RowSpacing>,
    /// A face with a row standing in front of it, None where no row has a neighbor
    front: Option<FaceViews>,
    back: Option<FaceViews>,
    /// A face with no row in front of it, as an edge row's outer face and a lone row's faces
    /// stand. Its ground is the rows' own, and with row shading off it's a row alone on open
    /// ground
    open_front: FaceViews,
    open_back: FaceViews,
}

fn outer_views(tilt_deg: f64, rows: Option<RowSpacing>) -> FaceViews {
    match rows {
        Some(spacing) => FaceViews::outer(tilt_deg, spacing),
        None => FaceViews::new(tilt_deg, None),
    }
}

/// The share of each face that has a row in front of it. Of `n` rows, `n - 1` have a neighbor on
/// the side a face looks to, and the outer row's face looks out over open ground, so one row has
/// no neighbors at all. The row ahead shades and hides that share of the faces, and the rest
/// collect what an open row does
fn neighbor_share(row_count: usize, row_shading: bool) -> f64 {
    if !row_shading || row_count < 2 {
        return 0.0;
    }
    (row_count - 1) as f64 / row_count as f64
}

/// The rows the faces see around them this hour, a pitch apart, at the height of the row's center,
/// which is what pvlib's view factors are laid out from. For a sloped axis that's the axis's
/// midpoint, and the faces read the rows in the plane across the axis, where they stand level with
/// each other. A dual-axis array's panels see their neighbors on their grid (`grid.rs`) and come
/// here only where the grid has no length to stand on
fn row_spacing(array: &PvArray, orientation: &SurfaceOrientation, gcr: f64) -> RowSpacing {
    let height_m = row_center_height_m(array, orientation.rotation_deg.abs());
    RowSpacing {
        gcr,
        height_m,
        pitch_m: array.geometry.pitch_m,
    }
}

/// The front and the back of a single axis that slopes, with the sun, in the plane across the axis,
/// where the rows shade and hide each other. Every other row has none, and its faces are read at
/// their own tilt and facing.
///
/// The sun's angle there is the ideal rotation, read for the geometric elevation the pose is made
/// from. The front looks to the side the row turned toward, and the back to the other side
fn across_axis(
    array: &PvArray,
    orientation: &SurfaceOrientation,
    geometric_elevation_deg: f64,
    solar_azimuth_deg: f64,
) -> Option<(AcrossAxis, AcrossAxis)> {
    match array.tracker {
        Tracker::SingleAxis {
            axis_tilt_deg,
            axis_azimuth_deg,
            ..
        } if axis_tilt_deg != 0.0 => {
            let sun_deg = ideal_rotation_deg(
                axis_tilt_deg,
                axis_azimuth_deg,
                geometric_elevation_deg,
                solar_azimuth_deg,
            );
            let side = if orientation.rotation_deg >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let turn_deg = orientation.rotation_deg.abs();
            Some((
                AcrossAxis {
                    tilt_deg: turn_deg,
                    sun_deg: side * sun_deg,
                },
                AcrossAxis {
                    tilt_deg: 180.0 - turn_deg,
                    sun_deg: -side * sun_deg,
                },
            ))
        }
        _ => None,
    }
}

/// One array's year at a site at `latitude_deg`, which the crop-favoring schedule reads its solar
/// time with
pub fn run_annual_chain(
    array: &PvArray,
    hours: &[ChainHour],
    options: &PvChainOptions,
    latitude_deg: f64,
) -> ArrayEnergy {
    let gcr = ground_cover_ratio(array.geometry.collector_width_m, array.geometry.pitch_m);
    let aperture_m2 = aperture_area_m2(array);
    // a row on a sloped axis stands on the ground its plan length covers, which is its length along
    // the axis times the cosine of the axis tilt. A level axis and every other mode read 1
    let axis_tilt_deg = axis_slope_deg(&array.tracker);
    let plan_share = cos_deg(axis_tilt_deg);
    let dc_nameplate = nameplate_dc_kw(array);
    let ac_nameplate = nameplate_ac_kw(dc_nameplate, Some(options.dc_ac_ratio));
    let inverter_dc_kw =
        inverter_dc_rating_kw(dc_nameplate, options.dc_ac_ratio, Some(options.inverter));
    let derate = loss_derate_factor(&options.losses);
    // a module with no rear cells, or the chain told not to count them, has no back to compute
    let bifaciality = if options.bifacial {
        array.module.bifaciality_factor.max(0.0)
    } else {
        0.0
    };

    let neighbors = neighbor_share(array.geometry.row_count, options.row_shading);
    // the front's shade costs it the blocks of this array's own modules, which stand in portrait
    // when their long side runs up the slope
    let front_direct = options.direct_light.for_modules(
        u32::try_from(module_stack_count(array)).unwrap_or(u32::MAX),
        array.module.height_m >= array.module.width_m,
    );

    let mut front_wh = 0.0;
    let mut rear_wh = 0.0;
    // the same faces with no neighbors, which the rows' loss to each other is measured against,
    // and that loss hour by hour, so rows with no neighbors lose exactly nothing
    let mut open_wh = 0.0;
    let mut taken_wh = 0.0;
    let mut dc_kwh = 0.0;
    let mut ac_kwh = 0.0;
    let mut alternate_ac_kwh = 0.0;
    let mut clipped_kwh = 0.0;
    let alternate_model = match options.cell_temperature_model {
        CellTemperatureModel::Faiman => CellTemperatureModel::Sapm,
        CellTemperatureModel::Sapm => CellTemperatureModel::Faiman,
    };
    let mut views: Option<PoseViews> = None;
    // a dual-axis array's panels shade and hide each other where they stand on their grid, and every
    // other mode's rows as rows that never end
    let mut grid = match array.tracker {
        Tracker::DualAxis { .. } if options.row_shading => {
            PanelGrid::new(array, front_direct, bifaciality > 0.0)
                .map(|grid| grid.under(options.cover))
        }
        _ => None,
    };

    for (i, hour) in hours.iter().enumerate() {
        let ghi_wm2 = hour.sample.ghi_wm2;
        let apparent_elevation_deg = hour.sample.apparent_elevation_deg;
        if ghi_wm2 <= 0.0 || apparent_elevation_deg <= 0.0 {
            continue;
        }

        let geometric_elevation_deg = hour.sample.geometric_elevation_deg;
        let solar_azimuth_deg = hour.azimuth_deg;
        let orientation = surface_orientation(
            array,
            geometric_elevation_deg,
            solar_azimuth_deg,
            latitude_deg,
        );
        // snow is the brightest surface the ground ever has and a tilted row's back looks mostly
        // at the ground, so this is read fresh every hour
        let ground_albedo = match options.snow_cover.get(i) {
            None => options.ground_albedo,
            Some(cover) => albedo_under_snow(options.ground_albedo, f64::from(*cover)),
        };

        let apparent_zenith_deg = 90.0 - apparent_elevation_deg;
        let dhi_wm2 = hour.sample.dhi_wm2;
        let state = perez_sky_state(&TranspositionInput {
            dni_wm2: hour.sample.dni_wm2,
            dhi_wm2,
            ghi_wm2,
            zenith_deg: apparent_zenith_deg,
            // recomputed here, because the sample carries the pressure-corrected air mass DIRINT
            // wants and Perez is fitted against the sea-level one. Same formula and same zenith,
            // so the two agree wherever pressure is 1013.25 mb
            relative_air_mass: relative_air_mass(apparent_zenith_deg),
            extraterrestrial_normal_wm2: hour.sample.extraterrestrial_normal_wm2,
            surface_tilt_deg: orientation.tilt_deg,
            surface_azimuth_deg: orientation.surface_azimuth_deg,
            solar_azimuth_deg,
            ground_albedo,
        });
        let sky = SkyLight::from_perez(
            hour.sample.dni_wm2,
            ghi_wm2,
            dhi_wm2,
            apparent_zenith_deg,
            &state,
        );
        let sun = Sun {
            azimuth_deg: solar_azimuth_deg,
            apparent_zenith_deg,
            geometric_zenith_deg: 90.0 - geometric_elevation_deg,
        };

        let ground = Ground {
            albedo: ground_albedo,
            rear_reflectance: array.module.rear_reflectance,
        };
        // each face's light, and what the same face would get with no neighbors
        let (front, open_front_wm2, back, open_back_wm2) = match grid.as_mut() {
            Some(grid) => {
                let light = grid.light(&orientation, sun, sky, ground);
                (
                    Lit {
                        arriving: light.front_wm2,
                        through: light.front_through_wm2,
                    },
                    light.open_front_wm2,
                    Lit {
                        arriving: light.back_wm2,
                        through: light.back_through_wm2,
                    },
                    light.open_back_wm2,
                )
            }
            None => {
                let rows = options
                    .row_shading
                    .then(|| row_spacing(array, &orientation, gcr));
                // with no rows to shade each other there's nothing to read across the axis
                let across = rows.and_then(|_| {
                    across_axis(
                        array,
                        &orientation,
                        geometric_elevation_deg,
                        solar_azimuth_deg,
                    )
                });
                let (front_across, back_across) = across.unzip();
                let turn_deg = front_across.map(|front| front.tilt_deg);
                let front_face = Face {
                    tilt_deg: orientation.tilt_deg,
                    azimuth_deg: orientation.surface_azimuth_deg,
                };
                // the back is the same plate seen from behind
                let back_face = Face {
                    tilt_deg: 180.0 - orientation.tilt_deg,
                    azimuth_deg: normalize_degrees(orientation.surface_azimuth_deg + 180.0),
                };
                let pose = match (views.take(), rows, across) {
                    (Some(kept), _, _)
                        if kept.tilt_deg == front_face.tilt_deg
                            && kept.turn_deg == turn_deg
                            && kept.rows == rows =>
                    {
                        kept
                    }
                    (_, Some(spacing), Some((front, back))) => PoseViews {
                        tilt_deg: front_face.tilt_deg,
                        turn_deg,
                        rows,
                        front: (neighbors > 0.0).then(|| {
                            FaceViews::sloped(
                                front_face.tilt_deg,
                                front.tilt_deg,
                                axis_tilt_deg,
                                spacing,
                            )
                        }),
                        back: (neighbors > 0.0 && bifaciality > 0.0).then(|| {
                            FaceViews::sloped(
                                back_face.tilt_deg,
                                back.tilt_deg,
                                axis_tilt_deg,
                                spacing,
                            )
                        }),
                        open_front: FaceViews::sloped_outer(
                            front_face.tilt_deg,
                            front.tilt_deg,
                            spacing,
                        ),
                        open_back: FaceViews::sloped_outer(
                            back_face.tilt_deg,
                            back.tilt_deg,
                            spacing,
                        ),
                    },
                    _ => PoseViews {
                        tilt_deg: front_face.tilt_deg,
                        turn_deg,
                        rows,
                        front: rows
                            .filter(|_| neighbors > 0.0)
                            .map(|spacing| FaceViews::new(front_face.tilt_deg, Some(spacing))),
                        back: rows
                            .filter(|_| neighbors > 0.0 && bifaciality > 0.0)
                            .map(|spacing| FaceViews::new(back_face.tilt_deg, Some(spacing))),
                        open_front: outer_views(front_face.tilt_deg, rows),
                        open_back: outer_views(back_face.tilt_deg, rows),
                    },
                };

                // a face's sum is held at zero as the front's always was, because the even sky goes
                // negative on the few hours where Perez's circumsolar fraction passes 1. The back
                // always pays the linear share of its shade, which is all pvlib's infinite sheds has
                let light = |face: Face,
                             across: Option<AcrossAxis>,
                             views: &FaceViews,
                             direct: DirectLightModel| {
                    let views = views.under(options.cover);
                    let light = match across {
                        Some(across) => {
                            sloped_face_light(face, across, sun, sky, &views, ground, direct)
                        }
                        None => face_light(face, sun, sky, &views, ground, direct),
                    };
                    Lit {
                        arriving: light.total_wm2().max(0.0),
                        through: light.through_wm2.max(0.0),
                    }
                };
                // a face with a row ahead on `neighbors` of the faces and open on the rest
                let blend = |between: Lit, open: Lit| Lit {
                    arriving: neighbors * between.arriving + (1.0 - neighbors) * open.arriving,
                    through: neighbors * between.through + (1.0 - neighbors) * open.through,
                };
                let open_front = light(
                    front_face,
                    front_across,
                    &pose.open_front,
                    DirectLightModel::Linear,
                );
                let front = match &pose.front {
                    Some(between) => blend(
                        light(front_face, front_across, between, front_direct),
                        open_front,
                    ),
                    None => open_front,
                };
                let (open_back_wm2, back) = if bifaciality > 0.0 {
                    let open = light(
                        back_face,
                        back_across,
                        &pose.open_back,
                        DirectLightModel::Linear,
                    );
                    let blended = match &pose.back {
                        Some(between) => blend(
                            light(back_face, back_across, between, DirectLightModel::Linear),
                            open,
                        ),
                        None => open,
                    };
                    (open.arriving, blended)
                } else {
                    (0.0, Lit::default())
                };
                views = Some(pose);
                (front, open_front.arriving, back, open_back_wm2)
            }
        };
        let rear_wm2 = bifaciality * back.arriving;
        let effective_wm2 = front.arriving + rear_wm2;
        let through_wm2 = front.through + bifaciality * back.through;

        // the hour's DC and AC at one model's cell temperature
        let power = |model: CellTemperatureModel| {
            let cell_c = cell_temperature(
                model,
                effective_wm2,
                hour.dry_bulb_c,
                hour.wind_speed_ms,
                options.faiman,
                options.sapm,
            );
            let dc_kw =
                pvwatts_dc(through_wm2, cell_c, dc_nameplate, options.gamma_pdc_per_c) * derate;
            (
                dc_kw,
                pvwatts_ac(dc_kw, inverter_dc_kw, Some(options.inverter)),
            )
        };
        let (dc_kw, inverter_output) = power(options.cell_temperature_model);
        let (_, alternate_output) = power(alternate_model);

        front_wh += front.arriving;
        rear_wh += rear_wm2;
        let open_effective_wm2 = open_front_wm2 + bifaciality * open_back_wm2;
        open_wh += open_effective_wm2;
        taken_wh += open_effective_wm2 - effective_wm2;
        dc_kwh += dc_kw;
        ac_kwh += inverter_output.ac_kw;
        alternate_ac_kwh += alternate_output.ac_kw;
        clipped_kwh += inverter_output.clipped_kw;
    }

    let annual_poa_kwh_per_m2 = (front_wh + rear_wh) / WH_TO_KWH;
    ArrayEnergy {
        module_count: module_count(array) as f64,
        aperture_area_m2: aperture_m2,
        land_area_m2: if gcr > 0.0 {
            aperture_m2 / gcr * plan_share
        } else {
            0.0
        },
        ground_cover_ratio: gcr,
        nameplate_dc_kw: dc_nameplate,
        nameplate_ac_kw: ac_nameplate,
        dc_ac_ratio: options.dc_ac_ratio,
        annual_poa_kwh_per_m2,
        bifacial_gain_fraction: fraction_of(rear_wh, front_wh),
        row_shading_loss_fraction: fraction_of(taken_wh, open_wh),
        system_loss_fraction: 1.0 - derate,
        annual_dc_kwh: dc_kwh,
        annual_ac_kwh: ac_kwh,
        clipping_loss_kwh: clipped_kwh,
        clipping_loss_fraction: fraction_of(clipped_kwh, ac_kwh + clipped_kwh),
        specific_yield_kwh_per_kwp: if dc_nameplate > 0.0 {
            ac_kwh / dc_nameplate
        } else {
            0.0
        },
        performance_ratio: fraction_of(ac_kwh, dc_nameplate * annual_poa_kwh_per_m2),
        alternate_ac_kwh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Vec2M;
    use crate::geometry::{ModuleSpec, RowGeometry, Tracker};
    use crate::pv::sheds::shaded_fraction_across;
    use crate::transposition::perez_transposition_1990;

    const LATITUDE_DEG: f64 = 40.0;
    const ALBEDO: f64 = 0.25;

    fn array(tracker: Tracker, pitch_m: f64) -> PvArray {
        PvArray {
            geometry: RowGeometry {
                collector_width_m: 2.0,
                pitch_m,
                row_length_m: 20.0,
                row_count: 3,
                modules_per_row: 10,
                clearance_height_m: 1.5,
                row_azimuth_deg: 0.0,
                origin_m: Vec2M { x_m: 0.0, y_m: 0.0 },
            },
            tracker,
            module: ModuleSpec {
                width_m: 1.0,
                height_m: 2.0,
                nameplate_wp: 400.0,
                bifaciality_factor: 0.7,
                transmittance_fraction: 0.0,
                rear_reflectance: 0.05,
            },
        }
    }

    fn fixed() -> Tracker {
        Tracker::Fixed {
            tilt_deg: 30.0,
            surface_azimuth_deg: 180.0,
        }
    }

    fn single_axis(backtracking: bool) -> Tracker {
        Tracker::SingleAxis {
            horizontal_ns: true,
            axis_tilt_deg: 0.0,
            axis_azimuth_deg: 180.0,
            max_rotation_deg: 60.0,
            backtracking,
            panels_above_axis_m: 0.0,
        }
    }

    /// An axis sloping 20 degrees down toward the south, along the rows
    fn sloped_axis() -> Tracker {
        Tracker::SingleAxis {
            horizontal_ns: false,
            axis_tilt_deg: 20.0,
            axis_azimuth_deg: 180.0,
            max_rotation_deg: 60.0,
            backtracking: false,
            panels_above_axis_m: 0.0,
        }
    }

    fn dual_axis() -> Tracker {
        Tracker::DualAxis {
            max_rotation_deg: 60.0,
            min_elevation_deg: 5.0,
        }
    }

    fn crop_favoring_edge_on() -> Tracker {
        Tracker::CropFavoring {
            axis_azimuth_deg: 180.0,
            max_rotation_deg: 60.0,
            backtracking: true,
            track_from_solar_hour: 12.0,
            track_until_solar_hour: 12.0,
            panels_above_axis_m: 0.0,
        }
    }

    /// Elevation, azimuth, DNI and DHI, the sun at least 5 degrees up and the zenith at most 85,
    /// morning, noon and evening
    const SUNS: [(f64, f64, f64, f64); 10] = [
        (70.0, 180.0, 900.0, 90.0),
        (50.0, 120.0, 850.0, 110.0),
        (35.0, 230.0, 700.0, 140.0),
        (20.0, 95.0, 450.0, 130.0),
        (12.0, 265.0, 250.0, 90.0),
        (60.0, 150.0, 300.0, 200.0),
        (45.0, 210.0, 60.0, 180.0),
        (30.0, 100.0, 0.0, 120.0),
        (8.0, 80.0, 120.0, 40.0),
        (25.0, 280.0, 500.0, 110.0),
    ];

    fn hours() -> Vec<ChainHour> {
        SUNS.iter()
            .map(|&(elevation, azimuth, dni, dhi)| ChainHour {
                sample: DecompositionSample {
                    utc_millis: 0.0,
                    ghi_wm2: dni * (elevation * crate::math::DEG_TO_RAD).sin() + dhi,
                    dni_wm2: dni,
                    dhi_wm2: dhi,
                    geometric_elevation_deg: elevation,
                    apparent_elevation_deg: elevation + 0.02,
                    absolute_air_mass: 1.5,
                    extraterrestrial_normal_wm2: 1361.0,
                },
                azimuth_deg: azimuth,
                dry_bulb_c: 15.0,
                wind_speed_ms: 2.0,
            })
            .collect()
    }

    fn close(got: f64, want: f64) -> bool {
        (got - want).abs() <= 1e-9_f64.max(1e-9 * want.abs())
    }

    /// The first of `SUNS`' hours, the sun moved to `elevation` and `azimuth_deg`
    fn sun_at(elevation: f64, azimuth_deg: f64) -> ChainHour {
        let mut hour = hours()[0];
        hour.sample.geometric_elevation_deg = elevation;
        hour.sample.apparent_elevation_deg = elevation + 0.02;
        hour.azimuth_deg = azimuth_deg;
        hour
    }

    /// With `row_shading` off the row has no neighbors: each face is a plane to Perez 1990, the
    /// back at `180 - tilt` and `azimuth + 180`, and the year's light is the front's plus the
    /// back's at the module's bifaciality
    #[test]
    fn row_shading_off_reads_the_perez_transposition_on_both_faces() {
        let options = PvChainOptions {
            row_shading: false,
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        for tracker in [
            fixed(),
            single_axis(true),
            single_axis(false),
            sloped_axis(),
            dual_axis(),
        ] {
            let array = array(tracker, 6.0);
            let hours = hours();
            let (mut front_wh, mut rear_wh) = (0.0, 0.0);
            for hour in &hours {
                let apparent_zenith = 90.0 - hour.sample.apparent_elevation_deg;
                let pose = surface_orientation(
                    &array,
                    hour.sample.geometric_elevation_deg,
                    hour.azimuth_deg,
                    LATITUDE_DEG,
                );
                let plane = |tilt_deg, azimuth_deg| {
                    perez_transposition_1990(&TranspositionInput {
                        dni_wm2: hour.sample.dni_wm2,
                        dhi_wm2: hour.sample.dhi_wm2,
                        ghi_wm2: hour.sample.ghi_wm2,
                        zenith_deg: apparent_zenith,
                        relative_air_mass: relative_air_mass(apparent_zenith),
                        extraterrestrial_normal_wm2: 1361.0,
                        surface_tilt_deg: tilt_deg,
                        surface_azimuth_deg: azimuth_deg,
                        solar_azimuth_deg: hour.azimuth_deg,
                        ground_albedo: ALBEDO,
                    })
                    .global_wm2
                };
                front_wh += plane(pose.tilt_deg, pose.surface_azimuth_deg);
                rear_wh += 0.7
                    * plane(
                        180.0 - pose.tilt_deg,
                        normalize_degrees(pose.surface_azimuth_deg + 180.0),
                    );
            }
            let energy = run_annual_chain(&array, &hours, &options, LATITUDE_DEG);
            assert!(
                close(energy.annual_poa_kwh_per_m2, (front_wh + rear_wh) / 1000.0),
                "{tracker:?}"
            );
            assert!(close(energy.bifacial_gain_fraction, rear_wh / front_wh));
            assert_eq!(energy.row_shading_loss_fraction, 0.0);
        }
    }

    /// A module with no rear cells, or the chain told not to count them, has no back at all
    #[test]
    fn without_a_bifacial_module_the_year_is_the_front_alone() {
        let array = array(fixed(), 6.0);
        let both = PvChainOptions::default();
        let front_only = PvChainOptions {
            bifacial: false,
            ..PvChainOptions::default()
        };
        let mut monofacial = array;
        monofacial.module.bifaciality_factor = 0.0;
        let hours = hours();
        let with_back = run_annual_chain(&array, &hours, &both, LATITUDE_DEG);
        let without = run_annual_chain(&array, &hours, &front_only, LATITUDE_DEG);
        let none = run_annual_chain(&monofacial, &hours, &both, LATITUDE_DEG);
        assert!(with_back.bifacial_gain_fraction > 0.0);
        assert_eq!(without.bifacial_gain_fraction, 0.0);
        assert_eq!(none.bifacial_gain_fraction, 0.0);
        assert_eq!(without.annual_poa_kwh_per_m2, none.annual_poa_kwh_per_m2);
        assert!(with_back.annual_poa_kwh_per_m2 > without.annual_poa_kwh_per_m2);
    }

    /// The views a fixed row keeps from hour to hour, and a tracker's, which change with its
    /// tilt, have to leave every hour the number it has alone: the year is the sum of its hours
    #[test]
    fn the_year_is_the_sum_of_its_hours_whether_the_views_are_kept_or_made_again() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        for tracker in [
            fixed(),
            single_axis(true),
            single_axis(false),
            sloped_axis(),
            // an upright axis holds every turn at one tilt in space, so only the turn tells one
            // hour's views from the next
            Tracker::SingleAxis {
                horizontal_ns: false,
                axis_tilt_deg: 90.0,
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 60.0,
                backtracking: false,
                panels_above_axis_m: 0.0,
            },
            dual_axis(),
        ] {
            let array = array(tracker, 4.5);
            let hours = hours();
            let whole = run_annual_chain(&array, &hours, &options, LATITUDE_DEG);
            let (mut poa, mut dc) = (0.0, 0.0);
            for hour in &hours {
                let one = run_annual_chain(&array, &[*hour], &options, LATITUDE_DEG);
                poa += one.annual_poa_kwh_per_m2;
                dc += one.annual_dc_kwh;
            }
            assert!(close(whole.annual_poa_kwh_per_m2, poa), "{tracker:?}");
            assert!(close(whole.annual_dc_kwh, dc), "{tracker:?}");
        }
    }

    /// Rows that never end hide beam, sky and ground from a face, so a tight pitch costs the
    /// front light and a wide one gives it back, short of the row with no neighbors
    #[test]
    fn the_row_ahead_costs_the_front_light_and_a_wide_pitch_gives_it_back() {
        let options = PvChainOptions {
            bifacial: false,
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let open = PvChainOptions {
            row_shading: false,
            ..options.clone()
        };
        let year = |pitch_m: f64, options: &PvChainOptions| {
            run_annual_chain(&array(fixed(), pitch_m), &hours(), options, LATITUDE_DEG)
                .annual_poa_kwh_per_m2
        };
        let (tight, middle, wide, alone) = (
            year(2.5, &options),
            year(6.0, &options),
            year(60.0, &options),
            year(6.0, &open),
        );
        assert!(tight < middle && middle < wide);
        // what's left between the widest pitch and a row alone is Perez's horizon band, which
        // neighbors hide however far off they stand
        assert!(wide < alone && wide > alone * 0.97);
    }

    /// The bypass-diode model costs the front more light than the linear one wherever the row
    /// ahead shades it, and the same where none does. The back keeps the linear share
    #[test]
    fn the_martinez_model_costs_a_shaded_front_more_light_and_an_unshaded_one_none() {
        let linear = PvChainOptions {
            ground_albedo: ALBEDO,
            direct_light: DirectLightModel::Linear,
            ..PvChainOptions::default()
        };
        let martinez = PvChainOptions {
            direct_light: DirectLightModel::Martinez {
                blocks_across: 3,
                block_rows: 2,
            },
            ..linear.clone()
        };
        let run = |pitch_m: f64, options: &PvChainOptions| {
            run_annual_chain(&array(fixed(), pitch_m), &hours(), options, LATITUDE_DEG)
        };
        let (shaded_linear, shaded_martinez) = (run(2.5, &linear), run(2.5, &martinez));
        assert!(shaded_linear.row_shading_loss_fraction > 0.0);
        assert!(shaded_martinez.annual_poa_kwh_per_m2 < shaded_linear.annual_poa_kwh_per_m2);
        assert!(
            shaded_martinez.row_shading_loss_fraction > shaded_linear.row_shading_loss_fraction
        );
        // no shadow reaches the next row at this pitch, with these suns, so the two models agree
        // to the bit, the rows' loss to each other included
        let (open_linear, open_martinez) = (run(60.0, &linear), run(60.0, &martinez));
        assert_eq!(open_linear, open_martinez);
    }

    /// The back pays the linear share of its shade whichever model the front has. An upright row
    /// facing east takes the afternoon sun on its back alone, where the row behind shades about
    /// half of it, so those hours read the same under both models. The same suns mirrored onto its
    /// front don't
    #[test]
    fn the_back_pays_the_linear_share_of_its_shade_under_either_model() {
        let linear = PvChainOptions {
            ground_albedo: ALBEDO,
            direct_light: DirectLightModel::Linear,
            ..PvChainOptions::default()
        };
        let martinez = PvChainOptions {
            direct_light: DirectLightModel::Martinez {
                blocks_across: 3,
                block_rows: 2,
            },
            ..linear.clone()
        };
        let upright = Tracker::Fixed {
            tilt_deg: 90.0,
            surface_azimuth_deg: 90.0,
        };
        let run = |suns: &[ChainHour], options: &PvChainOptions| {
            run_annual_chain(&array(upright, 2.5), suns, options, LATITUDE_DEG)
        };
        let afternoon = [sun_at(20.0, 250.0), sun_at(12.0, 265.0)];
        assert_eq!(run(&afternoon, &linear), run(&afternoon, &martinez));
        let morning = [sun_at(20.0, 110.0), sun_at(12.0, 95.0)];
        assert!(
            run(&morning, &martinez).annual_poa_kwh_per_m2
                < run(&morning, &linear).annual_poa_kwh_per_m2
        );
    }

    /// An upright row facing east between neighbors. The morning sun is on its front and the
    /// afternoon sun on its back, so the back out-collects the front in the afternoon only
    #[test]
    fn an_upright_row_collects_the_sun_on_the_face_that_looks_at_it() {
        let array = array(
            Tracker::Fixed {
                tilt_deg: 90.0,
                surface_azimuth_deg: 90.0,
            },
            6.0,
        );
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let hour = |azimuth_deg: f64| ChainHour {
            azimuth_deg,
            ..hours()[0]
        };
        let morning = run_annual_chain(&array, &[hour(100.0)], &options, LATITUDE_DEG);
        let afternoon = run_annual_chain(&array, &[hour(260.0)], &options, LATITUDE_DEG);
        assert!(morning.bifacial_gain_fraction < 0.5, "{morning:?}");
        assert!(afternoon.bifacial_gain_fraction > 1.5, "{afternoon:?}");
    }

    /// A bright sky under a low sun, where Perez's circumsolar fraction passes 1 and the even sky
    /// is negative. A face turned from the sun would collect less than nothing, and is held at
    /// nothing. Rows facing north and south put one face or the other away from the sun
    #[test]
    fn a_face_the_odd_sky_would_take_below_zero_collects_nothing() {
        let odd_hour = ChainHour {
            sample: DecompositionSample {
                utc_millis: 0.0,
                ghi_wm2: 300.0 * (6.0_f64.to_radians()).sin() + 400.0,
                dni_wm2: 300.0,
                dhi_wm2: 400.0,
                geometric_elevation_deg: 6.0,
                apparent_elevation_deg: 6.02,
                absolute_air_mass: 9.0,
                extraterrestrial_normal_wm2: 1361.0,
            },
            azimuth_deg: 180.0,
            dry_bulb_c: 15.0,
            wind_speed_ms: 2.0,
        };
        for (surface_azimuth_deg, bifacial) in [(0.0, false), (180.0, true)] {
            let array = array(
                Tracker::Fixed {
                    tilt_deg: 60.0,
                    surface_azimuth_deg,
                },
                6.0,
            );
            let options = PvChainOptions {
                bifacial,
                ground_albedo: 0.0,
                ..PvChainOptions::default()
            };
            let energy = run_annual_chain(&array, &[odd_hour], &options, LATITUDE_DEG);
            assert!(energy.annual_poa_kwh_per_m2 >= 0.0, "{energy:?}");
            assert!(energy.bifacial_gain_fraction >= 0.0, "{energy:?}");
            assert!(energy.annual_dc_kwh >= 0.0, "{energy:?}");
        }
    }

    /// The default counts the front's shade through the blocks of the array's own half-cut
    /// modules: a year with it is a year with Martinez's model at those blocks, to the bit, for a
    /// stack of one or two portrait modules and for one landscape module
    #[test]
    fn the_default_options_count_shade_through_the_arrays_own_half_cut_modules() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        assert_eq!(options.direct_light, DirectLightModel::HalfCutModules);
        let with = |blocks_across, block_rows| PvChainOptions {
            direct_light: DirectLightModel::Martinez {
                blocks_across,
                block_rows,
            },
            ..options.clone()
        };
        // the helper's modules are 1 m wide and 2 m long, so its 2 m collector is one portrait module
        let portrait = array(single_axis(false), 4.0);
        let two_high = PvArray {
            geometry: RowGeometry {
                collector_width_m: 4.0,
                ..portrait.geometry
            },
            ..portrait
        };
        let landscape = PvArray {
            geometry: RowGeometry {
                collector_width_m: 1.0,
                ..portrait.geometry
            },
            module: ModuleSpec {
                width_m: 2.0,
                height_m: 1.0,
                ..portrait.module
            },
            ..portrait
        };
        for (array, blocks) in [
            (portrait, with(3, 2)),
            (two_high, with(3, 4)),
            (landscape, with(2, 3)),
        ] {
            let year = run_annual_chain(&array, &hours(), &options, LATITUDE_DEG);
            assert!(year.row_shading_loss_fraction > 0.0, "{year:?}");
            assert_eq!(
                year,
                run_annual_chain(&array, &hours(), &blocks, LATITUDE_DEG)
            );
        }
    }

    /// One row has no neighbors: nothing shades it or hides its sky and horizon, so it loses
    /// nothing to other rows. A dual-axis array's module columns are each other's neighbors, so for
    /// it the one with none is a single panel. The ground it sees is its own, shaded where its
    /// shadow falls, so it collects less than the textbook plane that sees only sunlit ground
    #[test]
    fn one_row_has_no_neighbors_to_shade_or_hide_anything() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let plane = PvChainOptions {
            row_shading: false,
            ..options.clone()
        };
        for tracker in [
            fixed(),
            single_axis(true),
            single_axis(false),
            sloped_axis(),
            dual_axis(),
        ] {
            let mut one = array(tracker, 6.0);
            one.geometry.row_count = 1;
            if matches!(tracker, Tracker::DualAxis { .. }) {
                one.geometry.modules_per_row = 1;
            }
            let year = run_annual_chain(&one, &hours(), &options, LATITUDE_DEG);
            let open = run_annual_chain(&one, &hours(), &plane, LATITUDE_DEG);
            assert_eq!(year.row_shading_loss_fraction, 0.0, "{tracker:?}");
            assert!(
                year.annual_poa_kwh_per_m2 < open.annual_poa_kwh_per_m2,
                "{tracker:?}"
            );
        }
    }

    /// Of two rows, each face has a row in front of it half the time, so the year's light lands
    /// halfway between one row and rows that never end, which a billion rows stand for
    #[test]
    fn two_rows_land_halfway_between_one_row_and_rows_that_never_end() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let poa = |row_count: usize| {
            let mut rows = array(single_axis(false), 4.0);
            rows.geometry.row_count = row_count;
            run_annual_chain(&rows, &hours(), &options, LATITUDE_DEG).annual_poa_kwh_per_m2
        };
        let (one, two, endless) = (poa(1), poa(2), poa(1_000_000_000));
        assert!(endless < two && two < one, "{one} {two} {endless}");
        let halfway = (one + endless) / 2.0;
        assert!((two - halfway).abs() <= 1e-8 * halfway, "{two} {halfway}");
    }

    /// Backtracking keeps the beam off the next row, and the rows still take sky and ground light
    /// from each other, which their loss to each other counts
    #[test]
    fn backtracking_rows_still_lose_the_sky_and_ground_they_hide_from_each_other() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let year = run_annual_chain(
            &array(single_axis(true), 6.0),
            &hours(),
            &options,
            LATITUDE_DEG,
        );
        assert!(year.row_shading_loss_fraction > 0.0);
    }

    /// (axis tilt, axis azimuth, the row's turn, sun elevation, sun azimuth, pitch in m, whether
    /// it's the back, the shaded share), at a ground cover ratio of 3.524 m of row over the pitch
    type AcrossRow = (f64, f64, f64, f64, f64, f64, bool, f64);

    /// pvlib 0.16.1's `shading.shaded_fraction1d` with the axis tilt, which answers for the front
    /// with the sun over the plane the axes lie in
    #[rustfmt::skip]
    const ACROSS_PVLIB: [AcrossRow; 9] = [
        (20.0, 180.0, -55.0, 2.0, 123.2, 9.0, false, 0.3074861257384296),
        (20.0, 180.0, -55.0, 13.3, 115.2, 9.0, false, 0.013551944222988999),
        (20.0, 180.0, -55.0, 25.0, 110.0, 5.0, false, 0.2761402704548892),
        (20.0, 180.0, -30.0, 25.0, 110.0, 5.0, false, 0.17140437893443472),
        (20.0, 180.0, 40.0, 10.0, 240.0, 5.0, false, 0.41354193216134194),
        (-15.0, 180.0, -60.0, 18.0, 150.0, 6.0, false, 0.680387160751547),
        (20.0, 90.0, 55.0, 30.0, 200.0, 9.0, false, 0.0),
        (20.0, 90.0, 35.0, 8.0, 170.0, 5.0, false, 0.6235991697266604),
        (20.0, 135.0, -50.0, 40.0, 120.0, 5.0, false, 0.0),
    ];

    /// Rays between two long posed rows, for suns under the plane the axes lie in and for the back
    /// face, which pvlib's function doesn't answer
    #[rustfmt::skip]
    const ACROSS_RAYS: [AcrossRow; 10] = [
        (20.0, 180.0, -55.0, 5.0, 60.0, 9.0, false, 0.65560), // the sun under the plane
        (20.0, 180.0, -20.95, 5.0, 60.0, 9.0, false, 0.0),    // the same sun, the backtracked turn
        (20.0, 90.0, 55.0, 14.6, 228.5, 9.0, false, 0.94578), // the sun just under the plane
        (20.0, 90.0, 55.0, 10.0, 250.0, 9.0, false, 0.0),     // the sun far under the plane
        (20.0, 180.0, -60.0, 6.0, 70.0, 5.0, false, 0.96790), // the sun under the plane
        (20.0, 180.0, -55.0, 20.0, 250.0, 5.0, true, 0.0),
        (20.0, 180.0, -30.0, 8.0, 250.0, 5.0, true, 0.0),
        (20.0, 180.0, -55.0, 15.0, 255.0, 3.8, true, 0.38433),
        (20.0, 180.0, -50.0, 4.0, 300.0, 5.0, true, 0.79565), // the sun under the plane
        (20.0, 180.0, 45.0, 12.0, 100.0, 5.0, true, 0.28350),
    ];

    /// The shaded share across a sloped axis, with the face and the sun placed across the axis by
    /// `across_axis`, is pvlib's where its function answers, to 1e-9, and the share that rays
    /// between two long posed rows give where it doesn't, to 1e-4: for a sun under the plane the
    /// axes lie in and for the back face
    #[test]
    fn the_shade_across_a_sloped_axis_matches_pvlib_and_rays_between_two_posed_rows() {
        for (table, tolerance, source) in [
            (ACROSS_PVLIB.as_slice(), 1e-9, "pvlib's"),
            (ACROSS_RAYS.as_slice(), 1e-4, "the rays'"),
        ] {
            for &(
                axis_tilt_deg,
                axis_azimuth_deg,
                turn_deg,
                elevation,
                azimuth,
                pitch_m,
                back,
                want,
            ) in table
            {
                let rows = array(
                    Tracker::SingleAxis {
                        horizontal_ns: false,
                        axis_tilt_deg,
                        axis_azimuth_deg,
                        max_rotation_deg: 60.0,
                        backtracking: false,
                        panels_above_axis_m: 0.0,
                    },
                    pitch_m,
                );
                // `across_axis` reads the turn alone
                let pose = SurfaceOrientation {
                    tilt_deg: 0.0,
                    surface_azimuth_deg: 0.0,
                    rotation_deg: turn_deg,
                };
                let (front_across, back_across) = across_axis(&rows, &pose, elevation, azimuth)
                    .expect("a sloped axis gives a pair");
                let picked = if back { back_across } else { front_across };
                let got = shaded_fraction_across(picked, 3.524 / pitch_m);
                assert!(
                    (got - want).abs() < tolerance,
                    "axis {axis_tilt_deg} toward {axis_azimuth_deg}, turn {turn_deg}, sun \
                     {elevation} up at {azimuth}, pitch {pitch_m}, back {back}: {got} against \
                     {source} {want}"
                );
            }
        }
    }

    /// Backtracking turns a row back until its shadow just clears the next row, in the plane across
    /// the row's axis. On a sloped axis that holds for a sun over the plane the axes lie in and for
    /// one under it, so the front's year is the same under Martinez's model as under the linear
    /// one, which differ only where a shadow falls. With backtracking off the same suns do shade
    /// the front, so the agreement comes from the backtracking
    #[test]
    fn a_backtracking_row_on_a_sloped_axis_stays_out_of_the_row_aheads_shadow() {
        let sloped = |axis_azimuth_deg: f64, backtracking: bool| {
            let mut rows = array(
                Tracker::SingleAxis {
                    horizontal_ns: false,
                    axis_tilt_deg: 20.0,
                    axis_azimuth_deg,
                    max_rotation_deg: 60.0,
                    backtracking,
                    panels_above_axis_m: 0.0,
                },
                4.0,
            );
            // the rows run along their axis
            rows.geometry.row_azimuth_deg = axis_azimuth_deg;
            rows
        };
        // among these suns, 5 up at 60 and 8 up at 300 stand under the plane the axes lie in for
        // the axis toward 180, and 12 up at 265, 14.6 up at 228.5, 10 up at 250 and 8 up at 300 for
        // the axis toward 90
        let mut suns = hours();
        suns.extend([
            sun_at(15.0, 100.0),
            sun_at(5.0, 60.0),
            sun_at(8.0, 300.0),
            sun_at(14.6, 228.5),
            sun_at(10.0, 250.0),
        ]);
        let linear = PvChainOptions {
            ground_albedo: ALBEDO,
            direct_light: DirectLightModel::Linear,
            ..PvChainOptions::default()
        };
        let martinez = PvChainOptions {
            direct_light: DirectLightModel::Martinez {
                blocks_across: 3,
                block_rows: 2,
            },
            ..linear.clone()
        };
        for axis_azimuth_deg in [180.0, 90.0] {
            let year = |backtracking: bool, options: &PvChainOptions| {
                run_annual_chain(
                    &sloped(axis_azimuth_deg, backtracking),
                    &suns,
                    options,
                    LATITUDE_DEG,
                )
            };
            assert_eq!(
                year(true, &martinez),
                year(true, &linear),
                "axis toward {axis_azimuth_deg}"
            );
            assert!(
                year(false, &martinez).annual_poa_kwh_per_m2
                    < year(false, &linear).annual_poa_kwh_per_m2,
                "axis toward {axis_azimuth_deg}"
            );
        }
    }

    /// A year on a sloped axis, held to the figures the chain gave once each part of it had its
    /// own check: the shade against pvlib and rays, the horizon band and the light the glass sends
    /// down against rays and the views against the level ones. None of those reads the views the
    /// chain makes for each face, so none would notice a face's views made from the other face's
    /// tilts, and this does
    #[test]
    fn a_year_on_a_sloped_axis_holds_its_figures() {
        let mut suns = hours();
        // 5 up at 60 stands under the plane the axes lie in
        suns.push(sun_at(5.0, 60.0));
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let year = run_annual_chain(&array(sloped_axis(), 4.0), &suns, &options, LATITUDE_DEG);
        for (name, got, want) in [
            ("light", year.annual_poa_kwh_per_m2, 5.547047064134588),
            (
                "bifacial gain",
                year.bifacial_gain_fraction,
                0.09117529479235238,
            ),
            (
                "loss to the rows",
                year.row_shading_loss_fraction,
                0.1874938576217907,
            ),
        ] {
            assert!(
                (got - want).abs() <= 1e-9 * want.abs(),
                "{name}: {got} against {want}"
            );
        }
    }

    /// With no glass on the modules every mode's year, and a year of upright rows, holds the
    /// figures a chain that counts none gives, and the coated glass takes power off every one while
    /// its mirrored light only adds to what arrives. The years under glass hold their own figures.
    /// All of them are at PVWatts' coefficient for plain modules, so they hold whatever the default
    #[test]
    fn no_glass_holds_the_year_without_it_and_the_glass_takes_power_off_every_mode() {
        let bare = PvChainOptions {
            ground_albedo: ALBEDO,
            cover: ModuleCover::None,
            gamma_pdc_per_c: -0.0047,
            ..PvChainOptions::default()
        };
        let glazed = PvChainOptions {
            cover: ModuleCover::CoatedGlass,
            ..bare.clone()
        };
        // light, bifacial gain, loss to the rows, DC and AC with no glass, then light, DC and AC
        // under the coated glass
        for (tracker, want, under_glass) in [
            (
                fixed(),
                [
                    4.495752098330082,
                    0.11001062120827246,
                    0.022248134112943404,
                    45.93895564326541,
                    43.85761788294734,
                ],
                [4.503626237050342, 44.6018405288531, 42.622277645620855],
            ),
            (
                single_axis(true),
                [
                    5.518763384171523,
                    0.08059048366951382,
                    0.02058204074108701,
                    56.065769822330196,
                    53.798524527878754,
                ],
                [5.522670999637836, 55.464113035927305, 53.217884755712824],
            ),
            (
                sloped_axis(),
                [
                    5.769825683719602,
                    0.08522191685656436,
                    0.04936769421590687,
                    58.211604005293076,
                    55.48018825164521,
                ],
                [5.773826002199246, 57.65472483360869, 55.04247319574251],
            ),
            (
                dual_axis(),
                [
                    4.188077464666414,
                    0.10711721871672746,
                    0.32075260865452104,
                    43.61176542919563,
                    41.83132761609999,
                ],
                [4.194906066505302, 43.14307301574135, 41.377929277511946],
            ),
            (
                crop_favoring_edge_on(),
                [
                    1.8994758737529087,
                    0.41377491213476647,
                    0.07967735842003228,
                    20.365320402940682,
                    19.283886656305228,
                ],
                [1.9084593615789114, 19.23906506555145, 18.188436061217544],
            ),
            (
                // upright rows facing east
                Tracker::Fixed {
                    tilt_deg: 90.0,
                    surface_azimuth_deg: 90.0,
                },
                [
                    3.350302170917588,
                    0.7469748763661171,
                    0.11369472377038325,
                    35.30818935241503,
                    33.802457770942596,
                ],
                [3.3643881834316223, 34.38131319647379, 32.903216523428284],
            ),
        ] {
            let array = array(tracker, 6.0);
            let none = run_annual_chain(&array, &hours(), &bare, LATITUDE_DEG);
            let got = [
                none.annual_poa_kwh_per_m2,
                none.bifacial_gain_fraction,
                none.row_shading_loss_fraction,
                none.annual_dc_kwh,
                none.annual_ac_kwh,
            ];
            for (got, want) in got.into_iter().zip(want) {
                assert!(close(got, want), "{tracker:?}: {got} against {want}");
            }
            let glass = run_annual_chain(&array, &hours(), &glazed, LATITUDE_DEG);
            let got = [
                glass.annual_poa_kwh_per_m2,
                glass.annual_dc_kwh,
                glass.annual_ac_kwh,
            ];
            for (got, want) in got.into_iter().zip(under_glass) {
                assert!(
                    close(got, want),
                    "{tracker:?} under glass: {got} against {want}"
                );
            }
            assert!(glass.annual_dc_kwh < none.annual_dc_kwh, "{tracker:?}");
            assert!(glass.annual_ac_kwh < none.annual_ac_kwh, "{tracker:?}");
            assert!(
                glass.annual_poa_kwh_per_m2 > none.annual_poa_kwh_per_m2,
                "{tracker:?}"
            );
        }
    }

    /// The row's middle stands at the height pvlib's view factors read: halfway up a fixed row's
    /// slope, on a tracker's axis, and for a sloped axis the middle of the axis, half its climb
    /// over the low end at the clearance
    #[test]
    fn the_faces_read_the_row_from_the_height_of_its_middle() {
        let pose = |array: &PvArray, elevation: f64, azimuth: f64| {
            surface_orientation(array, elevation, azimuth, LATITUDE_DEG)
        };
        let fixed_row = array(fixed(), 6.0);
        let spacing = row_spacing(&fixed_row, &pose(&fixed_row, 45.0, 180.0), 2.0 / 6.0);
        assert!((spacing.height_m - (1.5 + 0.5 * 2.0 * 30.0_f64.to_radians().sin())).abs() < 1e-12);
        let level_row = array(single_axis(false), 6.0);
        let spacing = row_spacing(&level_row, &pose(&level_row, 45.0, 120.0), 2.0 / 6.0);
        assert_eq!(spacing.height_m, 1.5);
        // 20 m of row at 20 degrees climbs 6.84 m, so the middle of the axis stands 3.42 m over
        // its low end
        let sloped_row = array(sloped_axis(), 6.0);
        for (elevation, azimuth) in [(45.0, 120.0), (10.0, 80.0), (60.0, 180.0)] {
            let spacing = row_spacing(
                &sloped_row,
                &pose(&sloped_row, elevation, azimuth),
                2.0 / 6.0,
            );
            let middle = 1.5 + 0.5 * 20.0 * 20.0_f64.to_radians().sin();
            assert!(
                (spacing.height_m - middle).abs() < 1e-12,
                "{}",
                spacing.height_m
            );
            assert_eq!(spacing.pitch_m, 6.0);
            assert_eq!(spacing.gcr, 2.0 / 6.0);
        }
    }

    /// One dual-axis panel alone has no neighbors at all, so nothing shades it or hides any of its
    /// view, and its year is the same faces' with no neighbors to the bit: the readout is exactly 0.
    /// Its ground is still the grid's, shaded where the panels' shadows fall, so it collects less
    /// than the plane alone on sunlit ground, as a lone row does
    #[test]
    fn one_dual_axis_panel_alone_loses_nothing() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let plane = PvChainOptions {
            row_shading: false,
            ..options.clone()
        };
        let mut alone = array(dual_axis(), 6.0);
        alone.geometry.row_count = 1;
        alone.geometry.modules_per_row = 1;
        let year = run_annual_chain(&alone, &hours(), &options, LATITUDE_DEG);
        assert_eq!(year.row_shading_loss_fraction, 0.0, "{year:?}");
        let open = run_annual_chain(&alone, &hours(), &plane, LATITUDE_DEG);
        assert!(year.annual_poa_kwh_per_m2 < open.annual_poa_kwh_per_m2);
        // what the energy report says of the array is the layout's ground cover ratio
        assert_eq!(year.ground_cover_ratio, 2.0 / 6.0);
    }

    /// A row of dual-axis panels facing square to the row, the sun square to it as well: the panels
    /// stand side by side in one plane, so none of them hides anything from another's front or
    /// back, and the row loses exactly nothing to itself. The rows run north to south, so the sun
    /// due east or due west is square to them
    #[test]
    fn dual_axis_panels_side_by_side_in_one_plane_hide_nothing_from_each_other() {
        let options = PvChainOptions {
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let mut row = array(dual_axis(), 6.0);
        row.geometry.row_count = 1;
        let square: Vec<ChainHour> = [(70.0, 90.0), (45.0, 270.0), (20.0, 90.0), (8.0, 270.0)]
            .into_iter()
            .map(|(elevation, azimuth_deg)| sun_at(elevation, azimuth_deg))
            .collect();
        let year = run_annual_chain(&row, &square, &options, LATITUDE_DEG);
        assert!(year.annual_poa_kwh_per_m2 > 0.0);
        assert_eq!(year.row_shading_loss_fraction, 0.0, "{year:?}");
    }

    /// Along the rows, a dual-axis panel faces the next module column. Columns far apart take
    /// little from each other and the nearer they stand the more they take: one column alone, and
    /// rows of 10 m, 2 m and 0.5 m columns, the sun due south along rows that run north to south
    #[test]
    fn dual_axis_columns_take_more_light_from_each_other_the_nearer_they_stand() {
        let options = PvChainOptions {
            bifacial: false,
            ground_albedo: ALBEDO,
            ..PvChainOptions::default()
        };
        let along: Vec<ChainHour> = [(60.0, 180.0), (35.0, 180.0), (15.0, 180.0)]
            .into_iter()
            .map(|(elevation, azimuth_deg)| sun_at(elevation, azimuth_deg))
            .collect();
        let taken = |modules_per_row: usize| {
            let mut row = array(dual_axis(), 6.0);
            row.geometry.row_count = 1;
            row.geometry.modules_per_row = modules_per_row;
            run_annual_chain(&row, &along, &options, LATITUDE_DEG).row_shading_loss_fraction
        };
        let (alone, apart, near, tight) = (taken(1), taken(2), taken(10), taken(40));
        assert_eq!(alone, 0.0);
        assert!(
            0.0 < apart && apart < near && near < tight && tight < 1.0,
            "{apart} {near} {tight}"
        );
    }

    /// A row on a sloped axis stands on the ground its plan length covers, which is its length along
    /// the axis times the cosine of the axis tilt, whichever way the axis leans. A level axis and
    /// every other mode stand on the module aperture over the ground cover ratio, to the bit, and
    /// the ground cover ratio itself is the layout's whatever the slope
    #[test]
    fn a_sloped_row_stands_on_the_land_its_plan_length_covers() {
        let options = PvChainOptions::default();
        let energy = |tracker: Tracker| {
            run_annual_chain(&array(tracker, 6.0), &hours(), &options, LATITUDE_DEG)
        };
        // 3 rows 6 m apart, each with 10 modules 1 m wide along it
        let level_m2 = 3.0 * 6.0 * 10.0;
        let crop_favoring = Tracker::CropFavoring {
            axis_azimuth_deg: 180.0,
            max_rotation_deg: 60.0,
            backtracking: true,
            track_from_solar_hour: 11.0,
            track_until_solar_hour: 15.0,
            panels_above_axis_m: 0.0,
        };
        for tracker in [
            fixed(),
            single_axis(true),
            single_axis(false),
            dual_axis(),
            crop_favoring,
        ] {
            assert_eq!(energy(tracker).land_area_m2, level_m2, "{tracker:?}");
        }
        for axis_tilt_deg in [20.0_f64, -15.0, 45.0] {
            let sloped = Tracker::SingleAxis {
                horizontal_ns: false,
                axis_tilt_deg,
                axis_azimuth_deg: 180.0,
                max_rotation_deg: 60.0,
                backtracking: false,
                panels_above_axis_m: 0.0,
            };
            let year = energy(sloped);
            let want = level_m2 * axis_tilt_deg.to_radians().cos();
            assert!(close(year.land_area_m2, want), "{axis_tilt_deg}: {year:?}");
            assert_eq!(year.ground_cover_ratio, 2.0 / 6.0, "{axis_tilt_deg}");
        }
    }
}
