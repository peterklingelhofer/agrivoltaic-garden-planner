//! A dual-axis array's panels where they stand on their grid.
//!
//! Every panel of a dual-axis array takes the same pose each hour and is the same rectangle, so in
//! any panel's own plane each neighbor is a copy of it moved by a step of the grid that the rows and
//! the module columns make. The rows' model (`sheds.rs`) reads neighbors as rows that never end,
//! which a dual-axis panel facing along or across its rows has nowhere. Here they're the panels
//! the array has:
//!
//! - the beam: each neighbor in front of a face casts its own rectangle on the face's plane along
//!   the sun, and the shaded share is the area of their union, exactly
//! - the sky, the horizon band and the ground each face sees past its neighbors. Each point's view is
//!   cut into slices through the face's normal, and a neighbor blocks one stretch of each slice,
//!   which is exact in the angle off the normal. The horizon band sits at the point's own height,
//!   where every neighbor in front is a level segment, so its share is exact
//! - the ground, lit and seeing the sky between the panels of a lattice that never ends, as the rows'
//!   model has its ground
//!
//! Through the modules' glass (`glass.rs`), each face's sky and ground past its neighbors are
//! weighted by the angle along each slice, and the neighbors' glass mirrors sky and ground into it.
//!
//! Panels with the same neighbors form a class, and the array's light is the mean over the classes
//! weighted by the panels each stands for. A small array has a class for every panel, and a large
//! one for a sample of them. The views depend on the pose alone, whatever the hour, so they're kept
//! on a table of poses, filled for the cells the year visits and read between its nodes

use crate::geometry::{PvArray, SurfaceOrientation};
use crate::math::{clamp, cos_deg, normalize_degrees, sin_deg, tan_deg};
use crate::pv::glass::{slice, ModuleCover, K, R, RK};
use crate::pv::sheds::{
    exposed_face_light, incidence_cosine, martinez_factor, open_glass, DirectLightModel, Face,
    FaceExposure, FaceGlass, GlassViews, Ground, Mirrored, SkyLight, Sun, SHADE_NOISE_FLOOR,
};

type Vec3 = [f64; 3];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The most classes an array is cut into. Every panel of an array of up to this many is its own
/// class and sees every other panel. A larger array is read from some of its panels (`stations`),
/// which see their neighbors out to `REACH_M`. Against every panel, New Brunswick's year of AC from
/// arrays of 129 to 1,000 panels is within 0.1% that way, and within 0.2% with rows 3 to 4 m apart, in
/// 0.1 to 1.3 s in the page's build where every panel of 10 rows of 50 takes 7.5 s
const CLASS_CAP: usize = 128;

const CLASS_WORDS: usize = CLASS_CAP / 64;

/// How many times further in from an end of the array each panel that's looked at stands than the
/// one before it
const STATION_GROWTH: usize = 3;

/// How far the panels of an array past the cap see, and the most grid steps that takes, which keeps
/// `stations` to 11 classes a side. A panel further off than this hides next to nothing: seeing 90 m
/// moves a year of the largest arrays by under 0.03%
const REACH_M: f64 = 60.0;
const REACH_MAX_STEPS: f64 = 64.0;

/// How far such an array's slices of sky and ground read their neighbors. The beam and the horizon
/// band read them out to `REACH_M`, since a low sun and the horizon meet the far ones first
const SLICE_REACH_M: f64 = 20.0;

/// A set of classes, one bit each
type ClassSet = [u64; CLASS_WORDS];

fn holds(set: &ClassSet, class: usize) -> bool {
    (set[class >> 6] >> (class & 63)) & 1 == 1
}

/// The pose table's step in tilt and in the facing azimuth off the rows, degrees. Read between
/// nodes this far apart, a year's light is within 0.02% of views cast at every hour's own pose on
/// the front and 0.08% on the back, on the planner's default array and RAREC's rows. 15 degrees
/// misses by 0.2% on the back
const TABLE_STEP_DEG: f64 = 10.0;

/// Nodes from level to upright, and round the facing azimuth
const TILT_NODES: usize = 10;
const AZIMUTH_NODES: usize = 36;

/// Slices of each point's view, through the face's normal. Each is exact in the angle off the
/// normal, and only the azimuth about it is sampled. The slices turn from point to point by the
/// golden ratio of a slice, so what one point's slices miss of a neighbor another's catch: against
/// 1,024 slices a point, no view at any node a year visits is out by more than 0.0007, the mean by
/// 0.00007, where 16 slices that don't turn miss by up to 0.006
const SLICES: usize = 32;

/// The golden ratio's fractional part, the turn of each point's slices from the last point's
const GOLDEN_TURN: f64 = 0.618_033_988_749_894_9;

/// Gauss-Legendre points along each side of a panel that its views are read from. A year from 6 by
/// 6 is within 0.03% of a grid of 32 by 32 points on either face
const FACE_POINTS: usize = 6;

/// Points along a panel's horizontal edge that the horizon band's share is read from
const HORIZON_POINTS: usize = 16;

/// The ground's sky view under the lattice: points across and along one cell of it, and slices of
/// the sky through the vertical from each. A year from these is within 0.01% of 4 times as many
/// points and 8 times as many slices
const GROUND_POINTS_ACROSS: usize = 8;
const GROUND_POINTS_ALONG: usize = 2;
const GROUND_SLICES: usize = 32;

/// The elevation below which the ground's slices of sky stop and count as open. The far panels of
/// a lattice that never ends would hide most of that sky, so the floor reads the ground's sky a
/// little high: against a floor of 1 degree, the year's back light is 0.02% high at 2 degrees and
/// 0.14% at 5, on the default array and RAREC's rows. pvlib, and the rows' model with it, sums the
/// sky seen between the rows out to the one whose top stands 5 degrees up and counts none past it,
/// within 0.001 of rows that never end
const GROUND_SKY_FLOOR_DEG: f64 = 2.0;

/// The most rows and module columns either way of a ground point that its slices of sky read, as
/// `GROUND_SKY_MAX_ROWS` bounds the rows' model. Out to the floor that's about 115 m on the default
/// array, 13 rows and 101 columns, so only columns under about 0.45 m reach it. One row of the
/// default array cut into 100 columns reads 0.003% more AC for it, into 400 0.07%, into 2,000 of
/// 7 mm 0.47% and into 8,000 0.8%, where a year without the bound took 2 to 9 s
const GROUND_SKY_MAX_STEPS: i32 = 256;

/// Samples of each piece of a lattice cell's sweep for the share of the ground in the sun. The
/// covered length of each line is a straight line between the pieces' ends, bar the kinks where two
/// shadows start to overlap
const UNSHADED_SAMPLES: usize = 16;

/// Offsets nearer a face's plane than this lie in it, and nothing in the plane blocks the face
const IN_PLANE_M: f64 = 1e-9;

/// No offset at this step of the reach: the panel itself, or one a nearer neighbor always hides
const NO_OFFSET: u32 = u32::MAX;

/// A sun so low that one panel's shadow crosses more rows than this leaves no ground in the sun.
/// At a 9 m pitch that's a sun under a hundredth of a degree up
const MOST_SHADOW_ROWS: f64 = 4096.0;

/// The grid the panels stand on, in east, north and up
#[derive(Debug, Clone, Copy)]
struct Lattice {
    /// The way the rows step, a unit vector
    across: [f64; 2],
    /// The way the module columns step along a row
    along: [f64; 2],
    pitch_m: f64,
    column_m: f64,
    /// The collector's width up its slope
    width_m: f64,
    /// Where every panel's center stands, on the row line at the clearance
    height_m: f64,
    row_azimuth_deg: f64,
}

impl Lattice {
    /// Where the panel `rows` rows and `columns` columns on from another stands, from that one
    fn offset(&self, rows: i32, columns: i32) -> Vec3 {
        let (a, b) = (
            f64::from(rows) * self.pitch_m,
            f64::from(columns) * self.column_m,
        );
        [
            a * self.across[0] + b * self.along[0],
            a * self.across[1] + b * self.along[1],
            0.0,
        ]
    }
}

/// A face's own axes: along its horizontal edge, up its slope and out of it
#[derive(Debug, Clone, Copy)]
struct Axes {
    edge: Vec3,
    up: Vec3,
    normal: Vec3,
}

impl Axes {
    /// The front of a panel tilted `tilt_deg` and facing `facing_deg`, as `panel_snapshot` lays a
    /// dual-axis column: its horizontal edge a quarter turn counterclockwise from the way it faces,
    /// its slope rising away from the way it faces
    fn front(tilt_deg: f64, facing_deg: f64) -> Self {
        let (fx, fy) = (sin_deg(facing_deg), cos_deg(facing_deg));
        let (st, ct) = (sin_deg(tilt_deg), cos_deg(tilt_deg));
        Self {
            edge: [-fy, fx, 0.0],
            up: [-fx * ct, -fy * ct, st],
            normal: [fx * st, fy * st, ct],
        }
    }

    /// The same plate seen from behind, its slope rising the same way
    fn back(self) -> Self {
        let flip = |v: Vec3| [-v[0], -v[1], -v[2]];
        Self {
            edge: flip(self.edge),
            up: self.up,
            normal: flip(self.normal),
        }
    }
}

/// Panels with the same neighbors: the offsets they have, rows before and after them and columns
/// before and after them, within reach
#[derive(Debug, Clone, Copy)]
struct Class {
    rows_before: i32,
    rows_after: i32,
    columns_before: i32,
    columns_after: i32,
    /// The share of the array's panels in the class
    weight: f64,
}

impl Class {
    fn has(&self, rows: i32, columns: i32) -> bool {
        -self.rows_before <= rows
            && rows <= self.rows_after
            && -self.columns_before <= columns
            && columns <= self.columns_after
    }
}

/// The positions along one side of an array past the cap that are looked at, each with how many of
/// the side's positions it stands for: from either end the first, the second and then each
/// `STATION_GROWTH` times further in, and the middle one.
///
/// What the neighbors take changes from the end inward about as one over the distance to it, so a
/// position between two of these is read between them on that scale, off both ends at once
fn stations(count: usize) -> Vec<(usize, f64)> {
    let last = count - 1;
    let mut at = vec![0, count / 2, last];
    let mut step = 1;
    while 2 * step < last {
        at.extend([step, last - step]);
        step *= STATION_GROWTH;
    }
    at.sort_unstable();
    at.dedup();
    if at.len() == 1 {
        return vec![(0, 1.0)];
    }
    let scale = |i: usize| 1.0 / (last - i + 1) as f64 - 1.0 / (i + 1) as f64;
    let mut stands_for = vec![0.0; at.len()];
    let mut left = 0;
    for i in 0..count {
        while left + 2 < at.len() && at[left + 1] <= i {
            left += 1;
        }
        let (from, to) = (scale(at[left]), scale(at[left + 1]));
        let part = (scale(i) - from) / (to - from);
        stands_for[left] += 1.0 - part;
        stands_for[left + 1] += part;
    }
    at.into_iter().zip(stands_for).collect()
}

/// The grid steps of `step_m` that reach `length_m`
fn steps_within(length_m: f64, step_m: f64) -> i32 {
    (length_m / step_m).ceil().min(REACH_MAX_STEPS) as i32
}

/// The places along one side of the array: how many lie before and after each within reach, and how
/// many of the side's positions it stands for. With `every` they're all looked at and see to both
/// ends
fn places(count: usize, step_m: f64, every: bool) -> Vec<((i32, i32), f64)> {
    let (positions, reach) = if every {
        ((0..count).map(|at| (at, 1.0)).collect(), i32::MAX)
    } else {
        (stations(count), steps_within(REACH_M, step_m))
    };
    let seen = |steps: usize| i32::try_from(steps).unwrap_or(i32::MAX).min(reach);
    let mut out: Vec<((i32, i32), f64)> = Vec::new();
    for (at, stands_for) in positions {
        let key = (seen(at), seen(count - 1 - at));
        match out.iter_mut().find(|(other, _)| *other == key) {
            Some(place) => place.1 += stands_for,
            None => out.push((key, stands_for)),
        }
    }
    out
}

/// Every pairing of the places along the rows with the places along the columns
fn classes_of(
    rows: &[((i32, i32), f64)],
    columns: &[((i32, i32), f64)],
    panels: f64,
) -> Vec<Class> {
    rows.iter()
        .flat_map(|&((rows_before, rows_after), in_rows)| {
            columns.iter().map(
                move |&((columns_before, columns_after), in_columns)| Class {
                    rows_before,
                    rows_after,
                    columns_before,
                    columns_after,
                    weight: in_rows * in_columns / panels,
                },
            )
        })
        .collect()
}

