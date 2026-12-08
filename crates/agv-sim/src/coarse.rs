//! The coarse light: what reaches a tile of ground under an array, from closed forms.
//!
//! A port of the coarse tile driver in `src/sim/testkit.ts`. It answers "how much light reaches a
//! tile under an array of this configuration" from the infinite-row closed forms in `shading.rs`
//! and `viewfactor.rs` and a finite-run sky view factor, where the planner's bake projects every
//! panel onto a raster. `src/sim/gap.test.ts` holds the TypeScript to that bake within a measured
//! 1.1 percent on its fixture, and `tests/coarse_spec.rs` holds this module to the TypeScript's
//! own numbers.
//!
//! In the planner the driver stays a unit-test oracle. Decision Record section 2.1 keeps the 2-D
//! infinite-row form off the ground light map there, because at garden scale edge rows dominate.
//! The game reads it for a bed's light every day, and the three functions at the end are the daily
//! readings it adds: a measured day's open light, the month of each day, and that light under the
//! array

use std::collections::BTreeMap;
use std::f64::consts::PI;

use crate::math::{cos_deg, sin_deg};
use crate::shading::shaded_ground_fraction_infinite_rows;
use crate::solar::{irradiance_instants, profile_angle, spa_position, Observer};
use crate::time::utc_year_month;
use crate::units::{mol_per_m2_from_wh_per_m2, relative_shade_ratio, PAR_FRACTION_DEFAULT};
use crate::viewfactor::vf_ground_sky_2d_oracle;

const MILLIS_PER_DAY: f64 = 86_400_000.0;

/// The points across a tile its sky view factor is averaged over, in a run of either kind
const SKY_SAMPLES: usize = 24;

/// Everything about a tile that changes its light. Two tiles agreeing on this share an answer
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileArray {
    pub collector_width_m: f64,
    pub pitch_m: f64,
    pub tilt_deg: f64,
    pub clearance_height_m: f64,
    /// The direction the rows run. The plot geometry reads it, and the shading here ignores it
    pub row_azimuth_deg: f64,
    /// The direction the modules face, which for a fixed array is ninety degrees off the row.
    ///
    /// The profile angle that decides row-to-row shading is measured in the plane perpendicular to
    /// the rows, which is the plane the modules face along. Passing the row azimuth here makes a
    /// driver that thinks the planner's test array blocks 43% of the annual light where the bake
    /// says 16%
    pub surface_azimuth_deg: f64,
    pub transmittance: f64,
}

/// Where a tile sits in a run of arrays, which lets one tile's panels shade its neighbors' ground.
///
/// A run is the stretch of adjacent tiles carrying the same array, counted across the rows. That's
/// the only direction in which one tile's panels shade another's ground: neighbors along the rows
/// are in line with them and block nothing extra
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunPosition {
    /// How many tiles the run is, counting this one. 1 is a lone array with open ground both sides
    pub length: usize,
    /// Which tile of the run this is, from 0 to `length - 1`
    pub index: usize,
}

/// Rows that never end, a tile's place in a finite run, or a tile beside a row that stands alone.
///
/// `Infinite` is the TypeScript's `null`, and the default for a reason. `gap.test.ts` validates the
/// driver against the full bake as one tile under rows running forever both ways, so the infinite
/// model is the validated one, and a finite run is something a caller asks for
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Run {
    #[default]
    Infinite,
    At(RunPosition),
    /// A tile within one pitch of a row that stands alone, behind its modules or in front of them.
    ///
    /// Neither finite run reads a lone row well. A run of one never loses its beam, since a tile
    /// loses beam only to the row upsun of it inside its run. Two tiles come within about two
    /// points on the beam, each side shaded while the sun is across the row from it, but their sky
    /// view factor counts a second row the plot doesn't have, and in front of the row that row
    /// stands at the strip's outer edge. So this takes the beam from two tiles, the second tile
    /// behind the modules and the first in front, and the sky view factor from the one row: a run
    /// of one behind it, and the same tile mirrored in front.
    ///
    /// G5b measured it against the planner's CPU bake of one 200 m row of `gap.test.ts`'s array at
    /// 0.5 m cells, on the strip within one pitch of the row: -1.0 points of the open sky behind
    /// the row and -0.2 in front, where two tiles read -3.4 and -13.6 and a run of one +9.2 and
    /// -5.3
    OneRow {
        /// The strip behind the modules, or with `false` the strip they face
        behind: bool,
    },
}

