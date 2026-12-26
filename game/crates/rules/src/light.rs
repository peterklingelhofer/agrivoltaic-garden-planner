//! A bed's light from the coarse driver (`agv_sim::coarse`, report G5), as the `BedLight` every
//! planner rule reads (DESIGN.md 4.2: the measured day's light times the bed's shade fraction for
//! the month).
//!
//! The ground within one pitch of the row's long edges reads `Run::OneRow`, the coarse driver's
//! tile beside a row that stands alone: the strip behind the modules with `behind: true` and the
//! strip they face with `behind: false`. Its beam is the two-tile rule, so each strip loses its
//! beam for the part of the day the sun is across the row from it, as it would beside one physical
//! row, and its sky view factor is the one row's own, the tile behind the row and its mirror in
//! front. G5b measured it against the planner's CPU bake of one row, in points of the open sky:
//! -1.0 behind the row and -0.2 in front, both a little dark. Beyond one pitch a bed reads open
//! sky, and a bed across a strip's edge blends the two by the share of its footprint inside

use agv_agro::energy::observer_for;
use agv_agro::shade_response::SEASONAL_PAR_HALF_WIDTH;
use agv_agro::simulation::SeasonYear;
use agv_agro::types::{
    BedLight, LightHomogeneity, PvArray, RasterQuality, SkySubdivision, TrackerConfig,
};
use agv_sim::coarse::{CoarseLight, Run, TileArray, TileLight, daily_dli_under};
use agv_sim::units::{PAR_FRACTION_DEFAULT, PHOTON_CONVERSION_UMOL_PER_J, relative_shade_ratio};

use crate::footprint::Footprint;
use crate::library::GameError;

/// The strip the modules face, within one pitch of the row
pub const FRONT_STRIP: Run = Run::OneRow { behind: false };

/// The strip the modules turn their backs to, within one pitch of the row: north of the example
/// garden's south-facing row
pub const BACK_STRIP: Run = Run::OneRow { behind: true };

/// The one panel row: where it stands, what the coarse driver reads of it and the planner's array
/// for the energy report and the space stage
#[derive(Debug, Clone, PartialEq)]
pub struct PanelRow {
    /// The ground under the modules, the collector's width as projected at its tilt across the
    /// row and the row's length along it
    pub footprint: Footprint,
    pub tile: TileArray,
    /// One row of the example garden's array, as long as `footprint`
    pub array: PvArray,
}

impl PanelRow {
    /// The example garden's array as one row of `modules_per_row` module columns, its west or
    /// south end at `(x, y)`.
    ///
    /// The coarse driver reads the array's collector width, pitch, fixed tilt, clearance height,
    /// row and surface azimuths and the module's transmittance. The row runs east to west for a
    /// row azimuth near 90 or 270 degrees and north to south otherwise, and a tracker is refused,
    /// since the driver takes one tilt
    pub fn from_example(
        example: &PvArray,
        modules_per_row: u32,
        x: f64,
        y: f64,
    ) -> Result<PanelRow, GameError> {
        let TrackerConfig::Fixed {
            tilt_deg,
            surface_azimuth_deg,
        } = example.tracker
        else {
            return Err(GameError::TrackingArray);
        };
        let geometry = example.geometry;
        let tile = TileArray {
            collector_width_m: geometry.collector_width_m,
            pitch_m: geometry.pitch_m,
            tilt_deg,
            clearance_height_m: geometry.clearance_height_m,
            row_azimuth_deg: geometry.row_azimuth_deg,
            surface_azimuth_deg,
            transmittance: example.module.transmittance_fraction,
        };
        let length_m = f64::from(modules_per_row) * example.module.width_m;
        let depth_m = geometry.collector_width_m * tilt_deg.to_radians().cos();
        let footprint = if runs_east_west(geometry.row_azimuth_deg) {
            Footprint {
                x,
                y,
                width: length_m,
                length: depth_m,
            }
        } else {
            Footprint {
                x,
                y,
                width: depth_m,
                length: length_m,
            }
        };
        let mut array = example.clone();
        array.id = "row-1".to_owned();
        array.label = "Panel row".to_owned();
        array.geometry.row_count = 1;
        array.geometry.modules_per_row = modules_per_row;
        array.geometry.row_length_m = length_m;
        array.geometry.origin_m = agv_agro::types::Vec2M {
            x_m: footprint.x + footprint.width / 2.0,
            y_m: footprint.y + footprint.length / 2.0,
        };
        array.derived = derived_metrics(&array);
        Ok(PanelRow {
            footprint,
            tile,
            array,
        })
    }

