use crate::text::{Point, Rect};

pub(crate) fn rect_corners(rect: &Rect) -> Vec<Point> {
    vec![
        Point {
            x: rect.left,
            y: rect.top,
        },
        Point {
            x: rect.right,
            y: rect.top,
        },
        Point {
            x: rect.right,
            y: rect.bottom,
        },
        Point {
            x: rect.left,
            y: rect.bottom,
        },
    ]
}

pub(crate) fn union<'a>(rects: impl IntoIterator<Item = &'a Rect>) -> Option<Rect> {
    rects.into_iter().copied().reduce(|covering, rect| Rect {
        left: covering.left.min(rect.left),
        top: covering.top.min(rect.top),
        right: covering.right.max(rect.right),
        bottom: covering.bottom.max(rect.bottom),
    })
}

#[cfg(any(
    test,
    target_os = "windows",
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
pub(crate) fn fitted(width: u32, height: u32, limit: u32) -> Option<(u32, u32)> {
    let longest = width.max(height);
    if longest <= limit {
        return None;
    }
    let shrink = |side: u32| {
        let scaled = u64::from(side) * u64::from(limit) / u64::from(longest);
        (scaled as u32).max(1)
    };
    Some((shrink(width), shrink(height)))
}

#[cfg(any(test, target_vendor = "apple", target_os = "windows"))]
pub(crate) fn bounding(points: &[Point]) -> Rect {
    let spots: Vec<Rect> = points
        .iter()
        .map(|point| Rect {
            left: point.x,
            top: point.y,
            right: point.x,
            bottom: point.y,
        })
        .collect();
    union(&spots).unwrap_or_default()
}

#[cfg(any(
    test,
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
pub(crate) fn angle_of(x: f32, y: f32) -> f32 {
    y.atan2(x).to_degrees()
}

#[cfg(any(test, target_os = "android"))]
pub(crate) fn exif_turn(orientation: i32) -> (f32, bool) {
    match orientation {
        2 => (0.0, true),
        3 => (180.0, false),
        4 => (180.0, true),
        5 => (90.0, true),
        6 => (90.0, false),
        7 => (270.0, true),
        8 => (270.0, false),
        _ => (0.0, false),
    }
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn rotate_about(x: f64, y: f64, center: (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (x - center.0, y - center.1);
    (
        center.0 + dx * cos - dy * sin,
        center.1 + dx * sin + dy * cos,
    )
}

#[cfg(any(
    test,
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Span {
    pub min: f32,
    pub max: f32,
}

#[cfg(any(
    test,
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
impl Span {
    pub fn of(values: impl IntoIterator<Item = f32>) -> Option<Self> {
        values.into_iter().fold(None, |span: Option<Self>, value| {
            Some(match span {
                None => Self {
                    min: value,
                    max: value,
                },
                Some(span) => Self {
                    min: span.min.min(value),
                    max: span.max.max(value),
                },
            })
        })
    }
}

#[cfg(any(
    test,
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Baseline {
    x: f32,
    y: f32,
}

#[cfg(any(
    test,
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
))]
impl Baseline {
    pub fn towards(x: f32, y: f32) -> Self {
        let length = x.hypot(y);
        if length == 0.0 {
            return Self { x: 1.0, y: 0.0 };
        }
        let sign = if x < 0.0 { -1.0 } else { 1.0 };
        Self {
            x: sign * x / length,
            y: sign * y / length,
        }
    }

    pub fn angle(self) -> f32 {
        angle_of(self.x, self.y)
    }

    pub fn along(self, x: f32, y: f32) -> f32 {
        x * self.x + y * self.y
    }

    pub fn across(self, x: f32, y: f32) -> f32 {
        y * self.x - x * self.y
    }

    pub fn point(self, along: f32, across: f32) -> Point {
        Point {
            x: (along * self.x - across * self.y).round() as i32,
            y: (along * self.y + across * self.x).round() as i32,
        }
    }

    pub fn quad(self, along: Span, across: Span) -> Vec<Point> {
        vec![
            self.point(along.min, across.min),
            self.point(along.max, across.min),
            self.point(along.max, across.max),
            self.point(along.min, across.max),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_picture_is_fitted_inside_the_engine_limit() {
        assert_eq!(fitted(2_600, 100, 2_600), None);
        assert_eq!(fitted(10_800, 3_120, 2_600), Some((2_600, 751)));
        assert_eq!(fitted(1, 9_000, 2_600), Some((1, 2_600)));
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn pairs(points: &[Point]) -> Vec<(i32, i32)> {
        points.iter().map(|point| (point.x, point.y)).collect()
    }

    #[test]
    fn corners_go_clockwise_from_the_top_left() {
        assert_eq!(
            pairs(&rect_corners(&rect(1, 2, 5, 7))),
            [(1, 2), (5, 2), (5, 7), (1, 7)]
        );
    }

    #[test]
    fn the_union_covers_every_rect_and_nothing_has_none() {
        let rects = [rect(0, 0, 10, 10), rect(5, 5, 20, 30)];
        assert_eq!(union(&rects), Some(rect(0, 0, 20, 30)));
        assert_eq!(union(&[]), None);
        assert_eq!(bounding(&[]), Rect::default());
        assert_eq!(
            bounding(&[Point { x: 4, y: -1 }, Point { x: -2, y: 9 }]),
            rect(-2, -1, 4, 9)
        );
    }

    #[test]
    fn a_positive_angle_turns_clockwise_on_screen() {
        let (x, y) = rotate_about(20.0, 10.0, (10.0, 10.0), 90.0);
        assert!(
            (x - 10.0).abs() < 1e-9 && (y - 20.0).abs() < 1e-9,
            "{x} {y}"
        );
        assert!((angle_of(1.0, 1.0) - 45.0).abs() < 1e-4);
    }

    #[test]
    fn every_exif_orientation_turns_the_stored_pixels_upright() {
        let stored_corner = |orientation: i32| {
            let (degrees, mirrored) = exif_turn(orientation);
            let (x, y) = rotate_about(1.0, 0.0, (0.0, 0.0), f64::from(degrees));
            let x = if mirrored { -x } else { x };
            (x.round() as i32, y.round() as i32)
        };
        let turned: Vec<(i32, i32)> = (1..=8).map(stored_corner).collect();
        assert_eq!(
            turned,
            [
                (1, 0),
                (-1, 0),
                (-1, 0),
                (1, 0),
                (0, 1),
                (0, 1),
                (0, -1),
                (0, -1)
            ]
        );
        assert_eq!(exif_turn(0), (0.0, false));
    }

    #[test]
    fn a_tilted_baseline_gives_a_tilted_quad() {
        let baseline = Baseline::towards(-4.0, -3.0);
        assert!((baseline.angle() - 36.87).abs() < 0.01);
        let along = Span::of([0.0, 50.0]).unwrap();
        let across = Span::of([10.0, 0.0]).unwrap();
        assert_eq!(
            pairs(&baseline.quad(along, across)),
            [(0, 0), (40, 30), (34, 38), (-6, 8)]
        );
        assert!((baseline.along(40.0, 30.0) - 50.0).abs() < 1e-4);
        assert!(baseline.across(40.0, 30.0).abs() < 1e-4);
    }

    #[test]
    fn an_empty_direction_is_level_text() {
        assert_eq!(Baseline::towards(0.0, 0.0).angle(), 0.0);
        assert_eq!(Span::of([]), None);
    }
}