/// A tile's light over the year, in mol/m2/day.
///
/// The TypeScript's `TileLight` field for field, then two fields it lacks, added for the game:
/// `monthly_open_dli_mol_m2_day` and `monthly_shade_fraction`, which turn a measured day's open
/// light into the light under the array
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileLight {
    /// Mean daily light integral over the year, under the array
    pub annual_dli_mol_m2_day: f64,
    /// The same tile with nothing above it
    pub open_sky_dli_mol_m2_day: f64,
    /// The beam half of `annual_dli_mol_m2_day`.
    ///
    /// The halves are kept apart because they're approximated in different ways and only fail
    /// together by coincidence: the beam is cut by a shaded ground fraction and the diffuse by a
    /// sky view factor. `gap.test.ts` compares each against the bake's own beam and diffuse
    /// accumulators, which is the only way to tell which one is wrong
    pub beam_dli_mol_m2_day: f64,
    /// The diffuse half of `annual_dli_mol_m2_day`
    pub diffuse_dli_mol_m2_day: f64,
    /// The mean sky view factor this tile was given, which is the whole of the diffuse model
    pub sky_view_factor: f64,
    /// `1 - under / open`, the quantity the planner calls relative shade ratio
    pub shade_fraction: f64,
    /// Per calendar month, because a crop cares when the light arrives as well as how much
    pub monthly_dli_mol_m2_day: [f64; 12],
    /// Per calendar month with nothing above the tile. Added for the game
    pub monthly_open_dli_mol_m2_day: [f64; 12],
    /// Per calendar month, `1 - under / open`, and 0 where the open month is dark. Added for the
    /// game, and the factor `daily_dli_under` applies to each day of that month
    pub monthly_shade_fraction: [f64; 12],
}

/// How much of the sky a ground point sees with only the rows that exist above it, averaged over
/// `samples` points across the tile.
///
/// This is what makes a tile's place in its run matter. `vf_ground_sky_2d_oracle` answers the same
/// question for rows that never end by summing ten rows either side. This is that calculation with
/// the row count and the tile's place in it made real, so the end of a run sees the open sky the
/// interior doesn't. Each row blocks an angular band in the cross-row plane, and the sky view
/// factor of a horizontal surface is the crossed-strings integral over what's left,
/// `(cos a - cos b) / 2` summed over the unblocked wedges. With nothing overhead that's
/// `(cos 0 - cos pi) / 2 = 1`.
///
/// The bands are unioned before the gaps are summed. At a shallow tilt two rows can block the same
/// wedge, and summing the gaps without merging would count sky that's blocked twice as visible.
/// No samples answers 1, as the TypeScript does
pub fn sky_view_factor_for_run(array: &TileArray, run: RunPosition, samples: usize) -> f64 {
    sky_view_factor_across(array, run.length, run.index as f64, samples)
}

/// The integral `sky_view_factor_for_run` describes, for `rows` rows standing 0 to `rows - 1`
/// pitches along and a tile from `first` to `first + 1` pitches. Positive is behind the modules,
/// where the high edge is, so the tile in front of a lone row runs from -1 to 0
fn sky_view_factor_across(array: &TileArray, rows: usize, first: f64, samples: usize) -> f64 {
    let height = array.clearance_height_m + 0.5 * array.collector_width_m * sin_deg(array.tilt_deg);
    let half_width = array.collector_width_m / 2.0;
    let dy = half_width * sin_deg(array.tilt_deg);
    let dx = half_width * cos_deg(array.tilt_deg);

    let mut total = 0.0;
    let mut blocked: Vec<(f64, f64)> = Vec::with_capacity(rows);
    for sample in 0..samples {
        // where the ground point sits across its own tile, and so where it sits in the whole run
        let here = first + (sample as f64 + 0.5) / samples as f64;
        blocked.clear();
        for row in 0..rows {
            let distance = (row as f64 - here) * array.pitch_m;
            let phi_a = (height + dy).atan2(distance + dx);
            let phi_b = (height - dy).atan2(distance - dx);
            blocked.push((phi_a.min(phi_b), phi_a.max(phi_b)));
        }
        blocked.sort_by(|a, b| a.0.total_cmp(&b.0));

        // union, then integrate the complement over (0, pi)
        let mut visible = 0.0;
        let mut cursor = 0.0f64;
        for &(lo, hi) in &blocked {
            if lo > cursor {
                visible += cursor.cos() - lo.cos();
            }
            cursor = cursor.max(hi);
        }
        if cursor < PI {
            visible += cursor.cos() - PI.cos();
        }
        total += visible / 2.0;
    }
    if samples == 0 {
        1.0
    } else {
        total / samples as f64
    }
}

