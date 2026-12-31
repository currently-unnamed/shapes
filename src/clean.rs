//! The clean picture — the diagram drawn the way a desktop diagram tool draws it: a white
//! ground, a light grid, solid black outlines, filled arrowheads, sans-serif labels.
//!
//! The braille picture is the terminal's; this one is for showing someone. Both are built
//! from the same geometry (`shapes::outline`, `shapes::relation`, `canvas::label_lines`), so
//! they agree about where everything is — but here a sampled curve becomes a polyline, a
//! dashed run becomes a dash pattern, and an arrowhead becomes a filled polygon. It is the
//! picture `V` previews, and the `clean` style of every export.

use image::{Rgba, RgbaImage};

use crate::export::{Appearance, Item, Options, Picture, CELL_H, CELL_W};
use crate::model::{Document, Element, Ground, Node};
use crate::ontology::{mix, Colour, End, LineStyle, Paint, Shape};
use crate::shapes::{self, inside_polygon, CurvePrimitive, Point};
use crate::ui::canvas;

const INK: [u8; 3] = [0, 0, 0];
const PAPER: [u8; 3] = [255, 255, 255];
const GRID_MINOR: [u8; 3] = [232, 232, 232];
const GRID_MAJOR: [u8; 3] = [208, 208, 208];

/// draw.io's sizes, at our scale. Its default shape is 120 by 60 with a 12px name; ours is a
/// box of cells, ten pixels by twenty, and comes out about five thirds as large — so a size
/// taken from draw.io is multiplied by this before it is drawn. Setting 12px on a shape this
/// much bigger is what made the name a tenth of the box and unreadable.
const DRAWIO: f64 = 5.0 / 3.0;
/// The name, and the two corner texts (the type above, the reference below): 12px and 9px.
const NAME: f64 = 12.0 * DRAWIO;
const CORNER: f64 = 9.0 * DRAWIO;
/// A line's label: draw.io's 11px edge label, near enough.
const CAPTION: f64 = 10.0 * DRAWIO;
/// How far the corner texts stand off the outline.
const CORNER_PAD: f64 = 5.0;
/// An outline or a line, one unit wide.
const STROKE: f64 = 2.0;

/// How far a grouping's wash is from the page toward its tint, on paper: under half of the
/// pastel its layer's things are filled with, so a thing stays the most solid mark on the
/// page and what holds it stays behind it.
const SHEET: f64 = 0.45;
/// The same on a dark ground, where the tint is the layer's accent and a little is a lot.
const SHEET_DARK: f64 = 0.12;
/// The pastel stood in for on a layer whose things are plain paper (the application's, a
/// sketch's): a white wash on white is no wash, and a grey one lets a white box inside it
/// read as a card.
const PLAIN_TINT: [u8; 3] = [222, 222, 222];

/// What a grouping is washed with, and how strongly: its layer's own colour domain, the
/// pastel on paper and the accent on a dark ground.
fn sheet(e: &Element, dark: bool) -> ([u8; 3], f64) {
    let layer = e.kind.layer();
    if dark {
        return (crate::ui::theme::layer_rgb(layer, false), SHEET_DARK);
    }
    (layer.pastel().filter(|c| *c != PAPER).unwrap_or(PLAIN_TINT), SHEET)
}

/// The ground at a point of the picture: the wash of the smallest grouping it lies in, or
/// the page. `washes` runs from the largest grouping to the smallest.
fn ground_at(washes: &[Wash], p: Point, page: [u8; 3]) -> [u8; 3] {
    wash_at(washes, p).map_or(page, |w| w.color)
}

/// A grouping's ground as it was laid: where, and in what colour.
struct Wash {
    rect: (f64, f64, f64, f64),
    color: [u8; 3],
}

fn wash_at(washes: &[Wash], p: Point) -> Option<&Wash> {
    washes.iter().rev().find(|w| p.0 >= w.rect.0 && p.0 <= w.rect.2 && p.1 >= w.rect.1 && p.1 <= w.rect.3)
}

/// How far apart a hatch's lines are, in pixels at scale one: wide enough that a name set
/// over them still reads, close enough that a small overlap gets several.
const HATCH_GAP: f64 = 14.0;

