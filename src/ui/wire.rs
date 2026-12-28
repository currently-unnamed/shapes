//! The wireframe ink — the diagram in box-drawing line art instead of braille.
//!
//! Braille is fine up close and poor at a distance: a line is a string of pinpricks with the
//! ground showing through, and a screenshare turns it to haze. This ink draws with the
//! characters every terminal synthesises itself — `─│┌┐└┘`, the arc corners `╭╮╰╯`, the
//! diagonals `╱╲`, heavy and double and dashed — so a line is a line.
//!
//! It does not rasterise curves. Each cell holds *connectivity* — which of its eight
//! neighbours it is joined to, and how heavily — and a resolver turns that into the one
//! character with those arms. Shapes and lines MERGE into the same cells, so a line that
//! ends on a box edge becomes a tee and two lines crossing become a cross: the diagram looks
//! drawn rather than pasted. Every shape is a stencil: a function of its box that lays cells,
//! exact and the same every frame — an outline walked edge by edge loses its vertices and
//! turns its slopes into staircases.
//!
//! Some terminals draw fifteen characters more, which step a line from one row to the next
//! with no elbow: that is the `rich` tier of [`Glyphs`], and [`Grid::lattice`] is its walker.

use super::canvas::Scene;
use super::theme;
use crate::model::Element;
use crate::ontology::{End, LineStyle, Shape};
use crate::shapes::{self, Point};
use ratatui::prelude::*;
use std::sync::atomic::{AtomicU8, Ordering};

/// Which ink the screen draws with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Braille,
    Lines,
}

impl Ink {
    pub fn name(self) -> &'static str {
        match self {
            Ink::Braille => "braille",
            Ink::Lines => "lines",
        }
    }

    pub fn parse(s: &str) -> Option<Ink> {
        match s.trim().to_ascii_lowercase().as_str() {
            "braille" | "b" | "dots" => Some(Ink::Braille),
            "lines" | "l" | "wire" | "wireframe" | "box" => Some(Ink::Lines),
            _ => None,
        }
    }
}

static INK: AtomicU8 = AtomicU8::new(1);

pub fn ink() -> Ink {
    if INK.load(Ordering::Relaxed) == 0 { Ink::Braille } else { Ink::Lines }
}

pub fn set_ink(i: Ink) {
    INK.store(if i == Ink::Braille { 0 } else { 1 }, Ordering::Relaxed);
}

/// Which characters the ink may reach for.
///
/// `Basic` is box drawing and the handful of technical and geometric glyphs every monospace
/// font has — what every terminal draws. `Rich` adds the fifteen *light diagonal segments* of
/// Symbols for Legacy Computing (U+1FBA0–1FBAE), which join the midpoints of a cell's edges:
/// the one thing box drawing cannot do is step a line from one row to the next without an
/// elbow, and these do exactly that. Only some terminals draw them (the ones that synthesise
/// the block themselves), so the tier is the terminal's to say and the reader's to overrule,
/// never the default.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyphs {
    Basic,
    Rich,
}

/// Who said which tier: `:debug` names it, since "why is my line a staircase" is answered by
/// where the setting came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Said {
    Default,
    Terminal,
    Config,
    Command,
}

impl Said {
    pub fn name(self) -> &'static str {
        match self {
            Said::Default => "the default",
            Said::Terminal => "the terminal",
            Said::Config => "the config file",
            Said::Command => ":glyphs",
        }
    }
}

impl Glyphs {
    pub fn name(self) -> &'static str {
        match self {
            Glyphs::Basic => "basic",
            Glyphs::Rich => "rich",
        }
    }

    pub fn parse(s: &str) -> Option<Glyphs> {
        match s.trim().to_ascii_lowercase().as_str() {
            "basic" | "b" | "plain" => Some(Glyphs::Basic),
            "rich" | "r" => Some(Glyphs::Rich),
            _ => None,
        }
    }

    /// What the terminal is known to draw, from its environment: `var` is the environment,
    /// passed in so that a test can be one. Rich only for the terminals that draw the block
    /// themselves rather than trusting the font — Ghostty, kitty, WezTerm, and the VTE
    /// family — and basic for everything not recognised: a missing glyph is a hole in a
    /// line, and a staircase is only a staircase.
    pub fn detect(var: impl Fn(&str) -> Option<String>) -> Glyphs {
        let has = |k: &str| var(k).is_some_and(|v| !v.is_empty());
        let program = var("TERM_PROGRAM").unwrap_or_default().to_ascii_lowercase();
        let term = var("TERM").unwrap_or_default().to_ascii_lowercase();
        let known = ["ghostty", "wezterm", "kitty"];
        if known.iter().any(|k| program.contains(k) || term.contains(k)) || has("KITTY_WINDOW_ID") || has("GHOSTTY_RESOURCES_DIR") || has("VTE_VERSION") {
            Glyphs::Rich
        } else {
            Glyphs::Basic
        }
    }
}

static GLYPHS: AtomicU8 = AtomicU8::new(0);
static GLYPHS_SAID: AtomicU8 = AtomicU8::new(0);

pub fn glyphs() -> Glyphs {
    if GLYPHS.load(Ordering::Relaxed) == 1 { Glyphs::Rich } else { Glyphs::Basic }
}

pub fn glyphs_said() -> Said {
    match GLYPHS_SAID.load(Ordering::Relaxed) {
        1 => Said::Terminal,
        2 => Said::Config,
        3 => Said::Command,
        _ => Said::Default,
    }
}

pub fn set_glyphs(g: Glyphs, said: Said) {
    GLYPHS.store(if g == Glyphs::Rich { 1 } else { 0 }, Ordering::Relaxed);
    GLYPHS_SAID.store(said as u8, Ordering::Relaxed);
}

/// The tier to start with: what the config file says, or — when it says nothing, or `auto` —
/// what the terminal is known to draw.
pub fn choose_glyphs(config: Option<&str>, var: impl Fn(&str) -> Option<String>) -> (Glyphs, Said) {
    match config.and_then(Glyphs::parse) {
        Some(g) => (g, Said::Config),
        None => match Glyphs::detect(var) {
            Glyphs::Rich => (Glyphs::Rich, Said::Terminal),
            Glyphs::Basic => (Glyphs::Basic, Said::Default),
        },
    }
}

/// A cell's half-diagonals, one bit each: the stroke from the middle of one edge to the
/// middle of the next. Named by the corner the stroke cuts off.
const H_NW: u8 = 1;
const H_NE: u8 = 2;
const H_SW: u8 = 4;
const H_SE: u8 = 8;

/// The character for every set of half-diagonals: U+1FBA0–1FBAE are exactly the fifteen
/// non-empty sets of four strokes, as box drawing is exactly the sets of four arms.
const HALVES: [char; 16] = [
    ' ', '\u{1FBA0}', '\u{1FBA1}', '\u{1FBA7}', '\u{1FBA2}', '\u{1FBA4}', '\u{1FBA9}', '\u{1FBAD}',
    '\u{1FBA3}', '\u{1FBA8}', '\u{1FBA5}', '\u{1FBAC}', '\u{1FBA6}', '\u{1FBAB}', '\u{1FBAA}', '\u{1FBAE}',
];

/// How an arm of a cell is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, PartialOrd, Ord)]
pub enum Weight {
    #[default]
    None,
    Dotted,
    Dashed,
    Light,
    Heavy,
    Double,
}

impl Weight {
    fn of(line: LineStyle, stroke: u8) -> Weight {
        match (line, stroke) {
            (LineStyle::Dotted, _) => Weight::Dotted,
            (LineStyle::Dashed, _) => Weight::Dashed,
            (_, 1) => Weight::Light,
            (_, 2) => Weight::Heavy,
            _ => Weight::Double,
        }
    }

    /// The family a junction is drawn in: a dashed arm joins as a light one.
    fn family(self) -> Weight {
        match self {
            Weight::None => Weight::None,
            Weight::Dotted | Weight::Dashed | Weight::Light => Weight::Light,
            Weight::Heavy => Weight::Heavy,
            Weight::Double => Weight::Double,
        }
    }
}

/// One cell's connectivity: four straight arms, four diagonals, and what it is besides.
#[derive(Clone, Copy, Default, Debug)]
pub struct Cell {
    pub n: Weight,
    pub e: Weight,
    pub s: Weight,
    pub w: Weight,
    pub ne: bool,
    pub nw: bool,
    pub se: bool,
    pub sw: bool,
    /// The half-diagonals (`H_NW` …), set only by the rich walkers. A cell with a straight
    /// arm as well draws the arm: there is no glyph with both, and a junction left whole
    /// with a step missing reads better than a step with a line cut through.
    pub half: u8,
    /// A two-arm corner drawn as an arc.
    pub round: bool,
    /// A character laid down whole — an arrowhead, a mark — which wins over the arms.
    pub fixed: Option<char>,
    pub colour: Option<Color>,
}

impl Cell {
    /// The character with these arms, if the terminal has one.
    pub fn glyph(&self) -> Option<char> {
        if let Some(c) = self.fixed {
            return Some(c);
        }
        let straight = [self.n, self.e, self.s, self.w].iter().filter(|w| **w != Weight::None).count();
        if straight == 0 && self.half != 0 {
            return Some(HALVES[self.half as usize & 15]);
        }
        if straight == 0 {
            return match (self.ne || self.sw, self.nw || self.se) {
                (true, true) => Some('╳'),
                (true, false) => Some('╱'),
                (false, true) => Some('╲'),
                (false, false) => None,
            };
        }
        // A run in one style keeps its style; a junction takes its heaviest family.
        let (n, e, s, w) = (self.n != Weight::None, self.e != Weight::None, self.s != Weight::None, self.w != Weight::None);
        if !n && !s && (e || w) {
            let style = self.e.max(self.w);
            return Some(match style {
                Weight::Dotted => '┈',
                Weight::Dashed => '╌',
                Weight::Heavy => '━',
                Weight::Double => '═',
                _ => '─',
            });
        }
        if !e && !w && (n || s) {
            let style = self.n.max(self.s);
            return Some(match style {
                Weight::Dotted => '┊',
                Weight::Dashed => '╎',
                Weight::Heavy => '┃',
                Weight::Double => '║',
                _ => '│',
            });
        }
        let fam = [self.n, self.e, self.s, self.w].iter().map(|w| w.family()).max().unwrap_or(Weight::Light);
        let key = (n, e, s, w);
        let light = match key {
            (false, true, true, false) => if self.round { '╭' } else { '┌' },
            (false, false, true, true) => if self.round { '╮' } else { '┐' },
            (true, true, false, false) => if self.round { '╰' } else { '└' },
            (true, false, false, true) => if self.round { '╯' } else { '┘' },
            (true, true, true, false) => '├',
            (true, false, true, true) => '┤',
            (false, true, true, true) => '┬',
            (true, true, false, true) => '┴',
            _ => '┼',
        };
        Some(match fam {
            Weight::Heavy => match light {
                '┌' | '╭' => '┏',
                '┐' | '╮' => '┓',
                '└' | '╰' => '┗',
                '┘' | '╯' => '┛',
                '├' => '┣',
                '┤' => '┫',
                '┬' => '┳',
                '┴' => '┻',
                _ => '╋',
            },
            Weight::Double => match light {
                '┌' | '╭' => '╔',
                '┐' | '╮' => '╗',
                '└' | '╰' => '╚',
                '┘' | '╯' => '╝',
                '├' => '╠',
                '┤' => '╣',
                '┬' => '╦',
                '┴' => '╩',
                _ => '╬',
            },
            _ => light,
        })
    }
}

