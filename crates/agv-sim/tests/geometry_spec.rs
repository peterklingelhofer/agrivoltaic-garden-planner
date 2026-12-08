//! The geometry, shading and chain kernels against closed forms and published defaults.
//!
//! Solar position has NREL's worked example and decomposition has pvlib's output, so both can stand
//! alone. Geometry, shading, view factors and the PV chain have neither, and this file is the
//! evidence that they're right.
//!
//! So every assertion below is against something outside this repository, or against a limit the
//! geometry fixes analytically. Where neither exists, the test says exactly what it's claiming

use agv_sim::geom::{Extent2D, GridSpec, UnitVec3, Vec2M, Vec3M};
use agv_sim::geometry::{
    derived_array_metrics, grid_for_extent, ground_cover_ratio, module_count, panel_snapshot,
    projected_ground_cover_ratio, solar_time_hours, surface_orientation, tracker_rotation_deg,
    ModuleSpec, PvArray, RowGeometry, Tracker,
};
use agv_sim::pv::dc::{pvwatts_dc, PVWATTS_GAMMA_PDC_PER_C};
use agv_sim::pv::inverter::{pvwatts_ac, PVWATTS_INVERTER};
use agv_sim::pv::losses::{combined_loss_fraction, PVWATTS_DEFAULT_LOSSES};
use agv_sim::pv::temperature::{
    faiman_cell_temperature, sapm_cell_temperature, FAIMAN_DEFAULT, SAPM_OPEN_RACK_GLASS_GLASS,
};
use agv_sim::shading::{
    beam_visibility_raster, point_in_polygon, project_panel_to_ground, row_self_shade_fraction,
    shaded_ground_fraction_infinite_rows,
};
use agv_sim::viewfactor::{crossed_strings_view_factor, interreflection_gain};
use agv_sim::{spa_position, Observer};

/// Every pose but the crop-favoring one reads no latitude, so the tests of the others pass 0
const NO_SITE_LATITUDE_DEG: f64 = 0.0;

