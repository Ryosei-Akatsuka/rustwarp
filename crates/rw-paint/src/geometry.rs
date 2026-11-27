use kurbo::{
    BezPath, Cap, Ellipse, Join, ParamCurve, ParamCurveNearest, PathEl, PathSeg, Point, Rect,
    Shape, Stroke, StrokeOpts,
};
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
    let Some(&first) = points.first() else {
        return BezPath::new();
    };
    if points.len() < 2 || points.iter().all(|point| point.distance(first) < 0.01) {
        return kurbo::Circle::new(first, width / 2.0).to_path(0.1);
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

#[cfg(test)]
pub(crate) fn difference(path: &BezPath, eraser: &BezPath, even_odd: bool) -> BezPath {
    let mut combined = BezPath::new();
    for piece in difference_contours(path, eraser, even_odd) {
        combined.extend(piece.elements().iter().copied());
    }
    combined
}

/// Subtract `eraser` from `path` using exact Bezier topology and separate disconnected outer
/// contours (each paired with any holes it encloses), matching paper.js `separateCompoundPath`.
pub(crate) fn difference_contours(path: &BezPath, eraser: &BezPath, even_odd: bool) -> Vec<BezPath> {
    let rule = if even_odd {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    };
    let Ok(topology) = Topology::from_paths_binary(&closed(path), &closed(eraser), 1e-5) else {
        return vec![path.clone()];
    };
    // Keep untouched shapes intact, including their original SVG representation.
    if topology.is_disjoint(rule) {
        return vec![path.clone()];
    }
    let contours: Vec<BezPath> = topology
        .contours(|winding| rule.is_inside(winding.shape_a) && winding.shape_b == 0)
        .into_contours()
        .map(|contour| contour.path)
        .filter(|contour| !contour.is_empty())
        .collect();
    if contours.len() <= 1 {
        return contours;
    }
    separate_contours(contours)
}

fn separate_contours(contours: Vec<BezPath>) -> Vec<BezPath> {
    let mut outer = Vec::new();
    let mut holes = Vec::new();
    for contour in contours {
        let area = contour.area();
        if area.abs() < 1e-6 {
            continue;
        }
        if area > 0.0 {
            outer.push((area, contour));
        } else {
            holes.push((area.abs(), contour));
        }
    }
    if outer.is_empty() {
        return holes.into_iter().map(|(_, path)| path).collect();
    }
    // Sort smallest outer contour first so nested islands claim their own holes before larger ones.
    outer.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut remaining_holes = holes;
    let mut separated = Vec::with_capacity(outer.len());
    for (_, mut shape) in outer {
        let mut kept = Vec::new();
        for (hole_area, hole) in remaining_holes {
            let sample = hole.elements().iter().copied().find_map(endpoint);
            if sample.is_some_and(|point| shape.contains(point)) {
                shape.extend(hole.elements().iter().copied());
            } else {
                kept.push((hole_area, hole));
            }
        }
        remaining_holes = kept;
        separated.push(shape);
    }
    separated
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

pub(crate) fn move_control(
    path: &BezPath,
    anchor: usize,
    control: Control,
    point: Point,
    break_collinear: bool,
) -> BezPath {
    let mut elements = path.elements().to_vec();
    let anchor_point = elements.get(anchor).copied().and_then(endpoint);
    let opposite = (!break_collinear)
        .then(|| {
            let [incoming, outgoing] = control_handles(path, anchor);
            if control.index == anchor && control.second {
                outgoing
            } else {
                incoming
            }
        })
        .flatten();
    let mirror = anchor_point.zip(opposite).and_then(|(center, other)| {
        let old_dir = control.point - center;
        let other_dir = other.point - center;
        let old_len = old_dir.hypot();
        let other_len = other_dir.hypot();
        let new_dir = point - center;
        let new_len = new_dir.hypot();
        if old_len < 1e-6 || other_len < 1e-6 || new_len < 1e-6 {
            return None;
        }
        let cross = (old_dir.cross(other_dir) / (old_len * other_len)).abs();
        let dot = old_dir.dot(other_dir);
        (cross < 0.05 && dot < 0.0).then_some((other, center - new_dir * (other_len / new_len)))
    });
    let apply = |elements: &mut [PathEl], target: Control, value: Point| {
        if let Some(element) = elements.get_mut(target.index) {
            *element = match *element {
                PathEl::CurveTo(a, _, end) if target.second => PathEl::CurveTo(a, value, end),
                PathEl::CurveTo(_, b, end) => PathEl::CurveTo(value, b, end),
                PathEl::QuadTo(_, end) => PathEl::QuadTo(value, end),
                other => other,
            };
        }
    };
    apply(&mut elements, control, point);
    if let Some((other, mirrored)) = mirror {
        apply(&mut elements, other, mirrored);
    }
    BezPath::from_vec(elements)
}

/// Insert a new anchor point on the closest curve segment within `tolerance`, matching
/// `PointTool.addPoint` (smoothing straight segments automatically).
pub(crate) fn insert_point_on_curve(
    path: &BezPath,
    point: Point,
    tolerance: f64,
) -> Option<(BezPath, usize)> {
    let elements = path.elements();
    let mut start = Point::ORIGIN;
    let mut current = Point::ORIGIN;
    let mut best: Option<(usize, PathSeg, f64, f64)> = None;
    for (index, &element) in elements.iter().enumerate() {
        let seg = match element {
            PathEl::MoveTo(p) => {
                start = p;
                current = p;
                continue;
            }
            PathEl::LineTo(p) => {
                let s = PathSeg::Line(kurbo::Line::new(current, p));
                current = p;
                s
            }
            PathEl::QuadTo(c, p) => {
                let s = PathSeg::Quad(kurbo::QuadBez::new(current, c, p));
                current = p;
                s
            }
            PathEl::CurveTo(a, b, p) => {
                let s = PathSeg::Cubic(kurbo::CubicBez::new(current, a, b, p));
                current = p;
                s
            }
            PathEl::ClosePath => {
                if current.distance(start) < 1e-6 {
                    continue;
                }
                let s = PathSeg::Line(kurbo::Line::new(current, start));
                current = start;
                s
            }
        };
        let nearest = seg.nearest(point, 1e-3);
        if nearest.distance_sq <= tolerance * tolerance
            && best.is_none_or(|(_, _, _, d2)| nearest.distance_sq < d2)
        {
            best = Some((index, seg, nearest.t, nearest.distance_sq));
        }
    }
    let (index, seg, t, _) = best?;
    let t = t.clamp(0.01, 0.99);
    let first = seg.subsegment(0.0..t);
    let second = seg.subsegment(t..1.0);
    let was_line = matches!(seg, PathSeg::Line(_));
    let mut next = elements.to_vec();
    let seg_to_el = |s: PathSeg| match s {
        PathSeg::Line(l) => PathEl::LineTo(l.p1),
        PathSeg::Quad(q) => PathEl::QuadTo(q.p1, q.p2),
        PathSeg::Cubic(c) => PathEl::CurveTo(c.p1, c.p2, c.p3),
    };
    if matches!(elements[index], PathEl::ClosePath) {
        next.insert(index, seg_to_el(first));
        next.insert(index + 1, seg_to_el(second));
    } else {
        next[index] = seg_to_el(first);
        next.insert(index + 1, seg_to_el(second));
    }
    let mut result = BezPath::from_vec(next);
    if was_line {
        result = set_curved(&result, index, true);
    }
    Some((result, index))
}

/// Remove an anchor point from a path, returning `None` if fewer than 2 anchors remain.
pub(crate) fn remove_anchor(path: &BezPath, index: usize) -> Option<BezPath> {
    let mut elements = path.elements().to_vec();
    if index >= elements.len() || endpoint(elements[index]).is_none() {
        return Some(path.clone());
    }
    if matches!(elements[index], PathEl::MoveTo(_)) {
        let next_pos = elements[index + 1..].iter().copied().find_map(endpoint)?;
        elements.remove(index);
        if let Some(first) = elements.get_mut(index) {
            *first = PathEl::MoveTo(next_pos);
        }
    } else {
        elements.remove(index);
    }
    let anchor_count = elements.iter().filter(|&&el| endpoint(el).is_some()).count();
    (anchor_count >= 2).then(|| BezPath::from_vec(elements))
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
        let moved = move_control(&path, 1, outgoing, (7.0, 14.0).into(), true);
        assert_eq!(
            moved,
            BezPath::from_svg("M0 0 C0 5 5 5 5 10 C7 14 10 15 10 20").unwrap()
        );
    }

    #[test]
    fn moving_collinear_control_handle_mirrors_opposite_unless_alt_held() {
        let path = BezPath::from_svg("M0 0 C0 5 5 5 5 10 C5 15 10 15 10 20").unwrap();
        let outgoing = control_handles(&path, 1)[1].unwrap();
        let mirrored = move_control(&path, 1, outgoing, (10.0, 10.0).into(), false);
        let handles = control_handles(&mirrored, 1);
        let incoming = handles[0].unwrap().point;
        assert!((incoming.x - 0.0).abs() < 1e-6);
        assert!((incoming.y - 10.0).abs() < 1e-6);
    }

    #[test]
    fn eraser_splits_rectangle_into_two_independent_shapes() {
        let rect = rectangle((0.0, 0.0).into(), (100.0, 40.0).into());
        let cut = rectangle((45.0, -10.0).into(), (55.0, 50.0).into());
        let pieces = difference_contours(&rect, &cut, false);
        assert_eq!(pieces.len(), 2);
        assert!(pieces.iter().any(|p| p.contains((20.0, 20.0).into())));
        assert!(pieces.iter().any(|p| p.contains((80.0, 20.0).into())));
    }

    #[test]
    fn inserting_and_removing_anchor_updates_path() {
        let path = rectangle((0.0, 0.0).into(), (100.0, 100.0).into());
        let (divided, inserted) = insert_point_on_curve(&path, (50.0, 0.0).into(), 4.0).unwrap();
        assert!(divided.elements().len() > path.elements().len());
        let removed = remove_anchor(&divided, inserted).unwrap();
        assert_eq!(removed.elements().len(), path.elements().len());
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