/// Where groupings cross — overlap with neither holding the other — and how many deep:
/// rectangles that do not overlap one another, each with one less than the number of
/// groupings over it that cross another over it — one where two cross, two where a third
/// crosses either. `rects` runs from the largest grouping to the smallest, as the washes
/// do, so the one on top is the last that covers a place, and a place is counted only if
/// the one on top is among those crossing.
///
/// Nesting is not crossing: a grouping wholly inside another is already told from it by
/// its ground, and one wholly inside a crossing lays its own ground over the hatch. What
/// the grounds cannot say is a partial overlap — the two halves of a grouping that
/// straddles another's edge are one colour, and two washes that cross are one wash.
pub(crate) fn crossings(rects: &[(f64, f64, f64, f64)]) -> Vec<((f64, f64, f64, f64), usize)> {
    const EPS: f64 = 1e-6;
    let holds = |a: &(f64, f64, f64, f64), b: &(f64, f64, f64, f64)| a.0 <= b.0 + EPS && a.1 <= b.1 + EPS && a.2 >= b.2 - EPS && a.3 >= b.3 - EPS;
    let cross = |a: &(f64, f64, f64, f64), b: &(f64, f64, f64, f64)| {
        a.0.max(b.0) < a.2.min(b.2) - EPS && a.1.max(b.1) < a.3.min(b.3) - EPS && !holds(a, b) && !holds(b, a)
    };
    if !rects.iter().enumerate().any(|(i, a)| rects[i + 1..].iter().any(|b| cross(a, b))) {
        return Vec::new();
    }
    // Every edge of every grouping cuts the picture; within one cell of that cutting the
    // same groupings cover every point, so the cell is asked once, at its middle.
    let cuts = |f: fn(&(f64, f64, f64, f64)) -> [f64; 2]| {
        let mut v: Vec<f64> = rects.iter().flat_map(f).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v.dedup_by(|a, b| (*a - *b).abs() < EPS);
        v
    };
    let (xs, ys) = (cuts(|r| [r.0, r.2]), cuts(|r| [r.1, r.3]));
    let mut out: Vec<((f64, f64, f64, f64), usize)> = Vec::new();
    for y in ys.windows(2) {
        // A run of cells along the row with the same depth is one rectangle.
        let mut run: Option<((f64, f64, f64, f64), usize)> = None;
        for x in xs.windows(2) {
            let mid = ((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0);
            let over: Vec<&(f64, f64, f64, f64)> = rects.iter().filter(|r| mid.0 > r.0 && mid.0 < r.2 && mid.1 > r.1 && mid.1 < r.3).collect();
            let crossing: Vec<bool> = over.iter().map(|r| over.iter().any(|o| cross(r, o))).collect();
            let depth = if crossing.last() == Some(&true) { crossing.iter().filter(|c| **c).count() - 1 } else { 0 };
            match &mut run {
                Some((r, d)) if *d == depth => r.2 = x[1],
                _ => {
                    out.extend(run.take().filter(|(_, d)| *d > 0));
                    run = Some(((x[0], y[0], x[1], y[1]), depth));
                }
            }
        }
        out.extend(run.filter(|(_, d)| *d > 0));
    }
    out
}

/// The lines of a hatch over a rectangle: diagonals `gap` apart, rising to the right, or
/// falling when `fall`. They are placed on the picture and not on the rectangle, so the
/// hatch of two rectangles side by side runs through from one to the other.
fn hatch(r: (f64, f64, f64, f64), gap: f64, fall: bool) -> Vec<(Point, Point)> {
    // Rising, a line is x + y = c; falling, x - y = c. Either way it is walked by x.
    let (lo, hi) = if fall { (r.0 - r.3, r.2 - r.1) } else { (r.0 + r.1, r.2 + r.3) };
    let mut lines = Vec::new();
    let mut k = (lo / gap).floor() + 1.0;
    while k * gap < hi {
        let c = k * gap;
        let (xa, xb) = if fall { (r.0.max(c + r.1), r.2.min(c + r.3)) } else { (r.0.max(c - r.3), r.2.min(c - r.1)) };
        if xb - xa > 0.5 {
            lines.push(if fall { ((xa, xa - c), (xb, xb - c)) } else { ((xa, c - xa), (xb, c - xb)) });
        }
        k += 1.0;
    }
    lines
}

/// How wide a text is when set: measured in the lettering it will be drawn in, so that
/// centring is centring. Counting characters (the screen's way, where every glyph is a cell) puts a
/// proportional face left of centre, more the longer the name.
pub(crate) fn measure(text: &str, size: f64) -> f64 {
    crate::lettering::width(text, size, crate::lettering::Style::new(crate::lettering::Cut::Sans, crate::lettering::Weight::Regular))
}

/// The same for the picture's small type — a kind's tag, a line's caption, what a shape
/// refers to — which is set in the condensed cut.
fn measure_small(text: &str, size: f64) -> f64 {
    crate::lettering::width(text, size, crate::lettering::Style::new(crate::lettering::Cut::Condensed, crate::lettering::Weight::Regular))
}

/// The font the small type names: the lettering's condensed cut.
fn small() -> Option<String> {
    Some(crate::lettering::CONDENSED.to_string())
}

/// The `y` to give a text so that it sits centred on the cell row whose top is `top`: the
/// raster centres a text in a row scaled to its size, and this undoes the difference.
fn in_row(top: f64, size: f64, s: f64) -> f64 {
    top + CELL_H * s / 2.0 - CELL_H * (size / 16.0) / 2.0
}

fn paint_rgb(c: Colour, light: bool) -> [u8; 3] {
    c.on(light)
}

/// Build the clean picture.
pub fn picture(doc: &Document, o: &Options) -> Picture {
    let (ox, oy, wc, hc) = crate::export::frame_of(doc, o.border);
    let s = o.scale();
    let px = |x: f64| (x - ox) * CELL_W * s;
    let py = |y: f64| (y - oy) * CELL_H * s;
    let (width, height) = o.size_px(doc);
    let dark = o.appearance != Appearance::Light;
    let ink = if dark { [235, 219, 178] } else { INK };
    let paper = if dark { [29, 32, 33] } else { PAPER };
    let page = &doc.metadata.page;
    let ground = page.background.map(|c| c.on(!dark)).unwrap_or(paper);
    let mut items = Vec::new();

    // The groupings, before anything: each is ground — a place, not a thing — under the
    // grid and every shape and line, and what is inside it is drawn on it. Largest first, a
    // grouping on the page is a wash of its layer's colour and one inside a wash is the page
    // again, turn about: two grounds, and wherever one grouping holds another the two are
    // different, so how deep a thing is held is read off what it stands on without a border
    // being counted. `none` lays nothing; a colour is that colour, and counts as a wash.
    //
    // (A grouping was an outline and nothing else once, in the same ink and weight as the
    // things it held: three nested were three dashed boxes to count. A wash laid over the
    // wash beneath, deeper each level, was tried next: the third step was too slight to see
    // and the first too pale to matter.)
    let mut washes: Vec<Wash> = Vec::new();
    for (g, laid) in doc.grounds(|_| true) {
        let rect = (px(g.x), py(g.y), px(g.right()), py(g.bottom()));
        let below = ground_at(&washes, ((rect.0 + rect.2) / 2.0, (rect.1 + rect.3) / 2.0), ground);
        let (tint, much) = sheet(g, dark);
        let color = match laid {
            Ground::Page => ground,
            Ground::Tint => mix(ground, tint, much),
            Ground::Own(c) => c.on(!dark),
        };
        let color = mix(color, below, 1.0 - g.drawn_opacity() as f64 / 100.0);
        items.push(Item::Polygon { pts: vec![(rect.0, rect.1), (rect.2, rect.1), (rect.2, rect.3), (rect.0, rect.3)], fill: color, stroke: None });
        washes.push(Wash { rect, color });
    }

    // Where groupings cross, the ground is hatched: the two grounds say how deep a thing is
    // held, and they say nothing of an overlap — a grouping that straddles another's edge
    // is one colour on both sides of it, and two washes that cross are one wash. One set
    // of diagonals where two cross, the second set across them where a third crosses
    // either, and both at half the gap past that: the darker the ground, the more is
    // stacked there. Thin, and in the outline's colour held well back toward the ground,
    // so a name set over it still reads. (At a 10px gap and nearer the outline's colour it
    // was the heaviest mark in the picture.) Every grouping counts, an open one too — its
    // outline crosses the same.
    let all: Vec<&Element> = {
        let mut v: Vec<&Element> = doc.elements.iter().filter(|e| e.kind.is_composite()).collect();
        v.sort_by(|a, b| (b.w * b.h).partial_cmp(&(a.w * a.h)).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let rects: Vec<(f64, f64, f64, f64)> = all.iter().map(|g| (px(g.x), py(g.y), px(g.right()), py(g.bottom()))).collect();
    for (r, depth) in crossings(&rects) {
        let mid = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
        let Some(top) = rects.iter().rposition(|g| mid.0 > g.0 && mid.0 < g.2 && mid.1 > g.1 && mid.1 < g.3) else { continue };
        let (tint, _) = sheet(all[top], dark);
        let color = if dark { mix(tint, paper, 0.7) } else { mix(tint, ink, 0.2) };
        let gap = HATCH_GAP * s / if depth > 2 { 2.0 } else { 1.0 };
        for fall in [false, true].into_iter().take(if depth > 1 { 2 } else { 1 }) {
            for (a, b) in hatch(r, gap, fall) {
                items.push(Item::Polyline { pts: vec![a, b], color, width: s, dash: None });
            }
        }
    }

    // The grid, at the diagram's own density: ruled, a line every quarter of a grid step
    // and a heavier one at the step, the way graph paper is; or a dot at each step, the way
    // the screen marks it.
    if o.grid {
        let (gx, _) = page.grid_step();
        let step = CELL_W * s * gx as f64 / 4.0;
        let (gw, gh) = (wc * CELL_W * s, hc * CELL_H * s);
        // The grid in the diagram's own colour when it has one, the major line a shade
        // darker; otherwise a light grey on paper, and nearly nothing on a dark ground.
        let (major, minor) = match page.grid_color.map(|c| c.on(!dark)) {
            Some(c) => (c.map(|v| (v as f64 * 0.85) as u8), c),
            None if dark => (GRID_MAJOR.map(|v| v / 5), GRID_MINOR.map(|v| v / 5)),
            None => (GRID_MAJOR, GRID_MINOR),
        };
        if !page.grid_style.ruled_on_paper() {
            let big = step * 4.0;
            let mut y = 0.0;
            while y <= gh {
                let mut x = 0.0;
                while x <= gw {
                    items.push(Item::Dot { p: (x, y), color: major });
                    x += big;
                }
                y += big;
            }
        } else {
            let mut i = 0;
            let mut x = 0.0;
            while x <= gw {
                let color = if i % 4 == 0 { major } else { minor };
                items.push(Item::Polyline { pts: vec![(x, 0.0), (x, gh)], color, width: 1.0, dash: None });
                x += step;
                i += 1;
            }
            let mut i = 0;
            let mut y = 0.0;
            while y <= gh {
                let color = if i % 4 == 0 { major } else { minor };
                items.push(Item::Polyline { pts: vec![(0.0, y), (gw, y)], color, width: 1.0, dash: None });
                y += step;
                i += 1;
            }
        }
    }

    // Shapes: filled with the paper so the grid stops at their edge, outlined in ink.
    let mut titles: Vec<Item> = Vec::new();
    for e in &doc.elements {
        // Opacity: every colour of the shape moved toward the ground by how see-through it
        // is — on a flat ground, what a real alpha would show.
        let through = |c: [u8; 3]| mix(c, ground, 1.0 - e.drawn_opacity() as f64 / 100.0);
        let color = through(e.color.map(|c| paint_rgb(c, !dark)).unwrap_or(ink));
        let width = STROKE * s * e.stroke.max(1) as f64;
        let composite = e.kind.is_composite();
        // A grouping's outline is its wash's own colour, most of the way to ink: a boundary
        // is read after the things it bounds, and black is theirs. A colour it was given is
        // kept.
        let color = if composite && e.color.is_none() {
            let (tint, _) = sheet(e, dark);
            through(if dark { mix(tint, paper, 0.35) } else { mix(tint, ink, 0.55) })
        } else {
            color
        };
        // The fill: `auto` is the layer's pastel — what architects read — on paper, and the
        // The fill: `auto` is the layer's pastel — its colour domain, what says at a glance
        // which layer a shape is on — on paper, and the paper itself on a dark ground, where a
        // pastel would glare; a plain shape is paper.
        let fill = match (e.fill, dark) {
            (crate::model::Fill::Auto, true) => Some(paper),
            _ => e.fill_on(!dark).map(|c| if e.fill == crate::model::Fill::Auto && e.kind.is_sketch() { paper } else { c }),
        }
        .map(through);
        let prims = shapes::drawn(page, e, 0.3);
        let mut hull: Vec<Point> = Vec::new();
        let mut polylines: Vec<Vec<Point>> = Vec::new();
        for prim in &prims {
            match prim {
                CurvePrimitive::Lines(ls) => {
                    for (a, b) in ls {
                        polylines.push(vec![(px(a.0), py(a.1)), (px(b.0), py(b.1))]);
                        hull.push((px(a.0), py(a.1)));
                        hull.push((px(b.0), py(b.1)));
                    }
                }
                CurvePrimitive::Points(ps) => {
                    let pts: Vec<Point> = ps.iter().map(|p| (px(p.0), py(p.1))).collect();
                    hull.extend(pts.iter().copied());
                    polylines.push(pts);
                }
            }
        }
        // The fill: the outline's own outer boundary — or, where its pieces do not close up,
        // the convex hull of its points, which is the shape itself for everything convex. Not for a grouping — its wash is
        // already down, under everything — nor for a figure or bare text.
        let filled = !composite && !matches!(e.kind.shape(), Shape::Text | Shape::StickFigure | Shape::Dashed) && fill.is_some();
        let paper = fill.unwrap_or(paper);
        // The shadow: the shape's own fill again, in shade, a few pixels down and right,
        // under the shape — so it shows only past the edge, as a shadow does.
        let (sdx, sdy) = (3.0 * s, 3.0 * s);
        let shade = if dark { [0, 0, 0] } else { [170, 170, 170] };
        // A cloud is its bumps, and what a desktop tool draws is their OUTLINE: each bump
        // filled with paper, then only the arcs that lie outside every other bump stroked.
        let cloud = e.kind.shape() == Shape::Cloud;
        let bumps: Vec<Vec<Point>> = if cloud {
            prims
                .iter()
                .filter_map(|p| match p {
                    CurvePrimitive::Points(ps) => Some(ps.iter().map(|q| (px(q.0), py(q.1))).collect()),
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        };
        // The shape as one polygon: its outline's own outer boundary — or, where its pieces do
        // not close up, the convex hull of its points. What is filled, and what a corner text
        // is kept inside of.
        let outer: Vec<Point> = if cloud || hull.len() < 3 { Vec::new() } else { boundary(&polylines, 0.75 * s).unwrap_or_else(|| convex_hull(hull.clone())) };
        if filled && hull.len() >= 3 {
            // A cloud's fill is its bumps, below, and what they leave open in the middle: the
            // ground between their centres. Its hull would paint the dips between them.
            let hull = if cloud {
                bumps.iter().map(|b| { let n = b.len().max(1) as f64; b.iter().fold((0.0, 0.0), |(x, y), p| (x + p.0 / n, y + p.1 / n)) }).collect()
            } else {
                outer.clone()
            };
            // The shadow goes under every fill: a cloud's is its bumps', so it dips between
            // them as the cloud does; anything else's is its hull.
            if page.shadow {
                let shadows: Vec<&Vec<Point>> = if cloud { bumps.iter().collect() } else { vec![&hull] };
                for b in shadows {
                    items.push(Item::Polygon { pts: b.iter().map(|p| (p.0 + sdx, p.1 + sdy)).collect(), fill: shade, stroke: None });
                }
            }
            items.push(Item::Polygon { pts: hull, fill: paper, stroke: None });
        }
        if let Some(bitmap) = &e.image {
            items.push(Item::Image { at: (px(e.x), py(e.y)), size: (px(e.right()) - px(e.x), py(e.bottom()) - py(e.y)), bitmap: bitmap.clone(), opacity: e.drawn_opacity() });
        }
        if cloud {
            for b in &bumps {
                items.push(Item::Polygon { pts: b.clone(), fill: paper, stroke: None });
            }
            // What shows of a bump is what lies outside every other bump. Each is walked finely
            // — several steps to each of its sampled points — and tested against the others as
            // they are, so that an arc runs right up to where it dips under its neighbour and
            // the next one starts there. (They were tested enlarged, and only at the sampled
            // points, once: that was enough for five bumps that barely touched, and left this
            // cloud's outline in dashes, its shallow arcs dropped as slivers.)
            const FINE: usize = 6;
            for (i, b) in bumps.iter().enumerate() {
                let fine: Vec<Point> = (0..b.len())
                    .flat_map(|k| {
                        let (p, q) = (b[k], b[(k + 1) % b.len()]);
                        (0..FINE).map(move |j| { let t = j as f64 / FINE as f64; (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t) })
                    })
                    .collect();
                let hidden: Vec<bool> = fine.iter().map(|&q| bumps.iter().enumerate().any(|(j, o)| j != i && inside_polygon(q, o))).collect();
                // Start the walk where the bump is hidden, so that no visible arc is cut in two
                // by where its points happen to begin; a bump nothing covers is one closed run.
                let n = fine.len();
                let from = hidden.iter().position(|h| *h).unwrap_or(0);
                let mut run: Vec<Point> = Vec::new();
                for k in 0..=n {
                    let at = (from + k) % n;
                    if hidden[at] && k < n {
                        if run.len() >= 2 && e.outline {
                            items.push(Item::Polyline { pts: std::mem::take(&mut run), color, width, dash: dash_of(e.drawn_line(), width) });
                        }
                        run.clear();
                    } else if !hidden[at] {
                        run.push(fine[at]);
                    }
                }
                if run.len() >= 2 && e.outline {
                    items.push(Item::Polyline { pts: run, color, width, dash: dash_of(e.drawn_line(), width) });
                }
            }
            for (x, y, line) in canvas::label_lines(e, &e.label) {
                let size = e.text.size.map(|n| n as f64 * s * 0.8).unwrap_or(NAME * s);
                let t = &e.text;
                // Each line about the middle of where the screen put it, by its measured width.
                let x = px(x + line.chars().count() as f64 / 2.0) - measure(&line, size) / 2.0;
                items.push(Item::Text { x, y: in_row(py(y), size, s), text: line, color: t.color.map(|c| c.on(!dark)).unwrap_or(ink), font: t.font.clone(), size, bold: t.bold, italic: t.italic, underline: t.underline, band: t.band.then_some(paper) });
            }
            continue;
        }
        let dashed = e.kind.shape() == Shape::Dashed;
        if dashed {
            // A grouping is a dashed rectangle, not the braille dashes' dots.
            let (x0, y0, x1, y1) = (px(e.x), py(e.y), px(e.right()), py(e.bottom()));
            items.push(Item::Polyline { pts: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)], color, width, dash: dash_of(LineStyle::Dashed, width) });
        } else if e.outline {
            for pts in polylines {
                items.push(Item::Polyline { pts, color, width, dash: dash_of(e.drawn_line(), width) });
            }
        }
        // Labels: sans-serif, centred as on screen, the kind's tag small in the corner.
        let size = e.text.size.map(|n| n as f64 * s * 0.8).unwrap_or(NAME * s);
        if composite {
            items.push(Item::Text { x: px(e.x + 2.0), y: py(e.y) + 2.0 * s, text: doc.kind_tag(e), color: ink, font: small(), size: CORNER * s, bold: false, italic: false, underline: false, band: None });
            // The name is set last, over the lines, on a band of the grouping's own ground:
            // a line led across a grouping's corner passes behind its name, not through it.
            if !e.label.is_empty() {
                let (x, y) = (px(e.x + 2.0), py(e.y + 1.0) + 2.0 * s);
                // Its own wash; one left open has none, and its name is on whatever is there.
                let own = (px(e.x), py(e.y), px(e.right()), py(e.bottom()));
                let band = washes.iter().find(|w| w.rect == own).map_or_else(|| ground_at(&washes, (x, y), ground), |w| w.color);
                titles.push(Item::Text { x, y, text: e.label.clone(), color: ink, font: e.text.font.clone(), size, bold: true, italic: false, underline: false, band: Some(band) });
            }
            // What the box says under its name (`Element::under_name`): small, on the row
            // below it, cut to the box's width — it is inside the box, and a rule run out
            // over the next shape would read as that shape's. Only where the box has a
            // row for it clear of its foot.
            if let Some(said) = e.under_name().filter(|_| e.h >= 5.0) {
                let (x, y) = (px(e.x + 2.0), py(e.y + 2.0) + 3.0 * s);
                let own = (px(e.x), py(e.y), px(e.right()), py(e.bottom()));
                let band = washes.iter().find(|w| w.rect == own).map_or_else(|| ground_at(&washes, (x, y), ground), |w| w.color);
                let room = px(e.right() - 2.0) - x;
                let mut text = said;
                if measure_small(&text, CORNER * s) > room {
                    while !text.is_empty() && measure_small(&format!("{text}…"), CORNER * s) > room {
                        text.pop();
                    }
                    text.push('…');
                }
                titles.push(Item::Text { x, y, text, color: ink, font: small(), size: CORNER * s, bold: false, italic: false, underline: false, band: Some(band) });
            }
            // A box that is a thing as well — an ontology application — says what it refers
            // to as a whole: along its foot, where what is drawn inside it is not, each name
            // in the ink of the layer it points at. On one line: a box is wide, and a second
            // would come up into what it holds. Set with the titles, over the lines, on the
            // box's own ground.
            let (mut x, y) = (px(e.x + 2.0), py(e.bottom() - 1.0) + 2.0 * s);
            let own = (px(e.x), py(e.y), px(e.right()), py(e.bottom()));
            let band = washes.iter().find(|w| w.rect == own).map_or_else(|| ground_at(&washes, (x, y), ground), |w| w.color);
            for (i, r) in o.referred.iter().filter(|r| r.from == e.id).enumerate() {
                let color = if r.says.is_err() { paint_rgb(Paint::Red.into(), !dark) } else { crate::ui::theme::layer_rgb(r.to.layer, !dark) };
                let name = r.name.clone().unwrap_or_else(|| "?".into());
                let text = if i == 0 { name } else { format!(", {name}") };
                let w = measure_small(&text, CORNER * s);
                titles.push(Item::Text { x, y, text, color, font: small(), size: CORNER * s, bold: false, italic: false, underline: false, band: Some(band) });
                x += w;
            }
            continue;
        }
        // A figure has no inside to set words in: what is inside its box is the figure. Its
        // type over its head and its name under its feet, each about its middle, as draw.io
        // sets an actor's; what it refers to under the name. In its box, the tag sat across
        // the head and the name across the arms.
        if e.kind.shape() == Shape::StickFigure {
            let middle = px(e.x + e.w / 2.0);
            let small_size = CORNER * s;
            if !e.kind.is_sketch() {
                let tag = doc.kind_tag(e);
                let mark = e.status.mark(true);
                let tag_w = measure_small(&tag, small_size) + mark.map_or(0.0, |m| small_size * 0.4 + measure(m, small_size));
                let (x, y) = (middle - tag_w / 2.0, py(e.y) - small_size * 1.3);
                items.push(Item::Text { x, y, text: tag.clone(), color: ink, font: small(), size: small_size, bold: false, italic: false, underline: false, band: None });
                if let Some(m) = mark {
                    let x = x + measure_small(&tag, small_size) + small_size * 0.4;
                    items.push(Item::Text { x, y, text: m.into(), color: paint_rgb(Paint::Red.into(), !dark), font: None, size: small_size, bold: true, italic: false, underline: false, band: None });
                }
            }
            let t = &e.text;
            let mut y = py(e.bottom()) + 2.0 * s;
            for line in canvas::label_lines(e, &e.label).into_iter().map(|(_, _, line)| line) {
                let x = middle - measure(&line, size) / 2.0;
                items.push(Item::Text { x, y, text: line, color: t.color.map(|c| c.on(!dark)).unwrap_or(ink), font: t.font.clone(), size, bold: t.bold, italic: t.italic, underline: t.underline, band: t.band.then_some(paper) });
                y += CELL_H * s;
            }
            for r in o.referred.iter().filter(|r| r.from == e.id) {
                let color = if r.says.is_err() { paint_rgb(Paint::Red.into(), !dark) } else { crate::ui::theme::layer_rgb(r.to.layer, !dark) };
                let text = r.name.clone().unwrap_or_else(|| "?".into());
                let x = middle - measure_small(&text, small_size) / 2.0;
                items.push(Item::Text { x, y, text, color, font: small(), size: small_size, bold: false, italic: false, underline: false, band: None });
                y += small_size * 1.15;
            }
            continue;
        }
        // The kind's tag in the top-left corner, over the name, the way draw.io sets a shape's
        // type; what the shape refers to in the bottom-left. Both start *inside the shape*:
        // where its outline actually is at the height of the text, and a pad in from that. A
        // box's corner is its corner; a hexagon's, a chevron's, a leaned shape's or a rounded
        // one's is further in, and an ellipse or a diamond has none — there the text is moved
        // toward the middle until the shape is wide enough to hold it.
        //
        // (The inset was a number per shape once, guessed, and a guess for every new shape:
        // a micro UI's type sat across its slanted corner and its reference across its edge.)
        let lines = canvas::label_lines(e, &e.label);
        let count = lines.len() as f64;
        // How far the name is moved up from the middle to leave the references their lines.
        let mut lift = 0.0;
        // Where text may be set: inside the outline — and, in a box with a bar down each side
        // (a transform's), between the bars, which the outline knows nothing of.
        let within: Vec<Point> = match e.kind.shape() {
            Shape::PredefinedProcess => {
                let (l, r) = (px(e.x + 2.0), px(e.right() - 2.0));
                outer.iter().map(|q| (q.0.clamp(l.min(r), l.max(r)), q.1)).collect()
            }
            _ => outer.clone(),
        };
        if !e.kind.is_sketch() && e.h >= 4.0 {
            let size = CORNER * s;
            let pad = CORNER_PAD * s;
            let tag = doc.kind_tag(e);
            let tag = tag.as_str();
            let mark = e.status.mark(true);
            let tag_w = measure_small(tag, size) + mark.map_or(0.0, |m| size * 0.4 + measure(m, size));
            // A text set at `y` has its ink from a little under `y` to a little over a size below.
            let fit = |y: f64, w: f64| inside_span(&within, y + size * 0.1, y + size * 1.15).filter(|(l, r)| r - l >= w + 2.0 * pad);
            // From its corner, a step at a time toward the middle, to the first height the
            // shape is wide enough at — no further than a third of the way down (or up), which
            // is the name's. Where it never fits, it stays in its corner, as far in as it can be.
            let seat = |from: f64, toward: f64, w: f64| -> (f64, f64) {
                let reach = (py(e.y + e.h) - py(e.y)) / 3.0;
                let mut y = from;
                while (y - from).abs() <= reach {
                    if let Some((l, _)) = fit(y, w) {
                        return (l + pad, y);
                    }
                    y += toward * 2.0 * s;
                }
                match inside_span(&within, from + size * 0.1, from + size * 1.15) {
                    // Narrower than the text: about the middle of what there is.
                    Some((l, r)) if r - l < w + 2.0 * pad => (((l + r) / 2.0 - w / 2.0).max(l + pad.min((r - l) / 2.0)), from),
                    Some((l, _)) => (l + pad, from),
                    None => (px(e.x) + pad, from),
                }
            };
            let (x, y) = seat(py(e.y) + (CORNER_PAD - 2.0) * s, 1.0, tag_w);
            items.push(Item::Text { x, y, text: tag.into(), color: ink, font: small(), size, bold: false, italic: false, underline: false, band: None });
            // Paper's mark is a letter, since a sans face may have no ✗ — red all the same.
            if let Some(m) = mark {
                let x = x + measure_small(tag, size) + size * 0.4;
                items.push(Item::Text { x, y, text: m.into(), color: paint_rgb(Paint::Red.into(), !dark), font: None, size, bold: true, italic: false, underline: false, band: None });
            }
            // The references, each in the ink of the layer it points at: what this is stored
            // in, runs on, embodies. Red when the rules refuse it or it is gone.
            //
            // They are set in lines, from the foot of the shape up, wrapped to what the shape
            // is wide enough for at each line's height — as many lines as there is room for
            // under the type, the name moving up out of their way. A thing that rests on four
            // others says all four, inside itself. (On one line they ran out through the
            // shape's side; cut to fit, the shape said "+2" of the very thing it is drawn to
            // say.) Only when the shape is too small for all of them at any number of lines is
            // the last line ended with how many more there are — `gs` and `R` have the list.
            let refs: Vec<(String, [u8; 3])> = o
                .referred
                .iter()
                .filter(|r| r.from == e.id)
                .map(|r| {
                    let color = if r.says.is_err() { paint_rgb(Paint::Red.into(), !dark) } else { crate::ui::theme::layer_rgb(r.to.layer, !dark) };
                    (r.name.clone().unwrap_or_else(|| "?".into()), color)
                })
                .collect();
            if !refs.is_empty() {
                // Set a little closer than a line of prose: they are a list, and a short shape
                // with a two-line name has the room for a second line of them only so.
                let pitch = size * 1.15;
                let foot = py(e.y + e.h) - pitch - (CORNER_PAD - 2.0) * s;
                // The lowest line sits where the shape is wide enough for the longest name —
                // its foot, unless it comes to a point there.
                let widest = refs.iter().map(|(t, _)| measure_small(t, size)).fold(0.0, f64::max);
                let (_, base) = seat(foot, -1.0, widest);
                // The room at a line's height: from where the text may start, and how wide.
                let room = |y: f64| inside_span(&within, y + size * 0.1, y + size * 1.15).map_or((px(e.x) + pad, 0.0), |(l, r)| (l + pad, (r - l - 2.0 * pad).max(0.0)));
                // Lines there is room for: down to the lowest, up to under the type and the
                // name's own lines.
                let name_h = count * CELL_H * s;
                let under_type = y + pitch;
                let most = (((base - under_type - name_h) / pitch).floor() as usize + 1).max(1);
                // `n` lines filled in order, each as full as its width allows; what is left over.
                let fill = |n: usize| -> (Vec<Vec<usize>>, usize) {
                    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); n];
                    let (mut row, mut used) = (0, 0.0);
                    let mut at = 0;
                    while at < refs.len() && row < n {
                        let (_, w) = room(base - (n - 1 - row) as f64 * pitch);
                        let piece = measure_small(&refs[at].0, size) + if rows[row].is_empty() { 0.0 } else { measure_small(", ", size) };
                        // A name wider than a whole line still goes on one, alone: better
                        // out of the side once than never said.
                        if used + piece <= w || rows[row].is_empty() {
                            rows[row].push(at);
                            used += piece;
                            at += 1;
                        } else {
                            row += 1;
                            used = 0.0;
                        }
                    }
                    (rows, refs.len() - at)
                };
                let (mut rows, mut left) = (1..=most).map(fill).find(|(_, left)| *left == 0).unwrap_or_else(|| fill(most));
                // Too many for the shape: the last line gives up names until the count fits.
                let more = |left: usize| format!(" +{left}");
                if left > 0 {
                    let (_, w) = room(base);
                    let width = |row: &[usize]| row.iter().enumerate().map(|(i, r)| measure_small(&refs[*r].0, size) + if i == 0 { 0.0 } else { measure_small(", ", size) }).sum::<f64>();
                    while let Some(last) = rows.last_mut() {
                        if last.len() <= 1 || width(last) + measure_small(&more(left), size) <= w {
                            break;
                        }
                        last.pop();
                        left += 1;
                    }
                }
                let n = rows.len();
                for (i, row) in rows.iter().enumerate() {
                    let line_y = base - (n - 1 - i) as f64 * pitch;
                    let (mut x, _) = room(line_y);
                    for (k, r) in row.iter().enumerate() {
                        let (name, color) = &refs[*r];
                        let text = if k == 0 { name.clone() } else { format!(", {name}") };
                        let w = measure_small(&text, size);
                        items.push(Item::Text { x, y: line_y, text, color: *color, font: small(), size, bold: false, italic: false, underline: false, band: None });
                        x += w;
                    }
                    if left > 0 && i + 1 == n {
                        items.push(Item::Text { x, y: line_y, text: more(left), color: mix(ink, paper, 0.45), font: small(), size, bold: false, italic: false, underline: false, band: None });
                    }
                }
                // The name, if the references' lines have come up into it: to the middle of
                // what is left between the type and them.
                let block_top = base - (n - 1) as f64 * pitch;
                let centre = (py(e.y) + py(e.y + e.h)) / 2.0;
                // Into it, or as good as: a name sitting on the first of them reads as one more.
                if block_top < centre + name_h / 2.0 + size * 0.5 {
                    lift = (centre - (under_type + block_top) / 2.0).max(0.0);
                }
            }
        }
        let t = &e.text;
        let text_ink = t.color.map(|c| c.on(!dark)).unwrap_or(ink);
        for (i, (x, y, line)) in lines.into_iter().enumerate() {
            // Down: a name set in the middle is in the middle of the shape, as draw.io sets
            // it. The screen puts it half a row lower, to clear the type's row — which on
            // paper is a small text in the corner and takes no row.
            let middle = t.valign == crate::model::VAlign::Middle;
            let y = if middle { e.y + e.h / 2.0 - count / 2.0 + i as f64 } else { y };
            // Across: where the screen put it, taken as an anchor — its left edge, its middle
            // or its right — and the line set against that by its measured width.
            let cells = line.chars().count() as f64;
            let wide = measure(&line, size);
            let top = in_row(py(y), size, s) - if middle { lift } else { 0.0 };
            // The screen's anchor is the box's; the shape inside the box may not be about its
            // middle. A storage is hollow on its left and bulges on its right, so what is
            // inside it at the name's height sits right of the box's centre — and a name
            // centred on the box ran out over the hollow side. So the anchor is moved by as
            // much as the middle of the inside is off the middle of the box (nothing, for
            // anything symmetric), and a name set to a side is kept off that side's edge.
            let span = inside_span(&within, top + size * 0.1, top + size * 1.15);
            let x = match (t.align, span) {
                (crate::model::Align::Left, Some((l, _))) => px(x).max(l),
                (crate::model::Align::Left, None) => px(x),
                (crate::model::Align::Centre, span) => px(x + cells / 2.0) - wide / 2.0 + span.map_or(0.0, |(l, r)| (l + r) / 2.0 - px(e.x + e.w / 2.0)),
                (crate::model::Align::Right, Some((_, r))) => (px(x + cells) - wide).min(r - wide),
                (crate::model::Align::Right, None) => px(x + cells) - wide,
            };
            items.push(Item::Text { x, y: top, text: line, color: text_ink, font: t.font.clone(), size, bold: t.bold, italic: t.italic, underline: t.underline, band: t.band.then_some(paper) });
        }
    }

    // Relations: a line, dashed by its style, and the ends as real arrowheads.
    let refused: Vec<_> = doc.lint().into_iter().map(|p| p.relation).collect();
    let spots = doc.label_spots();
    // Every line's words, kept back until every line is drawn. Written as each line was,
    // a label was struck through by whichever lines came after it in the file — and where
    // five lines share a run, that is every label on the run but the last.
    let mut captions: Vec<Item> = Vec::new();
    for r in &doc.relations {
        let Some(route) = doc.route(r) else { continue };
        let n = r.notation();
        let color = if refused.contains(&r.id) { paint_rgb(Paint::Red.into(), !dark) } else { n.color.map(|c| paint_rgb(c, !dark)).unwrap_or(ink) };
        let color = mix(color, ground, 1.0 - n.opacity as f64 / 100.0);
        let width = STROKE * s * n.width.max(1) as f64;
        // The ends are sized by the notation; so is what the line leaves clear for them.
        let es = s * n.end_size.scale();
        let mut pts: Vec<Point> = route.iter().map(|p| (px(p.0), py(p.1))).collect();
        // Shorten to the base of a hollow head or a diamond, so the line does not cross it.
        let trim = |e: End| -> f64 {
            match e {
                End::Triangle | End::Diamond | End::HollowDiamond | End::Arrow => 16.0 * es,
                End::Dot | End::Circle => 6.0 * es,
                _ => 0.0,
            }
        };
        let dir = |a: Point, b: Point| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt().max(f64::EPSILON);
            (dx / len, dy / len)
        };
        let last = pts.len() - 1;
        let (a, b) = (pts[0], pts[last]);
        let (ua, ub) = (dir(pts[0], pts[1]), dir(pts[last - 1], pts[last]));
        pts[0] = (a.0 + ua.0 * trim(n.tail), a.1 + ua.1 * trim(n.tail));
        pts[last] = (b.0 - ub.0 * trim(n.head), b.1 - ub.1 * trim(n.head));
        // A crow's-foot end meets its shape square on, whatever angle the line comes at: the
        // last of the line is a short stub straight out of the side it attaches to, the bar
        // and the foot are set on that, and the line itself joins the stub's far end. Set
        // along a slanted line they leaned with it — the bar across the shape's edge, one
        // toe of the foot inside the shape, over its type. An arrowhead points the way its
        // line goes, and is left to.
        let square = |e: End| matches!(e, End::Crow | End::Bar | End::ExactlyOne | End::ZeroOrOne | End::OneOrMany | End::ZeroOrMany);
        // Straight into the shape from where the line touches it: across the nearest side.
        let into = |p: Point, id: crate::model::ElementId| -> Option<(f64, f64)> {
            let e = doc.element(id)?;
            let sides = [((p.0 - px(e.x)).abs(), (1.0, 0.0)), ((px(e.right()) - p.0).abs(), (-1.0, 0.0)), ((p.1 - py(e.y)).abs(), (0.0, 1.0)), ((py(e.bottom()) - p.1).abs(), (0.0, -1.0))];
            sides.into_iter().min_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal)).map(|(_, n)| n)
        };
        // Room for the marks: a foot and what stands behind it, or one mark alone.
        let stub = |e: End| if e.compound().is_some() { 30.0 * es } else { 20.0 * es };
        let apart = |p: Point, q: Point| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
        let (mut head_way, mut tail_way) = (ub, (-ua.0, -ua.1));
        // Only where there is line enough to turn, and a turn to make: an end already square
        // — an orthogonal route's — is left as it is.
        if square(n.head) && let Some(nrm) = into(b, r.to) {
            let last = pts.len() - 1;
            if apart(pts[last - 1], b) > stub(n.head) * 2.0 && nrm.0 * ub.0 + nrm.1 * ub.1 < 0.999 {
                pts[last] = (b.0 - nrm.0 * stub(n.head), b.1 - nrm.1 * stub(n.head));
                pts.push(b);
                head_way = nrm;
            }
        }
        if square(n.tail)
            && let Some(nrm) = into(a, r.from)
            && apart(pts[1], a) > stub(n.tail) * 2.0
            && nrm.0 * -ua.0 + nrm.1 * -ua.1 < 0.999
        {
            pts[0] = (a.0 - nrm.0 * stub(n.tail), a.1 - nrm.1 * stub(n.tail));
            pts.insert(0, a);
            tail_way = nrm;
        }
        items.push(Item::Polyline { pts, color, width, dash: dash_of(n.line, width) });
        // A hollow end is filled with what it lies on, a little back from its tip.
        let behind = |tip: Point, u: (f64, f64)| ground_at(&washes, (tip.0 - u.0 * 8.0 * es, tip.1 - u.1 * 8.0 * es), ground);
        end(&mut items, b, head_way, n.head, color, width, behind(b, head_way), es);
        end(&mut items, a, tail_way, n.tail, color, width, behind(a, tail_way), es);
        for node in Node::ALL {
            if let (Some(text), Some((cx, cy))) = (doc.caption(r, node), doc.label_point_in(&spots, r, node)) {
                // As many rows from its line as the screen writes it (`canvas::line_label_rows`),
                // counted from where the line is here: on the line where it is on it there.
                let on = cy - r.offset_at(node).1;
                let (cx, cy) = (px(cx), py(on + crate::ui::canvas::line_label_rows(on, r.offset_at(node).1)));
                let t = &r.text;
                let size = t.size.map_or(CAPTION * s, |n| n as f64 * s * 0.8);
                // A caption is the small type, unless the line was given a font of its own.
                let w = if t.font.is_none() { measure_small(&text, size) } else { measure(&text, size) };
                captions.push(Item::Text { x: cx - w / 2.0, y: in_row(cy - CELL_H * s / 2.0, size, s), text: text.to_string(), color: t.color.map(|c| c.on(!dark)).unwrap_or(color), font: t.font.clone().or_else(small), size, bold: t.bold, italic: t.italic, underline: false, band: Some(ground_at(&washes, (cx, cy), ground)) });
            }
        }
    }

    // Where lines join: a filled dot, over the lines and under no label.
    for (x, y) in doc.junctions() {
        let (cx, cy, rad) = (px(x), py(y), STROKE * s * 2.5);
        let pts = (0..16).map(|k| k as f64 * std::f64::consts::TAU / 16.0).map(|a| (cx + rad * a.cos(), cy + rad * a.sin())).collect();
        items.push(Item::Polygon { pts, fill: ink, stroke: None });
    }
    items.extend(captions);

    items.extend(titles);
    Picture { width, height, ground: if o.transparent { None } else { Some(ground) }, items, mono: false }
}

