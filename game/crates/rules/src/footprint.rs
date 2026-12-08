//! A rectangle on the plot, which is every bed, the row and the plot itself

use agv_agro::types::{Polygon2D, Vec2M};
use serde::{Deserialize, Serialize};

/// A rectangle on the ground in meters, `x` east and `y` north of the plot's southwest corner
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Footprint {
    pub x: f64,
    pub y: f64,
    /// East to west
    pub width: f64,
    /// North to south
    pub length: f64,
}

impl Footprint {
    pub fn area(&self) -> f64 {
        self.width * self.length
    }

    /// Whether `other` lies wholly inside this one
    pub fn contains(&self, other: &Footprint) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.width <= self.x + self.width
            && other.y + other.length <= self.y + self.length
    }

    /// Whether the two share ground. Edges that only touch don't count
    pub fn overlaps(&self, other: &Footprint) -> bool {
        self.overlap_area(other) > 0.0
    }

    /// The ground the two share in square meters, 0 where they only touch or stand apart
    pub fn overlap_area(&self, other: &Footprint) -> f64 {
        let east = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let north = (self.y + self.length).min(other.y + other.length) - self.y.max(other.y);
        east.max(0.0) * north.max(0.0)
    }

    /// The share of this rectangle's ground that `other` covers, 0 to 1
    pub fn share_inside(&self, other: &Footprint) -> f64 {
        if self.area() <= 0.0 {
            0.0
        } else {
            (self.overlap_area(other) / self.area()).clamp(0.0, 1.0)
        }
    }

    /// The planner's polygon of this rectangle, counterclockwise from the southwest corner as the
    /// planner draws a bed
    pub fn polygon(&self) -> Polygon2D {
        let corner = |x_m: f64, y_m: f64| Vec2M { x_m, y_m };
        Polygon2D {
            exterior: vec![
                corner(self.x, self.y),
                corner(self.x + self.width, self.y),
                corner(self.x + self.width, self.y + self.length),
                corner(self.x, self.y + self.length),
            ],
            holes: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BED: Footprint = Footprint {
        x: 1.0,
        y: 1.0,
        width: 3.0,
        length: 1.2,
    };

    #[test]
    fn a_rectangle_inside_another_is_contained_and_overlaps_it() {
        let plot = Footprint {
            x: 0.0,
            y: 0.0,
            width: 12.0,
            length: 10.0,
        };
        assert!(plot.contains(&BED));
        assert!(!BED.contains(&plot));
        assert!(plot.overlaps(&BED));
        assert!((plot.overlap_area(&BED) - BED.area()).abs() < 1e-12);
        assert_eq!(BED.share_inside(&plot), 1.0);
    }

    #[test]
    fn edges_that_only_touch_share_no_ground() {
        let east = Footprint { x: 4.0, ..BED };
        assert!(!BED.overlaps(&east));
        assert_eq!(BED.overlap_area(&east), 0.0);
        assert_eq!(BED.share_inside(&east), 0.0);
    }

    #[test]
    fn a_bed_half_over_a_strip_has_half_its_ground_inside() {
        let strip = Footprint {
            x: 2.5,
            y: -5.0,
            width: 10.0,
            length: 20.0,
        };
        assert!((BED.share_inside(&strip) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn the_polygon_runs_counterclockwise_from_the_southwest_corner() {
        let polygon = BED.polygon();
        let corners: Vec<(f64, f64)> = polygon
            .exterior
            .iter()
            .map(|corner| (corner.x_m, corner.y_m))
            .collect();
        assert_eq!(corners, [(1.0, 1.0), (4.0, 1.0), (4.0, 2.2), (1.0, 2.2)]);
        assert!(polygon.holes.is_empty());
    }
}
