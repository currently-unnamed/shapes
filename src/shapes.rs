//! Outlines, as braille. Every shape is built from points and straight segments so the whole
//! canvas draws through one marker and nothing is a box-drawing glyph that would refuse to
//! meet a braille curve at the corner.

use std::f64::consts::PI;

use crate::model::{Element, Page};
use crate::ontology::{LineStyle, Shape};

pub type Point = (f64, f64);

/// A curved or straight primitive.
#[derive(Debug, Clone, PartialEq)]
pub enum CurvePrimitive {
    /// A scatter of sampled points — ellipses, cloud bumps, rounded corners, dashes.
    Points(Vec<Point>),
    /// Straight segments between two points each.
    Lines(Vec<(Point, Point)>),
}

/// A shape's outline the way its diagram draws it — rounded, or by hand, as the page says.
/// Every drawing surface goes through here, so the screen and each export agree.
pub fn drawn(page: &Page, e: &Element, amp: f64) -> Vec<CurvePrimitive> {
    drawn_at(page, e, e.x, e.y, e.w, e.h, amp)
}

/// The same, fitted to another box — a heavier stroke is the outline drawn again a dot out.
pub fn drawn_at(page: &Page, e: &Element, x: f64, y: f64, w: f64, h: f64, amp: f64) -> Vec<CurvePrimitive> {
    let shape = page.shape(e.kind);
    let prims = sheared(outline(shape, x, y, w, h), (e.skew, e.skew_y), (x, y, w, h));
    // A cloud is left to a steady hand: it is bumps already, and which of its arcs show
    // is worked out from where the bumps meet — a wobbled bump meets its neighbours
    // somewhere else, and the outline comes apart at every junction.
    if page.sketch && shape != Shape::Cloud { sketch(prims, e.id as u64, amp) } else { prims }
}

/// The outline leaned over. Across: every point moved sideways by its height's share of
/// `skew.0`, the top edge half of it left and the bottom half of it right. Down: every
/// point moved by its width's share of `skew.1`, the left edge half of it up and the right
/// half of it down. Either way the shape's centre stays where its box is. Zero leaves it
/// alone.
pub fn sheared(prims: Vec<CurvePrimitive>, skew: (f64, f64), b: (f64, f64, f64, f64)) -> Vec<CurvePrimitive> {
    let (x, y, w, h) = b;
    if skew == (0.0, 0.0) || h <= 0.0 || w <= 0.0 {
        return prims;
    }
    let lean = |p: Point| (p.0 + skew.0 * ((p.1 - y) / h - 0.5), p.1 + skew.1 * ((p.0 - x) / w - 0.5));
    prims
        .into_iter()
        .map(|p| match p {
            CurvePrimitive::Lines(ls) => CurvePrimitive::Lines(ls.into_iter().map(|(a, b)| (lean(a), lean(b))).collect()),
            CurvePrimitive::Points(ps) => CurvePrimitive::Points(ps.into_iter().map(lean).collect()),
        })
        .collect()
}

/// An outline drawn dashed or dotted, for the braille surfaces: every straight edge sampled
/// as dashes, every curve thinned to runs of its points. The picture builders that stroke
/// real lines set a dash on the line instead.
pub fn patterned(prims: Vec<CurvePrimitive>, line: LineStyle) -> Vec<CurvePrimitive> {
    let (on, off, keep, of) = match line {
        LineStyle::Solid => return prims,
        LineStyle::Dashed => (1.5, 0.75, 6, 9),
        LineStyle::Dotted => (0.25, 0.75, 1, 4),
    };
    prims
        .into_iter()
        .map(|p| match p {
            CurvePrimitive::Lines(ls) => CurvePrimitive::Points(ls.iter().flat_map(|(a, b)| dashed_line(*a, *b, on, off)).collect()),
            CurvePrimitive::Points(ps) => CurvePrimitive::Points(ps.into_iter().enumerate().filter(|(i, _)| i % of < keep).map(|(_, p)| p).collect()),
        })
        .collect()
}

/// How far apart the places of a [`rim`] are, in cells: close enough that no cell the
/// outline passes through is left without one, along a line at any slope.
const RIM_STEP: f64 = 0.25;