/// The grid of cells the ink draws into, in world coordinates offset by the camera.
pub struct Grid {
    cells: Vec<Cell>,
    width: usize,
    height: usize,
    ox: i64,
    oy: i64,
    /// Whether the walkers may reach for the glyphs only some terminals draw.
    pub rich: bool,
}

impl Grid {
    pub fn new(width: u16, height: u16, camera: (f64, f64)) -> Grid {
        Grid { cells: vec![Cell::default(); width as usize * height as usize], width: width as usize, height: height as usize, ox: camera.0 as i64, oy: camera.1 as i64, rich: false }
    }

    fn at(&mut self, wx: i64, wy: i64) -> Option<&mut Cell> {
        let (x, y) = (wx - self.ox, wy - self.oy);
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return None;
        }
        Some(&mut self.cells[y as usize * self.width + x as usize])
    }

    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.width + x]
    }

    fn arm(&mut self, wx: i64, wy: i64, dir: char, w: Weight, c: Color) {
        if let Some(cell) = self.at(wx, wy) {
            let slot = match dir {
                'n' => &mut cell.n,
                'e' => &mut cell.e,
                's' => &mut cell.s,
                _ => &mut cell.w,
            };
            *slot = (*slot).max(w);
            cell.colour = Some(c);
        }
    }

    /// A horizontal run from `x0` to `x1` inclusive: every cell gets both arms, the ends one.
    pub fn hline(&mut self, x0: i64, x1: i64, y: i64, w: Weight, c: Color) {
        let (a, b) = (x0.min(x1), x0.max(x1));
        for x in a..=b {
            if x > a {
                self.arm(x, y, 'w', w, c);
            }
            if x < b {
                self.arm(x, y, 'e', w, c);
            }
            if a == b {
                self.arm(x, y, 'e', w, c);
            }
        }
    }

    pub fn vline(&mut self, x: i64, y0: i64, y1: i64, w: Weight, c: Color) {
        let (a, b) = (y0.min(y1), y0.max(y1));
        for y in a..=b {
            if y > a {
                self.arm(x, y, 'n', w, c);
            }
            if y < b {
                self.arm(x, y, 's', w, c);
            }
            if a == b {
                self.arm(x, y, 's', w, c);
            }
        }
    }

    /// A cell on a diagonal, running up-right (`╱`) or down-right (`╲`). A cell keeps the
    /// first diagonal it was given: two edges meeting at a vertex share the cell rather than
    /// crossing in it.
    pub fn diag(&mut self, x: i64, y: i64, up_right: bool, c: Color) {
        if let Some(cell) = self.at(x, y) {
            if cell.ne || cell.nw {
                return;
            }
            if up_right {
                cell.ne = true;
                cell.sw = true;
            } else {
                cell.nw = true;
                cell.se = true;
            }
            cell.colour = Some(c);
        }
    }

    /// A diagonal laid by a stencil, which knows what the cell is: it replaces what was there.
    fn slash(&mut self, x: i64, y: i64, up_right: bool, c: Color) {
        if let Some(cell) = self.at(x, y) {
            (cell.ne, cell.sw, cell.nw, cell.se) = (up_right, up_right, !up_right, !up_right);
            cell.colour = Some(c);
        }
    }

    fn half(&mut self, x: i64, y: i64, bits: u8, c: Color) {
        if let Some(cell) = self.at(x, y) {
            cell.half |= bits;
            cell.colour = Some(c);
        }
    }

    pub fn round(&mut self, x: i64, y: i64) {
        if let Some(cell) = self.at(x, y) {
            cell.round = true;
        }
    }

    pub fn fixed(&mut self, x: i64, y: i64, ch: char, c: Color) {
        if let Some(cell) = self.at(x, y) {
            cell.fixed = Some(ch);
            cell.colour = Some(c);
        }
    }

    /// A rectangle's four edges, with the corners rounded or not.
    #[allow(clippy::too_many_arguments)]
    pub fn rect(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, round: bool, c: Color) {
        self.hline(x, r, y, w, c);
        self.hline(x, r, b, w, c);
        self.vline(x, y, b, w, c);
        self.vline(r, y, b, w, c);
        if round {
            for (px, py) in [(x, y), (r, y), (x, b), (r, b)] {
                self.round(px, py);
            }
        }
    }

    /// A straight segment between two cells, each cell in the glyph its slope asks for: a
    /// run for the flat, a post for the steep, a diagonal between.
    pub fn segment(&mut self, a: (i64, i64), b: (i64, i64), w: Weight, c: Color) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if dy == 0 {
            return self.hline(a.0, b.0, a.1, w, c);
        }
        if dx == 0 {
            return self.vline(a.0, a.1, b.1, w, c);
        }
        // The rich tier walks every slope but the cell's own diagonal on the half-cell
        // lattice. Light lines only: the block has no heavy or double segment, and a heavy
        // line with light steps is two lines.
        if self.rich && matches!(w, Weight::Light | Weight::Dashed | Weight::Dotted) && dx.abs() != dy.abs() {
            return self.lattice((2 * a.0 + 1, 2 * a.1 + 1), (2 * b.0 + 1, 2 * b.1 + 1), w, c);
        }
        // Slope as the eye sees it: a cell is twice as tall as it is wide.
        let steep = (dy.abs() * 2) as f64 / dx.abs() as f64;
        if steep < 0.5 {
            // Mostly flat: runs, stepping a row where the line crosses one.
            let steps = dy.abs();
            let mut x = a.0;
            let sy = dy.signum();
            for i in 0..=steps {
                let nx = a.0 + dx * (i + 1) / (steps + 1);
                let y = a.1 + sy * i;
                let end = if i == steps { b.0 } else { nx };
                self.hline(x, end, y, w, c);
                if i < steps {
                    // The step: a rounded elbow down or up onto the next run.
                    self.vline(end, y, y + sy, w, c);
                    self.round(end, y);
                    self.round(end, y + sy);
                }
                x = end;
            }
            return;
        }
        if steep > 4.0 {
            let steps = dx.abs();
            let mut y = a.1;
            let sx = dx.signum();
            for i in 0..=steps {
                let ny = a.1 + dy * (i + 1) / (steps + 1);
                let x = a.0 + sx * i;
                let end = if i == steps { b.1 } else { ny };
                self.vline(x, y, end, w, c);
                if i < steps {
                    self.hline(x, x + sx, end, w, c);
                    self.round(x, end);
                    self.round(x + sx, end);
                }
                y = end;
            }
            return;
        }
        // Diagonal: walked left to right, each row given its share of the columns. A rising
        // line enters a row at its bottom-left, so the `╱` is that row's first cell and the
        // run follows it; a falling line enters at the top-left, so the run comes first and
        // the `╲` is the row's last cell.
        let (a, b) = if dx < 0 { (b, a) } else { (a, b) };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let rising = dy < 0;
        let rows = dy.abs() + 1;
        for i in 0..rows {
            let y = a.1 + dy.signum() * i;
            let xa = a.0 + (dx + 1) * i / rows;
            let xb = a.0 + (dx + 1) * (i + 1) / rows - 1;
            if rising {
                self.diag(xa, y, true, c);
                if xb > xa {
                    self.hline(xa + 1, xb, y, w, c);
                }
            } else {
                if xb > xa {
                    self.hline(xa, xb - 1, y, w, c);
                }
                self.diag(xb, y, false, c);
            }
        }
    }

    /// A line on the half-cell lattice, between two points in DOUBLED coordinates: a cell
    /// `(cx, cy)` has its centre at `(2cx+1, 2cy+1)`, the middles of its left and right edges
    /// at `(2cx, 2cy+1)` and `(2cx+2, 2cy+1)`, and of its top and bottom at `(2cx+1, 2cy)`
    /// and `(2cx+1, 2cy+2)`.
    ///
    /// The line is taken through the middle of the bottom edge of one cell in every row it
    /// passes — a *crossing* — and each stretch between two crossings is a half-diagonal out
    /// of the first cell, a run, and a half-diagonal into the last: so a run in one row and
    /// the run in the next are joined by two strokes in one column, and the line reads as one
    /// line at any slope. Where two crossings are in one column the stretch is a post.
    ///
    /// This is the rich tier's only walker. The basic tier cannot do it: box drawing has no
    /// stroke that leaves a cell through the middle of its floor at a slant.
    fn lattice(&mut self, p: (i64, i64), q: (i64, i64), w: Weight, c: Color) {
        let (p, q) = if p.1 <= q.1 { (p, q) } else { (q, p) };
        // Along a row's floor there is nothing to draw with.
        if p.1 == q.1 && p.1 % 2 == 0 {
            return;
        }
        let mut nodes = vec![p];
        let mut y = if p.1 % 2 == 0 { p.1 + 2 } else { p.1 + 1 };
        while y < q.1 {
            let t = (y - p.1) as f64 / (q.1 - p.1) as f64;
            // How far across by this row, snapped to the middle of a cell — measured from
            // where the line starts and a tie going to the nearer cell, so that a line and
            // its mirror image snap alike and a shape drawn from both is symmetric.
            let across = t * (q.0 - p.0).abs() as f64;
            let nearer = |v: f64| ((v - 0.5).ceil() as i64).max(0);
            let moved = if p.0.rem_euclid(2) == 1 { 2 * nearer(across / 2.0) } else { 2 * nearer((across - 1.0) / 2.0) + 1 };
            nodes.push((p.0 + (q.0 - p.0).signum() * moved, y));
            y += 2;
        }
        nodes.push(q);
        for pair in nodes.windows(2) {
            self.stretch(pair[0], pair[1], w, c);
        }
    }

    /// One stretch of a lattice line, within one row of cells.
    fn stretch(&mut self, a: (i64, i64), b: (i64, i64), w: Weight, c: Color) {
        let row = (a.1 + b.1).div_euclid(4);
        let crossing = |n: (i64, i64)| n.1 % 2 == 0;
        let centre = |n: (i64, i64)| n.0.rem_euclid(2) == 1 && n.1 % 2 != 0;
        let col = |n: (i64, i64)| (n.0 - 1).div_euclid(2);
        let top = |n: (i64, i64)| n.1 == 2 * row;
        let (l, r) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        if l.0 == r.0 {
            // One column: a post between two crossings, half of one from a centre.
            for n in [l, r] {
                if crossing(n) {
                    self.arm(col(n), row, if top(n) { 'n' } else { 's' }, w, c);
                }
            }
            return;
        }
        // What each end is in its own cell, and where the run between them starts and stops.
        let from = if crossing(l) {
            self.half(col(l), row, if top(l) { H_NE } else { H_SE }, c);
            col(l) + 1
        } else if centre(l) {
            self.arm(col(l), row, 'e', w, c);
            col(l) + 1
        } else {
            l.0.div_euclid(2)
        };
        let to = if crossing(r) {
            self.half(col(r), row, if top(r) { H_NW } else { H_SW }, c);
            col(r) - 1
        } else if centre(r) {
            self.arm(col(r), row, 'w', w, c);
            col(r) - 1
        } else {
            r.0.div_euclid(2) - 1
        };
        for x in from..=to {
            self.arm(x, row, 'e', w, c);
            self.arm(x, row, 'w', w, c);
        }
    }

    /// A slanted side, a slash a row: from `top` down to `bot`, moving at most a column a
    /// row. A side steeper than the cell's diagonal stacks slashes in one column, which reads
    /// as steep; it never turns into elbows, which read as a staircase.
    fn lean(&mut self, top: (i64, i64), bot: (i64, i64), c: Color) {
        let rows = bot.1 - top.1 + 1;
        let cols = (bot.0 - top.0).abs() + 1;
        let dir = (bot.0 - top.0).signum();
        for i in 0..rows {
            self.slash(top.0 + dir * (cols * i / rows), top.1 + i, dir < 0, c);
        }
    }

    /// A point on a shape's left side, `n` columns deep: slashes in from the top and from the
    /// bottom, and posts down the rows between when the shape is taller than the point.
    fn point_left(&mut self, x: i64, y: i64, b: i64, n: i64, w: Weight, c: Color) {
        for i in 0..n {
            self.slash(x + n - 1 - i, y + i, true, c);
            self.slash(x + n - 1 - i, b - i, false, c);
        }
        if y + n <= b - n {
            self.vline(x, y + n, b - n, w, c);
        }
    }

    fn point_right(&mut self, r: i64, y: i64, b: i64, n: i64, w: Weight, c: Color) {
        for i in 0..n {
            self.slash(r - n + 1 + i, y + i, false, c);
            self.slash(r - n + 1 + i, b - i, true, c);
        }
        if y + n <= b - n {
            self.vline(r, y + n, b - n, w, c);
        }
    }

    /// Two slanted sides spreading from an apex: `rows` rows of them, from the row `apex`
    /// toward `dir` (down for a roof, up for a foot), reaching the box's full width `n` rows
    /// from the apex. Each row is a slash at either side, with a run reaching back toward the
    /// slash of the row before where the side moves more than a column.
    ///
    /// The apex is centred whatever the width: two slashes where the box is an even number of
    /// cells across, and a slash, a run and a slash where it is odd and has a middle cell.
    #[allow(clippy::too_many_arguments)]
    fn roof(&mut self, x: i64, r: i64, apex: i64, dir: i64, n: i64, rows: i64, w: Weight, c: Color) {
        let (al, ar) = centre_pair(x, r);
        if ar > al + 1 {
            self.hline(al + 1, al + 1, apex, w, c);
        }
        let widest = al - x;
        let mut before: Option<i64> = None;
        for i in 0..rows {
            let row = apex + dir * i;
            let s = if n == 0 { widest } else { (i * widest + n / 2) / n };
            let (l, rr) = (al - s, ar + s);
            self.slash(l, row, dir > 0, c);
            self.slash(rr, row, dir < 0, c);
            match before {
                Some(ps) if s > ps + 1 => {
                    self.hline(l + 1, al - ps - 1, row, w, c);
                    self.hline(ar + ps + 1, rr - 1, row, w, c);
                }
                None if s > 0 => self.hline(l + 1, rr - 1, row, w, c),
                _ => {}
            }
            before = Some(s);
        }
    }

    /// The rich apex: a caret (or a V, for a foot) in the middle cell, or — where there is no
    /// middle cell — the two strokes that meet on the line between the middle two. Returns
    /// the lattice points its two sides go on from.
    fn apex(&mut self, x: i64, r: i64, row: i64, dir: i64, c: Color) -> ((i64, i64), (i64, i64)) {
        let (al, ar) = centre_pair(x, r);
        if ar > al + 1 {
            let cx = al + 1;
            self.half(cx, row, if dir > 0 { H_NW | H_NE } else { H_SW | H_SE }, c);
            return ((2 * cx, 2 * row + 1), (2 * cx + 2, 2 * row + 1));
        }
        let floor = if dir > 0 { 2 * row + 2 } else { 2 * row };
        self.half(al, row, if dir > 0 { H_SE } else { H_NE }, c);
        self.half(ar, row, if dir > 0 { H_SW } else { H_NW }, c);
        ((2 * al + 1, floor), (2 * ar + 1, floor))
    }

    /// Whether this stencil is drawn on the lattice: the rich tier, a light line, and a box
    /// with room for it.
    fn on_lattice(&self, w: Weight) -> bool {
        self.rich && w.family() == Weight::Light
    }

    /// A diamond: two roofs, one on its head. In the rich tier its four sides are lattice
    /// lines, so a wide flat diamond has sides at its own slope rather than runs and slashes.
    pub fn diamond(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let h = b - y;
        if h < 2 || r - x < 4 {
            return self.rect(x, y, r, b, w, false, c);
        }
        let middle = h % 2 == 0;
        let (al, ar) = centre_pair(x, r);
        // Three rows and no middle cell: the apex and the side points would share a row's
        // floor, which the lattice cannot draw along.
        if self.on_lattice(w) && !(h == 2 && ar == al + 1) {
            let (tl, tr) = self.apex(x, r, y, 1, c);
            let (bl, br) = self.apex(x, r, b, -1, c);
            let (above, below) = if middle {
                let cy = y + h / 2;
                self.half(x, cy, H_NW | H_SW, c);
                self.half(r, cy, H_NE | H_SE, c);
                (2 * cy, 2 * cy + 2)
            } else {
                (2 * (y + h.div_euclid(2) + 1), 2 * (y + h.div_euclid(2) + 1))
            };
            self.lattice(tl, (2 * x + 1, above), w, c);
            self.lattice(tr, (2 * r + 1, above), w, c);
            self.lattice(bl, (2 * x + 1, below), w, c);
            self.lattice(br, (2 * r + 1, below), w, c);
            return;
        }
        if middle {
            // The widest row is the top half's; the bottom half is its mirror without it.
            let n = h / 2;
            self.roof(x, r, y, 1, n, n + 1, w, c);
            self.roof(x, r, b, -1, n, n, w, c);
        } else {
            let half = (h + 1) / 2;
            self.roof(x, r, y, 1, half - 1, half, w, c);
            self.roof(x, r, b, -1, half - 1, half, w, c);
        }
    }

    /// A triangle: a roof down to the base, which runs between its two feet.
    pub fn triangle(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        if self.on_lattice(w) {
            let (l, rr) = self.apex(x, r, y, 1, c);
            self.lattice(l, (2 * x + 1, 2 * b), w, c);
            self.lattice(rr, (2 * r + 1, 2 * b), w, c);
            self.arm(x, b, 'n', w, c);
            self.arm(r, b, 'n', w, c);
            return self.hline(x, r, b, w, c);
        }
        self.roof(x, r, y, 1, b - y, b - y + 1, w, c);
        self.hline(x + 1, r - 1, b, w, c);
    }

    /// An off-page connector: a box standing on a point.
    pub fn off_page(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let f = if b - y >= 9 { 3 } else { 2 };
        self.hline(x, r, y, w, c);
        if self.on_lattice(w) {
            self.vline(x, y, b - f, w, c);
            self.vline(r, y, b - f, w, c);
            let (l, rr) = self.apex(x, r, b, -1, c);
            self.lattice(l, (2 * x + 1, 2 * (b - f) + 2), w, c);
            return self.lattice(rr, (2 * r + 1, 2 * (b - f) + 2), w, c);
        }
        self.vline(x, y, b - f, w, c);
        self.vline(r, y, b - f, w, c);
        self.roof(x, r, b, -1, f - 1, f, w, c);
    }

    /// A parallelogram: both sides lean the same way, a slash a row.
    pub fn parallelogram(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let s = (((r - x) as f64 * 0.2).round() as i64).clamp(1, b - y);
        self.lean((x + s, y), (x, b), c);
        self.lean((r, y), (r - s, b), c);
        self.hline(x + s + 1, r - 1, y, w, c);
        self.hline(x + 1, r - s - 1, b, w, c);
    }

    pub fn trapezoid(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let k = notch(x, r).min(b - y);
        self.lean((x + k, y), (x, b), c);
        self.lean((r - k, y), (r, b), c);
        self.hline(x + k + 1, r - k - 1, y, w, c);
        self.hline(x + 1, r - 1, b, w, c);
    }

    /// A hexagon: a point at either side, and a run along the top and the bottom.
    pub fn hexagon(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let n = (((r - x) as f64 * 0.15).round() as i64).clamp(1, (b - y + 1) / 2);
        self.point_left(x, y, b, n, w, c);
        self.point_right(r, y, b, n, w, c);
        self.hline(x + n, r - n, y, w, c);
        self.hline(x + n, r - n, b, w, c);
    }

    /// A step — a chevron: a point on the right and the same point cut out of the left.
    pub fn step(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let d = ((b - y + 1) / 2).min(((r - x) / 3).max(1));
        for i in 0..d {
            self.slash(x + i, y + i, false, c);
            self.slash(x + i, b - i, true, c);
        }
        if y + d <= b - d {
            self.vline(x + d, y + d, b - d, w, c);
        }
        self.point_right(r, y, b, d, w, c);
        self.hline(x + 1, r - d, y, w, c);
        self.hline(x + 1, r - d, b, w, c);
    }

    /// An or-gate: flat on the left, a point on the right.
    pub fn or_gate(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let d = ((b - y + 1) / 2).min(((r - x) / 3).max(1));
        self.vline(x, y, b, w, c);
        self.hline(x, r - d, y, w, c);
        self.hline(x, r - d, b, w, c);
        self.point_right(r, y, b, d, w, c);
    }

    /// A display: a point on the left, rounded on the right.
    pub fn display(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let n = notch(x, r).min((b - y + 1) / 2);
        self.point_left(x, y, b, n, w, c);
        self.hline(x + n, r, y, w, c);
        self.hline(x + n, r, b, w, c);
        self.vline(r, y, b, w, c);
        self.round(r, y);
        self.round(r, b);
    }

    /// A block arrow: a shaft, and a head as tall as the box. `both` gives it a head at each
    /// end. The head's back stands a row or more proud of the shaft, which is what says arrow.
    #[allow(clippy::too_many_arguments)]
    pub fn block_arrow(&mut self, x: i64, y: i64, r: i64, b: i64, both: bool, w: Weight, c: Color) {
        let rows = b - y + 1;
        let t = (rows / 4).max(1);
        let room = if both { (r - x - 2) / 2 } else { r - x - 2 };
        let d = (rows / 2).min(room);
        if y + t >= b - t || d < 1 {
            return self.rect(x, y, r, b, w, false, c);
        }
        let back = r - d;
        self.point_right(r, y, b, d, w, c);
        self.vline(back, y, y + t, w, c);
        self.vline(back, b - t, b, w, c);
        let tail = if both {
            self.point_left(x, y, b, d, w, c);
            self.vline(x + d, y, y + t, w, c);
            self.vline(x + d, b - t, b, w, c);
            x + d
        } else {
            self.vline(x, y + t, b - t, w, c);
            x
        };
        self.hline(tail, back, y + t, w, c);
        self.hline(tail, back, b - t, w, c);
    }

    /// A block arrow standing up: a head at the top and one at the foot, each a roof as wide
    /// as the box, and a shaft half as wide between them. The heads are as deep as a slash a
    /// row and two columns a row allow, so their sides lean as a diagonal does in a cell
    /// twice as tall as it is wide. Too small for both heads and a row of shaft, it is a box.
    pub fn up_down_arrow(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let rows = b - y + 1;
        let (al, _) = centre_pair(x, r);
        let widest = al - x;
        let q = (r - x) / 4;
        let n = (widest / 2).max(1).min((rows - 3) / 2);
        if n < 1 || q < 2 {
            return self.rect(x, y, r, b, w, false, c);
        }
        let (sl, sr) = (x + q, r - q);
        self.roof(x, r, y, 1, n, n + 1, w, c);
        self.roof(x, r, b, -1, n, n + 1, w, c);
        for row in [y + n, b - n] {
            self.hline(x + 1, sl, row, w, c);
            self.hline(sr, r - 1, row, w, c);
        }
        self.vline(sl, y + n, b - n, w, c);
        self.vline(sr, y + n, b - n, w, c);
    }

    /// A card: a box with its top-left corner cut.
    pub fn card(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let f = notch(x, r).min((b - y) / 2).max(1);
        for i in 0..f {
            self.slash(x + f - 1 - i, y + i, true, c);
        }
        self.hline(x + f, r, y, w, c);
        self.vline(r, y, b, w, c);
        self.hline(x, r, b, w, c);
        self.vline(x, y + f, b, w, c);
    }

    /// A note: a box with its top-right corner folded over — the fold a cell high and two
    /// across at every size, since a fold that grew with the box would be a second box.
    pub fn note(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        self.hline(x, r - 2, y, w, c);
        self.slash(r - 1, y, false, c);
        self.vline(r - 2, y, y + 1, w, c);
        self.hline(r - 2, r, y + 1, w, c);
        self.vline(r, y + 1, b, w, c);
        self.vline(x, y, b, w, c);
        self.hline(x, r, b, w, c);
    }

    /// A callout: a rounded box, and a tail off its bottom-left on the row below.
    pub fn callout(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        self.rect(x, y, r, b - 1, w, true, c);
        self.arm(x + 2, b - 1, 's', w, c);
        self.slash(x + 1, b, true, c);
    }

    /// A cube: the front face, and the top and the right side a row and two columns behind it.
    pub fn cube(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        if b - y < 3 || r - x < 6 {
            return self.rect(x, y, r, b, w, false, c);
        }
        self.rect(x, y + 1, r - 2, b, w, false, c);
        self.slash(x + 1, y, true, c);
        self.hline(x + 2, r, y, w, c);
        self.vline(r, y, b - 1, w, c);
        self.slash(r - 1, y + 1, true, c);
        self.slash(r - 1, b, true, c);
    }

    /// A document: a box whose foot is a wave — low on the left, a row higher on the right.
    pub fn document(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let m = x + (r - x) / 2;
        self.hline(x, r, y, w, c);
        self.vline(x, y, b, w, c);
        self.vline(r, y, b - 1, w, c);
        self.wave(x, m, r, b - 1, w, c);
    }

    /// A tape: the same wave along the top as along the foot.
    pub fn tape(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        if b - y < 3 {
            return self.rect(x, y, r, b, w, true, c);
        }
        let m = x + (r - x) / 2;
        self.vline(x, y, b - 1, w, c);
        self.vline(r, y + 1, b, w, c);
        // The top's wave falls to the right, where the foot's rises: both are the one curve.
        self.hline(x, m, y, w, c);
        self.vline(m, y, y + 1, w, c);
        self.hline(m, r, y + 1, w, c);
        for (px, py) in [(x, y), (m, y), (m, y + 1), (r, y + 1)] {
            self.round(px, py);
        }
        self.hline(x, m, b - 1, w, c);
        self.vline(m, b - 1, b, w, c);
        self.hline(m, r, b, w, c);
        for (px, py) in [(x, b - 1), (m, b - 1), (m, b), (r, b)] {
            self.round(px, py);
        }
    }

    /// A wave across two rows: along `row` from the middle to the right, down at the middle,
    /// and along the row below from the left to the middle.
    fn wave(&mut self, x: i64, m: i64, r: i64, row: i64, w: Weight, c: Color) {
        self.hline(m, r, row, w, c);
        self.vline(m, row, row + 1, w, c);
        self.hline(x, m, row + 1, w, c);
        for (px, py) in [(m, row), (r, row), (m, row + 1), (x, row + 1)] {
            self.round(px, py);
        }
    }

    /// A manual input: a box whose top rises to the right — one step, at the middle.
    pub fn manual_input(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let m = x + (r - x) / 2;
        self.slash(m, y, true, c);
        self.hline(m + 1, r, y, w, c);
        self.hline(x, m - 1, y + 1, w, c);
        self.vline(x, y + 1, b, w, c);
        self.vline(r, y, b, w, c);
        self.hline(x, r, b, w, c);
    }

    /// A stored-data shape: hollow on its left and bulging on its right, by the same curve —
    /// the pieces of a tall parenthesis, which are that curve at any height.
    pub fn data_storage(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        for col in [x, r] {
            self.fixed(col, y, '⎞', c);
            for row in (y + 1)..b {
                self.fixed(col, row, '⎟', c);
            }
            self.fixed(col, b, '⎠', c);
        }
        self.hline(x + 1, r - 1, y, w, c);
        self.hline(x + 1, r - 1, b, w, c);
    }

    /// A stick figure: a head, arms across the shoulders, a body, and legs to the foot of
    /// the box. It stands in its box rather than filling it.
    pub fn stick_figure(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        let cx = x + (r - x) / 2;
        let legs = ((b - y + 1) / 3).max(1).min(cx - x);
        let hip = b - legs;
        self.vline(cx, y, hip, w, c);
        let reach = ((r - x) / 4).clamp(1, 3);
        self.hline(cx - reach, cx + reach, y + 1, w, c);
        self.fixed(cx, y, '○', c);
        for i in 1..=legs {
            self.slash(cx - i, hip + i, true, c);
            self.slash(cx + i, hip + i, false, c);
        }
    }

    /// A stadium: the ellipse as a staircase of arc corners.
    pub fn ellipse(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        self.arcs(x, y, r, b, true, w, c);
    }

    /// The ellipse's sides. Each row's edge comes from the ellipse's own equation, every step
    /// is an elbow within its own row, and the two sides are mirrors — so it closes, and is
    /// the same every frame. With `left` false the left side is flat and only the right is
    /// the curve: a delay, and an and-gate.
    #[allow(clippy::too_many_arguments)]
    fn arcs(&mut self, x: i64, y: i64, r: i64, b: i64, left: bool, w: Weight, c: Color) {
        if b - y < 2 || r - x < 4 {
            return self.rect(x, y, r, b, w, true, c);
        }
        // Across, the edge is the middle of a cell; down, a row is the whole of one — so the
        // box is `b - y + 1` rows tall, and the row through its middle is its widest and
        // reaches the side. (Measured from the top row's middle to the bottom's, as it once
        // was, the widest row fell half a row off the middle and a three-row ellipse never
        // reached its own box.)
        let (a, bb) = ((r - x) as f64 / 2.0, (b - y + 1) as f64 / 2.0);
        let (cx, cy) = (x as f64 + a, y as f64 + bb);
        let left_at = |row: i64| -> i64 {
            let t = ((row as f64 + 0.5 - cy) / bb).clamp(-1.0, 1.0);
            let half = a * (1.0 - t * t).sqrt();
            ((cx - half).round() as i64).clamp(x, (cx - 1.0) as i64)
        };
        let right_of = |l: i64| r - (l - x);
        let mut edge: Vec<i64> = (y..=b).map(left_at).collect();
        // Where one row is the widest, the rows either side of it are made as wide: a step
        // is drawn in the wider of its two rows, and a row cannot hold the step up to it and
        // the step down from it both.
        if edge.len() % 2 == 1 {
            let m = edge.len() / 2;
            (edge[m - 1], edge[m + 1]) = (edge[m], edge[m]);
        }
        let (first, last) = (edge[0], edge[edge.len() - 1]);
        if left {
            self.hline(first, right_of(first), y, w, c);
            self.round(first, y);
        } else {
            self.hline(x, right_of(first), y, w, c);
            self.vline(x, y, b, w, c);
        }
        self.round(right_of(first), y);
        for row in (y + 1)..=b {
            let (pl, l) = (edge[(row - 1 - y) as usize], edge[(row - y) as usize]);
            // The step's two elbows are in the wider row — this one going out, the one above
            // coming in — so the bottom half is the top half's reflection.
            let (wide, turn) = if l < pl { (row, pl) } else { (row - 1, l) };
            for (from, to, at, on) in [(pl, l, turn, left), (right_of(pl), right_of(l), right_of(turn), true)] {
                if !on {
                    continue;
                }
                self.vline(at, row - 1, row, w, c);
                if from != to {
                    self.hline(from, to, wide, w, c);
                    for (px, py) in [(from, wide), (to, wide), (at, row), (at, row - 1)] {
                        self.round(px, py);
                    }
                }
            }
        }
        // The last row closes: a run between its two edges, arcs at both ends.
        if left {
            self.hline(last, right_of(last), b, w, c);
            self.round(last, b);
        } else {
            self.hline(x, right_of(last), b, w, c);
        }
        self.round(right_of(last), b);
    }

    /// A cylinder: a rounded box with the lid's lower rim drawn as a second rule.
    pub fn cylinder(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        self.rect(x, y, r, b, w, true, c);
        if b - y >= 3 {
            self.hline(x, r, y + 1, w, c);
        }
    }

    /// A cloud: a rounded body with scallops along the top and the bottom.
    pub fn cloud(&mut self, x: i64, y: i64, r: i64, b: i64, w: Weight, c: Color) {
        if r - x < 6 || b - y < 4 {
            return self.rect(x, y, r, b, w, true, c);
        }
        let span = r - x - 2;
        let bumps = ((r - x - 2) / 5).clamp(2, 6);
        // A valley is the line between two cells, and an even number of bumps puts one in the
        // middle: where the top is an odd number of cells across there is no such line, so
        // one bump fewer, and a bump in the middle instead.
        let bumps = if bumps % 2 == 0 && span % 2 == 0 { bumps - 1 } else { bumps };
        // Where each bump ends: counted from the left up to the middle and from the right
        // after it, so the two halves are mirrors whatever the division leaves over.
        let ends = |i: i64| if 2 * (i + 1) <= bumps { x + 1 + span * (i + 1) / bumps } else { r - 2 - span * (bumps - i - 1) / bumps };
        // Sides, a row in from the top and bottom, with arcs at both ends.
        self.vline(x, y + 1, b - 1, w, c);
        self.vline(r, y + 1, b - 1, w, c);
        for (row, top) in [(y, true), (b, false)] {
            let inner = if top { row + 1 } else { row - 1 };
            self.round(x, inner);
            self.round(r, inner);
            let mut start = x + 1;
            for i in 0..bumps {
                let end = if i + 1 == bumps { r - 1 } else { ends(i) };
                self.hline(start, end, row, w, c);
                self.round(start, row);
                self.round(end, row);
                // The valley between this bump and the next, and the join to the side.
                self.vline(start, inner, row, w, c);
                self.vline(end, inner, row, w, c);
                self.round(start, inner);
                self.round(end, inner);
                if i == 0 {
                    self.hline(x, start, inner, w, c);
                }
                if i + 1 == bumps {
                    self.hline(end, r, inner, w, c);
                } else {
                    self.hline(end, end + 1, inner, w, c);
                }
                start = end + 1;
            }
        }
    }
}