    /// The row with its west edge at `x_m` east of the plot's corner, which slides a row running
    /// east to west along its length and carries one running north to south across the plot
    pub fn moved_to(&self, x_m: f64) -> PanelRow {
        let mut moved = self.clone();
        moved.footprint.x = x_m;
        moved.array.geometry.origin_m.x_m = x_m + moved.footprint.width / 2.0;
        moved
    }

    /// The two strips within one pitch of the row, the one the modules face first
    pub fn strips(&self) -> (Footprint, Footprint) {
        let row = self.footprint;
        let pitch = self.tile.pitch_m;
        let facing = self.tile.surface_azimuth_deg.to_radians();
        let (east, north) = (facing.sin(), facing.cos());
        let south_of = Footprint {
            y: row.y - pitch,
            length: pitch,
            ..row
        };
        let north_of = Footprint {
            y: row.y + row.length,
            length: pitch,
            ..row
        };
        let west_of = Footprint {
            x: row.x - pitch,
            width: pitch,
            ..row
        };
        let east_of = Footprint {
            x: row.x + row.width,
            width: pitch,
            ..row
        };
        if north.abs() >= east.abs() {
            if north < 0.0 {
                (south_of, north_of)
            } else {
                (north_of, south_of)
            }
        } else if east > 0.0 {
            (east_of, west_of)
        } else {
            (west_of, east_of)
        }
    }

    /// How much of a bed's ground lies in each strip
    pub fn shares(&self, bed: &Footprint) -> Shares {
        let (front, back) = self.strips();
        Shares {
            front: bed.share_inside(&front),
            back: bed.share_inside(&back),
        }
    }
}

fn runs_east_west(row_azimuth_deg: f64) -> bool {
    row_azimuth_deg.to_radians().sin().abs() >= std::f64::consts::FRAC_1_SQRT_2
}

/// The planner's derived figures for an array, from the physics' own derivation
fn derived_metrics(array: &PvArray) -> agv_agro::types::DerivedArrayMetrics {
    let derived =
        agv_sim::geometry::derived_array_metrics(&agv_sim::geometry::PvArray::from(array));
    agv_agro::types::DerivedArrayMetrics {
        ground_cover_ratio: derived.ground_cover_ratio,
        projected_ground_cover_ratio: derived.projected_ground_cover_ratio,
        max_height_m: derived.max_height_m,
        nameplate_dc_kw: derived.nameplate_dc_kw,
        nameplate_ac_kw: derived.nameplate_ac_kw,
    }
}

/// A bed's ground in each strip, 0 to 1 each, the rest under open sky
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shares {
    pub front: f64,
    pub back: f64,
}

impl Shares {
    pub fn open(&self) -> f64 {
        (1.0 - self.front - self.back).max(0.0)
    }
}

/// The three tiles one year gives the plot: open ground and the two strips
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tiles {
    pub open: TileLight,
    pub front: TileLight,
    pub back: TileLight,
    /// The hours the year carries, which `RasterQuality` reports as its sun directions
    pub hours: u32,
}

impl Tiles {
    /// One `CoarseLight` for the year, its observer the planner's `observerFor` of the year's
    /// site, and three tiles off it
    pub fn of(year: &SeasonYear, tile: &TileArray) -> Tiles {
        let weather = &year.weather;
        let mut light = CoarseLight::new(
            &weather.utc_millis,
            weather.irradiance_offset_ms,
            &weather.ghi_w_m2,
            &weather.dhi_w_m2,
            &observer_for(&year.site),
        );
        Tiles {
            open: light.for_tile(None, Run::Infinite),
            front: light.for_tile(Some(tile), FRONT_STRIP),
            back: light.for_tile(Some(tile), BACK_STRIP),
            hours: weather.utc_millis.len() as u32,
        }
    }
}