fn array(tracker: Tracker) -> PvArray {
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

const FIXED_30: Tracker = Tracker::Fixed {
    tilt_deg: 30.0,
    surface_azimuth_deg: 180.0,
};

/// GCR is collector width over pitch by definition, and the projected form is that times cos(tilt).
/// A flat panel projects its whole width. A vertical one projects none
#[test]
fn ground_cover_ratio_is_its_own_definition() {
    assert!((ground_cover_ratio(2.0, 5.0) - 0.4).abs() < 1e-12);
    assert!((projected_ground_cover_ratio(2.0, 5.0, 0.0) - 0.4).abs() < 1e-12);
    assert!(projected_ground_cover_ratio(2.0, 5.0, 90.0).abs() < 1e-12);
}

/// A fixed array doesn't move, whatever the sun does. This is the property the whole tracker
/// abstraction rests on and it's worth pinning before the ones that do move
#[test]
fn a_fixed_array_never_rotates() {
    for elevation in [-10.0, 0.0, 5.0, 45.0, 89.0] {
        for azimuth in [0.0, 90.0, 180.0, 270.0] {
            assert_eq!(
                tracker_rotation_deg(&array(FIXED_30), elevation, azimuth, NO_SITE_LATITUDE_DEG),
                30.0
            );
        }
    }
}

/// A horizontal north-south tracker points at the sun: due east at sunrise, flat at solar noon,
/// due west at sunset. That's the geometry itself, with nothing fitted
#[test]
fn a_horizontal_tracker_follows_the_sun_across_the_sky() {
    let tracker = Tracker::SingleAxis {
        horizontal_ns: true,
        axis_tilt_deg: 0.0,
        axis_azimuth_deg: 0.0,
        max_rotation_deg: 60.0,
        backtracking: false,
    };
    let morning = tracker_rotation_deg(&array(tracker), 20.0, 90.0, NO_SITE_LATITUDE_DEG);
    let noon = tracker_rotation_deg(&array(tracker), 60.0, 180.0, NO_SITE_LATITUDE_DEG);
    let evening = tracker_rotation_deg(&array(tracker), 20.0, 270.0, NO_SITE_LATITUDE_DEG);
    assert!(morning > 45.0, "morning rotation was {morning}");
    assert!(noon.abs() < 1e-9, "noon rotation was {noon}");
    assert!(evening < -45.0, "evening rotation was {evening}");
    // and it never exceeds its own stop
    assert!(
        tracker_rotation_deg(&array(tracker), 1.0, 90.0, NO_SITE_LATITUDE_DEG).abs() <= 60.0 + 1e-9
    );
}

/// Below the horizon every tracker parks flat, because there's nothing to track
#[test]
fn every_tracker_parks_below_the_horizon() {
    for tracker in [
        Tracker::SingleAxis {
            horizontal_ns: true,
            axis_tilt_deg: 0.0,
            axis_azimuth_deg: 0.0,
            max_rotation_deg: 60.0,
            backtracking: false,
        },
        Tracker::DualAxis {
            max_rotation_deg: 60.0,
            min_elevation_deg: 5.0,
        },
        // edge-on all day, and still level once the sun is down
        Tracker::CropFavoring {
            axis_azimuth_deg: 0.0,
            max_rotation_deg: 50.0,
            backtracking: false,
            track_from_solar_hour: 12.0,
            track_until_solar_hour: 12.0,
        },
    ] {
        assert_eq!(
            tracker_rotation_deg(&array(tracker), -1.0, 180.0, NO_SITE_LATITUDE_DEG),
            0.0
        );
    }
}

/// A dual-axis tracker faces the sun, so its tilt is the zenith angle until it hits its stop
#[test]
fn a_dual_axis_tracker_faces_the_sun_until_it_cannot() {
    let tracker = Tracker::DualAxis {
        max_rotation_deg: 60.0,
        min_elevation_deg: 5.0,
    };
    let rotation = |elevation: f64| {
        tracker_rotation_deg(&array(tracker), elevation, 180.0, NO_SITE_LATITUDE_DEG)
    };
    assert!((rotation(50.0) - 40.0).abs() < 1e-12);
    // 10 degrees of elevation wants 80 of tilt, and the stop is 60
    assert!((rotation(10.0) - 60.0).abs() < 1e-12);
}

/// The panel count is rows times modules per row times how many stack up the slope, and the
/// corners must sit between the clearance height and the clearance plus the rise
#[test]
fn the_snapshot_puts_every_panel_where_the_geometry_says() {
    let array = array(FIXED_30);
    let panels = panel_snapshot(&[array], 45.0, 180.0, NO_SITE_LATITUDE_DEG);
    assert_eq!(panels.len(), 2 * 4);
    // collector width 2.0 over module height 2.0 is one module up the slope
    assert_eq!(module_count(&array), 2 * 4);

    let rise = 2.0 * (30.0f64).to_radians().sin();
    for panel in &panels {
        assert!((panel.tilt_deg - 30.0).abs() < 1e-12);
        let lowest = panel.corners.iter().map(|c| c.z_m).fold(f64::MAX, f64::min);
        let highest = panel.corners.iter().map(|c| c.z_m).fold(f64::MIN, f64::max);
        assert!((lowest - 2.5).abs() < 1e-9, "lowest corner {lowest}");
        assert!(
            (highest - (2.5 + rise)).abs() < 1e-9,
            "highest corner {highest}"
        );
    }
    // and the normal is a unit vector, which nothing downstream checks
    let n = panels[0].normal;
    assert!((n.x * n.x + n.y * n.y + n.z * n.z - 1.0).abs() < 1e-12);
}

/// A tracker turns about its torque tube, which stands at the clearance height, so a panel posed
/// at 60 degrees reaches half the collector width times sin 60 either side of it. The array's
/// height readout is the same pose at the stop, and a fixed row still rises its whole width off
/// its lower edge
#[test]
fn a_tracker_turns_about_its_axis_at_the_clearance_height() {
    let tracked = array(Tracker::DualAxis {
        max_rotation_deg: 60.0,
        min_elevation_deg: 5.0,
    });
    // 10 degrees of elevation wants 80 of tilt, and the stop holds it at 60. Half the 2 m
    // collector is 1 m
    let panels = panel_snapshot(&[tracked], 10.0, 180.0, NO_SITE_LATITUDE_DEG);
    let half_rise = (60.0f64).to_radians().sin();
    for panel in &panels {
        assert!((panel.tilt_deg - 60.0).abs() < 1e-12);
        let lowest = panel.corners.iter().map(|c| c.z_m).fold(f64::MAX, f64::min);
        let highest = panel.corners.iter().map(|c| c.z_m).fold(f64::MIN, f64::max);
        assert!(
            (lowest - (2.5 - half_rise)).abs() < 1e-9,
            "lowest corner {lowest}"
        );
        assert!(
            (highest - (2.5 + half_rise)).abs() < 1e-9,
            "highest corner {highest}"
        );
    }
    let tallest = derived_array_metrics(&tracked).max_height_m;
    assert!(
        (tallest - (2.5 + half_rise)).abs() < 1e-9,
        "max height {tallest}"
    );
    let fixed = derived_array_metrics(&array(FIXED_30)).max_height_m;
    assert!((fixed - 3.5).abs() < 1e-9, "fixed max height {fixed}");
}

/// A tracker turns the rows, so the surface azimuth must move with it, and a fixed array's must
/// not. This is the pose both the snapshot and the PV chain read, so a disagreement here would
/// make the picture and the energy describe different arrays
#[test]
fn the_pose_is_one_answer_for_the_snapshot_and_the_chain() {
    let fixed = surface_orientation(&array(FIXED_30), 45.0, 200.0, NO_SITE_LATITUDE_DEG);
    assert!((fixed.surface_azimuth_deg - 180.0).abs() < 1e-12);
    assert!((fixed.tilt_deg - 30.0).abs() < 1e-12);

    let tracked = surface_orientation(
        &array(Tracker::SingleAxis {
            horizontal_ns: true,
            axis_tilt_deg: 0.0,
            axis_azimuth_deg: 0.0,
            max_rotation_deg: 60.0,
            backtracking: false,
        }),
        20.0,
        90.0,
        NO_SITE_LATITUDE_DEG,
    );
    // rotated east, so the surface faces 90 degrees round from the axis
    assert!((tracked.surface_azimuth_deg - 90.0).abs() < 1e-9);
    assert!(tracked.tilt_deg > 0.0);
}

// The crop-favoring schedule

/// The (latitude, longitude) of Upper Deerfield Township, New Jersey, the township the Rutgers
/// trial's farm is in, at the point `scripts/rarec-2024.mjs` uses
const RAREC_SITE: (f64, f64) = (39.495, -75.217);
/// The (latitude, longitude) of Canberra, a southern site
const CANBERRA_SITE: (f64, f64) = (-35.281, 149.13);
/// The Rutgers trial's stop
const STOP_DEG: f64 = 60.0;
/// The planner's three schedules as (track from, track until) in solar hours: Valle et al. 2017's
/// default, mornings until 10, and the empty window, edge-on all day
const SCHEDULES: [(f64, f64); 3] = [(11.0, 15.0), (10.0, 24.0), (12.0, 12.0)];
/// `Date.UTC(2021, 0, 1)`
const START_2021_MS: f64 = 1_609_459_200_000.0;

/// A tracker on rows that run along its axis, as the planner keeps them
fn along_its_rows(tracker: Tracker, axis_azimuth_deg: f64) -> PvArray {
    let mut tracked = array(tracker);
    tracked.geometry.row_azimuth_deg = axis_azimuth_deg;
    tracked
}

/// A crop-favoring row at the Rutgers trial's stop, on a schedule of (track from, track until)
fn crop_favoring(axis_azimuth_deg: f64, backtracking: bool, schedule: (f64, f64)) -> PvArray {
    along_its_rows(
        Tracker::CropFavoring {
            axis_azimuth_deg,
            max_rotation_deg: STOP_DEG,
            backtracking,
            track_from_solar_hour: schedule.0,
            track_until_solar_hour: schedule.1,
        },
        axis_azimuth_deg,
    )
}

/// The horizontal single-axis mode on the same axis, with the same stop and backtracking flag
fn horizontal_single_axis(axis_azimuth_deg: f64, backtracking: bool) -> PvArray {
    along_its_rows(
        Tracker::SingleAxis {
            horizontal_ns: true,
            axis_tilt_deg: 0.0,
            axis_azimuth_deg,
            max_rotation_deg: STOP_DEG,
            backtracking,
        },
        axis_azimuth_deg,
    )
}

/// The sun's elevation and azimuth in degrees, from its hour angle and declination at a latitude,
/// through the closed form in east, north and up
fn sun_at(hour_angle_deg: f64, declination_deg: f64, latitude_deg: f64) -> (f64, f64) {
    let (h, d, lat) = (
        hour_angle_deg.to_radians(),
        declination_deg.to_radians(),
        latitude_deg.to_radians(),
    );
    let east = -d.cos() * h.sin();
    let north = lat.cos() * d.sin() - lat.sin() * d.cos() * h.cos();
    let up = lat.sin() * d.sin() + lat.cos() * d.cos() * h.cos();
    (
        up.atan2(east.hypot(north)).to_degrees(),
        east.atan2(north).to_degrees().rem_euclid(360.0),
    )
}

/// The suns above the horizon at a latitude through a year, as (solar hour, elevation, azimuth):
/// seven declinations from solstice to solstice and hour angles 2.5 degrees apart, set half a step
/// off the meridian, so no sun stands straight along a north-south axis or on a schedule's edge
fn daylit_suns(latitude_deg: f64) -> Vec<(f64, f64, f64)> {
    let mut suns = Vec::new();
    for declination_deg in [-23.44, -16.0, -8.0, 0.0, 8.0, 16.0, 23.44] {
        for step in 0_u32..144 {
            let hour_angle_deg = -178.75 + 2.5 * f64::from(step);
            let (elevation_deg, azimuth_deg) =
                sun_at(hour_angle_deg, declination_deg, latitude_deg);
            if elevation_deg > 0.0 {
                suns.push((12.0 + hour_angle_deg / 15.0, elevation_deg, azimuth_deg));
            }
        }
    }
    suns
}

/// One crop-favoring row under one sun
#[derive(Debug, Clone, Copy)]
struct Case {
    latitude_deg: f64,
    axis_azimuth_deg: f64,
    schedule: (f64, f64),
    backtracking: bool,
    solar_hour: f64,
    elevation_deg: f64,
    azimuth_deg: f64,
}

impl Case {
    fn array(&self) -> PvArray {
        crop_favoring(self.axis_azimuth_deg, self.backtracking, self.schedule)
    }

    /// Whether the sun stands in the schedule's tracking window, read off the hour angle the sun
    /// was built from
    fn tracks(&self) -> bool {
        self.schedule.0 <= self.solar_hour && self.solar_hour < self.schedule.1
    }

    /// The unit vector toward the sun, in east, north and up
    fn sun(&self) -> [f64; 3] {
        let (el, az) = (
            self.elevation_deg.to_radians(),
            self.azimuth_deg.to_radians(),
        );
        [el.cos() * az.sin(), el.cos() * az.cos(), el.sin()]
    }

    /// A vector's reach across the rows, toward the side the axis azimuth plus 90 degrees points to
    fn across(&self, v: [f64; 3]) -> f64 {
        let side = (self.axis_azimuth_deg + 90.0).to_radians();
        v[0] * side.sin() + v[1] * side.cos()
    }

    /// How far the sun stands from straight up, seen along the axis: the size of the rotation
    /// that faces it squarely
    fn sun_off_vertical_deg(&self) -> f64 {
        let sun = self.sun();
        self.across(sun).abs().atan2(sun[2]).to_degrees()
    }
}

/// Every case the schedule tests sweep: a northern and a southern site, an axis pointing north and
/// one pointing south, each schedule, backtracking off and on, and each site's suns through a year
fn schedule_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for latitude_deg in [RAREC_SITE.0, CANBERRA_SITE.0] {
        let suns = daylit_suns(latitude_deg);
        for axis_azimuth_deg in [0.0, 180.0] {
            for schedule in SCHEDULES {
                for backtracking in [false, true] {
                    cases.extend(
                        suns.iter()
                            .map(|&(solar_hour, elevation_deg, azimuth_deg)| Case {
                                latitude_deg,
                                axis_azimuth_deg,
                                schedule,
                                backtracking,
                                solar_hour,
                                elevation_deg,
                                azimuth_deg,
                            }),
                    );
                }
            }
        }
    }
    cases
}