/// The end glyph for a relation at a cell, given the direction the line arrives from.
fn end_glyph(end: End, dir: (i64, i64)) -> Option<char> {
    let (dx, dy) = dir;
    let horizontal = dx.abs() >= dy.abs();
    let (right, down) = (dx > 0, dy > 0);
    Some(match end {
        End::None => return None,
        End::Arrow => match (horizontal, right, down) {
            (true, true, _) => '▶',
            (true, false, _) => '◀',
            (false, _, true) => '▼',
            (false, _, false) => '▲',
        },
        End::Open => match (horizontal, right, down) {
            (true, true, _) => '>',
            (true, false, _) => '<',
            (false, _, true) => 'v',
            (false, _, false) => '^',
        },
        End::Triangle => match (horizontal, right, down) {
            (true, true, _) => '▷',
            (true, false, _) => '◁',
            (false, _, true) => '▽',
            (false, _, false) => '△',
        },
        End::Diamond => '◆',
        End::HollowDiamond => '◇',
        End::Dot => '●',
        End::Circle => '○',
        // The ER bar: a stroke across the line's end, the way a tee closes it.
        End::Bar => match (horizontal, right, down) {
            (true, true, _) => '┤',
            (true, false, _) => '├',
            (false, _, true) => '┴',
            (false, _, false) => '┬',
        },
        End::Crow => match (horizontal, right, down) {
            (true, true, _) => '⟩',
            (true, false, _) => '⟨',
            (false, _, true) => '⋎',
            (false, _, false) => '⋏',
        },
        End::ExactlyOne | End::ZeroOrOne | End::OneOrMany | End::ZeroOrMany => unreachable!("a compound end is drawn as its two marks"),
    })
}