/// An arrowhead at `tip`, pointing along `u`, drawn the way a diagram tool draws it: filled
/// or paper-filled polygons, real strokes, real circles.
#[allow(clippy::too_many_arguments)]
pub(crate) fn end(items: &mut Vec<Item>, tip: Point, u: (f64, f64), e: End, color: [u8; 3], width: f64, paper: [u8; 3], s: f64) {
    if e == End::None {
        return;
    }
    let (ux, uy) = u;
    let (nx, ny) = (-uy, ux);
    let along = |d: f64, side: f64| (tip.0 - ux * d + nx * side, tip.1 - uy * d + ny * side);
    let (l, hw) = (16.0 * s, 7.0 * s);
    // A crow's-foot end is two marks: the one at the tip, then the other behind it — clear
    // of the foot's length, or of the first bar.
    if let Some((at_tip, behind)) = e.compound() {
        end(items, tip, u, at_tip, color, width, paper, s);
        let clear = if at_tip == End::Crow { l + 2.0 * s } else { 7.0 * s };
        end(items, along(clear, 0.0), u, behind, color, width, paper, s);
        return;
    }
    match e {
        End::None => {}
        // draw.io's classic head: a barb with a notch in its base, not a bare triangle.
        End::Arrow => items.push(Item::Polygon { pts: vec![tip, along(l * 1.15, hw * 1.1), along(l * 0.8, 0.0), along(l * 1.15, -hw * 1.1)], fill: color, stroke: None }),
        End::Triangle => items.push(Item::Polygon { pts: vec![tip, along(l, hw), along(l, -hw)], fill: paper, stroke: Some((color, width)) }),
        End::Open => {
            items.push(Item::Polyline { pts: vec![along(l, hw), tip, along(l, -hw)], color, width, dash: None });
        }
        End::Diamond => items.push(Item::Polygon { pts: vec![tip, along(l / 2.0, hw), along(l, 0.0), along(l / 2.0, -hw)], fill: color, stroke: None }),
        End::HollowDiamond => items.push(Item::Polygon { pts: vec![tip, along(l / 2.0, hw), along(l, 0.0), along(l / 2.0, -hw)], fill: paper, stroke: Some((color, width)) }),
        End::Dot | End::Circle => {
            let c = along(6.0 * s, 0.0);
            let r = 5.0 * s;
            let pts: Vec<Point> = (0..24).map(|i| { let t = i as f64 / 24.0 * std::f64::consts::TAU; (c.0 + r * t.cos(), c.1 + r * t.sin()) }).collect();
            let fill = if e == End::Dot { color } else { paper };
            items.push(Item::Polygon { pts, fill, stroke: Some((color, width)) });
        }
        End::Crow => {
            let back = along(l, 0.0);
            for side in [hw, 0.0, -hw] {
                items.push(Item::Polyline { pts: vec![back, along(0.0, side * 1.2)], color, width, dash: None });
            }
        }
        End::Bar => items.push(Item::Polyline { pts: vec![along(6.0 * s, hw), along(6.0 * s, -hw)], color, width, dash: None }),
        End::ExactlyOne | End::ZeroOrOne | End::OneOrMany | End::ZeroOrMany => unreachable!("a compound end was taken apart above"),
    }
}

