use kurbo::{BezPath, Cap, Ellipse, Join, PathEl, Point, Rect, Shape, Stroke, StrokeOpts};
use linesweeper::{FillRule, topology::Topology};

pub(crate) fn rectangle(a: Point, b: Point) -> BezPath {
    Rect::from_points(a, b).to_path(0.1)
}

pub(crate) fn ellipse(a: Point, b: Point) -> BezPath {
    Ellipse::from_rect(Rect::from_points(a, b)).to_path(0.1)
}

pub(crate) fn line(a: Point, b: Point) -> BezPath {
    BezPath::from_vec(vec![PathEl::MoveTo(a), PathEl::LineTo(b)])
}

pub(crate) fn brush(points: &[Point], width: f64) -> BezPath {
    if points.len() < 2 || points.iter().all(|point| point.distance(points[0]) < 0.01) {
        return kurbo::Circle::new(points[0], width / 2.0).to_path(0.1);
    }
    let mut path = BezPath::new();
    path.move_to(points[0]);
    // Interpolate adjacent samples so slow strokes and fast strokes have the same width.
    for pair in points.windows(2).take(points.len() - 2) {
        path.quad_to(pair[0], pair[0].midpoint(pair[1]));
    }
    let last = points.len() - 1;
    path.quad_to(points[last - 1], points[last]);
    stroke(&path, width)
}

pub(crate) fn stroke(path: &BezPath, width: f64) -> BezPath {
    let style = Stroke::new(width)
        .with_caps(Cap::Round)
        .with_join(Join::Round);
    kurbo::stroke(path, &style, &StrokeOpts::default(), 0.1)
}

// SVG fills implicitly close each subpath, including open paths with a fill.
fn closed(path: &BezPath) -> BezPath {
    let mut result = BezPath::new();
    let mut open = false;
    for element in path.iter() {
        if matches!(element, PathEl::MoveTo(_)) && open {
            result.close_path();
        }
        result.push(element);
        open = !matches!(element, PathEl::ClosePath);
    }
    if open {
        result.close_path();
    }
    result
}

pub(crate) fn difference(path: &BezPath, eraser: &BezPath, even_odd: bool) -> BezPath {
    let rule = if even_odd {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    };
    let Ok(topology) = Topology::from_paths_binary(&closed(path), &closed(eraser), 1e-5) else {
        return path.clone();
    };
    // Keep untouched shapes intact, including their original SVG representation.
    if topology.is_disjoint(FillRule::NonZero) {
        return path.clone();
    }
    BezPath::from_vec(
        topology
            .contours(|winding| rule.is_inside(winding.shape_a) && winding.shape_b == 0)
            .into_contours()
            .flat_map(|contour| contour.path)
            .collect(),
    )
}

pub(crate) fn endpoint(element: PathEl) -> Option<Point> {
    match element {
        PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
            Some(p)
        }
        PathEl::ClosePath => None,
    }
}

pub(crate) fn move_point(path: &BezPath, index: usize, point: Point) -> BezPath {
    let Some(previous) = path.elements().get(index).copied().and_then(endpoint) else {
        return path.clone();
    };
    let delta = point - previous;
    BezPath::from_vec(
        path.iter()
            .enumerate()
            .map(|(i, element)| match (i, element) {
                (i, PathEl::MoveTo(_)) if i == index => PathEl::MoveTo(point),
                (i, PathEl::LineTo(_)) if i == index => PathEl::LineTo(point),
                (i, PathEl::QuadTo(c, _)) if i == index => PathEl::QuadTo(c + delta, point),
                (i, PathEl::CurveTo(a, b, _)) if i == index => PathEl::CurveTo(a, b + delta, point),
                (i, PathEl::CurveTo(a, b, end)) if i == index + 1 => {
                    PathEl::CurveTo(a + delta, b, end)
                }
                _ => element,
            })
            .collect(),
    )
}

#[derive(Clone, Copy)]
pub(crate) struct Control {
    index: usize,
    second: bool,
    pub point: Point,
}