/// A crow's-foot end's second mark, one cell back along the line from the first: a bar
/// crossing the line, or a ring on it. Mid-line, so a bar is a cross rather than a tee.
fn behind_glyph(mark: End, dir: (i64, i64)) -> char {
    match mark {
        End::Circle => '○',
        _ if dir.0.abs() >= dir.1.abs() => '┼',
        _ => '╪',
    }
}

/// Draw one end of a relation: its glyph at the tip — and, for a crow's-foot end, its
/// second mark in the cell behind, toward where the line comes from.
fn draw_end(g: &mut Grid, end: End, tip: (i64, i64), dir: (i64, i64), colour: Color) {
    let (at_tip, behind) = match end.compound() {
        Some((a, b)) => (a, Some(b)),
        None => (end, None),
    };
    if let Some(ch) = end_glyph(at_tip, dir) {
        g.fixed(tip.0, tip.1, ch, colour);
    }
    if let Some(mark) = behind {
        // One cell back along the dominant axis — the way the last stretch of line runs.
        let step = if dir.0.abs() >= dir.1.abs() { (dir.0.signum(), 0) } else { (0, dir.1.signum()) };
        if step != (0, 0) {
            g.fixed(tip.0 - step.0, tip.1 - step.1, behind_glyph(mark, dir), colour);
        }
    }
}