/// The outline's pieces as plain segments: a run of sampled points is the segments between
/// each point and the next.
fn segments(pieces: &[Vec<Point>]) -> Vec<(Point, Point)> {
    pieces.iter().flat_map(|p| p.windows(2).map(|w| (w[0], w[1]))).collect()
}

/// The outline's outer boundary, as one polygon to fill: the shape itself, notches and
/// hollows and all. The outline arrives as loose pieces, so they are joined where their ends
/// meet and walked round the outside — from the leftmost point, at each corner taking the
/// first piece round from the way just come, which is how the outside of any drawing is
/// followed. A line inside the shape (a note's fold, a cube's edges) is passed by or walked
/// out and back, and adds nothing. `None` if the pieces do not close up — drawn by a
/// sketching hand, say — and then the hull is the fill, as it always was.
///
/// The hull alone was the fill once, and is the shape only for what is convex: a storage's
/// hollow side and a chevron's notch were painted over, out past the line.
fn boundary(pieces: &[Vec<Point>], eps: f64) -> Option<Vec<Point>> {
    let mut nodes: Vec<Point> = Vec::new();
    let mut node = |q: Point| match nodes.iter().position(|n| (n.0 - q.0).abs() <= eps && (n.1 - q.1).abs() <= eps) {
        Some(i) => i,
        None => {
            nodes.push(q);
            nodes.len() - 1
        }
    };
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (a, b) in segments(pieces) {
        let (a, b) = (node(a), node(b));
        if a != b && !edges.contains(&(a, b)) && !edges.contains(&(b, a)) {
            edges.push((a, b));
        }
    }
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for &(a, b) in &edges {
        next[a].push(b);
        next[b].push(a);
    }
    let start = (0..nodes.len()).min_by(|&a, &b| nodes[a].partial_cmp(&nodes[b]).unwrap_or(std::cmp::Ordering::Equal))?;
    // Round from `back`, the way to where we came from, to the way to `to`: a full turn for
    // going straight back, so that is taken only at a dead end.
    let turn = |back: f64, at: usize, to: usize| {
        let a = (nodes[to].1 - nodes[at].1).atan2(nodes[to].0 - nodes[at].0);
        let d = (a - back).rem_euclid(std::f64::consts::TAU);
        if d < 1e-9 { std::f64::consts::TAU } else { d }
    };
    let pick = |back: f64, at: usize| next[at].iter().copied().min_by(|&a, &b| turn(back, at, a).partial_cmp(&turn(back, at, b)).unwrap_or(std::cmp::Ordering::Equal));
    // Nothing is left of the leftmost point, so the first step is taken as if come from there.
    let first = pick(std::f64::consts::PI, start)?;
    let (mut prev, mut at) = (start, first);
    let mut walk = vec![nodes[start]];
    for _ in 0..edges.len() * 2 + 2 {
        if at == start {
            return (walk.len() >= 3).then_some(walk);
        }
        walk.push(nodes[at]);
        let back = (nodes[prev].1 - nodes[at].1).atan2(nodes[prev].0 - nodes[at].0);
        let to = pick(back, at)?;
        (prev, at) = (at, to);
    }
    None
}

/// The part of a shape that is inside it all the way from `y0` down to `y1`: from the
/// furthest right its left edge comes in that band to the furthest left its right edge does.
/// What a line of text set in the band can use — narrower than the shape wherever an edge
/// slants or curves through it. `None` where the band is not on the shape at all.
fn inside_span(poly: &[Point], y0: f64, y1: f64) -> Option<(f64, f64)> {
    if poly.len() < 3 {
        return None;
    }
    let mut span: Option<(f64, f64)> = None;
    for i in 0..=6 {
        let y = y0 + (y1 - y0) * i as f64 / 6.0;
        // Where this height crosses the outline: its leftmost and rightmost crossings.
        let mut ends: Option<(f64, f64)> = None;
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            if (a.1 <= y) != (b.1 <= y) {
                let x = a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1);
                ends = Some(ends.map_or((x, x), |(l, r)| (l.min(x), r.max(x))));
            }
        }
        let (l, r) = ends?;
        span = Some(span.map_or((l, r), |(sl, sr)| (sl.max(l), sr.min(r))));
    }
    span.filter(|(l, r)| r > l)
}

/// How far `q` is from the nearest of the outline's segments.
#[cfg(test)]
fn off_outline(q: Point, segs: &[(Point, Point)]) -> f64 {
    segs.iter()
        .map(|&(a, b)| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 <= f64::EPSILON { 0.0 } else { (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
            ((q.0 - a.0 - t * dx).powi(2) + (q.1 - a.1 - t * dy).powi(2)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// How far a fill strays from the outline it is meant to fill: the furthest any of its edges'
/// middles lies from the outline. A fill that follows its outline is on it all the way round
/// and strays nothing; one that cuts across a notch or a hollow has an edge out in the open.
#[cfg(test)]
fn strays(fill: &[Point], segs: &[(Point, Point)]) -> f64 {
    (0..fill.len())
        .map(|i| {
            let (a, b) = (fill[i], fill[(i + 1) % fill.len()]);
            off_outline(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), segs)
        })
        .fold(0.0, f64::max)
}

/// The convex hull of a point set — Andrew's monotone chain.
fn convex_hull(mut pts: Vec<Point>) -> Vec<Point> {
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.partial_cmp(&b.1).unwrap()));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: Point, a: Point, b: Point| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<Point> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Point> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}


// ─── a small vector rasteriser ───────────────────────────────────────────

fn blend(img: &mut RgbaImage, x: i32, y: i32, color: [u8; 3], a: f64) {
    if x < 0 || y < 0 || x as u32 >= img.width() || y as u32 >= img.height() || a <= 0.0 {
        return;
    }
    let a = a.min(1.0);
    let p = img.get_pixel(x as u32, y as u32).0;
    let ba = p[3] as f64 / 255.0;
    let mut v = [0u8; 4];
    for k in 0..3 {
        v[k] = if ba > 0.0 { (p[k] as f64 + (color[k] as f64 - p[k] as f64) * a).round() as u8 } else { color[k] };
    }
    v[3] = ((ba + a * (1.0 - ba)) * 255.0).round() as u8;
    img.put_pixel(x as u32, y as u32, Rgba(v));
}

/// A stroke from `a` to `b`, `w` wide, antialiased by distance from the segment.
fn stroke(img: &mut RgbaImage, a: Point, b: Point, w: f64, color: [u8; 3]) {
    let r = (w / 2.0).max(0.5);
    let (x0, y0) = ((a.0.min(b.0) - r - 1.0).floor() as i32, (a.1.min(b.1) - r - 1.0).floor() as i32);
    let (x1, y1) = ((a.0.max(b.0) + r + 1.0).ceil() as i32, (a.1.max(b.1) + r + 1.0).ceil() as i32);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    for y in y0..=y1 {
        // Only the pixels of this row the line can reach: the stretch of it that passes
        // within the stroke of the row, and the stroke either side. The whole bounding box
        // was walked once, which for a long diagonal is its square — and a hatch lays
        // hundreds of diagonals over one grouping.
        let (xa, xb) = if dy.abs() > 1e-9 {
            let at = |py: f64| a.0 + dx * ((py - a.1) / dy).clamp(0.0, 1.0);
            let (p, q) = (at(y as f64 - r - 1.0), at(y as f64 + r + 2.0));
            (((p.min(q) - r - 1.0).floor() as i32).max(x0), ((p.max(q) + r + 1.0).ceil() as i32).min(x1))
        } else {
            (x0, x1)
        };
        for x in xa..=xb {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let t = if len2 > 0.0 { ((px - a.0) * dx + (py - a.1) * dy) / len2 } else { 0.0 }.clamp(0.0, 1.0);
            let (cx, cy) = (a.0 + dx * t, a.1 + dy * t);
            let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            blend(img, x, y, color, cov);
        }
    }
}

/// The dash a line style strokes with, at a stroke width: `None` for solid.
pub fn dash_of(line: LineStyle, width: f64) -> Option<(f64, f64)> {
    let w = width.max(1.0);
    match line {
        LineStyle::Solid => None,
        LineStyle::Dashed => Some((8.0 * w / 1.5, 6.0 * w / 1.5)),
        // A dot is a dash as long as the line is wide, drawn with round ends.
        LineStyle::Dotted => Some((w * 0.6, w * 2.4)),
    }
}

fn polyline(img: &mut RgbaImage, pts: &[Point], w: f64, color: [u8; 3], dash: Option<(f64, f64)>) {
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let Some((on, off)) = dash else {
            stroke(img, a, b, w, color);
            continue;
        };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len < f64::EPSILON {
            continue;
        }
        let mut t = 0.0;
        while t < len {
            let e = (t + on).min(len);
            stroke(img, (a.0 + dx * t / len, a.1 + dy * t / len), (a.0 + dx * e / len, a.1 + dy * e / len), w, color);
            t += on + off;
        }
    }
}

/// A filled polygon by scanline, with the edge antialiased by sub-sampling each row.
///
/// Filled by winding — inside is wherever the outline goes round a net once or more — as
/// SVG and PDF fill by default, so the three agree about a polygon that crosses itself. (It
/// was by parity once, which is the same answer for every polygon that does not; the
/// lettering's outlines do, where a letter's skeleton crosses itself, and parity made the
/// crossing a hole in the PNG and ink in the SVG.)
fn polygon(img: &mut RgbaImage, pts: &[Point], fill: [u8; 3]) {
    if pts.len() < 3 {
        return;
    }
    let (ymin, ymax) = pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let (y0, y1) = (ymin.floor() as i32, ymax.ceil() as i32);
    const SUB: usize = 4;
    for y in y0..=y1 {
        // Coverage per pixel column across this row, from SUB scanlines.
        let mut cov: std::collections::BTreeMap<i32, f64> = std::collections::BTreeMap::new();
        for sy in 0..SUB {
            let yy = y as f64 + (sy as f64 + 0.5) / SUB as f64;
            // Where the outline crosses this line, and which way it was going.
            let mut xs: Vec<(f64, i32)> = Vec::new();
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                if (p.1 <= yy && q.1 > yy) || (q.1 <= yy && p.1 > yy) {
                    xs.push((p.0 + (yy - p.1) / (q.1 - p.1) * (q.0 - p.0), if q.1 > p.1 { 1 } else { -1 }));
                }
            }
            xs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let (mut winding, mut from) = (0, 0.0);
            for (x, way) in xs {
                if winding == 0 {
                    from = x;
                }
                winding += way;
                if winding != 0 {
                    continue;
                }
                let (xa, xb) = (from, x);
                let (ia, ib) = (xa.floor() as i32, xb.ceil() as i32);
                for x in ia..ib {
                    let l = (x as f64).max(xa);
                    let r = (x as f64 + 1.0).min(xb);
                    if r > l {
                        *cov.entry(x).or_insert(0.0) += (r - l) / SUB as f64;
                    }
                }
            }
        }
        for (x, c) in cov {
            blend(img, x, y, fill, c);
        }
    }
}