/// How much of the sky a tile sees under rows that never end, the mean of 24 samples across one
/// pitch
pub fn mean_sky_view_factor(array: &TileArray) -> f64 {
    let samples = vf_ground_sky_2d_oracle(
        array.collector_width_m,
        array.pitch_m,
        array.tilt_deg,
        array.clearance_height_m,
        SKY_SAMPLES,
    );
    let mut total = 0.0;
    for sample in &samples {
        total += f64::from(*sample);
    }
    if samples.is_empty() {
        1.0
    } else {
        total / samples.len() as f64
    }
}

/// One hour of the year as the driver reads it
#[derive(Debug, Clone, Copy)]
struct Hour {
    month: usize,
    day: i64,
    ghi_w_m2: f32,
    dhi_w_m2: f32,
    apparent_elevation_deg: f32,
    azimuth_deg: f32,
}

/// The coarse driver over one hourly year, which answers any number of tiles.
///
/// Built once from the year's weather and the observer, which fix the sun's path. The weather is
/// the decomposed series, the diffuse filled in, as the planner's `decompose` leaves it. Each
/// configuration's answer is memoized on the key the TypeScript builds, which is what makes a
/// whole board of tiles affordable
#[derive(Debug, Clone)]
pub struct CoarseLight {
    hours: Vec<Hour>,
    cache: BTreeMap<ConfigurationKey, TileLight>,
}

impl CoarseLight {
    /// The sun's apparent elevation and azimuth for each hour come from `spa_position` at the moment
    /// that hour's irradiance stands for, `irradiance_instants` of the hour's start and
    /// `irradiance_offset_ms` (Decision Record 2.5a), as the TypeScript's `'nrel-spa'` series
    /// computes them. The month and the day stay keyed on the hour's own start.
    ///
    /// Both angles are stored as `f32`, because the TypeScript's series is a `Float32Array` and the
    /// driver reads the narrowed angle. An hour counts while `utc_millis` and `ghi_w_m2` both have
    /// one, and a missing diffuse reads 0, as the TypeScript's `at` reads it
    pub fn new(
        utc_millis: &[f64],
        irradiance_offset_ms: f64,
        ghi_w_m2: &[f32],
        dhi_w_m2: &[f32],
        observer: &Observer,
    ) -> Self {
        let instants = irradiance_instants(utc_millis, irradiance_offset_ms);
        let hours = utc_millis
            .iter()
            .zip(&instants)
            .zip(ghi_w_m2)
            .enumerate()
            .map(|(hour, ((&millis, &instant), &ghi))| {
                let sun = spa_position(instant, observer);
                Hour {
                    month: month_of(millis),
                    day: day_of(millis),
                    ghi_w_m2: ghi,
                    dhi_w_m2: dhi_w_m2.get(hour).copied().unwrap_or(0.0),
                    apparent_elevation_deg: sun.apparent_elevation_deg as f32,
                    azimuth_deg: sun.azimuth_deg as f32,
                }
            })
            .collect();
        Self {
            hours,
            cache: BTreeMap::new(),
        }
    }

    /// The light on one tile: `None` for open ground, whose run changes nothing, or an array and the
    /// tile's place in its run. Memoized by configuration
    pub fn for_tile(&mut self, array: Option<&TileArray>, run: Run) -> TileLight {
        let key = ConfigurationKey::of(array, run);
        if let Some(hit) = self.cache.get(&key) {
            return *hit;
        }
        let light = self.compute(array, run);
        self.cache.insert(key, light);
        light
    }

    /// How many configurations the memo holds
    pub fn distinct_configurations(&self) -> usize {
        self.cache.len()
    }