fn gcd(a: i32, b: i32) -> i32 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A neighbor's offset in grid steps, and the classes that have it
#[derive(Debug, Clone, Copy)]
struct Offset {
    rows: i32,
    columns: i32,
    classes: ClassSet,
}

/// Gauss-Legendre nodes on [0, 1] and their weights, which sum to 1, by Newton's method on the
/// Legendre polynomial of degree `n`
pub(crate) fn gauss_legendre(n: usize) -> Vec<(f64, f64)> {
    let degree = n as f64;
    (0..n)
        .map(|i| {
            let mut x = (std::f64::consts::PI * (i as f64 + 0.75) / (degree + 0.5)).cos();
            let mut slope = 1.0;
            for _ in 0..100 {
                // the polynomial and the one before it, by the three-term recurrence
                let (mut before, mut value) = (1.0, x);
                for k in 2..=n {
                    let k = k as f64;
                    let next = ((2.0 * k - 1.0) * x * value - (k - 1.0) * before) / k;
                    before = value;
                    value = next;
                }
                slope = degree * (x * value - before) / (x * x - 1.0);
                let step = value / slope;
                x -= step;
                if step.abs() < 1e-15 {
                    break;
                }
            }
            (0.5 * (1.0 - x), 1.0 / ((1.0 - x * x) * slope * slope))
        })
        .collect()
}

/// A neighbor in front of a face, where the horizon band reads it
#[derive(Debug, Clone, Copy)]
struct InFront {
    /// Which offset it is
    offset: usize,
    /// Along the face's edge
    edge_m: f64,
    /// Horizontally along the way the face looks
    ahead_m: f64,
}

/// sin^2 of the angle off the normal of the direction through a point `r` from the normal's foot on
/// the plane a unit out, which is the cosine-weighted measure of the view out to that direction
fn off_normal(r: f64) -> f64 {
    let r2 = r * r;
    r2 / (1.0 + r2)
}

/// The total length of the union of spans sorted by their starts, and the part of it inside
/// `[low, high]`
fn union_length(spans: impl IntoIterator<Item = (f64, f64)>, low: f64, high: f64) -> (f64, f64) {
    let (mut all, mut inside) = (0.0, 0.0);
    let (mut start, mut end) = (f64::NAN, f64::NAN);
    let mut close = |start: f64, end: f64| {
        all += end - start;
        inside += (end.min(high) - start.max(low)).max(0.0);
    };
    for (a, b) in spans {
        if start.is_nan() {
            (start, end) = (a, b);
        } else if a <= end {
            end = end.max(b);
        } else {
            close(start, end);
            (start, end) = (a, b);
        }
    }
    if !start.is_nan() {
        close(start, end);
    }
    (all, inside)
}

/// Adds the stretch from `low` to `high` to `covered`, stretches apart from each other and sorted
fn cover(covered: &mut Vec<(f64, f64)>, mut low: f64, mut high: f64) {
    let first = covered.partition_point(|span| span.1 < low);
    let mut last = first;
    while last < covered.len() && covered[last].0 <= high {
        low = low.min(covered[last].0);
        high = high.max(covered[last].1);
        last += 1;
    }
    covered.splice(first..last, std::iter::once((low, high)));
}

/// How far a slice runs from `point` along the unit vector `way` before it leaves the panel, whose
/// half width and half height are `half`, all in the panel's own axes
fn to_edge(point: (f64, f64), way: (f64, f64), half: (f64, f64)) -> f64 {
    [(point.0, way.0, half.0), (point.1, way.1, half.1)]
        .into_iter()
        .filter(|&(_, step, _)| step != 0.0)
        .map(|(at, step, half)| (half * step.signum() - at) / step)
        .fold(f64::INFINITY, f64::min)
}

/// The stretch of sin^2 of the angle off the normal where a ray mirrored back past a face's own panel
/// rises. A ray at r, the tangent of that angle, comes back toward the face's plane heading
/// (r wx, r wy, -1) along its edge, up its slope and out of it, so it rises where r times `rise`,
/// which is wy times the slope's upward part, is above the upward part of the normal
fn mirrored_rises(rise: f64, normal_z: f64) -> (f64, f64) {
    if rise > 0.0 {
        let from = if normal_z > 0.0 {
            off_normal(normal_z / rise)
        } else {
            0.0
        };
        (from, 1.0)
    } else if normal_z >= 0.0 {
        (0.0, 0.0)
    } else if rise < 0.0 {
        (0.0, off_normal(normal_z / rise))
    } else {
        (0.0, 1.0)
    }
}

/// What the glass makes of one slice's hits, the sky and the ground each time: what they hide from
/// the face through its glass, then what their glass mirrors into it, as it arrives and as it goes
/// through the face's glass.
///
/// `through` are the hits' stretches weighted by what the cells keep, sorted by their starts, and
/// `through_sky` the sky's stretch weighted the same. `nearest` are the hits nearest first, each its
/// stretch and where its mirrored ray clears the face's own panel: each counts where no nearer one
/// covers it, and `mirrored_sky` is the stretch where a mirrored ray rises
fn glass_on_slice(
    through: impl Iterator<Item = (f64, f64)>,
    through_sky: (f64, f64),
    nearest: impl Iterator<Item = (f64, f64, f64)>,
    mirrored_sky: (f64, f64),
    covered: &mut Vec<(f64, f64)>,
) -> [f64; 6] {
    let (all, sky) = union_length(through, through_sky.0, through_sky.1);
    let mut seen = [sky, all - sky, 0.0, 0.0, 0.0, 0.0];
    covered.clear();
    for (low, high, clear) in nearest {
        let mut mirror = |from: f64, to: f64| {
            let from = from.max(clear);
            if to <= from {
                return;
            }
            // the whole of the stretch, and the part of it where the mirrored ray rises
            let (whole_from, whole_to) = (slice(from), slice(to));
            let (rises_from, rises_to) = (from.max(mirrored_sky.0), to.min(mirrored_sky.1));
            let (sky_r, sky_rk) = if rises_to > rises_from {
                let (a, b) = (slice(rises_from), slice(rises_to));
                (b[R] - a[R], b[RK] - a[RK])
            } else {
                (0.0, 0.0)
            };
            seen[2] += sky_r;
            seen[3] += whole_to[R] - whole_from[R] - sky_r;
            seen[4] += sky_rk;
            seen[5] += whole_to[RK] - whole_from[RK] - sky_rk;
        };
        let mut from = low;
        for &(a, b) in covered.iter() {
            if a >= high {
                break;
            }
            if b > from {
                mirror(from, a);
                from = b;
            }
        }
        mirror(from, high);
        cover(covered, low, high);
    }
    seen
}

/// One node of the pose table: what each class's neighbors hide from it and the ground's sky view
#[derive(Debug, Clone)]
struct Node {
    /// For each class: the front's sky, ground and horizon band its neighbors hide, then the back's
    hidden: Vec<[f64; 6]>,
    /// For each class, the front's six then the back's: the sky and the ground its neighbors hide
    /// from it through its glass, then the sky and the ground their glass mirrors into it, as they
    /// arrive and as they go through its glass. Empty with no glass
    glass: Vec<[f64; 12]>,
    ground_sky: f64,
}

/// One hour's light on the faces of a dual-axis array's panels, W/m2 on each face's own plane: the
/// mean over the array's panels, each face's sum held at or above zero, as it arrives at the glass
/// and as it goes through it, and the same faces with no neighbors, seeing the same ground
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLight {
    pub front_wm2: f64,
    pub front_through_wm2: f64,
    pub open_front_wm2: f64,
    pub back_wm2: f64,
    pub back_through_wm2: f64,
    pub open_back_wm2: f64,
}

/// A dual-axis array's panels on their grid, and the table of poses its year has visited
#[derive(Debug, Clone)]
pub struct PanelGrid {
    lattice: Lattice,
    classes: Vec<Class>,
    offsets: Vec<Offset>,
    /// How many rows and columns either way the offsets reach
    row_reach: i32,
    column_reach: i32,
    /// How many of those the slices of sky and ground read
    slice_rows: i32,
    slice_columns: i32,
    /// Which offset stands at each step of the reach, rows by columns, `NO_OFFSET` where none does
    index: Vec<u32>,
    /// The front's bypass-diode blocks, across and up the panel, or none where the direct light
    /// falls with the shaded area alone
    blocks: Option<(u32, u32)>,
    with_back: bool,
    points: Vec<(f64, f64)>,
    nodes: Vec<Option<Node>>,
    /// This hour's views, read off the table
    hidden: Vec<[f64; 6]>,
    /// This hour's views through the glass, read off the table, empty with no glass
    glass: Vec<[f64; 12]>,
    ground_sky: f64,
    factors: Vec<f64>,
    shaded: Vec<f64>,
}

impl PanelGrid {
    /// The grid of a dual-axis array, its front's shade costed by `front_direct` (the array's own
    /// blocks, from `DirectLightModel::for_modules`), and its back's views kept only `with_back`.
    /// None where the array has no grid to stand on: no rows, no columns, or no length to either
    pub fn new(array: &PvArray, front_direct: DirectLightModel, with_back: bool) -> Option<Self> {
        let g = &array.geometry;
        let column_m = g.row_length_m / g.modules_per_row as f64;
        let usable = |length: f64| length.is_finite() && length > 0.0;
        if g.row_count == 0
            || g.modules_per_row == 0
            || !usable(column_m)
            || !usable(g.pitch_m)
            || !usable(g.collector_width_m)
        {
            return None;
        }
        let lattice = Lattice {
            across: [cos_deg(g.row_azimuth_deg), -sin_deg(g.row_azimuth_deg)],
            along: [sin_deg(g.row_azimuth_deg), cos_deg(g.row_azimuth_deg)],
            pitch_m: g.pitch_m,
            column_m,
            width_m: g.collector_width_m,
            height_m: g.clearance_height_m,
            row_azimuth_deg: g.row_azimuth_deg,
        };
        let panels = g.row_count.saturating_mul(g.modules_per_row);
        let every = panels <= CLASS_CAP;
        let classes = classes_of(
            &places(g.row_count, g.pitch_m, every),
            &places(g.modules_per_row, column_m, every),
            panels as f64,
        );
        let slice_reach_m = (!every).then_some(SLICE_REACH_M);
        Some(Self::of_classes(
            lattice,
            classes,
            slice_reach_m,
            front_direct,
            with_back,
        ))
    }

    /// The grid as these classes of its panels see it, at most `CLASS_CAP` of them. Their slices of
    /// sky and ground read every neighbor the classes have, or those within `slice_reach_m`
    fn of_classes(
        lattice: Lattice,
        classes: Vec<Class>,
        slice_reach_m: Option<f64>,
        front_direct: DirectLightModel,
        with_back: bool,
    ) -> Self {
        let row_reach = classes.iter().map(|c| c.rows_after).max().unwrap_or(0);
        let column_reach = classes.iter().map(|c| c.columns_after).max().unwrap_or(0);
        let read = |reach: i32, step_m: f64| {
            slice_reach_m.map_or(reach, |length_m| reach.min(steps_within(length_m, step_m)))
        };
        let slice_rows = read(row_reach, lattice.pitch_m);
        let slice_columns = read(column_reach, lattice.column_m);
        let mut offsets = Vec::new();
        let mut index = Vec::new();
        for rows in -row_reach..=row_reach {
            for columns in -column_reach..=column_reach {
                // a neighbor a whole number of times further along the same step stands behind the
                // nearer one, from every point of the panel and along every ray of sun, and any
                // panel that has the further one has the nearer one too
                let mut set = [0u64; CLASS_WORDS];
                if gcd(rows, columns) == 1 {
                    for (c, class) in classes.iter().enumerate() {
                        if class.has(rows, columns) {
                            set[c >> 6] |= 1 << (c & 63);
                        }
                    }
                }
                if set.iter().any(|word| *word != 0) {
                    index.push(u32::try_from(offsets.len()).unwrap_or(NO_OFFSET));
                    offsets.push(Offset {
                        rows,
                        columns,
                        classes: set,
                    });
                } else {
                    index.push(NO_OFFSET);
                }
            }
        }
        let blocks = match front_direct {
            DirectLightModel::Martinez {
                blocks_across,
                block_rows,
            } if blocks_across > 0 && block_rows > 0 => Some((blocks_across, block_rows)),
            // no blocks costs nothing past the shaded area, as `direct_factor` has it
            _ => None,
        };
        let count = classes.len();
        Self {
            lattice,
            classes,
            offsets,
            row_reach,
            column_reach,
            slice_rows,
            slice_columns,
            index,
            blocks,
            with_back,
            points: gauss_legendre(FACE_POINTS),
            nodes: vec![None; TILT_NODES * AZIMUTH_NODES],
            hidden: vec![[0.0; 6]; count],
            glass: vec![[0.0; 12]; count],
            ground_sky: 0.0,
            factors: vec![1.0; count],
            shaded: vec![0.0; count],
        }
    }