/// The unit normal of the plane through a panel's corners
fn plane_normal(corners: &[Vec3M; 4]) -> [f64; 3] {
    let from_first = |corner: &Vec3M| {
        [
            corner.x_m - corners[0].x_m,
            corner.y_m - corners[0].y_m,
            corner.z_m - corners[0].z_m,
        ]
    };
    let (a, b) = (from_first(&corners[1]), from_first(&corners[3]));
    let normal = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let length = normal.iter().map(|c| c * c).sum::<f64>().sqrt();
    normal.map(|c| c / length)
}

/// In its edge-on hours a crop-favoring row turns a quarter turn back from facing the sun, to the
/// edge-on pose nearer level, and wherever its stop allows that pose the sun's rays lie in the
/// plane through the panel's corners. Backtracking is on in half the cases, and the edge-on hours
/// ignore it
#[test]
fn in_its_edge_on_hours_a_crop_favoring_panel_lies_along_the_suns_rays() {
    // edge-on poses turned each way, [negative, positive], so mornings and afternoons both count
    let mut turned = [0_u32; 2];
    for case in schedule_cases() {
        if case.tracks() || 90.0 - case.sun_off_vertical_deg() > STOP_DEG - 1e-6 {
            continue;
        }
        let tracked = case.array();
        let (elevation, azimuth, latitude) =
            (case.elevation_deg, case.azimuth_deg, case.latitude_deg);
        let panel = panel_snapshot(&[tracked], elevation, azimuth, latitude)[0];
        let normal = plane_normal(&panel.corners);
        let along: f64 = normal.iter().zip(case.sun()).map(|(n, s)| n * s).sum();
        assert!(
            along.abs() < 1e-9,
            "{case:?}: rays meet the panel at {along}"
        );
        let rotation = tracker_rotation_deg(&tracked, elevation, azimuth, latitude);
        turned[usize::from(rotation > 0.0)] += 1;
    }
    // 3,368 each way when written
    assert!(turned.iter().all(|&count| count > 1000), "{turned:?}");
}