/// Draw the whole scene in line art into `buf`. Grid dots, the ground and every label are
/// the canvas's own and come before and after this, as they do around the braille.
pub fn paint(scene: &Scene, area: Rect, buf: &mut Buffer) {
    let mut g = Grid::new(area.width, area.height, scene.camera);
    g.rich = scene.glyphs == Glyphs::Rich;
    let doc = scene.doc;
    let page = &doc.metadata.page;
    let cell = |p: Point| (p.0.round() as i64, p.1.round() as i64);

    // Relations first, so a box edge over a line wins the cell as a tee.
    for r in doc.relations_in_order() {
        if !doc.relation_visible(r.id) {
            continue;
        }
        let Some(pts) = doc.route(r) else { continue };
        let cells: Vec<(i64, i64)> = pts.iter().map(|p| cell(*p)).collect();
        relation(&mut g, &cells, &r.notation(), scene.relation_colour(r));
    }
    // Where lines join: a dot in the cell, over the tee the two lines made there — a tee
    // and a crossing are one glyph apart, and a dot is not mistaken for either.
    for at in doc.junctions() {
        let (x, y) = cell(at);
        g.fixed(x, y, '●', theme::t().structure);
    }
    // The relation in hand: where the mouse is pulling it — the line that would be made,
    // corner for corner — or else from the held element to the cursor.
    if let Some(pts) = scene.pulled {
        let cells: Vec<(i64, i64)> = pts.iter().map(|p| cell(*p)).collect();
        for pair in cells.windows(2) {
            g.segment(pair[0], pair[1], Weight::Dashed, theme::t().yellow);
        }
        for turn in cells.windows(3) {
            g.round(turn[1].0, turn[1].1);
        }
        if let [.., before, tip] = cells[..] {
            g.fixed(tip.0, tip.1, end_glyph(End::Arrow, (tip.0 - before.0, tip.1 - before.1)).unwrap_or('▶'), theme::t().yellow);
        }
    } else if let (Some(from), Some(to)) = (scene.holding, scene.cursor)
        && from != to
        && let (Some(a), Some(b)) = (doc.element(from), doc.element(to))
    {
        let p1 = cell(shapes::edge_point(a.x, a.y, a.w, a.h, b.center()));
        let p2 = cell(shapes::edge_point(b.x, b.y, b.w, b.h, a.center()));
        g.segment(p1, p2, Weight::Dashed, theme::t().yellow);
        g.fixed(p2.0, p2.1, end_glyph(End::Arrow, (p2.0 - p1.0, p2.1 - p1.1)).unwrap_or('▶'), theme::t().yellow);
    }

    for e in doc.elements_in_order() {
        if !doc.element_visible(e.id) || !e.outline {
            continue;
        }
        let colour = scene.colour_of(e.id, e.kind.layer());
        shape(&mut g, e, page.shape(e.kind), colour);
    }

    // The page's edge, dashed.
    if page.page_view {
        let (w, h) = page.size();
        g.rect(0, 0, w as i64, h as i64, Weight::Dashed, false, theme::t().structure);
    }

    // The focused relation again, by itself on a grid of its own that is laid over the
    // rest: its whole path, end to end, in its own glyphs and its own colour, whatever
    // crosses it, runs along it or was drawn after it. One grid has one colour a cell and
    // joins every arm in it, so in the diagram's own grid a line crossing the focused one
    // took the cell — the crossing was the other line's colour, a stretch shared with
    // another line was that line's, and on a diagram of many lines the one selected could
    // not be followed from one end to the other.
    let mut over: Option<(Grid, [(i64, i64); 2])> = None;
    if let Some(r) = scene.focus_rel.and_then(|id| doc.relation(id)).filter(|r| doc.relation_visible(r.id))
        && let Some(pts) = doc.route(r)
    {
        let cells: Vec<(i64, i64)> = pts.iter().map(|p| cell(*p)).collect();
        if let (Some(first), Some(last)) = (cells.first(), cells.last()) {
            let mut top = Grid::new(area.width, area.height, scene.camera);
            top.rich = g.rich;
            relation(&mut top, &cells, &r.notation(), scene.relation_colour(r));
            // Its nodes, as marks: on its own grid, so the line does not cover them.
            for (node, at) in doc.node_marks(r).unwrap_or_default() {
                let p = cell(at);
                let on = node == scene.focus_node;
                top.fixed(p.0, p.1, if on { '◆' } else { '◇' }, if on { theme::t().yellow } else { theme::t().bright });
            }
            over = Some((top, [*first, *last]));
        }
    }
    if let Some((id, on, held)) = scene.reshape
        && let Some(e) = doc.element(id)
    {
        for (i, h) in e.handles().into_iter().enumerate() {
            let patched = !doc.at_port(id, i).is_empty();
            let (ch, c) = match (i == on, held, patched) {
                (true, true, _) => ('◆', theme::t().green),
                (true, false, _) => ('◆', theme::t().yellow),
                (false, _, true) => ('●', theme::t().aqua),
                (false, _, false) => ('◇', theme::t().sand),
            };
            let p = cell(h);
            g.fixed(p.0, p.1, ch, c);
        }
    }

    for y in 0..g.height {
        for x in 0..g.width {
            let under = g.get(x, y);
            // The focused line's cell, where it has one. Where the line meets a shape with
            // no mark of its own — a plain end — the cell keeps the glyph that joins it to
            // the outline, and takes the line's colour.
            let lit = over.as_ref().map(|(top, ends)| (top.get(x, y), ends)).filter(|(c, _)| c.glyph().is_some());
            let c = match lit {
                Some((top, ends)) if top.fixed.is_none() && ends.contains(&(x as i64 + g.ox, y as i64 + g.oy)) && under.glyph().is_some() => Cell { colour: top.colour, ..under },
                Some((top, _)) => top,
                None => under,
            };
            if let Some(ch) = c.glyph() {
                let cell = &mut buf[(area.x + x as u16, area.y + y as u16)];
                let mut s = String::new();
                s.push(ch);
                cell.set_symbol(&s);
                if let Some(col) = c.colour {
                    cell.set_fg(col);
                }
                if lit.is_some() {
                    cell.modifier.insert(ratatui::style::Modifier::BOLD);
                }
            }
        }
    }
}