    /// The same grid under the modules' cover, where `new` gives the coated glass
    pub fn under(mut self, cover: ModuleCover) -> Self {
        let classes = match cover {
            ModuleCover::CoatedGlass => self.classes.len(),
            ModuleCover::None => 0,
        };
        self.glass = vec![[0.0; 12]; classes];
        self.nodes.fill(None);
        self
    }

    /// One hour's light on the array's faces. The views come off the pose table and the beam's
    /// shade is cast at the hour's own sun, at the geometric zenith as the rows' model casts it
    pub fn light(
        &mut self,
        orientation: &SurfaceOrientation,
        sun: Sun,
        sky: SkyLight,
        ground: Ground,
    ) -> GridLight {
        let tilt_deg = orientation.tilt_deg;
        let front_face = Face {
            tilt_deg,
            azimuth_deg: orientation.surface_azimuth_deg,
        };
        let back_face = Face {
            tilt_deg: 180.0 - tilt_deg,
            azimuth_deg: normalize_degrees(orientation.surface_azimuth_deg + 180.0),
        };
        let front = Axes::front(tilt_deg, orientation.surface_azimuth_deg);
        let toward_sun = [
            sin_deg(sun.geometric_zenith_deg) * sin_deg(sun.azimuth_deg),
            sin_deg(sun.geometric_zenith_deg) * cos_deg(sun.azimuth_deg),
            cos_deg(sun.geometric_zenith_deg),
        ];
        self.read_table(
            tilt_deg,
            orientation.surface_azimuth_deg - self.lattice.row_azimuth_deg,
        );
        let unshaded_ground = self.unshaded_ground(&front, toward_sun);

        let (open_front_wm2, front_wm2, front_through_wm2) = self.face_means(
            front_face,
            &front,
            toward_sun,
            0,
            sun,
            sky,
            ground,
            unshaded_ground,
        );
        let (open_back_wm2, back_wm2, back_through_wm2) = if self.with_back {
            self.face_means(
                back_face,
                &front.back(),
                toward_sun,
                3,
                sun,
                sky,
                ground,
                unshaded_ground,
            )
        } else {
            (0.0, 0.0, 0.0)
        };
        GridLight {
            front_wm2,
            front_through_wm2,
            open_front_wm2,
            back_wm2,
            back_through_wm2,
            open_back_wm2,
        }
    }

    /// One face's light with no neighbors, then the mean over the classes of what arrives and of
    /// what goes through the glass. `first` is where the face's views start in each class's row of
    /// the table, and twice that where its views through the glass do. The front counts its shade
    /// through the array's blocks and the back pays the linear share, as between rows. A dual axis
    /// faces the sun or stops short of it, so its panels send the beam up and away and no neighbor
    /// catches it: the sun's image in their glass is left out
    #[allow(clippy::too_many_arguments)]
    fn face_means(
        &mut self,
        face: Face,
        axes: &Axes,
        toward_sun: Vec3,
        first: usize,
        sun: Sun,
        sky: SkyLight,
        ground: Ground,
        unshaded_ground: f64,
    ) -> (f64, f64, f64) {
        let blocks = if first == 0 { self.blocks } else { None };
        self.shade(axes, toward_sun, blocks);
        let cos_aoi = incidence_cosine(
            face.tilt_deg,
            face.azimuth_deg,
            sun.apparent_zenith_deg,
            sun.azimuth_deg,
        )
        .max(0.0);
        // the open views as `FaceViews::new` gives a face with no neighbors
        let open_sky = (1.0 + cos_deg(face.tilt_deg)) / 2.0;
        let open_ground = (1.0 - cos_deg(face.tilt_deg)) / 2.0;
        let open_views = (!self.glass.is_empty()).then(|| open_glass(face.tilt_deg));
        // the panels' glass also mirrors sun and sky down onto the ground, which is left out here:
        // that light is about 0.4% of the ground's on the default array, where the ground gives 8%
        // of a year, so the year reads about 0.04% low
        let through_glass = |views: GlassViews| FaceGlass {
            views,
            image_share: 0.0,
            image_cos: 0.0,
            sun_on_ground: 0.0,
        };
        // what arrives at the face and what goes through its glass
        let total = |exposure: FaceExposure| {
            let light = exposed_face_light(face.tilt_deg, sky, &exposure, ground);
            (light.total_wm2().max(0.0), light.through_wm2.max(0.0))
        };
        let open = total(FaceExposure {
            cos_aoi,
            shaded_fraction: 0.0,
            direct_factor: DirectLightModel::Linear.direct_factor(0.0),
            sky_view: open_sky,
            horizon_share: 1.0,
            ground_view: open_ground,
            unshaded_ground,
            ground_sky: self.ground_sky,
            glass: open_views.map(through_glass),
        });
        // the mean is the open face's light and each class's difference from it, weighted, so that
        // classes whose neighbors take nothing add exactly nothing
        let (mut taken, mut taken_through) = (0.0, 0.0);
        for (c, class) in self.classes.iter().enumerate() {
            let hidden = &self.hidden[c];
            let glass = open_views.map(|open| {
                let views = &self.glass[c][2 * first..2 * first + 6];
                through_glass(GlassViews {
                    sky: (open.sky - views[0]).max(0.0),
                    ground: (open.ground - views[1]).max(0.0),
                    // the open face's figure, though the neighbors hide the band straight ahead
                    // first: the light through the glass reads 0.04% of a year high on the default
                    // array and 0.06% at a 5 m pitch
                    horizon: open.horizon,
                    mirrored: Mirrored {
                        sky: views[2],
                        ground: views[3],
                        sky_through: views[4],
                        ground_through: views[5],
                    },
                    sky_on_ground: 0.0,
                })
            });
            let light = total(FaceExposure {
                cos_aoi,
                shaded_fraction: self.shaded[c],
                direct_factor: self.factors[c],
                sky_view: (open_sky - hidden[first]).max(0.0),
                horizon_share: (1.0 - hidden[first + 2]).max(0.0),
                ground_view: (open_ground - hidden[first + 1]).max(0.0),
                unshaded_ground,
                ground_sky: self.ground_sky,
                glass,
            });
            taken += class.weight * (open.0 - light.0);
            taken_through += class.weight * (open.1 - light.1);
        }
        (open.0, open.0 - taken, open.1 - taken_through)
    }

    /// Reads the views at a pose off the table, between its nodes, making the nodes it needs. The
    /// table holds what the neighbors hide, so a class with no neighbors in front reads exactly
    /// nothing hidden and keeps the open views to the bit
    fn read_table(&mut self, tilt_deg: f64, off_rows_deg: f64) {
        let top = (TILT_NODES - 1) as f64;
        let tilt = clamp(tilt_deg / TABLE_STEP_DEG, 0.0, top);
        let tilt_index = (tilt.floor() as usize).min(TILT_NODES - 1);
        let tilt_part = tilt - tilt_index as f64;
        let azimuth = normalize_degrees(off_rows_deg) / TABLE_STEP_DEG;
        let azimuth_floor = azimuth.floor();
        let azimuth_part = azimuth - azimuth_floor;
        let azimuth_index = (azimuth_floor as usize) % AZIMUTH_NODES;
        for cell in self.hidden.iter_mut() {
            *cell = [0.0; 6];
        }
        for cell in self.glass.iter_mut() {
            *cell = [0.0; 12];
        }
        self.ground_sky = 0.0;
        for (tilt_step, tilt_weight) in [(0, 1.0 - tilt_part), (1, tilt_part)] {
            if tilt_weight == 0.0 {
                continue;
            }
            for (azimuth_step, azimuth_weight) in [(0, 1.0 - azimuth_part), (1, azimuth_part)] {
                if azimuth_weight == 0.0 {
                    continue;
                }
                let t = (tilt_index + tilt_step).min(TILT_NODES - 1);
                let a = (azimuth_index + azimuth_step) % AZIMUTH_NODES;
                let slot = t * AZIMUTH_NODES + a;
                if self.nodes[slot].is_none() {
                    self.nodes[slot] = Some(self.node(t, a));
                }
                let node = self.nodes[slot].as_ref().expect("the node was just made");
                let weight = tilt_weight * azimuth_weight;
                for (cell, from) in self.hidden.iter_mut().zip(&node.hidden) {
                    for (value, part) in cell.iter_mut().zip(from) {
                        *value += weight * part;
                    }
                }
                for (cell, from) in self.glass.iter_mut().zip(&node.glass) {
                    for (value, part) in cell.iter_mut().zip(from) {
                        *value += weight * part;
                    }
                }
                self.ground_sky += weight * node.ground_sky;
            }
        }
    }

    fn node(&self, tilt_index: usize, azimuth_index: usize) -> Node {
        let front = Axes::front(
            tilt_index as f64 * TABLE_STEP_DEG,
            self.lattice.row_azimuth_deg + azimuth_index as f64 * TABLE_STEP_DEG,
        );
        let mut hidden = vec![[0.0; 6]; self.classes.len()];
        let mut glass = vec![[0.0; 12]; self.glass.len()];
        self.hide(&front, 0, &mut hidden, &mut glass);
        if self.with_back {
            self.hide(&front.back(), 3, &mut hidden, &mut glass);
        }
        Node {
            hidden,
            glass,
            ground_sky: self.ground_sky_view(&front, GROUND_SKY_FLOOR_DEG),
        }
    }

    /// The neighbors in front of a face, which is every offset more than a hair out from its plane
    fn in_front(&self, axes: &Axes) -> Vec<InFront> {
        let horizontal = axes.normal[0].hypot(axes.normal[1]);
        self.offsets
            .iter()
            .enumerate()
            .filter_map(|(offset, o)| {
                let d = self.lattice.offset(o.rows, o.columns);
                let normal_m = dot(d, axes.normal);
                (normal_m > IN_PLANE_M).then(|| InFront {
                    offset,
                    edge_m: dot(d, axes.edge),
                    ahead_m: if horizontal > 0.0 {
                        (d[0] * axes.normal[0] + d[1] * axes.normal[1]) / horizontal
                    } else {
                        0.0
                    },
                })
            })
            .collect()
    }

    /// A row step and a column step of the grid, each in a face's axes: along its edge, up its slope
    /// and out from it
    fn steps(&self, axes: &Axes) -> [Vec3; 2] {
        let lattice = &self.lattice;
        [
            (lattice.across, lattice.pitch_m),
            (lattice.along, lattice.column_m),
        ]
        .map(|(way, length)| {
            let d = [way[0] * length, way[1] * length, 0.0];
            [dot(d, axes.edge), dot(d, axes.up), dot(d, axes.normal)]
        })
    }

