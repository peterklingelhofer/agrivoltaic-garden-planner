//! Infinite sheds: both faces of a row in rows that never end.
//!
//! Ported from `pvlib/bifacial/utils.py` and `pvlib/bifacial/infinite_sheds.py` (pvlib 0.16.1,
//! BSD-3), which cite Mikofski et al. 2019 (2019 IEEE 46th Photovoltaic Specialists Conference,
//! 1282-1287) for the row model and Anderson, Jensen and Hansen 2026 (IEEE Journal of
//! Photovoltaics, doi:10.1109/JPHOTOV.2026.3677506) for the integrated view factors. pvlib
//! broadcasts over arrays and every function here takes scalars, since the chain asks about one
//! hour at a time.
//!
//! `face_light` is the model: what one face of a row receives, from a sky split into the parts
//! that reach a face by different roads. The chain calls it for the front and again for the back,
//! which stands at `180 - tilt` and faces the other way
//!
//! On a single axis that slopes along its rows, the rows shade and hide each other in the plane
//! across the axis, where they stand level with each other. `sloped_face_light` reads the shade
//! there and `FaceViews::sloped` what the rows hide, the horizon band included, with a lone plane's
//! open views kept at its tilt in space.
//!
//! The modules' glass (`glass.rs`) sends some of what reaches a face back, so each face also has
//! the light that goes through it, and the glass of the row ahead mirrors sky, ground and the sun's
//! image into a face between rows. The rows' glass also mirrors sunlight and skylight down onto the
//! ground between them, which every face beside them sees

use std::f64::consts::FRAC_PI_2;
use std::sync::OnceLock;

use crate::math::{clamp, cos_deg, sin_deg, tan_deg, DEG_TO_RAD, RAD_TO_DEG};
use crate::pv::glass::{
    horizon_modifier, incidence_modifier, reflectance, wedge, ModuleCover, K, R, RK,
};
use crate::pv::grid::gauss_legendre;
use crate::transposition::PerezSkyState;
use crate::viewfactor::interreflection_gain;

type Point = (f64, f64);

/// Rows either side of a ground point that `unshaded_ground_fraction` sums over, pvlib's default
const UNSHADED_GROUND_MAX_ROWS: i64 = 10;

/// Past this projected solar zenith no ground is unshaded, pvlib's default
const UNSHADED_GROUND_MAX_ZENITH_DEG: f64 = 85.0;

/// Rows either side of a row that `vf_row_ground_2d_integ` sums over, pvlib's default
const ROW_GROUND_MAX_ROWS: i64 = 20;

/// The most rows either side of a ground point that the ground's view of the sky sums over.
///
/// pvlib sums out to the row whose top stands 5 degrees up from the ground point, `ceil(height /
/// (pitch tan 5))`, which an ordinary layout reaches in a few dozen rows at most. Only a pitch under
/// about a ninth of the row's height asks for more than 100 rows, and rows 7 mm apart ask for about
/// 4,200 either side at every pose of the year. Cut there, the sum differs from the full one by
/// under 0.04 of the sky over every layout measured, and by under 0.002 at the default width and
/// height
const GROUND_SKY_MAX_ROWS: i64 = 100;

/// Below this a shaded fraction is rounding error in the geometry
pub(crate) const SHADE_NOISE_FLOOR: f64 = 1e-9;

/// A stretch of a row's slant length, or of the ground between two rows, as fractions of that
/// length. On a row, 0 is the lower edge and 1 the upper. On the ground, 0 is the point under a
/// row's center and 1 the point under the next row's
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub const WHOLE: Self = Self {
        start: 0.0,
        end: 1.0,
    };

    fn is_whole(self) -> bool {
        self == Self::WHOLE
    }
}

/// How rows that never end are laid out
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowSpacing {
    /// Collector width over pitch
    pub gcr: f64,
    /// How high a row's center stands above the ground
    pub height_m: f64,
    /// The distance between two rows' centers
    pub pitch_m: f64,
}

fn sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn dist(from: Point, to: Point) -> f64 {
    ((from.0 - to.0).powi(2) + (from.1 - to.1).powi(2)).sqrt()
}

/// The polar angle of the ray from `from` to `to`
fn angle(from: Point, to: Point) -> f64 {
    (to.1 - from.1).atan2(to.0 - from.0)
}

/// Hottel's string from `from` to `to`, bent round whichever obstruction stands in its way.
///
/// pvlib's `_obstructed_string_lengths` runs this for the four strings between the two ends of
/// one surface and the two ends of the other, so each is one call here
fn obstructed_string(from: Point, to: Point, ob_left: Point, ob_right: Point) -> f64 {
    let to_angle = angle(from, to);
    let mut length = if to_angle - angle(from, ob_left) > 1e-8 {
        dist(from, ob_left) + dist(ob_left, to)
    } else {
        dist(from, to)
    };
    if angle(from, ob_right) - to_angle > 1e-8 {
        length = dist(from, ob_right) + dist(ob_right, to);
    }
    length
}

/// Hottel's crossed strings over two surfaces, `(ac + bd) - (bc + ad)`, with the obstructions
/// pvlib's `_obstructed_string_lengths` bends the strings round
fn crossed_strings(a: Point, b: Point, c: Point, d: Point, ob_left: Point, ob_right: Point) -> f64 {
    let ac = obstructed_string(a, c, ob_left, ob_right);
    let ad = obstructed_string(a, d, ob_left, ob_right);
    let bc = obstructed_string(b, c, ob_left, ob_right);
    let bd = obstructed_string(b, d, ob_left, ob_right);
    (ac + bd) - (bc + ad)
}

/// pvlib's `_solar_projection_tangent`: the tangent of the angle between the zenith and the sun
/// projected into the plane that stands across a surface facing `surface_azimuth_deg`
pub fn solar_projection_tangent(
    zenith_deg: f64,
    solar_azimuth_deg: f64,
    surface_azimuth_deg: f64,
) -> f64 {
    cos_deg(solar_azimuth_deg - surface_azimuth_deg) * tan_deg(zenith_deg)
}

/// The cosine of the angle of incidence, clipped to its range as pvlib's `aoi_projection` clips it
pub(crate) fn incidence_cosine(
    tilt_deg: f64,
    surface_azimuth_deg: f64,
    zenith_deg: f64,
    solar_azimuth_deg: f64,
) -> f64 {
    clamp(
        cos_deg(tilt_deg) * cos_deg(zenith_deg)
            + sin_deg(tilt_deg)
                * sin_deg(zenith_deg)
                * cos_deg(solar_azimuth_deg - surface_azimuth_deg),
        -1.0,
        1.0,
    )
}

/// pvlib's `infinite_sheds._shaded_fraction`: how much of a row's slant height, from the bottom,
/// the row ahead shades from the beam.
///
/// The shadow behind a row is `x` pitches long. It reaches the next row only where `x` passes 1,
/// and then covers `1 - 1/x` of it. A sun behind the face shades all of it, though only where the
/// shadow reaches at all, as pvlib orders the two tests
pub fn shaded_fraction(
    zenith_deg: f64,
    solar_azimuth_deg: f64,
    tilt_deg: f64,
    surface_azimuth_deg: f64,
    gcr: f64,
) -> f64 {
    let tan_phi = solar_projection_tangent(zenith_deg, solar_azimuth_deg, surface_azimuth_deg);
    let x = gcr * (sin_deg(tilt_deg) * tan_phi + cos_deg(tilt_deg));
    let fraction = 1.0 - 1.0 / x;
    let incidence_deg =
        incidence_cosine(tilt_deg, surface_azimuth_deg, zenith_deg, solar_azimuth_deg).acos()
            * RAD_TO_DEG;
    let fraction = if incidence_deg < 90.0 { fraction } else { 1.0 };
    if x > 1.0 {
        fraction
    } else {
        0.0
    }
}

/// pvlib's `_unshaded_ground_fraction`: the share of the ground between two rows that the beam
/// reaches, with `phi_deg` the angle between the sun projected across the rows and the row
/// plane's normal.
///
/// `rows.height_m` and `rows.pitch_m` matter only for a stretch of the ground. For the whole
/// ground pvlib sets them to 1 and `1 / gcr`, which gives the same answer, and so does this
pub fn unshaded_ground_fraction(
    tilt_deg: f64,
    phi_deg: f64,
    rows: RowSpacing,
    ground: Span,
) -> f64 {
    let (height, pitch) = if ground.is_whole() {
        (1.0, 1.0 / rows.gcr)
    } else {
        (rows.height_m, rows.pitch_m)
    };
    let collector_width = pitch * rows.gcr;
    let l_cos = collector_width * cos_deg(tilt_deg);
    let l_sin = collector_width * sin_deg(tilt_deg);
    let tan_phi = tan_deg(phi_deg);
    let a = ground.start * pitch;
    let b = ground.end * pitch;

    let mut shaded = 0.0;
    for k in -UNSHADED_GROUND_MAX_ROWS..UNSHADED_GROUND_MAX_ROWS + 2 {
        let k = k as f64;
        // where the shadows of the row's two edges fall, c the right edge's and d the left's
        let cp = (k * pitch + 0.5 * l_cos) + (height + 0.5 * l_sin) * tan_phi;
        let dp = (k * pitch - 0.5 * l_cos) + (height - 0.5 * l_sin) * tan_phi;
        let (cp, dp) = if dp > cp { (dp, cp) } else { (cp, dp) };
        // pvlib assigns these in turn and a later one overrides, so the order is its order
        let mut share = 1.0;
        if dp <= a && a <= cp && cp < b {
            share = (cp - a) / (b - a);
        }
        if dp < a && cp < a {
            share = 0.0;
        }
        if a < dp && dp <= b && cp >= b {
            share = (b - dp) / (b - a);
        }
        if a < dp && dp < b && a < cp && cp < b {
            share = (cp - dp) / (b - a);
        }
        if dp > b && cp > b {
            share = 0.0;
        }
        shaded += share;
    }
    // shadows never overlap in this model, except where the ground is wholly shaded anyway
    if phi_deg.abs() > UNSHADED_GROUND_MAX_ZENITH_DEG {
        0.0
    } else {
        1.0 - clamp(shaded, 0.0, 1.0)
    }
}

/// pvlib's `vf_ground_sky_2d_integ`: the sky's share of the view from the ground between two
/// rows, averaged over `ground`, with the rows blocking the sky out to `max_rows` either side.
///
/// `tilt_deg` is the row's tilt from 0 to 180. pvlib names it a tracker rotation here and reads
/// its sign, so a flat row (0) takes a different branch from any other
pub fn vf_ground_sky_2d_integ(tilt_deg: f64, rows: RowSpacing, max_rows: i64, ground: Span) -> f64 {
    let pitch = rows.pitch_m;
    let height = rows.height_m;
    let collector_width = pitch * rows.gcr;
    let l_cos = collector_width * cos_deg(tilt_deg);
    let l_sin = collector_width * sin_deg(tilt_deg);
    let direction = sign(tilt_deg);
    let a = (ground.start * pitch, 0.0);
    let b = (ground.end * pitch, 0.0);

    let mut total = 0.0;
    for k in -max_rows..=max_rows {
        let k = k as f64;
        // the primary crossed strings run between the ground stretch and the row edges above it
        let c = (
            (k + 1.0) * pitch + direction * 0.5 * l_cos,
            height + direction * 0.5 * l_sin,
        );
        let d = (c.0 - pitch, c.1);

        // the edges that obstruct the view, which is the left or the right one of each row
        let left = (k * pitch - 0.5 * l_cos, height - 0.5 * l_sin);
        let right = (k * pitch + 0.5 * l_cos, height + 0.5 * l_sin);
        let ob_left = if angle(a, left) > angle(a, right) {
            right
        } else {
            left
        };
        let left = (left.0 + pitch, left.1);
        let right = (right.0 + pitch, right.1);
        let ob_right = if angle(b, left) > angle(b, right) {
            left
        } else {
            right
        };

        let slats = 0.5
            * (1.0 / ((ground.end - ground.start) * pitch))
            * crossed_strings(a, b, c, d, ob_left, ob_right);
        total += slats.max(0.0);
    }
    total
}

/// pvlib's `_vf_poly`, the term common to the row's views
fn vf_poly(tilt_deg: f64, gcr: f64, x: f64, delta: f64) -> f64 {
    let a = 1.0 / gcr;
    let c = cos_deg(tilt_deg);
    (a * a + 2.0 * delta * a * c * x + x * x).sqrt()
}

/// pvlib's `vf_row_sky_2d`: the share of the sky dome a point `x` up a row can see, past the top
/// of the row ahead
pub fn vf_row_sky_2d(tilt_deg: f64, gcr: f64, x: f64) -> f64 {
    let p = vf_poly(tilt_deg, gcr, 1.0 - x, -1.0);
    0.5 * (1.0 + (1.0 / gcr * cos_deg(tilt_deg) - (1.0 - x)) / p)
}