/// One relation into a grid: its segments, its elbows rounded, and its two ends.
fn relation(g: &mut Grid, cells: &[(i64, i64)], n: &crate::ontology::Notation, colour: Color) {
    let w = Weight::of(n.line, n.width);
    for pair in cells.windows(2) {
        g.segment(pair[0], pair[1], w, colour);
    }
    // Rounded elbows where an orthogonal route turns.
    for turn in cells.windows(3) {
        g.round(turn[1].0, turn[1].1);
    }
    if cells.len() >= 2 {
        let last = cells.len() - 1;
        let head_dir = (cells[last].0 - cells[last - 1].0, cells[last].1 - cells[last - 1].1);
        draw_end(g, n.head, cells[last], head_dir, colour);
        let tail_dir = (cells[0].0 - cells[1].0, cells[0].1 - cells[1].1);
        draw_end(g, n.tail, cells[0], tail_dir, colour);
    }
}

/// One shape, as its stencil where it has one and as its outline's segments where it does
/// not: every polygon draws itself through `segment`, the curves through their own hands.
fn shape(g: &mut Grid, e: &Element, shape: Shape, colour: Color) {
    let w = Weight::of(e.drawn_line(), e.stroke);
    // An interface is the abstract shape: double-ruled, whatever its stroke.
    let w = if e.kind == crate::ontology::ShapeKind::Interface { Weight::Double } else { w };
    stencil(g, shape, (e.x, e.y, e.w, e.h), w, colour);
}

/// A shape fitted to a box `(x, y, w, h)` in world cells.
fn stencil(g: &mut Grid, shape: Shape, at: (f64, f64, f64, f64), w: Weight, colour: Color) {
    let (ex, ey, ew, eh) = at;
    let (x, y, r, b) = (ex.round() as i64, ey.round() as i64, (ex + ew).round() as i64, (ey + eh).round() as i64);
    // A stencil is a picture of a shape, and below a certain size there is no room for the
    // picture: the shape is its box, which is still the right size and still joins.
    let small = b - y < 2 || r - x < 5;
    match shape {
        Shape::Text => {}
        Shape::Rectangle => g.rect(x, y, r, b, w, false, colour),
        Shape::RoundedRectangle => g.rect(x, y, r, b, w, true, colour),
        Shape::Dashed => g.rect(x, y, r, b, Weight::Dashed, true, colour),
        Shape::Ellipse => g.ellipse(x, y, r, b, w, colour),
        Shape::Cylinder => g.cylinder(x, y, r, b, w, colour),
        Shape::Cloud => g.cloud(x, y, r, b, w, colour),
        Shape::Diamond => g.diamond(x, y, r, b, w, colour),
        _ if small => g.rect(x, y, r, b, w, false, colour),
        Shape::Parallelogram => g.parallelogram(x, y, r, b, w, colour),
        Shape::Trapezoid => g.trapezoid(x, y, r, b, w, colour),
        Shape::Hexagon => g.hexagon(x, y, r, b, w, colour),
        Shape::Triangle => g.triangle(x, y, r, b, w, colour),
        Shape::Step => g.step(x, y, r, b, w, colour),
        Shape::Or => g.or_gate(x, y, r, b, w, colour),
        Shape::Delay | Shape::And => g.arcs(x, y, r, b, false, w, colour),
        Shape::Display => g.display(x, y, r, b, w, colour),
        Shape::BlockArrow => g.block_arrow(x, y, r, b, false, w, colour),
        Shape::DoubleArrow => g.block_arrow(x, y, r, b, true, w, colour),
        Shape::UpDownArrow => g.up_down_arrow(x, y, r, b, w, colour),
        Shape::Card => g.card(x, y, r, b, w, colour),
        Shape::Note => g.note(x, y, r, b, w, colour),
        Shape::Callout => g.callout(x, y, r, b, w, colour),
        Shape::Cube => g.cube(x, y, r, b, w, colour),
        Shape::Document => g.document(x, y, r, b, w, colour),
        Shape::Tape => g.tape(x, y, r, b, w, colour),
        Shape::ManualInput => g.manual_input(x, y, r, b, w, colour),
        Shape::OffPage => g.off_page(x, y, r, b, w, colour),
        Shape::DataStorage => g.data_storage(x, y, r, b, w, colour),
        Shape::StickFigure => g.stick_figure(x, y, r, b, w, colour),
        // A box with two bars inside it, and a box with a rule and a bar: the box's own
        // edges become the tees.
        Shape::PredefinedProcess => {
            g.rect(x, y, r, b, w, false, colour);
            g.vline(x + 2, y, b, w, colour);
            g.vline(r - 2, y, b, w, colour);
        }
        Shape::InternalStorage => {
            g.rect(x, y, r, b, w, false, colour);
            g.hline(x, r, y + 1, w, colour);
            g.vline(x + 3, y, b, w, colour);
        }
    }
}

/// The middle two cells of a box — or, where it is an odd number of cells across and has a
/// middle one, the cells either side of it.
fn centre_pair(x: i64, r: i64) -> (i64, i64) {
    if (r - x + 1) % 2 == 0 {
        let al = x + (r - x - 1) / 2;
        (al, al + 1)
    } else {
        let cx = x + (r - x) / 2;
        (cx - 1, cx + 1)
    }
}

