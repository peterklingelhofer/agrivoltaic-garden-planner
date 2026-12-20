//! What `pvlib.tracking.singleaxis` returns for a backtracking tracker, ported as data.
//!
//! Same structure and reason as `pvlib_transposition.rs`: the rotations below are pvlib 0.16.1's
//! own `tracker_theta`, so what they assert is that the backtracking is right and that it's
//! applied. Ten suns cross a summer day for six arrays: a level axis pointing south at a ground
//! cover ratio of 0.5 with a 60 degree stop, the same axis at 0.25 with no stop to hide the
//! backtracking peak, a level axis pointing north at 0.4, an axis tilted 20 degrees toward the
//! south, where the last sun sits behind the axis and its ideal rotation passes 90 degrees, and
//! two axes tilted off south, 10 degrees toward the east and 30 toward the southwest.
//!
//! The surface each rotation gives, pvlib's `surface_tilt` and `surface_azimuth` from
//! `calc_surface_orientation`, is data too (`SURFACES`), and so is the angle of incidence of a
//! dual-axis panel that faces the sun (`DUAL_AXIS_AOI`)

use agv_sim::geom::Vec2M;
use agv_sim::geometry::{
    surface_orientation, tracker_rotation_deg, ModuleSpec, PvArray, RowGeometry, Tracker,
};

/// (axis tilt, axis azimuth, stop, ground cover ratio, pvlib's rotation at each of `SUNS`)
type Case = (f64, f64, f64, f64, [f64; 10]);

/// The suns below stand at no site, and a single-axis pose reads no latitude
const LATITUDE_DEG: f64 = 0.0;

/// (apparent zenith, apparent azimuth), sunrise to sunset
const SUNS: [(f64, f64); 10] = [
    (88.0, 62.0),
    (80.0, 75.0),
    (70.0, 88.0),
    (55.0, 100.0),
    (35.0, 125.0),
    (20.0, 180.0),
    (45.0, 245.0),
    (72.0, 275.0),
    (86.0, 296.0),
    (84.0, 330.0),
];

const CASES: [Case; 6] = [
    (
        0.0,
        180.0,
        60.0,
        0.5,
        [
            -2.268428912,
            -10.703290937,
            -23.177877285,
            -54.586816547,
            -29.837566478,
            0.0,
            42.186261181,
            20.264118424,
            4.475796987,
            12.423179667,
        ],
    ),
    (
        0.0,
        180.0,
        90.0,
        0.25,
        [
            -6.830432442,
            -35.570527903,
            -69.988776342,
            -54.586816547,
            -29.837566478,
            0.0,
            42.186261181,
            71.935701973,
            13.626524728,
            43.499947639,
        ],
    ),
    (
        0.0,
        0.0,
        55.0,
        0.4,
        [
            3.405095523,
            16.330992865,
            38.804958386,
            54.586816547,
            29.837566478,
            0.0,
            -42.186261181,
            -32.759797448,
            -6.732702229,
            -19.078227109,
        ],
    ),
    (
        20.0,
        180.0,
        60.0,
        0.4,
        [
            -29.210287896,
            -6.91649598,
            -33.355631134,
            -53.928996393,
            -28.037137931,
            0.0,
            39.892077369,
            26.330317085,
            18.841337483,
            60.0,
        ],
    ),
    (
        10.0,
        90.0,
        55.0,
        0.35,
        [
            -55.0,
            -37.167822302,
            -3.753376152,
            11.407986337,
            20.322665563,
            20.283559455,
            27.056160330,
            -30.664217780,
            -45.132866523,
            -2.050991285,
        ],
    ),
    (
        30.0,
        225.0,
        70.0,
        0.3,
        [
            -70.0,
            -70.0,
            -18.473316972,
            -68.685717289,
            -40.575534217,
            -14.506303616,
            14.360825242,
            51.801617572,
            36.731076575,
            9.882031247,
        ],
    ),
];