/// pvlib's `vf_row_sky_2d_integ`: `vf_row_sky_2d` averaged over a stretch of the row
pub fn vf_row_sky_2d_integ(tilt_deg: f64, gcr: f64, row: Span) -> f64 {
    let (x0, x1) = if tilt_deg < 0.0 {
        (1.0 - row.end, 1.0 - row.start)
    } else {
        (row.start, row.end)
    };
    let u = (x1 - x0).abs();
    if u < 1e-6 {
        vf_row_sky_2d(tilt_deg, gcr, x0)
    } else {
        let p0 = vf_poly(tilt_deg, gcr, 1.0 - x0, -1.0);
        let p1 = vf_poly(tilt_deg, gcr, 1.0 - x1, -1.0);
        0.5 * (1.0 + 1.0 / u * (p1 - p0))
    }
}

/// pvlib's `vf_row_ground_2d_integ`: the share of the view from a stretch of the row that's
/// ground in `ground`, the row ahead hiding the rest.
///
/// `rows.height_m` and `rows.pitch_m` matter only when either stretch is partial. For the whole
/// row and the whole ground pvlib sets them to 1 and `1 / gcr`, which gives the same answer, and
/// so does this
pub fn vf_row_ground_2d_integ(tilt_deg: f64, rows: RowSpacing, row: Span, ground: Span) -> f64 {
    let (height, pitch) = if row.is_whole() && ground.is_whole() {
        (1.0, 1.0 / rows.gcr)
    } else {
        (rows.height_m, rows.pitch_m)
    };
    // pvlib nudges a row lying on its back off 180 to keep the strings from degenerating
    let tilt_deg = if tilt_deg == 180.0 {
        179.9999
    } else if tilt_deg == -180.0 {
        -179.9999
    } else {
        tilt_deg
    };
    let collector_width = pitch * rows.gcr;
    let l_cos = collector_width * cos_deg(tilt_deg);
    let l_sin = collector_width * sin_deg(tilt_deg);

    // the lower edges of the rows either side obstruct the view. 0.5001, just past the half, so the
    // obstruction stands a distance from every point the view factor is read from
    let mut ob_right = (-pitch - 0.5001 * l_cos, height - 0.5001 * l_sin.abs());
    let mut ob_left = (ob_right.0 + pitch, ob_right.1);
    if tilt_deg < 0.0 {
        let passed = ob_right.0;
        ob_right.0 = -ob_left.0;
        ob_left.0 = -passed;
    }

    let a = (
        (row.start - 0.5) * l_cos,
        height + (row.start - 0.5) * l_sin,
    );
    let b = ((row.end - 0.5) * l_cos, height + (row.end - 0.5) * l_sin);
    let mut total = 0.0;
    for k in -ROW_GROUND_MAX_ROWS..ROW_GROUND_MAX_ROWS {
        let k = k as f64;
        let c = ((k + ground.start) * pitch, 0.0);
        let d = ((k + ground.end) * pitch, 0.0);
        let slats = 1.0 / (2.0 * (row.end - row.start) * collector_width)
            * crossed_strings(a, b, c, d, ob_left, ob_right);
        total += slats.max(0.0);
    }
    total
}

/// What the row ahead's shade costs a face in direct light
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum DirectLightModel {
    /// The direct light falls with the shaded share of the face's area
    Linear,
    /// Martinez-Moreno, Munoz and Lorenzo 2010 equation 6, as pvlib's `shading.direct_martinez`
    /// has it: a bypass diode switches off the whole block of cells it protects, so a shadow costs
    /// every block it touches. The face has `block_rows` blocks up its slope and `blocks_across`
    /// side by side
    Martinez { blocks_across: u32, block_rows: u32 },
    /// Martinez's model with the blocks of the array's own modules, each taken as half-cut with
    /// three bypass diodes. `for_modules` lays them out for an array. Unresolved, it counts as a
    /// single module standing in portrait
    #[default]
    HalfCutModules,
}

impl DirectLightModel {
    /// The model with its blocks, for an array that stacks `modules_up_the_slope` modules, each
    /// standing in portrait, its long side up the slope, or lying in landscape. A half-cut module
    /// splits into two halves, and each half carries a string of cells under every one of its
    /// three diodes. In portrait the diodes' strings run up the slope side by side and the halves
    /// stack up it, so a shadow rising from the lower edge takes a whole half at once: 3 blocks
    /// across and 2 up. In landscape the diodes' strings run along the row one above another, so
    /// the shadow takes a diode's pair of strings at a time: 2 blocks across and 3 up. Every other
    /// model comes back as it is
    pub fn for_modules(self, modules_up_the_slope: u32, portrait: bool) -> Self {
        match self {
            Self::HalfCutModules => {
                let (blocks_across, rows_per_module) = if portrait { (3, 2) } else { (2, 3) };
                Self::Martinez {
                    blocks_across,
                    block_rows: rows_per_module * modules_up_the_slope.max(1),
                }
            }
            other => other,
        }
    }

    /// The share of a face's direct light that's counted, with the row ahead shading
    /// `shaded_fraction` of its height
    pub fn direct_factor(self, shaded_fraction: f64) -> f64 {
        let unshaded = 1.0 - shaded_fraction;
        match self {
            Self::Linear => unshaded,
            Self::Martinez {
                blocks_across,
                block_rows,
            } => {
                let rows = f64::from(block_rows);
                let across = f64::from(blocks_across);
                // a backtracking tracker's shadow just reaches the next row, and rounding makes
                // that a shaded fraction near 1e-16, which the ceiling would count as a whole
                // block row in the shade
                let shaded = if shaded_fraction < SHADE_NOISE_FLOOR {
                    0.0
                } else {
                    shaded_fraction
                };
                let shaded_blocks = (shaded * rows).ceil() * across;
                martinez_factor(unshaded, shaded_blocks, rows * across)
            }
            Self::HalfCutModules => self.for_modules(1, true).direct_factor(shaded_fraction),
        }
    }
}

/// Martinez's equation 6: the direct light left on a face whose shade leaves `unshaded` of it in the
/// sun and touches `shaded_blocks` of its `total_blocks` bypass-diode blocks
pub(crate) fn martinez_factor(unshaded: f64, shaded_blocks: f64, total_blocks: f64) -> f64 {
    unshaded * (1.0 - shaded_blocks / (total_blocks + 1.0))
}

/// Which way a face looks
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    /// From horizontal, 0 to 180. A row's back is `180 - tilt`
    pub tilt_deg: f64,
    pub azimuth_deg: f64,
}

/// Where the sun is. The incidence angle is read at the apparent zenith and the row ahead's
/// shadow is cast at the geometric one, which is how the chain reads them. A caller with one
/// zenith gives it twice
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sun {
    pub azimuth_deg: f64,
    /// Refraction-corrected
    pub apparent_zenith_deg: f64,
    pub geometric_zenith_deg: f64,
}

/// The hour's light in the parts that reach a face by different roads
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyLight {
    pub dni_wm2: f64,
    pub ghi_wm2: f64,
    /// The circumsolar light as it would fall on a surface square to the sun. A face counts the
    /// share of it that its incidence angle lets in, as it counts the beam
    pub circumsolar_normal_wm2: f64,
    /// The diffuse light less the circumsolar light on a level plane, which a face sees through
    /// its share of the sky and the ground sees through its own
    pub even_wm2: f64,
    /// Perez's horizon-brightening coefficient times DHI, the light a face collects per unit of
    /// the sine of its tilt in a row with no neighbors
    pub horizon_wm2: f64,
}

impl SkyLight {
    /// One hour's light split by Perez 1990's sky state at the apparent zenith.
    ///
    /// The circumsolar light is Perez's, normal to the sun and under the 85 degree floor that
    /// stops it exploding at the horizon. The even light is the diffuse light less the
    /// circumsolar light a level plane would collect, which is how pvlib's infinite sheds takes
    /// the circumsolar part out of Hay-Davies. Perez's circumsolar fraction passes 1 on a bright
    /// sky under a low sun, and the even light is then negative, as Perez's own isotropic term is
    pub fn from_perez(
        dni_wm2: f64,
        ghi_wm2: f64,
        dhi_wm2: f64,
        apparent_zenith_deg: f64,
        state: &PerezSkyState,
    ) -> Self {
        let cos_zenith = cos_deg(apparent_zenith_deg);
        let circumsolar_normal_wm2 = dhi_wm2 * state.f1 / cos_deg(85.0).max(cos_zenith);
        Self {
            dni_wm2,
            ghi_wm2,
            circumsolar_normal_wm2,
            even_wm2: dhi_wm2 - circumsolar_normal_wm2 * cos_zenith.max(0.0),
            horizon_wm2: dhi_wm2 * state.f2,
        }
    }
}

/// The ground the rows stand on
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub albedo: f64,
    /// The module's reflectance on the side facing the ground, which the inter-reflection gain
    /// reads
    pub rear_reflectance: f64,
}

/// A face's views of its surroundings, which depend on its tilt and the layout and on nothing
/// about the hour. A fixed row's views are the same all year, so the chain computes them once
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceViews {
    /// None is a row with no neighbors
    rows: Option<RowSpacing>,
    /// Whether a row stands in front of the face and shades it
    row_ahead: bool,
    /// The face's view of the sky, past the row ahead
    sky: f64,
    /// The face's view of the ground, past the row ahead's lower edge
    ground: f64,
    /// The ground's view of the sky between the rows
    ground_sky: f64,
    /// The share of Perez's horizon band the face sees past the row ahead
    horizon: f64,
    /// The views through the face's glass, None with no glass on any module
    glass: Option<GlassViews>,
}

/// A face's views through its glass, and of what the glass of the row ahead mirrors into it
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassViews {
    /// The sky and the ground past the neighbors, each direction weighted by what the cells keep
    pub sky: f64,
    pub ground: f64,
    /// The mean modifier of the part of Perez's horizon band that the face sees
    pub horizon: f64,
    pub mirrored: Mirrored,
    /// The even sky that the rows' glass mirrors down onto the ground between them, per unit of
    /// even sky and of ground, the same for both faces of a row
    pub sky_on_ground: f64,
}

/// The sky and the ground that the neighbors' glass mirrors into a face, as views of each: as they
/// arrive at the face, and as they go through its glass
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mirrored {
    pub sky: f64,
    pub ground: f64,
    pub sky_through: f64,
    pub ground_through: f64,
}

/// Gauss-Legendre points up a face that its glass views past the row ahead are averaged over. From
/// 16, every view is within 1e-5 of 64 points over tilts from 0 to 180 and ground cover ratios from
/// 0.05 to 0.95, where 12 are out by up to 1.3e-5
const ROW_FACE_POINTS: usize = 16;

fn row_face_points() -> &'static [(f64, f64)] {
    static POINTS: OnceLock<Vec<(f64, f64)>> = OnceLock::new();
    POINTS.get_or_init(|| gauss_legendre(ROW_FACE_POINTS))
}

/// The views through its glass of a face with no neighbors, tilted `tilt_deg`: the open half of the
/// sky, the horizon band and the open half of the ground, and nothing mirrored
pub(crate) fn open_glass(tilt_deg: f64) -> GlassViews {
    // the horizon stands `tilt - 90` degrees off the normal
    let ground = wedge((tilt_deg - 90.0) * DEG_TO_RAD)[K];
    GlassViews {
        sky: wedge(FRAC_PI_2)[K] - ground,
        ground,
        horizon: horizon_modifier(tilt_deg, 1.0),
        mirrored: Mirrored::default(),
        sky_on_ground: 0.0,
    }
}