/// Where the edge-on pose lies past the stop, with the sun closer than 90 degrees less the stop
/// to straight up as seen along the axis, the row holds the stop on the side away from the sun:
/// tilted by the stop, its face turned from the sun's side of the axis. A sun straight along the
/// axis, at an azimuth of +0 or -0, counts on the positive side, so the row holds the negative stop
#[test]
fn past_its_stop_an_edge_on_row_holds_the_stop_on_the_side_away_from_the_sun() {
    let mut held = 0_u32;
    for case in schedule_cases() {
        if case.tracks() || 90.0 - case.sun_off_vertical_deg() <= STOP_DEG + 1e-6 {
            continue;
        }
        let tracked = case.array();
        let (elevation, azimuth, latitude) =
            (case.elevation_deg, case.azimuth_deg, case.latitude_deg);
        let pose = surface_orientation(&tracked, elevation, azimuth, latitude);
        assert!(
            (pose.tilt_deg - STOP_DEG).abs() < 1e-9,
            "{case:?}: tilted {}",
            pose.tilt_deg
        );
        let face = panel_snapshot(&[tracked], elevation, azimuth, latitude)[0].normal;
        let facing = case.across([face.x, face.y, face.z]);
        assert!(
            facing * case.across(case.sun()) < 0.0,
            "{case:?}: faces the sun's side"
        );
        held += 1;
    }
    // 1,328 when written
    assert!(held > 1000, "{held} poses held at the stop");

    let along_the_axis = crop_favoring(0.0, false, (12.0, 12.0));
    for azimuth in [0.0, -0.0] {
        let rotation = tracker_rotation_deg(&along_the_axis, 45.0, azimuth, CANBERRA_SITE.0);
        assert!(
            (rotation + STOP_DEG).abs() < 1e-12,
            "azimuth {azimuth:?}: {rotation}"
        );
    }
}