    /// The neighbors the slice from `point` along `way` meets, as the stretch of sin^2 of the angle
    /// off the normal each blocks. The slice is a line in the face's plane, and the neighbors stand
    /// on the grid there, so for each row of them the columns whose rectangle the line crosses
    /// form one run, found from the line's distance to their centers
    fn slice_hits(
        &self,
        steps: &[Vec3; 2],
        point: (f64, f64),
        way: (f64, f64),
        hits: &mut Vec<(f64, f64, usize)>,
    ) {
        let (half_l, half_w) = (self.lattice.column_m / 2.0, self.lattice.width_m / 2.0);
        let [row_step, column_step] = steps;
        // the line's normal, and how far a rectangle's center may stand from the line and still be
        // crossed by it
        let (nx, ny) = (-way.1, way.0);
        let within = half_l * nx.abs() + half_w * ny.abs();
        let per_column = nx * column_step[0] + ny * column_step[1];
        let across = [way.0, way.1].map(|step| if step.abs() < 1e-15 { 0.0 } else { 1.0 / step });
        let columns = f64::from(self.slice_columns);
        let width = usize::try_from(2 * self.column_reach + 1).unwrap_or(0);
        for rows in -self.slice_rows..=self.slice_rows {
            let row = f64::from(rows);
            let from_row = nx * (row * row_step[0] - point.0) + ny * (row * row_step[1] - point.1);
            let (first, last) = if per_column.abs() < 1e-12 {
                if from_row.abs() > within {
                    continue;
                }
                (-columns, columns)
            } else {
                let (a, b) = (
                    (-within - from_row) / per_column,
                    (within - from_row) / per_column,
                );
                (a.min(b).ceil().max(-columns), a.max(b).floor().min(columns))
            };
            if last < first {
                continue;
            }
            let row_index = usize::try_from(rows + self.row_reach).unwrap_or(0) * width;
            for column in (first as i32)..=(last as i32) {
                let slot = row_index + usize::try_from(column + self.column_reach).unwrap_or(0);
                let offset = self.index[slot];
                if offset == NO_OFFSET {
                    continue;
                }
                let c = f64::from(column);
                let normal_m = row * row_step[2] + c * column_step[2];
                if normal_m <= IN_PLANE_M {
                    continue;
                }
                let edge_m = row * row_step[0] + c * column_step[0];
                let up_m = row * row_step[1] + c * column_step[1];
                // where the line from the point crosses the rectangle, ahead of the point, as
                // lengths along the line in the face's plane
                let (mut low, mut high) = (0.0_f64, f64::INFINITY);
                for ((from, center, half), inverse) in
                    [(point.0, edge_m, half_l), (point.1, up_m, half_w)]
                        .into_iter()
                        .zip(across)
                {
                    if inverse == 0.0 {
                        if (from - center).abs() > half {
                            high = 0.0;
                        }
                    } else {
                        let (a, b) = (
                            (center - half - from) * inverse,
                            (center + half - from) * inverse,
                        );
                        low = low.max(a.min(b));
                        high = high.min(a.max(b));
                    }
                }
                if low < high {
                    // a length `a` along the line is a direction a / normal_m from the normal on
                    // the plane a unit out
                    let squared = normal_m * normal_m;
                    hits.push((
                        low * low / (low * low + squared),
                        if high.is_finite() {
                            high * high / (high * high + squared)
                        } else {
                            1.0
                        },
                        offset as usize,
                    ));
                }
            }
        }
    }

    /// What each class's neighbors hide from a face: its sky, its ground and its horizon band, into
    /// `hidden[c][first..first + 3]`, and through its glass what they hide and mirror, into
    /// `glass[c][2 * first..2 * first + 6]` unless `glass` is empty.
    ///
    /// From a point on the face, a direction is a point (x, y) on the plane a unit out along the
    /// normal, and on a slice through the normal at azimuth psi it's r (cos psi, sin psi). A
    /// neighbor in front is a copy of the panel moved `edge_m`, `up_m` and `normal_m`, so the slice
    /// meets it on one stretch of r, and sin^2 of the angle off the normal, r^2 / (1 + r^2), is the
    /// cosine-weighted measure along the slice. The point's horizon is one value of r on a slice.
    ///
    /// Through the glass each end of a stretch moves to the slice's measure weighted by what the
    /// cells keep at its angle, which only rises, so the stretches' union stays the same one. A
    /// neighbor's glass is also a mirror: a ray at r that meets one `d` out along the normal comes
    /// back to the face's plane 2 d r along the slice, so it shows the face, which is dark, until
    /// that passes the panel's own edge, and past it sky or ground. Other panels in the way of a
    /// mirrored ray are left out, so it passes through every panel but the face's own. Traced against
    /// every panel, the mirrored light reads 5% high on the default array, 0.02% of a year, and 15%
    /// high at a 5 m pitch, 0.07% of a year
    fn hide(&self, axes: &Axes, first: usize, hidden: &mut [[f64; 6]], glass: &mut [[f64; 12]]) {
        let in_front = self.in_front(axes);
        if in_front.is_empty() {
            return;
        }
        let (half_l, half_w) = (self.lattice.column_m / 2.0, self.lattice.width_m / 2.0);
        let (up_z, normal_z) = (axes.up[2], axes.normal[2]);
        let steps = self.steps(axes);
        let glazed = !glass.is_empty();
        // how far each neighbor stands out from the face's plane
        let out: Vec<f64> = self
            .offsets
            .iter()
            .map(|o| f64::from(o.rows) * steps[0][2] + f64::from(o.columns) * steps[1][2])
            .collect();
        let mut hits: Vec<(f64, f64, usize)> = Vec::with_capacity(in_front.len());
        // the hits through the glass, and nearest first with where their mirrored rays clear the
        // face's own panel
        let mut through: Vec<(f64, f64)> = Vec::new();
        let mut nearest: Vec<(f64, f64, f64, usize)> = Vec::new();
        let mut covered: Vec<(f64, f64)> = Vec::new();
        // what every class would have hidden if it held every hit, and each class's difference
        // from that, which only a class that lacks a hit has. A class no hit ever reaches keeps
        // exactly nothing hidden
        let count = self.classes.len();
        let (mut all_sky, mut all_ground) = (0.0, 0.0);
        let mut differs = vec![(0.0, 0.0); count];
        let mut all_glass = [0.0; 6];
        let mut glass_differs = vec![[0.0; 6]; glass.len()];
        let mut reached = [0u64; CLASS_WORDS];
        let mut patterns: Vec<(u64, f64, f64, [f64; 6])> = Vec::new();
        let mut turn = 0.5;
        for &(pu, wu) in &self.points {
            let u = -half_l + self.lattice.column_m * pu;
            for &(pv, wv) in &self.points {
                let v = -half_w + self.lattice.width_m * pv;
                let weight = wu * wv / SLICES as f64;
                turn = (turn + GOLDEN_TURN) % 1.0;
                for k in 0..SLICES {
                    let psi = std::f64::consts::TAU * (k as f64 + turn) / SLICES as f64;
                    let (wx, wy) = (psi.cos(), psi.sin());
                    // the stretch of the slice that's sky: a direction rises where r wy up_z +
                    // normal_z is above zero
                    let rise = wy * up_z;
                    let (sky_low, sky_high) = if rise == 0.0 {
                        if normal_z > 0.0 {
                            (0.0, 1.0)
                        } else {
                            (0.0, 0.0)
                        }
                    } else if rise > 0.0 {
                        if normal_z >= 0.0 {
                            (0.0, 1.0)
                        } else {
                            (off_normal(-normal_z / rise), 1.0)
                        }
                    } else if normal_z <= 0.0 {
                        (0.0, 0.0)
                    } else {
                        (0.0, off_normal(-normal_z / rise))
                    };
                    hits.clear();
                    self.slice_hits(&steps, (u, v), (wx, wy), &mut hits);
                    if hits.is_empty() {
                        continue;
                    }
                    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let (all, sky) =
                        union_length(hits.iter().map(|h| (h.0, h.1)), sky_low, sky_high);
                    all_sky += weight * sky;
                    all_ground += weight * (all - sky);
                    let glass_sky = (slice(sky_low)[K], slice(sky_high)[K]);
                    let mirrored_sky = mirrored_rises(rise, normal_z);
                    let mut seen = [0.0; 6];
                    if glazed {
                        through.clear();
                        through.extend(hits.iter().map(|h| (slice(h.0)[K], slice(h.1)[K])));
                        let edge = to_edge((u, v), (wx, wy), (half_l, half_w));
                        nearest.clear();
                        nearest.extend(
                            hits.iter()
                                .map(|h| (h.0, h.1, off_normal(edge / (2.0 * out[h.2])), h.2)),
                        );
                        nearest.sort_by(|a, b| out[a.3].total_cmp(&out[b.3]));
                        seen = glass_on_slice(
                            through.iter().copied(),
                            glass_sky,
                            nearest.iter().map(|h| (h.0, h.1, h.2)),
                            mirrored_sky,
                            &mut covered,
                        );
                        for (all, seen) in all_glass.iter_mut().zip(seen) {
                            *all += weight * seen;
                        }
                    }
                    // the classes that lack one of the hits
                    let mut lacking = [0u64; CLASS_WORDS];
                    for h in &hits {
                        let held = &self.offsets[h.2].classes;
                        for word in 0..CLASS_WORDS {
                            lacking[word] |= !held[word];
                            reached[word] |= held[word];
                        }
                    }
                    patterns.clear();
                    for c in (0..count).filter(|c| holds(&lacking, *c)) {
                        let mut pattern = 0u64;
                        for (i, h) in hits.iter().enumerate().take(64) {
                            if holds(&self.offsets[h.2].classes, c) {
                                pattern |= 1 << i;
                            }
                        }
                        let known = if hits.len() <= 64 {
                            patterns.iter().find(|p| p.0 == pattern).copied()
                        } else {
                            None
                        };
                        let (own_all, own_sky, own_seen) = match known {
                            Some((_, own_all, own_sky, own_seen)) => (own_all, own_sky, own_seen),
                            None => {
                                let has = |offset: usize| holds(&self.offsets[offset].classes, c);
                                let (own_all, own_sky) = union_length(
                                    hits.iter().filter(|h| has(h.2)).map(|h| (h.0, h.1)),
                                    sky_low,
                                    sky_high,
                                );
                                let own_seen = if glazed {
                                    glass_on_slice(
                                        hits.iter()
                                            .zip(&through)
                                            .filter(|(h, _)| has(h.2))
                                            .map(|(_, span)| *span),
                                        glass_sky,
                                        nearest
                                            .iter()
                                            .filter(|h| has(h.3))
                                            .map(|h| (h.0, h.1, h.2)),
                                        mirrored_sky,
                                        &mut covered,
                                    )
                                } else {
                                    seen
                                };
                                patterns.push((pattern, own_all, own_sky, own_seen));
                                (own_all, own_sky, own_seen)
                            }
                        };
                        let difference = &mut differs[c];
                        difference.0 += weight * (own_sky - sky);
                        difference.1 += weight * ((own_all - own_sky) - (all - sky));
                        if glazed {
                            for (difference, (own, all)) in
                                glass_differs[c].iter_mut().zip(own_seen.iter().zip(seen))
                            {
                                *difference += weight * (own - all);
                            }
                        }
                    }
                }
            }
        }
        for (c, cell) in hidden.iter_mut().enumerate() {
            if holds(&reached, c) {
                cell[first] = (all_sky + differs[c].0).max(0.0);
                cell[first + 1] = (all_ground + differs[c].1).max(0.0);
            }
        }
        for (c, cell) in glass.iter_mut().enumerate() {
            if holds(&reached, c) {
                for (value, (all, differs)) in cell[2 * first..2 * first + 6]
                    .iter_mut()
                    .zip(all_glass.iter().zip(glass_differs[c]))
                {
                    *value = (all + differs).max(0.0);
                }
            }
        }
        // the horizon band at a point's own height: every neighbor in front stands there as a level
        // segment along the face's edge, so a point `u` along the edge sees it across the tangents
        // of the azimuth off the facing from (edge_m - u -+ L/2) / ahead_m, whatever the point's
        // height. The band is weighted by the cosine of that azimuth
        if up_z <= 0.0 {
            return;
        }
        let sine = |x: f64| x / (1.0 + x * x).sqrt();
        let mut spans: Vec<(f64, f64, usize)> = Vec::with_capacity(in_front.len());
        for i in 0..HORIZON_POINTS {
            let u = -half_l + self.lattice.column_m * (i as f64 + 0.5) / HORIZON_POINTS as f64;
            spans.clear();
            spans.extend(in_front.iter().filter(|f| f.ahead_m > IN_PLANE_M).map(|f| {
                (
                    (f.edge_m - u - half_l) / f.ahead_m,
                    (f.edge_m - u + half_l) / f.ahead_m,
                    f.offset,
                )
            }));
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (c, cell) in hidden.iter_mut().enumerate() {
                let (mut blocked, mut start, mut end) = (0.0, f64::NAN, f64::NAN);
                for &(a, b, offset) in &spans {
                    if !holds(&self.offsets[offset].classes, c) {
                        continue;
                    }
                    if start.is_nan() {
                        (start, end) = (a, b);
                    } else if a <= end {
                        end = end.max(b);
                    } else {
                        blocked += sine(end) - sine(start);
                        (start, end) = (a, b);
                    }
                }
                if !start.is_nan() {
                    blocked += sine(end) - sine(start);
                }
                cell[first + 2] += blocked / 2.0 / HORIZON_POINTS as f64;
            }
        }
    }