/// The views through its glass of a face with a row ahead, tilted `tilt_deg` in space and
/// `across_tilt_deg` in the plane across the rows, the same on a level axis, and seeing `band_share`
/// of the horizon band past the row. The open views are read at `tilt_deg`, and what the row hides
/// and mirrors at `across_tilt_deg`, as `FaceViews::sloped` reads the plain views, each averaged
/// over the face.
///
/// In collector widths, from a point `x` up the face from its middle, the row ahead stands `out`
/// along the normal and spans from `up - 1/2` to `up + 1/2` up the slope. A direction is an angle
/// `phi` off the normal, from straight down the face to straight up it. The sky is above the row
/// ahead's upper edge and the ground below its lower one. The row ahead is a mirror: a ray that
/// meets it comes back past this face's upper edge, showing sky, or under its lower edge, showing
/// ground, and between the two it shows this face, which is dark. The horizon band mirrored in the
/// row ahead is left out
fn glass_behind_row(tilt_deg: f64, across_tilt_deg: f64, gcr: f64, band_share: f64) -> GlassViews {
    let open = open_glass(tilt_deg);
    let pitch = 1.0 / gcr;
    let out = pitch * sin_deg(across_tilt_deg);
    let up = -pitch * cos_deg(across_tilt_deg);
    // the horizon of a face at the tilt across the rows, which splits what the row hides into sky
    // and ground
    let horizon = wedge((across_tilt_deg - 90.0) * DEG_TO_RAD)[K];
    let (mut hidden_sky, mut hidden_ground) = (0.0, 0.0);
    let mut mirrored = Mirrored::default();
    for &(t, weight) in row_face_points() {
        let x = t - 0.5;
        let low = (up - 0.5 - x).atan2(out);
        let high = (up + 0.5 - x).atan2(out);
        let (at_low, at_high) = (wedge(low), wedge(high));
        hidden_sky += weight * (at_high[K] - horizon);
        hidden_ground += weight * (horizon - at_low[K]);
        let over = (0.5 - x).atan2(2.0 * out).max(low);
        if over < high {
            let at_over = wedge(over);
            mirrored.sky += weight * (at_high[R] - at_over[R]);
            mirrored.sky_through += weight * (at_high[RK] - at_over[RK]);
        }
        let under = (-0.5 - x).atan2(2.0 * out).min(high);
        if under > low {
            let at_under = wedge(under);
            mirrored.ground += weight * (at_under[R] - at_low[R]);
            mirrored.ground_through += weight * (at_under[RK] - at_low[RK]);
        }
    }
    GlassViews {
        sky: open.sky - hidden_sky,
        ground: open.ground - hidden_ground,
        horizon: horizon_modifier(tilt_deg, band_share),
        mirrored,
        sky_on_ground: sky_mirrored_to_ground(across_tilt_deg, gcr),
    }
}

/// The even sky that the rows' glass mirrors down onto the ground between them, per unit of even sky
/// and of ground, with the rows tilted `tilt_deg` in the plane across them.
///
/// A direction `phi` off a face's normal, as `glass_behind_row` measures it, comes back at `-phi`.
/// Sky comes in above both the row ahead and the horizon, and lands on the ground where `-phi` is
/// under both the row ahead's lower edge and the horizon. From a point `x` up the face, with `c` and
/// `s` the pitch times the tilt's cosine and sine, the four limits come to one, `phi` above
/// `atan((1/2 + |x + c|) / s)`. The back sends down what the front does: turned half a turn about
/// the row's middle, a path from the sky off the front to the ground is a path from the sky off the
/// back to the ground
fn sky_mirrored_to_ground(tilt_deg: f64, gcr: f64) -> f64 {
    let pitch = 1.0 / gcr;
    let (c, s) = (pitch * cos_deg(tilt_deg), pitch * sin_deg(tilt_deg));
    let whole = wedge(FRAC_PI_2)[R];
    // the integrand has a kink where `x + c` crosses 0, so the face is split there
    let kink = (-c).clamp(-0.5, 0.5);
    let face: f64 = [(-0.5, kink), (kink, 0.5)]
        .into_iter()
        .filter(|&(from, to)| to > from)
        .map(|(from, to)| {
            let points = row_face_points().iter().map(|&(t, weight)| {
                let x = from + t * (to - from);
                weight * (whole - wedge((0.5 + (x + c).abs()).atan2(s))[R]).max(0.0)
            });
            (to - from) * points.sum::<f64>()
        })
        .sum();
    2.0 * gcr * face
}

/// The sunlight that the rows' glass mirrors down onto the ground between them, per unit of light
/// square on to the sun and of ground.
///
/// Only the side of the row that the sun is on sends any, whichever face asks: `cos_aoi` is the
/// asking face's, below zero where the sun is on the other side, and `tilt_deg` and `across` are its
/// tilt in space and its place across the rows. The light leaves the lit part of the sun's side at
/// the mirror angle, and goes down where the mirrored ray's vertical part,
/// `2 cos(aoi) cos(tilt) - cos(zenith)`, is below zero. A ray that misses the row ahead misses
/// every row past it, which all stand level with it, so one that goes down and misses lands on the
/// ground. On a sloped axis most of those rise over the plane the axes lie in and come down past
/// the array, and they count here all the same: 0.002% of a year on an axis sloped 20 degrees toward
/// the equator, at most 0.06% on one sloped away from it
fn sun_mirrored_to_ground(
    cos_aoi: f64,
    tilt_deg: f64,
    across: AcrossAxis,
    apparent_zenith_deg: f64,
    gcr: f64,
) -> f64 {
    let (cos, tilt_deg, across) = if cos_aoi >= 0.0 {
        (cos_aoi, tilt_deg, across)
    } else {
        let other = AcrossAxis {
            tilt_deg: 180.0 - across.tilt_deg,
            sun_deg: -across.sun_deg,
        };
        (-cos_aoi, 180.0 - tilt_deg, other)
    };
    if 2.0 * cos * cos_deg(tilt_deg) >= cos_deg(apparent_zenith_deg) {
        return 0.0;
    }
    // the sun's parts along the side's normal and up its slope, across the rows
    let (sin_tilt, cos_tilt) = (sin_deg(across.tilt_deg), cos_deg(across.tilt_deg));
    let (sin_sun, cos_sun) = (sin_deg(across.sun_deg), cos_deg(across.sun_deg));
    let facing = sin_sun * sin_tilt + cos_sun * cos_tilt;
    let climbing = cos_sun * sin_tilt - sin_sun * cos_tilt;
    if facing < 1e-12 {
        return 0.0;
    }
    // how far up the slope the mirrored ray climbs for each unit it goes out from the face
    let climb = -climbing / facing;
    let pitch = 1.0 / gcr;
    let (out, up) = (pitch * sin_tilt, -pitch * cos_tilt);
    // the lit part, in collector widths up the face from its middle: the shade starts at the lower
    // edge for a sun over the plane the axes lie in, and at the upper edge for a sun under it
    let shade = shaded_fraction_across(across, gcr);
    let (from, to) = if across.sun_deg.abs() > 90.0 {
        (-0.5, 0.5 - shade)
    } else {
        (shade - 0.5, 0.5)
    };
    // the stretch of it whose mirrored ray meets the row ahead
    let met = (to.min(up + 0.5 - climb * out) - from.max(up - 0.5 - climb * out)).max(0.0);
    gcr * cos * reflectance(cos) * (to - from - met)
}

/// The share of a face that the sun's image in the glass of the row ahead lights, in rows that never
/// end. In the plane across the rows the face is tilted `tilt_deg` and the sun stands `sun_deg`
/// from straight up toward the side the face looks to, and `gcr` is the collector width over the
/// pitch.
///
/// The image lights the stretch of the face whose mirrored ray meets the row ahead, less the stretch
/// whose point on the row ahead stands in this row's own shadow. A sun in front of the face, or
/// edge-on to it, has no image there
fn mirrored_sun_share(tilt_deg: f64, sun_deg: f64, gcr: f64) -> f64 {
    let (sin_tilt, cos_tilt) = (sin_deg(tilt_deg), cos_deg(tilt_deg));
    let (sin_sun, cos_sun) = (sin_deg(sun_deg), cos_deg(sun_deg));
    // the sun's parts along the face's normal and up its slope
    let facing = sin_sun * sin_tilt + cos_sun * cos_tilt;
    let climbing = cos_sun * sin_tilt - sin_sun * cos_tilt;
    if facing > -1e-12 {
        return 0.0;
    }
    // how far up the slope the mirrored ray climbs for each unit it goes out from the face
    let climb = climbing / -facing;
    let pitch = 1.0 / gcr;
    let (out, up) = (pitch * sin_tilt, -pitch * cos_tilt);
    let from = (up - 0.5 - out * climb).max(-0.5);
    let to = (up + 0.5 - out * climb).min(0.5);
    if to <= from {
        return 0.0;
    }
    let shaded = (to.min(0.5 - 2.0 * out * climb) - from.max(-0.5 - 2.0 * out * climb)).max(0.0);
    to - from - shaded
}

/// How many rows either side the ground's view of the sky sums over: pvlib's, out to where a row's
/// top stands 5 degrees up from the ground, as `get_irradiance_poa` does, and no more than
/// `GROUND_SKY_MAX_ROWS`. The bound is taken after the cast, so a layout under it keeps the count
/// pvlib's expression gives
fn ground_sky_rows(rows: RowSpacing) -> i64 {
    let to_the_floor = (rows.height_m / (rows.pitch_m * tan_deg(5.0))).ceil() as i64;
    to_the_floor.min(GROUND_SKY_MAX_ROWS)
}

impl FaceViews {
    /// The views of a face at `tilt_deg`. In rows that never end that's pvlib's integrated view
    /// factors, with the sky blocked out to 5 degrees of the horizon as `get_irradiance_poa`
    /// does. A row with no neighbors sees the open half of the sky or the ground, and the ground
    /// sees all of the sky
    pub fn new(tilt_deg: f64, rows: Option<RowSpacing>) -> Self {
        match rows {
            Some(spacing) => {
                let max_rows = ground_sky_rows(spacing);
                Self {
                    rows,
                    row_ahead: true,
                    sky: vf_row_sky_2d_integ(tilt_deg, spacing.gcr, Span::WHOLE),
                    ground: vf_row_ground_2d_integ(tilt_deg, spacing, Span::WHOLE, Span::WHOLE),
                    ground_sky: vf_ground_sky_2d_integ(tilt_deg, spacing, max_rows, Span::WHOLE),
                    horizon: 0.0,
                    glass: Some(glass_behind_row(tilt_deg, tilt_deg, spacing.gcr, 0.0)),
                }
            }
            None => Self {
                rows,
                row_ahead: false,
                sky: (1.0 + cos_deg(tilt_deg)) / 2.0,
                ground: (1.0 - cos_deg(tilt_deg)) / 2.0,
                ground_sky: 1.0,
                horizon: 1.0,
                glass: Some(open_glass(tilt_deg)),
            },
        }
    }

    /// The same views under the modules' cover. With `ModuleCover::None` there's no glass to lose
    /// light at or to mirror it
    pub fn under(self, cover: ModuleCover) -> Self {
        match cover {
            ModuleCover::CoatedGlass => self,
            ModuleCover::None => Self {
                glass: None,
                ..self
            },
        }
    }

    /// The views of a face at `tilt_deg` with no row in front of it on an array of rows: the outer
    /// face of an edge row, or either face of a lone row. It sees the open half of the sky,
    /// horizon included, and the open half of the ground, and nothing shades it. The ground it
    /// sees is the rows' own, lit and shaded as between them, since most of what a face sees of
    /// the ground lies close under the row, where the row's own shadow falls
    pub fn outer(tilt_deg: f64, rows: RowSpacing) -> Self {
        let max_rows = ground_sky_rows(rows);
        Self {
            rows: Some(rows),
            row_ahead: false,
            sky: (1.0 + cos_deg(tilt_deg)) / 2.0,
            ground: (1.0 - cos_deg(tilt_deg)) / 2.0,
            ground_sky: vf_ground_sky_2d_integ(tilt_deg, rows, max_rows, Span::WHOLE),
            horizon: 1.0,
            glass: Some(GlassViews {
                sky_on_ground: sky_mirrored_to_ground(tilt_deg, rows.gcr),
                ..open_glass(tilt_deg)
            }),
        }
    }

    /// The views of a face with a row in front of it, on a sloped axis. `tilt_deg` is the face's
    /// tilt in space, `across_tilt_deg` its tilt in the plane across the axis and `axis_tilt_deg`
    /// the slope of the axis. A lone plane sees the open half of the sky and of the ground at
    /// `tilt_deg`. What the row ahead hides from it is taken as what it hides from a face at
    /// `across_tilt_deg`, the open half there less pvlib's integrated view factor, and the ground
    /// between the rows sees the sky past them at that tilt too. That's an approximation: the row
    /// ahead hides the same wedge either way, and the part of the wedge between the plane the axes
    /// lie in and the horizon is counted as sky where it's ground, or as ground where it's sky,
    /// which moves a view by more as the rows stand closer and the axis steeper: at an axis tilt of
    /// 20 degrees by up to 0.006 at a ground cover ratio of 0.39, 0.011 at 0.7 and 0.014 where the
    /// rows touch, and at 35 degrees by up to 0.009, 0.021 and 0.030. The horizon band is exact
    /// (`horizon_seen_across`). With the two tilts the same and the axis level these are the views
    /// `new` gives
    pub fn sloped(
        tilt_deg: f64,
        across_tilt_deg: f64,
        axis_tilt_deg: f64,
        rows: RowSpacing,
    ) -> Self {
        let hidden_sky = (1.0 + cos_deg(across_tilt_deg)) / 2.0
            - vf_row_sky_2d_integ(across_tilt_deg, rows.gcr, Span::WHOLE);
        let hidden_ground = (1.0 - cos_deg(across_tilt_deg)) / 2.0
            - vf_row_ground_2d_integ(across_tilt_deg, rows, Span::WHOLE, Span::WHOLE);
        let horizon = horizon_seen_across(across_tilt_deg, axis_tilt_deg, rows.gcr);
        Self {
            rows: Some(rows),
            row_ahead: true,
            sky: (1.0 + cos_deg(tilt_deg)) / 2.0 - hidden_sky,
            ground: (1.0 - cos_deg(tilt_deg)) / 2.0 - hidden_ground,
            ground_sky: vf_ground_sky_2d_integ(
                across_tilt_deg,
                rows,
                ground_sky_rows(rows),
                Span::WHOLE,
            ),
            horizon,
            glass: Some(glass_behind_row(
                tilt_deg,
                across_tilt_deg,
                rows.gcr,
                horizon,
            )),
        }
    }