/// In its tracking hours a crop-favoring row takes the pose of the horizontal single-axis mode on
/// the same axis, stop and backtracking flag. Both come through one function, so the poses are
/// held equal to the bit
#[test]
fn in_its_tracking_hours_a_crop_favoring_row_poses_as_the_horizontal_single_axis_mode() {
    let mut tracking_hours = 0_u32;
    for case in schedule_cases().into_iter().filter(Case::tracks) {
        let pose = |tracked: &PvArray| {
            surface_orientation(
                tracked,
                case.elevation_deg,
                case.azimuth_deg,
                case.latitude_deg,
            )
        };
        assert_eq!(
            pose(&case.array()),
            pose(&horizontal_single_axis(
                case.axis_azimuth_deg,
                case.backtracking
            )),
            "{case:?}"
        );
        tracking_hours += 1;
    }
    // 4,032 when written
    assert!(tracking_hours > 1000, "{tracking_hours} tracking hours");
}

/// Solar time read off the sun's direction is the hour angle the SPA made that direction from, at
/// 15 degrees to the hour. The SPA reports the topocentric hour angle, the one its elevation and
/// azimuth come from. Every hour of 2021 at its half past, night included, at RAREC's township and
/// at Canberra.
///
/// The two met within 7.1e-15 hours on macOS when this was written, two steps of the last bit at
/// 24. The tolerance, 1e-12 hours, leaves room for a libm that rounds differently
#[test]
fn solar_time_is_the_spas_hour_angle_read_back_off_the_suns_direction() {
    let mut worst_hours = 0.0_f64;
    for (latitude_deg, longitude_deg) in [RAREC_SITE, CANBERRA_SITE] {
        let observer = Observer {
            latitude_deg,
            longitude_deg,
            elevation_m: 0.0,
            pressure_mb: 1013.25,
            temperature_c: 12.0,
        };
        for hour in 0_u32..8760 {
            let utc_ms = START_2021_MS + (f64::from(hour) + 0.5) * 3_600_000.0;
            let position = spa_position(utc_ms, &observer);
            let read = solar_time_hours(
                position.geometric_elevation_deg,
                position.azimuth_deg,
                latitude_deg,
            );
            // the SPA's hour angle runs from 0 to 360, so the two meet on a 24-hour circle
            let gap =
                (read - (12.0 + position.hour_angle_deg / 15.0) + 12.0).rem_euclid(24.0) - 12.0;
            worst_hours = worst_hours.max(gap.abs());
        }
    }
    assert!(worst_hours < 1e-12, "{worst_hours} hours apart");
}