/// A shape's outline as places along it — where a line can be attached, and what "on the
/// edge" is asked of. The outline as it is fitted and leaned, never as it is sketched: a
/// wobble is how a line is drawn, not where the shape ends. A shape with no outline — a
/// label on its own — has its box's.
///
/// A cloud's is what shows of it: its bumps are whole closed curves that overlap, and the
/// arcs that run under a neighbour are inside the cloud, not on its edge. They were
/// counted once, and on a cloud of an ordinary size they pass through nearly every cell of
/// it — so a press anywhere but on the name pulled a line out, and the cloud could not be
/// moved by its inside.
pub fn rim(page: &Page, e: &Element) -> Vec<Point> {
    let shape = page.shape(e.kind);
    let mut prims = sheared(outline(shape, e.x, e.y, e.w, e.h), (e.skew, e.skew_y), (e.x, e.y, e.w, e.h));
    if prims.is_empty() {
        prims = vec![CurvePrimitive::Lines(rectangle_lines(e.x, e.y, e.w, e.h))];
    }
    // The bumps of a cloud, each as the closed curve it is, to ask what lies under one.
    // Each with which it is: a bump's own places are on it, and are asked of the others.
    let bumps: Vec<(usize, &Vec<Point>)> = match shape {
        Shape::Cloud => prims.iter().enumerate().filter_map(|(i, p)| if let CurvePrimitive::Points(ps) = p { Some((i, ps)) } else { None }).collect(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    let mut walk = |of: usize, a: Point, b: Point| {
        let n = (((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() / RIM_STEP).ceil().max(1.0) as usize;
        let along = (0..=n).map(|i| (a.0 + (b.0 - a.0) * i as f64 / n as f64, a.1 + (b.1 - a.1) * i as f64 / n as f64));
        out.extend(along.filter(|q| !bumps.iter().any(|(i, o)| *i != of && inside_polygon(*q, o))));
    };
    for (of, prim) in prims.iter().enumerate() {
        let mut walk = |a: Point, b: Point| walk(of, a, b);
        match prim {
            CurvePrimitive::Lines(ls) => ls.iter().for_each(|(a, b)| walk(*a, *b)),
            // A curve is sampled already, but by angle: on a large shape its points are
            // more than a cell apart, so the stretch between two neighbours is walked too.
            // Two that are far apart are not neighbours — a dash, and then the next one.
            CurvePrimitive::Points(ps) => {
                for w in ps.windows(2) {
                    match (w[1].0 - w[0].0).abs() <= 3.0 && (w[1].1 - w[0].1).abs() <= 3.0 {
                        true => walk(w[0], w[1]),
                        false => walk(w[0], w[0]),
                    }
                }
                if let Some(last) = ps.last() {
                    walk(*last, *last);
                }
            }
        }
    }
    out
}

/// Whether a point lies strictly inside a polygon — the even-odd rule. A point on the
/// polygon's own edge is as good as outside: a bump's own places are not under it.
pub fn inside_polygon(q: Point, poly: &[Point]) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.1 > q.1) != (b.1 > q.1) {
            let x = a.0 + (q.1 - a.1) / (b.1 - a.1) * (b.0 - a.0);
            if q.0 < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// The outline of `shape` fitted to the box `(x, y, w, h)`, y growing downward.
pub fn outline(shape: Shape, x: f64, y: f64, w: f64, h: f64) -> Vec<CurvePrimitive> {
    match shape {
        Shape::Rectangle => vec![CurvePrimitive::Lines(rectangle_lines(x, y, w, h))],
        Shape::RoundedRectangle => rounded_rectangle(x, y, w, h),
        Shape::Ellipse => vec![CurvePrimitive::Points(ellipse_points(
            x + w / 2.0,
            y + h / 2.0,
            w / 2.0,
            h / 2.0,
            0.0,
            2.0 * PI,
            96,
        ))],
        Shape::Diamond => vec![CurvePrimitive::Lines(diamond_lines(x, y, w, h))],
        Shape::Cylinder => cylinder(x, y, w, h),
        Shape::Cloud => cloud_bumps(x, y, w, h).into_iter().map(CurvePrimitive::Points).collect(),
        Shape::Parallelogram => vec![CurvePrimitive::Lines(parallelogram_lines(x, y, w, h))],
        Shape::Hexagon => vec![CurvePrimitive::Lines(hexagon_lines(x, y, w, h))],
        Shape::Dashed => vec![CurvePrimitive::Points(dashed_rectangle(x, y, w, h))],
        Shape::Text => Vec::new(),
        other => general(other, x, y, w, h),
    }
}

fn rectangle_lines(x: f64, y: f64, w: f64, h: f64) -> Vec<(Point, Point)> {
    let (r, b) = (x + w, y + h);
    vec![((x, y), (r, y)), ((r, y), (r, b)), ((r, b), (x, b)), ((x, b), (x, y))]
}

fn rounded_rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<CurvePrimitive> {
    let r = (w.min(h) * 0.3).clamp(0.5, 2.5).min(w / 2.0).min(h / 2.0);
    let lines = vec![
        ((x + r, y), (x + w - r, y)),
        ((x + r, y + h), (x + w - r, y + h)),
        ((x, y + r), (x, y + h - r)),
        ((x + w, y + r), (x + w, y + h - r)),
    ];
    // One primitive per corner, so a polyline through the points of each is an arc and not
    // an arc plus a chord to the next corner.
    vec![
        CurvePrimitive::Lines(lines),
        CurvePrimitive::Points(ellipse_points(x + r, y + r, r, r, PI, 1.5 * PI, 12)),
        CurvePrimitive::Points(ellipse_points(x + w - r, y + r, r, r, 1.5 * PI, 2.0 * PI, 12)),
        CurvePrimitive::Points(ellipse_points(x + w - r, y + h - r, r, r, 0.0, 0.5 * PI, 12)),
        CurvePrimitive::Points(ellipse_points(x + r, y + h - r, r, r, 0.5 * PI, PI, 12)),
    ]
}

fn cylinder_ellipse_height(h: f64) -> f64 {
    // `.max().min()` rather than `.clamp()`: at tiny sizes h/2 can drop below the floor, and
    // `clamp(min, max)` panics when min > max.
    let upper = (h * 0.5).max(0.2);
    (h * 0.3).max(0.2).min(upper)
}

fn cylinder(x: f64, y: f64, w: f64, h: f64) -> Vec<CurvePrimitive> {
    let eh = cylinder_ellipse_height(h);
    let cx = x + w / 2.0;
    let rx = w / 2.0;
    let ry = eh / 2.0;
    let top = y + eh / 2.0;
    let bottom = y + h - eh / 2.0;
    vec![
        CurvePrimitive::Points(ellipse_points(cx, top, rx, ry, 0.0, 2.0 * PI, 64)),
        CurvePrimitive::Points(ellipse_points(cx, bottom, rx, ry, 0.0, PI, 32)),
        CurvePrimitive::Lines(vec![((x, top), (x, bottom)), ((x + w, top), (x + w, bottom))]),
    ]
}

fn parallelogram_lines(x: f64, y: f64, w: f64, h: f64) -> Vec<(Point, Point)> {
    let skew = (w * 0.2).max(1.0).min(w / 2.0);
    let tl = (x + skew, y);
    let tr = (x + w, y);
    let br = (x + w - skew, y + h);
    let bl = (x, y + h);
    vec![(tl, tr), (tr, br), (br, bl), (bl, tl)]
}

fn diamond_lines(x: f64, y: f64, w: f64, h: f64) -> Vec<(Point, Point)> {
    let top = (x + w / 2.0, y);
    let right = (x + w, y + h / 2.0);
    let bottom = (x + w / 2.0, y + h);
    let left = (x, y + h / 2.0);
    vec![(top, right), (right, bottom), (bottom, left), (left, top)]
}

fn hexagon_lines(x: f64, y: f64, w: f64, h: f64) -> Vec<(Point, Point)> {
    let n = (w * 0.15).max(1.0).min(w / 2.0);
    let (my, r, b) = (y + h / 2.0, x + w, y + h);
    let pts = [(x + n, y), (r - n, y), (r, my), (r - n, b), (x + n, b), (x, my)];
    (0..6).map(|i| (pts[i], pts[(i + 1) % 6])).collect()
}

/// A rectangle drawn as dashes: points along each edge, with gaps. Sampled in world units so
/// the dash length is the same whatever the box's size.
fn dashed_rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<Point> {
    let (r, b) = (x + w, y + h);
    let edges = [((x, y), (r, y)), ((r, y), (r, b)), ((r, b), (x, b)), ((x, b), (x, y))];
    let mut pts = Vec::new();
    for (a, c) in edges {
        pts.extend(dashed_line(a, c, 1.5, 0.75));
    }
    pts
}

/// Points along `a → b`, `on` units drawn then `off` units skipped, sampled four to a cell so
/// the braille fills in.
pub fn dashed_line(a: Point, b: Point, on: f64, off: f64) -> Vec<Point> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < f64::EPSILON {
        return vec![a];
    }
    let (ux, uy) = (dx / len, dy / len);
    let step = 0.25;
    let mut pts = Vec::new();
    let mut t = 0.0;
    while t <= len {
        let phase = t % (on + off);
        if phase <= on {
            pts.push((a.0 + ux * t, a.1 + uy * t));
        }
        t += step;
    }
    pts
}

pub fn ellipse_points(cx: f64, cy: f64, rx: f64, ry: f64, t_start: f64, t_end: f64, steps: usize) -> Vec<Point> {
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = t_start + (t_end - t_start) * (i as f64 / steps as f64);
        points.push((cx + rx * t.cos(), cy + ry * t.sin()));
    }
    points
}

/// A cloud is overlapping bumps, each its own closed curve, and the cloud is what they make
/// together: puffs of unequal size along the top, the tallest right of the middle, a low one
/// at each end, and three broad shallow ones along the bottom so that it sits nearly flat —
/// which is what makes it a cloud and not a flower. It fills its box from side to side.
///
/// They run in order round the cloud, left and over the top and back along the bottom: the
/// clean picture fills the ground between their centres, and takes them as a ring.
/// (Centre across, centre down, width and height, as fractions of the box.)
fn cloud_bumps(x: f64, y: f64, w: f64, h: f64) -> Vec<Vec<Point>> {
    let bumps: [(f64, f64, f64, f64); 8] = [
        (0.19, 0.63, 0.36, 0.50),
        (0.36, 0.40, 0.36, 0.62),
        (0.57, 0.33, 0.40, 0.64),
        (0.76, 0.47, 0.34, 0.54),
        (0.84, 0.67, 0.30, 0.44),
        (0.71, 0.74, 0.36, 0.42),
        (0.54, 0.76, 0.40, 0.42),
        (0.35, 0.74, 0.40, 0.44),
    ];
    bumps
        .into_iter()
        .map(|(cx_frac, cy_frac, rx_frac, ry_frac)| {
            let cx = x + w * cx_frac;
            let cy = y + h * cy_frac;
            let rx = w * rx_frac / 2.0;
            let ry = h * ry_frac / 2.0;
            ellipse_points(cx, cy, rx, ry, 0.0, 2.0 * PI, 32)
        })
        .collect()
}

/// Where a line that meets a shape's box at `p` meets the shape itself: the first of its
/// outline on the way from `p` in to `toward`, a place inside it. On a box that is `p`. On
/// anything whose outline stands in from its box — a hexagon's slanted sides, an ellipse, a
/// cloud — it is further in, and a line that stopped at the box stopped in the air, short
/// of the shape by as much as the side slants.
///
/// `p` when nothing is crossed, and for a figure or bare text, which have no outline to
/// stand a line on.
pub fn landing(page: &Page, e: &Element, p: Point, toward: Point) -> Point {
    let shape = page.shape(e.kind);
    if matches!(shape, Shape::Text | Shape::StickFigure | Shape::Dashed) {
        return p;
    }
    let (dx, dy) = (toward.0 - p.0, toward.1 - p.1);
    // How far along `p → toward` a segment of the outline is crossed, if it is.
    let cross = |a: Point, b: Point| -> Option<f64> {
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let det = dx * ey - dy * ex;
        if det.abs() < 1e-12 {
            return None;
        }
        let t = ((a.0 - p.0) * ey - (a.1 - p.1) * ex) / det;
        let u = ((a.0 - p.0) * dy - (a.1 - p.1) * dx) / det;
        ((0.0..=1.0).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u)).then_some(t)
    };
    let mut first: Option<f64> = None;
    let mut ask = |a: Point, b: Point| {
        if let Some(t) = cross(a, b) {
            first = Some(first.map_or(t, |f| f.min(t)));
        }
    };
    for prim in sheared(outline(shape, e.x, e.y, e.w, e.h), (e.skew, e.skew_y), (e.x, e.y, e.w, e.h)) {
        match prim {
            CurvePrimitive::Lines(ls) => ls.iter().for_each(|(a, b)| ask(*a, *b)),
            // Neighbours only, as the rim reads a sampled curve: two far apart are a gap.
            CurvePrimitive::Points(ps) => ps.windows(2).filter(|w| (w[1].0 - w[0].0).abs() <= 3.0 && (w[1].1 - w[0].1).abs() <= 3.0).for_each(|w| ask(w[0], w[1])),
        }
    }
    // Under half a cell in — the chord of a rounded corner — is left where it was: a line's
    // legs are placed by whole cells from its end, and an end moved by a fraction no surface
    // can show moved every leg off them. (A leg dragged nine cells came to rest a seventh of
    // a cell from where it was let go.)
    let far = |t: f64| ((dx * t).powi(2) + (dy * t * ASPECT).powi(2)).sqrt() >= 0.5;
    first.filter(|t| far(*t)).map_or(p, |t| (p.0 + dx * t, p.1 + dy * t))
}

/// Where a straight line from the centre of a box toward `toward` leaves the box — so a
/// relation starts at the edge of a shape rather than in the middle of its label.
pub fn edge_point(x: f64, y: f64, w: f64, h: f64, toward: Point) -> Point {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (dx, dy) = (toward.0 - cx, toward.1 - cy);
    if dx.abs() < f64::EPSILON && dy.abs() < f64::EPSILON {
        return (cx, cy);
    }
    let (hw, hh) = (w / 2.0, h / 2.0);
    // Scale the direction so that whichever axis hits its half-extent first decides.
    let tx = if dx.abs() < f64::EPSILON { f64::INFINITY } else { hw / dx.abs() };
    let ty = if dy.abs() < f64::EPSILON { f64::INFINITY } else { hh / dy.abs() };
    let t = tx.min(ty);
    (cx + dx * t, cy + dy * t)
}

/// Where a right-angled line leaves a box to reach `toward` — the bend it goes to next —
/// with no corner it does not need: level with the bend on the side that faces it, when the
/// bend is beside the box, and in line with it on the top or bottom, when it is above or
/// below. The end slides along the edge as the bend is moved, so a leg dragged level with
/// the box runs straight out of it. A bend off a corner of the box — beside it on neither
/// axis — is reached as [`edge_point`] reaches it; so is one inside the box.
pub fn facing_point(x: f64, y: f64, w: f64, h: f64, toward: Point) -> Point {
    let (right, bottom) = (x + w, y + h);
    let (beside, in_line) = (toward.1 >= y && toward.1 <= bottom, toward.0 >= x && toward.0 <= right);
    match (beside, in_line) {
        (true, false) => (if toward.0 > right { right } else { x }, toward.1),
        (false, true) => (toward.0, if toward.1 > bottom { bottom } else { y }),
        _ => edge_point(x, y, w, h, toward),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_lands_on_the_shape_s_outline_not_on_the_box_around_it() {
        use crate::model::Document;
        use crate::ontology::ShapeKind;
        let mut d = Document::default();
        let (g, n) = (d.add(ShapeKind::Gateway, "gw", 10.0, 10.0), d.add(ShapeKind::Node, "host", 60.0, 30.0));
        let e = d.element_mut(g).unwrap();
        (e.w, e.h) = (14.0, 40.0);
        let (e, page) = (d.element(g).unwrap().clone(), d.metadata.page.clone());
        // A tall gateway's sides slant in from its box toward the top: a line level with a
        // place near the top meets the side well inside the box, and at the same height.
        let at = landing(&page, &e, (24.0, 12.0), (17.0, 12.0));
        assert!(at.1 == 12.0 && at.0 < 23.5 && at.0 > 17.0, "in from the box's side, level: {at:?}");
        assert!(rim(&page, &e).iter().any(|q| (q.0 - at.0).abs() < 0.5 && (q.1 - at.1).abs() < 0.5), "and on the outline");
        // A box's outline is its box.
        let e = d.element(n).unwrap();
        assert_eq!(landing(&page, e, (e.x, e.y + 1.0), e.center()), (e.x, e.y + 1.0));
    }

    #[test]
    fn a_right_angled_line_leaves_a_box_level_with_the_bend_it_goes_to() {
        // A box at (10, 10), twenty by six.
        let at = |toward| facing_point(10.0, 10.0, 20.0, 6.0, toward);
        assert_eq!(at((50.0, 12.0)), (30.0, 12.0), "beside it, to the right: out of the right side, level with the bend");
        assert_eq!(at((50.0, 15.0)), (30.0, 15.0), "and it slides down the side as the bend does");
        assert_eq!(at((0.0, 11.0)), (10.0, 11.0), "to the left, out of the left side");
        assert_eq!(at((14.0, 40.0)), (14.0, 16.0), "below it: out of the bottom, in line with the bend");
        assert_eq!(at((27.0, 0.0)), (27.0, 10.0), "above, out of the top");
        assert_eq!(at((50.0, 40.0)), edge_point(10.0, 10.0, 20.0, 6.0, (50.0, 40.0)), "off a corner, as a straight line would leave it");
    }

    #[test]
    fn a_rim_passes_through_every_cell_of_an_outline_and_a_place_on_it_is_kept_as_a_share_of_the_box() {
        use crate::ontology::ShapeKind;
        let mut doc = crate::model::Document::default();
        for kind in ShapeKind::ALL {
            let id = doc.add(kind, "", 10.0, 10.0);
            let e = doc.element_mut(id).unwrap();
            (e.w, e.h) = (40.0, 12.0);
            let e = e.clone();
            let rim = rim(&doc.metadata.page, &e);
            assert!(!rim.is_empty(), "{kind:?}: a label on its own has its box's");
            for p in &rim {
                assert!(p.0 >= e.x - 1e-9 && p.0 <= e.right() + 1e-9 && p.1 >= e.y - 1e-9 && p.1 <= e.bottom() + 1e-9, "{kind:?}: {p:?} is off the shape");
                let back = e.port_point(e.port_at(*p));
                assert!((back.0 - p.0).abs() < 0.05 && (back.1 - p.1).abs() < 0.05, "{kind:?}: {p:?} came back as {back:?}");
            }
            // No gap wider than a cell between one place and the next along any stretch:
            // every column the outline crosses has a place in it.
            let cols: std::collections::BTreeSet<i64> = rim.iter().map(|p| p.0.floor() as i64).collect();
            let (first, last) = (*cols.first().unwrap(), *cols.last().unwrap());
            assert_eq!(cols.len() as i64, last - first + 1, "{kind:?}: a column is skipped");
        }
    }

    #[test]
    fn a_clouds_rim_is_what_shows_of_it_and_leaves_its_inside_to_be_moved_by() {
        use crate::ontology::ShapeKind;
        let mut doc = crate::model::Document::default();
        let id = doc.add(ShapeKind::External, "", 35.0, -130.0);
        let e = doc.element_mut(id).unwrap();
        (e.w, e.h) = (22.0, 6.0);
        let e = e.clone();
        let rim = rim(&doc.metadata.page, &e);
        let on = |x: f64, y: f64| rim.iter().any(|p| p.0.floor() == x && p.1.floor() == y);
        // The row through the middle: its two ends are the outline, and nothing between.
        let row = e.y + 3.0;
        let across: Vec<f64> = (0..e.w as i64).map(|i| e.x + i as f64).filter(|x| on(*x, row)).collect();
        assert!(across.iter().all(|x| *x < e.x + 3.0 || *x > e.right() - 4.0), "the outline crosses the middle of the cloud: {across:?}");
        // And it is still an outline all the way round: every column has a place.
        let cols: std::collections::BTreeSet<i64> = rim.iter().map(|p| p.0.floor() as i64).collect();
        assert_eq!(cols.len() as i64, cols.last().unwrap() - cols.first().unwrap() + 1, "a column is skipped");
    }

    const ALL: [Shape; 31] = [
        Shape::Rectangle,
        Shape::RoundedRectangle,
        Shape::Ellipse,
        Shape::Diamond,
        Shape::Cylinder,
        Shape::Cloud,
        Shape::Parallelogram,
        Shape::Hexagon,
        Shape::Dashed,
        Shape::Triangle,
        Shape::PredefinedProcess,
        Shape::Document,
        Shape::InternalStorage,
        Shape::Cube,
        Shape::Step,
        Shape::Trapezoid,
        Shape::Tape,
        Shape::Note,
        Shape::Card,
        Shape::Callout,
        Shape::StickFigure,
        Shape::DataStorage,
        Shape::Delay,
        Shape::Display,
        Shape::ManualInput,
        Shape::OffPage,
        Shape::BlockArrow,
        Shape::DoubleArrow,
        Shape::UpDownArrow,
        Shape::And,
        Shape::Or,
    ];

    #[test]
    fn every_shape_produces_at_least_one_primitive() {
        for s in ALL {
            assert!(!outline(s, 0.0, 0.0, 12.0, 5.0).is_empty(), "{s:?} produced nothing");
        }
    }

    #[test]
    fn every_shape_survives_a_tiny_box_without_panicking() {
        // A cylinder's cap height used to `clamp(1.0, h / 2.0)` and panic once h / 2 < 1.
        for s in ALL {
            let _ = outline(s, 0.6, 0.3, 4.0, 1.4);
        }
    }

    #[test]
    fn every_outline_stays_within_its_box() {
        for s in ALL {
            for p in outline(s, 3.0, 4.0, 12.0, 5.0) {
                let pts: Vec<Point> = match p {
                    CurvePrimitive::Points(v) => v,
                    CurvePrimitive::Lines(l) => l.into_iter().flat_map(|(a, b)| [a, b]).collect(),
                };
                for (x, y) in pts {
                    // A wave may dip half a cell past its edge; nothing else may leave the box.
                    assert!((2.4..=15.6).contains(&x) && (3.4..=9.6).contains(&y), "{s:?} at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_relation_leaves_a_box_at_its_edge_not_its_centre() {
        // Straight right: hits the right edge at mid-height.
        assert_eq!(edge_point(0.0, 0.0, 10.0, 4.0, (50.0, 2.0)), (10.0, 2.0));
        // Straight down: hits the bottom edge.
        assert_eq!(edge_point(0.0, 0.0, 10.0, 4.0, (5.0, 50.0)), (5.0, 4.0));
    }
}

// ─── the general palette ────────────────────────────────────────────────

/// A wave along `a → b`: `n` half-periods of sine, `amp` deep, perpendicular to the run.
fn wave(a: Point, b: Point, n: usize, amp: f64) -> Vec<Point> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(f64::EPSILON);
    let (nx, ny) = (-dy / len, dx / len);
    let steps = (len * 4.0) as usize + 8;
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let s = (t * n as f64 * PI).sin() * amp;
            (a.0 + dx * t + nx * s, a.1 + dy * t + ny * s)
        })
        .collect()
}

fn poly(pts: &[Point]) -> Vec<(Point, Point)> {
    (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect()
}

/// A half-ellipse on the right of `(cx, top..bottom)`, bulging `rx` to the right.
fn right_arc(cx: f64, y: f64, h: f64, rx: f64) -> Vec<Point> {
    ellipse_points(cx, y + h / 2.0, rx, h / 2.0, -0.5 * PI, 0.5 * PI, 32)
}

pub(crate) fn general(shape: Shape, x: f64, y: f64, w: f64, h: f64) -> Vec<CurvePrimitive> {
    let (r, b) = (x + w, y + h);
    let k = (w * 0.18).clamp(1.0, 3.0);
    match shape {
        Shape::Triangle => vec![CurvePrimitive::Lines(poly(&[(x + w / 2.0, y), (r, b), (x, b)]))],
        Shape::PredefinedProcess => {
            let mut l = rectangle_lines(x, y, w, h);
            l.push(((x + 2.0, y), (x + 2.0, b)));
            l.push(((r - 2.0, y), (r - 2.0, b)));
            vec![CurvePrimitive::Lines(l)]
        }
        Shape::Document => {
            let foot = b - 0.7;
            vec![
                CurvePrimitive::Lines(vec![((x, y), (r, y)), ((x, y), (x, foot)), ((r, y), (r, foot))]),
                CurvePrimitive::Points(wave((x, foot), (r, foot), 2, 0.6)),
            ]
        }
        Shape::InternalStorage => {
            let mut l = rectangle_lines(x, y, w, h);
            l.push(((x, y + 1.2), (r, y + 1.2)));
            l.push(((x + 3.0, y), (x + 3.0, b)));
            vec![CurvePrimitive::Lines(l)]
        }
        Shape::Cube => {
            let (dx, dy) = (3.0_f64.min(w / 3.0), 1.0_f64.min(h / 3.0));
            let mut l = rectangle_lines(x, y + dy, w - dx, h - dy);
            l.extend([
                ((x, y + dy), (x + dx, y)),
                ((x + dx, y), (r, y)),
                ((r, y), (r, b - dy)),
                ((r, b - dy), (r - dx, b)),
                ((r - dx, y + dy), (r, y)),
            ]);
            vec![CurvePrimitive::Lines(l)]
        }
        Shape::Step => vec![CurvePrimitive::Lines(poly(&[
            (x, y),
            (r - k, y),
            (r, y + h / 2.0),
            (r - k, b),
            (x, b),
            (x + k, y + h / 2.0),
        ]))],
        Shape::Trapezoid => vec![CurvePrimitive::Lines(poly(&[(x + k, y), (r - k, y), (r, b), (x, b)]))],
        Shape::Tape => vec![
            CurvePrimitive::Lines(vec![((x, y + 0.6), (x, b - 0.6)), ((r, y + 0.6), (r, b - 0.6))]),
            CurvePrimitive::Points(wave((x, y + 0.6), (r, y + 0.6), 2, 0.5)),
            CurvePrimitive::Points(wave((x, b - 0.6), (r, b - 0.6), 2, 0.5)),
        ],
        Shape::Note => {
            let f = k.min(h / 2.0);
            let mut l = poly(&[(x, y), (r - f, y), (r, y + f), (r, b), (x, b)]);
            l.push(((r - f, y), (r - f, y + f)));
            l.push(((r - f, y + f), (r, y + f)));
            vec![CurvePrimitive::Lines(l)]
        }
        Shape::Card => {
            let f = k.min(h / 2.0);
            vec![CurvePrimitive::Lines(poly(&[(x + f, y), (r, y), (r, b), (x, b), (x, y + f)]))]
        }
        Shape::Callout => {
            let foot = b - 1.5_f64.min(h / 3.0);
            let mut l = poly(&[(x, y), (r, y), (r, foot), (x + 6.0_f64.min(w / 2.0), foot), (x + 2.0_f64.min(w / 4.0), b), (x + 3.0_f64.min(w / 3.0), foot), (x, foot)]);
            l.retain(|(p, q)| p != q);
            vec![CurvePrimitive::Lines(l)]
        }
        Shape::StickFigure => {
            let cx = x + w / 2.0;
            let head_r = (w / 5.0).min(h / 6.0).max(0.6);
            let head_y = y + head_r;
            let neck = y + head_r * 2.0;
            let hip = y + h * 0.65;
            vec![
                CurvePrimitive::Points(ellipse_points(cx, head_y, head_r * 1.6, head_r, 0.0, 2.0 * PI, 32)),
                CurvePrimitive::Lines(vec![
                    ((cx, neck), (cx, hip)),
                    ((x + w * 0.15, neck + (hip - neck) * 0.35), (r - w * 0.15, neck + (hip - neck) * 0.35)),
                    ((cx, hip), (x + w * 0.2, b)),
                    ((cx, hip), (r - w * 0.2, b)),
                ]),
            ]
        }
        Shape::DataStorage => {
            let rx = (w * 0.12).clamp(1.0, 3.0);
            vec![
                CurvePrimitive::Lines(vec![((x + rx, y), (r - rx, y)), ((x + rx, b), (r - rx, b))]),
                CurvePrimitive::Points(right_arc(r - rx, y, h, rx)),
                CurvePrimitive::Points(right_arc(x + rx, y, h, rx)),
            ]
        }
        Shape::Delay | Shape::And => {
            let rx = (w * 0.3).min(w / 2.0);
            vec![
                CurvePrimitive::Lines(vec![((x, y), (r - rx, y)), ((x, b), (r - rx, b)), ((x, y), (x, b))]),
                CurvePrimitive::Points(right_arc(r - rx, y, h, rx)),
            ]
        }
        Shape::Display => {
            let rx = (w * 0.2).min(w / 3.0);
            vec![
                CurvePrimitive::Lines(vec![((x, y + h / 2.0), (x + k, y)), ((x, y + h / 2.0), (x + k, b)), ((x + k, y), (r - rx, y)), ((x + k, b), (r - rx, b))]),
                CurvePrimitive::Points(right_arc(r - rx, y, h, rx)),
            ]
        }
        Shape::ManualInput => vec![CurvePrimitive::Lines(poly(&[(x, y + 1.0_f64.min(h / 2.0)), (r, y), (r, b), (x, b)]))],
        Shape::OffPage => {
            let f = 1.5_f64.min(h / 2.0);
            vec![CurvePrimitive::Lines(poly(&[(x, y), (r, y), (r, b - f), (x + w / 2.0, b), (x, b - f)]))]
        }
        Shape::BlockArrow => {
            let (t, m) = (y + h * 0.28, y + h / 2.0);
            let bt = b - h * 0.28;
            vec![CurvePrimitive::Lines(poly(&[(x, t), (r - k, t), (r - k, y), (r, m), (r - k, b), (r - k, bt), (x, bt)]))]
        }
        Shape::DoubleArrow => {
            let (t, m) = (y + h * 0.28, y + h / 2.0);
            let bt = b - h * 0.28;
            vec![CurvePrimitive::Lines(poly(&[
                (x, m),
                (x + k, y),
                (x + k, t),
                (r - k, t),
                (r - k, y),
                (r, m),
                (r - k, b),
                (r - k, bt),
                (x + k, bt),
                (x + k, b),
            ]))]
        }
        Shape::UpDownArrow => {
            // The heads as deep as a quarter of the width, in a cell that is half as wide as
            // it is tall; the shaft half the width.
            let d = (w * 0.5).min(h * 0.3);
            let (l, rr, m) = (x + w * 0.25, r - w * 0.25, x + w / 2.0);
            vec![CurvePrimitive::Lines(poly(&[
                (m, y),
                (r, y + d),
                (rr, y + d),
                (rr, b - d),
                (r, b - d),
                (m, b),
                (x, b - d),
                (l, b - d),
                (l, y + d),
                (x, y + d),
            ]))]
        }
        Shape::Or => {
            // Flat on the left; two curves meeting at a point on the right.
            // Each curve is its own run, in order along it: a renderer that joins a run's
            // points into a line (the clean picture) drew one run of the two interleaved as a
            // zigzag from top to bottom and back, forty times.
            let (mut pts, mut mirror) = (Vec::new(), Vec::new());
            let steps = 40;
            for i in 0..=steps {
                let t = i as f64 / steps as f64;
                // A quadratic from (x, y) through a control at (r, y) to (r, mid) — and its mirror.
                let (cx, cy) = (r, y);
                let px = (1.0 - t) * (1.0 - t) * x + 2.0 * (1.0 - t) * t * cx + t * t * r;
                let py = (1.0 - t) * (1.0 - t) * y + 2.0 * (1.0 - t) * t * cy + t * t * (y + h / 2.0);
                pts.push((px, py));
                mirror.push((px, b - (py - y)));
            }
            vec![CurvePrimitive::Points(pts), CurvePrimitive::Points(mirror), CurvePrimitive::Lines(vec![((x, y), (x, b))])]
        }
        _ => Vec::new(),
    }
}

// ─── relations, as geometry ─────────────────────────────────────────────

/// A terminal cell is about twice as tall as it is wide. Arrowheads and thickness are worked
/// out in a space where that is corrected, or a symmetrical head comes out squashed.
pub const ASPECT: f64 = 2.0;

fn to_visual(p: Point) -> Point {
    (p.0, p.1 * ASPECT)
}

fn from_visual(p: Point) -> Point {
    (p.0, p.1 / ASPECT)
}

/// Pull each end of `a → b` in by the given amounts, in visual units.
fn shorten(a: Point, b: Point, by_a: f64, by_b: f64) -> (Point, Point) {
    let (va, vb) = (to_visual(a), to_visual(b));
    let (dx, dy) = (vb.0 - va.0, vb.1 - va.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < by_a + by_b + 0.5 {
        return (a, b);
    }
    let (ux, uy) = (dx / len, dy / len);
    (from_visual((va.0 + ux * by_a, va.1 + uy * by_a)), from_visual((vb.0 - ux * by_b, vb.1 - uy * by_b)))
}

/// A relation's drawing: straight segments and scattered points, in world cells. What the
/// canvas paints in braille and the vector exports write as lines and dots — one geometry,
/// so the picture on screen and the picture in the file agree.
/// Which way is out of a shape, at a place on its outline: the way a right-angled line
/// leaves it there, and the way it must not arrive from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Out {
    Left,
    Right,
    Up,
    Down,
}

impl Out {
    fn step(self) -> (i8, i8) {
        match self {
            Out::Left => (-1, 0),
            Out::Right => (1, 0),
            Out::Up => (0, -1),
            Out::Down => (0, 1),
        }
    }

    pub fn across(self) -> bool {
        matches!(self, Out::Left | Out::Right)
    }
}

/// A right-angled line as it is drawn, or `None` if it is not one worth drawing: the same
/// corners with nothing said twice — no place repeated, no corner in the middle of a
/// straight stretch — refused if it doubles back on itself, sets out any way but `d1`, or
/// arrives any way but into `d2`.
fn settle(pts: &[Point], d1: Option<Out>, d2: Option<Out>) -> Option<Vec<Point>> {
    let heading = |a: Point, b: Point| {
        let sign = |v: f64| if v.abs() < 1e-9 { 0 } else if v > 0.0 { 1 } else { -1 };
        (sign(b.0 - a.0), sign(b.1 - a.1))
    };
    let mut out: Vec<Point> = Vec::new();
    for &p in pts {
        if out.last().is_some_and(|q| heading(*q, p) == (0, 0)) {
            continue;
        }
        if out.len() >= 2 {
            let (was, is) = (heading(out[out.len() - 2], out[out.len() - 1]), heading(out[out.len() - 1], p));
            if was == is {
                out.pop();
            } else if was == (-is.0, -is.1) {
                return None;
            }
        }
        out.push(p);
    }
    if out.len() >= 2 {
        let (first, last) = (heading(out[0], out[1]), heading(out[out.len() - 2], out[out.len() - 1]));
        if d1.is_some_and(|d| d.step() != first) || d2.is_some_and(|d| (-d.step().0, -d.step().1) != last) {
            return None;
        }
    }
    Some(out)
}

/// A right-angled line from `p1` to `p2` that leaves each shape squarely: straight out of
/// the side it is attached on, and straight into the side it arrives at — never along an
/// edge, and never through the shape it has just left. Each end says which way is out of
/// its shape there and how far the line runs that way before it may turn; an end that says
/// neither — the corner of a box, a place that is not on a shape — is reached any way.
///
/// `plain` is the three-legged line [`route_from`] draws, and is what comes back whenever it
/// already does all of that: two shapes facing each other are joined as they always were.
/// Otherwise the fewest corners that will do, of the ways a hand would draw it — one
/// corner; out, across and in; or out, round and in.
pub fn squared(p1: Point, out1: Option<(Out, f64)>, p2: Point, out2: Option<(Out, f64)>, plain: Vec<Point>) -> Vec<Point> {
    let (d1, d2) = (out1.map(|o| o.0), out2.map(|o| o.0));
    if settle(&plain, d1, d2).is_some() {
        return plain;
    }
    let off = |p: Point, out: Option<(Out, f64)>| out.map_or(p, |(d, reach)| (p.0 + d.step().0 as f64 * reach, p.1 + d.step().1 as f64 * reach));
    let (a, b) = (off(p1, out1), off(p2, out2));
    let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let ways = [
        vec![p1, (p2.0, p1.1), p2],
        vec![p1, (p1.0, p2.1), p2],
        vec![p1, a, (b.0, a.1), b, p2],
        vec![p1, a, (a.0, b.1), b, p2],
        vec![p1, a, (mx, a.1), (mx, b.1), b, p2],
        vec![p1, a, (a.0, my), (b.0, my), b, p2],
    ];
    // The first of the shortest: `min_by_key` keeps the earliest of equals, and the ways
    // are listed plainest first.
    ways.iter().filter_map(|w| settle(w, d1, d2)).min_by_key(|w| w.len()).unwrap_or(plain)
}

/// A rectangle a line is led round: its left, top, width and height, in cells.
pub type Rect = (f64, f64, f64, f64);

/// How far a line led round a shape stays clear of it, across and down: the same to the eye
/// both ways — a cell is twice as tall as it is wide — and room for the line's own weight.
pub const CLEAR: (f64, f64) = (2.0, 1.0);

/// What a corner costs a line led round shapes, in cells of its length: a route with one
/// corner fewer is taken until it is this much longer.
const CORNER: f64 = 8.0;

/// Whether the line through `pts` passes through the inside of any of `rects`. Along an
/// edge is not through: a line may run beside a shape and touch it.
pub fn crosses(pts: &[Point], rects: &[Rect]) -> bool {
    const IN: f64 = 0.01;
    pts.windows(2).any(|s| {
        rects.iter().any(|r| {
            let (lo, hi) = ((r.0 + IN, r.1 + IN), (r.0 + r.2 - IN, r.1 + r.3 - IN));
            if lo.0 >= hi.0 || lo.1 >= hi.1 {
                return false;
            }
            // Liang–Barsky: the stretch of the segment that is inside the rectangle.
            let (d, mut t0, mut t1) = ((s[1].0 - s[0].0, s[1].1 - s[0].1), 0.0f64, 1.0f64);
            for (p, q) in [(-d.0, s[0].0 - lo.0), (d.0, hi.0 - s[0].0), (-d.1, s[0].1 - lo.1), (d.1, hi.1 - s[0].1)] {
                if p == 0.0 {
                    if q < 0.0 {
                        return false;
                    }
                } else if p < 0.0 {
                    t0 = t0.max(q / p);
                } else {
                    t1 = t1.min(q / p);
                }
            }
            t0 < t1
        })
    })
}

/// A right-angled line from `p1` to `p2` that goes through none of `rects`, or `None` where
/// there is no such line. Each end says which way is out of its shape there, as for
/// [`squared`]; the line runs out that far ([`CLEAR`]) before it may turn, and comes in the
/// same way.
///
/// The line keeps to a grid ruled along the edges of the rectangles, each set out by
/// [`CLEAR`], and through the two ends: the shortest way along it, a corner counted as
/// [`CORNER`] cells, so the line turns no more than it has to. A rectangle an end is
/// inside of is not in the way of it — that end could go nowhere.
///
/// (A line was drawn where its two ends put it and nowhere else: on a diagram of any size
/// it went through whatever lay between them, name and all.)
pub fn around(p1: Point, out1: Option<Out>, p2: Point, out2: Option<Out>, rects: &[Rect]) -> Option<Vec<Point>> {
    use std::collections::BinaryHeap;
    const NEAR: f64 = 0.001;
    let off = |p: Point, out: Option<Out>| out.map_or(p, |d| (p.0 + d.step().0 as f64 * CLEAR.0, p.1 + d.step().1 as f64 * CLEAR.1));
    let (a, b) = (off(p1, out1), off(p2, out2));
    let inside = |p: Point, r: &Rect| p.0 > r.0 + NEAR && p.0 < r.0 + r.2 - NEAR && p.1 > r.1 + NEAR && p.1 < r.1 + r.3 - NEAR;
    let walls: Vec<Rect> = rects
        .iter()
        .map(|r| (r.0 - CLEAR.0, r.1 - CLEAR.1, r.2 + CLEAR.0 * 2.0, r.3 + CLEAR.1 * 2.0))
        .filter(|r| !inside(a, r) && !inside(b, r))
        .collect();
    let ruled = |own: [f64; 3], edges: &mut dyn Iterator<Item = f64>| {
        let mut v: Vec<f64> = own.into_iter().chain(edges).collect();
        v.sort_by(|x, y| x.total_cmp(y));
        v.dedup_by(|x, y| (*x - *y).abs() < NEAR);
        v
    };
    let xs = ruled([a.0, b.0, (a.0 + b.0) / 2.0], &mut walls.iter().flat_map(|r| [r.0, r.0 + r.2]));
    let ys = ruled([a.1, b.1, (a.1 + b.1) / 2.0], &mut walls.iter().flat_map(|r| [r.1, r.1 + r.3]));
    let at = |v: &[f64], x: f64| v.iter().position(|y| (*y - x).abs() < NEAR);
    let (start, goal) = ((at(&xs, a.0)?, at(&ys, a.1)?), (at(&xs, b.0)?, at(&ys, b.1)?));
    // A step from one ruling to the next is all inside a rectangle or all outside it, since
    // every edge is a ruling: where its middle is says which.
    let shut = |p: Point, q: Point| walls.iter().any(|r| inside(((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0), r));
    // Left, right, up, down; a state is a place and the way the line came to it.
    const WAYS: [(i64, i64); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
    let way = |d: Out| WAYS.iter().position(|w| (w.0 as i8, w.1 as i8) == d.step()).unwrap_or(0);
    let (w, h) = (xs.len(), ys.len());
    let state = |i: usize, j: usize, d: usize| (j * w + i) * 4 + d;
    let cost = |c: f64| (c * 64.0).round() as u64;
    let mut best = vec![u64::MAX; w * h * 4];
    let mut came: Vec<usize> = vec![usize::MAX; w * h * 4];
    let mut heap = BinaryHeap::new();
    for d in 0..4 {
        // Setting out any way but straight on is a corner; back into the shape is no way.
        let first = match out1.map(way) {
            Some(o) if WAYS[o] == (-WAYS[d].0, -WAYS[d].1) => continue,
            Some(o) if o != d => cost(CORNER),
            _ => 0,
        };
        best[state(start.0, start.1, d)] = first;
        heap.push(std::cmp::Reverse((first, state(start.0, start.1, d))));
    }
    // The way the line must be going as it reaches the far end: into its shape.
    let into = out2.map(|o| WAYS.iter().position(|w| *w == (-WAYS[way(o)].0, -WAYS[way(o)].1)).unwrap_or(0));
    let mut end = None;
    while let Some(std::cmp::Reverse((c, s))) = heap.pop() {
        if c > best[s] {
            continue;
        }
        let (d, i, j) = (s % 4, (s / 4) % w, (s / 4) / w);
        if (i, j) == goal && into.is_none_or(|o| o == d || (i, j) == start) {
            end = Some(s);
            break;
        }
        for (n, step) in WAYS.iter().enumerate() {
            if *step == (-WAYS[d].0, -WAYS[d].1) {
                continue;
            }
            let (ni, nj) = (i as i64 + step.0, j as i64 + step.1);
            if ni < 0 || nj < 0 || ni >= w as i64 || nj >= h as i64 {
                continue;
            }
            let (ni, nj) = (ni as usize, nj as usize);
            let (p, q) = ((xs[i], ys[j]), (xs[ni], ys[nj]));
            if shut(p, q) {
                continue;
            }
            let next = c + cost((q.0 - p.0).abs() + (q.1 - p.1).abs() * ASPECT) + if n == d { 0 } else { cost(CORNER) };
            let t = state(ni, nj, n);
            if next < best[t] {
                best[t] = next;
                came[t] = s;
                heap.push(std::cmp::Reverse((next, t)));
            }
        }
    }
    let mut back = vec![p2];
    let mut s = end?;
    loop {
        back.push((xs[(s / 4) % w], ys[(s / 4) / w]));
        if came[s] == usize::MAX {
            break;
        }
        s = came[s];
    }
    back.push(p1);
    back.reverse();
    // Said once: no place twice running, and no corner in the middle of a straight stretch.
    let mut out: Vec<Point> = Vec::new();
    for p in back {
        if out.last().is_some_and(|l| (l.0 - p.0).abs() < NEAR && (l.1 - p.1).abs() < NEAR) {
            continue;
        }
        if matches!(out[..], [.., l, m] if ((l.0 - m.0).abs() < NEAR && (m.0 - p.0).abs() < NEAR) || ((l.1 - m.1).abs() < NEAR && (m.1 - p.1).abs() < NEAR)) {
            out.pop();
        }
        out.push(p);
    }
    Some(out)
}

/// The line a relation takes from `p1` to `p2`, as the points it passes through.
///
/// Straight is the two ends. Orthogonal leaves along the longer axis, turns at `elbow` cells
/// from the tail (half way when blank), crosses, and turns again into the head — three legs
/// at right angles, the way a desktop tool routes. Curved is a cubic whose handles point
/// along that same axis, sampled finely enough that braille and paper both see a curve.
/// Told which way to leave first: across (from a side) or down (from a top or bottom edge),
/// so an orthogonal route never runs along the edge it starts on; `None` picks the longer
/// axis.
pub fn route_from(p1: Point, p2: Point, route: crate::ontology::Route, elbow: Option<i64>, across_first: Option<bool>) -> Vec<Point> {
    use crate::ontology::Route;
    let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
    // Which way the line mostly goes, in what the eye sees: a cell is twice as tall as wide.
    let across = across_first.unwrap_or(dx.abs() >= dy.abs() * ASPECT);
    match route {
        Route::Straight => vec![p1, p2],
        Route::Orthogonal => {
            if across {
                let mx = p1.0 + elbow.map_or(dx / 2.0, |e| e as f64 * dx.signum());
                vec![p1, (mx, p1.1), (mx, p2.1), p2]
            } else {
                let my = p1.1 + elbow.map_or(dy / 2.0, |e| e as f64 * dy.signum());
                vec![p1, (p1.0, my), (p2.0, my), p2]
            }
        }
        Route::Curved => {
            let (c1, c2) = if across { ((p1.0 + dx / 2.0, p1.1), (p2.0 - dx / 2.0, p2.1)) } else { ((p1.0, p1.1 + dy / 2.0), (p2.0, p2.1 - dy / 2.0)) };
            let n = ((dx.abs() + dy.abs() * ASPECT) * 2.0).clamp(8.0, 200.0) as usize;
            (0..=n)
                .map(|i| {
                    let t = i as f64 / n as f64;
                    let (u, tt) = (1.0 - t, t);
                    let w = [u * u * u, 3.0 * u * u * tt, 3.0 * u * tt * tt, tt * tt * tt];
                    (w[0] * p1.0 + w[1] * c1.0 + w[2] * c2.0 + w[3] * p2.0, w[0] * p1.1 + w[1] * c1.1 + w[2] * c2.1 + w[3] * p2.1)
                })
                .collect()
        }
    }
}

/// Whether the segment from `a` to `b` passes through the rectangle `(left, top, right,
/// bottom)` — clipped to it, something is left. A segment lying along an edge does not.
pub fn segment_meets_rect(a: Point, b: Point, (l, t, r, bt): (f64, f64, f64, f64)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [(-dx, a.0 - l), (dx, r - a.0), (-dy, a.1 - t), (dy, bt - a.1)] {
        if p == 0.0 {
            if q <= 0.0 {
                return false;
            }
        } else {
            let at = q / p;
            if p < 0.0 {
                t0 = t0.max(at);
            } else {
                t1 = t1.min(at);
            }
        }
    }
    t0 < t1
}

/// The point `t` of the way along a route, by length as the eye sees it — where a label
/// or a node mark sits on a line that is not straight.
pub fn along(pts: &[Point], t: f64) -> Point {
    if pts.len() < 2 {
        return pts.first().copied().unwrap_or((0.0, 0.0));
    }
    let seg_len = |a: Point, b: Point| {
        let (va, vb) = (to_visual(a), to_visual(b));
        ((vb.0 - va.0).powi(2) + (vb.1 - va.1).powi(2)).sqrt()
    };
    let total: f64 = pts.windows(2).map(|w| seg_len(w[0], w[1])).sum();
    let mut want = total * t.clamp(0.0, 1.0);
    for w in pts.windows(2) {
        let l = seg_len(w[0], w[1]);
        if want <= l || l <= 0.0 {
            let f = if l > 0.0 { want / l } else { 0.0 };
            return (w[0].0 + (w[1].0 - w[0].0) * f, w[0].1 + (w[1].1 - w[0].1) * f);
        }
        want -= l;
    }
    pts[pts.len() - 1]
}

/// A relation drawn along a route: every leg in the line's style and width, the ends at the
/// first and last legs' directions, sized as the notation says.
pub fn relation_along(pts: &[Point], n: &crate::ontology::Notation) -> (Vec<(Point, Point)>, Vec<Point>) {
    use crate::ontology::{End, LineStyle};
    let mut lines = Vec::new();
    let mut points = Vec::new();
    if pts.len() < 2 {
        return (lines, points);
    }
    let scale = n.end_size.scale();
    // Shorten the line so a hollow head or a diamond is not drawn over by it.
    let trim = |e: End| match e {
        End::Triangle | End::Diamond | End::HollowDiamond => 2.0 * scale,
        End::Dot | End::Circle => 0.6 * scale,
        _ => 0.0,
    };
    let mut line = |a: Point, b: Point| match n.line {
        LineStyle::Dotted => points.extend(dashed_line(a, b, 0.4, 0.9)),
        LineStyle::Dashed => points.extend(dashed_line(a, b, 1.6, 1.0)),
        LineStyle::Solid => lines.push((a, b)),
    };
    let last = pts.len() - 1;
    for i in 0..last {
        let (mut a, mut b) = (pts[i], pts[i + 1]);
        if i == 0 {
            a = shorten(a, b, trim(n.tail), 0.0).0;
        }
        if i == last - 1 {
            b = shorten(a, b, 0.0, trim(n.head)).1;
        }
        line(a, b);
        // Width is extra strokes a braille dot to either side — one for 2, both for 3.
        let (va, vb) = (to_visual(a), to_visual(b));
        let (dx, dy) = (vb.0 - va.0, vb.1 - va.1);
        let len = (dx * dx + dy * dy).sqrt();
        if n.width > 1 && len > f64::EPSILON {
            let (nx, ny) = (-dy / len * 0.5, dx / len * 0.5);
            let side = |s: f64| (from_visual((va.0 + nx * s, va.1 + ny * s)), from_visual((vb.0 + nx * s, vb.1 + ny * s)));
            let (a2, b2) = side(1.0);
            line(a2, b2);
            if n.width > 2 {
                let (a3, b3) = side(-1.0);
                line(a3, b3);
            }
        }
    }
    end(pts[last], pts[last - 1], n.head, scale, &mut lines, &mut points);
    end(pts[0], pts[1], n.tail, scale, &mut lines, &mut points);
    (lines, points)
}

/// What sits at `tip`, pointing away from `from`, `scale` times the usual size.
fn end(tip: Point, from: Point, end: crate::ontology::End, scale: f64, lines: &mut Vec<(Point, Point)>, points: &mut Vec<Point>) {
    use crate::ontology::End;
    if end == End::None {
        return;
    }
    let (vt, vf) = (to_visual(tip), to_visual(from));
    let (dx, dy) = (vt.0 - vf.0, vt.1 - vf.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < f64::EPSILON {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    // A crow's-foot end is two marks: the one at the tip, and the other drawn as if the
    // line ended just behind it — a crow's foot is longer than a bar, so it is cleared by
    // more.
    if let Some((at_tip, behind)) = end.compound() {
        self::end(tip, from, at_tip, scale, lines, points);
        let clear = if at_tip == End::Crow { 2.7 } else { 1.2 } * scale;
        let back = from_visual((vt.0 - ux * clear, vt.1 - uy * clear));
        self::end(back, from, behind, scale, lines, points);
        return;
    }
    let (nx, ny) = (-uy, ux);
    let mut seg = |p: Point, q: Point| lines.push((from_visual(p), from_visual(q)));
    let along = |d: f64, s: f64| (vt.0 - ux * d * scale + nx * s * scale, vt.1 - uy * d * scale + ny * s * scale);
    // Heads are small and made of few strokes: at braille resolution a filled shape is a
    // blob, so "filled" is a spine down the middle and "hollow" is its absence.
    match end {
        End::None => {}
        End::Arrow => {
            let (l, r) = (along(2.0, 0.9), along(2.0, -0.9));
            seg(vt, l);
            seg(vt, r);
            seg(l, r);
            seg(vt, along(2.0, 0.0));
        }
        End::Open => {
            seg(vt, along(2.0, 0.9));
            seg(vt, along(2.0, -0.9));
        }
        End::Triangle => {
            let (l, r) = (along(2.0, 1.0), along(2.0, -1.0));
            seg(vt, l);
            seg(vt, r);
            seg(l, r);
        }
        End::Diamond | End::HollowDiamond => {
            let (mid_l, mid_r, back) = (along(1.0, 0.8), along(1.0, -0.8), along(2.0, 0.0));
            seg(vt, mid_l);
            seg(vt, mid_r);
            seg(mid_l, back);
            seg(mid_r, back);
            if end == End::Diamond {
                seg(vt, back);
            }
        }
        End::Dot | End::Circle => {
            let c = from_visual(along(0.6, 0.0));
            let (rx, ry) = if end == End::Dot { (0.5 * scale, 0.25 * scale) } else { (0.7 * scale, 0.35 * scale) };
            points.extend(ellipse_points(c.0, c.1, rx, ry, 0.0, std::f64::consts::TAU, 20));
        }
        // Entity-relationship ends. A crow's foot fans three strokes from a point back on
        // the line out to the tip; a bar crosses the line just short of it.
        End::Crow => {
            let back = along(2.4, 0.0);
            seg(back, along(0.0, 1.2));
            seg(back, along(0.0, -1.2));
            seg(back, vt);
        }
        End::Bar => seg(along(1.0, 1.2), along(1.0, -1.2)),
        End::ExactlyOne | End::ZeroOrOne | End::OneOrMany | End::ZeroOrMany => unreachable!("a compound end was taken apart above"),
    }
}

/// The same outline drawn by hand: every straight edge wanders a little either side of
/// where it should be, every curve too, the way a whiteboard marker does. Deterministic —
/// the wobble comes from `seed`, so a shape sketches the same way every frame and in every
/// export, and does not shimmer.
///
/// `amp` is how far, in cells across; down is half that, so the wobble reads the same in
/// both directions on cells twice as tall as they are wide.
pub fn sketch(prims: Vec<CurvePrimitive>, seed: u64, amp: f64) -> Vec<CurvePrimitive> {
    let mut n = 0u64;
    // A slow wave along the stroke — wavelengths of several cells, the way a hand drifts —
    // with a faint faster one over it. Not a jitter: a jitter reads as torn paper.
    let mut wave = move |seed_n: u64| {
        n += 1;
        let phase = hash(seed ^ (seed_n << 8) ^ n) as f64 / u64::MAX as f64 * std::f64::consts::TAU;
        let k = 0.8 + hash(seed ^ n) as f64 / u64::MAX as f64 * 0.4;
        move |t: f64| (t * 0.9 * k + phase).sin() * 0.75 + (t * 2.3 + phase * 3.0).sin() * 0.25
    };
    // Ends stay put, so a corner still meets and an arc still joins its edge; the middle
    // wanders.
    let pinned = |t: f64| 1.0 - (2.0 * t - 1.0).powi(4);
    prims
        .into_iter()
        .map(|p| match p {
            CurvePrimitive::Lines(ls) => {
                let mut pts = Vec::new();
                for (a, b) in ls {
                    let w = wave(0);
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let len = (dx * dx + dy * dy).sqrt().max(0.01);
                    let (nx, ny) = (-dy / len, dx / len * 0.5);
                    let steps = ((len * 2.0).ceil() as usize).clamp(2, 60);
                    let mut prev = a;
                    for i in 1..=steps {
                        let t = i as f64 / steps as f64;
                        let off = w(t * len) * amp * pinned(t);
                        let q = (a.0 + dx * t + nx * off, a.1 + dy * t + ny * off);
                        pts.push((prev, q));
                        prev = q;
                    }
                }
                CurvePrimitive::Lines(pts)
            }
            CurvePrimitive::Points(ps) => {
                if ps.len() < 3 {
                    return CurvePrimitive::Points(ps);
                }
                let w = wave(1);
                // Distance along the curve at each point, so the wave has the same
                // wavelength on an arc as on an edge.
                let mut along = vec![0.0; ps.len()];
                for i in 1..ps.len() {
                    let (dx, dy) = (ps[i].0 - ps[i - 1].0, ps[i].1 - ps[i - 1].1);
                    along[i] = along[i - 1] + (dx * dx + dy * dy).sqrt();
                }
                let total = along[ps.len() - 1].max(0.01);
                let (f, l) = (ps[0], ps[ps.len() - 1]);
                let closed = (f.0 - l.0).abs() < 0.5 && (f.1 - l.1).abs() < 0.5;
                let out = (0..ps.len())
                    .map(|i| {
                        let (p0, p1) = (ps[i.saturating_sub(1)], ps[(i + 1).min(ps.len() - 1)]);
                        let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
                        let d = (dx * dx + dy * dy).sqrt().max(0.01);
                        let env = if closed { 1.0 } else { pinned(along[i] / total) };
                        let off = w(along[i]) * amp * env;
                        (ps[i].0 - dy / d * off, ps[i].1 + dx / d * off * 0.5)
                    })
                    .collect();
                CurvePrimitive::Points(out)
            }
        })
        .collect()
}

fn hash(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^ (x >> 33)
}

#[cfg(test)]
mod route_tests {
    use super::*;
    use crate::ontology::{End, EndSize, LineStyle, Notation, Route};

    fn plain() -> Notation {
        Notation { line: LineStyle::Solid, tail: End::None, head: End::Arrow, width: 1, color: None, route: Route::Straight, end_size: EndSize::Normal, opacity: 100 }
    }

    #[test]
    fn a_line_led_round_a_rectangle_stays_clear_of_it_and_square() {
        let wall: Rect = (20.0, 0.0, 10.0, 10.0);
        let (p1, p2) = ((10.0, 5.0), (40.0, 5.0));
        assert!(crosses(&[p1, p2], &[wall]), "end to end goes through it");
        assert!(!crosses(&[(0.0, 0.0), (50.0, 0.0)], &[wall]), "along its edge is not through it");
        let led = around(p1, Some(Out::Right), p2, Some(Out::Left), &[wall]).expect("there is a way round");
        assert_eq!((led[0], led[led.len() - 1]), (p1, p2), "its ends are where they were: {led:?}");
        assert!(!crosses(&led, &[wall]), "{led:?}");
        assert!(led.windows(2).all(|s| s[0].0 == s[1].0 || s[0].1 == s[1].1), "every leg across or up and down: {led:?}");
        assert!(led.iter().all(|p| p.1 >= 5.0 || p.1 <= -CLEAR.1), "and what goes over the top is clear of it: {led:?}");
        assert_eq!(led.len(), 6, "out, up, over, down and in — no corner it does not need: {led:?}");
        // Straight out of the first shape and straight into the second.
        assert_eq!((led[0].1, led[led.len() - 2].1), (led[1].1, p2.1), "{led:?}");
    }

    #[test]
    fn a_line_walled_in_on_every_side_has_no_way_round() {
        // A ring of four rectangles round the far end, their corners closed by the clearance.
        let ring: [Rect; 4] = [(30.0, 0.0, 20.0, 2.0), (30.0, 8.0, 20.0, 2.0), (30.0, 0.0, 2.0, 10.0), (48.0, 0.0, 2.0, 10.0)];
        assert_eq!(around((0.0, 5.0), Some(Out::Right), (40.0, 5.0), None, &ring), None);
    }

    #[test]
    fn an_orthogonal_route_turns_twice_a_curve_bends_and_a_point_along_follows_the_length() {
        let (p1, p2) = ((0.0, 0.0), (40.0, 10.0));
        assert_eq!(route_from(p1, p2, Route::Straight, None, None), vec![p1, p2]);
        let o = route_from(p1, p2, Route::Orthogonal, None, None);
        assert_eq!(o, vec![p1, (20.0, 0.0), (20.0, 10.0), p2], "half way across, then down");
        let o = route_from(p1, p2, Route::Orthogonal, Some(5), None);
        assert_eq!(o[1], (5.0, 0.0), "an elbow: five cells from the tail");
        let o = route_from((0.0, 0.0), (4.0, 20.0), Route::Orthogonal, None, None);
        assert_eq!(o[1], (0.0, 10.0), "mostly down: leaves downward first");
        let c = route_from(p1, p2, Route::Curved, None, None);
        assert!(c.len() > 8 && c[0] == p1 && c[c.len() - 1] == p2);
        let mid = c[c.len() / 2];
        assert!(mid.1 > 2.0 && mid.1 < 8.0 && mid.0 > 15.0 && mid.0 < 25.0, "the curve passes near the middle: {mid:?}");
        assert_eq!(along(&[p1, (20.0, 0.0), (20.0, 10.0), p2], 0.5).0, 20.0, "half way along the orthogonal route is on its cross leg");
        assert_eq!(along(&[p1, p2], 0.25), (10.0, 2.5));
    }

    #[test]
    fn a_relation_along_a_route_draws_every_leg_and_sizes_its_ends() {
        let pts = vec![(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (40.0, 10.0)];
        let (lines, _) = relation_along(&pts, &plain());
        assert!(lines.len() >= 3 + 4, "three legs and an arrowhead's strokes: {}", lines.len());
        let mut big = plain();
        big.end_size = EndSize::Large;
        let (large, _) = relation_along(&pts, &big);
        let span = |ls: &[(Point, Point)]| ls[ls.len() - 4..].iter().map(|(a, b)| (a.0 - b.0).abs()).fold(0.0, f64::max);
        assert!(span(&large) > span(&lines) * 1.3, "a large head reaches further back");
    }
}

#[cfg(test)]
mod sketch_tests {
    use super::*;

    #[test]
    fn a_shear_leans_the_top_left_and_the_bottom_right_by_half_the_skew_each() {
        let b = (0.0, 0.0, 20.0, 6.0);
        let prims = sheared(outline(Shape::Rectangle, 0.0, 0.0, 20.0, 6.0), (4.0, 0.0), b);
        let CurvePrimitive::Lines(ls) = &prims[0] else { panic!() };
        assert_eq!(ls[0].0, (-2.0, 0.0), "top left");
        assert_eq!(ls[1].1, (22.0, 6.0), "bottom right");
        let prims = sheared(outline(Shape::Rectangle, 0.0, 0.0, 20.0, 6.0), (0.0, 2.0), b);
        let CurvePrimitive::Lines(ls) = &prims[0] else { panic!() };
        assert_eq!(ls[0].0, (0.0, -1.0), "down-lean: the left edge up a cell");
        assert_eq!(ls[1].1, (20.0, 7.0), "and the right edge down one");
        assert_eq!(sheared(outline(Shape::Rectangle, 0.0, 0.0, 20.0, 6.0), (0.0, 0.0), b), outline(Shape::Rectangle, 0.0, 0.0, 20.0, 6.0));
    }

    #[test]
    fn a_sketched_outline_keeps_its_corners_wanders_between_them_and_repeats() {
        let prims = outline(Shape::Rectangle, 0.0, 0.0, 20.0, 6.0);
        let a = sketch(prims.clone(), 7, 0.4);
        let b = sketch(prims, 7, 0.4);
        assert_eq!(a, b, "the same seed draws the same hand");
        let CurvePrimitive::Lines(ls) = &a[0] else { panic!() };
        assert!(ls.len() > 4, "each edge became several pieces");
        assert_eq!(ls[0].0, (0.0, 0.0), "the corner stays");
        let off = ls.iter().map(|(p, _)| (p.1 - if p.0 > 0.5 && p.0 < 19.5 && p.1 < 3.0 { 0.0 } else { p.1 }).abs()).fold(0.0, f64::max);
        assert!(off > 0.05 && off <= 0.4, "the top edge wanders, but not far: {off}");
    }
}