pub(crate) fn control_handles(path: &BezPath, anchor: usize) -> [Option<Control>; 2] {
    let elements = path.elements();
    let incoming = match elements.get(anchor) {
        Some(PathEl::CurveTo(_, point, _)) => Some(Control {
            index: anchor,
            second: true,
            point: *point,
        }),
        Some(PathEl::QuadTo(point, _)) => Some(Control {
            index: anchor,
            second: false,
            point: *point,
        }),
        _ => None,
    };
    let next = anchor + 1;
    let outgoing = match elements.get(next) {
        Some(PathEl::CurveTo(point, _, _) | PathEl::QuadTo(point, _)) => Some(Control {
            index: next,
            second: false,
            point: *point,
        }),
        _ => None,
    };
    [incoming, outgoing]
}

pub(crate) fn move_control(path: &BezPath, control: Control, point: Point) -> BezPath {
    let mut elements = path.elements().to_vec();
    if let Some(element) = elements.get_mut(control.index) {
        *element = match *element {
            PathEl::CurveTo(a, _, end) if control.second => PathEl::CurveTo(a, point, end),
            PathEl::CurveTo(_, b, end) => PathEl::CurveTo(point, b, end),
            PathEl::QuadTo(_, end) => PathEl::QuadTo(point, end),
            other => other,
        };
    }
    BezPath::from_vec(elements)
}

pub(crate) fn set_curved(path: &BezPath, index: usize, curved: bool) -> BezPath {
    let elements = path.elements();
    let Some(point) = elements.get(index).copied().and_then(endpoint) else {
        return path.clone();
    };
    if index == 0 {
        return path.clone();
    }
    let Some(before) = elements.get(index - 1).copied().and_then(endpoint) else {
        return path.clone();
    };
    let Some(after) = elements.get(index + 1).copied().and_then(endpoint) else {
        return path.clone();
    };
    let tangent = (after - before) / 6.0;
    let mut elements = elements.to_vec();
    elements[index] = if curved {
        let start_handle = match elements[index] {
            PathEl::CurveTo(handle, _, _) => handle,
            _ => before,
        };
        PathEl::CurveTo(start_handle, point - tangent, point)
    } else {
        PathEl::LineTo(point)
    };
    elements[index + 1] = match elements[index + 1] {
        PathEl::CurveTo(_, end_handle, _) => PathEl::CurveTo(
            if curved { point + tangent } else { point },
            end_handle,
            after,
        ),
        _ if curved => PathEl::CurveTo(point + tangent, after, after),
        element => element,
    };
    BezPath::from_vec(elements)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erasing_part_of_an_ellipse_keeps_curved_segments() {
        let original = ellipse(Point::ORIGIN, Point::new(100.0, 100.0));
        let eraser = rectangle(Point::new(50.0, -10.0), Point::new(110.0, 110.0));
        let result = difference(&original, &eraser, false);
        assert!(
            result
                .iter()
                .any(|segment| matches!(segment, PathEl::CurveTo(..)))
        );
        assert!(result.winding(Point::new(25.0, 50.0)) != 0);
        assert_eq!(result.winding(Point::new(75.0, 50.0)), 0);
    }

    #[test]
    fn subtracts_a_hole_from_a_compound_path() {
        let outline = rectangle((0.0, 0.0).into(), (40.0, 40.0).into());
        let hole = ellipse((15.0, 15.0).into(), (25.0, 25.0).into());
        let result = difference(&outline, &hole, false);
        assert!(result.contains((2.0, 2.0).into()));
        assert!(!result.contains((20.0, 20.0).into()));
        assert_eq!(result.bounding_box(), outline.bounding_box());
    }

    #[test]
    fn moving_one_control_handle_keeps_other_path_points() {
        let path = BezPath::from_svg("M0 0 C0 5 5 5 5 10 C5 15 10 15 10 20").unwrap();
        let outgoing = control_handles(&path, 1)[1].unwrap();
        let moved = move_control(&path, outgoing, (7.0, 14.0).into());
        assert_eq!(
            moved,
            BezPath::from_svg("M0 0 C0 5 5 5 5 10 C7 14 10 15 10 20").unwrap()
        );
    }

    #[test]
    fn moving_an_anchor_moves_the_adjacent_control_handles() {
        let original = BezPath::from_svg("M0 0 C0 5 5 5 5 10 C5 15 10 15 10 20").unwrap();
        let moved = move_point(&original, 1, (10.0, 10.0).into());
        assert_eq!(
            moved,
            BezPath::from_svg("M0 0 C0 5 10 5 10 10 C10 15 10 15 10 20").unwrap(),
        );
    }
}
