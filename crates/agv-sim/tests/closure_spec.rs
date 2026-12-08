//! The two closures: which component each rewrites in GHI = DNI cos z + DHI.
//!
//! `Diffuse` is every source's rule and `Beam` is PVGIS's (Decision Record 2.5a): its global and
//! diffuse stand at the moment they're documented for, and its beam, which PVGIS computed at the
//! HH:00 sun, is derived again at the sun the sample carries

use agv_sim::decomposition::{
    decompose, decompose_with_closure, enforce_beam_consistency, enforce_component_consistency,
    rederived_beam, ClosureComponent, DecompositionModel, DecompositionSample, BEAM_MIN_COS_ZENITH,
};

const I0: f64 = 1_361.0;

/// One sunlit hour at `elevation_deg`, the same apparent and geometric
fn sample(elevation_deg: f64, ghi: f64, dni: f64, dhi: f64) -> DecompositionSample {
    DecompositionSample {
        utc_millis: 0.0,
        ghi_wm2: ghi,
        dni_wm2: dni,
        dhi_wm2: dhi,
        geometric_elevation_deg: elevation_deg,
        apparent_elevation_deg: elevation_deg,
        absolute_air_mass: 1.5,
        extraterrestrial_normal_wm2: I0,
    }
}

fn beam_closure(samples: &[DecompositionSample]) -> Vec<(f64, f64, f64)> {
    let dni: Vec<f64> = samples.iter().map(|s| s.dni_wm2).collect();
    let dhi: Vec<f64> = samples.iter().map(|s| s.dhi_wm2).collect();
    enforce_beam_consistency(samples, &dni, &dhi)
        .iter()
        .map(|c| (c.ghi_wm2, c.dni_wm2, c.dhi_wm2))
        .collect()
}

#[test]
fn the_wire_codes_are_what_the_javascript_sends() {
    assert_eq!(
        ClosureComponent::from_code(0),
        Some(ClosureComponent::Diffuse)
    );
    assert_eq!(ClosureComponent::from_code(1), Some(ClosureComponent::Beam));
    assert_eq!(ClosureComponent::from_code(2), None);
    assert_eq!(ClosureComponent::default(), ClosureComponent::Diffuse);
}

/// A beam computed at another sun misses the hour. The global and the diffuse stay as given and the
/// beam becomes the one that closes it at this sun
#[test]
fn the_beam_closure_keeps_the_global_and_the_diffuse_and_derives_the_beam() {
    let hour = sample(45.0, 600.0, 650.0, 100.0);
    let cos_zenith = 45.0_f64.to_radians().sin();
    let [(ghi, dni, dhi)] = beam_closure(&[hour])[..] else {
        panic!("one hour in, one hour out")
    };
    assert_eq!((ghi, dhi), (600.0, 100.0));
    assert!((dni - 500.0 / cos_zenith).abs() < 1e-3, "{dni}");
    assert!((ghi - (dni * cos_zenith + dhi)).abs() < 1e-3);
    // the diffuse closure keeps the beam and moves the miss into the diffuse
    let [diffuse] = enforce_component_consistency(&[hour], &[650.0], &[100.0])[..] else {
        panic!("one hour in, one hour out")
    };
    assert_eq!(diffuse.dni_wm2, 650.0);
    assert!((diffuse.dhi_wm2 - 100.0).abs() > 5.0);
}

/// Where the quotient isn't a beam the hour closes into the diffuse, as it does for every source
#[test]
fn the_beam_closure_falls_back_to_the_diffuse_closure_where_no_beam_comes_out() {
    let low = (BEAM_MIN_COS_ZENITH * 0.9).asin().to_degrees();
    let hours = [
        // the sun lower than the floor
        sample(low, 40.0, 300.0, 10.0),
        // a diffuse above the global, so a negative beam
        sample(40.0, 300.0, 200.0, 350.0),
        // a quotient above the extraterrestrial normal irradiance
        sample(20.0, 1_200.0, 400.0, 50.0),
    ];
    for hour in hours {
        assert_eq!(rederived_beam(&hour, hour.dhi_wm2), None, "{hour:?}");
        let [fell_back] = beam_closure(&[hour])[..] else {
            panic!("one hour in, one hour out")
        };
        let [closed] = enforce_component_consistency(&[hour], &[hour.dni_wm2], &[hour.dhi_wm2])[..]
        else {
            panic!("one hour in, one hour out")
        };
        assert_eq!(
            fell_back,
            (closed.ghi_wm2, closed.dni_wm2, closed.dhi_wm2),
            "{hour:?}"
        );
    }
    // an hour with a beam, one step over the floor, derives it
    let derivable = sample(
        (BEAM_MIN_COS_ZENITH * 1.1).asin().to_degrees(),
        40.0,
        300.0,
        10.0,
    );
    assert!(rederived_beam(&derivable, 10.0).is_some());
}

#[test]
fn the_sun_below_the_horizon_zeroes_the_hour_under_either_closure() {
    let night = sample(-1.0, 3.0, 0.0, 3.0);
    assert_eq!(beam_closure(&[night]), vec![(0.0, 0.0, 0.0)]);
    let [closed] = enforce_component_consistency(&[night], &[0.0], &[3.0])[..] else {
        panic!("one hour in, one hour out")
    };
    assert_eq!(
        (closed.ghi_wm2, closed.dni_wm2, closed.dhi_wm2),
        (0.0, 0.0, 0.0)
    );
}

/// `Diffuse` is `decompose`, and `Beam` is a different closure of the same series
#[test]
fn the_closure_a_series_names_is_the_one_it_ends_in() {
    let hours = [
        sample(45.0, 600.0, 650.0, 100.0),
        sample(30.0, 400.0, 500.0, 90.0),
        sample(-5.0, 0.0, 0.0, 0.0),
    ];
    let model = DecompositionModel::Passthrough;
    let plain = decompose(&hours, model, -5.0);
    assert_eq!(
        decompose_with_closure(&hours, model, -5.0, ClosureComponent::Diffuse),
        plain
    );
    let beam = decompose_with_closure(&hours, model, -5.0, ClosureComponent::Beam);
    assert_ne!(beam, plain);
    assert_eq!((beam[0].ghi_wm2, beam[0].dhi_wm2), (600.0, 100.0));
    assert_eq!(beam[2], plain[2]);
}