/// pvlib 0.16.1's `surface_tilt` and `surface_azimuth` for each of `CASES`' suns, in the order of
/// `CASES`. Where the tilt is 0, a level tracker has no facing, and pvlib sets the azimuth a
/// quarter turn from the axis on the side the planner doesn't, so the azimuth is compared where the
/// panel is tilted
const SURFACES: [([f64; 10], [f64; 10]); 6] = [
    (
        [
            2.268428912,
            10.703290937,
            23.177877285,
            54.586816547,
            29.837566478,
            0.0,
            42.186261181,
            20.264118424,
            4.475796987,
            12.423179667,
        ],
        [
            90.0, 90.0, 90.0, 90.0, 90.0, 90.0, 270.0, 270.0, 270.0, 270.0,
        ],
    ),
    (
        [
            6.830432442,
            35.570527903,
            69.988776342,
            54.586816547,
            29.837566478,
            0.0,
            42.186261181,
            71.935701973,
            13.626524728,
            43.499947639,
        ],
        [
            90.0, 90.0, 90.0, 90.0, 90.0, 90.0, 270.0, 270.0, 270.0, 270.0,
        ],
    ),
    (
        [
            3.405095523,
            16.330992865,
            38.804958386,
            54.586816547,
            29.837566478,
            0.0,
            42.186261181,
            32.759797448,
            6.732702229,
            19.078227109,
        ],
        [
            90.0, 90.0, 90.0, 90.0, 90.0, 270.0, 270.0, 270.0, 270.0, 270.0,
        ],
    ),
    (
        [
            34.895570542,
            21.115802971,
            38.288503348,
            56.407731548,
            33.961492082,
            20.0,
            43.864320271,
            32.626697485,
            27.209495425,
            61.975679326,
        ],
        [
            121.454752833,
            160.471760044,
            117.455297774,
            103.989876803,
            122.710269231,
            180.0,
            247.747268202,
            235.351482872,
            224.933996847,
            258.829770567,
        ],
    ),
    (
        [
            55.607254900,
            38.301226458,
            10.674476749,
            15.126616396,
            22.555999889,
            22.521136950,
            28.713680197,
            32.102038180,
            45.992897991,
            10.206064938,
        ],
        [
            6.932550137,
            12.900513786,
            69.303908694,
            139.285375271,
            154.879907958,
            154.833688422,
            161.223019316,
            16.323901762,
            9.806380252,
            78.347136783,
        ],
    ),
    (
        [
            72.770603437,
            72.770603437,
            34.774788139,
            71.652109523,
            48.868545836,
            33.026708767,
            32.969046358,
            57.619584118,
            46.046268018,
            31.441153401,
        ],
        [
            145.314104816,
            145.314104816,
            191.250931917,
            146.038925756,
            165.279134359,
            197.639794151,
            252.114959986,
            293.523421268,
            281.176226379,
            244.208826171,
        ],
    ),
];

/// (stop, sun elevation, sun azimuth, pvlib's `irradiance.aoi` of a surface that faces the sun,
/// tilted the sun's zenith angle up to the stop and level below 5 degrees of elevation)
const DUAL_AXIS_AOI: [(f64, f64, f64, f64); 24] = [
    (60.0, 2.0, 75.0, 88.000000000),
    (60.0, 4.9, 101.0, 85.100000000),
    (60.0, 5.0, 110.0, 25.000000000),
    (60.0, 10.0, 95.0, 20.000000000),
    (60.0, 22.0, 120.0, 8.000000000),
    (60.0, 35.0, 160.0, 0.000000854),
    (60.0, 50.0, 180.0, 0.000000854),
    (60.0, 62.0, 210.0, 0.000000000),
    (60.0, 75.0, 250.0, 0.000000000),
    (60.0, 88.0, 300.0, 0.000000000),
    (60.0, 30.0, 0.0, 0.000000000),
    (60.0, 12.0, 350.0, 18.000000000),
    (80.0, 2.0, 75.0, 88.000000000),
    (80.0, 4.9, 101.0, 85.100000000),
    (80.0, 5.0, 110.0, 5.000000000),
    (80.0, 10.0, 95.0, 0.000000854),
    (80.0, 22.0, 120.0, 0.000000000),
    (80.0, 35.0, 160.0, 0.000000854),
    (80.0, 50.0, 180.0, 0.000000854),
    (80.0, 62.0, 210.0, 0.000000000),
    (80.0, 75.0, 250.0, 0.000000000),
    (80.0, 88.0, 300.0, 0.000000000),
    (80.0, 30.0, 0.0, 0.000000000),
    (80.0, 12.0, 350.0, 0.000000000),
];

