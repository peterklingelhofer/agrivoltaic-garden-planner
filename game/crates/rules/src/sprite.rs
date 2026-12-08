//! A planting's sprite as plain values (DESIGN.md 4.1): a few shapes in meters around the planting's
//! spot, drawn side on with north as up, from the catalog's habit and canopy shape. The app draws
//! them and picks their colors: the habit group's for leaves and a darker one for wood, darker
//! still while the bed wants water, and gray once a frost took the planting.
//!
//! One sprite stands for a whole planting, so it's drawn to the bed's room and not to scale. The
//! catalog's typical height and width give its proportions, and it fills `ROOM_M` once ripe in the
//! direction they limit. However narrow the catalog's proportions, a sprite is at least
//! `MIN_WIDTH_SHARE` of the room's width, so a tall, narrow crop such as barley reads on the plot

use agv_agro::types::{CanopyShape, Crop, PlantHabit};

use crate::garden::{GamePlanting, Garden};

/// What a ripe sprite fills, across and tall, in meters: a 3 by 1.2 m bed with 0.1 m to spare
pub const ROOM_M: [f64; 2] = [2.8, 1.0];

/// A sprite's size at sowing, as a share of its size at ripeness
pub const SPROUT: f64 = 0.25;

/// The narrowest a sprite's box is, as a share of the room's width: of `ROOM_M` once ripe, and of
/// the room scaled down with the sprite before that. The catalog's proportions shape the box above
/// this floor, and a narrower crop keeps its height and is drawn this wide. Every habit's marks
/// reach the box's sides but a clumping grass's, whose outer blades lean in by less than a blade's
/// width
pub const MIN_WIDTH_SHARE: f64 = 0.35;

/// Which part of the plant a shape is, which the app colors
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// Leaves and blades, in the habit group's color
    Leaf,
    /// Stems, trunks, canes, runners and stakes
    Wood,
}

/// One shape in meters from the planting's spot, `x` east and `y` north
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Ellipse {
        center: [f64; 2],
        size: [f64; 2],
    },
    Rectangle {
        center: [f64; 2],
        size: [f64; 2],
    },
    Triangle {
        corners: [[f64; 2]; 3],
    },
    /// A line `width` thick from `from` to `to`, its ends cut square
    Stem {
        from: [f64; 2],
        to: [f64; 2],
        width: f64,
    },
}

impl Shape {
    /// Its southwest and northeast corners
    fn bounds(&self) -> ([f64; 2], [f64; 2]) {
        let around = |points: &[[f64; 2]]| {
            points.iter().fold(
                ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                |(low, high), point| {
                    (
                        [low[0].min(point[0]), low[1].min(point[1])],
                        [high[0].max(point[0]), high[1].max(point[1])],
                    )
                },
            )
        };
        match *self {
            Shape::Ellipse { center, size } | Shape::Rectangle { center, size } => (
                [center[0] - size[0] / 2.0, center[1] - size[1] / 2.0],
                [center[0] + size[0] / 2.0, center[1] + size[1] / 2.0],
            ),
            Shape::Triangle { corners } => around(&corners),
            Shape::Stem { from, to, width } => {
                let along = [to[0] - from[0], to[1] - from[1]];
                let length = along[0].hypot(along[1]).max(f64::MIN_POSITIVE);
                let side = [
                    -along[1] / length * width / 2.0,
                    along[0] / length * width / 2.0,
                ];
                around(&[
                    [from[0] + side[0], from[1] + side[1]],
                    [from[0] - side[0], from[1] - side[1]],
                    [to[0] + side[0], to[1] + side[1]],
                    [to[0] - side[0], to[1] - side[1]],
                ])
            }
        }
    }
}

/// A shape and its paint
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub paint: Paint,
}

/// A planting's sprite
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteSpec {
    /// Back to front
    pub marks: Vec<Mark>,
}

/// A rectangle of the sprite's box, its west, south, east and north edges
#[derive(Debug, Clone, Copy)]
struct Area {
    west: f64,
    south: f64,
    east: f64,
    north: f64,
}