    /// The views of a face with no row in front of it, on a sloped axis: the open half of the sky
    /// and of the ground at `tilt_deg`, the face's tilt in space, and the ground between the rows
    /// seeing the sky past them and taking the sky their glass mirrors down at `across_tilt_deg`,
    /// the face's tilt in the plane across the axis. With the two tilts the same these are the views
    /// `outer` gives
    pub fn sloped_outer(tilt_deg: f64, across_tilt_deg: f64, rows: RowSpacing) -> Self {
        Self {
            rows: Some(rows),
            row_ahead: false,
            sky: (1.0 + cos_deg(tilt_deg)) / 2.0,
            ground: (1.0 - cos_deg(tilt_deg)) / 2.0,
            ground_sky: vf_ground_sky_2d_integ(
                across_tilt_deg,
                rows,
                ground_sky_rows(rows),
                Span::WHOLE,
            ),
            horizon: 1.0,
            glass: Some(GlassViews {
                sky_on_ground: sky_mirrored_to_ground(across_tilt_deg, rows.gcr),
                ..open_glass(tilt_deg)
            }),
        }
    }
}

/// What one face receives, in W/m2 on its own plane
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceLight {
    pub beam_wm2: f64,
    pub circumsolar_wm2: f64,
    pub sky_wm2: f64,
    /// Perez's horizon band, as much of it as the face's neighbors leave it. Level rows that never
    /// end hide all of it, rows on a sloped axis hide part of it, and a row with no neighbors
    /// collects all of it
    pub horizon_wm2: f64,
    pub ground_wm2: f64,
    /// What the neighbors' glass mirrors into the face: sky, ground and the sun's image in the row
    /// ahead
    pub mirrored_wm2: f64,
    /// What the cells keep of all that arrives at the face, counted against light square on
    pub through_wm2: f64,
    /// The share of the face its neighbors shade from the beam. For rows it's a share of the face's
    /// height, from the lower edge up, or from the upper edge down on a sloped axis with the sun
    /// under the plane the axes lie in
    pub shaded_fraction: f64,
    /// The beam and circumsolar light the neighbors take from the face, which is the direct light
    /// with no neighbors less the direct light counted
    pub direct_taken_wm2: f64,
}

impl FaceLight {
    /// What arrives at the face's glass
    pub fn total_wm2(&self) -> f64 {
        self.beam_wm2
            + self.circumsolar_wm2
            + self.sky_wm2
            + self.horizon_wm2
            + self.ground_wm2
            + self.mirrored_wm2
    }
}

/// What a face receives in rows that never end, or in a row with no neighbors, from one hour's
/// light. `views` are the face's own, from `FaceViews::new` at its tilt.
///
/// - the beam and the circumsolar light, on the share of the face the row ahead leaves in the sun
/// - the even sky, through the face's view of the sky past the row ahead
/// - the ground's light: the beam and circumsolar light on the unshaded ground, the even sky
///   through the ground's view of the sky and what the rows' glass mirrors down onto it, through
///   the face's view of the ground
///
/// The ground's light is raised by the inter-reflection gain at the ground's view of the sky,
/// which the module's rear reflectance and the albedo set (Decision Record section 3).
///
/// There's no horizon band between level rows that never end, where every point of a face stands
/// between the facing row's lower and upper edges, so that row hides the horizon at every azimuth.
/// pvlib's infinite sheds carries no horizon term either. A face with no row in front of it keeps
/// Perez's band, and the sum of the face's sky, band and circumsolar light is held at or above zero
/// as Perez's own is
pub fn face_light(
    face: Face,
    sun: Sun,
    sky: SkyLight,
    views: &FaceViews,
    ground: Ground,
    direct: DirectLightModel,
) -> FaceLight {
    let (shaded_fraction, unshaded_ground) = match views.rows {
        Some(rows) => {
            let tan_phi = solar_projection_tangent(
                sun.geometric_zenith_deg,
                sun.azimuth_deg,
                face.azimuth_deg,
            );
            let phi_deg = tan_phi.atan() * RAD_TO_DEG;
            let shaded = if views.row_ahead {
                shaded_fraction(
                    sun.geometric_zenith_deg,
                    sun.azimuth_deg,
                    face.tilt_deg,
                    face.azimuth_deg,
                    rows.gcr,
                )
            } else {
                0.0
            };
            (
                shaded,
                unshaded_ground_fraction(face.tilt_deg, phi_deg, rows, Span::WHOLE),
            )
        }
        None => (0.0, 1.0),
    };

    // level rows are read across too: the face at its own tilt, and the sun at the angle whose
    // tangent the shade is cast with
    let across = AcrossAxis {
        tilt_deg: face.tilt_deg,
        sun_deg: (sin_deg(sun.geometric_zenith_deg) * cos_deg(sun.azimuth_deg - face.azimuth_deg))
            .atan2(cos_deg(sun.geometric_zenith_deg))
            * RAD_TO_DEG,
    };
    exposed_face_light(
        face.tilt_deg,
        sky,
        &row_exposure(
            face,
            across,
            sun,
            views,
            direct,
            shaded_fraction,
            unshaded_ground,
        ),
        ground,
    )
}

/// A face and the sun in the plane across a single axis, which is where the rows of a sloped axis
/// shade each other.
///
/// The rows are offset from each other along a horizontal line square to the axis, so in the plane
/// across the axis they stand a pitch apart and level with each other, each a segment of the
/// collector width turned by the row's rotation. Level rows stand the same way in the plane across
/// them, so the row ahead shades a face here as it does on a level axis: by the level-row
/// formulas, read with the face's tilt in this plane for its tilt and the sun's angle in it for the
/// sun's projected zenith
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AcrossAxis {
    /// The face's tilt from the plane the axes lie in, measured across the axis, 0 to 180
    pub tilt_deg: f64,
    /// The sun's angle from the normal of the plane the axes lie in, measured across the axis and
    /// positive toward the side the face looks to. It passes 90 where the sun stands under that
    /// plane while it's still above the horizon, which a sloped axis allows
    pub sun_deg: f64,
}

/// How much of a face's height the row ahead shades from the beam on a sloped axis:
/// `shaded_fraction` read in the plane across the axis. The shade starts at the face's lower edge
/// for a sun over the plane the axes lie in and at its upper edge for a sun under it.
///
/// The shadow is `x` pitches long, with `x` the ground cover ratio times the absolute cosine of the
/// angle between the face's normal and the sun there, over the absolute cosine of the sun's angle.
/// It reaches the next row where `x` passes 1 and covers `1 - 1/x` of it. A sun behind the face
/// shades all of it, though only where the shadow reaches at all, as `shaded_fraction` orders the
/// two tests. For a sun in front of the face and over the plane the axes lie in this is
/// `shaded_fraction` with the face's tilt across the axis for the tilt and the tangent of the sun's
/// angle for the projected tangent. A sun under that plane has no answer in the level formula, and
/// the same shadow reads off the absolute values. For a sun behind the face the two can differ,
/// since the level formula keeps the sign of `x` and this takes its size, and no light moves on it,
/// because a face with the sun behind it has no beam to shade
pub fn shaded_fraction_across(across: AcrossAxis, gcr: f64) -> f64 {
    let facing = cos_deg(across.tilt_deg - across.sun_deg);
    let x = gcr * facing.abs() / cos_deg(across.sun_deg).abs();
    if x > 1.0 {
        if facing > 0.0 {
            1.0 - 1.0 / x
        } else {
            1.0
        }
    } else {
        0.0
    }
}

/// The share of the ground between two rows that the beam reaches on a sloped axis. A sun over the
/// plane the axes lie in casts the rows' shadows across the axis as `unshaded_ground_fraction` has
/// them. A sun under that plane has no row between it and the ground under the rows, so all of
/// that ground is lit
fn unshaded_ground_across(across: AcrossAxis, rows: RowSpacing) -> f64 {
    if across.sun_deg.abs() > 90.0 {
        1.0
    } else {
        unshaded_ground_fraction(across.tilt_deg, across.sun_deg, rows, Span::WHOLE)
    }
}

/// The share of Perez's horizon band that a face on a sloped axis sees past the row ahead, in rows
/// that never end.
///
/// The band is a line of light along the horizon, even in azimuth, and a face collects each
/// direction of it in proportion to the cosine between that direction and its normal. Rows never
/// end along the axis, so only a direction's part across the axis decides whether the row ahead
/// stands in its way. In the plane across the axis a horizontal direction at azimuth `psi` from
/// the axis reads `(sin psi, sin t cos psi)`, `t` being the axis tilt: its part across the rows
/// and its part along the normal of the plane the axes lie in. Shrink every distance across the
/// rows by `sin t` and those directions run evenly round a circle, so in the shrunk plane the band
/// is an even sky all round, and the share of it the row ahead hides is Hottel's crossed strings
/// between the face and that row: the two diagonals less the two sides, over twice the face's
/// length.
///
/// On a level axis the shrunk plane is a line, the strings give 1 and the face sees none of the
/// band, as between level rows. With no turn the rows lie in one plane, the strings give 0 and the
/// face sees all of it. The front and the back see the same share
fn horizon_seen_across(across_tilt_deg: f64, axis_tilt_deg: f64, gcr: f64) -> f64 {
    let (sin_turn, cos_turn) = (sin_deg(across_tilt_deg), cos_deg(across_tilt_deg));
    let shrink = sin_deg(axis_tilt_deg);
    // from a point of the face to the point of the row ahead `up` collector widths further up it,
    // in collector widths
    let string = |up: f64| (shrink * (1.0 / gcr + up * cos_turn)).hypot(up * sin_turn);
    let face = sin_turn.hypot(shrink * cos_turn);
    if face == 0.0 {
        return 0.0;
    }
    let hidden = (string(1.0) + string(-1.0) - 2.0 * string(0.0)) / (2.0 * face);
    clamp(1.0 - hidden, 0.0, 1.0)
}

/// What a face receives on a sloped axis, from one hour's light. It reads as `face_light` does,
/// with three differences. The share of the face the row ahead shades and the share of the
/// ground the beam reaches come from the plane across the axis, where `across` places the face
/// and the sun. The face also collects the part of Perez's horizon band it sees past the row
/// ahead, which its `views` carry. Seeing some of the band, it has the sum of its sky, band and
/// circumsolar light held at or above zero, where a face between level rows keeps a sum the
/// even light took below zero. So on an hour whose circumsolar fraction passes 1, a slope of
/// next to nothing reads above the level axis. The face's angle of incidence is still read
/// from its tilt and facing in space. `views` are the face's own, from `FaceViews::sloped` or
/// `FaceViews::sloped_outer`
pub fn sloped_face_light(
    face: Face,
    across: AcrossAxis,
    sun: Sun,
    sky: SkyLight,
    views: &FaceViews,
    ground: Ground,
    direct: DirectLightModel,
) -> FaceLight {
    let (shaded_fraction, unshaded_ground) = match views.rows {
        Some(rows) => (
            if views.row_ahead {
                shaded_fraction_across(across, rows.gcr)
            } else {
                0.0
            },
            unshaded_ground_across(across, rows),
        ),
        None => (0.0, 1.0),
    };

    exposed_face_light(
        face.tilt_deg,
        sky,
        &row_exposure(
            face,
            across,
            sun,
            views,
            direct,
            shaded_fraction,
            unshaded_ground,
        ),
        ground,
    )
}

/// How much of each part of the hour's light reaches one face, whatever stands around it: the
/// rows' model fills it from rows that never end (`face_light` and `sloped_face_light`), and a
/// dual-axis array from the panels on its grid (`grid.rs`)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceExposure {
    /// The cosine of the angle of incidence, held at or above 0
    pub cos_aoi: f64,
    /// The share of the face the neighbors shade from the beam
    pub shaded_fraction: f64,
    /// The share of the direct light the face counts, which the direct-light model makes of the
    /// shade
    pub direct_factor: f64,
    /// The face's view of the sky past its neighbors
    pub sky_view: f64,
    /// The share of Perez's horizon band the face sees past its neighbors. 0 hides the whole band,
    /// so the face collects none of it
    pub horizon_share: f64,
    /// The face's view of the ground past its neighbors
    pub ground_view: f64,
    /// The share of the ground the beam reaches
    pub unshaded_ground: f64,
    /// The ground's view of the sky
    pub ground_sky: f64,
    /// What the modules' glass does to each part, None with no glass
    pub glass: Option<FaceGlass>,
}