    /// The share of each class's face the beam leaves and the direct light it counts, into
    /// `self.shaded` and `self.factors`. Each neighbor in front casts its rectangle on the face's
    /// plane along the sun, and all of them share the face's axes, so the shade is their union.
    /// With `blocks`, a block counts as shaded where the union covers any of it beyond the noise
    /// floor, and the direct light is Martinez's. Without, it falls with the shaded area
    fn shade(&mut self, axes: &Axes, toward_sun: Vec3, blocks: Option<(u32, u32)>) {
        let factor_of = |share: f64, shaded_blocks: u32| match blocks {
            Some((across, up)) => martinez_factor(
                1.0 - share,
                f64::from(shaded_blocks),
                f64::from(up) * f64::from(across),
            ),
            None => DirectLightModel::Linear.direct_factor(share),
        };
        let (l, w) = (self.lattice.column_m, self.lattice.width_m);
        let (sun_edge, sun_up, sun_normal) = (
            dot(toward_sun, axes.edge),
            dot(toward_sun, axes.up),
            dot(toward_sun, axes.normal),
        );
        let mut cast: Vec<([f64; 2], usize)> = Vec::new();
        if sun_normal > 0.0 {
            for (i, o) in self.offsets.iter().enumerate() {
                let d = self.lattice.offset(o.rows, o.columns);
                let normal_m = dot(d, axes.normal);
                if normal_m <= IN_PLANE_M {
                    continue;
                }
                let along_sun = normal_m / sun_normal;
                let x = dot(d, axes.edge) - sun_edge * along_sun;
                let y = dot(d, axes.up) - sun_up * along_sun;
                if x.abs() < l && y.abs() < w {
                    cast.push(([x, y], i));
                }
            }
        }
        let unshaded = factor_of(0.0, 0);
        if cast.is_empty() {
            self.factors.fill(unshaded);
            self.shaded.fill(0.0);
            return;
        }
        // classes with the same of these shadows have the same shade
        let mut seen: Vec<(u64, f64, f64)> = Vec::new();
        let mut rects: Vec<[f64; 2]> = Vec::with_capacity(cast.len());
        for c in 0..self.classes.len() {
            let mut pattern = 0u64;
            rects.clear();
            for (k, (rect, offset)) in cast.iter().enumerate() {
                if holds(&self.offsets[*offset].classes, c) {
                    rects.push(*rect);
                    if k < 64 {
                        pattern |= 1 << k;
                    }
                }
            }
            let known = if cast.len() <= 64 {
                seen.iter().find(|s| s.0 == pattern).copied()
            } else {
                None
            };
            let (share, factor) = match known {
                Some((_, share, factor)) => (share, factor),
                None => {
                    let (share, shaded_blocks) = shadow_union(&rects, l, w, blocks);
                    let factor = if rects.is_empty() {
                        unshaded
                    } else {
                        factor_of(share, shaded_blocks)
                    };
                    seen.push((pattern, share, factor));
                    (share, factor)
                }
            };
            self.shaded[c] = share;
            self.factors[c] = factor;
        }
    }

    /// The share of the ground the beam reaches under a lattice of these panels that never ends.
    ///
    /// The panel at the origin casts its shadow on the ground, and every other panel's is the same
    /// shadow moved by a whole number of row steps and column steps. In those steps as units, the
    /// covered share of one cell of the lattice is the covered length of each line across it,
    /// integrated along the cell. That length jumps only where a corner of the shadow sits, so the
    /// integral is cut there and each piece sampled at its midpoints
    fn unshaded_ground(&self, front: &Axes, toward_sun: Vec3) -> f64 {
        if toward_sun[2] <= 0.0 {
            return 0.0;
        }
        let lattice = &self.lattice;
        let (half_l, half_w) = (lattice.column_m / 2.0, lattice.width_m / 2.0);
        let mut shadow = [[0.0; 2]; 4];
        for (corner, (a, b)) in shadow.iter_mut().zip([
            (-half_l, -half_w),
            (half_l, -half_w),
            (half_l, half_w),
            (-half_l, half_w),
        ]) {
            let x = a * front.edge[0] + b * front.up[0];
            let y = a * front.edge[1] + b * front.up[1];
            let z = lattice.height_m + a * front.edge[2] + b * front.up[2];
            let reach = z / toward_sun[2];
            let (gx, gy) = (x - toward_sun[0] * reach, y - toward_sun[1] * reach);
            *corner = [
                (gx * lattice.across[0] + gy * lattice.across[1]) / lattice.pitch_m,
                (gx * lattice.along[0] + gy * lattice.along[1]) / lattice.column_m,
            ];
        }
        let low = shadow.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let high = shadow
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        if (high - low).is_nan() || high - low > MOST_SHADOW_ROWS {
            return 0.0;
        }
        let mut cuts: Vec<f64> = shadow.iter().map(|p| p[0].rem_euclid(1.0)).collect();
        cuts.extend([0.0, 1.0]);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        let mut pieces: Vec<(f64, f64)> = Vec::new();
        let mut covered = 0.0;
        for window in cuts.windows(2) {
            let step = (window[1] - window[0]) / UNSHADED_SAMPLES as f64;
            if step <= 0.0 {
                continue;
            }
            for m in 0..UNSHADED_SAMPLES {
                let line = window[0] + (m as f64 + 0.5) * step;
                covered += step * covered_length(&shadow, line, low, high, &mut pieces);
            }
        }
        1.0 - clamp(covered, 0.0, 1.0)
    }

    /// The ground's view of the sky under a lattice of these panels that never ends, averaged over
    /// one cell of it: from each point, slices of the sky through the vertical, each panel a slice
    /// cuts blocking one stretch of sin^2 of the zenith angle. The sky below `floor_deg` of
    /// elevation counts as open
    fn ground_sky_view(&self, front: &Axes, floor_deg: f64) -> f64 {
        let lattice = &self.lattice;
        let (half_l, half_w) = (lattice.column_m / 2.0, lattice.width_m / 2.0);
        let open_below = cos_deg(floor_deg).powi(2);
        let top_m = lattice.height_m + half_w * front.up[2].abs();
        let reach_m = top_m / tan_deg(floor_deg);
        let radius_m = half_l.hypot(half_w * front.up[0].hypot(front.up[1]));
        let weight = 1.0 / (GROUND_POINTS_ACROSS * GROUND_POINTS_ALONG * GROUND_SLICES) as f64;
        let mut blocked = 0.0;
        let mut spans: Vec<(f64, f64)> = Vec::new();
        for i in 0..GROUND_POINTS_ACROSS {
            for j in 0..GROUND_POINTS_ALONG {
                let a = (i as f64 + 0.5) / GROUND_POINTS_ACROSS as f64 * lattice.pitch_m;
                let b = (j as f64 + 0.5) / GROUND_POINTS_ALONG as f64 * lattice.column_m;
                let point = [
                    a * lattice.across[0] + b * lattice.along[0],
                    a * lattice.across[1] + b * lattice.along[1],
                ];
                for k in 0..GROUND_SLICES {
                    let phi = std::f64::consts::TAU * (k as f64 + 0.5) / GROUND_SLICES as f64;
                    let way = [phi.sin(), phi.cos()];
                    spans.clear();
                    self.slice_of_panels(front, point, way, reach_m, radius_m, &mut spans);
                    for span in spans.iter_mut() {
                        span.1 = span.1.min(open_below);
                    }
                    spans.retain(|span| span.1 > span.0);
                    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                    blocked += weight * union_length(spans.iter().copied(), 0.0, 1.0).0;
                }
            }
        }
        1.0 - blocked
    }

    /// Every panel of the endless lattice that the half-plane up from `point` toward `way` cuts, out
    /// to `reach_m`, as the stretch of sin^2 of the zenith angle each blocks
    fn slice_of_panels(
        &self,
        front: &Axes,
        point: [f64; 2],
        way: [f64; 2],
        reach_m: f64,
        radius_m: f64,
        spans: &mut Vec<(f64, f64)>,
    ) {
        let lattice = &self.lattice;
        let (half_l, half_w) = (lattice.column_m / 2.0, lattice.width_m / 2.0);
        let side = [way[1], -way[0]];
        // the rows a strip about the slice's reach crosses, from its corners
        let (mut rows_low, mut rows_high) = (f64::INFINITY, f64::NEG_INFINITY);
        for (a, b) in [
            (-radius_m, -radius_m),
            (-radius_m, radius_m),
            (reach_m + radius_m, -radius_m),
            (reach_m + radius_m, radius_m),
        ] {
            let x = point[0] + a * way[0] + b * side[0];
            let y = point[1] + a * way[1] + b * side[1];
            let rows = (x * lattice.across[0] + y * lattice.across[1]) / lattice.pitch_m;
            rows_low = rows_low.min(rows);
            rows_high = rows_high.max(rows);
        }
        let column_way = lattice.column_m * (lattice.along[0] * way[0] + lattice.along[1] * way[1]);
        let column_side =
            lattice.column_m * (lattice.along[0] * side[0] + lattice.along[1] * side[1]);
        // the panel's points in the slice's plane lie on one line of its own axes
        let edge_side = front.edge[0] * side[0] + front.edge[1] * side[1];
        let up_side = front.up[0] * side[0] + front.up[1] * side[1];
        let norm = edge_side * edge_side + up_side * up_side;
        if norm < 1e-18 {
            return;
        }
        let first_row = (rows_low.floor() as i32).max(-GROUND_SKY_MAX_STEPS);
        let last_row = (rows_high.ceil() as i32).min(GROUND_SKY_MAX_STEPS);
        for rows in first_row..=last_row {
            let base = [
                f64::from(rows) * lattice.pitch_m * lattice.across[0] - point[0],
                f64::from(rows) * lattice.pitch_m * lattice.across[1] - point[1],
            ];
            let (base_way, base_side) = (
                base[0] * way[0] + base[1] * way[1],
                base[0] * side[0] + base[1] * side[1],
            );
            let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
            for (start, step, from, to) in [
                (base_side, column_side, -radius_m, radius_m),
                (base_way, column_way, -radius_m, reach_m + radius_m),
            ] {
                if step.abs() < 1e-12 {
                    if start < from || start > to {
                        high = f64::NEG_INFINITY;
                    }
                } else {
                    let (a, b) = ((from - start) / step, (to - start) / step);
                    low = low.max(a.min(b));
                    high = high.min(a.max(b));
                }
            }
            if high < low {
                continue;
            }
            let first_column = (low.ceil() as i32).max(-GROUND_SKY_MAX_STEPS);
            let last_column = (high.floor() as i32).min(GROUND_SKY_MAX_STEPS);
            for columns in first_column..=last_column {
                let d = lattice.offset(rows, columns);
                let center = [d[0] - point[0], d[1] - point[1]];
                // edge_side u + up_side v = -(center . side), clipped to the panel
                let rhs = -(center[0] * side[0] + center[1] * side[1]);
                let foot = [rhs * edge_side / norm, rhs * up_side / norm];
                let along = [-up_side, edge_side];
                let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
                let mut misses = false;
                for (p, q, half) in [(foot[0], along[0], half_l), (foot[1], along[1], half_w)] {
                    if q.abs() < 1e-15 {
                        misses |= p.abs() > half;
                    } else {
                        let (a, b) = ((-half - p) / q, (half - p) / q);
                        t0 = t0.max(a.min(b));
                        t1 = t1.min(a.max(b));
                    }
                }
                if misses || t1 <= t0 {
                    continue;
                }
                let at = |t: f64| {
                    let (u, v) = (foot[0] + t * along[0], foot[1] + t * along[1]);
                    let x = center[0] + u * front.edge[0] + v * front.up[0];
                    let y = center[1] + u * front.edge[1] + v * front.up[1];
                    let z = lattice.height_m + u * front.edge[2] + v * front.up[2];
                    (x * way[0] + y * way[1], z)
                };
                let ((mut r0, mut z0), (mut r1, mut z1)) = (at(t0), at(t1));
                if r0 < 0.0 && r1 < 0.0 {
                    continue;
                }
                // the half of the cut behind the point belongs to the opposite slice
                if r0 < 0.0 {
                    z0 += -r0 / (r1 - r0) * (z1 - z0);
                    r0 = 0.0;
                } else if r1 < 0.0 {
                    z1 += -r1 / (r0 - r1) * (z0 - z1);
                    r1 = 0.0;
                }
                let s0 = r0 * r0 / (r0 * r0 + z0 * z0);
                let s1 = r1 * r1 / (r1 * r1 + z1 * z1);
                if s0.is_finite() && s1.is_finite() {
                    spans.push((s0.min(s1), s0.max(s1)));
                }
            }
        }
    }
}

