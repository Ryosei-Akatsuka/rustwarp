// Vertical outline geometry derived from Scratch Blocks, core/block_render_svg_vertical.js.
// Copyright 2012 Google Inc. Licensed under the Apache License, Version 2.0.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::definitions::Shape;

pub(crate) const GRID_UNIT: f32 = 4.0;
pub(crate) const PADDING: f32 = 2.0 * GRID_UNIT;
pub(crate) const STACK_WIDTH: f32 = 16.0 * GRID_UNIT;
pub(crate) const STACK_HEIGHT: f32 = 12.0 * GRID_UNIT;
pub(crate) const REPORTER_WIDTH: f32 = 12.0 * GRID_UNIT;
pub(crate) const REPORTER_HEIGHT: f32 = 10.0 * GRID_UNIT;
pub(crate) const SHADOW_WIDTH: f32 = 10.0 * GRID_UNIT;
pub(crate) const SHADOW_HEIGHT: f32 = 8.0 * GRID_UNIT;
pub(crate) const MOUTH_WIDTH: f32 = 40.0 * GRID_UNIT;
pub(crate) const MOUTH_HEIGHT: f32 = 6.0 * GRID_UNIT;
pub(crate) const MOUTH_FOOT: f32 = 8.0 * GRID_UNIT;
pub(crate) const MOUTH_EDGE: f32 = 4.0 * GRID_UNIT;
pub(crate) const NOTCH: f32 = 8.0 * GRID_UNIT;
pub(crate) const NOTCH_HEIGHT: f32 = 2.0 * GRID_UNIT;
pub(crate) const HAT_HEIGHT: f32 = 16.0;
pub(crate) const SOCKET_HEIGHT: f32 = 8.0 * GRID_UNIT;
pub(crate) const CORNER: f32 = GRID_UNIT;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Mouth {
    pub top: f32,
    pub height: f32,
    pub edge: f32,
    pub bottom_notch: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Outline {
    pub size: Vec2,
    pub shape: Shape,
    pub mouths: Vec<Mouth>,
    pub define_hat: bool,
}

impl Outline {
    pub fn bounds(&self) -> Rect {
        let top = if self.define_hat {
            -20.0
        } else if self.shape == Shape::Hat {
            -HAT_HEIGHT
        } else {
            0.0
        };
        let bottom = self.size.y + if self.shape.next() { NOTCH_HEIGHT } else { 0.0 };
        Rect::from_min_max(pos2(0.0, top), pos2(self.size.x, bottom))
    }

    pub fn points(&self) -> Vec<Pos2> {
        let Vec2 { x: w, y: h } = self.size;
        let mut path = Vec::new();
        let radius = h / 2.0;
        match self.shape {
            Shape::Round => {
                path.push(pos2(radius, 0.0));
                arc(
                    &mut path,
                    pos2(w - radius, radius),
                    radius,
                    -FRAC_PI_2,
                    FRAC_PI_2,
                );
                arc(
                    &mut path,
                    pos2(radius, radius),
                    radius,
                    FRAC_PI_2,
                    PI + FRAC_PI_2,
                );
                return path;
            }
            Shape::Boolean => {
                return vec![
                    pos2(radius, 0.0),
                    pos2(w - radius, 0.0),
                    pos2(w, radius),
                    pos2(w - radius, h),
                    pos2(radius, h),
                    pos2(0.0, radius),
                ];
            }
            _ => {}
        }
        if self.define_hat {
            arc(&mut path, pos2(20.0, 0.0), 20.0, PI, PI + FRAC_PI_2);
            arc(&mut path, pos2(w - 20.0, 0.0), 20.0, -FRAC_PI_2, 0.0);
        } else {
            if self.shape == Shape::Hat {
                path.push(Pos2::ZERO);
                cubic(
                    &mut path,
                    pos2(25.0, -22.0),
                    pos2(71.0, -22.0),
                    pos2(96.0, 0.0),
                    20,
                );
            } else {
                arc(&mut path, pos2(CORNER, CORNER), CORNER, PI, PI + FRAC_PI_2);
            }
            if self.shape.previous() {
                notch(&mut path, pos2(12.0, 0.0), 1.0);
            }
            arc(&mut path, pos2(w - CORNER, CORNER), CORNER, -FRAC_PI_2, 0.0);
        }
        for mouth in &self.mouths {
            let y = mouth.top;
            let end = y + mouth.height;
            let edge = mouth.edge;
            arc(
                &mut path,
                pos2(w - CORNER, y - CORNER),
                CORNER,
                0.0,
                FRAC_PI_2,
            );
            notch(&mut path, pos2(edge + 48.0, y), -1.0);
            arc(
                &mut path,
                pos2(edge + CORNER, y + CORNER),
                CORNER,
                -FRAC_PI_2,
                -PI,
            );
            arc(
                &mut path,
                pos2(edge + CORNER, end - CORNER),
                CORNER,
                PI,
                FRAC_PI_2,
            );
            if mouth.bottom_notch {
                notch(&mut path, pos2(edge + 12.0, end), 1.0);
            }
            arc(
                &mut path,
                pos2(w - CORNER, end + CORNER),
                CORNER,
                -FRAC_PI_2,
                0.0,
            );
        }
        arc(
            &mut path,
            pos2(w - CORNER, h - CORNER),
            CORNER,
            0.0,
            FRAC_PI_2,
        );
        if self.shape.next() {
            notch(&mut path, pos2(48.0, h), -1.0);
        }
        arc(&mut path, pos2(CORNER, h - CORNER), CORNER, FRAC_PI_2, PI);
        path
    }
}

fn arc(path: &mut Vec<Pos2>, center: Pos2, radius: f32, start: f32, end: f32) {
    let segments = (((end - start).abs() * radius).sqrt() * 1.6)
        .ceil()
        .max(4.0) as usize;
    for segment in 0..=segments {
        let angle = start + (end - start) * segment as f32 / segments as f32;
        let (sin, cos) = (angle % TAU).sin_cos();
        path.push(center + vec2(cos, sin) * radius);
    }
}

fn cubic(path: &mut Vec<Pos2>, p1: Pos2, p2: Pos2, p3: Pos2, steps: usize) {
    let p0 = path.last().expect("cubic starts at a point").to_vec2();
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let point = p0 * u.powi(3)
            + p1.to_vec2() * (3.0 * u * u * t)
            + p2.to_vec2() * (3.0 * u * t * t)
            + p3.to_vec2() * t.powi(3);
        path.push(point.to_pos2());
    }
}