/// What the modules' glass does to a face's light, its own glass and its neighbors'
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceGlass {
    pub views: GlassViews,
    /// The share of the face that the sun's image in the glass of the row ahead lights
    pub image_share: f64,
    /// The cosine of the angle of incidence of the sun on that glass, which is also the angle at
    /// which its image reaches the face
    pub image_cos: f64,
    /// The sunlight that the rows' glass mirrors down onto the ground between them, per unit of
    /// light square on to the sun and of ground
    pub sun_on_ground: f64,
}

/// A face's exposure between rows that never end, or in a row with no neighbors, once the shade
/// the neighbors cast is known: `shaded_fraction` of the face, and `unshaded_ground` of the ground
/// lit by the beam. Every other part of it comes from the face, the sun and the face's `views`,
/// whichever plane the shade was read in, and `across` places the face and the sun in the plane
/// across the rows
fn row_exposure(
    face: Face,
    across: AcrossAxis,
    sun: Sun,
    views: &FaceViews,
    direct: DirectLightModel,
    shaded_fraction: f64,
    unshaded_ground: f64,
) -> FaceExposure {
    let cos_aoi = incidence_cosine(
        face.tilt_deg,
        face.azimuth_deg,
        sun.apparent_zenith_deg,
        sun.azimuth_deg,
    );
    let glass = views.glass.map(|glass| {
        // only a sun behind the face has an image in the row ahead, whose side facing this face
        // meets the sun at the cosine of this face's own, negated
        let image_share = match views.rows {
            Some(rows) if views.row_ahead && cos_aoi < 0.0 => {
                mirrored_sun_share(across.tilt_deg, across.sun_deg, rows.gcr)
            }
            _ => 0.0,
        };
        let sun_on_ground = views.rows.map_or(0.0, |rows| {
            let zenith_deg = sun.apparent_zenith_deg;
            sun_mirrored_to_ground(cos_aoi, face.tilt_deg, across, zenith_deg, rows.gcr)
        });
        FaceGlass {
            views: glass,
            image_share,
            image_cos: -cos_aoi,
            sun_on_ground,
        }
    });
    FaceExposure {
        cos_aoi: cos_aoi.max(0.0),
        shaded_fraction,
        direct_factor: direct.direct_factor(shaded_fraction),
        sky_view: views.sky,
        horizon_share: views.horizon,
        ground_view: views.ground,
        unshaded_ground,
        ground_sky: views.ground_sky,
        glass,
    }
}