/// The leaves in an area, by the canopy's shape: a vase spreads up from its point, a cone narrows
/// to its tip, and every other canopy is an ellipse
fn canopy(shape: CanopyShape, area: Area) -> Mark {
    let middle = (area.west + area.east) / 2.0;
    let shape = match shape {
        CanopyShape::Vase => Shape::Triangle {
            corners: [
                [area.west, area.north],
                [area.east, area.north],
                [middle, area.south],
            ],
        },
        CanopyShape::Cone => Shape::Triangle {
            corners: [
                [area.west, area.south],
                [area.east, area.south],
                [middle, area.north],
            ],
        },
        CanopyShape::Sphere
        | CanopyShape::Hemisphere
        | CanopyShape::Ellipsoid
        | CanopyShape::Cylinder
        | CanopyShape::Columnar
        | CanopyShape::Spreading
        | CanopyShape::FlatDisc
        | CanopyShape::Irregular => Shape::Ellipse {
            center: [middle, (area.south + area.north) / 2.0],
            size: [area.east - area.west, area.north - area.south],
        },
    };
    Mark {
        shape,
        paint: Paint::Leaf,
    }
}

fn stem(from: [f64; 2], to: [f64; 2], width: f64, paint: Paint) -> Mark {
    Mark {
        shape: Shape::Stem { from, to, width },
        paint,
    }
}

impl SpriteSpec {
    /// The crop's sprite at `growth`, 0 at sowing and 1 at ripeness, centered on the planting's
    /// spot with the plant standing on its south edge
    pub fn for_crop(crop: &Crop, growth: f64) -> SpriteSpec {
        let footprint = &crop.footprint;
        let width_m = footprint.width_m.typical_m.max(0.01);
        let height_m = footprint.height_m.typical_m.max(0.01);
        let fill = (ROOM_M[0] / width_m).min(ROOM_M[1] / height_m);
        let ripe = [
            (width_m * fill).max(MIN_WIDTH_SHARE * ROOM_M[0]),
            height_m * fill,
        ];
        let scale = SPROUT + (1.0 - SPROUT) * growth.clamp(0.0, 1.0);
        let (w, h) = (ripe[0] * scale, ripe[1] * scale);
        let (west, east, ground, top) = (-w / 2.0, w / 2.0, -h / 2.0, h / 2.0);
        let thick = (0.12 * w.min(h)).clamp(0.01, 0.05);
        let shape = footprint.canopy_shape;
        let above = |share: f64| ground + share * h;
        let box_from = |south: f64| Area {
            west,
            south,
            east,
            north: top,
        };
        // a runner, a vine or a rhizome along the ground, its underside on the ground
        let along_ground = stem(
            [west, ground + thick / 2.0],
            [east, ground + thick / 2.0],
            thick,
            Paint::Wood,
        );
        let marks = match footprint.habit {
            PlantHabit::Rosette => vec![canopy(shape, box_from(ground))],
            PlantHabit::Groundcover => vec![along_ground, canopy(shape, box_from(above(0.12)))],
            PlantHabit::ViningGround => vec![
                along_ground,
                canopy(
                    shape,
                    Area {
                        west,
                        south: above(0.1),
                        east: west + 0.6 * w,
                        north: top - 0.15 * h,
                    },
                ),
                canopy(
                    shape,
                    Area {
                        west: east - 0.6 * w,
                        south: above(0.1),
                        east,
                        north: top,
                    },
                ),
            ],
            PlantHabit::Rhizomatous => vec![
                along_ground,
                canopy(
                    shape,
                    Area {
                        west: west + 0.1 * w,
                        south: above(0.15),
                        east: east - 0.1 * w,
                        north: top,
                    },
                ),
            ],
            PlantHabit::Bush => vec![
                stem([0.0, ground], [0.0, above(0.3)], thick, Paint::Wood),
                canopy(shape, box_from(above(0.15))),
            ],
            PlantHabit::UprightHerb => vec![
                stem([0.0, ground], [0.0, above(0.5)], thick, Paint::Wood),
                canopy(shape, box_from(above(0.3))),
            ],
            // a blade's tip half its width from the box's side and top, which a leaning blade's
            // corners stay inside
            PlantHabit::ClumpingGrass => (0..5)
                .map(|blade| {
                    let tip = west + thick / 2.0 + f64::from(blade) * (w - thick) / 4.0;
                    stem(
                        [0.0, ground + thick / 2.0],
                        [tip, top - thick / 2.0],
                        thick,
                        Paint::Leaf,
                    )
                })
                .collect(),
            // the stake stands the plant's full height, and the leaves stop short of its top
            PlantHabit::ViningTrellised => vec![
                Mark {
                    shape: Shape::Rectangle {
                        center: [0.0, 0.0],
                        size: [thick, h],
                    },
                    paint: Paint::Wood,
                },
                canopy(
                    shape,
                    Area {
                        west,
                        south: ground,
                        east,
                        north: top - 0.12 * h,
                    },
                ),
            ],
            // the canes fan out in front of their leaves
            PlantHabit::Caned => {
                let mut marks = vec![canopy(shape, box_from(above(0.25)))];
                for tip in [west + thick, 0.0, east - thick] {
                    marks.push(stem(
                        [0.0, ground + thick / 2.0],
                        [tip, top - thick],
                        thick,
                        Paint::Wood,
                    ));
                }
                marks
            }
            PlantHabit::ColumnarTree | PlantHabit::VaseTree | PlantHabit::SpreadingTree => {
                let trunk = (footprint.canopy_base_height_m / height_m).clamp(0.2, 0.5) * h;
                vec![
                    stem([0.0, ground], [0.0, ground + trunk], thick, Paint::Wood),
                    canopy(shape, box_from(ground + 0.85 * trunk)),
                ]
            }
        };
        SpriteSpec { marks }
    }