/// A word set level, then turned about its middle and laid over the picture, seen through.
/// It is set into a grid of its own first and the picture's pixels are each asked where in
/// that grid they fall: turning the glyphs' pixels the other way round leaves holes.
#[allow(clippy::too_many_arguments)]
fn mark(img: &mut RgbaImage, f: &fontdue::Font, text: &str, centre: Point, size: f64, angle: f64, color: [u8; 3], opacity: f64) {
    let px = size as f32;
    let Some(m) = f.horizontal_line_metrics(px) else { return };
    let across: f32 = text.chars().map(|ch| f.metrics(ch, px).advance_width).sum();
    let (w, h) = (across.ceil() as usize + 2, (m.ascent - m.descent).ceil() as usize + 2);
    let mut set = vec![0u8; w * h];
    let mut cx = 1.0f32;
    for ch in text.chars() {
        let (met, bitmap) = f.rasterize(ch, px);
        let gy = 1 + m.ascent.round() as i32 - met.height as i32 - met.ymin;
        for yy in 0..met.height {
            for xx in 0..met.width {
                let (x, y) = (cx.round() as i32 + met.xmin + xx as i32, gy + yy as i32);
                if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    let at = y as usize * w + x as usize;
                    set[at] = set[at].max(bitmap[yy * met.width + xx]);
                }
            }
        }
        cx += met.advance_width;
    }
    // The capitals' middle is the word's: half the cap height above the baseline.
    let (mid_x, mid_y) = (w as f64 / 2.0, 1.0 + m.ascent as f64 - size * 0.36);
    let (sin, cos) = angle.to_radians().sin_cos();
    let reach = ((w * w + h * h) as f64).sqrt() / 2.0 + size * 0.4;
    let at = |x: i64, y: i64| if x < 0 || y < 0 || x as usize >= w || y as usize >= h { 0.0 } else { set[y as usize * w + x as usize] as f64 / 255.0 };
    for py in (centre.1 - reach).floor() as i32..(centre.1 + reach).ceil() as i32 {
        for px in (centre.0 - reach).floor() as i32..(centre.0 + reach).ceil() as i32 {
            // Back from the picture to the word as it was set: the turn, undone.
            let (dx, dy) = (px as f64 + 0.5 - centre.0, py as f64 + 0.5 - centre.1);
            let (sx, sy) = (mid_x + dx * cos - dy * sin, mid_y + dx * sin + dy * cos);
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let a = at(x0, y0) * (1.0 - fx) * (1.0 - fy) + at(x0 + 1, y0) * fx * (1.0 - fy) + at(x0, y0 + 1) * (1.0 - fx) * fy + at(x0 + 1, y0 + 1) * fx * fy;
            blend(img, px, py, color, a * opacity);
        }
    }
}

/// Fonts a desktop tool would set its labels in.
const SANS: &[&str] = &[
    "/System/Library/Fonts/Helvetica.ttc",
    "/System/Library/Fonts/HelveticaNeue.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
];

/// The sans' bold faces, for a mark: a file, and which face of it — a `.ttc` holds several.
const SANS_BOLD: &[(&str, u32)] = &[
    ("/System/Library/Fonts/Helvetica.ttc", 1),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
    ("/usr/share/fonts/TTF/DejaVuSans-Bold.ttf", 0),
    ("/System/Library/Fonts/Supplemental/Arial Bold.ttf", 0),
    ("C:\\Windows\\Fonts\\segoeuib.ttf", 0),
    ("C:\\Windows\\Fonts\\arialbd.ttf", 0),
];

fn load_at(path: &str, face: u32) -> Option<fontdue::Font> {
    let bytes = std::fs::read(path).ok()?;
    fontdue::Font::from_bytes(bytes, fontdue::FontSettings { collection_index: face, ..fontdue::FontSettings::default() }).ok()
}

fn load(path: &str) -> Option<fontdue::Font> {
    let bytes = std::fs::read(path).ok()?;
    fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
}