/// Solar time recovers the hour a sun direction was built from: the direction from an hour angle,
/// a declination and a latitude through the closed form, read back at 15 degrees to the hour.
/// Every quarter hour, solstice to solstice, from 66 degrees south to 66 north. The worst gap was
/// 3.6e-15 hours when this was written
#[test]
fn solar_time_recovers_the_hour_a_sun_direction_was_built_from() {
    for latitude_deg in [
        -66.0,
        CANBERRA_SITE.0,
        -12.0,
        0.0,
        23.44,
        RAREC_SITE.0,
        66.0,
    ] {
        for declination_deg in [-23.44, -10.0, 0.0, 10.0, 23.44] {
            for step in 0_u32..96 {
                let hour = 0.125 + 0.25 * f64::from(step);
                let (elevation, azimuth) =
                    sun_at(15.0 * (hour - 12.0), declination_deg, latitude_deg);
                let read = solar_time_hours(elevation, azimuth, latitude_deg);
                assert!(
                    (read - hour).abs() < 1e-12,
                    "latitude {latitude_deg}, declination {declination_deg}: {hour} read as {read}"
                );
            }
        }
    }
}

/// Sun directly overhead, so a panel's shadow is the panel: same footprint, no displacement
#[test]
fn an_overhead_sun_casts_a_shadow_the_shape_of_the_panel() {
    let corners = [
        Vec3M {
            x_m: -1.0,
            y_m: -1.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 1.0,
            y_m: -1.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 1.0,
            y_m: 1.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: -1.0,
            y_m: 1.0,
            z_m: 3.0,
        },
    ];
    let shadow = project_panel_to_ground(
        &corners,
        UnitVec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    );
    for (projected, corner) in shadow.exterior.iter().zip(corners.iter()) {
        assert!((projected.x_m - corner.x_m).abs() < 1e-12);
        assert!((projected.y_m - corner.y_m).abs() < 1e-12);
    }
    assert!(point_in_polygon(Vec2M { x_m: 0.0, y_m: 0.0 }, &shadow));
    assert!(!point_in_polygon(Vec2M { x_m: 5.0, y_m: 0.0 }, &shadow));
}

/// A sun on the horizon lights nothing, and the kernel says so: it never divides by a vanishing
/// z or produces a shadow the length of the county
#[test]
fn a_sun_at_the_horizon_leaves_the_ground_dark() {
    let corners = vec![vec![
        Vec3M {
            x_m: -1.0,
            y_m: -1.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 1.0,
            y_m: -1.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 1.0,
            y_m: 1.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: -1.0,
            y_m: 1.0,
            z_m: 3.0,
        },
    ]];
    let grid = GridSpec {
        extent: Extent2D {
            min_x_m: -5.0,
            min_y_m: -5.0,
            max_x_m: 5.0,
            max_y_m: 5.0,
        },
        cell_size_m: 1.0,
        cols: 10,
        rows: 10,
    };
    let raster = beam_visibility_raster(
        &grid,
        &corners,
        UnitVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        0.0,
        &[],
        2,
    );
    assert!(raster.iter().all(|v| *v == 0.0));
}

/// A semi-transparent module is a shade level: a fully covered cell passes
/// exactly the transmittance, and an uncovered one passes everything
#[test]
fn transmittance_sets_what_a_shadowed_cell_still_receives() {
    let corners = vec![vec![
        Vec3M {
            x_m: -4.0,
            y_m: -4.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 4.0,
            y_m: -4.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 4.0,
            y_m: 4.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: -4.0,
            y_m: 4.0,
            z_m: 3.0,
        },
    ]];
    let grid = GridSpec {
        extent: Extent2D {
            min_x_m: -10.0,
            min_y_m: -10.0,
            max_x_m: 10.0,
            max_y_m: 10.0,
        },
        cell_size_m: 1.0,
        cols: 20,
        rows: 20,
    };
    let raster = beam_visibility_raster(
        &grid,
        &corners,
        UnitVec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        0.3,
        &[],
        2,
    );
    // the center cell is wholly under the panel, a corner cell is wholly outside it
    let center = raster[10 * 20 + 10];
    let corner = raster[0];
    assert!((f64::from(center) - 0.3).abs() < 1e-6, "center {center}");
    assert!((f64::from(corner) - 1.0).abs() < 1e-6, "corner {corner}");
}