/// How much of the line at `line` across one lattice cell the shadow and its whole-step moves
/// cover, in cell lengths. `low` and `high` bound the shadow across the rows
fn covered_length(
    shadow: &[[f64; 2]; 4],
    line: f64,
    low: f64,
    high: f64,
    pieces: &mut Vec<(f64, f64)>,
) -> f64 {
    pieces.clear();
    let first = (low - line).ceil() as i64;
    let last = (high - line).floor() as i64;
    for k in first..=last {
        let x = line + k as f64;
        let (mut bottom, mut top) = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..4 {
            let (p, q) = (shadow[i], shadow[(i + 1) % 4]);
            if (p[0] - x) * (q[0] - x) <= 0.0 && p[0] != q[0] {
                let y = p[1] + (x - p[0]) / (q[0] - p[0]) * (q[1] - p[1]);
                bottom = bottom.min(y);
                top = top.max(y);
            }
        }
        if top <= bottom {
            continue;
        }
        if top - bottom >= 1.0 {
            return 1.0;
        }
        let start = bottom.rem_euclid(1.0);
        let end = start + (top - bottom);
        if end > 1.0 {
            pieces.push((start, 1.0));
            pieces.push((0.0, end - 1.0));
        } else {
            pieces.push((start, end));
        }
    }
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    union_length(pieces.iter().copied(), 0.0, 1.0).0
}