/// The `BedLight` of a bed with these shares, each figure the tiles' own blended by share.
///
/// A bed reads as one tile of the blended light, so its minimum is its mean and its homogeneity is
/// perfect. The quality block names the driver's inputs: one sun direction an hour, the planner's
/// PAR fraction and photon conversion, no inter-reflection and the seasonal PAR allowance
pub fn bed_light(bed_id: &str, tiles: &Tiles, shares: Shares) -> BedLight {
    let open_share = shares.open();
    let blend = |front: f64, back: f64, open: f64| {
        shares.front * front + shares.back * back + open_share * open
    };
    let monthly_mean: [f64; 12] = std::array::from_fn(|month| {
        blend(
            tiles.front.monthly_dli_mol_m2_day[month],
            tiles.back.monthly_dli_mol_m2_day[month],
            tiles.open.monthly_dli_mol_m2_day[month],
        )
    });
    let monthly_open = tiles.open.monthly_open_dli_mol_m2_day;
    BedLight {
        bed_id: bed_id.to_owned(),
        // the coarse driver reads the ground alone, so a crop's height changes nothing here
        raised_height_m: 0.0,
        cell_count: 1,
        monthly_mean_dli_mol_m2_day: monthly_mean,
        monthly_baked_mean_dli_mol_m2_day: monthly_mean,
        monthly_min_dli_mol_m2_day: monthly_mean,
        monthly_open_sky_dli_mol_m2_day: monthly_open,
        monthly_rsr: std::array::from_fn(|month| {
            relative_shade_ratio(monthly_mean[month], monthly_open[month])
        }),
        annual_mean_dli_mol_m2_day: blend(
            tiles.front.annual_dli_mol_m2_day,
            tiles.back.annual_dli_mol_m2_day,
            tiles.open.annual_dli_mol_m2_day,
        ),
        sky_view_factor: blend(
            tiles.front.sky_view_factor,
            tiles.back.sky_view_factor,
            tiles.open.sky_view_factor,
        ),
        homogeneity: LightHomogeneity {
            coefficient_of_variation: 0.0,
            min_over_mean: 1.0,
        },
        at_heights: Vec::new(),
        quality: RasterQuality {
            subdivision: SkySubdivision::TregenzaMf1,
            sun_direction_count: tiles.hours,
            substeps_per_hour: 1,
            par_fraction: PAR_FRACTION_DEFAULT,
            photon_conversion_umol_per_j: PHOTON_CONVERSION_UMOL_PER_J,
            interreflection_applied: false,
            seasonal_par_half_width_fraction: SEASONAL_PAR_HALF_WIDTH,
        },
    }
}