/// A 2 m collector at the pitch that gives the case's ground cover ratio
fn tracker_array(axis_tilt_deg: f64, axis_azimuth_deg: f64, stop_deg: f64, gcr: f64) -> PvArray {
    PvArray {
        geometry: RowGeometry {
            collector_width_m: 2.0,
            pitch_m: 2.0 / gcr,
            row_length_m: 10.0,
            row_count: 3,
            modules_per_row: 4,
            clearance_height_m: 2.5,
            row_azimuth_deg: axis_azimuth_deg,
            origin_m: Vec2M { x_m: 0.0, y_m: 0.0 },
        },
        tracker: Tracker::SingleAxis {
            horizontal_ns: axis_tilt_deg == 0.0,
            axis_tilt_deg,
            axis_azimuth_deg,
            max_rotation_deg: stop_deg,
            backtracking: true,
            panels_above_axis_m: 0.0,
        },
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

/// A dual-axis array on rows running along 180 degrees, with the stop and lowest elevation given
fn dual_axis_array(stop_deg: f64, min_elevation_deg: f64) -> PvArray {
    let mut array = tracker_array(0.0, 180.0, stop_deg, 0.5);
    array.tracker = Tracker::DualAxis {
        max_rotation_deg: stop_deg,
        min_elevation_deg,
    };
    array
}

#[test]
fn backtracking_turns_the_rows_where_pvlib_does() {
    for (axis_tilt_deg, axis_azimuth_deg, stop_deg, gcr, thetas) in CASES {
        let array = tracker_array(axis_tilt_deg, axis_azimuth_deg, stop_deg, gcr);
        for ((zenith, azimuth), expected) in SUNS.iter().zip(thetas) {
            let rotation = tracker_rotation_deg(&array, 90.0 - zenith, *azimuth, LATITUDE_DEG);
            assert!(
                (rotation - expected).abs() < 1e-6,
                "axis {axis_tilt_deg}/{axis_azimuth_deg}, GCR {gcr}, sun {zenith}/{azimuth}: \
                 {rotation} against pvlib's {expected}"
            );
        }
    }
}

/// With no stop in the way, a backtracking row turns furthest where its shadow first reaches the
/// next row, at acos(GCR), and never past it. Swept from the horizon to overhead due east, a minute
/// of arc apart, so the sweep can land up to one step short of that peak
#[test]
fn backtracking_peaks_at_acos_of_the_ground_cover_ratio() {
    let array = tracker_array(0.0, 180.0, 90.0, 0.25);
    let peak = (1..=5400)
        .map(|step| tracker_rotation_deg(&array, step as f64 / 60.0, 90.0, LATITUDE_DEG).abs())
        .fold(0.0, f64::max);
    let expected = 0.25f64.acos().to_degrees();
    assert!(peak <= expected + 1e-9, "peak {peak} past {expected}");
    assert!(
        expected - peak < 1.0 / 60.0,
        "peak {peak} short of {expected}"
    );
}

/// pvlib's `calc_surface_orientation` gives the surface a tilted axis stands at: tilted by the axis
/// as well as by the turn, at an azimuth the slope swings off the square to the axis. Every case
/// above, the level ones included, which pose as the rotation's size and a quarter turn off the
/// axis
#[test]
fn the_surface_stands_where_pvlibs_calc_surface_orientation_puts_it() {
    let mut tilted_compared = 0;
    for ((axis_tilt_deg, axis_azimuth_deg, stop_deg, gcr, _), (tilts, azimuths)) in
        CASES.into_iter().zip(SURFACES)
    {
        let array = tracker_array(axis_tilt_deg, axis_azimuth_deg, stop_deg, gcr);
        for (((zenith, azimuth), tilt), surface_azimuth) in SUNS.iter().zip(tilts).zip(azimuths) {
            let pose = surface_orientation(&array, 90.0 - zenith, *azimuth, LATITUDE_DEG);
            let label = format!(
                "axis {axis_tilt_deg}/{axis_azimuth_deg}, GCR {gcr}, sun {zenith}/{azimuth}"
            );
            assert!(
                (pose.tilt_deg - tilt).abs() < 1e-8,
                "{label}: tilt {} against pvlib's {tilt}",
                pose.tilt_deg
            );
            if tilt > 1e-6 {
                let off =
                    (pose.surface_azimuth_deg - surface_azimuth + 180.0).rem_euclid(360.0) - 180.0;
                assert!(
                    off.abs() < 1e-8,
                    "{label}: azimuth {} against pvlib's {surface_azimuth}",
                    pose.surface_azimuth_deg
                );
            }
            if axis_tilt_deg > 0.0 {
                tilted_compared += 1;
            }
        }
    }
    assert_eq!(tilted_compared, 30);
}

/// A dual-axis panel faces the sun: its angle of incidence is 0 while the sun is within the stop of
/// overhead, the sun's zenith angle less the stop past it, and the zenith angle itself where the
/// panel lies level below its lowest elevation. The pose is read back through the angle of
/// incidence, the cosine of which is compared, since the angle isn't well conditioned near 0
#[test]
fn a_dual_axis_panel_faces_the_sun_within_its_stop_and_rests_level_below_its_lowest_elevation() {
    let mut facing = 0;
    let mut level = 0;
    for (stop_deg, elevation, azimuth, pvlib_aoi) in DUAL_AXIS_AOI {
        let array = dual_axis_array(stop_deg, 5.0);
        let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
        let zenith = (90.0 - elevation).to_radians();
        let tilt = pose.tilt_deg.to_radians();
        let cos_aoi = tilt.cos() * zenith.cos()
            + tilt.sin()
                * zenith.sin()
                * (azimuth.to_radians() - pose.surface_azimuth_deg.to_radians()).cos();
        let want = pvlib_aoi.to_radians().cos();
        assert!(
            (cos_aoi - want).abs() < 1e-12,
            "stop {stop_deg}, sun {elevation}/{azimuth}: cos(AOI) {cos_aoi} against pvlib's {want}"
        );
        if elevation >= 5.0 && 90.0 - elevation <= stop_deg {
            assert!(
                pvlib_aoi < 1e-5,
                "pvlib's own facing panel has an AOI of {pvlib_aoi}"
            );
            facing += 1;
        }
        if elevation < 5.0 {
            assert_eq!(pose.tilt_deg, 0.0);
            level += 1;
        }
    }
    // the suns within the stop of overhead, 6 at a stop of 60 and 9 at 80, and the 2 below the
    // lowest elevation at each
    assert_eq!((facing, level), (15, 4));
}

/// A dual-axis array that stands level, a quarter turn from its rows, is the pose the night and the
/// bake's extent read, and a dual-axis panel that stands at its stop holds it
#[test]
fn a_dual_axis_panel_rests_square_to_its_rows_and_holds_its_stop() {
    let array = dual_axis_array(60.0, 5.0);
    let rest = surface_orientation(&array, -90.0, 0.0, LATITUDE_DEG);
    assert_eq!(rest.tilt_deg, 0.0);
    // the array's rows run along 180, so a level panel faces 270
    assert!((rest.surface_azimuth_deg - 270.0).abs() < 1e-12);
    let low_sun = surface_orientation(&array, 8.0, 305.0, LATITUDE_DEG);
    assert_eq!(low_sun.tilt_deg, 60.0);
    assert!((low_sun.surface_azimuth_deg - 305.0).abs() < 1e-12);
    // a sun azimuth outside 0 to 360 faces the same way, written in the range
    let wrapped = surface_orientation(&array, 40.0, -55.0, LATITUDE_DEG);
    assert!((wrapped.surface_azimuth_deg - 305.0).abs() < 1e-12);
}