fn notch(path: &mut Vec<Pos2>, at: Pos2, direction: f32) {
    path.push(at);
    let point = |x, y| at + vec2(x * direction, y);
    cubic(path, point(2.0, 0.0), point(3.0, 1.0), point(4.0, 2.0), 3);
    path.push(point(8.0, 6.0));
    cubic(path, point(9.0, 7.0), point(10.0, 8.0), point(12.0, 8.0), 3);
    path.push(point(24.0, 8.0));
    cubic(
        path,
        point(26.0, 8.0),
        point(27.0, 7.0),
        point(28.0, 6.0),
        3,
    );
    path.push(point(32.0, 2.0));
    // The upstream path advances 36 units visually, while connections use NOTCH_WIDTH = 32.
    cubic(
        path,
        point(33.0, 1.0),
        point(34.0, 0.0),
        point(36.0, 0.0),
        3,
    );
}

pub(crate) fn hit(path: &[Pos2], point: Pos2) -> bool {
    let mut inside = false;
    for (&a, &b) in path.iter().zip(path.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y)
            && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x
        {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hat_notch_and_reporter_paths_follow_vertical_constants() {
        let hat = Outline {
            size: vec2(100.0, STACK_HEIGHT),
            shape: Shape::Hat,
            mouths: vec![],
            define_hat: false,
        };
        let points = hat.points();
        assert_eq!(points[20], pos2(96.0, 0.0));
        assert_eq!(points.iter().map(|p| p.y).reduce(f32::min), Some(-16.5));
        assert_eq!(points.iter().map(|p| p.y).reduce(f32::max), Some(56.0));
        assert!(points.contains(&pos2(24.0, 56.0)));
        let reporter = Outline {
            size: vec2(REPORTER_WIDTH, REPORTER_HEIGHT),
            shape: Shape::Boolean,
            ..hat
        };
        assert_eq!(reporter.points()[2], pos2(48.0, 20.0));
        assert_eq!(reporter.points()[5], pos2(0.0, 20.0));
    }

    #[test]
    fn c_shape_cutout_can_be_hit_only_on_the_spine() {
        let outline = Outline {
            size: vec2(160.0, 104.0),
            shape: Shape::Stack,
            mouths: vec![Mouth {
                top: 48.0,
                height: 24.0,
                edge: 16.0,
                bottom_notch: true,
            }],
            define_hat: false,
        };
        let points = outline.points();
        assert!(hit(&points, pos2(10.0, 62.0)));
        assert!(!hit(&points, pos2(80.0, 62.0)));
        assert!(hit(&points, pos2(80.0, 90.0)));
    }
}