    /// The southwest and northeast corners of the box every mark lies inside, in meters from the
    /// planting's spot
    pub fn bounds(&self) -> ([f64; 2], [f64; 2]) {
        self.marks.iter().map(|mark| mark.shape.bounds()).fold(
            ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |(low, high), (west_south, east_north)| {
                (
                    [low[0].min(west_south[0]), low[1].min(west_south[1])],
                    [high[0].max(east_north[0]), high[1].max(east_north[1])],
                )
            },
        )
    }
}

/// How far a planting has come toward maturity, 0 to 1: its degree-days over the crop's figure,
/// and 1 once it's ripe. A crop with no thermal figure ripens by its harvest window alone, so it
/// reads 0 until its first window opens and 1 from then on, which keeps a perennial full-grown
/// once picked. A perennial standing on from an earlier season is full-grown
pub fn growth(garden: &Garden, planting: &GamePlanting) -> f32 {
    if planting.ready || planting.seasons_stood > 0 {
        return 1.0;
    }
    let window_opened = f64::from(garden.day) >= planting.planting.harvest_start_day;
    garden
        .library
        .crop(&planting.planting.crop_id)
        .and_then(|crop| crop.thermal)
        .filter(|thermal| thermal.gdd_to_maturity > 0.0)
        .map_or(if window_opened { 1.0 } else { 0.0 }, |thermal| {
            (planting.gdd / thermal.gdd_to_maturity).clamp(0.0, 1.0) as f32
        })
}

/// The five groups the plot's marks take their color from, out of the catalog's twelve habits
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HabitGroup {
    Leaves,
    Upright,
    Bush,
    Vine,
    Tree,
}