/// The union of rectangles the panel's size, centered at `rects` in the panel's axes, inside the
/// panel, as a share of it, and how many of its `blocks` (across, up) the union covers beyond the
/// noise floor. The rectangles' edges cut the panel into cells that each lie wholly in the union or
/// wholly out of it
fn shadow_union(rects: &[[f64; 2]], l: f64, w: f64, blocks: Option<(u32, u32)>) -> (f64, u32) {
    if rects.is_empty() {
        return (0.0, 0);
    }
    let (half_l, half_w) = (l / 2.0, w / 2.0);
    let (across, up) = blocks.unwrap_or((1, 1));
    let mut xs: Vec<f64> = vec![-half_l, half_l];
    let mut ys: Vec<f64> = vec![-half_w, half_w];
    xs.extend((1..across).map(|k| -half_l + l * f64::from(k) / f64::from(across)));
    ys.extend((1..up).map(|k| -half_w + w * f64::from(k) / f64::from(up)));
    for r in rects {
        xs.push(clamp(r[0] - half_l, -half_l, half_l));
        xs.push(clamp(r[0] + half_l, -half_l, half_l));
        ys.push(clamp(r[1] - half_w, -half_w, half_w));
        ys.push(clamp(r[1] + half_w, -half_w, half_w));
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    let mut per_block = vec![0.0; (across * up) as usize];
    let mut area = 0.0;
    for x in xs.windows(2) {
        let middle_x = 0.5 * (x[0] + x[1]);
        for y in ys.windows(2) {
            let middle_y = 0.5 * (y[0] + y[1]);
            if rects
                .iter()
                .any(|r| (middle_x - r[0]).abs() < half_l && (middle_y - r[1]).abs() < half_w)
            {
                let cell = (x[1] - x[0]) * (y[1] - y[0]);
                area += cell;
                let column = (((middle_x + half_l) / l * f64::from(across)) as u32).min(across - 1);
                let row = (((middle_y + half_w) / w * f64::from(up)) as u32).min(up - 1);
                per_block[(row * across + column) as usize] += cell;
            }
        }
    }
    let block_area = l * w / f64::from(across * up);
    let shaded_blocks = per_block
        .iter()
        .filter(|covered| **covered / block_area >= SHADE_NOISE_FLOOR)
        .count();
    (
        area / (l * w),
        u32::try_from(shaded_blocks).unwrap_or(u32::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Vec2M;
    use crate::geometry::{panel_snapshot, surface_orientation, ModuleSpec, RowGeometry, Tracker};
    use crate::pv::glass::{incidence_modifier, reflectance};
    use crate::pv::sheds::{
        solar_projection_tangent, unshaded_ground_fraction, vf_ground_sky_2d_integ, RowSpacing,
        Span,
    };

    const LATITUDE_DEG: f64 = 40.0;

    fn dual(geometry: RowGeometry) -> PvArray {
        PvArray {
            geometry,
            tracker: Tracker::DualAxis {
                max_rotation_deg: 60.0,
                min_elevation_deg: 5.0,
            },
            module: ModuleSpec {
                width_m: 1.134,
                height_m: 1.762,
                nameplate_wp: 430.0,
                bifaciality_factor: 0.7,
                transmittance_fraction: 0.0,
                rear_reflectance: 0.05,
            },
        }
    }

    /// The planner's default array as dual axis: 3 rows of 12 columns 1.133 m apart, a 3.524 m
    /// collector, 9 m apart, the rows running east to west
    fn default_dual() -> PvArray {
        dual(RowGeometry {
            collector_width_m: 3.524,
            pitch_m: 9.0,
            row_length_m: 13.6,
            row_count: 3,
            modules_per_row: 12,
            clearance_height_m: 2.5,
            row_azimuth_deg: 90.0,
            origin_m: Vec2M { x_m: 0.0, y_m: 0.0 },
        })
    }

    fn toward(elevation_deg: f64, azimuth_deg: f64) -> Vec3 {
        [
            cos_deg(elevation_deg) * sin_deg(azimuth_deg),
            cos_deg(elevation_deg) * cos_deg(azimuth_deg),
            sin_deg(elevation_deg),
        ]
    }

    fn sub(a: Vec3, b: Vec3) -> Vec3 {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn cross(a: Vec3, b: Vec3) -> Vec3 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    /// Moeller and Trumbore's ray and triangle test, the hit a hair past the ray's start
    fn hits_triangle(origin: Vec3, way: Vec3, a: Vec3, b: Vec3, c: Vec3) -> bool {
        let (e1, e2) = (sub(b, a), sub(c, a));
        let p = cross(way, e2);
        let det = dot(e1, p);
        if det.abs() < 1e-14 {
            return false;
        }
        let t = sub(origin, a);
        let u = dot(t, p) / det;
        if !(0.0..=1.0).contains(&u) {
            return false;
        }
        let q = cross(t, e1);
        let v = dot(way, q) / det;
        v >= 0.0 && u + v <= 1.0 && dot(e2, q) / det > 1e-9
    }

    fn hits_quad(origin: Vec3, way: Vec3, quad: &[Vec3; 4]) -> bool {
        hits_triangle(origin, way, quad[0], quad[1], quad[2])
            || hits_triangle(origin, way, quad[0], quad[2], quad[3])
    }

    /// The panels at a pose, as `panel_snapshot` lays their corners
    fn quads(array: &PvArray, elevation_deg: f64, azimuth_deg: f64) -> Vec<(usize, [Vec3; 4])> {
        panel_snapshot(&[*array], elevation_deg, azimuth_deg, LATITUDE_DEG)
            .iter()
            .map(|p| {
                (
                    p.row_index * array.geometry.modules_per_row + p.column_index,
                    p.corners.map(|c| [c.x_m, c.y_m, c.z_m]),
                )
            })
            .collect()
    }

    /// The point `(a, b)` of the way along a quad's lower edge and up its slope
    fn on_quad(quad: &[Vec3; 4], a: f64, b: f64) -> Vec3 {
        let (along, up) = (sub(quad[1], quad[0]), sub(quad[3], quad[0]));
        [
            quad[0][0] + a * along[0] + b * up[0],
            quad[0][1] + a * along[1] + b * up[1],
            quad[0][2] + a * along[2] + b * up[2],
        ]
    }

    /// The brief's check of the beam: the shaded share of every panel of the default array, which
    /// is its own class, against rays cast toward the sun from a grid of points on its quad against
    /// every other panel's quad, over a spread of suns from 6 to 70 degrees up. Every share is
    /// within the ray cast's own sampling step
    #[test]
    fn the_shade_on_each_panel_is_what_a_ray_cast_from_it_finds() {
        let array = default_dual();
        let mut grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        assert_eq!(grid.classes.len(), 36);
        let n = 20;
        let mut shaded_panels = 0;
        for (elevation, azimuth) in [
            (8.0, 75.0),
            (15.0, 100.0),
            (25.0, 120.0),
            (40.0, 140.0),
            (55.0, 165.0),
            (70.0, 180.0),
            (50.0, 215.0),
            (30.0, 245.0),
            (12.0, 270.0),
            (6.0, 290.0),
        ] {
            let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
            let sun = toward(elevation, azimuth);
            grid.shade(
                &Axes::front(pose.tilt_deg, pose.surface_azimuth_deg),
                sun,
                None,
            );
            let panels = quads(&array, elevation, azimuth);
            for (index, quad) in &panels {
                let mut shaded = 0;
                for a in 0..n {
                    for b in 0..n {
                        let from = on_quad(
                            quad,
                            (a as f64 + 0.5) / n as f64,
                            (b as f64 + 0.5) / n as f64,
                        );
                        if panels
                            .iter()
                            .any(|(other, q)| other != index && hits_quad(from, sun, q))
                        {
                            shaded += 1;
                        }
                    }
                }
                let cast = f64::from(shaded) / (n * n) as f64;
                let union = grid.shaded[*index];
                assert!(
                    (union - cast).abs() <= 1.0 / n as f64,
                    "sun {elevation}/{azimuth}, panel {index}: union {union}, ray cast {cast}"
                );
                if union > 0.1 {
                    shaded_panels += 1;
                }
            }
        }
        assert!(shaded_panels > 50, "{shaded_panels}");
    }

    /// The brief's block check: a shadow rising over the lower block row of a portrait half-cut
    /// module, across its width, costs Martinez's factor with that row's three blocks, which is
    /// what the rows' model counts for the same shadow. A shadow over one corner block costs one
    /// block, and a shadow that only touches the panel by rounding error costs none
    #[test]
    fn a_shadow_over_one_block_row_of_a_portrait_half_cut_module_costs_that_rows_blocks() {
        let (l, w) = (1.0, 2.0);
        let model = DirectLightModel::HalfCutModules.for_modules(1, true);
        assert_eq!(
            model,
            DirectLightModel::Martinez {
                blocks_across: 3,
                block_rows: 2
            }
        );
        // rising 0.3 of the height, over the whole width
        let (share, shaded) = shadow_union(&[[0.0, -0.7 * w]], l, w, Some((3, 2)));
        assert!((share - 0.3).abs() < 1e-12, "{share}");
        assert_eq!(shaded, 3);
        let factor = martinez_factor(1.0 - share, f64::from(shaded), 6.0);
        assert!((factor - model.direct_factor(0.3)).abs() < 1e-12);
        assert!((factor - 0.7 * (1.0 - 3.0 / 7.0)).abs() < 1e-12);
        // the left fifth of the panel, 0.3 of its height up: inside the lower left block
        let (share, shaded) = shadow_union(&[[-0.8 * l, -0.7 * w]], l, w, Some((3, 2)));
        assert!((share - 0.2 * 0.3).abs() < 1e-12, "{share}");
        assert_eq!(shaded, 1);
        // two modules up the slope: the same shadow takes the lower module's lower half, 3 of 12
        let (_, shaded) = shadow_union(&[[0.0, -0.7 * w]], l, w, Some((3, 4)));
        assert_eq!(shaded, 6);
        let (_, shaded) = shadow_union(&[[0.0, -0.9 * w]], l, w, Some((3, 4)));
        assert_eq!(shaded, 3);
        // edge to edge, and a hair over the edge, take nothing
        for overlap in [0.0, 1e-12] {
            let (share, shaded) = shadow_union(&[[l - overlap, 0.0]], l, w, Some((3, 2)));
            assert_eq!(shaded, 0, "{overlap}");
            assert!(share <= 1e-12);
        }
    }

    /// The faces' views against rays: from the same points on each panel of a small array, with the
    /// same weights, a dense cosine-weighted spread of rays about the face's normal, every ray that
    /// meets another panel's quad blocked. The sky and the ground the neighbors hide agree with the
    /// slices on every panel, front and back, at poses off the rows and off the columns
    #[test]
    fn what_the_neighbors_hide_from_each_face_is_what_a_ray_cast_finds() {
        let array = dual(RowGeometry {
            collector_width_m: 2.0,
            pitch_m: 4.0,
            row_length_m: 6.0,
            row_count: 2,
            modules_per_row: 3,
            clearance_height_m: 2.0,
            row_azimuth_deg: 0.0,
            origin_m: Vec2M { x_m: 0.0, y_m: 0.0 },
        });
        let grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        assert_eq!(grid.classes.len(), 6);
        let rays = 4096;
        let golden = 0.5 * (5.0_f64.sqrt() - 1.0);
        let spread: Vec<Vec3> = (0..rays)
            .map(|k| {
                let off = (k as f64 + 0.5) / rays as f64;
                let turn = std::f64::consts::TAU * ((k as f64 * golden) % 1.0);
                [
                    off.sqrt() * turn.cos(),
                    off.sqrt() * turn.sin(),
                    (1.0 - off).sqrt(),
                ]
            })
            .collect();
        let mut worst: f64 = 0.0;
        for (elevation, azimuth) in [(50.0, 150.0), (30.0, 100.0), (65.0, 205.0)] {
            let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
            let front = Axes::front(pose.tilt_deg, pose.surface_azimuth_deg);
            let mut hidden = vec![[0.0; 6]; 6];
            grid.hide(&front, 0, &mut hidden, &mut []);
            grid.hide(&front.back(), 3, &mut hidden, &mut []);
            let panels = quads(&array, elevation, azimuth);
            for (first, axes) in [(0, front), (3, front.back())] {
                for (index, quad) in &panels {
                    let (mut sky, mut ground) = (0.0, 0.0);
                    for &(a, wa) in &grid.points {
                        for &(b, wb) in &grid.points {
                            let from = on_quad(quad, a, b);
                            let (mut up, mut down) = (0usize, 0usize);
                            for s in &spread {
                                let way = [0, 1, 2].map(|i| {
                                    s[0] * axes.edge[i] + s[1] * axes.up[i] + s[2] * axes.normal[i]
                                });
                                if panels
                                    .iter()
                                    .any(|(other, q)| other != index && hits_quad(from, way, q))
                                {
                                    if way[2] > 0.0 {
                                        up += 1;
                                    } else {
                                        down += 1;
                                    }
                                }
                            }
                            sky += wa * wb * up as f64 / rays as f64;
                            ground += wa * wb * down as f64 / rays as f64;
                        }
                    }
                    let got = hidden[*index];
                    worst = worst
                        .max((got[first] - sky).abs())
                        .max((got[first + 1] - ground).abs());
                    assert!(
                        (got[first] - sky).abs() < 2e-3 && (got[first + 1] - ground).abs() < 2e-3,
                        "sun {elevation}/{azimuth}, face {first}, panel {index}: slices {:?}, rays {sky} {ground}",
                        &got[first..first + 2]
                    );
                }
            }
        }
        assert!(worst > 0.0);
    }

    /// The faces' views through the glass and of the neighbors' glass against rays, with the same
    /// array, points and rays: a ray meets the nearest neighbor in its way, what the neighbor hides
    /// is weighted by what the cells keep at the ray's angle, and the ray mirrored off it comes back
    /// past the face's plane to the sky or the ground unless it meets the face's own panel, weighted
    /// by what the neighbor's glass sends back there and what the face's glass keeps of that
    #[test]
    fn what_the_neighbors_glass_shows_each_face_is_what_rays_mirrored_off_them_find() {
        let array = dual(RowGeometry {
            collector_width_m: 2.0,
            pitch_m: 4.0,
            row_length_m: 6.0,
            row_count: 2,
            modules_per_row: 3,
            clearance_height_m: 2.0,
            row_azimuth_deg: 0.0,
            origin_m: Vec2M { x_m: 0.0, y_m: 0.0 },
        });
        let grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        let rays = 4096;
        let golden = 0.5 * (5.0_f64.sqrt() - 1.0);
        // each ray with what the cells keep, what the glass sends back and both at its angle
        let spread: Vec<(Vec3, [f64; 3])> = (0..rays)
            .map(|k| {
                let off = (k as f64 + 0.5) / rays as f64;
                let turn = std::f64::consts::TAU * ((k as f64 * golden) % 1.0);
                let cos = (1.0 - off).sqrt();
                let kept = incidence_modifier(cos);
                let sent_back = reflectance(cos);
                (
                    [off.sqrt() * turn.cos(), off.sqrt() * turn.sin(), cos],
                    [kept, sent_back, sent_back * kept],
                )
            })
            .collect();
        let mut mirrored: f64 = 0.0;
        for (elevation, azimuth) in [(50.0, 150.0), (30.0, 100.0), (65.0, 205.0)] {
            let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
            let front = Axes::front(pose.tilt_deg, pose.surface_azimuth_deg);
            let mut hidden = vec![[0.0; 6]; 6];
            let mut glass = vec![[0.0; 12]; 6];
            grid.hide(&front, 0, &mut hidden, &mut glass);
            grid.hide(&front.back(), 3, &mut hidden, &mut glass);
            let panels = quads(&array, elevation, azimuth);
            for (first, axes) in [(0, front), (3, front.back())] {
                for (index, quad) in &panels {
                    let (along, up) = (sub(quad[1], quad[0]), sub(quad[3], quad[0]));
                    let mut found = [0.0; 6];
                    for &(a, wa) in &grid.points {
                        for &(b, wb) in &grid.points {
                            let from = on_quad(quad, a, b);
                            let mut seen = [0.0; 6];
                            for (s, [kept, sent_back, both]) in &spread {
                                let tangent: Vec3 =
                                    [0, 1, 2].map(|i| s[0] * axes.edge[i] + s[1] * axes.up[i]);
                                let way = [0, 1, 2].map(|i| tangent[i] + s[2] * axes.normal[i]);
                                let nearest = panels
                                    .iter()
                                    .filter(|(other, q)| other != index && hits_quad(from, way, q))
                                    .map(|(_, q)| dot(sub(q[0], from), axes.normal))
                                    .fold(f64::INFINITY, f64::min);
                                if nearest == f64::INFINITY {
                                    continue;
                                }
                                seen[usize::from(way[2] <= 0.0)] += kept;
                                // back to the face's plane, as far again along it
                                let back =
                                    [0, 1, 2].map(|i| from[i] + 2.0 * nearest / s[2] * tangent[i]);
                                let from_corner = sub(back, quad[0]);
                                let own = [along, up].iter().all(|side| {
                                    let share = dot(from_corner, *side) / dot(*side, *side);
                                    (0.0..=1.0).contains(&share)
                                });
                                if !own {
                                    let rises = tangent[2] - s[2] * axes.normal[2] > 0.0;
                                    let at = usize::from(!rises);
                                    seen[2 + at] += sent_back;
                                    seen[4 + at] += both;
                                }
                            }
                            for (found, seen) in found.iter_mut().zip(seen) {
                                *found += wa * wb * seen / rays as f64;
                            }
                        }
                    }
                    // what's hidden to the sampling of the slices, as the plain views are, and the
                    // mirrored views, some 30 times smaller, to 1e-4
                    let got = &glass[*index][2 * first..2 * first + 6];
                    for (k, (got, found)) in got.iter().zip(found).enumerate() {
                        let within = if k < 2 { 2e-3 } else { 1e-4 };
                        assert!(
                            (got - found).abs() < within,
                            "sun {elevation}/{azimuth}, face {first}, panel {index}, {k}: {got} against rays {found}"
                        );
                        mirrored = mirrored.max(if k < 2 { 0.0 } else { found });
                    }
                }
            }
        }
        assert!(mirrored > 5e-3, "{mirrored}");
    }

    /// Panels facing square to their rows stand edge to edge along them, so the lattice under them
    /// is rows that never end, and its ground is the rows' model's: the share of it in the sun is
    /// pvlib's to rounding, and its view of the sky is pvlib's sum over rows out to the floor
    #[test]
    fn the_ground_under_panels_square_to_their_rows_is_the_rows_models_ground() {
        let array = default_dual();
        let grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        let rows = RowSpacing {
            gcr: 3.524 / 9.0,
            height_m: 2.5,
            pitch_m: 9.0,
        };
        for tilt in [0.0, 25.0, 50.0] {
            // facing south, across rows that run east to west
            let front = Axes::front(tilt, 180.0);
            for (zenith, azimuth) in [
                (20.0, 180.0),
                (45.0, 150.0),
                (60.0, 230.0),
                (75.0, 120.0),
                (30.0, 95.0),
            ] {
                let lattice = grid.unshaded_ground(&front, toward(90.0 - zenith, azimuth));
                let phi_deg = solar_projection_tangent(zenith, azimuth, 180.0)
                    .atan()
                    .to_degrees();
                let pvlib = unshaded_ground_fraction(tilt, phi_deg, rows, Span::WHOLE);
                assert!(
                    (lattice - pvlib).abs() < 1e-9,
                    "tilt {tilt}, sun {zenith}/{azimuth}: {lattice} against {pvlib}"
                );
            }
            let floor_deg = 1.0;
            let max_rows = (rows.height_m / (rows.pitch_m * tan_deg(floor_deg))).ceil() as i64;
            let lattice = grid.ground_sky_view(&front, floor_deg);
            let pvlib = vf_ground_sky_2d_integ(tilt, rows, max_rows, Span::WHOLE);
            assert!(
                (lattice - pvlib).abs() < 5e-3,
                "tilt {tilt}: {lattice} against {pvlib}"
            );
        }
    }

    /// The ground under panels turned off their rows, against rays. A wide array stands in for the
    /// lattice that never ends, and the ground points lie over one cell at its middle. A ray toward
    /// the sun from each finds the share of the ground in the sun. A cosine-weighted spread of rays
    /// about the vertical from each finds the ground's view of the sky, a ray blocked where it meets
    /// a panel at or above a floor of 20 degrees, which keeps every panel that counts inside the
    /// array. Both agree with the lattice's at poses well off the rows and off the columns
    #[test]
    fn the_ground_under_panels_turned_off_their_rows_is_what_rays_from_it_find() {
        let (rows, columns) = (5, 27);
        let mut geometry = default_dual().geometry;
        let column_m = geometry.row_length_m / geometry.modules_per_row as f64;
        geometry.row_count = rows;
        geometry.modules_per_row = columns;
        geometry.row_length_m = columns as f64 * column_m;
        let array = dual(geometry);
        let grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        let lattice = grid.lattice;
        let floor_deg = 20.0;
        let rays = 768;
        let golden = 0.5 * (5.0_f64.sqrt() - 1.0);
        let spread: Vec<Vec3> = (0..rays)
            .map(|k| {
                let off = (k as f64 + 0.5) / rays as f64;
                let turn = std::f64::consts::TAU * ((k as f64 * golden) % 1.0);
                [
                    off.sqrt() * turn.cos(),
                    off.sqrt() * turn.sin(),
                    (1.0 - off).sqrt(),
                ]
            })
            .collect();
        for (elevation, azimuth) in [(35.0, 130.0), (20.0, 250.0), (55.0, 205.0)] {
            let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
            let front = Axes::front(pose.tilt_deg, pose.surface_azimuth_deg);
            let sun = toward(elevation, azimuth);
            // each quad with its center and the radius of the sphere about it, so that a ray
            // passing wide of the sphere skips the quad
            let mut middle = None;
            let panels: Vec<(Vec3, f64, [Vec3; 4])> = quads(&array, elevation, azimuth)
                .into_iter()
                .map(|(index, quad)| {
                    let center = [0, 1, 2].map(|i| quad.iter().map(|c| c[i]).sum::<f64>() / 4.0);
                    let radius = quad
                        .iter()
                        .map(|c| dot(sub(*c, center), sub(*c, center)).sqrt())
                        .fold(0.0, f64::max);
                    if index == (rows / 2) * columns + columns / 2 {
                        middle = Some(center);
                    }
                    (center, radius, quad)
                })
                .collect();
            let middle = middle.expect("the panel at the array's middle");
            let blocked = |from: Vec3, way: Vec3| {
                panels.iter().any(|(center, radius, quad)| {
                    let to = sub(*center, from);
                    let along = dot(to, way);
                    dot(to, to) - along * along <= radius * radius && hits_quad(from, way, quad)
                })
            };
            // the array reaches past every panel a ray at the floor's elevation could meet
            let top_m = lattice.height_m + lattice.width_m / 2.0 * sin_deg(pose.tilt_deg);
            let reach_m = top_m / tan_deg(floor_deg) + panels[0].1;
            assert!(reach_m < (rows / 2) as f64 * lattice.pitch_m);
            assert!(reach_m < (columns / 2) as f64 * lattice.column_m);
            let on_ground = |a: f64, b: f64| -> Vec3 {
                [
                    middle[0]
                        + a * lattice.pitch_m * lattice.across[0]
                        + b * lattice.column_m * lattice.along[0],
                    middle[1]
                        + a * lattice.pitch_m * lattice.across[1]
                        + b * lattice.column_m * lattice.along[1],
                    0.0,
                ]
            };

            let n = 64;
            let mut lit = 0;
            for a in 0..n {
                for b in 0..n {
                    let from = on_ground((a as f64 + 0.5) / n as f64, (b as f64 + 0.5) / n as f64);
                    if !blocked(from, sun) {
                        lit += 1;
                    }
                }
            }
            let cast = f64::from(lit) / f64::from(n * n);
            let swept = grid.unshaded_ground(&front, sun);
            assert!(
                cast > 0.2 && cast < 0.95,
                "sun {elevation}/{azimuth}: {cast}"
            );
            assert!(
                (swept - cast).abs() < 2.5e-3,
                "sun {elevation}/{azimuth}: the sweep's {swept} against rays' {cast}"
            );

            let (across_points, along_points) = (12, 6);
            let mut hidden = 0usize;
            for i in 0..across_points {
                for j in 0..along_points {
                    let from = on_ground(
                        (i as f64 + 0.5) / across_points as f64,
                        (j as f64 + 0.5) / along_points as f64,
                    );
                    hidden += spread
                        .iter()
                        .filter(|way| way[2] >= sin_deg(floor_deg) && blocked(from, **way))
                        .count();
                }
            }
            let cast = 1.0 - hidden as f64 / (across_points * along_points * rays) as f64;
            let sliced = grid.ground_sky_view(&front, floor_deg);
            assert!(cast < 0.95, "sun {elevation}/{azimuth}: {cast}");
            assert!(
                (sliced - cast).abs() < 5e-3,
                "sun {elevation}/{azimuth}: the slices' {sliced} against rays' {cast}"
            );
        }
    }

    /// The array's own half-cut modules, set up the way the chain sets them up: two portrait modules
    /// up the default array's slope are 3 blocks across and 4 up. Facing square to its rows at a low
    /// sun, a panel takes the next row's shadow from its lower edge across its whole width and its
    /// columns stand side by side in its plane, so its shade is the rows' model's and so is the
    /// direct light it keeps: whole block rows, as `direct_factor` counts them. The last row has no
    /// row ahead and keeps all of it
    #[test]
    fn the_row_ahead_costs_whole_block_rows_of_the_arrays_own_modules() {
        let array = default_dual();
        let model = DirectLightModel::HalfCutModules.for_modules(2, true);
        let mut grid = PanelGrid::new(&array, model, true).expect("a grid");
        assert_eq!(grid.blocks, Some((3, 4)));
        for elevation in [8.0_f64, 12.0, 16.0, 20.0] {
            let pose = surface_orientation(&array, elevation, 180.0, LATITUDE_DEG);
            assert!((pose.surface_azimuth_deg - 180.0).abs() < 1e-9);
            grid.shade(
                &Axes::front(pose.tilt_deg, pose.surface_azimuth_deg),
                toward(elevation, 180.0),
                grid.blocks,
            );
            // the next row stands 9 m toward the sun, and its shadow falls that far times the
            // sine of the elevation over the sine of the elevation and the tilt short of the panel's
            // upper edge
            let reach = 9.0 * sin_deg(elevation) / sin_deg(elevation + pose.tilt_deg);
            let share = 1.0 - reach / 3.524;
            assert!(share > 0.0 && share < 1.0, "{elevation}: {share}");
            for (c, class) in grid.classes.iter().enumerate() {
                let (want_share, want_factor) = if class.rows_after >= 1 {
                    (share, model.direct_factor(share))
                } else {
                    (0.0, 1.0)
                };
                assert!(
                    (grid.shaded[c] - want_share).abs() < 1e-12,
                    "{elevation}, class {c}: {} against {want_share}",
                    grid.shaded[c]
                );
                assert!(
                    (grid.factors[c] - want_factor).abs() < 1e-12,
                    "{elevation}, class {c}: {} against {want_factor}",
                    grid.factors[c]
                );
            }
        }
    }

    /// The horizon band against rays: from points along each panel's horizontal middle line, rays a
    /// twentieth of a degree above the horizon across the face's half of it, weighted by the cosine
    /// of their azimuth off the way the face looks, every ray that meets another panel's quad
    /// blocked. The share each face sees agrees with the table's on every panel of the default
    /// array, front and back, at poses off the rows and off the columns
    #[test]
    fn the_horizon_band_each_face_sees_is_what_rays_just_above_the_horizon_find() {
        let array = default_dual();
        let grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        let azimuths = 720;
        let mut worst: f64 = 0.0;
        for (elevation, azimuth) in [(50.0, 150.0), (20.0, 100.0), (35.0, 235.0)] {
            let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
            let front = Axes::front(pose.tilt_deg, pose.surface_azimuth_deg);
            let mut hidden = vec![[0.0; 6]; grid.classes.len()];
            grid.hide(&front, 0, &mut hidden, &mut []);
            grid.hide(&front.back(), 3, &mut hidden, &mut []);
            let panels = quads(&array, elevation, azimuth);
            for (first, axes) in [(0, front), (3, front.back())] {
                let facing = axes.normal[1].atan2(axes.normal[0]);
                for (index, quad) in &panels {
                    let mut seen = 0.0;
                    for i in 0..HORIZON_POINTS {
                        // the panel's horizontal middle line, which runs along its edge
                        let along = (i as f64 + 0.5) / HORIZON_POINTS as f64;
                        let from = on_quad(quad, along, 0.5);
                        for k in 0..azimuths {
                            // even steps of the sine of the azimuth off the facing, so each ray
                            // carries the same share of the cosine-weighted band
                            let sine = -1.0 + 2.0 * (k as f64 + 0.5) / azimuths as f64;
                            let off = sine.asin();
                            let (east, north) = ((facing + off).cos(), (facing + off).sin());
                            let rise = 0.05_f64.to_radians();
                            let way = [east * rise.cos(), north * rise.cos(), rise.sin()];
                            if !panels
                                .iter()
                                .any(|(other, q)| other != index && hits_quad(from, way, q))
                            {
                                seen += 1.0;
                            }
                        }
                    }
                    let rays = (HORIZON_POINTS * azimuths) as f64;
                    let share = seen / rays;
                    let table = 1.0 - hidden[*index][first + 2];
                    worst = worst.max((share - table).abs());
                    assert!(
                        (share - table).abs() < 5e-3,
                        "sun {elevation}/{azimuth}, face {first}, panel {index}: {table} against rays {share}"
                    );
                }
            }
        }
        assert!(worst > 0.0);
    }

    /// The pose table's nodes read the ground's view of the sky that rows never ending let through.
    /// Panels square to their rows stand edge to edge along them, so their lattice is such rows, and
    /// pvlib's sum over 200 rows either side is the answer to within 1e-5. The nodes read it to the
    /// sampling of the cell, up to 0.0025 on level panels, and the sky under the floor, which counts
    /// as open, up to 0.0012 more. A floor of 5 degrees would read 0.007 high at 40 degrees of tilt
    #[test]
    fn the_tables_ground_sees_what_rows_that_never_end_let_through() {
        let array = default_dual();
        let grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        let rows = RowSpacing {
            gcr: 3.524 / 9.0,
            height_m: 2.5,
            pitch_m: 9.0,
        };
        for tilt_index in [0, 2, 4] {
            // facing a quarter turn from the rows, which run east to west: south
            let node = grid.node(tilt_index, 9);
            let tilt = tilt_index as f64 * TABLE_STEP_DEG;
            let endless = vf_ground_sky_2d_integ(tilt, rows, 200, Span::WHOLE);
            assert!(
                (node.ground_sky - endless).abs() < 5e-3,
                "tilt {tilt}: {} against {endless}",
                node.ground_sky
            );
        }
    }

    /// Between its nodes the table reads what the neighbors hide at the pose itself, to within what
    /// reading a curve straight across 10 degrees costs, which is most in the middle of a cell and
    /// under 0.003 there on the default array: at poses a fifth of a step from a node in tilt and in
    /// the facing azimuth and at the middle of a cell, every class, both faces. Read with its tilt
    /// weights the wrong way round, the table misses by 0.01 at the poses off the middle
    #[test]
    fn the_table_reads_between_its_nodes_what_the_views_at_the_pose_are() {
        let array = default_dual();
        let mut grid = PanelGrid::new(&array, DirectLightModel::Linear, true).expect("a grid");
        let mut worst: f64 = 0.0;
        for (tilt, off_rows) in [(32.0, 48.0), (38.0, 122.0), (45.0, 205.0), (52.0, 297.0)] {
            grid.read_table(tilt, off_rows);
            let front = Axes::front(tilt, array.geometry.row_azimuth_deg + off_rows);
            let mut exact = vec![[0.0; 6]; grid.classes.len()];
            grid.hide(&front, 0, &mut exact, &mut []);
            grid.hide(&front.back(), 3, &mut exact, &mut []);
            for (read, want) in grid.hidden.iter().zip(&exact) {
                for (got, want) in read.iter().zip(want) {
                    worst = worst.max((got - want).abs());
                }
            }
        }
        assert!(worst < 5e-3, "{worst}");
    }

    /// A side is looked at in 11 places at most, whatever its length and its step, so the classes fit
    /// the set's bits, and the places stand for each of its positions once
    #[test]
    fn the_places_looked_at_fit_the_cap_and_stand_for_every_panel() {
        for step_m in [0.3, 1.134, 4.0, 9.0, 40.0] {
            for count in (1..400).chain([999, 5000]) {
                let side = places(count, step_m, false);
                assert!(
                    side.len() * side.len() <= CLASS_CAP,
                    "{count} at {step_m} m: {}",
                    side.len()
                );
                let panels: f64 = side.iter().map(|place| place.1).sum();
                assert!(
                    (panels / count as f64 - 1.0).abs() < 1e-12,
                    "{count} at {step_m} m: {panels}"
                );
                assert!(side.iter().all(|place| place.1 > 0.0));
            }
        }
    }

    /// An array past the cap, read from a sample of its panels, against the same array with a class
    /// for every panel that sees every other one, half of them at a time. Hour by hour the front is
    /// within 0.1% and the back within 0.3%
    #[test]
    fn a_sample_of_a_large_arrays_panels_reads_what_all_of_them_do() {
        let mut array = default_dual();
        (array.geometry.row_count, array.geometry.modules_per_row) = (8, 20);
        array.geometry.row_length_m = 20.0 * 1.134;
        let model = DirectLightModel::HalfCutModules.for_modules(2, true);
        let mut sample = PanelGrid::new(&array, model, true).expect("a grid");
        let side = |count, step_m| places(count, step_m, true);
        let every = classes_of(&side(8, 9.0), &side(20, 1.134), 80.0);
        assert_eq!(every.len(), 160);
        let mut halves: Vec<PanelGrid> = every
            .chunks(80)
            .map(|half| PanelGrid::of_classes(sample.lattice, half.to_vec(), None, model, true))
            .collect();
        let ground = Ground {
            albedo: 0.2,
            rear_reflectance: 0.05,
        };
        let sky = SkyLight {
            dni_wm2: 600.0,
            ghi_wm2: 400.0,
            circumsolar_normal_wm2: 60.0,
            even_wm2: 90.0,
            horizon_wm2: 15.0,
        };
        for (elevation, azimuth) in [
            (6.0, 110.0),
            (12.0, 120.0),
            (20.0, 140.0),
            (30.0, 180.0),
            (40.0, 90.0),
            (60.0, 200.0),
        ] {
            let pose = surface_orientation(&array, elevation, azimuth, LATITUDE_DEG);
            let sun = Sun {
                azimuth_deg: azimuth,
                apparent_zenith_deg: 90.0 - elevation,
                geometric_zenith_deg: 90.0 - elevation,
            };
            let read = sample.light(&pose, sun, sky, ground);
            let parts: Vec<GridLight> = halves
                .iter_mut()
                .map(|half| half.light(&pose, sun, sky, ground))
                .collect();
            let mean = |of: fn(&GridLight) -> f64| (of(&parts[0]) + of(&parts[1])) / 2.0;
            for (of, within) in [
                ((|light| light.front_wm2) as fn(&GridLight) -> f64, 0.001),
                (|light| light.front_through_wm2, 0.001),
                (|light| light.back_wm2, 0.003),
                (|light| light.back_through_wm2, 0.003),
            ] {
                let (got, want) = (of(&read), mean(of));
                assert!(
                    (got / want - 1.0).abs() < within,
                    "{elevation}, {azimuth}: {got} against {want}"
                );
            }
        }
    }

    /// Gauss-Legendre's nodes integrate every polynomial up to degree 2n - 1 exactly
    #[test]
    fn the_gauss_legendre_nodes_integrate_polynomials_exactly() {
        for n in [1, 2, 6, 8] {
            let nodes = gauss_legendre(n);
            for power in 0..2 * n {
                let sum: f64 = nodes.iter().map(|(x, w)| w * x.powi(power as i32)).sum();
                let want = 1.0 / (power as f64 + 1.0);
                assert!((sum - want).abs() < 1e-14, "{n} {power}: {sum}");
            }
        }
    }
}