/// A bed's light on one day of the season, 1 to 365, in mol/m2/day: G5's open light for that UTC
/// day times one minus the bed's shade fraction for its month. Days are UTC days, so at Amherst a
/// little dusk light lands in the next day
pub fn daily_light(open_dli: &[f64], months: &[usize], light: &BedLight, day: u32) -> f64 {
    let index = day.saturating_sub(1) as usize;
    match (open_dli.get(index..=index), months.get(index..=index)) {
        (Some(open), Some(month)) => daily_dli_under(open, month, &light.monthly_rsr)
            .first()
            .copied()
            .unwrap_or(0.0),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;

    /// Three made-up tiles whose figures tell the blend apart
    fn tiles() -> Tiles {
        let tile = |dli: f64, svf: f64| TileLight {
            annual_dli_mol_m2_day: dli,
            open_sky_dli_mol_m2_day: 30.0,
            beam_dli_mol_m2_day: dli / 2.0,
            diffuse_dli_mol_m2_day: dli / 2.0,
            sky_view_factor: svf,
            shade_fraction: 1.0 - dli / 30.0,
            monthly_dli_mol_m2_day: [dli; 12],
            monthly_open_dli_mol_m2_day: [30.0; 12],
            monthly_shade_fraction: [1.0 - dli / 30.0; 12],
        };
        Tiles {
            open: tile(30.0, 1.0),
            front: tile(24.0, 0.7),
            back: tile(18.0, 0.8),
            hours: 8760,
        }
    }

    #[test]
    fn a_bed_wholly_in_a_strip_reads_the_strips_tile() {
        let light = bed_light(
            "bed-1",
            &tiles(),
            Shares {
                front: 0.0,
                back: 1.0,
            },
        );
        assert_eq!(light.monthly_mean_dli_mol_m2_day, [18.0; 12]);
        assert_eq!(light.monthly_open_sky_dli_mol_m2_day, [30.0; 12]);
        assert!((light.monthly_rsr[0] - 0.4).abs() < 1e-12);
        assert_eq!(light.annual_mean_dli_mol_m2_day, 18.0);
        assert_eq!(light.sky_view_factor, 0.8);
        assert_eq!(
            light.monthly_min_dli_mol_m2_day,
            light.monthly_mean_dli_mol_m2_day
        );
        assert_eq!(light.homogeneity.min_over_mean, 1.0);
    }

    #[test]
    fn a_bed_wholly_outside_the_strips_reads_open_sky() {
        let light = bed_light(
            "bed-1",
            &tiles(),
            Shares {
                front: 0.0,
                back: 0.0,
            },
        );
        assert_eq!(light.monthly_mean_dli_mol_m2_day, [30.0; 12]);
        assert_eq!(light.monthly_rsr, [0.0; 12]);
        assert_eq!(light.sky_view_factor, 1.0);
    }

    #[test]
    fn a_bed_half_in_a_strip_reads_the_mean_of_the_two() {
        let light = bed_light(
            "bed-1",
            &tiles(),
            Shares {
                front: 0.5,
                back: 0.0,
            },
        );
        assert_eq!(light.monthly_mean_dli_mol_m2_day, [27.0; 12]);
        assert!((light.monthly_rsr[6] - 0.1).abs() < 1e-12);
        assert_eq!(light.annual_mean_dli_mol_m2_day, 27.0);
        assert!((light.sky_view_factor - 0.85).abs() < 1e-12);
    }

    #[test]
    fn a_days_light_is_the_open_day_less_its_months_shade() {
        let light = bed_light(
            "bed-1",
            &tiles(),
            Shares {
                front: 0.0,
                back: 1.0,
            },
        );
        let open = [20.0, 40.0];
        let months = [0, 0];
        assert!((daily_light(&open, &months, &light, 1) - 12.0).abs() < 1e-12);
        assert!((daily_light(&open, &months, &light, 2) - 24.0).abs() < 1e-12);
        // a day past the series reads dark rather than panicking
        assert_eq!(daily_light(&open, &months, &light, 3), 0.0);
    }

    fn row(surface_azimuth_deg: f64, row_azimuth_deg: f64) -> PanelRow {
        let mut example = Library::shipped().expect("tables").example_array;
        example.tracker = TrackerConfig::Fixed {
            tilt_deg: 25.0,
            surface_azimuth_deg,
        };
        example.geometry.row_azimuth_deg = row_azimuth_deg;
        PanelRow::from_example(&example, 6, 2.0, 4.0).expect("a fixed array")
    }

    /// The year's tiles come from a driver that reads each hour's sun at the moment the hour stands
    /// for (Decision Record 2.5a). Amherst's Open-Meteo hours stand half an hour before their
    /// stamps, so the tiles equal the ones a driver built on the instants gives, and a driver built
    /// on the stamps gives other light
    #[test]
    fn a_years_tiles_read_the_sun_at_the_moment_its_hours_stand_for() {
        let place = crate::garden::amherst_place().expect("Amherst loads");
        let year = agv_agro::simulation::typical_year(&place.site, &place.typical);
        let weather = &year.weather;
        assert_eq!(weather.irradiance_offset_ms, -1_800_000.0);
        let tile = row(180.0, 90.0).tile;
        let observer = observer_for(&year.site);
        let driver = |offset_ms: f64| {
            CoarseLight::new(
                &weather.utc_millis,
                offset_ms,
                &weather.ghi_w_m2,
                &weather.dhi_w_m2,
                &observer,
            )
        };

        let read = Tiles::of(&year, &tile);
        let on_instants = driver(weather.irradiance_offset_ms).for_tile(Some(&tile), FRONT_STRIP);
        let on_stamps = driver(0.0).for_tile(Some(&tile), FRONT_STRIP);
        assert_eq!(read.front, on_instants);
        assert!(
            (read.front.beam_dli_mol_m2_day - on_stamps.beam_dli_mol_m2_day).abs() > 0.01,
            "{} against {}",
            read.front.beam_dli_mol_m2_day,
            on_stamps.beam_dli_mol_m2_day
        );
    }

    #[test]
    fn the_modules_face_the_front_strip() {
        // a row running east to west and facing south: the front strip is south of it
        let south = row(180.0, 90.0);
        let (front, back) = south.strips();
        assert!(front.y + front.length <= south.footprint.y + 1e-12);
        assert!(back.y >= south.footprint.y + south.footprint.length - 1e-12);
        assert_eq!(front.length, south.tile.pitch_m);
        assert_eq!(front.width, south.footprint.width);
        // a row running north to south and facing west: the front strip is west of it
        let west = row(270.0, 0.0);
        let (front, back) = west.strips();
        assert!(front.x + front.width <= west.footprint.x + 1e-12);
        assert!(back.x >= west.footprint.x + west.footprint.width - 1e-12);
    }

    #[test]
    fn the_rows_footprint_is_its_projected_collector_and_its_module_columns() {
        let south = row(180.0, 90.0);
        let module = south.array.module.width_m;
        assert!((south.footprint.width - 6.0 * module).abs() < 1e-12);
        let projected = south.tile.collector_width_m * 25f64.to_radians().cos();
        assert!((south.footprint.length - projected).abs() < 1e-12);
        assert_eq!(south.array.geometry.row_count, 1);
        assert_eq!(south.array.geometry.modules_per_row, 6);
        // two modules up the slope in six columns, at 430 W each
        assert!((south.array.derived.nameplate_dc_kw - 5.16).abs() < 1e-9);
    }
}