    fn compute(&self, array: Option<&TileArray>, run: Run) -> TileLight {
        let days = (self.hours.len() as f64 / 24.0).max(1.0);
        let sky_view_factor = match (array, run) {
            (None, _) => 1.0,
            (Some(array), Run::Infinite) => mean_sky_view_factor(array),
            (Some(array), Run::At(position)) => {
                sky_view_factor_for_run(array, position, SKY_SAMPLES)
            }
            (Some(array), Run::OneRow { behind }) => {
                sky_view_factor_across(array, 1, if behind { 0.0 } else { -1.0 }, SKY_SAMPLES)
            }
        };
        let mut monthly_under = [0.0; 12];
        let mut monthly_open = [0.0; 12];
        let mut monthly_days = [0.0; 12];
        let mut under_wh = 0.0;
        let mut open_wh = 0.0;
        let mut beam_wh = 0.0;
        let mut diffuse_wh = 0.0;
        let mut last_day = -1;

        for hour in &self.hours {
            let ghi = f64::from(hour.ghi_w_m2);
            let dhi = f64::from(hour.dhi_w_m2);
            let elevation_deg = f64::from(hour.apparent_elevation_deg);
            if hour.day != last_day {
                last_day = hour.day;
                monthly_days[hour.month] += 1.0;
            }
            open_wh += ghi;
            monthly_open[hour.month] += ghi;
            if ghi <= 0.0 || elevation_deg <= 0.0 {
                continue;
            }

            let beam = (ghi - dhi).max(0.0);
            let under = match array {
                None => {
                    beam_wh += beam;
                    diffuse_wh += dhi;
                    ghi
                }
                Some(array) => {
                    // the beam is cut by the fraction of ground the rows shade at this profile
                    // angle, and the diffuse by how much sky the tile sees. Two terms, because an
                    // array that blocks half the beam doesn't block half the sky
                    let (psi_rad, side) = profile_angle(
                        degrees_to_radians(elevation_deg),
                        degrees_to_radians(f64::from(hour.azimuth_deg)),
                        degrees_to_radians(array.surface_azimuth_deg),
                    );
                    let shaded = if is_shaded_by_a_row(run, side) {
                        shaded_ground_fraction_infinite_rows(
                            array.collector_width_m,
                            array.pitch_m,
                            array.tilt_deg,
                            psi_rad,
                            side,
                        )
                    } else {
                        0.0
                    };
                    let lit_beam = beam * (1.0 - shaded * (1.0 - array.transmittance));
                    beam_wh += lit_beam;
                    diffuse_wh += dhi * sky_view_factor;
                    lit_beam + dhi * sky_view_factor
                }
            };
            under_wh += under;
            monthly_under[hour.month] += under;
        }

        let open_sky_dli_mol_m2_day = to_dli(open_wh, days);
        let annual_dli_mol_m2_day = to_dli(under_wh, days);
        let monthly_dli_mol_m2_day: [f64; 12] =
            std::array::from_fn(|month| to_dli(monthly_under[month], monthly_days[month]));
        let monthly_open_dli_mol_m2_day: [f64; 12] =
            std::array::from_fn(|month| to_dli(monthly_open[month], monthly_days[month]));
        TileLight {
            annual_dli_mol_m2_day,
            open_sky_dli_mol_m2_day,
            beam_dli_mol_m2_day: to_dli(beam_wh, days),
            diffuse_dli_mol_m2_day: to_dli(diffuse_wh, days),
            sky_view_factor,
            shade_fraction: relative_shade_ratio(annual_dli_mol_m2_day, open_sky_dli_mol_m2_day),
            monthly_dli_mol_m2_day,
            monthly_open_dli_mol_m2_day,
            monthly_shade_fraction: std::array::from_fn(|month| {
                relative_shade_ratio(
                    monthly_dli_mol_m2_day[month],
                    monthly_open_dli_mol_m2_day[month],
                )
            }),
        }
    }
}

/// Whether a row casts onto this tile, which a finite run doesn't always have.
///
/// The beam a tile loses is the shadow of the row upsun of it. In the infinite-row model each strip
/// of ground between two rows is shaded by exactly one row, the one the sun is behind, which is
/// what `shaded_ground_fraction_infinite_rows` returns. A tile at the upsun end of a finite run has
/// no row casting onto it, so it keeps its beam. `side` records which side of the rows the sun is
/// on, so `index - side` is the row that would cast. Which end that lights flips through the day
/// as the sun crosses the row line, so over a season both ends of a run gain, and a lone array
/// keeps its beam all day. A tile beside one row takes the rule of two tiles, so it's shaded while
/// the sun is across the row from it
fn is_shaded_by_a_row(run: Run, side: f64) -> bool {
    match run {
        Run::Infinite => true,
        Run::At(position) => {
            let caster = position.index as f64 - side;
            caster >= 0.0 && caster < position.length as f64
        }
        Run::OneRow { behind } => is_shaded_by_a_row(
            Run::At(RunPosition {
                length: 2,
                index: usize::from(behind),
            }),
            side,
        ),
    }
}