/// What a face receives from one hour's light, with its exposure to each part of it:
///
/// - the beam and the circumsolar light, on the share of the face its neighbors leave in the sun
/// - the even sky, through the face's view of the sky
/// - Perez's horizon band, through the share of it the face sees
/// - the ground's light: the beam and circumsolar light on the unshaded ground, the even sky
///   through the ground's view of the sky and what the rows' glass mirrors down onto it, through
///   the face's view of the ground
/// - what the neighbors' glass mirrors into it: the even sky and the ground's light, and the sun's
///   image in the row ahead, which the bypass diodes don't cut
///
/// Each part also goes through the face's own glass: the beam and circumsolar light by the modifier
/// at their angle of incidence, the sky and the ground by the views through the glass, the horizon
/// band by its mean modifier and each mirrored part by what the glass keeps at its angles
///
/// The ground's light is raised by the inter-reflection gain at the ground's view of the sky,
/// which the module's rear reflectance and the albedo set (Decision Record section 3). On a face
/// that sees any of the band, the sum of its sky, band and circumsolar light is held at or above
/// zero as Perez's own is. A face that sees none of it keeps the sum as it falls, which is below
/// zero only where the even light is
pub fn exposed_face_light(
    tilt_deg: f64,
    sky: SkyLight,
    exposure: &FaceExposure,
    ground: Ground,
) -> FaceLight {
    let cos_aoi = exposure.cos_aoi;
    let factor = exposure.direct_factor;
    let beam_wm2 = sky.dni_wm2 * cos_aoi * factor;
    let circumsolar_wm2 = sky.circumsolar_normal_wm2 * cos_aoi * factor;
    let sky_wm2 = sky.even_wm2 * exposure.sky_view;
    let horizon_wm2 = if exposure.horizon_share == 0.0 {
        0.0
    } else {
        (sky.horizon_wm2 * sin_deg(tilt_deg) * exposure.horizon_share)
            .max(-(sky_wm2 + circumsolar_wm2))
    };

    let gain = interreflection_gain(exposure.ground_sky, ground.albedo, ground.rear_reflectance);
    // the even light goes below zero on the hours where Perez's circumsolar fraction passes 1,
    // which would have the ground's direct share run past the whole global light. The ground reads
    // it at no less than zero, and the faces keep Perez's own sky
    let even_on_ground_wm2 = sky.even_wm2.max(0.0);
    // what the rows' glass mirrors down onto the ground, none with no glass
    let (sun_on_ground, sky_on_ground) = exposure.glass.map_or((0.0, 0.0), |glass| {
        (glass.sun_on_ground, glass.views.sky_on_ground)
    });
    // the ground's light, before the face's view of the ground
    let from_ground_wm2 = ground.albedo
        * (exposure.unshaded_ground * (sky.ghi_wm2 - even_on_ground_wm2)
            + exposure.ground_sky * even_on_ground_wm2
            + sun_on_ground * (sky.dni_wm2 + sky.circumsolar_normal_wm2)
            + sky_on_ground * even_on_ground_wm2)
        * gain;
    let ground_wm2 = from_ground_wm2 * exposure.ground_view;

    let (mirrored_wm2, through_wm2) = match exposure.glass {
        None => (
            0.0,
            beam_wm2 + circumsolar_wm2 + sky_wm2 + horizon_wm2 + ground_wm2,
        ),
        Some(glass) => {
            // the sun's image: the beam and circumsolar light on the row ahead's glass, sent back
            // onto this face at the angle it met that glass
            let (image_wm2, image_through_wm2) = if glass.image_share > 0.0 {
                let arriving = (sky.dni_wm2 + sky.circumsolar_normal_wm2)
                    * glass.image_cos
                    * reflectance(glass.image_cos)
                    * glass.image_share;
                (arriving, arriving * incidence_modifier(glass.image_cos))
            } else {
                (0.0, 0.0)
            };
            let views = glass.views;
            let mirrored_wm2 = sky.even_wm2 * views.mirrored.sky
                + from_ground_wm2 * views.mirrored.ground
                + image_wm2;
            let through_wm2 = (beam_wm2 + circumsolar_wm2) * incidence_modifier(cos_aoi)
                + sky.even_wm2 * (views.sky + views.mirrored.sky_through)
                + horizon_wm2 * views.horizon
                + from_ground_wm2 * (views.ground + views.mirrored.ground_through)
                + image_through_wm2;
            (mirrored_wm2, through_wm2)
        }
    };

    FaceLight {
        beam_wm2,
        circumsolar_wm2,
        sky_wm2,
        horizon_wm2,
        ground_wm2,
        mirrored_wm2,
        through_wm2,
        shaded_fraction: exposure.shaded_fraction,
        direct_taken_wm2: (sky.dni_wm2 + sky.circumsolar_normal_wm2) * cos_aoi * (1.0 - factor),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solar::relative_air_mass;
    use crate::transposition::{perez_sky_state, perez_transposition_1990, TranspositionInput};

    fn close(got: f64, want: f64) -> bool {
        (got - want).abs() <= 1e-9_f64.max(1e-9 * want.abs())
    }

    fn at(zenith_deg: f64, azimuth_deg: f64) -> Sun {
        Sun {
            azimuth_deg,
            apparent_zenith_deg: zenith_deg,
            geometric_zenith_deg: zenith_deg,
        }
    }

    fn back_of(face: Face) -> Face {
        Face {
            tilt_deg: 180.0 - face.tilt_deg,
            azimuth_deg: (face.azimuth_deg + 180.0) % 360.0,
        }
    }

    const GROUND: Ground = Ground {
        albedo: 0.3,
        rear_reflectance: 0.05,
    };

    /// One hour as the Perez transposition reads it, for a plane facing `face`
    fn perez_input(
        face: Face,
        zenith_deg: f64,
        sun_azimuth_deg: f64,
        dni_wm2: f64,
        dhi_wm2: f64,
    ) -> TranspositionInput {
        TranspositionInput {
            dni_wm2,
            dhi_wm2,
            ghi_wm2: dni_wm2 * cos_deg(zenith_deg).max(0.0) + dhi_wm2,
            zenith_deg,
            relative_air_mass: relative_air_mass(zenith_deg),
            extraterrestrial_normal_wm2: 1361.0,
            surface_tilt_deg: face.tilt_deg,
            surface_azimuth_deg: face.azimuth_deg,
            solar_azimuth_deg: sun_azimuth_deg,
            ground_albedo: GROUND.albedo,
        }
    }

    /// Zenith, sun azimuth, DNI and DHI over Perez's clearness bins, the sun at least 5 degrees up.
    /// The last is a bright sky under a low sun, where a face turned away from the sun gets a sum
    /// that Perez's horizon term takes below zero
    const HOURS: [(f64, f64, f64, f64); 9] = [
        (20.0, 180.0, 900.0, 90.0),
        (40.0, 140.0, 850.0, 110.0),
        (55.0, 250.0, 700.0, 140.0),
        (70.0, 100.0, 400.0, 160.0),
        (30.0, 200.0, 250.0, 200.0),
        (45.0, 90.0, 100.0, 220.0),
        (35.0, 270.0, 20.0, 180.0),
        (60.0, 120.0, 0.0, 120.0),
        (84.0, 0.0, 900.0, 400.0),
    ];

    /// With no neighbors the row hides nothing, so each face collects what Perez 1990 gives a
    /// plane at its tilt and azimuth: the beam, the sky with its horizon band and the ground's
    /// light. Both faces, as the chain asks for them, over the sun at most 85 degrees from the
    /// zenith, where the even light and Perez's isotropic part are the same number
    #[test]
    fn a_row_with_no_neighbors_collects_what_perez_gives_each_face() {
        let mut clamped = 0;
        for (zenith, sun_azimuth, dni, dhi) in HOURS {
            for tilt in [0.0, 25.0, 60.0, 90.0, 130.0, 180.0] {
                for azimuth in [90.0, 180.0, 270.0] {
                    let front = Face {
                        tilt_deg: tilt,
                        azimuth_deg: azimuth,
                    };
                    for face in [front, back_of(front)] {
                        let input = perez_input(face, zenith, sun_azimuth, dni, dhi);
                        let sky = SkyLight::from_perez(
                            dni,
                            input.ghi_wm2,
                            dhi,
                            zenith,
                            &perez_sky_state(&input),
                        );
                        let got = face_light(
                            face,
                            at(zenith, sun_azimuth),
                            sky,
                            &FaceViews::new(face.tilt_deg, None),
                            GROUND,
                            DirectLightModel::Linear,
                        );
                        let want = perez_transposition_1990(&input);
                        let label = format!(
                            "zenith {zenith} from {sun_azimuth}, face tilt {} azimuth {}",
                            face.tilt_deg, face.azimuth_deg
                        );
                        assert!(close(got.beam_wm2, want.beam_wm2), "{label} beam");
                        assert!(
                            close(
                                got.sky_wm2 + got.horizon_wm2 + got.circumsolar_wm2,
                                want.sky_diffuse_wm2
                            ),
                            "{label} sky"
                        );
                        assert!(
                            close(got.ground_wm2, want.ground_reflected_wm2),
                            "{label} ground"
                        );
                        // the isotropic ground term, as the gain is 1 with no ground to bounce off
                        let isotropic =
                            GROUND.albedo * input.ghi_wm2 * ((1.0 - cos_deg(face.tilt_deg)) / 2.0);
                        assert!(close(got.ground_wm2, isotropic), "{label} isotropic ground");
                        assert!(close(got.total_wm2(), want.global_wm2), "{label} total");
                        if dhi > 0.0 && want.sky_diffuse_wm2 == 0.0 {
                            clamped += 1;
                        }
                    }
                }
            }
        }
        assert!(clamped > 0, "no hour reaches Perez's clamp at zero");
    }

    /// Past 85 degrees Perez floors the circumsolar term's denominator, which takes diffuse light
    /// out of a level plane's total. The even light is the diffuse light less what a level plane
    /// collects, so it puts that light back, and the open row's sky is above Perez's by the
    /// circumsolar share the floor removed
    #[test]
    fn past_85_degrees_a_row_with_no_neighbors_keeps_the_diffuse_light_perez_floors_away() {
        let (zenith, sun_azimuth, dni, dhi) = (88.0, 100.0, 120.0, 60.0);
        for tilt in [0.0, 30.0, 90.0, 150.0] {
            let face = Face {
                tilt_deg: tilt,
                azimuth_deg: 180.0,
            };
            let input = perez_input(face, zenith, sun_azimuth, dni, dhi);
            let state = perez_sky_state(&input);
            let sky = SkyLight::from_perez(dni, input.ghi_wm2, dhi, zenith, &state);
            let got = face_light(
                face,
                at(zenith, sun_azimuth),
                sky,
                &FaceViews::new(tilt, None),
                GROUND,
                DirectLightModel::Linear,
            );
            let want = perez_transposition_1990(&input).sky_diffuse_wm2;
            let returned = dhi
                * state.f1
                * (1.0 - cos_deg(zenith) / cos_deg(85.0))
                * ((1.0 + cos_deg(tilt)) / 2.0);
            assert!(returned > 0.0 && want > 0.0, "tilt {tilt}");
            let got = got.sky_wm2 + got.horizon_wm2 + got.circumsolar_wm2;
            assert!(
                close(got - want, returned),
                "tilt {tilt}: {got} against {want}"
            );
        }
    }

    /// The closed forms of a row with no neighbors, on a sky that isn't Perez's
    #[test]
    fn a_row_with_no_neighbors_has_the_open_views() {
        let sky = SkyLight {
            dni_wm2: 700.0,
            ghi_wm2: 800.0,
            circumsolar_normal_wm2: 50.0,
            even_wm2: 90.0,
            horizon_wm2: 12.0,
        };
        // the module's rear reflectance is high on purpose: with all of the sky in view of the
        // ground, there's no gain to read it
        let ground = Ground {
            albedo: 0.4,
            rear_reflectance: 0.9,
        };
        for tilt in [0.0, 20.0, 90.0, 160.0, 180.0] {
            let face = Face {
                tilt_deg: tilt,
                azimuth_deg: 150.0,
            };
            let views = FaceViews::new(tilt, None);
            let light = face_light(
                face,
                at(40.0, 110.0),
                sky,
                &views,
                ground,
                DirectLightModel::Linear,
            );
            let cos_aoi = incidence_cosine(tilt, 150.0, 40.0, 110.0).max(0.0);
            assert_eq!(light.sky_wm2, 90.0 * ((1.0 + cos_deg(tilt)) / 2.0));
            assert_eq!(light.beam_wm2, 700.0 * cos_aoi);
            assert_eq!(light.circumsolar_wm2, 50.0 * cos_aoi);
            assert!(close(light.horizon_wm2, 12.0 * sin_deg(tilt)));
            assert!(close(
                light.ground_wm2,
                0.4 * 800.0 * ((1.0 - cos_deg(tilt)) / 2.0)
            ));
            assert_eq!(light.shaded_fraction, 0.0);
            assert_eq!(light.direct_taken_wm2, 0.0);
        }
    }

    /// Perez's clamp at zero, which a negative horizon band can reach
    #[test]
    fn the_horizon_band_never_takes_a_row_with_no_neighbors_below_zero() {
        let sky = SkyLight {
            dni_wm2: 0.0,
            ghi_wm2: 100.0,
            circumsolar_normal_wm2: 0.0,
            even_wm2: 100.0,
            horizon_wm2: -400.0,
        };
        let face = Face {
            tilt_deg: 90.0,
            azimuth_deg: 180.0,
        };
        let light = face_light(
            face,
            at(40.0, 0.0),
            sky,
            &FaceViews::new(90.0, None),
            GROUND,
            DirectLightModel::Linear,
        );
        assert!(close(
            light.sky_wm2 + light.circumsolar_wm2 + light.horizon_wm2,
            0.0
        ));
    }

    /// Between level rows that never end, the row ahead hides the horizon from every point of a
    /// face
    #[test]
    fn neighbors_hide_the_whole_horizon_band() {
        let sky = SkyLight {
            dni_wm2: 500.0,
            ghi_wm2: 600.0,
            circumsolar_normal_wm2: 40.0,
            even_wm2: 90.0,
            horizon_wm2: 80.0,
        };
        let rows = Some(RowSpacing {
            gcr: 0.3,
            height_m: 1.5,
            pitch_m: 6.0,
        });
        for tilt in [20.0, 90.0, 150.0] {
            let face = Face {
                tilt_deg: tilt,
                azimuth_deg: 180.0,
            };
            let light = face_light(
                face,
                at(50.0, 150.0),
                sky,
                &FaceViews::new(tilt, rows),
                GROUND,
                DirectLightModel::Linear,
            );
            assert_eq!(light.horizon_wm2, 0.0, "tilt {tilt}");
        }
    }

    /// The zero floor under a face's sky, band and circumsolar light acts on a face that sees any
    /// of the band, and a face that sees none keeps its sum. So a slope of next to nothing reads
    /// above the level axis under an even light below zero, as a face on the dual-axis grid does
    #[test]
    fn a_face_that_sees_part_of_the_band_holds_its_sky_at_zero() {
        let exposure = |horizon_share: f64| FaceExposure {
            cos_aoi: 0.0,
            shaded_fraction: 0.0,
            direct_factor: 1.0,
            sky_view: 0.2,
            horizon_share,
            ground_view: 0.6,
            unshaded_ground: 0.8,
            ground_sky: 0.5,
            glass: None,
        };
        let sky_sum = |sky: SkyLight, horizon_share: f64| {
            let light = exposed_face_light(120.0, sky, &exposure(horizon_share), GROUND);
            light.sky_wm2 + light.circumsolar_wm2 + light.horizon_wm2
        };
        // an even light below zero, as a circumsolar fraction over 1 leaves it
        let dark_sky = SkyLight {
            dni_wm2: 200.0,
            ghi_wm2: 650.0,
            circumsolar_normal_wm2: 2500.0,
            even_wm2: -47.4,
            horizon_wm2: 32.3,
        };
        assert!(close(sky_sum(dark_sky, 0.0), 0.2 * -47.4));
        for share in [1e-9, 0.3] {
            assert_eq!(sky_sum(dark_sky, share), 0.0, "share {share}");
        }
        // the whole band is more than the floor asks for
        assert!(close(
            sky_sum(dark_sky, 1.0),
            0.2 * -47.4 + 32.3 * sin_deg(120.0)
        ));
        // a dark band under a bright even light
        let dark_band = SkyLight {
            dni_wm2: 0.0,
            ghi_wm2: 100.0,
            circumsolar_normal_wm2: 0.0,
            even_wm2: 100.0,
            horizon_wm2: -400.0,
        };
        assert!(close(sky_sum(dark_band, 0.0), 20.0));
        assert_eq!(sky_sum(dark_band, 0.3), 0.0);
        // a band too faint to reach the floor is collected as seen
        let faint_band = SkyLight {
            horizon_wm2: -40.0,
            ..dark_band
        };
        assert!(close(
            sky_sum(faint_band, 0.3),
            20.0 - 40.0 * sin_deg(120.0) * 0.3
        ));
    }

    /// An upright row facing east, the sun in the west: the front is turned from the sun and the
    /// back is square to it, and the two see the same share of the sky
    #[test]
    fn the_back_of_an_upright_row_gets_the_sun_the_front_misses() {
        let sky = SkyLight {
            dni_wm2: 600.0,
            ghi_wm2: 600.0 * cos_deg(60.0) + 100.0,
            circumsolar_normal_wm2: 30.0,
            even_wm2: 70.0,
            horizon_wm2: 0.0,
        };
        let rows = Some(RowSpacing {
            gcr: 0.2,
            height_m: 1.6,
            pitch_m: 6.0,
        });
        let front_face = Face {
            tilt_deg: 90.0,
            azimuth_deg: 90.0,
        };
        let light = |face: Face| {
            face_light(
                face,
                at(60.0, 270.0),
                sky,
                &FaceViews::new(face.tilt_deg, rows),
                GROUND,
                DirectLightModel::Linear,
            )
        };
        let (front, back) = (light(front_face), light(back_of(front_face)));
        assert_eq!(front.beam_wm2, 0.0);
        assert_eq!(front.circumsolar_wm2, 0.0);
        assert!(back.beam_wm2 > 0.0 && back.circumsolar_wm2 > 0.0);
        assert!(back.total_wm2() > 2.0 * front.total_wm2());
        assert_eq!(front.sky_wm2, back.sky_wm2);
    }

    /// The beam and circumsolar light a face counts and the light the row ahead takes add up to
    /// what the face would count with no row ahead, for either direct-light model
    #[test]
    fn the_direct_light_counted_and_the_direct_light_taken_make_the_unshaded_direct_light() {
        let sky = SkyLight {
            dni_wm2: 800.0,
            ghi_wm2: 700.0,
            circumsolar_normal_wm2: 60.0,
            even_wm2: 80.0,
            horizon_wm2: 0.0,
        };
        let rows = Some(RowSpacing {
            gcr: 0.6,
            height_m: 2.0,
            pitch_m: 4.0,
        });
        let face = Face {
            tilt_deg: 55.0,
            azimuth_deg: 90.0,
        };
        for direct in [
            DirectLightModel::Linear,
            DirectLightModel::Martinez {
                blocks_across: 3,
                block_rows: 2,
            },
        ] {
            let light = face_light(
                face,
                at(75.0, 85.0),
                sky,
                &FaceViews::new(face.tilt_deg, rows),
                GROUND,
                direct,
            );
            let cos_aoi = incidence_cosine(55.0, 90.0, 75.0, 85.0).max(0.0);
            assert!(light.shaded_fraction > 0.0, "{direct:?}");
            assert!(close(
                light.beam_wm2 + light.circumsolar_wm2 + light.direct_taken_wm2,
                (800.0 + 60.0) * cos_aoi
            ));
        }
    }

    /// pvlib 0.16.1 `shading.direct_martinez(1, 1, f, ceil(f * rows) * across, rows * across)`, and
    /// one minus the loss it returns is the factor on the direct light
    #[test]
    fn martinez_reduces_to_linear_with_no_shade_and_matches_pvlib_where_there_is_some() {
        let model = |blocks_across, block_rows| DirectLightModel::Martinez {
            blocks_across,
            block_rows,
        };
        for layout in [model(3, 2), model(3, 4), model(3, 1), model(1, 2)] {
            assert_eq!(layout.direct_factor(0.0), 1.0);
            assert_eq!(
                layout.direct_factor(0.0),
                DirectLightModel::Linear.direct_factor(0.0)
            );
            // rounding error in a backtracking tracker's shadow reads as no shadow
            assert_eq!(layout.direct_factor(1e-12), 1.0 - 1e-12);
        }
        for (shaded, layout, want) in [
            (0.05, model(3, 2), 0.5428571428571428),
            (0.2, model(3, 2), 0.4571428571428571),
            (0.2, model(3, 4), 0.6153846153846154),
        ] {
            assert!(close(layout.direct_factor(shaded), want), "{shaded}");
        }
        // a shadow over the whole face leaves nothing in either model
        assert_eq!(model(3, 2).direct_factor(1.0), 0.0);
    }

    /// Half-cut modules lay out their blocks by how they stand: 3 across and 2 up a module in
    /// portrait, 2 across and 3 up one in landscape, the rows multiplied by the modules up the
    /// slope. The other models stay as they are, and the default is the half-cut one, which
    /// counts as one portrait module before it's resolved
    #[test]
    fn half_cut_modules_lay_out_their_blocks_by_how_they_stand() {
        let half_cut = DirectLightModel::default();
        assert_eq!(half_cut, DirectLightModel::HalfCutModules);
        let martinez = |blocks_across, block_rows| DirectLightModel::Martinez {
            blocks_across,
            block_rows,
        };
        for (up, portrait, want) in [
            (1, true, martinez(3, 2)),
            (2, true, martinez(3, 4)),
            (3, true, martinez(3, 6)),
            (1, false, martinez(2, 3)),
            (2, false, martinez(2, 6)),
            (0, true, martinez(3, 2)),
        ] {
            assert_eq!(half_cut.for_modules(up, portrait), want, "{up} {portrait}");
        }
        for other in [DirectLightModel::Linear, martinez(1, 5)] {
            assert_eq!(other.for_modules(2, false), other);
        }
        for shaded in [0.0, 1e-12, 0.05, 0.2, 0.5, 0.75, 1.0] {
            assert_eq!(
                half_cut.direct_factor(shaded),
                martinez(3, 2).direct_factor(shaded),
                "{shaded}"
            );
        }
    }

    /// The circumsolar share Perez fits can pass 1 on a bright sky under a low sun. The even light
    /// is negative there, the way Perez's isotropic term is, and a row with no neighbors still
    /// collects Perez's number
    #[test]
    fn a_circumsolar_fraction_over_one_leaves_the_even_light_negative_as_perez_does() {
        let (zenith, sun_azimuth, dni, dhi) = (84.0, 0.0, 300.0, 400.0);
        let face = Face {
            tilt_deg: 60.0,
            azimuth_deg: 180.0,
        };
        let input = perez_input(face, zenith, sun_azimuth, dni, dhi);
        let state = perez_sky_state(&input);
        assert!(state.f1 > 1.0, "{}", state.f1);
        let sky = SkyLight::from_perez(dni, input.ghi_wm2, dhi, zenith, &state);
        assert!(sky.even_wm2 < 0.0);
        let got = face_light(
            face,
            at(zenith, sun_azimuth),
            sky,
            &FaceViews::new(face.tilt_deg, None),
            GROUND,
            DirectLightModel::Linear,
        );
        let want = perez_transposition_1990(&input);
        assert!(close(got.total_wm2(), want.global_wm2));
    }

    /// On such an hour the ground between rows still takes no more than the whole global light,
    /// all of it reaching the unshaded ground the way the beam does
    #[test]
    fn the_ground_never_takes_more_than_the_global_light() {
        let (zenith, sun_azimuth, dni, dhi) = (75.0, 120.0, 200.0, 600.0);
        let face = Face {
            tilt_deg: 60.0,
            azimuth_deg: 180.0,
        };
        let input = perez_input(face, zenith, sun_azimuth, dni, dhi);
        let state = perez_sky_state(&input);
        assert!(state.f1 > 1.0, "{}", state.f1);
        let sky = SkyLight::from_perez(dni, input.ghi_wm2, dhi, zenith, &state);
        let rows = RowSpacing {
            gcr: 0.2,
            height_m: 2.0,
            pitch_m: 10.0,
        };
        let views = FaceViews::new(face.tilt_deg, Some(rows));
        let got = face_light(
            face,
            at(zenith, sun_azimuth),
            sky,
            &views,
            GROUND,
            DirectLightModel::Linear,
        );
        let tan_phi = solar_projection_tangent(zenith, sun_azimuth, face.azimuth_deg);
        let unshaded = unshaded_ground_fraction(
            face.tilt_deg,
            tan_phi.atan() * RAD_TO_DEG,
            rows,
            Span::WHOLE,
        );
        let gain = interreflection_gain(views.ground_sky, GROUND.albedo, GROUND.rear_reflectance);
        let ceiling = GROUND.albedo * unshaded * input.ghi_wm2 * gain * views.ground;
        assert!(got.ground_wm2 > 0.0);
        assert!(
            close(got.ground_wm2, ceiling),
            "{} {}",
            got.ground_wm2,
            ceiling
        );
    }

    /// The ground's view of the sky sums over the rows out to 5 degrees of the horizon, as pvlib's
    /// does, for every layout that asks for no more than the bound, and over the bound's rows for
    /// one that asks for more. Rows 7 mm apart ask for 4,203 rows, and the sum cut at 100 stays
    /// within 0.002 of the full one at the default array's width and height
    #[test]
    fn the_ground_sky_sum_runs_to_the_horizon_floor_and_no_further_than_the_bound() {
        let layout = |pitch_m: f64| RowSpacing {
            gcr: 3.524 / pitch_m,
            height_m: 2.5,
            pitch_m,
        };
        // the rows to 5 degrees at 2.5 m up, from rows 9 m apart to rows 0.34 m apart
        for (pitch_m, want_rows) in [(9.0, 4), (3.0, 10), (1.134, 26), (0.5, 58), (0.34, 85)] {
            let rows = layout(pitch_m);
            assert_eq!(ground_sky_rows(rows), want_rows, "pitch {pitch_m}");
            for tilt in [0.0, 25.0, 90.0, 155.0, 180.0] {
                let full = vf_ground_sky_2d_integ(tilt, rows, want_rows, Span::WHOLE);
                assert_eq!(FaceViews::new(tilt, Some(rows)).ground_sky, full);
                assert_eq!(FaceViews::outer(tilt, rows).ground_sky, full);
            }
        }
        // 0.272 m asks for 106 rows, 0.0244 m for 1,172 and 7 mm for 4,203
        for (pitch_m, asked) in [(0.272, 106), (0.0244, 1_172), (0.0068, 4_203)] {
            let rows = layout(pitch_m);
            let floor = (rows.height_m / (rows.pitch_m * tan_deg(5.0))).ceil() as i64;
            assert_eq!(floor, asked, "pitch {pitch_m}");
            assert_eq!(
                ground_sky_rows(rows),
                GROUND_SKY_MAX_ROWS,
                "pitch {pitch_m}"
            );
            for tilt in [0.0, 25.0, 45.0, 90.0, 135.0, 155.0, 180.0] {
                let bounded = vf_ground_sky_2d_integ(tilt, rows, GROUND_SKY_MAX_ROWS, Span::WHOLE);
                assert_eq!(FaceViews::new(tilt, Some(rows)).ground_sky, bounded);
                assert_eq!(FaceViews::outer(tilt, rows).ground_sky, bounded);
                let full = vf_ground_sky_2d_integ(tilt, rows, floor, Span::WHOLE);
                assert!(
                    (bounded - full).abs() < 0.002,
                    "pitch {pitch_m}, tilt {tilt}: {bounded} against {full}"
                );
            }
        }
    }

    /// On a level axis a face's tilt in space and its tilt across the axis are the same, and the
    /// views across a sloped axis are `new`'s with a row ahead and `outer`'s without. With no turn
    /// across the axis the rows lie in one plane and hide nothing, so a face with a row ahead sees
    /// all of the horizon band and the open half of the sky and of the ground at its tilt in space,
    /// to the 0.0002 to 0.0006 that the 2D factor at a flat row is short of 1
    #[test]
    fn the_views_across_a_sloped_axis_reduce_to_the_level_views_and_to_the_open_ones() {
        let alike = |got: FaceViews, want: FaceViews, label: &str| {
            assert_eq!(got.rows, want.rows, "{label}");
            assert_eq!(got.row_ahead, want.row_ahead, "{label}");
            let (glass, plain) = (
                got.glass.expect("glass by default"),
                want.glass.expect("glass by default"),
            );
            for (name, got, want) in [
                ("sky", got.sky, want.sky),
                ("ground", got.ground, want.ground),
                ("ground sky", got.ground_sky, want.ground_sky),
                ("horizon", got.horizon, want.horizon),
                ("sky through", glass.sky, plain.sky),
                ("ground through", glass.ground, plain.ground),
                ("band through", glass.horizon, plain.horizon),
                ("sky mirrored", glass.mirrored.sky, plain.mirrored.sky),
                (
                    "ground mirrored",
                    glass.mirrored.ground,
                    plain.mirrored.ground,
                ),
                (
                    "sky mirrored through",
                    glass.mirrored.sky_through,
                    plain.mirrored.sky_through,
                ),
                (
                    "ground mirrored through",
                    glass.mirrored.ground_through,
                    plain.mirrored.ground_through,
                ),
            ] {
                assert!(
                    (got - want).abs() < 1e-12,
                    "{label}, {name}: {got} against {want}"
                );
            }
        };
        for pitch_m in [5.0, 9.0] {
            let rows = RowSpacing {
                gcr: 3.524 / pitch_m,
                height_m: 2.5,
                pitch_m,
            };
            for tilt in [0.0, 20.0, 55.0, 90.0, 130.0, 160.0, 180.0] {
                let label = format!("pitch {pitch_m}, tilt {tilt}");
                alike(
                    FaceViews::sloped(tilt, tilt, 0.0, rows),
                    FaceViews::new(tilt, Some(rows)),
                    &label,
                );
                alike(
                    FaceViews::sloped_outer(tilt, tilt, rows),
                    FaceViews::outer(tilt, rows),
                    &label,
                );
            }
            // no turn is a front lying flat across the axis and a back lying face down
            for (tilt, across_tilt) in [(20.0, 0.0), (160.0, 180.0)] {
                let views = FaceViews::sloped(tilt, across_tilt, 20.0, rows);
                let (sky, ground) = ((1.0 + cos_deg(tilt)) / 2.0, (1.0 - cos_deg(tilt)) / 2.0);
                assert!(
                    (views.sky - sky).abs() < 1e-3,
                    "pitch {pitch_m}, tilt {tilt}: sky {} against {sky}",
                    views.sky
                );
                assert!(
                    (views.ground - ground).abs() < 1e-3,
                    "pitch {pitch_m}, tilt {tilt}: ground {} against {ground}",
                    views.ground
                );
                assert!(
                    (views.horizon - 1.0).abs() < 1e-12,
                    "pitch {pitch_m}, tilt {tilt}: horizon {} against 1",
                    views.horizon
                );
            }
        }
    }

    /// Tilt, ground cover ratio, then views of a face between rows: sky and ground through the
    /// glass, then sky and ground mirrored in the row ahead, as they arrive and through the glass.
    /// Traced from 200 points up the face, ray by ray against 13 rows, at 8,000 angles across them
    #[rustfmt::skip]
    const ROW_VIEWS: [[f64; 8]; 13] = [
        [90.0, 0.2, 0.4282498723, 0.4282498723, 0.0007942654, 0.0007942654, 0.0007594479, 0.0007594479],
        [90.0, 0.343, 0.3947252329, 0.3947252329, 0.0013331825, 0.0013331825, 0.0012733671, 0.0012733671],
        [90.0, 0.6, 0.3402021407, 0.3402021407, 0.0021978187, 0.0021978187, 0.0020926400, 0.0020926400],
        [25.0, 0.39, 0.8955046633, 0.0237036823, 0.0000000000, 0.0047545392, 0.0000000000, 0.0040221364],
        [155.0, 0.39, 0.0237036823, 0.8955046633, 0.0047545392, 0.0000000000, 0.0040221364, 0.0000000000],
        [60.0, 0.2, 0.6838605975, 0.1967199169, 0.0000000000, 0.0028588769, 0.0000000000, 0.0026940178],
        [120.0, 0.2, 0.1967199169, 0.6838605975, 0.0028588769, 0.0000000000, 0.0026940178, 0.0000000000],
        [60.0, 0.4, 0.6359723648, 0.1699482023, 0.0000000000, 0.0057349385, 0.0000000000, 0.0054046562],
        [120.0, 0.4, 0.1699482023, 0.6359723648, 0.0057349385, 0.0000000000, 0.0054046562, 0.0000000000],
        [75.0, 0.5, 0.4816813163, 0.2514449929, 0.0000000000, 0.0056568824, 0.0000000000, 0.0053774505],
        [105.0, 0.5, 0.2514449929, 0.4816813163, 0.0056568824, 0.0000000000, 0.0053774505, 0.0000000000],
        [5.0, 0.4, 0.9535369418, 0.0003236100, 0.0000000000, 0.0010767856, 0.0000000000, 0.0004319310],
        [175.0, 0.4, 0.0003236100, 0.9535369418, 0.0010767856, 0.0000000000, 0.0004319310, 0.0000000000],
    ];

    /// The views through the glass of a face between rows, and of what the row ahead mirrors into
    /// it, are what rays traced one by one find, to 1e-5
    #[test]
    fn the_glass_views_between_rows_are_what_rays_traced_one_by_one_find() {
        for [tilt, gcr, sky, ground, mirrored_sky, mirrored_ground, sky_through, ground_through] in
            ROW_VIEWS
        {
            let rows = RowSpacing {
                gcr,
                height_m: 2.0,
                pitch_m: 2.0 / gcr,
            };
            let glass = FaceViews::new(tilt, Some(rows))
                .glass
                .expect("glass by default");
            for (name, got, want) in [
                ("sky", glass.sky, sky),
                ("ground", glass.ground, ground),
                ("sky mirrored", glass.mirrored.sky, mirrored_sky),
                ("ground mirrored", glass.mirrored.ground, mirrored_ground),
                (
                    "sky mirrored through",
                    glass.mirrored.sky_through,
                    sky_through,
                ),
                (
                    "ground mirrored through",
                    glass.mirrored.ground_through,
                    ground_through,
                ),
            ] {
                assert!(
                    (got - want).abs() < 1e-5,
                    "tilt {tilt}, gcr {gcr}, {name}: {got} against the rays' {want}"
                );
            }
        }
    }

    /// Tilt, ground cover ratio, the sun's angle across the rows from straight up toward the side
    /// the face looks to, and the share of the face its image in the row ahead lights, traced
    const DIRECT_SHARE: [(f64, f64, f64, f64); 18] = [
        (90.0, 0.343, -80.0, 0.485925),
        (90.0, 0.343, -85.0, 0.255070),
        (90.0, 0.343, -60.0, 0.000000),
        (90.0, 0.6, -70.0, 0.393385),
        (90.0, 0.2, -80.0, 0.118365),
        (90.0, 0.343, 50.0, 0.000000),
        (155.0, 0.5, 40.0, 1.000000),
        (155.0, 0.5, 32.0, 0.488935),
        (155.0, 0.5, 50.0, 0.000000),
        (155.0, 0.39, 40.0, 1.000000),
        (155.0, 0.22, 42.0, 0.594005),
        (155.0, 0.5, 80.0, 0.000000),
        (120.0, 0.4, -30.0, 1.000000),
        (120.0, 0.4, -24.0, 0.676990),
        (120.0, 0.4, -38.0, 0.624740),
        (105.0, 0.5, -60.0, 1.000000),
        (105.0, 0.5, -68.0, 0.474405),
        (60.0, 0.4, -60.0, 0.000000),
    ];

    /// The share of a face the sun's image in the row ahead lights is what rays traced one by one
    /// find, to 1e-5. Rows that overlap, a level face and a sun edge-on give a share from 0 to 1
    #[test]
    fn the_suns_image_in_the_row_ahead_lights_what_rays_traced_one_by_one_find() {
        for (tilt, gcr, sun, want) in DIRECT_SHARE {
            let got = mirrored_sun_share(tilt, sun, gcr);
            assert!(
                (got - want).abs() < 1e-5,
                "tilt {tilt}, gcr {gcr}, sun {sun}: {got} against the rays' {want}"
            );
        }
        for tilt in [0.0, 1e-9, 30.0, 90.0, 150.0, 180.0] {
            for gcr in [0.3, 1.0, 2.5] {
                for sun in [
                    -90.0,
                    -89.999999,
                    0.0,
                    90.0,
                    tilt - 90.0,
                    tilt + 90.0,
                    180.0,
                ] {
                    let got = mirrored_sun_share(tilt, sun, gcr);
                    assert!(
                        (0.0..=1.0).contains(&got),
                        "tilt {tilt}, gcr {gcr}, sun {sun}: {got}"
                    );
                }
            }
        }
    }

    /// (the face's tilt across the axis, the axis tilt, ground cover ratio, the share of the
    /// horizon band the face sees): rays along the horizon from 241 points up a face, at 5,760
    /// azimuths, against 40 rows either side, each ray weighted by the cosine between it and the
    /// face's normal
    #[rustfmt::skip]
    const HORIZON_RAYS: [(f64, f64, f64, f64); 8] = [
        (55.0, 20.0, 0.39155555555555555, 0.60630),  // front, axis 20, turn 55, pitch 9 m
        (30.0, 20.0, 0.39155555555555555, 0.75151),  // front, axis 20, turn 30, pitch 9 m
        (15.0, 20.0, 0.7048, 0.77744),               // front, axis 20, turn 15, pitch 5 m
        (125.0, 20.0, 0.7048, 0.42796),              // back, axis 20, turn 55, pitch 5 m
        (135.0, 10.0, 0.39155555555555555, 0.44588), // back, axis 10, turn 45, pitch 9 m
        (30.0, 5.0, 0.7048, 0.21568),                // front, axis 5, turn 30, pitch 5 m
        (60.0, 35.0, 0.9273684210526316, 0.48304),   // front, axis 35, turn 60, pitch 3.8 m
        (140.0, -15.0, 0.5873333333333334, 0.47080), // back, axis -15, turn 40, pitch 6 m
    ];

    /// The share of the horizon band a face on a sloped axis sees past the row ahead is what rays
    /// along the horizon find, to 1e-4. A level axis hides all of the band, and rows with no turn
    /// hide none of it
    #[test]
    fn the_horizon_band_past_the_row_ahead_on_a_sloped_axis_is_what_rays_along_the_horizon_find() {
        let seen = |across_tilt_deg: f64, axis_tilt_deg: f64, gcr: f64| {
            // the face's tilt in space, which the band's share doesn't read
            let tilt_deg = (cos_deg(across_tilt_deg) * cos_deg(axis_tilt_deg)).acos() * RAD_TO_DEG;
            let rows = RowSpacing {
                gcr,
                height_m: 2.5,
                pitch_m: 3.524 / gcr,
            };
            FaceViews::sloped(tilt_deg, across_tilt_deg, axis_tilt_deg, rows).horizon
        };
        for (across_tilt_deg, axis_tilt_deg, gcr, want) in HORIZON_RAYS {
            let got = seen(across_tilt_deg, axis_tilt_deg, gcr);
            assert!(
                (got - want).abs() < 1e-4,
                "across {across_tilt_deg}, axis {axis_tilt_deg}, gcr {gcr}: {got} against the rays' {want}"
            );
        }
        for across_tilt_deg in [20.0, 55.0, 90.0, 130.0] {
            assert_eq!(
                seen(across_tilt_deg, 0.0, 0.7048),
                0.0,
                "across {across_tilt_deg}"
            );
        }
        for axis_tilt_deg in [5.0, 20.0, -20.0] {
            for across_tilt_deg in [0.0, 180.0] {
                let got = seen(across_tilt_deg, axis_tilt_deg, 0.7048);
                assert!(
                    (got - 1.0).abs() < 1e-12,
                    "axis {axis_tilt_deg}, across {across_tilt_deg}: {got}"
                );
            }
        }
    }

    /// The sun's light the rows' glass mirrors down onto the ground, traced in space through 2
    /// million points up the side the sun is on against 30 rows either way: the face's tilt in space
    /// and across the rows, the sun's angle across them, its zenith, the cosine at which it meets
    /// the front, the ground cover ratio and the share per unit of light square on to the sun and of
    /// ground
    #[rustfmt::skip]
    const SUN_TO_GROUND_RAYS: [[f64; 7]; 11] = [
        // vertical, the sun in front
        [90.0, 90.0, 51.0434205994, 55.0, 0.709406479916, 0.343, 0.007365237],
        // fixed at 25, the sun behind the row
        [25.0, 25.0, -80.0, 80.0, -0.258819045103, 0.392, 0.021016842],
        // a tracker turned past the sun
        [55.0, 55.0, 5.0383687733, 10.0, 0.635984651325, 0.202, 0.004707557],
        // a tracker at its stop, the sun near edge-on
        [60.0, 60.0, -20.0, 20.0, 0.173648177667, 0.202, 0.011929774],
        // an axis sloped 20 degrees
        [43.958207, 40.0, -41.7632974177, 40.0, 0.13825835481, 0.39, 0.022683408],
        // an axis sloped 20 degrees, the sun under the rows' plane, part of the lit side shaded
        [27.99089072, 20.0, -108.424617646, 72.0, -0.065121411275, 0.8, 0.021869785],
        // part of the lit side shaded and part of its rays meeting the row ahead
        [90.0, 90.0, -74.2706459704, 78.0, -0.738217365146, 0.39, 0.003650210],
        // part of the rays meeting the row ahead
        [60.0, 60.0, 18.8262489905, 27.0, 0.708583539859, 0.6, 0.005531787],
        // an axis sloped 20 degrees, shade and rays meeting the row ahead
        [90.0, 90.0, -74.1467543913, 65.0, -0.453153893518, 0.39, 0.006034341],
        // every ray rises
        [25.0, 25.0, 40.0, 40.0, 0.965925826289, 0.392, 0.0],
        // every ray meets the row ahead
        [90.0, 90.0, 85.0, 85.0, 0.996194698092, 0.9, 0.0],
    ];

    /// The even sky the rows' glass mirrors down onto the ground, both sides of a row, per unit of
    /// even sky and of ground: the tilt across the rows, the ground cover ratio and the share, traced
    /// in space from 600 points up each side at 4,000 angles across the rows and 48 along them
    const SKY_TO_GROUND_RAYS: [(f64, f64, f64); 6] = [
        (90.0, 0.343, 0.020394494),
        (25.0, 0.392, 0.008517452),
        (60.0, 0.2, 0.009585623),
        (120.0, 0.5, 0.022176663),
        (5.0, 0.4, 0.000835307),
        (90.0, 0.8, 0.040154410),
    ];

    /// The sun's light the rows' glass sends to the ground is what rays traced one by one find, to
    /// 1e-7, about the error of the rays' own spacing
    #[test]
    fn the_rows_glass_sends_the_sun_to_the_ground_as_rays_traced_one_by_one_do() {
        for [tilt, across_tilt, sun_across, zenith, cos_aoi, gcr, want] in SUN_TO_GROUND_RAYS {
            let across = AcrossAxis {
                tilt_deg: across_tilt,
                sun_deg: sun_across,
            };
            let got = sun_mirrored_to_ground(cos_aoi, tilt, across, zenith, gcr);
            assert!(
                (got - want).abs() < 1e-7,
                "tilt {tilt}, across {across_tilt}, sun {sun_across}, gcr {gcr}: {got} against the rays' {want}"
            );
        }
    }

    /// The even sky the rows' glass sends to the ground is what rays traced one by one find, to
    /// 1e-6, about the error of the rays' own spacing
    #[test]
    fn the_rows_glass_sends_the_sky_to_the_ground_as_rays_traced_one_by_one_do() {
        for (tilt, gcr, want) in SKY_TO_GROUND_RAYS {
            let got = sky_mirrored_to_ground(tilt, gcr);
            assert!(
                (got - want).abs() < 1e-6,
                "tilt {tilt}, gcr {gcr}: {got} against the rays' {want}"
            );
        }
    }

    /// Rows that overlap, a level face, an upright one and a sun edge-on to the face send the ground
    /// a finite share, none below zero and none past what the rows receive
    #[test]
    fn the_rows_never_send_the_ground_more_than_they_receive() {
        for tilt in [0.0, 1e-9, 30.0, 90.0, 150.0, 180.0] {
            for gcr in [0.3, 1.0, 2.5] {
                // what the two sides see of the sky between them, per unit of ground
                let seen = gcr
                    * (vf_row_sky_2d_integ(tilt, gcr, Span::WHOLE)
                        + vf_row_sky_2d_integ(180.0 - tilt, gcr, Span::WHOLE));
                let sky = sky_mirrored_to_ground(tilt, gcr);
                assert!(
                    (0.0..=seen).contains(&sky),
                    "tilt {tilt}, gcr {gcr}: {sky} of {seen}"
                );
                for sun in [
                    -90.0,
                    -89.999999,
                    -45.0,
                    0.0,
                    60.0,
                    90.0,
                    tilt - 90.0,
                    tilt + 90.0,
                    120.0,
                ] {
                    let across = AcrossAxis {
                        tilt_deg: tilt,
                        sun_deg: sun,
                    };
                    let cos_aoi = cos_deg(tilt - sun);
                    let zenith = sun.abs().min(89.0);
                    let got = sun_mirrored_to_ground(cos_aoi, tilt, across, zenith, gcr);
                    assert!(
                        (0.0..=gcr * cos_aoi.abs()).contains(&got),
                        "tilt {tilt}, gcr {gcr}, sun {sun}: {got}"
                    );
                }
            }
        }
    }

    /// (the face's tilt across the axis, the axis tilt, ground cover ratio, the mean modifier of the
    /// horizon band past the row ahead, how far under it the modifier may read): rays along the
    /// horizon from 200 points up a face at 5,760 azimuths, against 40 rows either side, each
    /// weighted by its cosine with the face's normal
    #[rustfmt::skip]
    const BAND_MODIFIER_RAYS: [(f64, f64, f64, f64, f64); 5] = [
        (30.0, 5.0, 0.39155555555555555, 0.80721, 0.025),  // front, axis 5, turn 30, pitch 9 m
        (55.0, 20.0, 0.39155555555555555, 0.94315, 0.002), // front, axis 20, turn 55, pitch 9 m
        (125.0, 20.0, 0.7048, 0.92483, 0.005),             // back, axis 20, turn 55, pitch 5 m
        (135.0, 10.0, 0.39155555555555555, 0.90165, 0.006), // back, axis 10, turn 45, pitch 9 m
        (30.0, 5.0, 0.7048, 0.77519, 0.06),                // front, axis 5, turn 30, pitch 5 m
    ];

    /// The band's modifier past the row ahead takes the hidden directions as the ones nearest
    /// straight ahead, which reads low against rays, most where rows stand close on a gentle slope:
    /// the face looks a little off straight across the axis there, so the rows hide more on one
    /// side of it than the other
    #[test]
    fn the_glass_keeps_of_the_band_past_the_row_ahead_nearly_what_rays_along_the_horizon_find() {
        for (across_tilt_deg, axis_tilt_deg, gcr, want, low) in BAND_MODIFIER_RAYS {
            let tilt_deg = (cos_deg(across_tilt_deg) * cos_deg(axis_tilt_deg)).acos() * RAD_TO_DEG;
            let rows = RowSpacing {
                gcr,
                height_m: 2.5,
                pitch_m: 3.524 / gcr,
            };
            let got = FaceViews::sloped(tilt_deg, across_tilt_deg, axis_tilt_deg, rows)
                .glass
                .expect("glass by default")
                .horizon;
            assert!(
                (want - low..=want).contains(&got),
                "across {across_tilt_deg}, axis {axis_tilt_deg}, gcr {gcr}: {got} against the rays' {want}"
            );
        }
    }
}