/// Rasterise a picture — any picture — to pixels.
pub fn raster(p: &Picture) -> RgbaImage {
    let mut img = match p.ground {
        Some(g) => RgbaImage::from_pixel(p.width.max(1), p.height.max(1), Rgba([g[0], g[1], g[2], 255])),
        None => RgbaImage::from_pixel(p.width.max(1), p.height.max(1), Rgba([0, 0, 0, 0])),
    };
    let sans = SANS.iter().find_map(|f| load(f));
    // The sans for U+0080 to U+00FF, when the first one has them wrong. macOS's Helvetica
    // carries a Mac Roman table that answers for those codes, so its middle dot is the
    // glyph for ∑ and its é a different letter; the next sans that tells the two apart
    // draws that range. (A frame's "database · infra" came out "database ∑ infra".)
    let muddled = |f: &fontdue::Font| f.lookup_glyph_index('\u{b7}') == f.lookup_glyph_index('\u{2211}');
    let latin = sans.as_ref().filter(|f| muddled(f)).and_then(|_| SANS.iter().filter_map(|f| load(f)).find(|f| !muddled(f)));
    let mut cache: Vec<((String, bool, bool), Option<fontdue::Font>)> = Vec::new();
    for it in &p.items {
        match it {
            Item::Line { a, b, color, width } => stroke(&mut img, *a, *b, width * 1.5, *color),
            Item::Image { at: (x, y), size: (w, h), bitmap, opacity } => {
                use image::Pixel;
                for row in y.max(0.0) as u32..(y + h).ceil().min(img.height() as f64) as u32 {
                    for col in x.max(0.0) as u32..(x + w).ceil().min(img.width() as f64) as u32 {
                        let mut pixel = bitmap.sample((col as f64 + 0.5 - x) / w, (row as f64 + 0.5 - y) / h);
                        pixel.0[3] = (pixel.0[3] as u16 * *opacity as u16 / 100) as u8;
                        img.get_pixel_mut(col, row).blend(&pixel);
                    }
                }
            }
            Item::Dot { p: c, color } => {
                let r = (p.width as f64 / 400.0).clamp(0.9, 3.0);
                stroke(&mut img, *c, *c, r * 2.0, *color);
            }
            Item::Polyline { pts, color, width, dash } => polyline(&mut img, pts, *width, *color, *dash),
            Item::Polygon { pts, fill, stroke: st } => {
                polygon(&mut img, pts, *fill);
                if let Some((c, w)) = st {
                    let mut closed = pts.clone();
                    closed.push(pts[0]);
                    polyline(&mut img, &closed, *w, *c, None);
                }
            }
            // Lettered: the picture's own letters, drawn as the outlines they are. No font
            // is read for them, so this is the same picture on every machine.
            Item::Text { x, y, text, color, font, size, bold, underline, band, .. } if !p.mono && crate::lettering::style_for(font.as_deref(), *bold).is_some() => {
                let Some(style) = crate::lettering::style_for(font.as_deref(), *bold) else { continue };
                let width = crate::lettering::width(text, *size, style);
                let base = crate::lettering::baseline(*y, *size);
                if let Some(b) = band {
                    let (x0, y0) = (*x - 2.0, base - size * 0.9);
                    polygon(&mut img, &[(x0, y0), (x0 + width + 4.0, y0), (x0 + width + 4.0, y0 + size * 1.2), (x0, y0 + size * 1.2)], *b);
                }
                for outline in crate::lettering::outlines(text, *x, *y, *size, style) {
                    polygon(&mut img, &outline, *color);
                }
                if *underline {
                    let uy = base + size * 0.12;
                    stroke(&mut img, (*x, uy), (*x + width, uy), (size / 14.0).max(1.0), *color);
                }
            }
            // A draft's mark, lettered: its outlines laid into a layer of their own first,
            // so that where two strokes of a letter overlap the mark is no darker, and the
            // layer then laid over the picture, seen through.
            Item::Mark { text, centre, size, angle, color, opacity } if !p.mono => {
                let outlines = crate::lettering::mark(text, *centre, *size, *angle);
                let (x0, y0, x1, y1) = outlines.iter().flatten().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(a, b, c, d), q| (a.min(q.0), b.min(q.1), c.max(q.0), d.max(q.1)));
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let (ox, oy) = (x0.floor() - 1.0, y0.floor() - 1.0);
                let mut layer = RgbaImage::from_pixel((x1 - ox).ceil() as u32 + 2, (y1 - oy).ceil() as u32 + 2, Rgba([0, 0, 0, 0]));
                for outline in &outlines {
                    let moved: Vec<Point> = outline.iter().map(|q| (q.0 - ox, q.1 - oy)).collect();
                    polygon(&mut layer, &moved, *color);
                }
                for (lx, ly, px) in layer.enumerate_pixels() {
                    if px.0[3] > 0 {
                        blend(&mut img, lx as i32 + ox as i32, ly as i32 + oy as i32, *color, px.0[3] as f64 / 255.0 * opacity);
                    }
                }
            }
            Item::Text { x, y, text, color, font, size, bold, italic, underline, band } => {
                // A font somebody chose for a shape, or a terminal picture's type: the
                // machine's. The family's own face for the look, cached by file; the sans stands in
                // for a family this machine lacks, and then bold and italic are faked.
                let key = font.as_deref().map(|name| (name.to_string(), *bold, *italic));
                let own = key.as_ref().and_then(|k| {
                    if !cache.iter().any(|(n, _)| n == k) {
                        cache.push((k.clone(), crate::fonts::face_of(&k.0, k.1, k.2).and_then(|p| load(&p.to_string_lossy()))));
                    }
                    cache.iter().find(|(n, _)| n == k).and_then(|(_, f)| f.as_ref())
                });
                let real = own.is_some();
                let Some(f) = own.or(sans.as_ref()) else { continue };
                // The face a character is drawn in: the family's own, or the sans — and
                // for the range the sans has wrong, the one that has it right.
                let face = |ch: char| match &latin {
                    Some(l) if !real && ('\u{80}'..='\u{ff}').contains(&ch) => l,
                    _ => f,
                };
                let px = *size as f32;
                let m = f.horizontal_line_metrics(px);
                let baseline = *y + m.map(|m| m.ascent as f64).unwrap_or(*size * 0.8) + (CELL_H * (size / 16.0) - size) / 2.0;
                let width: f64 = text.chars().map(|ch| face(ch).metrics(ch, px).advance_width as f64).sum();
                if let Some(b) = band {
                    let (x0, y0) = (*x - 2.0, baseline - size * 0.9);
                    polygon(&mut img, &[(x0, y0), (x0 + width + 4.0, y0), (x0 + width + 4.0, y0 + size * 1.2), (x0, y0 + size * 1.2)], *b);
                }
                // A face the family lacks is faked: bold is the glyph drawn twice a pixel
                // apart, italic each row shifted by its height above the baseline.
                let (fake_bold, fake_italic) = (*bold && !real, *italic && !real);
                let mut cx = *x;
                for ch in text.chars() {
                    let (met, bitmap) = face(ch).rasterize(ch, px);
                    let gy = baseline as i32 - met.height as i32 - met.ymin;
                    for yy in 0..met.height {
                        let shear = if fake_italic { ((gy + yy as i32 - baseline as i32) as f64 * -0.2).round() as i32 } else { 0 };
                        for xx in 0..met.width {
                            let a = bitmap[yy * met.width + xx] as f64 / 255.0;
                            let gx = cx.round() as i32 + met.xmin + xx as i32 + shear;
                            blend(&mut img, gx, gy + yy as i32, *color, a);
                            if fake_bold {
                                blend(&mut img, gx + 1, gy + yy as i32, *color, a);
                            }
                        }
                    }
                    cx += met.advance_width as f64 + if fake_bold { 1.0 } else { 0.0 };
                }
                if *underline {
                    let uy = baseline + size * 0.12;
                    stroke(&mut img, (*x, uy), (*x + width, uy), (size / 14.0).max(1.0), *color);
                }
            }
            Item::Mark { text, centre, size, angle, color, opacity } => {
                // The bold face of a family this machine has, or the sans as it is.
                let bold = SANS_BOLD.iter().find_map(|(path, at)| load_at(path, *at));
                let Some(f) = bold.as_ref().or(sans.as_ref()) else { continue };
                mark(&mut img, f, text, *centre, *size, *angle, *color, *opacity);
            }
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When a sans is on this machine. macOS's Helvetica answers U+00B7 with the glyph for
    /// ∑; a frame's kind tags are written with that dot.
    #[test]
    fn a_middle_dot_is_drawn_as_a_dot_and_not_as_another_letter() {
        if SANS.iter().find_map(|f| load(f)).is_none() {
            eprintln!("no sans on this machine — glyph test skipped");
            return;
        }
        let ink = |text: &str| {
            let item = Item::Text { x: 4.0, y: 4.0, text: text.into(), color: [0, 0, 0], font: None, size: 40.0, bold: false, italic: false, underline: false, band: None };
            let img = raster(&Picture { width: 80, height: 80, ground: Some([255, 255, 255]), items: vec![item], mono: false });
            img.pixels().filter(|p| p.0[0] < 128).count()
        };
        let (dot, sigma) = (ink("\u{b7}"), ink("\u{2211}"));
        assert!(dot > 0 && dot * 4 < sigma, "a dot is a little ink and a ∑ a lot: {dot} against {sigma}");
    }
    use crate::ontology::{RelationKind, ShapeKind};

    fn doc() -> Document {
        let mut d = Document::default();
        let a = d.add(ShapeKind::Box, "test", 2.0, 2.0);
        let b = d.add(ShapeKind::Box, "test", 40.0, 2.0);
        d.connect(RelationKind::Link, a, b).unwrap();
        d
    }

    #[test]
    fn a_grouping_is_ground_a_wash_on_the_page_and_the_page_again_inside_a_wash() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, ..Options::default() };
        let mut d = Document::default();
        let node = d.add(ShapeKind::Node, "host", 12.0, 12.0);
        let (outer, mid, inner) = (d.add(ShapeKind::Network, "core", 2.0, 2.0), d.add(ShapeKind::Network, "segment", 6.0, 6.0), d.add(ShapeKind::Network, "vpc", 10.0, 10.0));
        for (id, w, h) in [(outer, 80.0, 40.0), (mid, 60.0, 30.0), (inner, 40.0, 20.0)] {
            let e = d.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
        }
        let other = d.add(ShapeKind::Node, "peer", 120.0, 12.0);
        d.connect(RelationKind::Link, node, other).unwrap();
        d.relations[0].label = Some("joined".into());
        let p = picture(&d, &o);
        let wash = mix(PAPER, [213, 232, 212], SHEET);
        let fills: Vec<[u8; 3]> = p.items.iter().filter_map(|i| match i { Item::Polygon { fill, .. } => Some(*fill), _ => None }).collect();
        assert_eq!(fills[..3], [wash, PAPER, wash], "largest first, under everything else: a wash, the page, a wash — {fills:?}");
        assert_eq!(fills[3], [213, 232, 212], "and the thing drawn on them is its layer's whole pastel");
        let dashes: Vec<[u8; 3]> = p.items.iter().filter_map(|i| match i { Item::Polyline { color, dash: Some(_), .. } => Some(*color), _ => None }).collect();
        assert!(dashes.len() == 3 && dashes.iter().all(|c| *c != INK && *c == dashes[0]), "a grouping's outline is its tint toward ink, not ink: {dashes:?}");
        // A line's label is banded with what it lies on, so the band is not a patch.
        let (cx, cy) = d.label_point(&d.relations[0], Node::ALL.into_iter().find(|n| d.caption(&d.relations[0], *n).is_some()).unwrap()).unwrap();
        let on = [(outer, wash), (mid, PAPER), (inner, wash)].into_iter().rfind(|(id, _)| d.element(*id).unwrap().contains((cx, cy))).map_or(PAPER, |(_, c)| c);
        assert!(p.items.iter().any(|i| matches!(i, Item::Text { text, band: Some(b), .. } if text == "joined" && *b == on)), "the caption's band is the ground under it");
        // A grouping's name is over the lines, on its own ground.
        let line = p.items.iter().rposition(|i| matches!(i, Item::Polyline { dash: None, .. })).unwrap();
        let name = p.items.iter().position(|i| matches!(i, Item::Text { text, band: Some(b), .. } if text == "segment" && *b == PAPER)).expect("the segment's name, banded with the page it is washed with");
        assert!(name > line, "set after the last line is drawn");
        // `none` lays nothing, and what is inside it stands on what is under it.
        d.element_mut(mid).unwrap().fill = crate::model::Fill::None;
        let fills: Vec<[u8; 3]> = picture(&d, &o).items.iter().filter_map(|i| match i { Item::Polygon { fill, .. } => Some(*fill), _ => None }).collect();
        assert_eq!(fills[..2], [wash, PAPER], "the outer's wash, then the innermost as the page on it: {fills:?}");
    }

    #[test]
    fn where_groupings_cross_the_ground_is_hatched_and_deeper_where_more_cross() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, ..Options::default() };
        let hatches = |d: &Document| -> Vec<(Point, Point)> {
            picture(d, &o).items.iter().filter_map(|i| match i { Item::Polyline { pts, dash: None, .. } if pts.len() == 2 => Some((pts[0], pts[1])), _ => None }).collect()
        };
        let sized = |d: &mut Document, name: &str, x: f64, y: f64, w: f64, h: f64| {
            let id = d.add(ShapeKind::Network, name, x, y);
            let e = d.element_mut(id).unwrap();
            (e.w, e.h) = (w, h);
            id
        };
        // Nested, and apart: nothing crosses, and nothing is hatched.
        let mut d = Document::default();
        sized(&mut d, "region", 0.0, 0.0, 60.0, 30.0);
        sized(&mut d, "vpc", 10.0, 5.0, 20.0, 10.0);
        sized(&mut d, "elsewhere", 80.0, 0.0, 20.0, 10.0);
        assert!(hatches(&d).is_empty(), "a grouping inside another is told by its ground alone");
        // One straddles the region's edge: the part of it inside the region is hatched, one
        // way, and the part that sticks out is not.
        sized(&mut d, "segment", 40.0, 12.0, 40.0, 10.0);
        let one = hatches(&d);
        assert!(!one.is_empty(), "a crossing is hatched");
        let rising = |l: &(Point, Point)| (l.1 .0 - l.0 .0) * (l.1 .1 - l.0 .1) < 0.0;
        assert!(one.iter().all(rising), "one crossing, one set of diagonals");
        let (frame_x, _, _, _) = crate::export::frame_of(&d, o.border);
        let edge = (60.0 - frame_x) * CELL_W * o.scale();
        assert!(one.iter().all(|(a, b)| a.0 <= edge + 0.01 && b.0 <= edge + 0.01), "only where the two overlap, not where the segment stands clear of the region");
        // A grouping wholly inside the crossing lays its own ground over the hatch.
        let inner = sized(&mut d, "subnet", 44.0, 14.0, 10.0, 5.0);
        let (_, frame_y, _, _) = crate::export::frame_of(&d, o.border);
        let (l, t, r, b) = ((44.0 - frame_x) * CELL_W * o.scale(), (14.0 - frame_y) * CELL_H * o.scale(), (54.0 - frame_x) * CELL_W * o.scale(), (19.0 - frame_y) * CELL_H * o.scale());
        let through = hatches(&d).into_iter().filter(|(p, q)| { let m = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0); m.0 > l && m.0 < r && m.1 > t && m.1 < b }).count();
        assert_eq!(through, 0, "no hatch through the subnet");
        d.remove_element(inner);
        // A third across both: where all three meet, the diagonals go both ways.
        sized(&mut d, "zone", 50.0, 8.0, 8.0, 30.0);
        let two = hatches(&d);
        assert!(two.iter().any(rising) && two.iter().any(|l| !rising(l)), "cross-hatched where two are crossed");
        assert!(two.len() > one.len());
    }

    #[test]
    fn a_hatch_stays_inside_its_rectangle_and_runs_through_from_one_to_the_next() {
        let (left, right) = ((0.0, 0.0, 33.0, 40.0), (33.0, 0.0, 90.0, 40.0));
        for fall in [false, true] {
            for r in [left, right] {
                let lines = hatch(r, 10.0, fall);
                assert!(!lines.is_empty());
                assert!(lines.iter().all(|(a, b)| [a, b].iter().all(|p| p.0 >= r.0 - 1e-9 && p.0 <= r.2 + 1e-9 && p.1 >= r.1 - 1e-9 && p.1 <= r.3 + 1e-9)), "clipped to the rectangle");
            }
            // A line that leaves the left one at the shared edge is taken up by the right one.
            let leaves: Vec<f64> = hatch(left, 10.0, fall).iter().filter(|(_, b)| (b.0 - 33.0).abs() < 1e-9).map(|(_, b)| b.1).collect();
            let enters: Vec<f64> = hatch(right, 10.0, fall).iter().filter(|(a, _)| (a.0 - 33.0).abs() < 1e-9).map(|(a, _)| a.1).collect();
            assert!(!leaves.is_empty() && leaves.iter().all(|y| enters.iter().any(|e| (e - y).abs() < 1e-9)), "{leaves:?} {enters:?}");
        }
    }

    #[test]
    fn the_clean_picture_is_paper_ink_and_a_filled_arrowhead() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, ..Options::default() };
        let p = picture(&doc(), &o);
        assert_eq!(p.ground, Some(PAPER));
        assert!(p.items.iter().any(|i| matches!(i, Item::Polygon { fill, stroke: None, .. } if *fill == INK)), "the arrowhead is a filled polygon");
        assert!(p.items.iter().any(|i| matches!(i, Item::Polygon { fill, .. } if *fill == PAPER)), "shapes are filled with the paper");
        assert!(p.items.iter().filter(|i| matches!(i, Item::Polyline { .. })).count() > 20, "the grid is ruled");
        let img = raster(&p);
        assert_eq!((img.width(), img.height()), (p.width, p.height));
        let black = img.pixels().filter(|px| px.0[0] < 128 && px.0[3] == 255).count();
        assert!(black > 300, "ink was laid: {black} dark pixels");
        // Half way across, the link runs through the middle — so look just under the boxes.
        let below = img.get_pixel(p.width / 2, p.height - 6).0;
        assert!(below[0] > 200, "under the boxes is paper or grid, not ink");
    }

    #[test]
    fn a_stakeholder_s_type_is_over_its_head_and_its_name_under_its_feet() {
        use crate::model::{Ref, Referred};
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut d = Document::on(crate::ontology::View::Business);
        let id = d.add(ShapeKind::Stakeholder, "Applications", 4.0, 4.0);
        // It refers to nothing; one drawn all the same is said, under the name.
        let refused = Referred { from: id, to: Ref { layer: crate::ontology::Layer::Application, id: 0 }, name: Some("Portal".into()), says: Err("refers to nothing") };
        let o = Options { referred: vec![refused], ..o };
        let p = picture(&d, &o);
        let e = d.element(id).unwrap();
        let (ox, oy, _, _) = crate::export::frame_of(&d, o.border);
        let s = o.scale();
        let (top, foot, middle) = ((e.y - oy) * CELL_H * s, (e.bottom() - oy) * CELL_H * s, (e.x + e.w / 2.0 - ox) * CELL_W * s);
        let text = |t: &str| p.items.iter().find_map(|i| match i { Item::Text { text, x, y, size, .. } if text == t => Some((*x, *y, *size)), _ => None }).unwrap_or_else(|| panic!("no {t}"));
        let (tx, ty, tsize) = text("stakeholder");
        let (nx, ny, nsize) = text("Applications");
        assert!(ty + tsize <= top, "the type is over the figure's head");
        assert!(ny >= foot, "the name is under its feet");
        assert!((tx + measure_small("stakeholder", tsize) / 2.0 - middle).abs() < 1.0, "the type about the figure's middle");
        assert!((nx + measure("Applications", nsize) / 2.0 - middle).abs() < 1.0, "and the name");
        let (_, ry, _) = text("Portal");
        assert!(ry > ny, "what it refers to is under the name");
        // The sheet holds the words: the name under the figure is not cut by its edge.
        let (_, _, _, hc) = crate::export::frame_of(&d, o.border);
        assert!(ny + nsize <= (hc * CELL_H * s), "the name is on the sheet");
    }

    #[test]
    fn the_type_and_the_reference_are_draw_io_s_nine_the_name_its_twelve_at_our_scale_and_centred() {
        use crate::model::{Ref, Referred};
        use crate::ontology::Layer;
        let o0 = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut d = Document::on(crate::ontology::View::Data);
        let a = d.add(ShapeKind::Entity, "Opportunity", 4.0, 4.0);
        let to = Ref { layer: Layer::Infrastructure, id: 0 };
        let o = Options { referred: vec![Referred { from: a, to, name: Some("Orders DB".into()), says: Ok("is stored in") }], ..o0 };
        let p = picture(&d, &o);
        let text = |t: &str| p.items.iter().find_map(|i| match i { Item::Text { text, x, y, size, color, .. } if text == t => Some((*x, *y, *size, *color)), _ => None }).unwrap_or_else(|| panic!("no {t}"));
        let (tx, ty, tsize, _) = text("entity");
        let (nx, ny, nsize, _) = text("Opportunity");
        let (rx, ry, rsize, rcolor) = text("Orders DB");
        assert_eq!((tsize, nsize, rsize), (15.0, 20.0, 15.0), "9, 12 and 9 of draw.io's pixels, on a shape five thirds the size");
        assert_eq!(tsize / nsize, 9.0 / 12.0, "the corner is to the name as 9 is to 12");
        assert!(ty < ny && ny < ry, "type above the name above the reference");
        assert!((tx - rx).abs() < 0.5, "both on the left edge");
        assert_eq!(rcolor, crate::ui::theme::layer_rgb(Layer::Infrastructure, true), "the reference is in its layer's ink");
        // Centred by what the name measures, not by its count of characters.
        let e = d.element(a).unwrap();
        let (ox, ..) = crate::export::frame_of(&d, o.border);
        let middle = (e.x + e.w / 2.0 - ox) * CELL_W;
        assert!((nx + measure("Opportunity", nsize) / 2.0 - middle).abs() < 0.5, "the name's middle is the shape's");
    }

    /// Every kind's fill, with how far it strays from its outline, in pixels.
    fn fills_that_stray() -> Vec<(String, f64)> {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut out = Vec::new();
        for k in ShapeKind::ALL {
            if k.is_composite() || matches!(k.shape(), Shape::Text | Shape::StickFigure | Shape::Dashed | Shape::Cloud) {
                continue;
            }
            let mut d = Document::default();
            let id = d.add(k, "", 4.0, 4.0);
            d.element_mut(id).unwrap().fill = crate::model::Fill::Colour(Colour::Hex([1, 2, 3]));
            let p = picture(&d, &o);
            let e = d.element(id).unwrap();
            let (ox, oy, ..) = crate::export::frame_of(&d, o.border);
            let pieces: Vec<Vec<Point>> = shapes::drawn(&d.metadata.page, e, 0.3)
                .into_iter()
                .flat_map(|prim| match prim {
                    CurvePrimitive::Lines(ls) => ls.into_iter().map(|(a, b)| vec![a, b]).collect::<Vec<_>>(),
                    CurvePrimitive::Points(ps) => vec![ps],
                })
                .map(|run| run.into_iter().map(|q| ((q.0 - ox) * CELL_W, (q.1 - oy) * CELL_H)).collect())
                .collect();
            let segs = segments(&pieces);
            let fill = p.items.iter().find_map(|i| match i { Item::Polygon { pts, fill, stroke: None } if *fill == [1, 2, 3] => Some(pts.clone()), _ => None });
            let Some(fill) = fill else { panic!("{} has no fill", k.name()) };
            out.push((format!("{} ({:?})", k.name(), k.shape()), strays(&fill, &segs)));
        }
        out
    }

    #[test]
    fn every_kind_s_type_and_reference_are_set_inside_its_outline() {
        use crate::model::{Ref, Referred};
        use crate::ontology::{Layer, View};
        let o0 = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut bad = Vec::new();
        for k in ShapeKind::ALL {
            // A cloud is drawn as its bumps and wears its name alone: it has no one outline to
            // be inside of, and no corner. (It is the external network, which refers to nothing.)
            // A figure has no inside to set words in: they are over and under it
            // (`a_stakeholder_s_type_is_over_its_head_and_its_name_under_its_feet`).
            if k.is_sketch() || k.is_composite() || matches!(k.shape(), Shape::Cloud | Shape::StickFigure) {
                continue;
            }
            let mut d = Document::on(View::of(k.layer()));
            let id = d.add(k, "Name", 4.0, 4.0);
            let to = Ref { layer: if k.layer() == Layer::Data { Layer::Infrastructure } else { Layer::Data }, id: 0 };
            let o = Options { referred: vec![Referred { from: id, to, name: Some("ref".into()), says: Ok("is stored in") }], ..o0.clone() };
            let p = picture(&d, &o);
            let e = d.element(id).unwrap();
            let (ox, oy, ..) = crate::export::frame_of(&d, o.border);
            let pieces: Vec<Vec<Point>> = shapes::drawn(&d.metadata.page, e, 0.3)
                .into_iter()
                .flat_map(|prim| match prim {
                    CurvePrimitive::Lines(ls) => ls.into_iter().map(|(a, b)| vec![a, b]).collect::<Vec<_>>(),
                    CurvePrimitive::Points(ps) => vec![ps],
                })
                .map(|run| run.into_iter().map(|q| ((q.0 - ox) * CELL_W, (q.1 - oy) * CELL_H)).collect())
                .collect();
            let outline = boundary(&pieces, 0.75).unwrap_or_else(|| convex_hull(pieces.concat()));
            for want in [k.short(), "ref"] {
                let Some((x, y, size)) = p.items.iter().find_map(|i| match i { Item::Text { text, x, y, size, .. } if text == want => Some((*x, *y, *size)), _ => None }) else {
                    bad.push(format!("{}: no {want}", k.name()));
                    continue;
                };
                // The ink of the text: its four corners, all of them inside the shape.
                let (w, top, bottom) = (measure_small(want, size), y + size * 0.15, y + size * 1.1);
                let out = [(x, top), (x + w, top), (x, bottom), (x + w, bottom)].into_iter().filter(|q| !inside_polygon(*q, &outline)).count();
                if out > 0 {
                    bad.push(format!("{} ({:?}): {want:?} has {out} corner{} outside", k.name(), k.shape(), if out == 1 { "" } else { "s" }));
                }
            }
        }
        assert!(bad.is_empty(), "these are set across their shape's outline:\n{}", bad.join("\n"));
    }

    #[test]
    fn a_storage_s_name_is_centred_in_what_is_inside_it_not_over_its_hollow_side() {
        use crate::ontology::View;
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut d = Document::on(View::Infrastructure);
        // A short name, so that it fits inside the storage in whatever face this machine
        // measures with. "asset store" fitted in Helvetica and was four pixels too wide in
        // DejaVu Sans — the face on Linux — and wider still with no face found, so the test
        // failed there on the name's width, which is not what it is about.
        let id = d.add(ShapeKind::Storage, "assets", 4.0, 4.0);
        let p = picture(&d, &o);
        let e = d.element(id).unwrap();
        let (ox, oy, ..) = crate::export::frame_of(&d, o.border);
        let pieces: Vec<Vec<Point>> = shapes::drawn(&d.metadata.page, e, 0.3)
            .into_iter()
            .flat_map(|prim| match prim {
                CurvePrimitive::Lines(ls) => ls.into_iter().map(|(a, b)| vec![a, b]).collect::<Vec<_>>(),
                CurvePrimitive::Points(ps) => vec![ps],
            })
            .map(|run| run.into_iter().map(|q| ((q.0 - ox) * CELL_W, (q.1 - oy) * CELL_H)).collect())
            .collect();
        let outline = boundary(&pieces, 0.75).expect("a storage's outline closes");
        let (x, y, size) = p.items.iter().find_map(|i| match i { Item::Text { text, x, y, size, .. } if text == "assets" => Some((*x, *y, *size)), _ => None }).unwrap();
        let (w, top, bottom) = (measure_small("assets", size), y + size * 0.15, y + size * 1.1);
        for q in [(x, top), (x + w, top), (x, bottom), (x + w, bottom)] {
            assert!(inside_polygon(q, &outline), "the name's corner at {q:?} is outside the storage");
        }
        // And it is to the right of the box's middle, where the inside of the shape is.
        let middle = (e.x + e.w / 2.0 - ox) * CELL_W;
        assert!(x + w / 2.0 > middle + 1.0, "the name is still centred on the box: {} against {middle}", x + w / 2.0);
    }

    /// A text as it was drawn: what it says, where it is (x, y) and how big.
    type Text = (String, f64, f64, f64);

    /// A service that refers to the things named, drawn: every text with where it is and how
    /// big, and the service's right edge and middle height.
    fn referring(names: &[&str]) -> (Vec<Text>, f64, f64) {
        use crate::model::{Ref, Referred};
        use crate::ontology::{Layer, View};
        let mut d = Document::on(View::Application);
        let id = d.add(ShapeKind::Service, "Orders service", 4.0, 4.0);
        let referred: Vec<Referred> = names.iter().enumerate().map(|(i, n)| Referred { from: id, to: Ref { layer: Layer::Data, id: i as u32 }, name: Some((*n).into()), says: Ok("uses") }).collect();
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, referred, ..Options::default() };
        let p = picture(&d, &o);
        let e = d.element(id).unwrap();
        let (ox, oy, ..) = crate::export::frame_of(&d, o.border);
        let texts = p.items.iter().filter_map(|i| match i { Item::Text { text, x, y, size, .. } => Some((text.clone(), *x, *y, *size)), _ => None }).collect();
        (texts, (e.x + e.w - ox) * CELL_W, (e.y + e.h / 2.0 - oy) * CELL_H)
    }

    #[test]
    fn a_shape_s_references_wrap_onto_lines_inside_it_and_its_name_moves_up_for_them() {
        let names = ["order", "order_line", "app cluster", "orders-pg"];
        let (texts, right, middle) = referring(&names);
        // All four are said, in full, and nothing is counted instead.
        for n in names {
            assert!(texts.iter().any(|(t, ..)| t == n || *t == format!(", {n}")), "{n} is not shown: {texts:?}");
        }
        assert!(!texts.iter().any(|(t, ..)| t.starts_with(" +")), "{texts:?}");
        // On more than one line, each starting with a name and not a comma, none past the edge.
        let refs: Vec<&(String, f64, f64, f64)> = texts.iter().filter(|(t, ..)| names.iter().any(|n| t == n || *t == format!(", {n}"))).collect();
        let mut heights: Vec<i64> = refs.iter().map(|r| r.2.round() as i64).collect();
        heights.sort();
        heights.dedup();
        assert!(heights.len() > 1, "one line would run out of the side: {refs:?}");
        for h in &heights {
            let first = refs.iter().filter(|r| r.2.round() as i64 == *h).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap();
            assert!(!first.0.starts_with(','), "a line begins with a comma: {refs:?}");
        }
        assert!(refs.iter().all(|(t, x, _, size)| x + measure_small(t, *size) <= right), "{refs:?}");
        // The name is above the references, and above the middle it would otherwise sit on.
        let name = texts.iter().find(|(t, ..)| t == "Orders service").unwrap();
        assert!(name.2 + name.3 <= heights[0] as f64, "the name is clear of the first line of them");
        let (alone, ..) = referring(&["order"]);
        let centred = alone.iter().find(|(t, ..)| t == "Orders service").unwrap();
        assert!(name.2 < centred.2, "and has moved up to be so: {} against {}", name.2, centred.2);
        assert!((centred.2 + CELL_H * (centred.3 / 16.0) / 2.0 - middle).abs() < 1.0, "with one reference there is room, and the name stays in the middle");
    }

    #[test]
    fn more_references_than_a_shape_has_room_for_at_any_number_of_lines_are_counted() {
        let names: Vec<String> = (1..=14).map(|i| format!("dependency-{i}")).collect();
        let (texts, right, _) = referring(&names.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(texts.iter().any(|(t, ..)| t == "dependency-1"), "the first is always shown: {texts:?}");
        let shown = texts.iter().filter(|(t, ..)| t.contains("dependency-")).count();
        let more = texts.iter().find(|(t, ..)| t.starts_with(" +")).expect("and the rest are counted");
        assert_eq!(more.0, format!(" +{}", 14 - shown), "{texts:?}");
        assert!(shown > 1, "it shows what it can before it counts: {shown}");
        assert!(texts.iter().all(|(t, x, _, size)| x + measure(t, *size) <= right), "nothing runs out of the right edge: {texts:?}");
    }

    #[test]
    fn a_crow_s_foot_meets_its_shape_square_on_however_the_line_comes_at_it() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut d = Document::on(crate::ontology::View::Ontology);
        let a = d.add(ShapeKind::ObjectType, "Order", 4.0, 4.0);
        let b = d.add(ShapeKind::ObjectType, "Invoice", 44.0, 22.0);
        let r = d.connect(RelationKind::LinkType, a, b).unwrap();
        let mut look = d.relation(r).unwrap().notation();
        look.route = crate::ontology::Route::Straight;
        d.relation_mut(r).unwrap().style = Some(look);
        let p = picture(&d, &o);
        let (ox, oy, ..) = crate::export::frame_of(&d, o.border);
        let boxed = |id| {
            let e = d.element(id).unwrap();
            ((e.x - ox) * CELL_W, (e.y - oy) * CELL_H, (e.x + e.w - ox) * CELL_W, (e.y + e.h - oy) * CELL_H)
        };
        // The line: its ends on the shapes, and a turn at each — out of the side, then across.
        let line = p.items.iter().filter_map(|i| match i { Item::Polyline { pts, .. } if pts.len() == 4 => Some(pts.clone()), _ => None }).next().expect("a slanted link type is four points: a stub at each end");
        let axis = |p: Point, q: Point| (p.0 - q.0).abs() < 0.01 || (p.1 - q.1).abs() < 0.01;
        assert!(axis(line[0], line[1]) && axis(line[2], line[3]), "each stub is straight out of its side: {line:?}");
        assert!(!axis(line[1], line[2]), "and the line between them is the slant: {line:?}");
        // Every mark is outside both shapes: nothing leans in over an edge.
        let inside = |q: Point, (x0, y0, x1, y1): (f64, f64, f64, f64)| q.0 > x0 + 1.0 && q.0 < x1 - 1.0 && q.1 > y0 + 1.0 && q.1 < y1 - 1.0;
        for i in &p.items {
            if let Item::Polyline { pts, .. } = i
                && pts.len() <= 3 && pts.iter().all(|q| q.0 > boxed(a).0 - 60.0)
            {
                assert!(pts.iter().all(|q| !inside(*q, boxed(a)) && !inside(*q, boxed(b))), "a mark is inside a shape: {pts:?}");
            }
        }
        // A link that is already square is not given a turn it does not need.
        let mut flat = Document::on(crate::ontology::View::Ontology);
        let (x, y) = (flat.add(ShapeKind::ObjectType, "Order", 4.0, 4.0), flat.add(ShapeKind::ObjectType, "Product", 44.0, 4.0));
        flat.connect(RelationKind::LinkType, x, y).unwrap();
        assert!(picture(&flat, &o).items.iter().any(|i| matches!(i, Item::Polyline { pts, .. } if pts.len() == 2 && (pts[0].1 - pts[1].1).abs() < 0.01 && (pts[0].0 - pts[1].0).abs() > 100.0)), "a level link is one straight line");
    }

    #[test]
    fn no_shape_s_fill_bleeds_past_its_outline() {
        // Two pixels: a curve is sampled, and its chord is that much inside its arc.
        let bad: Vec<String> = fills_that_stray().into_iter().filter(|(_, d)| *d > 2.0).map(|(n, d)| format!("{n}: {d:.0}px")).collect();
        assert!(bad.is_empty(), "these fills cross open paper, outside their outline:\n{}", bad.join("\n"));
    }

    #[test]
    fn the_diagram_can_set_the_ground_the_grid_colour_a_shadow_and_a_sketched_hand() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, ..Options::default() };
        let mut d = doc();
        d.metadata.page.background = Some(Colour::Hex([250, 240, 230]));
        d.metadata.page.grid_color = Some(Colour::Hex([200, 220, 240]));
        d.metadata.page.shadow = true;
        let p = picture(&d, &o);
        assert_eq!(p.ground, Some([250, 240, 230]));
        assert!(p.items.iter().any(|i| matches!(i, Item::Polyline { color, .. } if *color == [200, 220, 240])), "the grid in its colour");
        assert!(p.items.iter().any(|i| matches!(i, Item::Polygon { fill, .. } if *fill == [170, 170, 170])), "a shade under each box");
        assert!(p.items.iter().any(|i| matches!(i, Item::Polygon { fill, .. } if *fill == PAPER)), "the box itself still white");
        d.metadata.page.sketch = true;
        let sketched = picture(&d, &o);
        let pieces = |p: &Picture| p.items.iter().filter(|i| matches!(i, Item::Polyline { .. })).count();
        assert!(pieces(&sketched) > pieces(&p), "a sketched edge is many short pieces");
        assert_eq!(picture(&d, &o).items, sketched.items, "and the same ones every time");
    }

    /// `cargo test eyeball_the_three_looks -- --ignored`: the looks together, to look at.
    #[test]
    #[ignore]
    fn eyeball_the_three_looks() {
        use crate::ontology::Colour;
        let mut d = Document::default();
        let a = d.add(ShapeKind::Box, "Order service", 2.0, 2.0);
        let b = d.add(ShapeKind::Ellipse, "Customer", 40.0, 2.0);
        let c = d.add(ShapeKind::Cloud, "Payments", 20.0, 12.0);
        d.connect(RelationKind::Link, a, b).unwrap();
        d.connect(RelationKind::Link, a, c).unwrap();
        d.metadata.page.rounded = true;
        d.metadata.page.sketch = true;
        d.metadata.page.shadow = true;
        d.metadata.page.background = Some(Colour::Hex([250, 246, 236]));
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, zoom: 200, ..Options::default() };
        let out = std::env::var("EYEBALL_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let path = std::path::PathBuf::from(out).join("three-looks.png");
        crate::export::write(&d, "looks", &o, &path).unwrap();
        eprintln!("wrote {}", path.display());
    }

    #[test]
    fn a_fill_an_outline_off_a_dotted_line_and_an_opacity_all_reach_the_clean_picture() {
        use crate::model::Fill;
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, ..Options::default() };
        let mut d = Document::default();
        let a = d.add(ShapeKind::Entity, "auto", 2.0, 2.0);
        let b = d.add(ShapeKind::Box, "none", 30.0, 2.0);
        let c = d.add(ShapeKind::Box, "own", 60.0, 2.0);
        d.element_mut(b).unwrap().fill = Fill::None;
        d.element_mut(b).unwrap().outline = false;
        d.element_mut(c).unwrap().fill = Fill::Colour(Colour::Hex([0, 0, 200]));
        d.element_mut(c).unwrap().line = LineStyle::Dotted;
        d.element_mut(c).unwrap().opacity = 50;
        let p = picture(&d, &o);
        let fills: Vec<[u8; 3]> = p.items.iter().filter_map(|i| match i { Item::Polygon { fill, stroke: None, pts } if pts.len() == 4 => Some(*fill), _ => None }).collect();
        assert!(fills.contains(&[255, 230, 204]), "auto on a data shape is its layer's pastel: {fills:?}");
        assert!(fills.contains(&[128, 128, 228]), "a blue at half opacity is half way to paper: {fills:?}");
        assert_eq!(fills.len(), 2, "the fill-less box has no polygon");
        let dotted = p.items.iter().filter(|i| matches!(i, Item::Polyline { dash: Some((on, _)), .. } if *on < 2.0)).count();
        assert_eq!(dotted, 4, "the dotted box's four edges");
        let _ = a;
        let stroked_at_b = p.items.iter().any(|i| matches!(i, Item::Polyline { pts, .. } if pts.iter().any(|q| (q.0 - 300.0).abs() < 1.0 && q.1 > 30.0 && q.1 < 70.0)));
        assert!(!stroked_at_b, "no outline on the box that turned it off");
        let dark = Options { appearance: Appearance::Dark, ..o };
        let p = picture(&d, &dark);
        assert!(p.items.iter().any(|i| matches!(i, Item::Polygon { fill, .. } if *fill == [29, 32, 33])), "on a dark ground auto is the paper, not a pastel");
    }

    /// `cargo test eyeball_the_style_tab -- --ignored`: the eight looks, a fill of none, a
    /// dotted outline, no outline, and a half-solid shape, to look at.
    #[test]
    #[ignore]
    fn eyeball_the_style_tab() {
        use crate::model::Fill;
        use crate::ontology::{Colour, LOOKS};
        let mut d = Document::default();
        for (i, (name, _, _)) in LOOKS.iter().enumerate() {
            let id = d.add(ShapeKind::Box, *name, 2.0 + (i % 4) as f64 * 22.0, 2.0 + (i / 4) as f64 * 7.0);
            d.element_mut(id).unwrap().set_look(name).unwrap();
        }
        let a = d.add(ShapeKind::Service, "auto", 2.0, 17.0);
        let b = d.add(ShapeKind::Box, "none", 24.0, 17.0);
        let c = d.add(ShapeKind::Ellipse, "dotted", 46.0, 17.0);
        let e = d.add(ShapeKind::Box, "no outline", 68.0, 17.0);
        let f = d.add(ShapeKind::Box, "40 %", 2.0, 25.0);
        d.element_mut(b).unwrap().fill = Fill::None;
        d.element_mut(c).unwrap().line = LineStyle::Dotted;
        d.element_mut(e).unwrap().outline = false;
        d.element_mut(e).unwrap().fill = Fill::Colour(Colour::Hex([200, 220, 240]));
        d.element_mut(f).unwrap().opacity = 40;
        d.element_mut(f).unwrap().set_look("red").unwrap();
        d.connect(RelationKind::Link, a, f).unwrap();
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, zoom: 200, ..Options::default() };
        let out = std::env::var("EYEBALL_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let path = std::path::PathBuf::from(out).join("style-tab.png");
        crate::export::write(&d, "style", &o, &path).unwrap();
        eprintln!("wrote {}", path.display());
    }

    /// `cargo test eyeball_the_text_tab -- --ignored`: bold, italic, underline, a colour, a
    /// band, no wrap, a width, padding — and a link's labels — to look at.
    #[test]
    #[ignore]
    fn eyeball_the_text_tab() {
        use crate::model::TextStyle;
        use crate::ontology::Colour;
        let mut d = Document::default();
        let looks: [(&str, TextStyle); 8] = [
            ("bold", TextStyle { bold: true, ..Default::default() }),
            ("italic", TextStyle { italic: true, ..Default::default() }),
            ("underline", TextStyle { underline: true, ..Default::default() }),
            ("all three", TextStyle { bold: true, italic: true, underline: true, ..Default::default() }),
            ("coloured", TextStyle { color: Some(Colour::Hex([180, 40, 40])), bold: true, ..Default::default() }),
            ("a band on a fill", TextStyle { band: true, ..Default::default() }),
            ("no wrap: a label that runs on and on", TextStyle { wrap: false, ..Default::default() }),
            ("padding 2, top left", TextStyle { padding: 2, align: crate::model::Align::Left, valign: crate::model::VAlign::Top, ..Default::default() }),
        ];
        for (i, (label, t)) in looks.into_iter().enumerate() {
            let id = d.add(ShapeKind::Box, label, 2.0 + (i % 4) as f64 * 24.0, 2.0 + (i / 4) as f64 * 8.0);
            let e = d.element_mut(id).unwrap();
            e.text = t;
            if i == 5 {
                e.fill = crate::model::Fill::Colour(Colour::Hex([218, 232, 252]));
            }
        }
        let a = d.add(ShapeKind::Box, "from", 2.0, 20.0);
        let b = d.add(ShapeKind::Box, "to", 74.0, 20.0);
        let r = d.connect(RelationKind::Link, a, b).unwrap();
        let rel = d.relation_mut(r).unwrap();
        rel.label = Some("a banded, bold label at 30 %".into());
        rel.text = TextStyle { bold: true, band: true, color: Some(Colour::Hex([30, 90, 160])), ..Default::default() };
        rel.label_at = Some(30);
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, zoom: 200, ..Options::default() };
        let out = std::env::var("EYEBALL_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let path = std::path::PathBuf::from(out).join("text-tab.png");
        crate::export::write(&d, "text", &o, &path).unwrap();
        eprintln!("wrote {}", path.display());
    }

    #[test]
    fn the_clean_grid_follows_the_diagram_s_style_and_density() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, ..Options::default() };
        let mut d = doc();
        let rules = |p: &Picture| p.items.iter().filter(|i| matches!(i, Item::Polyline { width, .. } if *width == 1.0)).count();
        let dots = |p: &Picture| p.items.iter().filter(|i| matches!(i, Item::Dot { .. })).count();
        let four = picture(&d, &o);
        assert!(rules(&four) > 20 && dots(&four) == 0, "ruled by default");
        d.metadata.page.grid_size = 8;
        let eight = picture(&d, &o);
        assert!(rules(&eight) < rules(&four), "a wider grid is fewer rules");
        d.metadata.page.grid_style = crate::model::GridStyle::Dots;
        let dotted = picture(&d, &o);
        assert!(dots(&dotted) > 10 && rules(&dotted) == 0, "dots: {} / {}", dots(&dotted), rules(&dotted));
    }

    #[test]
    fn a_routed_link_is_one_polyline_through_its_turns_with_its_ends_on_the_last_legs() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: false, ..Options::default() };
        let mut d = Document::default();
        let a = d.add(ShapeKind::Box, "a", 0.0, 0.0);
        let b = d.add(ShapeKind::Box, "b", 40.0, 20.0);
        let r = d.connect(RelationKind::Link, a, b).unwrap();
        let mut look = d.relation(r).unwrap().notation();
        look.route = crate::ontology::Route::Straight;
        d.relation_mut(r).unwrap().style = Some(look);
        let straight = picture(&d, &o);
        let mut look = d.relation(r).unwrap().notation();
        look.route = crate::ontology::Route::Orthogonal;
        d.relation_mut(r).unwrap().style = Some(look);
        let p = picture(&d, &o);
        let legs = |p: &Picture| p.items.iter().filter_map(|i| match i { Item::Polyline { pts, .. } if pts.len() >= 2 => Some(pts.len()), _ => None }).max().unwrap();
        assert_eq!((legs(&straight), legs(&p)), (2, 4), "two points straight, four with two turns");
        let head = |p: &Picture| p.items.iter().find_map(|i| match i { Item::Polygon { pts, fill, stroke: None } if *fill == INK && pts.len() == 4 => Some(pts.clone()), _ => None }).unwrap();
        let (hs, ho) = (head(&straight), head(&p));
        assert_ne!(hs, ho, "the arrowhead points along the last leg, not the chord");
    }

    /// `cargo test eyeball_the_routes -- --ignored`: straight, orthogonal with and without
    /// an elbow, curved, and the three end sizes, to look at.
    #[test]
    #[ignore]
    fn eyeball_the_routes() {
        use crate::ontology::{EndSize, Route};
        let mut d = Document::default();
        let mut pair = |label: &str, y: f64, route: Route, elbow: Option<i64>, size: EndSize| {
            let a = d.add(ShapeKind::Box, label, 2.0, y);
            let b = d.add(ShapeKind::Ellipse, "", 60.0, y + 8.0);
            let r = d.connect(RelationKind::Link, a, b).unwrap();
            let rel = d.relation_mut(r).unwrap();
            let mut n = rel.notation();
            n.route = route;
            n.end_size = size;
            n.tail = crate::ontology::End::Circle;
            rel.style = Some(n);
            rel.elbow = elbow;
            rel.label = Some(label.to_string());
        };
        pair("straight", 2.0, Route::Straight, None, EndSize::Normal);
        pair("orthogonal", 20.0, Route::Orthogonal, None, EndSize::Small);
        pair("elbow at 8", 38.0, Route::Orthogonal, Some(8), EndSize::Large);
        pair("curved", 56.0, Route::Curved, None, EndSize::Normal);
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, zoom: 150, ..Options::default() };
        let out = std::env::var("EYEBALL_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let path = std::path::PathBuf::from(out).join("routes.png");
        crate::export::write(&d, "routes", &o, &path).unwrap();
        eprintln!("wrote {}", path.display());
    }

    /// `cargo test eyeball_the_ontology -- --ignored`: an ontology diagram on paper.
    #[test]
    #[ignore]
    fn eyeball_the_ontology() {
        use crate::model::{BaseType, Property, Status};
        use crate::ontology::View;
        let mut d = Document::default();
        d.metadata.view = View::Ontology;
        let airport = d.add(ShapeKind::ObjectType, "Airport", 2.0, 2.0);
        let flight = d.add(ShapeKind::ObjectType, "Flight", 40.0, 2.0);
        let place = d.add(ShapeKind::Interface, "Place", 2.0, 16.0);
        let delay = d.add(ShapeKind::ActionType, "Delay flight", 40.0, 16.0);
        let func = d.add(ShapeKind::Function, "estimateDelay", 78.0, 16.0);
        let row = |name: &str, ty: BaseType| { let mut p = Property::new(name); p.base_type = ty; p };
        let e = d.element_mut(airport).unwrap();
        let mut code = row("code", BaseType::String);
        code.primary_key = true;
        let mut name = row("name", BaseType::String);
        name.title = true;
        name.value_type = Some("Name".into());
        let mut email = row("email", BaseType::String);
        email.shared = true;
        e.properties = vec![code, name, row("location", BaseType::Geopoint), email];
        let e = d.element_mut(flight).unwrap();
        let mut id = row("id", BaseType::String);
        id.primary_key = true;
        let mut dep = row("departs", BaseType::Timestamp);
        dep.title = true;
        e.properties = vec![id, dep, row("delayed", BaseType::Boolean)];
        e.status = Status::Experimental;
        let e = d.element_mut(place).unwrap();
        e.properties = vec![row("location", BaseType::Geopoint)];
        let e = d.element_mut(delay).unwrap();
        let mut m = row("minutes", BaseType::Integer);
        m.required = true;
        e.properties = vec![row("flight", BaseType::ObjectReference), m];
        let l = d.connect(RelationKind::LinkType, airport, flight).unwrap();
        let r = d.relation_mut(l).unwrap();
        r.label = Some("departures".into());
        r.tail_label = Some("origin".into());
        r.head_label = Some("departures".into());
        d.connect(RelationKind::Implements, airport, place).unwrap();
        d.connect(RelationKind::Modifies, delay, flight).unwrap();
        d.connect(RelationKind::Calls, delay, func).unwrap();
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, grid: true, zoom: 150, ..Options::default() };
        let out = std::env::var("EYEBALL_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let path = std::path::PathBuf::from(out).join("ontology.png");
        crate::export::write(&d, "ontology", &o, &path).unwrap();
        std::fs::write(std::path::PathBuf::from(std::env::var("EYEBALL_DIR").unwrap_or_default()).join("ontology.md"), crate::ontology::doc::markdown(&d, &[])).ok();
        eprintln!("wrote {}", path.display());
    }

    #[test]
    fn the_hull_of_a_square_is_its_four_corners_and_a_cloud_shows_only_its_outline() {
        let hull = convex_hull(vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (5.0, 5.0), (2.0, 3.0)]);
        assert_eq!(hull.len(), 4);
        assert!(inside_polygon((5.0, 5.0), &hull) && !inside_polygon((20.0, 5.0), &hull));
        let mut d = Document::default();
        d.add(ShapeKind::Cloud, "net", 2.0, 2.0);
        let o = Options::preview();
        let p = picture(&d, &o);
        let strokes = p.items.iter().filter(|i| matches!(i, Item::Polyline { pts, .. } if pts.len() > 2)).count();
        assert!(strokes >= 5, "the outline is several arcs: {strokes}");
        let full: Vec<usize> = p.items.iter().filter_map(|i| match i { Item::Polyline { pts, .. } => Some(pts.len()), _ => None }).collect();
        // A bump is 32 sampled points walked six steps each: an arc of all of them is a whole bump.
        assert!(full.iter().all(|n| *n < 32 * 6), "no bump is stroked whole: {full:?}");
        // And none of what is stroked lies inside another bump — the outline is the outside.
        let fills: Vec<&Vec<Point>> = p.items.iter().filter_map(|i| match i { Item::Polygon { pts, stroke: None, .. } if pts.len() > 20 => Some(pts), _ => None }).collect();
        assert_eq!(fills.len(), 8, "a fill a bump");
        for i in &p.items {
            if let Item::Polyline { pts, .. } = i {
                assert!(pts.iter().all(|q| fills.iter().filter(|f| inside_polygon(*q, f)).count() <= 1), "an arc runs under a neighbour: a point of it is inside its own bump at most");
            }
        }
    }

    #[test]
    fn a_polygon_fill_covers_its_inside_and_not_its_outside() {
        let mut img = RgbaImage::from_pixel(20, 20, Rgba([255, 255, 255, 255]));
        polygon(&mut img, &[(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)], [0, 0, 0]);
        assert_eq!(img.get_pixel(10, 10).0, [0, 0, 0, 255]);
        assert_eq!(img.get_pixel(2, 2).0, [255, 255, 255, 255]);
    }

    #[test]
    fn a_security_group_s_rule_with_no_caller_is_written_under_its_name_and_cut_to_the_box() {
        use crate::ontology::ShapeKind::{Account, Database, SecurityGroup};
        let mut d = Document::on(crate::ontology::View::Infrastructure);
        let said = |d: &Document| -> Vec<String> { picture(d, &Options::default()).items.iter().filter_map(|i| match i { Item::Text { text, .. } if text.starts_with("admits") => Some(text.clone()), _ => None }).collect() };
        let db = d.add(Database, "orders", 6.0, 6.0);
        let group = d.add(SecurityGroup, "db access", 2.0, 1.0);
        (d.element_mut(group).unwrap().w, d.element_mut(group).unwrap().h) = (60.0, 14.0);
        assert!(said(&d).is_empty(), "a group with no such rule writes nothing");
        d.element_mut(group).unwrap().set_fact("admits", "tcp 3306 from the group default");
        assert_eq!(said(&d), ["admits tcp 3306 from the group default"]);
        // Under the name, inside the box, in the small lettering the kind's tag is in.
        let p = picture(&d, &Options::default());
        let at = |t: &str| p.items.iter().find_map(|i| match i { Item::Text { text, x, y, size, .. } if text == t => Some((*x, *y, *size)), _ => None }).unwrap_or_else(|| panic!("no {t}"));
        let (name, rule) = (at("db access"), at("admits tcp 3306 from the group default"));
        assert!(rule.1 > name.1 && (rule.0 - name.0).abs() < 1.0 && rule.2 < name.2, "{name:?} / {rule:?}");
        // A box too narrow for it has as much as fits, and says it was cut.
        d.element_mut(group).unwrap().w = 26.0;
        let cut = said(&d);
        assert!(cut.len() == 1 && cut[0].ends_with('…') && cut[0].chars().count() < "admits tcp 3306 from the group default".chars().count(), "{cut:?}");
        // The fact is a security group's: the same words on another box, or on a thing, are not written.
        let account = d.add(Account, "prod", 80.0, 1.0);
        d.element_mut(account).unwrap().facts.insert("admits".into(), "anything".into());
        d.element_mut(db).unwrap().facts.insert("admits".into(), "anything".into());
        assert_eq!(said(&d).len(), 1);
    }

    /// The screen rounds a label and its line each to a row; the picture has no rows to
    /// round to and set a label by its offset alone, so one dragged onto its line on the
    /// screen was under it here.
    #[test]
    fn a_label_dragged_onto_its_line_on_the_screen_is_on_it_in_the_picture() {
        let o = Options { style: crate::export::Style::Clean, appearance: Appearance::Light, ..Options::default() };
        let mut d = doc();
        d.relations[0].label = Some("joined".into());
        let centre_of = |d: &Document| {
            let p = picture(d, &o);
            // Where the line is drawn: its own height on the diagram, from the picture's top.
            let line = (d.label_point(&d.relations[0], Node::Centre).unwrap().1 - d.relations[0].offset_at(Node::Centre).1 - crate::export::frame_of(d, o.border).1) * CELL_H * o.scale();
            assert!(p.items.iter().any(|i| matches!(i, Item::Polyline { pts, .. } if pts.iter().all(|q| (q.1 - line).abs() < 1e-9))), "the line is drawn there");
            let words = p.items.iter().find_map(|i| match i { Item::Text { text, y, size, .. } if text == "joined" => Some(*y + CELL_H * (*size / 16.0) / 2.0), _ => None }).expect("its label");
            (words - line) / (CELL_H * o.scale())
        };
        let on = d.label_point(&d.relations[0], Node::Centre).unwrap().1;
        // Where it is put with nothing dragged: over the line, by as many rows as on the screen.
        assert_eq!(centre_of(&d), crate::ui::canvas::line_label_rows(on, 0.0));
        assert!(centre_of(&d) < 0.0, "over the line");
        // Dragged down until the screen writes it on the line's own row: on the line.
        let down = (0..4).map(f64::from).find(|dy| crate::ui::canvas::line_label_rows(on, *dy) == 0.0).expect("some whole number of rows puts it on the line");
        d.relations[0].offsets[Node::Centre.index()] = (0.0, down);
        assert!(centre_of(&d).abs() < 1e-9, "on the line: {} rows off", centre_of(&d));
    }
}