/// Wh/m2 to mol/m2, then to a mean over `over_days`. The conversion `units.rs` uses, and 0 over
/// no days
fn to_dli(wh_per_m2: f64, over_days: f64) -> f64 {
    if over_days <= 0.0 {
        0.0
    } else {
        mol_per_m2_from_wh_per_m2(wh_per_m2, PAR_FRACTION_DEFAULT) / over_days
    }
}

/// The TypeScript's `degreesToRadians`, which multiplies by pi before it divides by 180 and so can
/// differ from `degrees * DEG_TO_RAD` in the last bit
fn degrees_to_radians(degrees: f64) -> f64 {
    (degrees * PI) / 180.0
}

/// The UTC day an instant falls in, keyed as the TypeScript keys it
fn day_of(utc_millis: f64) -> i64 {
    (utc_millis / MILLIS_PER_DAY).floor() as i64
}

/// The zero-based UTC month, JavaScript's `getUTCMonth`
fn month_of(utc_millis: f64) -> usize {
    utc_year_month(utc_millis).1 as usize
}

/// The TypeScript's memo key: open ground alone, or the six fields that change a tile's light and
/// the tile's run.
///
/// The TypeScript joins the numbers as text. Bits stand in for the text here, with -0 read as 0 and
/// every NaN as one NaN, which are the two places printing a number merges values whose bits
/// differ. The row azimuth isn't part of it, because the shading reads only the surface azimuth
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ConfigurationKey {
    Open,
    Tile([u64; 6], Run),
}

impl ConfigurationKey {
    fn of(array: Option<&TileArray>, run: Run) -> Self {
        match array {
            None => Self::Open,
            Some(array) => Self::Tile(
                [
                    array.collector_width_m,
                    array.pitch_m,
                    array.tilt_deg,
                    array.clearance_height_m,
                    array.surface_azimuth_deg,
                    array.transmittance,
                ]
                .map(printed_bits),
                run,
            ),
        }
    }
}

fn printed_bits(value: f64) -> u64 {
    if value == 0.0 {
        0
    } else if value.is_nan() {
        f64::NAN.to_bits()
    } else {
        value.to_bits()
    }
}

/// The open sky's light on each UTC day of an hourly series, in mol/m2/day.
///
/// A day is a run of hours sharing `floor(utc_millis / 86_400_000)`, which is how the driver counts
/// the days of its months, so the days of a month here add up to the driver's open light for that
/// month times its day count. A series that starts at a local midnight off Greenwich opens and
/// closes on part days. Every hour counts, as it does in the driver's open-sky total, and each day
/// is the TypeScript's `toDli` over one day
pub fn daily_open_dli(utc_millis: &[f64], ghi_w_m2: &[f32]) -> Vec<f64> {
    let mut days = Vec::new();
    let mut day_wh = 0.0;
    let mut current = None;
    for (&millis, &ghi) in utc_millis.iter().zip(ghi_w_m2) {
        let day = day_of(millis);
        if current.is_some_and(|open| open != day) {
            days.push(to_dli(day_wh, 1.0));
            day_wh = 0.0;
        }
        current = Some(day);
        day_wh += f64::from(ghi);
    }
    if current.is_some() {
        days.push(to_dli(day_wh, 1.0));
    }
    days
}

/// The zero-based UTC month of each day `daily_open_dli` returns for the same series, in order,
/// which is what `daily_dli_under` reads a day's shade fraction by. Added beside the two daily
/// readings so a caller never rebuilds the day boundaries
pub fn daily_months(utc_millis: &[f64]) -> Vec<usize> {
    let mut months = Vec::new();
    let mut current = None;
    for &millis in utc_millis {
        let day = day_of(millis);
        if current != Some(day) {
            months.push(month_of(millis));
            current = Some(day);
        }
    }
    months
}

/// Each day's light under the array, in mol/m2/day: the open day times one minus its month's
/// shade fraction.
///
/// The game's daily light, and deliberately that simple. The measured day carries the weather and
/// the driver's month carries the array, so the days of a month add back up to the driver's light
/// under the array for that month. Days and months pair up to the shorter of the two lists, and a
/// month past 11 reads December, as `monthValue` in `src/sim/units.ts` clamps it
pub fn daily_dli_under(
    daily_open: &[f64],
    months_of_days: &[usize],
    monthly_shade_fraction: &[f64; 12],
) -> Vec<f64> {
    daily_open
        .iter()
        .zip(months_of_days)
        .map(|(open, &month)| open * (1.0 - monthly_shade_fraction[month.min(11)]))
        .collect()
}
