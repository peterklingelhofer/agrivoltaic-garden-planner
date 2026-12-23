//! Where the panels are and which way they point, ported from `src/sim/geometry.ts`.
//!
//! This is the module that turns an array's description into the corners `shading.rs` casts
//! shadows from, and it's the first port where Rust's type system does something the TypeScript
//! could only approximate. `TrackerConfig` there is a discriminated union of four interfaces with
//! partly-overlapping fields, and reading `tracker.axisTiltDeg` requires the compiler to have
//! narrowed the union first. Here it's an `enum` with the fields inside the variants, so a
//! rotation rule can't read an axis tilt off a fixed-tilt array at all

use crate::geom::{Extent2D, GridSpec, Vec2M, Vec3M};
use crate::math::{clamp, cos_deg, normalize_degrees, sin_deg, DEG_TO_RAD, RAD_TO_DEG};
use crate::pv::inverter::nameplate_ac_kw;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tracker {
    Fixed {
        tilt_deg: f64,
        surface_azimuth_deg: f64,
    },
    /// Both `single-axis-horizontal-ns` and `single-axis-tilted`, which differ only in the axis
    /// tilt the editor gives each, zero for the horizontal one. The physics reads the axis tilt
    /// alone, and `horizontal_ns` records which mode the planner sent. No second variant
    /// duplicates every field.
    ///
    /// `panels_above_axis_m` is how far the module plane stands above the axis along its normal,
    /// already resolved: the page sends the figure it resolved, and the JSON path resolves an
    /// absent one with `default_panels_above_axis_m`
    SingleAxis {
        horizontal_ns: bool,
        axis_tilt_deg: f64,
        axis_azimuth_deg: f64,
        max_rotation_deg: f64,
        backtracking: bool,
        panels_above_axis_m: f64,
    },
    DualAxis {
        max_rotation_deg: f64,
        min_elevation_deg: f64,
    },
    /// `single-axis-crop-favoring`: a tracker on a level axis that follows the sun from
    /// `track_from_solar_hour` until `track_until_solar_hour`, in solar time, and stands edge-on
    /// to it the rest of the day, so the direct light passes between the panels to the crop. Two
    /// equal hours make an empty window, edge-on all day. The axis is level, so the variant
    /// carries no axis tilt. `panels_above_axis_m` is as on `SingleAxis`
    CropFavoring {
        axis_azimuth_deg: f64,
        max_rotation_deg: f64,
        backtracking: bool,
        track_from_solar_hour: f64,
        track_until_solar_hour: f64,
        panels_above_axis_m: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowGeometry {
    pub collector_width_m: f64,
    pub pitch_m: f64,
    pub row_length_m: f64,
    pub row_count: usize,
    pub modules_per_row: usize,
    pub clearance_height_m: f64,
    pub row_azimuth_deg: f64,
    pub origin_m: Vec2M,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModuleSpec {
    pub width_m: f64,
    pub height_m: f64,
    pub nameplate_wp: f64,
    pub bifaciality_factor: f64,
    pub transmittance_fraction: f64,
    pub rear_reflectance: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PvArray {
    pub geometry: RowGeometry,
    pub tracker: Tracker,
    pub module: ModuleSpec,
}

/// One panel's four corners and its normal.
///
/// No identity: see the note at the top of `geom.rs`. `row_index` and `column_index` are what the
/// TypeScript builds its `PanelId` string out of, so the shell can still name a panel
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelPolygon {
    pub row_index: usize,
    pub column_index: usize,
    pub corners: [Vec3M; 4],
    pub normal: crate::geom::UnitVec3,
    pub tilt_deg: f64,
    pub surface_azimuth_deg: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DerivedArrayMetrics {
    pub ground_cover_ratio: f64,
    pub projected_ground_cover_ratio: f64,
    pub max_height_m: f64,
    pub nameplate_dc_kw: f64,
    pub nameplate_ac_kw: f64,
}

pub fn ground_cover_ratio(collector_width_m: f64, pitch_m: f64) -> f64 {
    collector_width_m / pitch_m
}

pub fn projected_ground_cover_ratio(collector_width_m: f64, pitch_m: f64, tilt_deg: f64) -> f64 {
    (collector_width_m * cos_deg(tilt_deg)) / pitch_m
}

/// The tilt across the rows that the projected ground cover ratio reads: a fixed row's own. Every
/// tracker rests level across its rows, a sloped axis included, since its slope runs along them
fn reference_tilt_deg(tracker: &Tracker) -> f64 {
    match tracker {
        Tracker::Fixed { tilt_deg, .. } => *tilt_deg,
        _ => 0.0,
    }
}

/// The steepest a row ever stands: a fixed row's own tilt, and a tracker's stop
fn steepest_tilt_deg(tracker: &Tracker) -> f64 {
    match tracker {
        Tracker::Fixed { tilt_deg, .. } => *tilt_deg,
        Tracker::SingleAxis {
            max_rotation_deg, ..
        }
        | Tracker::DualAxis {
            max_rotation_deg, ..
        }
        | Tracker::CropFavoring {
            max_rotation_deg, ..
        } => *max_rotation_deg,
    }
}

/// How steeply a single-axis tracker's torque tube slopes along its row, from horizontal. Only the
/// two single-axis modes carry a slope: the crop-favoring mode's axis is level, and so is every
/// other mode's. The rotation already reads this slope for both single-axis modes
pub fn axis_slope_deg(tracker: &Tracker) -> f64 {
    match tracker {
        Tracker::SingleAxis { axis_tilt_deg, .. } => *axis_tilt_deg,
        _ => 0.0,
    }
}

/// How much higher a sloped axis stands at its high end than at its low end, which stands at the
/// clearance height: the row's length along the axis times the sine of the axis tilt. Zero for a
/// level axis and for every mode with no axis to slope
pub fn axis_climb_m(array: &PvArray) -> f64 {
    let slope_deg = axis_slope_deg(&array.tracker);
    if slope_deg == 0.0 {
        0.0
    } else {
        array.geometry.row_length_m * sin_deg(slope_deg).abs()
    }
}

/// How far a single-axis tracker's module plane stands above its rotation axis when nobody has
/// set it, by how many modules stack up the slope. Neither of Arctech's datasheets prints the
/// height. The dimensions on SkyLine II's side view work out to 0.102 m for one module high and
/// those on SkySmart II's to 0.195 m for two high, which this rounds to 0.1 m and to 0.2 m for two
/// or more. `PANELS_ABOVE_AXIS_ONE_HIGH_M` and `PANELS_ABOVE_AXIS_STACKED_M` in
/// `src/sim/geometry.ts` are the same two
pub const PANELS_ABOVE_AXIS_ONE_HIGH_M: f64 = 0.1;
pub const PANELS_ABOVE_AXIS_STACKED_M: f64 = 0.2;

/// The height a tracker's module plane stands above its axis when none is set: the one-high
/// figure for one module up the slope and the stacked figure for two or more. The page resolves
/// this itself before it crosses the boundary, and the JSON path resolves an absent figure here
pub fn default_panels_above_axis_m(collector_width_m: f64, module_height_m: f64) -> f64 {
    if stack_count(collector_width_m, module_height_m) == 1 {
        PANELS_ABOVE_AXIS_ONE_HIGH_M
    } else {
        PANELS_ABOVE_AXIS_STACKED_M
    }
}

/// How far a row's module plane stands above its axis, along the plane's normal, so it turns with
/// the panels. A fixed row has no axis and a dual-axis column turns about its own center, so both
/// read 0
pub fn panels_above_axis_m(array: &PvArray) -> f64 {
    match array.tracker {
        Tracker::SingleAxis {
            panels_above_axis_m,
            ..
        }
        | Tracker::CropFavoring {
            panels_above_axis_m,
            ..
        } => panels_above_axis_m,
        Tracker::Fixed { .. } | Tracker::DualAxis { .. } => 0.0,
    }
}

/// How far above its axis the middle of a tracker's module plane stands at a turn of `tilt_deg`:
/// the offset along the plane's normal, whose upward part is the cosine of the turn and, on a
/// sloped axis, of the axis tilt as well. Exactly 0 where the plane stands on its axis, which
/// keeps the heights below the same bits as before the offset existed
fn plane_lift_m(array: &PvArray, tilt_deg: f64) -> f64 {
    let plane_m = panels_above_axis_m(array);
    if plane_m == 0.0 {
        0.0
    } else {
        plane_m * cos_deg(tilt_deg) * cos_deg(axis_slope_deg(&array.tracker))
    }
}

/// How high a row's lower and upper edges stand at a tilt, as (lower, upper), where the row's axis
/// stands at the clearance height.
///
/// `tilt_deg` is a fixed row's own tilt and a tracker's rotation from level. A fixed row stands on
/// its lower edge at the clearance height and rises its whole slant width from there. Every
/// tracking mode turns about its torque tube, so for those the clearance height is the axis, and
/// the two edges dip and rise half the collector width about it. On a sloped axis that's the
/// axis's low end, and a turn lifts each edge by cos(axis tilt) of what the same turn lifts it
/// about a level axis, since the turn is about the axis and the axis leans.
///
/// A single-axis tracker's module plane stands `panels_above_axis_m` above the axis along its
/// normal, so both edges stand that offset's upward part higher than the axis puts them
pub fn edge_heights_m(array: &PvArray, tilt_deg: f64) -> (f64, f64) {
    let g = &array.geometry;
    let rise_m = g.collector_width_m * sin_deg(tilt_deg) * cos_deg(axis_slope_deg(&array.tracker));
    match array.tracker {
        Tracker::Fixed { .. } => (g.clearance_height_m, g.clearance_height_m + rise_m),
        _ => {
            let lower_m = g.clearance_height_m - rise_m / 2.0;
            let upper_m = g.clearance_height_m + rise_m / 2.0;
            let lift_m = plane_lift_m(array, tilt_deg);
            if lift_m == 0.0 {
                (lower_m, upper_m)
            } else {
                (lower_m + lift_m, upper_m + lift_m)
            }
        }
    }
}

/// How high the middle of a row stands, which is the height pvlib's view factors are laid out
/// from: halfway between the two edges at `tilt_deg`, and for a sloped axis the middle of the
/// axis, half its climb above the low end. A tracker's module plane stands off its axis along the
/// normal, so its middle stands that offset's upward part above the axis
pub fn row_center_height_m(array: &PvArray, tilt_deg: f64) -> f64 {
    let (lower_m, upper_m) = edge_heights_m(array, tilt_deg);
    (lower_m + upper_m) / 2.0 + axis_climb_m(array) / 2.0
}

/// The lowest and the highest any part of a row ever reaches, posed at its steepest, as (lower,
/// upper). A fixed row never moves, so its steepest is its own tilt. A tracker's lower edge dips
/// furthest at its stop, and that's the clearance a plant under it grows into (`clearanceOf` in
/// `src/recommend/stages/space.ts`). A sloped axis dips at its low end and reaches highest at its
/// high end, its whole climb above it. A tracker's module plane stands above its axis in every
/// pose, so both reaches are read off the lifted plane at the stop, either way: the lowest edge
/// dips less than the axis alone puts it, and the highest stands higher. The lower edge is lowest
/// at the stop for any stop up to 90 degrees. The upper edge peaks a little before the stop where
/// the stop passes the arctangent of half the collector width over the height of the plane, 83.5
/// degrees at 3.524 m and 0.2 m, and there this reads the pose at the stop, up to 11 mm under the
/// peak at a 90 degree stop
pub fn edge_reach_m(array: &PvArray) -> (f64, f64) {
    let (lower_m, upper_m) = edge_heights_m(array, steepest_tilt_deg(&array.tracker));
    (lower_m, upper_m + axis_climb_m(array))
}

/// How many modules stack up the slope, implied by collector width over module height
fn stack_count(collector_width_m: f64, module_height_m: f64) -> usize {
    let raw = collector_width_m / module_height_m;
    // JavaScript's Math.round is half-up, including for negatives. Rust's f64::round is half-away
    // from zero. Identical for the positive lengths this can hold, and the max(1) covers the rest
    (raw.round() as i64).max(1) as usize
}

/// How many modules stack up the slope, implied by collector width over module height
pub fn module_stack_count(array: &PvArray) -> usize {
    stack_count(array.geometry.collector_width_m, array.module.height_m)
}

pub fn module_count(array: &PvArray) -> usize {
    array.geometry.row_count * array.geometry.modules_per_row * module_stack_count(array)
}

pub fn aperture_area_m2(array: &PvArray) -> f64 {
    module_count(array) as f64 * array.module.width_m * array.module.height_m
}

pub fn nameplate_dc_kw(array: &PvArray) -> f64 {
    (module_count(array) as f64 * array.module.nameplate_wp) / 1000.0
}

pub fn derived_array_metrics(array: &PvArray) -> DerivedArrayMetrics {
    let tilt_deg = reference_tilt_deg(&array.tracker);
    let dc = nameplate_dc_kw(array);
    DerivedArrayMetrics {
        ground_cover_ratio: ground_cover_ratio(
            array.geometry.collector_width_m,
            array.geometry.pitch_m,
        ),
        projected_ground_cover_ratio: projected_ground_cover_ratio(
            array.geometry.collector_width_m,
            array.geometry.pitch_m,
            tilt_deg,
        ),
        max_height_m: edge_reach_m(array).1,
        nameplate_dc_kw: dc,
        nameplate_ac_kw: nameplate_ac_kw(dc, None),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceOrientation {
    pub tilt_deg: f64,
    pub surface_azimuth_deg: f64,
    pub rotation_deg: f64,
}

/// The frame a single-axis row turns in, in east, north and up, as pvlib 0.16.1's `_unit_normal`
/// builds it for `calc_surface_orientation`: the rotation `Rz(-axis azimuth) Rx(-axis tilt)
/// Ry(rotation)` applied to the panel's own axes.
///
/// At a positive axis tilt the axis points toward the axis azimuth and descends toward it, so its
/// low end is the end that way, and at a negative tilt it climbs toward it. A positive rotation
/// turns the face toward the axis azimuth plus 90 degrees
struct AxisFrame {
    /// The axis, a unit vector
    along: [f64; 3],
    /// The panel's slope, a unit vector across the axis that runs from the panel's upper edge to
    /// its lower one for a positive rotation and the other way for a negative one
    across: [f64; 3],
    /// The panel's unit normal
    normal: [f64; 3],
}

fn axis_frame(axis_tilt_deg: f64, axis_azimuth_deg: f64, rotation_deg: f64) -> AxisFrame {
    let (sin_tilt, cos_tilt) = (sin_deg(axis_tilt_deg), cos_deg(axis_tilt_deg));
    let (sin_az, cos_az) = (sin_deg(axis_azimuth_deg), cos_deg(axis_azimuth_deg));
    let (sin_turn, cos_turn) = (sin_deg(rotation_deg), cos_deg(rotation_deg));
    AxisFrame {
        along: [sin_az * cos_tilt, cos_az * cos_tilt, -sin_tilt],
        across: [
            cos_turn * cos_az - sin_turn * sin_tilt * sin_az,
            -cos_turn * sin_az - sin_turn * sin_tilt * cos_az,
            -sin_turn * cos_tilt,
        ],
        normal: [
            sin_turn * cos_az + cos_turn * sin_tilt * sin_az,
            -sin_turn * sin_az + cos_turn * sin_tilt * cos_az,
            cos_turn * cos_tilt,
        ],
    }
}

/// The single source of the tracker pose, read by both the panel snapshot and the PV chain.
///
/// A single-axis row on a sloped axis stands at pvlib's `calc_surface_orientation`: the slope tilts
/// the face as well as the turn does, and swings its azimuth off the square to the axis. A dual-axis
/// panel faces the sun while it tracks, and rests level facing across the rows below its lowest
/// elevation.
///
/// `latitude_deg` is the site's. The crop-favoring schedule reads its solar time with it, and
/// every other mode ignores it
pub fn surface_orientation(
    array: &PvArray,
    solar_elevation_deg: f64,
    solar_azimuth_deg: f64,
    latitude_deg: f64,
) -> SurfaceOrientation {
    let rotation_deg =
        tracker_rotation_deg(array, solar_elevation_deg, solar_azimuth_deg, latitude_deg);
    if let Tracker::SingleAxis {
        axis_tilt_deg,
        axis_azimuth_deg,
        ..
    } = &array.tracker
    {
        if *axis_tilt_deg != 0.0 {
            let [east, north, up] =
                axis_frame(*axis_tilt_deg, *axis_azimuth_deg, rotation_deg).normal;
            return SurfaceOrientation {
                rotation_deg,
                tilt_deg: (east * east + north * north).sqrt().atan2(up) * RAD_TO_DEG,
                surface_azimuth_deg: normalize_degrees(east.atan2(north) * RAD_TO_DEG),
            };
        }
    }
    let surface_azimuth_deg = match &array.tracker {
        Tracker::Fixed {
            surface_azimuth_deg,
            ..
        } => *surface_azimuth_deg,
        Tracker::SingleAxis {
            axis_azimuth_deg, ..
        }
        | Tracker::CropFavoring {
            axis_azimuth_deg, ..
        } => normalize_degrees(axis_azimuth_deg + if rotation_deg >= 0.0 { 90.0 } else { -90.0 }),
        // a dual-axis panel faces the sun while it tracks. Below its lowest elevation it lies
        // level, and a level panel's azimuth is the one square to the rows, since a face turned
        // along the rows would aim its edge straight down its own row
        Tracker::DualAxis {
            min_elevation_deg, ..
        } => {
            if solar_elevation_deg < *min_elevation_deg {
                normalize_degrees(
                    array.geometry.row_azimuth_deg + if rotation_deg >= 0.0 { 90.0 } else { -90.0 },
                )
            } else {
                normalize_degrees(solar_azimuth_deg)
            }
        }
    };
    SurfaceOrientation {
        rotation_deg,
        tilt_deg: rotation_deg.abs(),
        surface_azimuth_deg,
    }
}

/// The hour of the day in solar time, read off the sun's direction at a site: 12 where the sun
/// crosses the meridian, and 15 degrees of hour angle to the hour.
///
/// The light bake poses trackers once per sun-direction bin, so the hour has to come from the
/// direction alone. With the sun at `s` in east, north and up, the hour angle is
/// `atan2(-s_E, s_U cos(lat) - s_N sin(lat))`, the one the elevation and azimuth were made from.
/// The answer runs from 0 to 24, solar midnight at both ends. `solarTimeHours` is the
/// TypeScript's half
pub fn solar_time_hours(elevation_deg: f64, azimuth_deg: f64, latitude_deg: f64) -> f64 {
    let east = cos_deg(elevation_deg) * sin_deg(azimuth_deg);
    let north = cos_deg(elevation_deg) * cos_deg(azimuth_deg);
    let up = sin_deg(elevation_deg);
    let hour_angle_deg =
        (-east).atan2(up * cos_deg(latitude_deg) - north * sin_deg(latitude_deg)) * RAD_TO_DEG;
    12.0 + hour_angle_deg / 15.0
}

/// The rotation about a single axis that faces the sun squarely, before backtracking and the stop.
/// It's also the sun's angle across the axis from the normal of the plane the axes lie in, past 90
/// where the sun stands under that plane
pub(crate) fn ideal_rotation_deg(
    axis_tilt_deg: f64,
    axis_azimuth_deg: f64,
    solar_elevation_deg: f64,
    solar_azimuth_deg: f64,
) -> f64 {
    let zenith_deg = 90.0 - solar_elevation_deg;
    let delta_az_deg = solar_azimuth_deg - axis_azimuth_deg;
    let xp = sin_deg(zenith_deg) * sin_deg(delta_az_deg);
    let zp = sin_deg(zenith_deg) * cos_deg(delta_az_deg) * sin_deg(axis_tilt_deg)
        + cos_deg(zenith_deg) * cos_deg(axis_tilt_deg);
    xp.atan2(zp) * RAD_TO_DEG
}

/// The single-axis pose from its ideal rotation: backtracking if it's on, then the stop. Both the
/// single-axis modes and the crop-favoring mode's tracking hours come through here
fn tracking_rotation_deg(
    geometry: &RowGeometry,
    ideal_deg: f64,
    max_rotation_deg: f64,
    backtracking: bool,
) -> f64 {
    // backtracking turns the row back from the ideal until its shadow just clears the next row,
    // and the stop applies after it, the order pvlib's `tracking.singleaxis` uses. The profile
    // angle is folded above the horizon for a sun behind a tilted axis, as pvlib folds it
    let rotation = if backtracking {
        backtrack_rotation_deg(
            ideal_deg,
            geometry.pitch_m,
            geometry.collector_width_m,
            (90.0 - ideal_deg.abs()).abs() * DEG_TO_RAD,
        )
    } else {
        ideal_deg
    };
    clamp(rotation, -max_rotation_deg, max_rotation_deg)
}

/// How far a row turns from level for a sun at this elevation and azimuth, at a site at
/// `latitude_deg`, which only the crop-favoring schedule reads
pub fn tracker_rotation_deg(
    array: &PvArray,
    solar_elevation_deg: f64,
    solar_azimuth_deg: f64,
    latitude_deg: f64,
) -> f64 {
    match &array.tracker {
        Tracker::Fixed { tilt_deg, .. } => *tilt_deg,
        Tracker::SingleAxis {
            axis_tilt_deg,
            axis_azimuth_deg,
            max_rotation_deg,
            backtracking,
            ..
        } => {
            if solar_elevation_deg <= 0.0 {
                return 0.0;
            }
            let ideal = ideal_rotation_deg(
                *axis_tilt_deg,
                *axis_azimuth_deg,
                solar_elevation_deg,
                solar_azimuth_deg,
            );
            tracking_rotation_deg(&array.geometry, ideal, *max_rotation_deg, *backtracking)
        }
        Tracker::DualAxis {
            max_rotation_deg,
            min_elevation_deg,
        } => {
            if solar_elevation_deg < *min_elevation_deg {
                return 0.0;
            }
            (90.0 - solar_elevation_deg).min(*max_rotation_deg)
        }
        Tracker::CropFavoring {
            axis_azimuth_deg,
            max_rotation_deg,
            backtracking,
            track_from_solar_hour,
            track_until_solar_hour,
            ..
        } => {
            if solar_elevation_deg <= 0.0 {
                return 0.0;
            }
            let ideal = ideal_rotation_deg(
                0.0,
                *axis_azimuth_deg,
                solar_elevation_deg,
                solar_azimuth_deg,
            );
            let hour = solar_time_hours(solar_elevation_deg, solar_azimuth_deg, latitude_deg);
            if *track_from_solar_hour <= hour && hour < *track_until_solar_hour {
                return tracking_rotation_deg(
                    &array.geometry,
                    ideal,
                    *max_rotation_deg,
                    *backtracking,
                );
            }
            // edge-on: a quarter turn from the ideal, to whichever edge-on pose lies nearer level,
            // with no backtracking. Where the stop cuts it short the row holds the stop on the
            // side away from the sun. Zero counts on the positive side, through a comparison,
            // because `signum` gives -1 at -0 and JavaScript's `Math.sign` gives 0 at 0
            let side = if ideal >= 0.0 { 1.0 } else { -1.0 };
            clamp(ideal - 90.0 * side, -max_rotation_deg, *max_rotation_deg)
        }
    }
}

/// Backtracking: rotate back until the row no longer shades the one behind it.
///
/// The shade-free criterion takes `sin(psi)`: deriving it from the shadow-width expression gives
/// `sin(psi)`, which matches pvlib's `cos(tracker rotation)`, and a `cos(psi)` form fails both
/// checks
pub fn backtrack_rotation_deg(
    true_rotation_deg: f64,
    pitch_m: f64,
    collector_width_m: f64,
    profile_angle_rad: f64,
) -> f64 {
    let correction_rad = clamp(
        (pitch_m / collector_width_m) * profile_angle_rad.sin(),
        -1.0,
        1.0,
    )
    .acos();
    // Math.sign is 0 at 0. f64::signum is 1.0 at +0.0 instead, and would rotate a level tracker
    // by the whole correction
    let sign = if true_rotation_deg > 0.0 {
        1.0
    } else if true_rotation_deg < 0.0 {
        -1.0
    } else {
        0.0
    };
    true_rotation_deg - sign * correction_rad * RAD_TO_DEG
}

pub fn minimum_pitch_m(collector_width_m: f64, tilt_deg: f64, min_profile_angle_rad: f64) -> f64 {
    collector_width_m * (cos_deg(tilt_deg) + sin_deg(tilt_deg) / min_profile_angle_rad.tan())
}

/// The panels of a dual-axis array, posed. Each module column turns about its own center, which
/// stands on the row line at the clearance height, so the column's horizontal edge runs square to
/// the way it faces and its slope runs the collector width down toward the sun. The columns keep
/// their spacing along the row whatever their turn, so two neighbors overlap in plan where the
/// collector is wider than the columns are spaced
fn push_dual_axis_panels(
    panels: &mut Vec<PanelPolygon>,
    array: &PvArray,
    pose: &SurfaceOrientation,
) {
    let g = &array.geometry;
    let (tilt_deg, surface_azimuth_deg) = (pose.tilt_deg, pose.surface_azimuth_deg);
    // `a` is the direction the columns are laid along and `u` the direction the rows step along,
    // as in the other modes
    let ax = sin_deg(g.row_azimuth_deg);
    let ay = cos_deg(g.row_azimuth_deg);
    let ux = cos_deg(g.row_azimuth_deg);
    let uy = -sin_deg(g.row_azimuth_deg);
    // the way the column faces, and its horizontal edge, a quarter turn counterclockwise from it,
    // which keeps the corners' winding up
    let fx = sin_deg(surface_azimuth_deg);
    let fy = cos_deg(surface_azimuth_deg);
    let (ex, ey) = (-fy, fx);

    let half_span_w = (g.collector_width_m * cos_deg(tilt_deg)) / 2.0;
    let module_length_m = g.row_length_m / g.modules_per_row as f64;
    let half_len = module_length_m / 2.0;
    let (lower_z, upper_z) = edge_heights_m(array, tilt_deg);
    let normal = crate::geom::UnitVec3 {
        x: fx * sin_deg(tilt_deg),
        y: fy * sin_deg(tilt_deg),
        z: cos_deg(tilt_deg),
    };

    for k in 0..g.row_count {
        let row_offset = (k as f64 - (g.row_count as f64 - 1.0) / 2.0) * g.pitch_m;
        let row_center_x = g.origin_m.x_m + ux * row_offset;
        let row_center_y = g.origin_m.y_m + uy * row_offset;
        for j in 0..g.modules_per_row {
            let col_offset = (j as f64 - (g.modules_per_row as f64 - 1.0) / 2.0) * module_length_m;
            let base_x = row_center_x + ax * col_offset;
            let base_y = row_center_y + ay * col_offset;
            let lower_x = base_x + fx * half_span_w;
            let lower_y = base_y + fy * half_span_w;
            let upper_x = base_x - fx * half_span_w;
            let upper_y = base_y - fy * half_span_w;
            panels.push(PanelPolygon {
                row_index: k,
                column_index: j,
                corners: [
                    Vec3M {
                        x_m: lower_x - ex * half_len,
                        y_m: lower_y - ey * half_len,
                        z_m: lower_z,
                    },
                    Vec3M {
                        x_m: lower_x + ex * half_len,
                        y_m: lower_y + ey * half_len,
                        z_m: lower_z,
                    },
                    Vec3M {
                        x_m: upper_x + ex * half_len,
                        y_m: upper_y + ey * half_len,
                        z_m: upper_z,
                    },
                    Vec3M {
                        x_m: upper_x - ex * half_len,
                        y_m: upper_y - ey * half_len,
                        z_m: upper_z,
                    },
                ],
                normal,
                tilt_deg,
                surface_azimuth_deg,
            });
        }
    }
}

/// The panels of a single-axis array on a sloped axis, posed. The modules lie end to end along the
/// axis, `row_length_m / modules_per_row` each, so a row's plan length is its length times the
/// cosine of the axis tilt, centered where the row's center is. The axis's low end stands at the
/// clearance height and its high end climbs `axis_climb_m` above it. Each panel is the rectangle
/// the axis and the frame's slope span, so its plane's normal is the pose's, and the plane stands
/// `panels_above_axis_m` off the axis along that normal
fn push_sloped_axis_panels(
    panels: &mut Vec<PanelPolygon>,
    array: &PvArray,
    pose: &SurfaceOrientation,
    axis_tilt_deg: f64,
    axis_azimuth_deg: f64,
) {
    let g = &array.geometry;
    let frame = axis_frame(axis_tilt_deg, axis_azimuth_deg, pose.rotation_deg);
    // the rows step across the rows' own direction, as in the other modes
    let ux = cos_deg(g.row_azimuth_deg);
    let uy = -sin_deg(g.row_azimuth_deg);
    let module_length_m = g.row_length_m / g.modules_per_row as f64;
    let half_len = module_length_m / 2.0;
    let half_span_w = g.collector_width_m / 2.0;
    // the axis's height at its middle: its low end is at the clearance height
    let middle_z = g.clearance_height_m + axis_climb_m(array) / 2.0;
    // the lower edge is the one the slope runs down to, and the corners start on it with the
    // axis taken the way that keeps their winding up
    let side = if pose.rotation_deg >= 0.0 { 1.0 } else { -1.0 };
    let normal = crate::geom::UnitVec3 {
        x: frame.normal[0],
        y: frame.normal[1],
        z: frame.normal[2],
    };
    let plane_m = panels_above_axis_m(array);

    for k in 0..g.row_count {
        let row_offset = (k as f64 - (g.row_count as f64 - 1.0) / 2.0) * g.pitch_m;
        let row_center_x = g.origin_m.x_m + ux * row_offset;
        let row_center_y = g.origin_m.y_m + uy * row_offset;
        for j in 0..g.modules_per_row {
            // how far along the axis, toward its azimuth, this module's middle is
            let along_m = (j as f64 - (g.modules_per_row as f64 - 1.0) / 2.0) * module_length_m;
            let on_axis = [
                row_center_x + frame.along[0] * along_m,
                row_center_y + frame.along[1] * along_m,
                middle_z + frame.along[2] * along_m,
            ];
            // the plane's middle stands off the axis along the normal. Left alone where the offset
            // is 0, so those corners keep the bits they had before it existed
            let pivot = if plane_m == 0.0 {
                on_axis
            } else {
                [
                    on_axis[0] + plane_m * normal.x,
                    on_axis[1] + plane_m * normal.y,
                    on_axis[2] + plane_m * normal.z,
                ]
            };
            let corner = |across_m: f64, lengthwise_m: f64| Vec3M {
                x_m: pivot[0] + frame.across[0] * across_m + frame.along[0] * lengthwise_m,
                y_m: pivot[1] + frame.across[1] * across_m + frame.along[1] * lengthwise_m,
                z_m: pivot[2] + frame.across[2] * across_m + frame.along[2] * lengthwise_m,
            };
            let (lower, upper) = (side * half_span_w, -side * half_span_w);
            let reach = side * half_len;
            panels.push(PanelPolygon {
                row_index: k,
                column_index: j,
                corners: [
                    corner(lower, -reach),
                    corner(lower, reach),
                    corner(upper, reach),
                    corner(upper, -reach),
                ],
                normal,
                tilt_deg: pose.tilt_deg,
                surface_azimuth_deg: pose.surface_azimuth_deg,
            });
        }
    }
}

/// The unit normal of the plane a level row's quads lie in, on its upper side. A quad spans the row's
/// direction and the panels' slope, so its plane faces square to the row. Panels that face that way
/// have the pose's own normal, and where a fixed row's panels face any other way the plane stands
/// steeper than their tilt. `levelRowNormal` in `src/sim/geometry.ts` is the page's half
fn level_row_normal(
    row_azimuth_deg: f64,
    tilt_deg: f64,
    surface_azimuth_deg: f64,
) -> crate::geom::UnitVec3 {
    // how much of the facing is straight across the row, 1 or -1 where it all is
    let across = sin_deg(surface_azimuth_deg - row_azimuth_deg);
    let level = if across < 0.0 {
        -sin_deg(tilt_deg)
    } else {
        sin_deg(tilt_deg)
    };
    let up = across.abs() * cos_deg(tilt_deg);
    let length = level.hypot(up);
    // a flat quad whose row runs along its facing has no width, and lies level all the same
    if length == 0.0 {
        return crate::geom::UnitVec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        };
    }
    crate::geom::UnitVec3 {
        x: cos_deg(row_azimuth_deg) * level / length,
        y: -sin_deg(row_azimuth_deg) * level / length,
        z: up / length,
    }
}

/// Every panel of every array, posed for one instant at a site at `latitude_deg`
pub fn panel_snapshot(
    arrays: &[PvArray],
    solar_elevation_deg: f64,
    solar_azimuth_deg: f64,
    latitude_deg: f64,
) -> Vec<PanelPolygon> {
    let mut panels = Vec::new();
    for array in arrays {
        let g = &array.geometry;
        let pose = surface_orientation(array, solar_elevation_deg, solar_azimuth_deg, latitude_deg);
        match &array.tracker {
            Tracker::DualAxis { .. } => {
                push_dual_axis_panels(&mut panels, array, &pose);
                continue;
            }
            Tracker::SingleAxis {
                axis_tilt_deg,
                axis_azimuth_deg,
                ..
            } if *axis_tilt_deg != 0.0 => {
                push_sloped_axis_panels(
                    &mut panels,
                    array,
                    &pose,
                    *axis_tilt_deg,
                    *axis_azimuth_deg,
                );
                continue;
            }
            _ => {}
        }
        let (tilt_deg, surface_azimuth_deg) = (pose.tilt_deg, pose.surface_azimuth_deg);

        // `row_azimuth_deg` is the direction the rows RUN. `a` is therefore the along-row
        // direction, which modules are laid end to end along, and `u` is the across-row
        // direction, which the rows step along one pitch at a time.
        //
        // Getting the two swapped collapses a tilted array's width across its pitch and lines its
        // rows up shoulder to shoulder. The parity test only checks this file against
        // `src/sim/geometry.ts`, so a swap made in both files passes it
        let ax = sin_deg(g.row_azimuth_deg);
        let ay = cos_deg(g.row_azimuth_deg);
        let ux = cos_deg(g.row_azimuth_deg);
        let uy = -sin_deg(g.row_azimuth_deg);
        // and the direction the modules face
        let fx = sin_deg(surface_azimuth_deg);
        let fy = cos_deg(surface_azimuth_deg);

        let half_span_w = (g.collector_width_m * cos_deg(tilt_deg)) / 2.0;
        let module_length_m = g.row_length_m / g.modules_per_row as f64;
        let half_len = module_length_m / 2.0;
        // the edge heights already carry the plane's lift, the upward part of its offset along the
        // normal, so only the sideways part of that offset is added to the corners below
        let (lower_z, upper_z) = edge_heights_m(array, tilt_deg);
        let plane_m = panels_above_axis_m(array);
        let side_x = plane_m * (fx * sin_deg(tilt_deg));
        let side_y = plane_m * (fy * sin_deg(tilt_deg));
        let normal = level_row_normal(g.row_azimuth_deg, tilt_deg, surface_azimuth_deg);

        for k in 0..g.row_count {
            let row_offset = (k as f64 - (g.row_count as f64 - 1.0) / 2.0) * g.pitch_m;
            let row_center_x = g.origin_m.x_m + ux * row_offset;
            let row_center_y = g.origin_m.y_m + uy * row_offset;
            for j in 0..g.modules_per_row {
                let col_offset =
                    (j as f64 - (g.modules_per_row as f64 - 1.0) / 2.0) * module_length_m;
                let base_x = row_center_x + ax * col_offset;
                let base_y = row_center_y + ay * col_offset;
                let lower_x = base_x + fx * half_span_w;
                let lower_y = base_y + fy * half_span_w;
                let upper_x = base_x - fx * half_span_w;
                let upper_y = base_y - fy * half_span_w;
                let corners = [
                    Vec3M {
                        x_m: lower_x - ax * half_len,
                        y_m: lower_y - ay * half_len,
                        z_m: lower_z,
                    },
                    Vec3M {
                        x_m: lower_x + ax * half_len,
                        y_m: lower_y + ay * half_len,
                        z_m: lower_z,
                    },
                    Vec3M {
                        x_m: upper_x + ax * half_len,
                        y_m: upper_y + ay * half_len,
                        z_m: upper_z,
                    },
                    Vec3M {
                        x_m: upper_x - ax * half_len,
                        y_m: upper_y - ay * half_len,
                        z_m: upper_z,
                    },
                ];
                // left alone where the offset is 0, so those corners keep the bits they had before
                // it existed
                let corners = if plane_m == 0.0 {
                    corners
                } else {
                    corners.map(|corner| Vec3M {
                        x_m: corner.x_m + side_x,
                        y_m: corner.y_m + side_y,
                        z_m: corner.z_m,
                    })
                };
                panels.push(PanelPolygon {
                    row_index: k,
                    column_index: j,
                    corners,
                    normal,
                    tilt_deg,
                    surface_azimuth_deg,
                });
            }
        }
    }
    panels
}

/// The bounding box of everything in the scene, plus a margin.
///
/// Posed with the sun straight below, where every tracker lies level, because the extent must not
/// move when the sun does: a tracker turns through the day and an extent derived from a real sun
/// position would resize the raster every timestep. Level is about a row's widest footprint: a
/// dual-axis column turned along its row and a plane off its axis reach a little past it, inside
/// the margin. The scene has no site, so the latitude is 0, which no pose with the sun down reads
pub fn scene_extent(arrays: &[PvArray], beds: &[Vec<Vec2M>], margin_m: f64) -> Extent2D {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut extend = |x: f64, y: f64| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for panel in panel_snapshot(arrays, -90.0, 0.0, 0.0) {
        for vertex in panel.corners {
            extend(vertex.x_m, vertex.y_m);
        }
    }
    for bed in beds {
        for point in bed {
            extend(point.x_m, point.y_m);
        }
    }
    if !min_x.is_finite() {
        return Extent2D {
            min_x_m: -margin_m,
            min_y_m: -margin_m,
            max_x_m: margin_m,
            max_y_m: margin_m,
        };
    }
    Extent2D {
        min_x_m: min_x - margin_m,
        min_y_m: min_y - margin_m,
        max_x_m: max_x + margin_m,
        max_y_m: max_y + margin_m,
    }
}

const GRID_CELL_CAP: usize = 1024;

/// A raster over an extent at a target cell size, capped so a large plot can't ask for a grid
/// nothing can bake
pub fn grid_for_extent(extent: &Extent2D, target_cell_size_m: f64) -> GridSpec {
    let width = extent.max_x_m - extent.min_x_m;
    let height = extent.max_y_m - extent.min_y_m;
    let raw_cols = (width / target_cell_size_m).ceil().max(1.0);
    let raw_rows = (height / target_cell_size_m).ceil().max(1.0);
    let cell_size_m = if raw_cols > GRID_CELL_CAP as f64 || raw_rows > GRID_CELL_CAP as f64 {
        width.max(height) / GRID_CELL_CAP as f64
    } else {
        target_cell_size_m
    };
    let cols = ((width / cell_size_m).ceil().max(1.0) as usize).min(GRID_CELL_CAP);
    let rows = ((height / cell_size_m).ceil().max(1.0) as usize).min(GRID_CELL_CAP);
    GridSpec {
        extent: Extent2D {
            min_x_m: extent.min_x_m,
            min_y_m: extent.min_y_m,
            max_x_m: extent.min_x_m + cols as f64 * cell_size_m,
            max_y_m: extent.min_y_m + rows as f64 * cell_size_m,
        },
        cell_size_m,
        cols,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn array_with(tracker: Tracker) -> PvArray {
        PvArray {
            geometry: RowGeometry {
                collector_width_m: 2.0,
                pitch_m: 5.0,
                row_length_m: 10.0,
                row_count: 2,
                modules_per_row: 4,
                clearance_height_m: 2.5,
                row_azimuth_deg: 90.0,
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

    /// A fixed row stands on its lower edge at the clearance and rises its slant width times the
    /// sine of its tilt, 2 m at 30 degrees rising 1 m
    #[test]
    fn a_fixed_row_reaches_from_its_clearance_to_its_raised_edge() {
        let (lower, upper) = edge_reach_m(&array_with(Tracker::Fixed {
            tilt_deg: 30.0,
            surface_azimuth_deg: 180.0,
        }));
        assert!((lower - 2.5).abs() < 1e-12, "lower edge {lower}");
        assert!((upper - 3.5).abs() < 1e-12, "upper edge {upper}");
    }

    /// A tracker turns about its axis at the clearance, and at its 60 degree stop each edge sits
    /// half of 2 m times sin 60 degrees, half the square root of 3, from the axis. Its reference
    /// pose is level, so a reach read there would never dip below the clearance at all
    #[test]
    fn a_tracker_reaches_both_ways_about_its_axis_at_the_stop() {
        let (lower, upper) = edge_reach_m(&array_with(Tracker::SingleAxis {
            horizontal_ns: true,
            axis_tilt_deg: 0.0,
            axis_azimuth_deg: 180.0,
            max_rotation_deg: 60.0,
            backtracking: true,
            panels_above_axis_m: 0.0,
        }));
        let half_rise = 3f64.sqrt() / 2.0;
        assert!(
            (lower - (2.5 - half_rise)).abs() < 1e-12,
            "lower edge {lower}"
        );
        assert!(
            (upper - (2.5 + half_rise)).abs() < 1e-12,
            "upper edge {upper}"
        );
    }
}