/// Two faces of one crown stacked over the same ground cell: the smaller of their transmittances
/// wins, so a ray through both is counted once
#[test]
fn per_quad_transmittance_keeps_the_smallest_that_blocks_a_sample() {
    let lower = vec![
        Vec3M {
            x_m: -4.0,
            y_m: -4.0,
            z_m: 2.0,
        },
        Vec3M {
            x_m: 4.0,
            y_m: -4.0,
            z_m: 2.0,
        },
        Vec3M {
            x_m: 4.0,
            y_m: 4.0,
            z_m: 2.0,
        },
        Vec3M {
            x_m: -4.0,
            y_m: 4.0,
            z_m: 2.0,
        },
    ];
    let upper = vec![
        Vec3M {
            x_m: -4.0,
            y_m: -4.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 4.0,
            y_m: -4.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: 4.0,
            y_m: 4.0,
            z_m: 3.0,
        },
        Vec3M {
            x_m: -4.0,
            y_m: 4.0,
            z_m: 3.0,
        },
    ];
    let corners = vec![lower, upper];
    let grid = GridSpec {
        extent: Extent2D {
            min_x_m: -10.0,
            min_y_m: -10.0,
            max_x_m: 10.0,
            max_y_m: 10.0,
        },
        cell_size_m: 1.0,
        cols: 20,
        rows: 20,
    };
    // sun overhead, so both quads' shadows land exactly on their shared footprint. The scalar is
    // 1.0 so only the per-quad slice below can be the source of any shade
    let raster = beam_visibility_raster(
        &grid,
        &corners,
        UnitVec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        1.0,
        &[0.6, 0.3],
        2,
    );
    let center = raster[10 * 20 + 10];
    assert!((f64::from(center) - 0.3).abs() < 1e-6, "center {center}");
}

/// With the sun in the plane of the rows and low enough, an infinite row shades the whole pitch.
/// With the sun overhead it shades the projected width and no more
#[test]
fn infinite_row_shading_matches_its_closed_form() {
    // profile angle at or below zero: the sun is behind the array, everything is shaded
    assert_eq!(
        shaded_ground_fraction_infinite_rows(2.0, 5.0, 30.0, 0.0, 1.0),
        1.0
    );
    // straight overhead: tan(pi/2) is unbounded, so the term with it vanishes and the shaded
    // fraction is the projected GCR
    let overhead =
        shaded_ground_fraction_infinite_rows(2.0, 5.0, 30.0, std::f64::consts::FRAC_PI_2, 1.0);
    let projected = projected_ground_cover_ratio(2.0, 5.0, 30.0);
    assert!(
        (overhead - projected).abs() < 1e-9,
        "{overhead} against {projected}"
    );
}

/// A row shades its neighbor only once the shadow is longer than the pitch, which is what makes
/// this a loss to the array
#[test]
fn a_row_shades_its_neighbor_only_once_the_shadow_reaches_it() {
    // a high sun casts a short shadow and nothing reaches the next row
    assert_eq!(
        row_self_shade_fraction(2.0, 5.0, 30.0, std::f64::consts::FRAC_PI_2, 1.0),
        0.0
    );
    // a low sun casts a long one, and the fraction is 1 - pitch / shadow
    let low = row_self_shade_fraction(2.0, 5.0, 30.0, 0.15, 1.0);
    assert!(low > 0.0 && low < 1.0, "{low}");
}

/// Crossed strings between the horizon and the zenith is a half, which is the hemisphere split in
/// two: the analytic value Hottel's method gives for that pair of limits
#[test]
fn crossed_strings_gives_a_half_over_the_hemisphere() {
    let vf = crossed_strings_view_factor(0.0, std::f64::consts::FRAC_PI_2);
    assert!((vf - 0.5).abs() < 1e-12);
}