/// How deep a cut corner or a slanted side goes for a box this wide: about a sixth of it,
/// and never more than three cells — past that a corner is a side.
fn notch(x: i64, r: i64) -> i64 {
    (((r - x) as f64 * 0.18).round() as i64).clamp(1, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shape with an outline: what the stencil tests walk. (`Shape` has no `ALL` of its
    /// own — nothing outside a test wants one — and the count in the type is what says a new
    /// shape was not added here.)
    const SHAPES: [Shape; 31] = [
        Shape::Rectangle, Shape::RoundedRectangle, Shape::Ellipse, Shape::Diamond, Shape::Cylinder, Shape::Cloud,
        Shape::Parallelogram, Shape::Hexagon, Shape::Dashed, Shape::Triangle, Shape::PredefinedProcess, Shape::Document,
        Shape::InternalStorage, Shape::Cube, Shape::Step, Shape::Trapezoid, Shape::Tape, Shape::Note, Shape::Card,
        Shape::Callout, Shape::StickFigure, Shape::DataStorage, Shape::Delay, Shape::Display, Shape::ManualInput,
        Shape::OffPage, Shape::BlockArrow, Shape::DoubleArrow, Shape::UpDownArrow, Shape::And, Shape::Or,
    ];

    fn dump(g: &Grid) -> Vec<String> {
        (0..g.height).map(|y| (0..g.width).map(|x| g.get(x, y).glyph().unwrap_or(' ')).collect()).collect()
    }

    #[test]
    fn a_cell_s_arms_resolve_to_the_one_character_with_them() {
        let mut c = Cell::default();
        assert_eq!(c.glyph(), None);
        c.e = Weight::Light;
        c.s = Weight::Light;
        assert_eq!(c.glyph(), Some('┌'));
        c.round = true;
        assert_eq!(c.glyph(), Some('╭'));
        c.n = Weight::Light;
        assert_eq!(c.glyph(), Some('├'));
        c.w = Weight::Heavy;
        assert_eq!(c.glyph(), Some('╋'), "a junction takes its heaviest family");
        let mut run = Cell { e: Weight::Dashed, w: Weight::Dashed, ..Default::default() };
        assert_eq!(run.glyph(), Some('╌'));
        run.e = Weight::Double;
        run.w = Weight::Double;
        assert_eq!(run.glyph(), Some('═'));
        let d = Cell { ne: true, sw: true, ..Default::default() };
        assert_eq!(d.glyph(), Some('╱'));
        let f = Cell { fixed: Some('▶'), n: Weight::Light, ..Default::default() };
        assert_eq!(f.glyph(), Some('▶'), "a laid character wins");
    }

    #[test]
    fn a_box_closes_a_line_meeting_it_becomes_a_tee_and_a_stadium_reads_as_a_curve() {
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.rect(1, 1, 8, 4, Weight::Light, false, theme::t().ink);
        g.hline(8, 14, 2, Weight::Light, theme::t().ink);
        let rows = dump(&g);
        let slice = |s: &str, from: usize, n: usize| s.chars().skip(from).take(n).collect::<String>();
        assert_eq!(slice(&rows[1], 1, 8), "┌──────┐");
        assert_eq!(slice(&rows[2], 1, 14), "│      ├──────", "{rows:?}");
        assert_eq!(slice(&rows[4], 1, 8), "└──────┘");
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.ellipse(0, 0, 15, 5, Weight::Light, theme::t().ink);
        let rows = dump(&g);
        assert!(rows[0].trim().starts_with('╭') && rows[0].trim().ends_with('╮'), "{rows:?}");
        assert!(rows[5].trim().starts_with('╰') && rows[5].trim().ends_with('╯'), "{rows:?}");
        assert!(rows[2].starts_with('│') || rows[2].starts_with('╭') || rows[2].starts_with('╰'), "the widest row reaches the left edge: {rows:?}");
        for row in &rows[..6] {
            assert!(!row.trim().is_empty(), "every row of a stadium has an edge: {rows:?}");
        }
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.cloud(0, 0, 17, 5, Weight::Light, theme::t().ink);
        let rows = dump(&g);
        assert!(rows[0].matches('╭').count() >= 2 && rows[0].matches('╮').count() >= 2, "scallops on top: {rows:?}");
        assert!(rows[1].contains("╰╯"), "a valley between bumps: {rows:?}");
    }

    #[test]
    fn a_segment_takes_the_glyph_its_slope_asks_for() {
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.segment((0, 0), (5, 5), Weight::Light, theme::t().ink);
        let rows = dump(&g);
        assert_eq!(rows[0].chars().next(), Some('╲'));
        assert_eq!(rows[5].chars().nth(5), Some('╲'));
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.segment((0, 0), (12, 1), Weight::Light, theme::t().ink);
        let rows = dump(&g);
        assert!(rows[0].contains("───") && rows[1].contains("───"), "a flat slope is two runs and a step: {rows:?}");
        assert!(rows[0].contains('╮') && rows[1].contains('╰'), "with a rounded elbow: {rows:?}");
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.segment((0, 3), (9, 0), Weight::Light, theme::t().ink);
        let rows = dump(&g);
        assert!(rows[3].starts_with("╱─") || rows[3].starts_with("╱"), "a rising line: the slash first, then its run: {rows:?}");
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.segment((0, 0), (9, 3), Weight::Light, theme::t().ink);
        let rows = dump(&g);
        assert!(rows[0].trim_end().ends_with('╲'), "a falling line: the run first, then its slash: {rows:?}");
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.diamond(0, 0, 12, 6, Weight::Light, theme::t().ink);
        let rows = dump(&g);
        // Thirteen cells across has a middle one, so the apex is three cells: it stays centred.
        assert!(rows[0].contains("╱─╲"), "the apex: {rows:?}");
        assert!(rows[6].contains("╲─╱"), "the foot: {rows:?}");
        let mut g = Grid::new(20, 8, (0.0, 0.0));
        g.diamond(0, 0, 11, 6, Weight::Light, theme::t().ink);
        assert!(dump(&g)[0].contains("╱╲"), "twelve across has none, and the apex is two");
        assert!(!rows.iter().any(|r| r.contains('╳')), "no crossings at the vertices: {rows:?}");
        assert_eq!(end_glyph(End::Arrow, (1, 0)), Some('▶'));
        assert_eq!(end_glyph(End::Crow, (0, 1)), Some('⋎'));
        assert_eq!(end_glyph(End::Bar, (0, 1)), Some('┴'), "a bar under a line arriving from above");
        assert_eq!(end_glyph(End::Bar, (-1, 0)), Some('├'));
        assert_eq!(Ink::parse("wire"), Some(Ink::Lines));
    }

    /// The boxes the stencil tests fit shapes to: small, wide, tall, and both parities across
    /// and down, since a centred apex and a middle row are where a stencil goes wrong.
    const BOXES: [(i64, i64); 9] = [(9, 3), (10, 3), (15, 4), (18, 6), (23, 8), (12, 2), (30, 5), (7, 9), (40, 11)];

    /// A shape drawn alone, a margin of two cells round its box, in the given tier.
    fn drawn(shape: Shape, (w, h): (i64, i64), rich: bool) -> Grid {
        let mut g = Grid::new(w as u16 + 5, h as u16 + 5, (0.0, 0.0));
        g.rich = rich;
        stencil(&mut g, shape, (2.0, 2.0, w as f64, h as f64), Weight::Light, theme::t().ink);
        g
    }

    fn inked(g: &Grid, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && (x as usize) < g.width && (y as usize) < g.height && g.get(x as usize, y as usize).glyph().is_some()
    }

    #[test]
    fn every_stencil_fits_its_box_exactly() {
        for rich in [false, true] {
            for shape in SHAPES {
                for (w, h) in BOXES {
                    let g = drawn(shape, (w, h), rich);
                    let rows = dump(&g);
                    let (x, y, r, b) = (2, 2, 2 + w, 2 + h);
                    for gy in 0..g.height as i64 {
                        for gx in 0..g.width as i64 {
                            let inside = gx >= x && gx <= r && gy >= y && gy <= b;
                            assert!(inside || !inked(&g, gx, gy), "{} {w}x{h} rich={rich} draws outside its box at {gx},{gy}: {rows:#?}", shape.name());
                        }
                    }
                    let across = |row: i64| (x..=r).any(|gx| inked(&g, gx, row));
                    let down = |col: i64| (y..=b).any(|gy| inked(&g, col, gy));
                    assert!(across(y) && across(b), "{} {w}x{h} rich={rich} reaches its top and its foot: {rows:#?}", shape.name());
                    // A figure stands in its box; everything else is as wide as it.
                    if shape != Shape::StickFigure {
                        assert!(down(x) && down(r), "{} {w}x{h} rich={rich} reaches both sides: {rows:#?}", shape.name());
                    }
                }
            }
        }
    }

    /// A row read right to left, every glyph turned to face the other way.
    fn mirrored(row: &str) -> String {
        const PAIRS: [(char, char); 13] = [
            ('╱', '╲'), ('╭', '╮'), ('╰', '╯'), ('┌', '┐'), ('└', '┘'), ('├', '┤'),
            ('\u{1FBA0}', '\u{1FBA1}'), ('\u{1FBA2}', '\u{1FBA3}'), ('\u{1FBA4}', '\u{1FBA5}'), ('\u{1FBA8}', '\u{1FBA9}'),
            ('\u{1FBAA}', '\u{1FBAB}'), ('\u{1FBAC}', '\u{1FBAD}'), ('⎛', '⎞'),
        ];
        row.chars().rev().map(|ch| PAIRS.iter().find_map(|(a, b)| if ch == *a { Some(*b) } else if ch == *b { Some(*a) } else { None }).unwrap_or(ch)).collect()
    }

    #[test]
    fn a_shape_that_is_the_same_both_ways_is_drawn_the_same_both_ways() {
        let symmetric = [
            Shape::Rectangle, Shape::RoundedRectangle, Shape::Ellipse, Shape::Diamond, Shape::Cylinder, Shape::Cloud,
            Shape::Hexagon, Shape::Dashed, Shape::Triangle, Shape::PredefinedProcess, Shape::Trapezoid, Shape::OffPage,
            Shape::DoubleArrow, Shape::UpDownArrow,
        ];
        for rich in [false, true] {
            for shape in symmetric {
                for (w, h) in BOXES {
                    let g = drawn(shape, (w, h), rich);
                    for row in dump(&g) {
                        // The margin is two cells at the left and two at the right.
                        let row: String = row.chars().skip(2).take(w as usize + 1).collect();
                        assert_eq!(row, mirrored(&row), "{} {w}x{h} rich={rich}: {:#?}", shape.name(), dump(&g));
                    }
                }
            }
        }
        // And an ellipse is the same upside down: its bottom half is its top's reflection.
        for (w, h) in BOXES {
            let rows: Vec<String> = dump(&drawn(Shape::Ellipse, (w, h), false)).into_iter().skip(2).take(h as usize + 1).collect();
            let flipped: Vec<String> = rows.iter().rev().map(|r| r.chars().map(|c| match c { '╭' => '╰', '╰' => '╭', '╮' => '╯', '╯' => '╮', o => o }).collect()).collect();
            assert_eq!(rows, flipped, "ellipse {w}x{h}");
        }
        // A figure has a middle only where its box has a middle cell.
        let g = drawn(Shape::StickFigure, (10, 5), false);
        for row in dump(&g) {
            let row: String = row.chars().skip(2).take(11).collect();
            assert_eq!(row, mirrored(&row), "{:#?}", dump(&g));
        }
    }

    #[test]
    fn every_run_and_every_post_of_a_stencil_meets_something_at_both_ends() {
        for rich in [false, true] {
            for shape in SHAPES {
                // A figure's arms end in the air, as arms do.
                if shape == Shape::StickFigure {
                    continue;
                }
                for (w, h) in BOXES {
                    let g = drawn(shape, (w, h), rich);
                    let rows = dump(&g);
                    for gy in 0..g.height as i64 {
                        for gx in 0..g.width as i64 {
                            let c = g.get(gx as usize, gy as usize);
                            if c.fixed.is_some() {
                                continue;
                            }
                            let arms: [(Weight, (i64, i64)); 4] = [(c.n, (0, -1)), (c.e, (1, 0)), (c.s, (0, 1)), (c.w, (-1, 0))];
                            let lone = arms.iter().filter(|(a, _)| *a != Weight::None).count() == 1;
                            let flat = c.n == Weight::None && c.s == Weight::None && (c.e != Weight::None || c.w != Weight::None);
                            let upright = c.e == Weight::None && c.w == Weight::None && (c.n != Weight::None || c.s != Weight::None);
                            for (arm, (dx, dy)) in arms {
                                // An arm reaches for the next cell. A run or a post with no
                                // arm at one end is drawn to that end all the same.
                                let reaches = arm != Weight::None || (flat && dy == 0) || (upright && dx == 0);
                                if !reaches {
                                    continue;
                                }
                                // What it can meet: the cell beyond, or the two either side
                                // of that, where a slash's corner comes to this cell's edge.
                                let beyond = (-1..=1).any(|k| inked(&g, gx + dx + k * dy.abs(), gy + dy + k * dx.abs()));
                                // The free end of a one-armed stub may instead stand beside
                                // what it belongs to: an arrowhead's back beside its slope.
                                let beside = arm == Weight::None && lone && (inked(&g, gx + dy.abs(), gy + dx.abs()) || inked(&g, gx - dy.abs(), gy - dx.abs()));
                                assert!(beyond || beside, "{} {w}x{h} rich={rich}: the cell at {gx},{gy} ends in the air toward {dx},{dy}: {rows:#?}", shape.name());
                            }
                        }
                    }
                }
            }
        }
    }

    fn is_rich(ch: char) -> bool {
        ('\u{1FB00}'..='\u{1FBFF}').contains(&ch)
    }

    #[test]
    fn the_basic_tier_never_reaches_for_a_glyph_only_some_terminals_draw() {
        for shape in SHAPES {
            for (w, h) in BOXES {
                let rows = dump(&drawn(shape, (w, h), false));
                assert!(!rows.iter().any(|r| r.chars().any(is_rich)), "{} {w}x{h}: {rows:#?}", shape.name());
            }
        }
        let mut g = Grid::new(60, 20, (0.0, 0.0));
        for (i, to) in [(14, 1), (14, 3), (12, 5), (8, 6), (5, 9), (2, 10), (1, 10)].into_iter().enumerate() {
            let x = i as i64 * 8;
            g.segment((x, 0), (x + to.0.min(7), to.1), Weight::Light, theme::t().ink);
        }
        assert!(!dump(&g).iter().any(|r| r.chars().any(is_rich)));
    }

    #[test]
    fn the_fifteen_segments_are_the_fifteen_sets_of_four_strokes() {
        let mut seen: Vec<char> = HALVES[1..].to_vec();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 15, "one glyph a set, none twice");
        assert!(seen.iter().all(|c| ('\u{1FBA0}'..='\u{1FBAE}').contains(c)));
        // By their names in the standard: a caret, a V, the two that point, and the diamond.
        let of = |bits: u8| Cell { half: bits, ..Default::default() }.glyph();
        assert_eq!(of(H_NW | H_NE), Some('\u{1FBA7}'), "middle left to upper centre to middle right");
        assert_eq!(of(H_SW | H_SE), Some('\u{1FBA6}'), "middle left to lower centre to middle right");
        assert_eq!(of(H_NW | H_SW), Some('\u{1FBA4}'), "upper centre to middle left to lower centre");
        assert_eq!(of(H_NE | H_SE), Some('\u{1FBA5}'), "upper centre to middle right to lower centre");
        assert_eq!(of(15), Some('\u{1FBAE}'));
        let crossed = Cell { half: H_SW, e: Weight::Light, w: Weight::Light, ..Default::default() };
        assert_eq!(crossed.glyph(), Some('─'), "an arm through a step draws the arm");
    }

    #[test]
    fn the_rich_tier_steps_a_line_from_row_to_row_in_one_column_with_no_elbow() {
        let line = |rich: bool, w: Weight, to: (i64, i64)| {
            let mut g = Grid::new(20, 8, (0.0, 0.0));
            g.rich = rich;
            g.segment((0, 0), to, w, theme::t().ink);
            dump(&g)
        };
        let rows = line(true, Weight::Light, (12, 1));
        let down = rows[0].chars().position(|c| c == '\u{1FBA2}').expect("the run leaves its row through the floor");
        assert_eq!(rows[1].chars().nth(down), Some('\u{1FBA1}'), "and comes into the next row under where it left: {rows:?}");
        assert!(rows[0].starts_with("───") && rows[1].trim_end().ends_with("───"), "{rows:?}");
        assert!(!rows.iter().any(|r| r.contains('╮') || r.contains('╰')), "no elbow: {rows:?}");
        // Steep: posts, and a step of one column where the line moves over.
        let rows = line(true, Weight::Light, (2, 6));
        assert!(rows.iter().any(|r| r.contains("\u{1FBA1}\u{1FBA2}")), "{rows:?}");
        assert!(!rows.iter().any(|r| r.contains('╮') || r.contains('╰')), "{rows:?}");
        // The cell's own diagonal is already one line, in any tier.
        assert_eq!(line(true, Weight::Light, (5, 5)), line(false, Weight::Light, (5, 5)));
        // There is no heavy segment: a heavy line keeps its elbows rather than thin at each step.
        assert_eq!(line(true, Weight::Heavy, (12, 1)), line(false, Weight::Heavy, (12, 1)));
        // A dashed one steps as a light one does, and keeps its dashes between.
        let rows = line(true, Weight::Dashed, (12, 1));
        assert!(rows[0].contains('╌') && rows[0].contains('\u{1FBA2}'), "{rows:?}");
    }

    #[test]
    fn a_wide_diamond_s_sides_are_lines_in_the_rich_tier_and_its_corners_are_points() {
        let rows = dump(&drawn(Shape::Diamond, (30, 4), true));
        let row = |i: usize| rows[i].trim().to_string();
        assert!(row(2).contains("─\u{1FBA7}─") && row(2).starts_with('\u{1FBA3}'), "the apex, a caret in the middle cell, and the side falling away from it: {rows:#?}");
        assert!(row(4).starts_with('\u{1FBA4}') && row(4).ends_with('\u{1FBA5}'), "a point at either side: {rows:#?}");
        assert!(row(6).contains("─\u{1FBA6}─"), "the foot: {rows:#?}");
        assert!(!rows.iter().any(|r| r.contains('╱') || r.contains('╲')), "{rows:#?}");
    }

    #[test]
    fn the_tier_is_the_config_s_to_say_and_otherwise_the_terminal_s() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        assert_eq!(Glyphs::detect(env(&[])), Glyphs::Basic, "an unknown terminal is promised nothing");
        assert_eq!(Glyphs::detect(env(&[("TERM_PROGRAM", "ghostty")])), Glyphs::Rich);
        assert_eq!(Glyphs::detect(env(&[("TERM_PROGRAM", "WezTerm")])), Glyphs::Rich);
        assert_eq!(Glyphs::detect(env(&[("TERM", "xterm-kitty")])), Glyphs::Rich);
        assert_eq!(Glyphs::detect(env(&[("VTE_VERSION", "7600")])), Glyphs::Rich);
        assert_eq!(Glyphs::detect(env(&[("VTE_VERSION", "")])), Glyphs::Basic);
        assert_eq!(Glyphs::detect(env(&[("TERM_PROGRAM", "Apple_Terminal"), ("TERM", "xterm-256color")])), Glyphs::Basic);
        assert_eq!(choose_glyphs(Some("basic"), env(&[("TERM_PROGRAM", "ghostty")])), (Glyphs::Basic, Said::Config), "the reader overrules the terminal");
        assert_eq!(choose_glyphs(Some("rich"), env(&[])), (Glyphs::Rich, Said::Config));
        assert_eq!(choose_glyphs(Some("auto"), env(&[("TERM_PROGRAM", "ghostty")])), (Glyphs::Rich, Said::Terminal));
        assert_eq!(choose_glyphs(None, env(&[])), (Glyphs::Basic, Said::Default));
    }

    /// `cargo test eyeball_the_stencils -- --ignored --nocapture`: every shape, at a few sizes.
    #[test]
    #[ignore]
    fn eyeball_the_stencils() {
        for shape in SHAPES {
            let mut g = Grid::new(78, 9, (0.0, 0.0));
            g.rich = std::env::var("RICH").is_ok_and(|v| !v.is_empty());
            stencil(&mut g, shape, (0.0, 0.0, 9.0, 3.0), Weight::Light, theme::t().ink);
            stencil(&mut g, shape, (13.0, 0.0, 15.0, 4.0), Weight::Light, theme::t().ink);
            stencil(&mut g, shape, (32.0, 0.0, 18.0, 6.0), Weight::Light, theme::t().ink);
            stencil(&mut g, shape, (54.0, 0.0, 23.0, 8.0), Weight::Light, theme::t().ink);
            eprintln!("{}", shape.name());
            for row in dump(&g) {
                eprintln!("  {}", row.trim_end());
            }
        }
    }

    /// `RICH=1 cargo test eyeball_the_slopes -- --ignored --nocapture`: lines at every slope.
    #[test]
    #[ignore]
    fn eyeball_the_slopes() {
        let mut g = Grid::new(78, 12, (0.0, 0.0));
        g.rich = std::env::var("RICH").is_ok_and(|v| !v.is_empty());
        for (i, (dx, dy)) in [(14, 1), (14, 3), (12, 5), (8, 6), (5, 9), (2, 10), (1, 10)].into_iter().enumerate() {
            let x = i as i64 * 11;
            g.segment((x, 0), (x + dx.min(9), dy), Weight::Light, theme::t().ink);
        }
        for row in dump(&g) {
            eprintln!("  {}", row.trim_end());
        }
        let mut g = Grid::new(78, 12, (0.0, 0.0));
        g.rich = std::env::var("RICH").is_ok_and(|v| !v.is_empty());
        g.segment((0, 10), (30, 6), Weight::Light, theme::t().ink);
        g.segment((34, 2), (74, 9), Weight::Dashed, theme::t().ink);
        g.segment((40, 11), (46, 0), Weight::Light, theme::t().ink);
        for row in dump(&g) {
            eprintln!("  {}", row.trim_end());
        }
    }
}