pub fn habit_group(habit: PlantHabit) -> HabitGroup {
    match habit {
        PlantHabit::Rosette | PlantHabit::Groundcover => HabitGroup::Leaves,
        PlantHabit::UprightHerb | PlantHabit::ClumpingGrass | PlantHabit::Rhizomatous => {
            HabitGroup::Upright
        }
        PlantHabit::Bush | PlantHabit::Caned => HabitGroup::Bush,
        PlantHabit::ViningGround | PlantHabit::ViningTrellised => HabitGroup::Vine,
        PlantHabit::ColumnarTree | PlantHabit::VaseTree | PlantHabit::SpreadingTree => {
            HabitGroup::Tree
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garden::Garden;

    #[test]
    fn every_habits_sprite_stays_inside_its_bed_at_sowing_and_at_ripeness() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let bed = garden.beds[0].footprint;
        let spot = [bed.x + bed.width / 2.0, bed.y + bed.length / 2.0];
        let mut habits: Vec<PlantHabit> = Vec::new();
        for crop in &garden.library.crops {
            if habits.contains(&crop.footprint.habit) {
                continue;
            }
            habits.push(crop.footprint.habit);
            let sizes = [0.0, 1.0].map(|growth| {
                let spec = SpriteSpec::for_crop(crop, growth);
                assert!(!spec.marks.is_empty());
                let (low, high) = spec.bounds();
                assert!(
                    spot[0] + low[0] >= bed.x - 1e-9
                        && spot[1] + low[1] >= bed.y - 1e-9
                        && spot[0] + high[0] <= bed.x + bed.width + 1e-9
                        && spot[1] + high[1] <= bed.y + bed.length + 1e-9,
                    "{} at growth {growth} reaches {low:?} to {high:?} from the bed's middle",
                    crop.id
                );
                (high[0] - low[0]) * (high[1] - low[1])
            });
            assert!(sizes[1] > sizes[0], "{} doesn't grow", crop.id);
            // ripe, it fills the room in one direction and stays inside it in the other
            let (low, high) = SpriteSpec::for_crop(crop, 1.0).bounds();
            let (across, tall) = (high[0] - low[0], high[1] - low[1]);
            assert!(
                across <= ROOM_M[0] + 1e-9 && tall <= ROOM_M[1] + 1e-9,
                "{}",
                crop.id
            );
            assert!(
                (across - ROOM_M[0]).abs() < 0.06 || (tall - ROOM_M[1]).abs() < 0.06,
                "{} is {across:.2} by {tall:.2} m",
                crop.id
            );
        }
        assert_eq!(habits.len(), 12, "the catalog holds every habit");
    }

    #[test]
    fn no_sprite_draws_narrower_than_its_share_of_the_room_and_wider_ones_keep_their_proportions() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let bed = garden.beds[0].footprint;
        let spot = [bed.x + bed.width / 2.0, bed.y + bed.length / 2.0];
        let mut floored = Vec::new();
        for crop in &garden.library.crops {
            // a grass's outer blades lean in from its box's sides by less than a blade's width,
            // which is 0.05 m at the most
            let lean = if crop.footprint.habit == PlantHabit::ClumpingGrass {
                0.05
            } else {
                0.0
            };
            for growth in [0.0, 0.5, 1.0] {
                let scale = SPROUT + (1.0 - SPROUT) * growth;
                let floor = MIN_WIDTH_SHARE * ROOM_M[0] * scale;
                let (low, high) = SpriteSpec::for_crop(crop, growth).bounds();
                let (across, tall) = (high[0] - low[0], high[1] - low[1]);
                assert!(
                    across >= floor - lean - 1e-9,
                    "{} at growth {growth} is {across:.2} m across",
                    crop.id
                );
                assert!(
                    spot[0] + low[0] >= bed.x - 1e-9
                        && spot[1] + low[1] >= bed.y - 1e-9
                        && spot[0] + high[0] <= bed.x + bed.width + 1e-9
                        && spot[1] + high[1] <= bed.y + bed.length + 1e-9,
                    "{} at growth {growth} leaves its bed",
                    crop.id
                );
                // at the floor the catalog's height stands, and above it the catalog's shape
                let footprint = &crop.footprint;
                let catalog = footprint.width_m.typical_m / footprint.height_m.typical_m;
                if across > floor + 1e-9 {
                    assert!(
                        (across / tall / catalog - 1.0).abs() < 0.15,
                        "{} is {across:.2} by {tall:.2} m against the catalog's {catalog:.2}",
                        crop.id
                    );
                } else if growth == 1.0 {
                    floored.push(crop.id.as_str());
                }
            }
        }
        println!(
            "{} crops draw at the floor: {}",
            floored.len(),
            floored.join(", ")
        );
        assert!(floored.contains(&"barley"), "barley is a narrow one");
        assert!(
            !floored.contains(&"squash-winter"),
            "a vine on the ground is wide"
        );
    }

    #[test]
    fn a_stem_reaches_past_its_ends_by_nothing_and_past_its_sides_by_half_its_width() {
        let upright = Shape::Stem {
            from: [0.0, 0.0],
            to: [0.0, 1.0],
            width: 0.1,
        };
        assert_eq!(upright.bounds(), ([-0.05, 0.0], [0.05, 1.0]));
        let level = Shape::Stem {
            from: [-1.0, 0.0],
            to: [1.0, 0.0],
            width: 0.2,
        };
        let (low, high) = level.bounds();
        assert!((low[1] + 0.1).abs() < 1e-12 && (high[1] - 0.1).abs() < 1e-12);
        assert_eq!((low[0], high[0]), (-1.0, 1.0));
    }
}