/// With nothing above it the ground sees the whole sky and no light is bounced back, so the gain
/// is exactly one. With a module above it the gain exceeds one and stays finite
#[test]
fn interreflection_is_unity_under_open_sky() {
    assert_eq!(interreflection_gain(1.0, 0.2, 0.05), 1.0);
    let under = interreflection_gain(0.4, 0.2, 0.05);
    assert!(under > 1.0 && under < 1.02, "{under}");
    // a physically impossible pair of reflectances is clamped: the denominator must never reach
    // zero
    assert!(interreflection_gain(0.0, 1.0, 1.0).is_finite());
}

/// The PVWatts v5 published total loss is 14.08%. This is the figure NREL states for its own
/// default stack, so it checks the fractions and the multiplicative combination together
#[test]
fn the_pvwatts_default_losses_total_the_published_figure() {
    let total = combined_loss_fraction(PVWATTS_DEFAULT_LOSSES);
    assert!((total - 0.1408).abs() < 0.0001, "got {total}");
}

/// At standard test conditions, 1000 W/m2 and 25 C, the DC model returns the nameplate exactly.
/// That's the definition of the nameplate, so it's a check on the whole expression
#[test]
fn the_dc_model_returns_the_nameplate_at_standard_test_conditions() {
    let dc = pvwatts_dc(1000.0, 25.0, 5.0, PVWATTS_GAMMA_PDC_PER_C);
    assert!((dc - 5.0).abs() < 1e-12, "got {dc}");
    // and a hot cell loses gamma per degree
    let hot = pvwatts_dc(1000.0, 45.0, 5.0, PVWATTS_GAMMA_PDC_PER_C);
    assert!((hot - 5.0 * (1.0 + PVWATTS_GAMMA_PDC_PER_C * 20.0)).abs() < 1e-12);
    assert_eq!(pvwatts_dc(0.0, 25.0, 5.0, PVWATTS_GAMMA_PDC_PER_C), 0.0);
}

/// The inverter can't pass more than its rating, and what it can't pass is reported and kept.
/// Clipping is the whole reason agrivoltaic arrays are oversized
#[test]
fn the_inverter_clips_and_says_how_much() {
    let rating = 10.0;
    let out = pvwatts_ac(30.0, rating, Some(PVWATTS_INVERTER));
    assert!((out.ac_kw - PVWATTS_INVERTER.nominal_efficiency * rating).abs() < 1e-12);
    assert!(out.clipped_kw > 0.0);
    // below the rating nothing is clipped, and efficiency is under one
    let under = pvwatts_ac(5.0, rating, Some(PVWATTS_INVERTER));
    assert_eq!(under.clipped_kw, 0.0);
    assert!(under.ac_kw < 5.0 && under.ac_kw > 4.0, "{}", under.ac_kw);
    assert_eq!(pvwatts_ac(0.0, rating, None).ac_kw, 0.0);
}

/// Faiman with no irradiance is air temperature, and the two thermal models agree in that limit
/// even though they disagree everywhere else. That shared limit is what makes it a check on both
#[test]
fn both_thermal_models_reduce_to_air_temperature_in_the_dark() {
    assert!((faiman_cell_temperature(0.0, 14.0, 2.0, FAIMAN_DEFAULT) - 14.0).abs() < 1e-12);
    assert!(
        (sapm_cell_temperature(0.0, 14.0, 2.0, SAPM_OPEN_RACK_GLASS_GLASS) - 14.0).abs() < 1e-12
    );
    // and in full sun both run hotter than the air, by tens of degrees, well past rounding noise
    let faiman = faiman_cell_temperature(1000.0, 14.0, 1.0, FAIMAN_DEFAULT);
    assert!(faiman > 40.0 && faiman < 60.0, "{faiman}");
}

/// The grid covers its extent and never exceeds the cap, which is what stops a large plot asking
/// for a raster nothing can bake
#[test]
fn the_grid_covers_its_extent_and_respects_the_cap() {
    let extent = Extent2D {
        min_x_m: 0.0,
        min_y_m: 0.0,
        max_x_m: 10.0,
        max_y_m: 6.0,
    };
    let grid = grid_for_extent(&extent, 0.5);
    assert_eq!(grid.cols, 20);
    assert_eq!(grid.rows, 12);
    assert!(grid.extent.max_x_m >= extent.max_x_m - 1e-12);

    // 10 km at 0.5 m would be 20,000 cells across. The cap is 1,024
    let huge = Extent2D {
        min_x_m: 0.0,
        min_y_m: 0.0,
        max_x_m: 10_000.0,
        max_y_m: 10_000.0,
    };
    let capped = grid_for_extent(&huge, 0.5);
    assert!(capped.cols <= 1024 && capped.rows <= 1024);
    assert!(capped.cell_size_m > 0.5);
}
