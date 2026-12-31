//! The diagram, drawn: outlines and relations in braille, labels in text over the top.
//!
//! Everything is in world cells, and the camera decides which window of the world the area
//! shows. Shapes are painted through one braille canvas into a scratch buffer and only the
//! cells that actually got a dot are composited back — so the labels, the letters and the
//! panel behind the canvas survive untouched.

use super::theme;
use crate::model::{Align, Document, Element, ElementId, Node, RelationId, VAlign};
use crate::ontology::{End, Layer, LineStyle};
use crate::shapes::{self, CurvePrimitive, Point};
use ratatui::prelude::*;
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Context, Line as CLine, Points};

/// What the label under the cursor is being typed into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Element(ElementId),
    /// One of a relation's three nodes.
    Relation(RelationId, Node),
    /// The diagram itself: its page, grid, ground and the looks that apply to everything.
    Diagram,
    /// The picked set, in visual mode: what the shapes share, set on all of them at once.
    Picked,
}

pub struct Scene<'a> {
    pub doc: &'a Document,
    pub cursor: Option<ElementId>,
    pub focus_rel: Option<RelationId>,
    /// Which of the focused relation's nodes the cursor is on.
    pub focus_node: Node,
    /// The element a relation is being drawn from.
    pub holding: Option<ElementId>,
    /// A line the mouse is pulling out of a shape, as the places it passes through: the
    /// line that would be made if it were let go now. Drawn in place of the straight line
    /// from the held element to the cursor, which is all a key can say.
    pub pulled: Option<&'a [Point]>,
    pub picked: &'a [ElementId],
    pub camera: (f64, f64),
    /// How many cells of the diagram one cell of the screen shows, across and down: 1 at
    /// full size, and 2 or 4 looked at from further off ([`Scene::overview`]).
    pub zoom: f64,
    /// `f` is pending: every element wears its letter.
    pub letters: Option<&'a [(ElementId, char)]>,
    /// A label being typed, and what it reads so far.
    pub insert: Option<(Target, &'a str)>,
    /// A note's words are being edited: where its cursor is — a line of what is typed,
    /// and a character of that line — and whether it is typing (INSERT) or moving (NORMAL).
    pub caret: Option<((usize, usize), bool)>,
    /// The stretch of those words marked with the mouse, both ends counted: tinted, and
    /// what is typed takes its place.
    pub marked: Option<((usize, usize), (usize, usize))>,
    /// Whether a cursor is on just now: it blinks (`input::blink`).
    pub blink: bool,
    /// The whole of what is being typed is selected — a double click on a label — and
    /// the next character typed takes its place: it is drawn as a selection is, with
    /// the cursor after it.
    pub selected: bool,
    /// Relations the rules refuse.
    pub refused: &'a [RelationId],
    /// An element being reshaped: which of its eight handles the cursor is on, and whether
    /// that handle is in hand.
    pub reshape: Option<(ElementId, usize, bool)>,
    /// Whether shape labels are written. The PNG renderer leaves them out and sets them in
    /// each shape's own font instead; the screen always writes them.
    pub labels: bool,
    /// Faint dots marking the canvas, so an empty diagram still reads as a surface with a
    /// position on it. Aligned to the world, so they scroll with everything else.
    pub grid: bool,
    /// How the diagram is drawn: line art, or braille.
    pub ink: super::wire::Ink,
    /// Which characters the line ink may reach for; nothing to the braille.
    pub glyphs: super::wire::Glyphs,
    /// What the shapes here refer to on the tab's other layers, already looked up — the
    /// canvas sees one layer and cannot ask.
    pub refs: &'a [Chip],
    /// The shape whose schema is open in its dialog, if one is: its marker points down.
    pub open_schema: Option<ElementId>,
    /// The shapes whose details are written under them — the schema's marker, the status,
    /// the references — or `None` for every shape's. The app says which (`App::detailed`);
    /// a picture has them all.
    pub details: Option<&'a [ElementId]>,
    /// Whether a fill of `auto` is laid: a grouping's wash, a thing's own ground, the hatch
    /// where groupings cross. The screen lays them; the cells a picture is rasterised from
    /// do not — they are drawn in the screen's colours and set on the picture's own ground,
    /// light or dark, and a wash mixed for one is a patch on the other.
    pub fills: bool,
}

/// A reference, as it is written under the shape that makes it: an arrow leaving the layer,
/// and what it points at, in that layer's colour — or in red, if the rules refuse it or the
/// target is gone. Not a line, on purpose: the thing it points at is not on this layer to be
/// drawn to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub on: ElementId,
    pub layer: Layer,
    pub text: String,
    pub broken: bool,
}

/// The mark that opens a chip.
pub const REFERS: &str = "⇢";

/// A chip as it is written, and where: its text, mark and all, and the cell it starts at.
pub struct Placed {
    pub x: f64,
    pub y: f64,
    pub text: String,
}

impl Placed {
    /// Whether a place on the diagram is on these words.
    pub fn holds(&self, at: (f64, f64)) -> bool {
        at.1 == self.y && at.0 >= self.x && at.0 < self.x + self.text.chars().count() as f64
    }
}

/// The marker under a shape that has a schema — an entity's attributes, an object type's
/// properties — and the count of them: closed it points at the shape's side, open it points
/// down at the dialog that hangs from it. Written for every shape that *takes* rows, with
/// none yet too: it is how the first one is added.
pub fn schema_chip(e: &Element, open: bool) -> Option<String> {
    e.takes_rows().then(|| {
        let n = e.properties.len();
        format!("{} schema{}", if open { "▾" } else { "▸" }, if n == 0 { String::new() } else { format!(" · {n}") })
    })
}

/// How many rows under a shape are taken before its schema's marker: one for the word its
/// status is said in (`Status::said`), when it says one — written first, right under the
/// shape, since it is about the shape and the schema is about what is in it.
fn status_rows(e: &Element) -> f64 {
    if e.status.said().is_some() { 1.0 } else { 0.0 }
}

/// The row a shape's schema marker is written on: the first under it, or the second when
/// the shape's status has the first.
pub fn schema_row(e: &Element) -> f64 {
    e.bottom() + 1.0 + status_rows(e)
}

/// Where a shape's chips are written: under it, one after another, kept to the shape's own
/// width — a chip that would run past the shape's right edge starts the next row instead,
/// indented, so the rows read as one list hanging from the shape and not as a second line
/// of something else. One per chip, in the chips' order. Not a hard wrap: a name longer than
/// the shape is wide is written whole, on a row of its own, and runs past the edge.
///
/// The one place it is decided: the draw writes them here, and a click finds one here.
/// (They ran on along one row once, as far as there were references — under a database
/// that stores a dozen tables, across its neighbours.)
pub fn place_chips(e: &Element, chips: &[&Chip]) -> Vec<Placed> {
    let (left, right, indent) = (e.x + 1.0, e.right(), 2.0);
    // Under the schema's marker, where the shape has one: that row is its own.
    let top = e.bottom() + 1.0 + status_rows(e) + if e.takes_rows() { 1.0 } else { 0.0 };
    let (mut x, mut y) = (left, top);
    let mut first_on_row = true;
    let mut out = Vec::new();
    for chip in chips {
        let text = format!("{REFERS} {}", chip.text);
        let w = text.chars().count() as f64;
        // Not the first on its row, and it would not fit: the next row, indented.
        if !first_on_row && x + w > right {
            x = left + indent;
            y += 1.0;
        }
        out.push(Placed { x, y, text });
        x += w + 2.0;
        first_on_row = false;
    }
    out
}

/// How many rows are written under a shape: its schema's marker, and its chips.
pub fn chip_rows(e: &Element, chips: &[&Chip]) -> usize {
    place_chips(e, chips).last().map_or(status_rows(e) as usize + if e.takes_rows() { 1 } else { 0 }, |p| (p.y - e.bottom()) as usize)
}

/// How far a sketched outline wanders on screen, in cells: under half a cell, so a shape
/// still reads as the box it is, and the wobble shows in the braille.
const SKETCH: f64 = 0.35;

/// How far a grouping's wash is from the ground toward its layer's colour: enough to tell
/// it from the ground beside it, and little enough that the dimmest words set on it — a
/// kind's tag — still read.
const WASH: f64 = 0.16;
/// The same for a thing's own ground, where its fill is `auto`: well past the wash, so a
/// thing is the most solid mark on the screen and what holds it stays behind it.
const CARD: f64 = 0.22;
/// The same for a fill that was given a colour: a third, so the label reads over it.
const OWN: f64 = 0.35;
/// How solid a grouping's outline is beside a thing's, once its wash says where it ends: a
/// boundary is read after the things it bounds. As the clean picture has it.
const BOUNDARY: u32 = 65;
/// A ground moved `much` of the way toward a layer's colour — by the same step whatever
/// the colour. The fractions above were set against infrastructure's green; a brighter
/// accent at the same fraction is a lighter ground (application's is the ink itself, and
/// a kind's tag on it fell well under the contrast a test holds it to), so an accent
/// further from the ground than [`STEP`] is mixed that much less.
fn toward(below: [u8; 3], accent: [u8; 3], much: f64) -> [u8; 3] {
    let far = (0..3).map(|i| (accent[i] as f64 - below[i] as f64).abs()).fold(0.0, f64::max);
    crate::ontology::mix(below, accent, much * (STEP / far.max(STEP)))
}
/// How far the furthest channel of the accent the fractions were set against is from the
/// dark ground: green's, 192 over 40.
const STEP: f64 = 152.0;
/// How many cells apart a hatch's lines are along a row, and when three groupings or more
/// are stacked.
const HATCH: (i64, i64) = (4, 2);

impl Widget for Scene<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.render_with_images(area, buf, &mut Default::default());
    }
}

impl Scene<'_> {
    pub fn render_with_images(self, area: Rect, buf: &mut Buffer, graphics: &mut crate::graphics::Graphics) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        if self.zoom > 1.0 {
            return self.overview(area, buf, graphics);
        }
        let (cx, cy) = self.camera;
        let (w, h) = (area.width as f64, area.height as f64);
        let flip = move |y: f64| 2.0 * cy + h - y;

        let page = &self.doc.metadata.page;
        // The ground: the diagram's own colour under everything, when it has one.
        if let Some(bg) = page.background {
            let ground = Style::new().bg(theme::colour(bg));
            for y in area.top()..area.bottom() {
                for x in area.left()..area.right() {
                    buf[(x, y)].set_style(ground);
                }
            }
        }
        self.lay(area, buf, graphics);
        if self.grid {
            let dot = Style::new().fg(page.grid_color.map(theme::colour).unwrap_or(theme::t().grid));
            let (grid_x, grid_y) = page.grid_step();
            // A shape is opaque: the dots stop at its edge, the way a filled shape on a
            // whiteboard hides the grid behind it. A grouping is open, and shows them.
            let solid: Vec<&crate::model::Element> = self
                .doc
                .elements
                .iter()
                .filter(|e| self.doc.element_visible(e.id) && !e.kind.is_composite() && e.kind.shape() != crate::ontology::Shape::Text)
                .collect();
            let lines = page.grid_style.ruled_on_screen();
            for y in area.top()..area.bottom() {
                let wy = (y - area.y) as i64 + cy as i64;
                let on_row = wy.rem_euclid(grid_y) == 0;
                if !on_row && !lines {
                    continue;
                }
                for x in area.left()..area.right() {
                    let wx = (x - area.x) as i64 + cx as i64;
                    let on_col = wx.rem_euclid(grid_x) == 0;
                    if !on_row && !on_col {
                        continue;
                    }
                    let inside = solid.iter().any(|e| e.contains((wx as f64, wy as f64)));
                    if inside {
                        continue;
                    }
                    // Ruled: a rule along the row, one down the column, a cross where they
                    // meet — box drawing, in the grid's colour, faint by being thin.
                    let mark = match (lines, on_row, on_col) {
                        (false, true, true) => "·",
                        (false, ..) => continue,
                        (true, true, true) => "┼",
                        (true, true, false) => "─",
                        (true, false, true) => "│",
                        (true, false, false) => continue,
                    };
                    buf[(x, y)].set_symbol(mark);
                    buf[(x, y)].set_style(dot);
                }
            }
        }

        self.hatch(area, buf);
        if self.ink == super::wire::Ink::Lines {
            super::wire::paint(&self, area, buf);
        } else {
            let mut scratch = Buffer::empty(area);
            let canvas = Canvas::default()
                .marker(Marker::Braille)
                .x_bounds([cx, cx + w])
                .y_bounds([cy, cy + h])
                .paint(|ctx| self.paint(ctx, flip));
            canvas.render(area, &mut scratch);
            for y in area.top()..area.bottom() {
                for x in area.left()..area.right() {
                    let cell = &scratch[(x, y)];
                    if cell.symbol() != " " {
                        buf[(x, y)].set_symbol(cell.symbol());
                        buf[(x, y)].set_fg(cell.fg);
                    }
                }
            }
        }
        self.text(area, buf);
    }
}

impl Scene<'_> {
    /// The diagram from further off: `zoom` cells of it to each cell of the screen. The
    /// outlines and the lines are the same geometry drawn into a wider window, in braille
    /// whatever the ink — line art is a glyph a cell and has nothing smaller to draw with.
    /// Of the words only a shape's name is written, cut to what its shape is wide enough
    /// for at this size; its kind, its references and the labels on lines are left out, as
    /// too small to set. The cursor's shape and the picked ones are marked as at full size.
    fn overview(&self, area: Rect, buf: &mut Buffer, graphics: &mut crate::graphics::Graphics) {
        let z = self.zoom;
        let (cx, cy) = self.camera;
        let (w, h) = (area.width as f64 * z, area.height as f64 * z);
        let flip = move |y: f64| 2.0 * cy + h - y;
        if let Some(bg) = self.doc.metadata.page.background {
            let ground = Style::new().bg(theme::colour(bg));
            for y in area.top()..area.bottom() {
                for x in area.left()..area.right() {
                    buf[(x, y)].set_style(ground);
                }
            }
        }
        self.lay(area, buf, graphics);
        self.hatch(area, buf);
        let mut scratch = Buffer::empty(area);
        Canvas::default().marker(Marker::Braille).x_bounds([cx, cx + w]).y_bounds([cy, cy + h]).paint(|ctx| self.paint(ctx, flip)).render(area, &mut scratch);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &scratch[(x, y)];
                if cell.symbol() != " " {
                    buf[(x, y)].set_symbol(cell.symbol());
                    buf[(x, y)].set_fg(cell.fg);
                }
            }
        }
        // The screen cell a place of the diagram falls in, from the area's corner.
        let col = |wx: f64| ((wx - cx) / z).floor() as i64;
        let row = |wy: f64| ((wy - cy) / z).floor() as i64;
        let within = |x: i64, y: i64| x >= 0 && y >= 0 && x < area.width as i64 && y < area.height as i64;
        let picked_tint = theme::fade(theme::t().green, 28, self.ground());
        // One screen cell in for each box a name is under: a name is one row here.
        let clear = self.headroom((z, z), |_| z);
        for e in self.doc.elements_in_order() {
            if !self.doc.element_visible(e.id) {
                continue;
            }
            let (x0, x1, y0, y1) = (col(e.x), col(e.right()), row(e.y), row(e.bottom()));
            let composite = e.kind.is_composite();
            let on = self.cursor == Some(e.id) && self.focus_rel.is_none();
            let picked = self.picked.contains(&e.id);
            if (on || picked) && !composite && e.image.is_none() {
                let tint = if on { theme::t().hilite } else { picked_tint };
                for y in (y0 + 1)..y1 {
                    for x in (x0 + 1)..x1 {
                        if within(x, y) {
                            buf[(area.x + x as u16, area.y + y as u16)].set_bg(tint);
                        }
                    }
                }
            }
            let room = (x1 - x0 - 1).max(0) as usize;
            // A name is one row here, set a character a cell: a label's line breaks and
            // tabs are spaces. A `\n` written into a cell went to the terminal as one —
            // the cursor went down a row, everything after it on the frame landed a row
            // below where it was meant, and what was left there was never drawn over:
            // panning zoomed out left a trail of the names of notes.
            let one = e.label.split_whitespace().collect::<Vec<_>>().join(" ");
            if one.is_empty() || room < 2 {
                continue;
            }
            let name: String = super::chrome::fit(&one, room);
            // A grouping's name on its top edge, at the left; a shape's in its middle — or
            // as near that as is on screen, as at full size ([`kept`]), here in screen cells.
            let (x, y) = match composite {
                true => (x0 + 1, y0),
                false => (x0 + 1 + (room - name.chars().count()) as i64 / 2, (y0 + y1) / 2),
            };
            let (in_x, in_y) = clear.get(&e.id).map_or((0.0, 0.0), |c| ((c.0 / z).ceil(), (c.1 / z).ceil()));
            let top = if composite { y0 } else { y0 + 1 };
            let x = kept(x as f64, name.chars().count() as f64, ((x0 + 1) as f64, x1 as f64), (in_x, area.width as f64)) as i64;
            let y = kept(y as f64, 1.0, (top as f64, y1 as f64), (in_y, area.height as f64)) as i64;
            let style = match (on, picked) {
                (true, _) => Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold(),
                (_, true) => Style::new().fg(theme::t().inverse).bg(theme::t().green).bold(),
                _ if composite => Style::new().fg(theme::t().muted),
                _ => Style::new().fg(theme::t().ink),
            };
            for (i, ch) in name.chars().enumerate() {
                if within(x + i as i64, y) {
                    buf[(area.x + (x + i as i64) as u16, area.y + y as u16)].set_symbol(&ch.to_string()).set_style(style);
                }
            }
        }
    }

    /// Where a shape's kind is written, if it is written inside: top centre of its first
    /// row, kept on screen as [`kept`] keeps it.
    fn tag_kept(&self, e: &Element, view_x: (f64, f64), view_y: (f64, f64)) -> Option<(f64, f64)> {
        if !e.tag_fits() {
            return None;
        }
        let tw = e.tag().chars().count() as f64;
        Some((kept(e.x + (e.w - tw) / 2.0, tw, (e.x + 1.0, e.right()), view_x), kept(e.y + 1.0, 1.0, (e.y + 1.0, e.bottom()), view_y)))
    }

    /// How far a shape's words are moved from where they are set, across and down, to be
    /// kept on screen: run off the view, they are written at its edge (`kept`), and under
    /// its kind where that was moved down. The one place it is decided — the draw moves
    /// them by it, and a click in words being edited is read by it
    /// ([`Scene::edit_moved`]). A click once read the words where they were set while the
    /// draw had moved them: in a note wider than the screen it landed letters to the left
    /// of the pointer, as far as the words had been slid back into view.
    fn words_moved(&self, e: &Element, lines: &Lines, view_x: (f64, f64), view_y: (f64, f64)) -> (f64, f64) {
        let inside = ((e.x + 1.0, e.right()), (e.y + 1.0, e.bottom()));
        let under = self.tag_kept(e, view_x, view_y).and_then(|(_, y)| (y != e.y + 1.0).then_some(y + 1.0));
        let left = lines.iter().map(|l| l.0).fold(f64::INFINITY, f64::min);
        let right = lines.iter().map(|l| l.0 + l.2.chars().count() as f64).fold(f64::NEG_INFINITY, f64::max);
        let top = lines.first().map_or(0.0, |l| l.1);
        let dx = kept(left, right - left, inside.0, view_x) - left;
        let dy = kept(top, lines.len() as f64, inside.1, (under.unwrap_or(view_y.0), view_y.1)) - top;
        (dx, dy)
    }

    /// How far the words of the shape being edited are moved on screen in `area`, as the
    /// draw moves them: what a click there is read by
    /// (`edit_place`). Nothing while no shape's words are edited, or looked at from further
    /// off, where words are not written.
    pub fn edit_moved(&self, area: Rect) -> (f64, f64) {
        let (Some((Target::Element(id), label)), Some((at, _))) = (self.insert, self.caret) else { return (0.0, 0.0) };
        let Some(e) = self.doc.element(id).filter(|e| self.zoom <= 1.0 && !self.selected && !e.kind.is_composite()) else { return (0.0, 0.0) };
        let (in_x, in_y) = self.headroom((2.0, 1.0), |b| if b.label.is_empty() { 1.0 } else { 2.0 }).get(&id).copied().unwrap_or((0.0, 0.0));
        let (cx, cy) = self.camera;
        let (lines, _) = edit_lines(e, label, at);
        self.words_moved(e, &lines, (cx + in_x, cx + area.width as f64), (cy + in_y, cy + area.height as f64))
    }

    /// How far in from the view's left and top edges each shape's words are kept, when they
    /// are kept on screen ([`kept`]): past the kind and name of every box the shape is
    /// drawn in whose own are held at that edge. Without it a network's name and its
    /// account's are written on the same cells as soon as both run off the top.
    ///
    /// `step` is what one box takes across and down, and `rows` how many rows a box's words
    /// are, all in the diagram's cells. Across, only a box cut by the left edge is moved
    /// in, by a step for each box round it — the indent the boxes have when all of them
    /// are in view. Down, every shape is kept under the boxes held above it.
    ///
    /// "Drawn in" is the outline wholly inside the box's, and nothing more: this is where
    /// words are written, not what the diagram says — that is `Document::held`'s.
    fn headroom(&self, step: (f64, f64), rows: impl Fn(&Element) -> f64) -> std::collections::HashMap<ElementId, (f64, f64)> {
        let (cx, cy) = self.camera;
        let within = |e: &Element, b: &Element| b.id != e.id && b.x <= e.x && b.y <= e.y && b.right() >= e.right() && b.bottom() >= e.bottom();
        // The widest first, so that a box is asked about after every box it is in.
        let mut boxes: Vec<&Element> = self.doc.elements.iter().filter(|e| e.kind.is_composite() && self.doc.element_visible(e.id)).collect();
        boxes.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
        // Each box done so far, and whether its words are held at the top of the view.
        let mut done: Vec<(&Element, bool)> = Vec::new();
        let mut room = std::collections::HashMap::new();
        let clear_of = |e: &Element, done: &[(&Element, bool)]| {
            let round: Vec<&(&Element, bool)> = done.iter().filter(|(b, _)| within(e, b)).collect();
            let across = if e.kind.is_composite() && e.x < cx { step.0 * round.len() as f64 } else { 0.0 };
            let down: f64 = round.iter().filter(|(_, held)| *held).map(|(b, _)| step.1 * rows(b)).sum();
            (across, down)
        };
        for b in boxes {
            let clear = clear_of(b, &done);
            room.insert(b.id, clear);
            done.push((b, b.y < cy + clear.1 && b.bottom() > cy));
        }
        for e in self.doc.elements.iter().filter(|e| !e.kind.is_composite() && self.doc.element_visible(e.id)) {
            let clear = clear_of(e, &done);
            if clear != (0.0, 0.0) {
                room.insert(e.id, clear);
            }
        }
        room
    }

    /// The grounds, under everything: each grouping's wash, the hatch where groupings cross,
    /// and each thing's own fill — background colours, so the outlines, the lines and the
    /// words are drawn on them and none is hidden. At any zoom: a cell is a cell.
    ///
    /// A wash reaches the cell its outline is drawn in. The outline runs through the middle
    /// of that cell, so the colour stands half a cell past it: a cell has one background,
    /// and stopping a cell short would leave a rim of the ground inside every box.
    fn lay(&self, area: Rect, buf: &mut Buffer, graphics: &mut crate::graphics::Graphics) {
        let z = self.zoom.max(1.0);
        let (cx, cy) = self.camera;
        // The screen cell a place of the diagram is in, as the words and the overview have
        // it, and so unclipped: a wash runs off the screen, and is cut to it below.
        let cell = |w: f64, c: f64| if z > 1.0 { ((w - c) / z).floor() as i64 } else { (w - c).round() as i64 };
        let cols = |a: f64, b: f64| cell(a, cx).max(0)..(cell(b, cx) + 1).min(area.width as i64);
        let rows = |a: f64, b: f64| cell(a, cy).max(0)..(cell(b, cy) + 1).min(area.height as i64);
        let at = |x: i64, y: i64| (area.x + x as u16, area.y + y as u16);
        let rgb = |c: Color| match c {
            Color::Rgb(r, g, b) => [r, g, b],
            _ => [0, 0, 0],
        };
        let ground = rgb(self.ground());
        let light = theme::mode() == theme::Mode::Light;
        let seen = |e: &Element| self.doc.element_visible(e.id);
        let solid = |e: &Element| e.drawn_opacity() as f64 / 100.0;
        // What a thing or a grouping is coloured by: its own colour, or its layer's.
        let accent = |e: &Element| rgb(e.color.map(theme::colour).unwrap_or_else(|| theme::layer_color(e.kind.layer())));

        if self.fills {
            let mut washes: Vec<(&Element, [u8; 3])> = Vec::new();
            for (g, laid) in self.doc.grounds(seen) {
                let below = washes.iter().rev().find(|(o, _)| o.contains(g.center())).map_or(ground, |(_, c)| *c);
                let colour = match laid {
                    crate::model::Ground::Page => ground,
                    crate::model::Ground::Tint => toward(ground, accent(g), WASH),
                    crate::model::Ground::Own(c) => crate::ontology::mix(ground, c.on(light), OWN),
                };
                let colour = crate::ontology::mix(below, colour, solid(g));
                for y in rows(g.y, g.bottom()) {
                    for x in cols(g.x, g.right()) {
                        buf[at(x, y)].set_bg(Color::Rgb(colour[0], colour[1], colour[2]));
                    }
                }
                washes.push((g, colour));
            }
        }

        // The things, in their order: each a ground of its own, over whatever it stands on —
        // its layer's colour where its fill is `auto`, the colour it was given at a third.
        // Row by row between the outermost places of its outline, so an ellipse is filled
        // as an ellipse and not as the box around it.
        for e in self.doc.elements_in_order() {
            if !seen(e) || e.kind.is_composite() || matches!(e.kind.shape(), crate::ontology::Shape::Text | crate::ontology::Shape::Dashed | crate::ontology::Shape::StickFigure) {
                continue;
            }
            if let Some(image) = &e.image {
                let (left, top) = (cell(e.x, cx) + 1, cell(e.y, cy) + 1);
                let (right, bottom) = (cell(e.right(), cx), cell(e.bottom(), cy));
                if left.max(0) >= right.min(area.width as i64) || top.max(0) >= bottom.min(area.height as i64) {
                    continue;
                }
                let id = graphics.place(e.id, image, e.drawn_opacity(), (right - left, bottom - top));
                for y in top.max(0)..bottom.min(area.height as i64) {
                    for x in left.max(0)..right.min(area.width as i64) {
                        let c = &mut buf[at(x, y)];
                        if let Some(id) = id {
                            crate::graphics::paint(c, id, x - left, y - top);
                            continue;
                        }
                        let below = if c.bg == Color::Reset { ground } else { rgb(c.bg) };
                        let sample = |offset| {
                            let u = ((x - left) as f64 + 0.5) / (right - left) as f64;
                            let v = ((y - top) as f64 + offset) / (bottom - top) as f64;
                            let [r, g, b, a] = image.sample(u, v).0;
                            let [r, g, b] = crate::ontology::mix(below, [r, g, b], a as f64 / 255.0 * solid(e));
                            Color::Rgb(r, g, b)
                        };
                        c.set_symbol("▀").set_fg(sample(0.25)).set_bg(sample(0.75));
                    }
                }
                continue;
            }
            let (colour, much, own) = match e.fill {
                crate::model::Fill::None => continue,
                crate::model::Fill::Auto if !self.fills => continue,
                crate::model::Fill::Auto => (accent(e), CARD, false),
                crate::model::Fill::Colour(c) => (c.on(light), OWN, true),
            };
            let mut spans: std::collections::BTreeMap<i64, (i64, i64)> = std::collections::BTreeMap::new();
            for p in shapes::rim(&self.doc.metadata.page, e) {
                let (x, y) = (cell(p.0, cx), cell(p.1, cy));
                let s = spans.entry(y).or_insert((x, x));
                *s = (s.0.min(x), s.1.max(x));
            }
            for (y, (x0, x1)) in spans {
                if y < 0 || y >= area.height as i64 {
                    continue;
                }
                for x in x0.max(0)..(x1 + 1).min(area.width as i64) {
                    let c = &mut buf[at(x, y)];
                    let below = match c.bg {
                        Color::Rgb(r, g, b) => [r, g, b],
                        _ => ground,
                    };
                    // A colour that was given is mixed as given; the layer's by the step.
                    let t = if own { crate::ontology::mix(below, colour, much * solid(e)) } else { toward(below, colour, much * solid(e)) };
                    if c.symbol() == "▀" || c.symbol().starts_with(crate::graphics::PLACEHOLDER) { c.set_symbol(" "); }
                    c.set_bg(Color::Rgb(t[0], t[1], t[2]));
                }
            }
        }
    }

    /// Where groupings cross, a hatch, as the clean picture has it and by its count
    /// (`clean::crossings`): one set of diagonals where two cross, the second across them
    /// where a third crosses either, and closer past that. In the grouping's colour, held
    /// back, and a glyph in a cell — whatever is drawn there later, an outline, a line or a
    /// word, takes the cell from it. Laid after the grid, which would take its cells: a
    /// hatch four cells apart and a grid four cells apart meet on every fourth row.
    fn hatch(&self, area: Rect, buf: &mut Buffer) {
        if !self.fills {
            return;
        }
        let z = self.zoom.max(1.0);
        let (cx, cy) = self.camera;
        let cell = |w: f64, c: f64| if z > 1.0 { ((w - c) / z).floor() as i64 } else { (w - c).round() as i64 };
        let cols = |a: f64, b: f64| cell(a, cx).max(0)..(cell(b, cx) + 1).min(area.width as i64);
        let rows = |a: f64, b: f64| cell(a, cy).max(0)..(cell(b, cy) + 1).min(area.height as i64);
        let rgb = |c: Color| match c {
            Color::Rgb(r, g, b) => [r, g, b],
            _ => [0, 0, 0],
        };
        let seen = |e: &Element| self.doc.element_visible(e.id);
        let all: Vec<&Element> = {
            let mut v: Vec<&Element> = self.doc.elements.iter().filter(|e| e.kind.is_composite() && seen(e)).collect();
            v.sort_by(|a, b| (b.w * b.h).partial_cmp(&(a.w * a.h)).unwrap_or(std::cmp::Ordering::Equal));
            v
        };
        let rects: Vec<(f64, f64, f64, f64)> = all.iter().map(|g| (g.x, g.y, g.right(), g.bottom())).collect();
        for (r, depth) in crate::clean::crossings(&rects) {
            let mid = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
            let Some(top) = all.iter().rposition(|g| mid.0 > g.x && mid.0 < g.right() && mid.1 > g.y && mid.1 < g.bottom()) else { continue };
            let gap = if depth > 2 { HATCH.1 } else { HATCH.0 };
            for y in rows(r.1, r.3) {
                for x in cols(r.0, r.2) {
                    // By the diagram's cells and not the screen's, so the hatch moves
                    // with what it is on.
                    let (wx, wy) = (x + (cx / z).floor() as i64, y + (cy / z).floor() as i64);
                    let rise = (wx + wy).rem_euclid(gap) == 0;
                    let fall = depth > 1 && (wx - wy).rem_euclid(gap) == 0;
                    let mark = match (rise, fall) {
                        (true, true) => "╳",
                        (true, false) => "╱",
                        (false, true) => "╲",
                        (false, false) => continue,
                    };
                    let c = &mut buf[(area.x + x as u16, area.y + y as u16)];
                    let under = rgb(match c.bg { bg @ Color::Rgb(..) => bg, _ => self.ground() });
                    let own = all[top].color.map(theme::colour).unwrap_or_else(|| theme::layer_color(all[top].kind.layer()));
                    let ink = crate::ontology::mix(under, rgb(own), 0.4);
                    c.set_symbol(mark);
                    c.set_fg(Color::Rgb(ink[0], ink[1], ink[2]));
                }
            }
        }
    }

    /// The ground a place on the screen was given — a wash, a thing's fill — or the
    /// diagram's own where nothing was laid: what a label's band and a faded colour are
    /// mixed toward, so that neither is a patch of the page on a wash.
    fn ground_under(&self, buf: &Buffer, at: Option<(u16, u16)>) -> Color {
        match at.map(|p| buf[p].bg) {
            Some(c @ Color::Rgb(..)) => c,
            _ => self.ground(),
        }
    }

    /// The terminal's ground under this diagram: its own colour, or the theme's.
    fn ground(&self) -> Color {
        self.doc.metadata.page.background.map(theme::colour).unwrap_or(theme::t().ground)
    }

    /// What a relation is drawn in: bright when focused, red when refused, else its own.
    pub(crate) fn relation_colour(&self, r: &crate::model::Relation) -> Color {
        let n = r.notation();
        if self.focus_rel == Some(r.id) {
            theme::t().bright
        } else if self.picked.contains(&r.from) && self.picked.contains(&r.to) {
            // A line between two picked shapes is the set's: it moves whole when they do.
            theme::t().green
        } else if self.refused.contains(&r.id) {
            theme::t().red
        } else {
            theme::fade(n.color.map(theme::colour).unwrap_or(theme::t().structure), n.opacity, self.ground())
        }
    }

    pub(crate) fn colour_of(&self, id: ElementId, layer: Layer) -> Color {
        // A picked shape is green whether or not the cursor is on it: the cursor is said by
        // the yellow inside it, and what is picked by its outline, so that neither hides
        // the other on the one shape that is both.
        if self.picked.contains(&id) {
            theme::t().green
        } else if self.cursor == Some(id) && self.focus_rel.is_none() {
            theme::t().yellow
        } else if self.holding == Some(id) {
            theme::t().green
        } else if self.cursor == Some(id) {
            theme::t().bright
        } else {
            let e = self.doc.element(id);
            let own = e.and_then(|e| e.color).map(theme::colour).unwrap_or_else(|| theme::layer_color(layer));
            // A grouping's outline is held back where its wash is laid: the wash says where
            // it ends, and the solid outlines are the things'. A colour it was given is kept.
            let boundary = self.fills && e.is_some_and(|e| e.kind.is_composite() && e.color.is_none());
            let solid = e.map_or(100, |e| e.drawn_opacity()) as u32 * if boundary { BOUNDARY } else { 100 } / 100;
            theme::fade(own, solid as u8, self.ground())
        }
    }

    fn paint(&self, ctx: &mut Context, flip: impl Fn(f64) -> f64 + Copy) {
        let page = &self.doc.metadata.page;
        // Relations first, so an outline drawn over a line wins the cell; in layer order,
        // and never one on a hidden layer or to a hidden shape.
        for r in self.doc.relations_in_order() {
            if !self.doc.relation_visible(r.id) {
                continue;
            }
            let (Some(a), Some(b)) = (self.doc.element(r.from), self.doc.element(r.to)) else { continue };
            let _ = (a, b);
            let n = r.notation();
            let colour = self.relation_colour(r);
            let Some(pts) = self.doc.route(r) else { continue };
            paint_relation(ctx, &pts, &n, colour, flip);
        }
        // Where lines join: a dot, so that a line turning off a shared run is not read as
        // one crossing it.
        for at in self.doc.junctions() {
            paint_mark(ctx, at, Mark::Joined(theme::t().structure), flip);
        }
        // The relation in hand: where the mouse is pulling it, or else from the held element
        // to wherever the cursor is.
        let hand = crate::ontology::Notation { line: LineStyle::Dashed, tail: End::None, head: End::Arrow, width: 1, color: None, route: crate::ontology::Route::Straight, end_size: crate::ontology::EndSize::Normal, opacity: 100 };
        if let Some(pts) = self.pulled {
            paint_relation(ctx, pts, &hand, theme::t().yellow, flip);
        } else if let (Some(from), Some(to)) = (self.holding, self.cursor)
            && from != to
            && let (Some(a), Some(b)) = (self.doc.element(from), self.doc.element(to))
        {
            let p1 = shapes::edge_point(a.x, a.y, a.w, a.h, b.center());
            let p2 = shapes::edge_point(b.x, b.y, b.w, b.h, a.center());
            paint_relation(ctx, &[p1, p2], &hand, theme::t().yellow, flip);
        }
        // Inside a shape, its eight handles as marks: a diamond at each, a ring where a
        // relation is attached, and the one under the cursor filled — green once in hand.
        if let Some((id, on, held)) = self.reshape
            && let Some(e) = self.doc.element(id)
        {
            for (i, h) in e.handles().into_iter().enumerate() {
                let patched = !self.doc.at_port(id, i).is_empty();
                let mark = match (i == on, held, patched) {
                    (true, true, _) => Mark::Focused(theme::t().green),
                    (true, false, _) => Mark::Focused(theme::t().yellow),
                    (false, _, true) => Mark::Patched(theme::t().aqua),
                    (false, _, false) => Mark::Plain(theme::t().sand),
                };
                paint_mark(ctx, h, mark, flip);
            }
        }
        for e in self.doc.elements_in_order() {
            if !self.doc.element_visible(e.id) {
                continue;
            }
            // No outline: the fill's tint and the label are the shape.
            if !e.outline {
                continue;
            }
            let colour = self.colour_of(e.id, e.kind.layer());
            for prim in shapes::patterned(shapes::drawn(page, e, SKETCH), e.drawn_line()) {
                paint_primitive(ctx, prim, colour, flip);
            }
            // A thicker outline is the same outline drawn again a braille dot out — and, for
            // the thickest, a dot in as well — so it stays the shape it was, only heavier.
            for d in [0.5, -0.5].iter().take(e.stroke.saturating_sub(1) as usize) {
                for prim in shapes::patterned(shapes::drawn_at(page, e, e.x - d, e.y - d / 2.0, e.w + 2.0 * d, e.h + d, SKETCH), e.drawn_line()) {
                    paint_primitive(ctx, prim, colour, flip);
                }
            }
        }
        // The page's edge, dashed and dim, when the diagram is laid out on paper.
        if page.page_view {
            let (w, h) = page.size();
            for (a, b) in [((0.0, 0.0), (w, 0.0)), ((w, 0.0), (w, h)), ((w, h), (0.0, h)), ((0.0, h), (0.0, 0.0))] {
                paint_primitive(ctx, CurvePrimitive::Points(shapes::dashed_line(a, b, 1.5, 1.0)), theme::t().structure, flip);
            }
        }
        // The focused relation again, last and on a layer of its own: a layer is laid over
        // the ones before it a cell at a time, so every cell of its path is its own dots in
        // its own colour — whatever crosses it, runs along it or was drawn after it. In
        // the one layer a cell has one colour, the last painter's: a line crossing the
        // focused one took the crossing, an outline took the cell it ended in, and on a
        // diagram of many lines the one selected could not be followed end to end. Its
        // three nodes go on that layer too, over the line, in braille: a small hollow
        // diamond at each, and at the one the cursor is on a filled diamond inside a ring
        // — a mark you can stand on and see, not a character in a block.
        if let Some(r) = self.focus_rel.and_then(|id| self.doc.relation(id)).filter(|r| self.doc.relation_visible(r.id))
            && let Some(pts) = self.doc.route(r)
        {
            ctx.layer();
            paint_relation(ctx, &pts, &r.notation(), self.relation_colour(r), flip);
            for (node, at) in self.doc.node_marks(r).unwrap_or_default() {
                let on = node == self.focus_node;
                paint_mark(ctx, at, if on { Mark::Focused(theme::t().yellow) } else { Mark::Plain(theme::t().bright) }, flip);
            }
        }
    }

    fn text(&self, area: Rect, buf: &mut Buffer) {
        let (cx, cy) = self.camera;
        let col = |wx: f64| -> Option<u16> {
            let x = (wx - cx).round();
            (x >= 0.0 && x < area.width as f64).then(|| area.x + x as u16)
        };
        let row = |wy: f64| -> Option<u16> {
            let y = (wy - cy).round();
            (y >= 0.0 && y < area.height as f64).then(|| area.y + y as u16)
        };
        // Write `s` at world (wx, wy), clipped to the area.
        let put = |buf: &mut Buffer, wx: f64, wy: f64, s: &str, style: Style| {
            let Some(y) = row(wy) else { return };
            let x = (wx - cx).round() as i64;
            let start = x.max(0) as usize;
            let skip = (start as i64 - x) as usize;
            let s: String = s.chars().skip(skip).collect();
            if s.is_empty() || start as u16 >= area.width {
                return;
            }
            buf.set_stringn(area.x + start as u16, y, &s, (area.width as usize).saturating_sub(start), style);
        };

        // What each shape's words are kept clear of at the view's left and top, and where
        // the view ends: a shape longer than the screen keeps its kind and its name on it.
        let room = self.headroom((2.0, 1.0), |b| if b.label.is_empty() { 1.0 } else { 2.0 });
        let (view_r, view_b) = (cx + area.width as f64, cy + area.height as f64);

        for e in self.doc.elements_in_order() {
            if !self.doc.element_visible(e.id) {
                continue;
            }
            let (in_x, in_y) = room.get(&e.id).copied().unwrap_or((0.0, 0.0));
            let (view_x, view_y) = ((cx + in_x, view_r), (cy + in_y, view_b));
            let on = self.cursor == Some(e.id) && self.labels;
            let composite = e.kind.is_composite();
            let typing = matches!(self.insert, Some((Target::Element(id), _)) if id == e.id);
            let label = match self.insert {
                // As it is typed: its cursor is the editor's, drawn on it below. Handed
                // words with no editor's cursor, the cursor is a block after them.
                Some((Target::Element(id), s)) if id == e.id && (self.selected || self.caret.is_some()) => s.to_string(),
                Some((Target::Element(id), s)) if id == e.id => format!("{s}{}", if self.blink { '█' } else { ' ' }),
                _ => e.label.clone(),
            };
            // The cursor's shape is INVERSE: its inside tinted, its label black on yellow. An
            // outline in a different colour was too subtle to find on a busy diagram.
            if on && !composite && self.focus_rel.is_none() && e.image.is_none() {
                for wy in (e.y as i64 + 1)..(e.bottom() as i64) {
                    for wx in (e.x as i64 + 1)..(e.right() as i64) {
                        if let (Some(x), Some(y)) = (col(wx as f64), row(wy as f64)) {
                            buf[(x, y)].set_bg(theme::t().hilite);
                        }
                    }
                }
            }
            // A picked shape is marked as the cursor's is, in the picking's green: its inside
            // tinted and its name reversed — each as it is picked, so the set can be read off
            // the diagram and not only counted in the footer. (An outline in green alone was
            // the whole of it once, and was as hard to find as the cursor's had been.) The
            // cursor's own marks go over these, on the shape that is both.
            let picked = self.picked.contains(&e.id);
            let picked_tint = theme::fade(theme::t().green, 28, self.ground());
            if picked && !composite && !(on && self.focus_rel.is_none()) && e.image.is_none() {
                for wy in (e.y as i64 + 1)..(e.bottom() as i64) {
                    for wx in (e.x as i64 + 1)..(e.right() as i64) {
                        if let (Some(x), Some(y)) = (col(wx as f64), row(wy as f64)) {
                            buf[(x, y)].set_bg(picked_tint);
                        }
                    }
                }
            }
            // Words being typed are as they are read: the label's own ink and colour on
            // the shape's own ground. Only what is marked, and the cursor, are green.
            let typed = typing && !self.selected;
            let plain = typed || (!on && !picked);
            let label_style = if typing && self.selected {
                // Selected, to be typed over: the colour what is marked is everywhere.
                super::input::marked()
            } else if typed {
                Style::new().fg(theme::t().ink)
            } else if on && self.focus_rel.is_none() {
                Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold()
            } else if picked {
                Style::new().fg(theme::t().inverse).bg(theme::t().green).bold()
            } else if on {
                Style::new().fg(theme::t().bright).bold()
            } else {
                Style::new().fg(theme::t().ink)
            };
            let label_style = dress(label_style, &e.text, plain, self.ground_under(buf, col(e.x + 1.0).zip(row(e.y + 1.0))));
            let tag_style = if on && self.focus_rel.is_none() {
                Style::new().fg(theme::t().ink).bg(theme::t().hilite).bold()
            } else if picked {
                Style::new().fg(theme::t().ink).bg(picked_tint).bold()
            } else {
                // On a ground that was laid — a wash, a thing's fill — the dimmest ink is
                // too near it to read, and the kind is written a step brighter.
                let at = if composite { (e.x + 3.0, e.y) } else { (e.x + e.w / 2.0, e.y + 1.0) };
                let laid = self.ground_under(buf, col(at.0).zip(row(at.1))) != self.ground();
                Style::new().fg(if laid { theme::t().muted } else { theme::t().dim })
            };
            if composite {
                // The kind on the top edge and the name under it, as one block: it stays at
                // the view's edge while the box runs off the left or the top.
                let (tag, name) = (format!(" {} ", e.tag_word()), format!(" {label} "));
                // A name being typed has its row while it is empty too: the cursor is on it.
                let named = typing || !label.is_empty();
                let (wide, tall) = match named {
                    false => (tag.chars().count(), 1.0),
                    true => (tag.chars().count().max(name.chars().count()), 2.0),
                };
                let x = kept(e.x + 2.0, wide as f64, (e.x + 1.0, e.right()), view_x);
                let y = kept(e.y, tall, (e.y, e.bottom()), view_y);
                put(buf, x, y, &tag, tag_style);
                if named {
                    put(buf, x, y + 1.0, &name, label_style);
                }
                // The cursor, where the name is typed in the editor: a block on the
                // character it is on, and after the name while all of it is selected.
                // The box's name is set by this branch and not by the one below, which
                // was the only one that drew a cursor: a grouping's name was typed with
                // nothing to say it was being typed, and selected and empty showed
                // nothing at all. Handed words with no editor, the block is in them.
                if typing && self.blink && (self.selected || self.caret.is_some()) {
                    let at = match self.caret.filter(|_| !self.selected) {
                        Some(((_, at), _)) => at,
                        None => label.chars().count(),
                    };
                    let cx = x + 1.0 + at as f64;
                    match label.chars().nth(at).filter(|c| *c != ' ') {
                        Some(c) => put(buf, cx, y + 1.0, &c.to_string(), Style::new().fg(theme::t().inverse).bg(theme::t().green).bold()),
                        None => put(buf, cx, y + 1.0, "█", Style::new().fg(theme::t().green)),
                    }
                }
            } else {
                // The kind, small, top centre of the first row inside — where every outline,
                // an ellipse's included, has room for it — and never on a plain shape, whose
                // kind is its outline.
                let tag = e.tag();
                if let Some((x, y)) = self.tag_kept(e, view_x, view_y) {
                    put(buf, x, y, &tag, tag_style);
                    if let Some(m) = e.status.mark(false) {
                        put(buf, x + tag.chars().count() as f64 - 1.0, y, m, tag_style.fg(theme::t().red));
                    }
                }
                if self.labels || typing {
                    // The lines move as the block they were set as, so a wrapped name keeps
                    // its shape. A label set outside its shape is not inside to be kept, and
                    // `kept` leaves it.
                    // A note being edited is laid out as it is typed, every character
                    // kept, and its cursor is one of them.
                    let editing = self.caret.filter(|_| typing && !self.selected);
                    let (lines, caret) = match editing {
                        Some((at, _)) => {
                            let (lines, caret) = edit_lines(e, &label, at);
                            (lines, Some(caret))
                        }
                        None => (label_lines(e, &label), None),
                    };
                    let (dx, dy) = self.words_moved(e, &lines, view_x, view_y);
                    for (x, y, l) in &lines {
                        put(buf, x + dx, y + dy, l, label_style);
                    }
                    // The cursor: a block on the character it is on — green while typing,
                    // yellow while moving, as the page's modes are.
                    if let (Some(stretch), Some(_)) = (self.marked, editing) {
                        for (x, y, c) in edit_marked(e, &label, stretch) {
                            put(buf, x + dx, y + dy, &c.to_string(), super::input::marked());
                        }
                    } else if let (true, true, true, Some((x, y, l))) = (typing, self.selected, self.blink, lines.last()) {
                        // All of it selected: the cursor after the last of it. It was
                        // drawn as a selection alone, and nothing said it was being typed.
                        put(buf, x + l.chars().count() as f64 + dx, y + dy, "█", Style::new().fg(theme::t().green));
                    } else if let (Some((cx, cy)), Some((_, typing)), true) = (caret, editing, self.blink) {
                        let under = lines.iter().find(|(x, y, l)| *y == cy && cx >= *x && cx < *x + l.chars().count() as f64).and_then(|(x, _, l)| l.chars().nth((cx - x) as usize));
                        // Green while typing — the words are on the shape's own ground,
                        // so the block is the one green thing there — and yellow while
                        // moving, as the page's NORMAL is.
                        let ground = if typing { theme::t().green } else { theme::t().yellow };
                        match under.filter(|c| *c != ' ') {
                            Some(c) => put(buf, cx + dx, cy + dy, &c.to_string(), Style::new().fg(theme::t().inverse).bg(ground).bold()),
                            // After the last letter, or on a space: a block of its own.
                            None => put(buf, cx + dx, cy + dy, "█", Style::new().fg(ground)),
                        }
                    }
                }
            }
            // On a frame, the layer the shape is of: a chip in the layer's colour on its top
            // edge — in the middle, where every outline has its top, and after a boundary's
            // tag. The colour says it too, and the chip says what the colour means.
            //
            // A shape too small to wear its kind inside wears it there too (`edge_tag`):
            // in the middle of its top edge, always, where it was only said when the
            // pointer rested on the shape. With the layer's chip the two are set side by
            // side as one run, the kind first and a cell of the edge between them, and
            // the run is what is centred.
            let chip = self.doc.layer_mark(e).map(|layer| (format!(" {} ", layer.tag()), layer));
            let edge = self.doc.edge_tag(e);
            let (tw, cw) = (edge.as_ref().map_or(0, |t| t.chars().count()), chip.as_ref().map_or(0, |(c, _)| c.chars().count()));
            let gap = if tw > 0 && cw > 0 { crate::model::EDGE_GAP } else { 0 };
            let mut x = match composite {
                true => e.x + 5.0 + e.tag_word().chars().count() as f64,
                false => e.x + ((e.w - (tw + gap + cw) as f64) / 2.0).floor(),
            };
            if let Some(tag) = &edge {
                put(buf, x, e.y, tag, tag_style);
                if let Some(m) = e.status.mark(false) {
                    put(buf, x + tw as f64 - 2.0, e.y, m, tag_style.fg(theme::t().red));
                }
                x += (tw + gap) as f64;
            }
            if let Some((chip, layer)) = &chip {
                put(buf, x, e.y, chip, Style::new().fg(theme::t().inverse).bg(theme::fade(theme::layer_color(*layer), e.drawn_opacity(), self.ground())).bold());
            }
            if let Some(letters) = self.letters
                && let Some((_, c)) = letters.iter().find(|(id, _)| *id == e.id)
            {
                put(buf, e.x, e.y, &format!(" {c} "), Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold());
            }
        }

        // What each shape refers to, under it: outside the outline — whose last row is
        // `bottom()` itself — so it never fights the label for room, one chip after another
        // and wrapped to the shape's width.
        for e in self.doc.elements_in_order() {
            if !self.doc.element_visible(e.id) || self.details.is_some_and(|only| !only.contains(&e.id)) {
                continue;
            }
            // Its schema first, on a row of its own, in the shape's own layer's colour: it is
            // the shape's, where a reference is to somewhere else.
            let chip = schema_chip(e, self.open_schema == Some(e.id));
            if let Some(text) = &chip {
                put(buf, e.x + 1.0, schema_row(e), text, Style::new().fg(theme::layer_color(e.kind.layer())));
            }
            // That the type is still being tried: a word on a row of its own, right under
            // the shape and over the schema's marker — about the shape, not what is in it,
            // and not said by the outline, which is the shape's.
            if let Some(word) = e.status.said() {
                put(buf, e.x + 1.0, e.bottom() + 1.0, word, Style::new().fg(theme::t().yellow));
            }
            let chips: Vec<&Chip> = self.refs.iter().filter(|c| c.on == e.id).collect();
            for (chip, at) in chips.iter().zip(place_chips(e, &chips)) {
                let colour = if chip.broken { theme::t().red } else { theme::layer_color(chip.layer) };
                put(buf, at.x, at.y, &at.text, Style::new().fg(colour));
            }
        }

        // A relation's three nodes: a label may sit at either end and at the centre, the
        // focused node wears a ◆, and a refusal wears a ⚠ at the centre.
        let spots = self.doc.label_spots();
        for r in self.doc.relations_in_order() {
            if !self.doc.relation_visible(r.id) {
                continue;
            }
            let focused = self.focus_rel == Some(r.id);
            let refused = self.refused.contains(&r.id);
            for node in Node::ALL {
                let Some((px, py)) = self.doc.label_point_in(&spots, r, node) else { continue };
                // Whole while it is being typed; cut short otherwise, on the screen — a
                // sentence written across the diagram hides what it is written over. The
                // picture a render or an export makes has every word.
                let typed = matches!(self.insert, Some((Target::Relation(id, n), _)) if id == r.id && n == node);
                let text = match self.insert {
                    // As it is typed, its cursor in it where the cursor is (`Input::shown`).
                    Some((Target::Relation(id, n), s)) if id == r.id && n == node => Some(s.to_string()),
                    _ if self.labels => self.doc.caption(r, node).map(|t| abbreviated(&t).into_owned()),
                    _ => self.doc.caption(r, node),
                };
                let mut badge = String::new();
                if refused && node == Node::Centre {
                    badge.push('⚠');
                }
                if let Some(t) = text.filter(|t| !t.is_empty()) {
                    if !badge.is_empty() {
                        badge.push(' ');
                    }
                    badge.push_str(&t);
                }
                if badge.is_empty() {
                    continue;
                }
                // The focused node's label is inverse, the same yellow its braille mark wears;
                // labels sit a row above the line so the marks underneath stay whole.
                let plain = (typed && !self.selected) || (!focused && !(refused && node == Node::Centre));
                let style = if typed && self.selected {
                    super::input::marked()
                } else if typed {
                    // As a shape's words are while they are typed: its own ink.
                    Style::new().fg(theme::t().structure)
                } else if focused && node == self.focus_node {
                    Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold()
                } else if refused && node == Node::Centre {
                    Style::new().fg(theme::t().red).bold()
                } else if focused {
                    Style::new().fg(theme::t().bright).bold()
                } else {
                    Style::new().fg(theme::t().structure)
                };
                let (x, y) = line_label_at((px, py), badge.chars().count() as f64);
                // A step brighter on a laid ground, as a kind's tag is.
                let style = if style.fg == Some(theme::t().structure) && self.ground_under(buf, col(x).zip(row(y))) != self.ground() { style.fg(theme::t().muted) } else { style };
                let style = dress(style, &r.text, plain, self.ground_under(buf, col(x).zip(row(y))));
                put(buf, x, y, &badge, style);
                // The cursor in a label being typed is the one green thing in it.
                if let (true, false, Some(at)) = (typed, self.selected, badge.chars().position(|c| c == '█')) {
                    put(buf, x + at as f64, y, "█", Style::new().fg(theme::t().green));
                }
                // All of it selected: the cursor after it, as after a shape's name.
                if typed && self.selected && self.blink {
                    put(buf, x + badge.chars().count() as f64, y, "█", Style::new().fg(theme::t().green));
                }
            }
        }
    }
}

/// The most cells of a line's label the screen writes. Past this it is cut and ends in `…`,
/// and the whole of it is shown beside it while the pointer rests on it or the cursor is on
/// that node ([`abbreviated`]). Wide enough for a name, a role or a cardinality — what a
/// label on a line is for — and not for the paragraph an import brings as a description.
pub const LINE_LABEL: usize = 32;

/// A line's label as the screen writes it: whole if it fits [`LINE_LABEL`] cells, else cut
/// to that many, the last of them `…`. The one place it is cut, for the draw and for the
/// mouse, which has to know how wide the words it came down on are.
pub fn abbreviated(text: &str) -> std::borrow::Cow<'_, str> {
    if text.chars().count() <= LINE_LABEL {
        return text.into();
    }
    super::chrome::fit(text, LINE_LABEL).into()
}

/// Where the words of a line's label start, given the node's `label_point` and how wide
/// the words are: centred on the point and a row above it. Here so that the draw and the
/// mouse — which has to know whether it came down on the words — cannot disagree.
pub fn line_label_at(point: Point, width: f64) -> Point {
    (point.0 - width / 2.0, point.1 - 1.5)
}

/// How many rows from the row its line is drawn on the screen writes a line's label: `on` is
/// the label's place on the line and `moved` how far down it has been dragged. A picture that
/// is not made of cells sets the label by this, so that words dragged onto their line on the
/// screen are on it there too.
///
/// The screen writes the words on a whole row and draws the line on a whole row
/// (`wire`: a point's cell is its nearest), and the two are rounded apart: a line through
/// the middle of a shape three rows high is drawn half a row low, and its label, undragged,
/// is two rows over it. The clean picture set a label on the exact point plus what it was
/// dragged by, and a label dragged two rows down to sit on its line was two rows under it.
pub fn line_label_rows(on: f64, moved: f64) -> f64 {
    line_label_at((0.0, on + moved), 0.0).1.round() - on.round()
}

/// Where words are written so that they stay on screen while their shape does: `at` is
/// where they are set, `len` how many cells they take, `inside` the cells of the shape they
/// may be written in and `view` the cells on screen — one axis at a time, each a first cell
/// and the cell after the last.
///
/// Set where they are if that is on screen. Run off the near edge of the view, they are
/// written at that edge; run off the far edge, against it — and never outside `inside`, so
/// the words leave with the last of their shape and not before. Words that are not set
/// inside their shape — a label moved off it, a name wider than its box — are left where
/// they are: there is no boundary to keep them in.
///
/// The one place this is decided, for the screen at every zoom. A picture shows the whole
/// diagram, so nothing in one is moved.
pub fn kept(at: f64, len: f64, inside: (f64, f64), view: (f64, f64)) -> f64 {
    if at < inside.0 || at + len > inside.1 {
        return at;
    }
    if at < view.0 {
        view.0.min(inside.1 - len)
    } else if at + len > view.1 {
        (view.1 - len).max(inside.0)
    } else {
        at
    }
}

/// Where a label's lines sit inside a shape: wrapped to the box, placed by its alignment.
/// World coordinates, one entry per line — shared with the renderer so a label lands in the
/// same place on screen and in the file.
pub fn label_lines(e: &Element, label: &str) -> Vec<(f64, f64, String)> {
    let inner_w = (e.w as usize).saturating_sub(2 + 2 * e.text.padding as usize).max(1);
    // The width the label wraps to: the shape's inside, or its own, which may be wider.
    let wrap_w = e.text.width.map_or(inner_w, |w| w.max(1) as usize);
    // The kind's tag takes the first row inside a typed shape, so its label starts below it.
    let tag_rows = if e.kind.is_sketch() { 0.0 } else { 1.0 };
    let max_lines = (e.h as usize).saturating_sub(2 + tag_rows as usize + 2 * e.text.padding as usize).max(1);
    let mut lines = if label.contains('\n') {
        // A note's own line breaks are kept: each of its lines is wrapped, or cut, by
        // itself, and an empty one is an empty row.
        let set = |line: &str| match e.text.wrap {
            true => super::chrome::wrap(line, wrap_w),
            false => vec![super::chrome::fit(&line.split_whitespace().collect::<Vec<_>>().join(" "), wrap_w)],
        };
        label.split('\n').flat_map(|line| if line.trim().is_empty() { vec![String::new()] } else { set(line) }).collect()
    } else if e.text.wrap {
        super::chrome::wrap(label, wrap_w)
    } else {
        // One line, cut short: what a label that must not wrap looks like in a small box.
        let one: String = label.split_whitespace().collect::<Vec<_>>().join(" ");
        vec![super::chrome::fit(&one, wrap_w)]
    };
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            last.push('…');
            // The rows that did not fit are the rest of the label: its last row is what
            // says so, and the whole label is what the pointer resting there is shown.
            super::chrome::cut_noted(last, label);
        }
    }
    placed(e, lines)
}

/// A label's rows: where each starts, in the world, and what it says.
pub type Lines = Vec<(f64, f64, String)>;

/// How many rows a label takes in its shape as it is wide now, with none cut: what a note
/// is made tall enough for when its words are kept.
pub fn label_rows(e: &Element, label: &str) -> usize {
    let mut tall = e.clone();
    tall.h = 10_000.0;
    label_lines(&tall, label).len()
}

/// A note's words as they are edited, and where the cursor is among them. As
/// [`label_lines`] sets them — wrapped to the same width, placed by the same alignment —
/// but with every character kept: a row is broken after a space and keeps it, where the
/// set label drops it, so that `at`, a line of the text and a character of that line, is
/// a place on a row. And none is cut: what is typed past the shape's foot is shown there.
pub fn edit_lines(e: &Element, text: &str, at: (usize, usize)) -> (Lines, (f64, f64)) {
    let rows = edit_rows(e, text);
    let caret = rows.iter().enumerate().rev().find(|(_, (n, start, _))| *n == at.0 && at.1 >= *start).map_or((0, 0), |(row, (_, start, _))| (row, at.1 - start));
    let lines = placed(e, rows.into_iter().map(|(_, _, row)| row).collect());
    let (x, y) = lines.get(caret.0).map_or((e.x + 1.0, e.y + 1.0), |l| (l.0, l.1));
    (lines, (x + caret.1 as f64, y))
}

/// A box to edit text in that is no shape of a diagram: `width` cells of text from
/// (`x`, `y`), wrapped, set to the left and from the top. What a dialog's textarea asks
/// [`edit_lines`], [`edit_place`] and [`edit_marked`] with, so that words typed in a
/// dialog wrap, show their cursor and take a click by the one layout a note's do.
pub fn text_box(x: f64, y: f64, width: usize) -> Element {
    let mut scratch = Document::default();
    let id = scratch.add(crate::ontology::ShapeKind::Note, "", x - 1.0, y - 1.0);
    let mut e = scratch.element(id).cloned().expect("just added");
    (e.w, e.h) = (width as f64 + 2.0, 10_000.0);
    e.text = crate::model::TextStyle { align: Align::Left, valign: VAlign::Top, padding: 0, wrap: true, width: None, ..Default::default() };
    e
}

/// The rows a note's words are edited on: each with the line of the text it is of and
/// the character of that line it starts at. The one place they are broken — the draw,
/// the cursor and a click all read these.
fn edit_rows(e: &Element, text: &str) -> Vec<(usize, usize, String)> {
    let inner_w = (e.w as usize).saturating_sub(2 + 2 * e.text.padding as usize).max(1);
    let wrap_w = e.text.width.map_or(inner_w, |w| w.max(1) as usize);
    let mut rows = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let mut start = 0;
        loop {
            let mut end = (start + wrap_w).min(chars.len());
            if end < chars.len()
                && let Some(space) = chars[start..end].iter().rposition(|c| *c == ' ').filter(|_| e.text.wrap)
            {
                end = start + space + 1;
            }
            rows.push((n, start, chars[start..end].iter().collect()));
            if end == chars.len() {
                break;
            }
            start = end;
        }
    }
    rows
}

/// The place in a note's words under a place on the diagram, while they are edited: a
/// line of the text and a character of it — [`edit_lines`] asked the other way. A place
/// over or under the words is on the first or the last row, and one beside a row is at
/// that row's start or just past its end, as a click beside a line is in any editor.
///
/// `moved` is how far the draw moved the words to keep them on screen
/// (`Scene::edit_moved`): the rows are where they were drawn, not where they were set.
pub fn edit_place(e: &Element, text: &str, (x, y): (f64, f64), moved: (f64, f64)) -> (usize, usize) {
    let rows = edit_rows(e, text);
    let lines: Lines = placed(e, rows.iter().map(|(_, _, row)| row.clone()).collect()).into_iter().map(|(x, y, l)| (x + moved.0, y + moved.1, l)).collect();
    let Some(top) = lines.first().map(|l| l.1) else { return (0, 0) };
    // A row set half way between two cells is drawn on the nearer, so that is where it
    // is clicked: the rows' own places are rounded as the draw rounds them.
    let row = ((y.floor() - top.round()).max(0.0) as usize).min(rows.len() - 1);
    let (n, start, words) = &rows[row];
    // A row broken at a space keeps the space; past it is the next row's first letter,
    // so the end of such a row is on the space.
    let broken = rows.get(row + 1).is_some_and(|next| next.0 == *n);
    let last = words.chars().count().saturating_sub(broken as usize);
    (*n, start + ((x.floor() - lines[row].0.round()).max(0.0) as usize).min(last))
}

/// The cells of a note's words that a marked stretch covers, both ends counted, as
/// places on the diagram, each with its character: what the draw tints.
pub fn edit_marked(e: &Element, text: &str, (from, to): ((usize, usize), (usize, usize))) -> Vec<(f64, f64, char)> {
    let rows = edit_rows(e, text);
    let lines = placed(e, rows.iter().map(|(_, _, row)| row.clone()).collect());
    let mut cells = Vec::new();
    for ((n, start, words), (x, y, _)) in rows.iter().zip(&lines) {
        for (i, c) in words.chars().enumerate() {
            if (from..=to).contains(&(*n, start + i)) {
                cells.push((x + i as f64, *y, c));
            }
        }
    }
    cells
}

/// Rows of a label, put where the shape's alignment has them.
fn placed(e: &Element, lines: Vec<String>) -> Vec<(f64, f64, String)> {
    let pad = e.text.padding as f64;
    let tag_rows = if e.kind.is_sketch() { 0.0 } else { 1.0 };
    let n = lines.len() as f64;
    let top = match e.text.valign {
        VAlign::Top => e.y + 1.0 + tag_rows + pad,
        VAlign::Middle => (e.y + e.h / 2.0 - n / 2.0 + 0.5).max(e.y + 1.0),
        VAlign::Bottom => (e.bottom() - 1.0 - n - pad).max(e.y + 1.0),
    };
    lines
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            // A row being edited may end in the space it was broken after.
            let lw = l.trim_end().chars().count() as f64;
            let x = match e.text.align {
                Align::Left => e.x + 1.0 + pad,
                Align::Centre => e.x + (e.w - lw) / 2.0,
                Align::Right => (e.right() - 1.0 - lw - pad).max(e.x + 1.0),
            };
            (x + e.text.offset.0, top + i as f64 + e.text.offset.1, l)
        })
        .collect()
}

/// The terminal's own bold, italic and underline, and the label's colour and band, laid over
/// a base style — the cursor's inverse and the typing green keep their colours, so a label
/// stays findable whatever it wears.
pub fn dress(base: Style, t: &crate::model::TextStyle, plain: bool, ground: Color) -> Style {
    let mut s = base;
    if plain {
        if let Some(c) = t.color {
            s = s.fg(theme::colour(c));
        }
        if t.band {
            s = s.bg(theme::band(ground));
        }
    }
    if t.bold {
        s = s.bold();
    }
    if t.italic {
        s = s.italic();
    }
    if t.underline {
        s = s.underlined();
    }
    s
}

fn paint_primitive(ctx: &mut Context, prim: CurvePrimitive, color: Color, flip: impl Fn(f64) -> f64) {
    match prim {
        CurvePrimitive::Points(points) => {
            let flipped: Vec<Point> = points.iter().map(|&(x, y)| (x, flip(y))).collect();
            ctx.draw(&Points { coords: &flipped, color });
        }
        CurvePrimitive::Lines(lines) => {
            for (a, b) in lines {
                ctx.draw(&CLine { x1: a.0, y1: flip(a.1), x2: b.0, y2: flip(b.1), color });
            }
        }
    }
}

/// A node mark: what a handle or a link's node looks like.
#[derive(Clone, Copy)]
enum Mark {
    /// A small hollow diamond.
    Plain(Color),
    /// A ring — something is attached here.
    Patched(Color),
    /// A filled diamond in a ring — the one the cursor is on.
    Focused(Color),
    /// A small filled dot — two lines join here.
    Joined(Color),
}

/// Paint a mark at `(cx, cy)`, in braille. Sizes are in cells, the aspect corrected so a
/// diamond is a diamond and a ring is round.
fn paint_mark(ctx: &mut Context, (cx, cy): Point, mark: Mark, flip: impl Fn(f64) -> f64 + Copy) {
    let diamond = |rx: f64, ry: f64| vec![((cx, cy - ry), (cx + rx, cy)), ((cx + rx, cy), (cx, cy + ry)), ((cx, cy + ry), (cx - rx, cy)), ((cx - rx, cy), (cx, cy - ry))];
    let ring = |rx: f64, ry: f64| CurvePrimitive::Points(shapes::ellipse_points(cx, cy, rx, ry, 0.0, std::f64::consts::TAU, 48));
    match mark {
        Mark::Plain(c) => paint_primitive(ctx, CurvePrimitive::Lines(diamond(1.0, 0.5)), c, flip),
        Mark::Patched(c) => {
            paint_primitive(ctx, ring(1.4, 0.7), c, flip);
            paint_primitive(ctx, CurvePrimitive::Lines(diamond(0.5, 0.25)), c, flip);
        }
        Mark::Focused(c) => {
            let (rx, ry) = (1.6, 0.8);
            // Filled: nested diamonds down to the centre, and a ring round the lot.
            for k in [1.0, 0.75, 0.5, 0.25] {
                paint_primitive(ctx, CurvePrimitive::Lines(diamond(rx * k, ry * k)), c, flip);
            }
            paint_primitive(ctx, ring(rx + 0.9, ry + 0.45), c, flip);
        }
        // Filled, and small: it sits on a line, where a diamond would read as a node.
        Mark::Joined(c) => {
            for k in [1.0, 0.5] {
                paint_primitive(ctx, ring(0.9 * k, 0.45 * k), c, flip);
            }
            paint_primitive(ctx, CurvePrimitive::Points(vec![(cx, cy)]), c, flip);
        }
    }
}

/// Paint a relation from its geometry.
fn paint_relation(ctx: &mut Context, pts: &[Point], n: &crate::ontology::Notation, color: Color, flip: impl Fn(f64) -> f64 + Copy) {
    let (lines, points) = shapes::relation_along(pts, n);
    for (a, b) in lines {
        ctx.draw(&CLine { x1: a.0, y1: flip(a.1), x2: b.0, y2: flip(b.1), color });
    }
    if !points.is_empty() {
        let pts: Vec<Point> = points.into_iter().map(|(x, y)| (x, flip(y))).collect();
        ctx.draw(&Points { coords: &pts, color });
    }
}

#[cfg(test)]
mod page_tests {
    use super::*;
    use crate::ontology::ShapeKind;
    use ratatui::{backend::TestBackend, Terminal};

    fn cells(doc: &Document) -> (usize, usize) {
        let mut term = Terminal::new(TestBackend::new(60, 16)).unwrap();
        term.draw(|f| {
            f.render_widget(
                Scene { doc, cursor: None, focus_rel: None, focus_node: Node::Centre, holding: None, pulled: None, picked: &[], zoom: 1.0, camera: (0.0, 0.0), letters: None, insert: None, caret: None, marked: None, blink: true, selected: false, refused: &[], reshape: None, labels: false, grid: true, ink: crate::ui::wire::Ink::Braille, glyphs: crate::ui::wire::Glyphs::Basic, refs: &[], open_schema: None, details: None, fills: false },
                f.area(),
            )
        })
        .unwrap();
        let buf = term.backend().buffer();
        // Braille DOTS, not cells: a dashed edge still touches every cell it crosses.
        let braille = buf
            .content
            .iter()
            .filter_map(|c| c.symbol().chars().next())
            .filter(|ch| ('\u{2800}'..='\u{28ff}').contains(ch))
            .map(|ch| (ch as u32 - 0x2800).count_ones() as usize)
            .sum();
        let dots = buf.content.iter().filter(|c| c.symbol() == "·").count();
        (braille, dots)
    }

    #[test]
    fn a_label_wraps_to_its_width_keeps_its_padding_or_stays_on_one_line_and_wears_its_look() {
        let mut doc = Document::default();
        let id = doc.add(ShapeKind::Box, "alpha beta gamma delta", 0.0, 0.0);
        doc.element_mut(id).unwrap().w = 30.0;
        doc.element_mut(id).unwrap().h = 8.0;
        let e = doc.element(id).unwrap();
        assert_eq!(label_lines(e, &e.label).len(), 1, "fits on one line inside a wide box");
        doc.element_mut(id).unwrap().text.width = Some(6);
        let e = doc.element(id).unwrap();
        let lines = label_lines(e, &e.label);
        assert_eq!(lines.len(), 4, "wrapped to its own width: {lines:?}");
        doc.element_mut(id).unwrap().text.wrap = false;
        let e = doc.element(id).unwrap();
        let lines = label_lines(e, &e.label);
        assert_eq!((lines.len(), lines[0].2.as_str()), (1, "alpha…"), "one line, cut short");
        doc.element_mut(id).unwrap().text = crate::model::TextStyle { padding: 3, align: Align::Left, valign: VAlign::Top, ..Default::default() };
        let e = doc.element(id).unwrap();
        let (x, y, _) = label_lines(e, &e.label)[0].clone();
        assert_eq!((x, y), (4.0, 4.0), "a cell in and three of padding — a plain shape has no tag row");
        let mut t = crate::model::TextStyle { bold: true, italic: true, underline: true, band: true, color: Some(crate::ontology::Colour::Hex([1, 2, 3])), ..Default::default() };
        let s = dress(Style::new().fg(theme::t().ink), &t, true, theme::t().panel);
        assert!(s.add_modifier.contains(Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED));
        assert_eq!(s.fg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!(s.bg, Some(theme::band(theme::t().panel)));
        t.bold = false;
        let s = dress(Style::new().fg(theme::t().inverse).bg(theme::t().yellow), &t, false, theme::t().panel);
        assert_eq!((s.fg, s.bg), (Some(theme::t().inverse), Some(theme::t().yellow)), "the cursor's inverse keeps its colours");
        assert!(s.add_modifier.contains(Modifier::ITALIC));
    }

    #[test]
    fn a_ruled_grid_is_box_drawing_at_the_grid_s_density_and_a_dotted_one_is_dots() {
        let mut doc = Document::default();
        let count = |doc: &Document, sym: &str| {
            let mut term = Terminal::new(TestBackend::new(60, 16)).unwrap();
            term.draw(|f| {
                f.render_widget(
                    Scene { doc, cursor: None, focus_rel: None, focus_node: Node::Centre, holding: None, pulled: None, picked: &[], zoom: 1.0, camera: (0.0, 0.0), letters: None, insert: None, caret: None, marked: None, blink: true, selected: false, refused: &[], reshape: None, labels: false, grid: true, ink: crate::ui::wire::Ink::Braille, glyphs: crate::ui::wire::Glyphs::Basic, refs: &[], open_schema: None, details: None, fills: false },
                    f.area(),
                )
            })
            .unwrap();
            term.backend().buffer().content.iter().filter(|c| c.symbol() == sym).count()
        };
        assert!(count(&doc, "·") > 0 && count(&doc, "┼") == 0);
        doc.metadata.page.grid_style = crate::model::GridStyle::Lines;
        let (crosses, rules) = (count(&doc, "┼"), count(&doc, "─") + count(&doc, "│"));
        assert!(crosses > 0 && rules > crosses, "crossings where the rules meet, rules between: {crosses} / {rules}");
        assert_eq!(count(&doc, "·"), 0);
        doc.metadata.page.grid_size = 8;
        assert!(count(&doc, "┼") < crosses, "a wider grid is fewer crossings");
    }

    #[test]
    fn an_outline_turned_off_is_not_drawn_and_a_dashed_one_is_lighter() {
        let mut doc = Document::default();
        let id = doc.add(ShapeKind::Box, "a", 4.0, 2.0);
        let (solid, _) = cells(&doc);
        doc.element_mut(id).unwrap().line = crate::ontology::LineStyle::Dashed;
        let (dashed, _) = cells(&doc);
        assert!(dashed < solid, "dashes leave dots unset: {dashed} < {solid}");
        doc.element_mut(id).unwrap().outline = false;
        let (none, _) = cells(&doc);
        assert_eq!(none, 0, "no outline at all");
    }

    #[test]
    fn the_page_turns_corners_sketches_outlines_spaces_the_grid_and_shows_its_edge() {
        let mut doc = Document::default();
        doc.add(ShapeKind::Box, "a", 4.0, 2.0);
        let (plain, dots4) = cells(&doc);
        doc.metadata.page.rounded = true;
        let (rounded, _) = cells(&doc);
        assert_ne!(plain, rounded, "a rounded box is drawn differently");
        doc.metadata.page.rounded = false;
        doc.metadata.page.sketch = true;
        let (sketched, _) = cells(&doc);
        assert!(sketched >= plain, "a sketched edge touches at least as many cells");
        assert_eq!(cells(&doc), (sketched, dots4), "and the same ones every frame");
        doc.metadata.page.grid_size = 8;
        let (_, dots8) = cells(&doc);
        assert!(dots8 < dots4, "a wider grid is fewer dots");
        doc.metadata.page.page_view = true;
        doc.metadata.page.paper = crate::model::Paper::Custom(30, 8);
        let (with_edge, _) = cells(&doc);
        assert!(with_edge > sketched, "the page's edge is drawn");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::{ShapeKind, RelationKind};
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(scene: Scene, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| f.render_widget(scene, f.area())).unwrap();
        let buf = term.backend().buffer();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A scene of a document and nothing else, in the given ink.
    fn plain(doc: &Document, ink: crate::ui::wire::Ink) -> Scene<'_> {
        Scene {
            doc,
            cursor: None,
            focus_rel: None,
            focus_node: Node::Centre,
            holding: None, pulled: None,
            picked: &[],
            zoom: 1.0, camera: (0.0, 0.0),
            letters: None,
            insert: None, caret: None, marked: None, blink: true,
            selected: false,
            refused: &[],
            reshape: None,
            labels: true,
            grid: false,
            ink,
            glyphs: crate::ui::wire::Glyphs::Basic,
            refs: &[],
            open_schema: None,
            details: None,
            fills: false,
        }
    }

    #[test]
    fn a_slanted_line_is_stepped_in_the_rich_tier_and_elbowed_in_the_basic() {
        let mut doc = Document::on(crate::ontology::View::Application);
        let a = doc.add(ShapeKind::Service, "a", 2.0, 1.0);
        let b = doc.add(ShapeKind::Service, "b", 50.0, 8.0);
        let r = doc.connect(RelationKind::Link, a, b).unwrap();
        let mut look = doc.relation(r).unwrap().notation();
        look.route = crate::ontology::Route::Straight;
        doc.relation_mut(r).unwrap().style = Some(look);
        let segment = |s: &str| s.chars().any(|c| ('\u{1FBA0}'..='\u{1FBAE}').contains(&c));
        let basic = screen(plain(&doc, crate::ui::wire::Ink::Lines), 80, 14);
        assert!(!segment(&basic), "{basic}");
        let rich = screen(Scene { glyphs: crate::ui::wire::Glyphs::Rich, ..plain(&doc, crate::ui::wire::Ink::Lines) }, 80, 14);
        assert!(segment(&rich), "{rich}");
        // The braille has no characters to choose between.
        let dots = screen(Scene { glyphs: crate::ui::wire::Glyphs::Rich, ..plain(&doc, crate::ui::wire::Ink::Braille) }, 80, 14);
        assert!(!segment(&dots));
    }

    #[test]
    fn a_relationship_wears_its_cardinality_as_two_marks_at_each_end() {
        let mut doc = Document::on(crate::ontology::View::Data);
        let order = doc.add(ShapeKind::Entity, "order", 2.0, 2.0);
        let line = doc.add(ShapeKind::Entity, "order_line", 50.0, 2.0);
        let r = doc.connect(RelationKind::Identifying, order, line).unwrap();
        let out = screen(plain(&doc, crate::ui::wire::Ink::Lines), 80, 12);
        let row = out.lines().find(|l| l.contains('⟩')).unwrap_or_else(|| panic!("a crow's foot at the child:\n{out}"));
        // Read along the line: two bars leaving the parent — exactly one — and a ring then a
        // crow's foot arriving at the child — zero or many.
        let marks: String = row.chars().filter(|c| "├┼○⟩".contains(*c)).collect();
        assert_eq!(marks, "├┼○⟩", "{row}");
        // One-or-many is a bar where the ring was; the end is the cardinality, so that is
        // all there is to change.
        let mut look = doc.relation(r).unwrap().notation();
        look.head = crate::ontology::End::OneOrMany;
        doc.relation_mut(r).unwrap().style = Some(look);
        let out = screen(plain(&doc, crate::ui::wire::Ink::Lines), 80, 12);
        let row = out.lines().find(|l| l.contains('⟩')).unwrap();
        assert_eq!(row.chars().filter(|c| "├┼○⟩".contains(*c)).collect::<String>(), "├┼┼⟩", "{row}");
        // And in braille the same ends are strokes: something is drawn where they are.
        let dots = screen(plain(&doc, crate::ui::wire::Ink::Braille), 80, 12);
        assert!(dots.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)));
    }

    #[test]
    fn a_shape_s_references_are_kept_to_its_width_on_indented_rows_and_a_long_one_is_written_whole() {
        let mut doc = Document::on(crate::ontology::View::Infrastructure);
        let db = doc.add(ShapeKind::Database, "orders-pg", 4.0, 2.0);
        let chip = |text: &str| Chip { on: db, layer: Layer::Data, text: text.into(), broken: false };
        let chips = [chip("customer"), chip("order"), chip("order_line"), chip("product"), chip("a_table_with_a_very_long_name_indeed"), chip("x")];
        let all: Vec<&Chip> = chips.iter().collect();
        let e = doc.element(db).unwrap();
        let placed = place_chips(e, &all);
        assert_eq!(placed.len(), chips.len(), "one place a chip, in order");
        // The first starts under the shape's left edge; every row after it is indented.
        let first_row = e.bottom() + 1.0;
        assert_eq!((placed[0].x, placed[0].y), (e.x + 1.0, first_row));
        let rows: Vec<f64> = placed.iter().map(|p| p.y).collect();
        assert!(rows.windows(2).all(|w| w[1] >= w[0]) && *rows.last().unwrap() > first_row, "they go down, not along: {rows:?}");
        for p in placed.iter().filter(|p| p.y > first_row) {
            assert!(p.x >= e.x + 3.0, "a row after the first is indented: {}", p.text);
        }
        // None runs past the shape that had room on a row of its own; the long one does, alone.
        for (i, p) in placed.iter().enumerate() {
            let w = p.text.chars().count() as f64;
            let alone = placed.iter().filter(|q| q.y == p.y).count() == 1;
            let starts_row = placed.iter().filter(|q| q.y == p.y).all(|q| q.x >= p.x);
            assert!(p.x + w <= e.right() || starts_row, "{} runs past the shape though it does not start its row", p.text);
            if i == 4 {
                assert!(alone || starts_row, "the long name is written whole, from the start of a row");
                assert!(p.text.ends_with("indeed"), "and not cut");
            }
        }
        assert_eq!(chip_rows(e, &all), (rows.last().unwrap() - e.bottom()) as usize);
        // And they are drawn where they are placed.
        let mut term = Terminal::new(TestBackend::new(70, 20)).unwrap();
        term.draw(|f| f.render_widget(Scene { refs: &chips, ..plain(&doc, crate::ui::wire::Ink::Lines) }, f.area())).unwrap();
        let buf = term.backend().buffer();
        for p in &placed {
            let got: String = (0..p.text.chars().count() as u16).map(|i| buf[(p.x as u16 + i, p.y as u16)].symbol().to_string()).collect();
            assert_eq!(got, p.text);
        }
    }

    #[test]
    fn what_a_shape_refers_to_is_written_under_it_in_the_other_layer_s_colour() {
        let mut doc = Document::on(crate::ontology::View::Data);
        let order = doc.add(ShapeKind::Entity, "order", 2.0, 2.0);
        // Wide enough for both on one row: references wrap to the width of their shape.
        doc.element_mut(order).unwrap().w = 22.0;
        let chips = [
            Chip { on: order, layer: Layer::Infrastructure, text: "orders-pg".into(), broken: false },
            Chip { on: order, layer: Layer::Infrastructure, text: "(gone)".into(), broken: true },
        ];
        let mut term = Terminal::new(TestBackend::new(60, 12)).unwrap();
        term.draw(|f| f.render_widget(Scene { refs: &chips, ..plain(&doc, crate::ui::wire::Ink::Lines) }, f.area())).unwrap();
        let buf = term.backend().buffer();
        let e = doc.element(order).unwrap();
        // First under the box, its own schema's marker — an entity has attributes — and then
        // what it refers to, on the row beneath that.
        let marker: String = (0..60).map(|x| buf[(x, schema_row(e) as u16)].symbol().to_string()).collect();
        assert!(marker.contains("▸ schema") && !marker.contains(REFERS), "{marker:?}");
        let under = e.bottom() as u16 + 2;
        let row: String = (0..60).map(|x| buf[(x, under)].symbol().to_string()).collect();
        assert!(row.contains("⇢ orders-pg  ⇢ (gone)"), "under the box, one after another: {row:?}");
        let at = |word: &str| buf[(row[..row.find(word).unwrap()].chars().count() as u16, under)].fg;
        assert_eq!(at("orders-pg"), theme::layer_color(Layer::Infrastructure), "in the colour of the layer it is on");
        assert_eq!(at("(gone)"), theme::t().red, "and red when the reference is broken");
        // Nothing is drawn between the layers: a reference is not a line.
        assert!(doc.relations.is_empty());
    }

    #[test]
    fn a_line_with_no_name_is_labelled_by_what_it_carries() {
        let mut doc = Document::on(crate::ontology::View::Infrastructure);
        let a = doc.add(ShapeKind::Gateway, "edge", 2.0, 2.0);
        let b = doc.add(ShapeKind::Node, "web", 50.0, 2.0);
        let r = doc.connect(RelationKind::NetworkLink, a, b).unwrap();
        assert!(!screen(plain(&doc, crate::ui::wire::Ink::Lines), 80, 12).contains("Gbps"));
        doc.relation_mut(r).unwrap().set_fact("bandwidth", "10 Gbps");
        assert!(screen(plain(&doc, crate::ui::wire::Ink::Lines), 80, 12).contains("10 Gbps"), "the bandwidth is on the line");
        doc.relation_mut(r).unwrap().label = Some("uplink".into());
        let out = screen(plain(&doc, crate::ui::wire::Ink::Lines), 80, 12);
        assert!(out.contains("uplink") && !out.contains("10 Gbps"), "a name of its own takes its place: {out}");
    }

    #[test]
    fn labels_and_kind_tags_are_written_over_the_outlines() {
        let mut doc = Document::default();
        let a = doc.add(ShapeKind::Service, "Billing", 2.0, 2.0);
        let b = doc.add(ShapeKind::Topic, "invoice", 30.0, 2.0);
        doc.connect(RelationKind::Publishes, a, b).unwrap();
        let out = screen(
            Scene {
                doc: &doc,
                cursor: Some(a),
                focus_rel: None,
                focus_node: Node::Centre,
                holding: None, pulled: None,
                picked: &[],
                zoom: 1.0, camera: (0.0, 0.0),
                letters: None,
                insert: None, caret: None, marked: None, blink: true,
                selected: false,
                refused: &[],
                reshape: None,
                labels: true,
                grid: false,
                ink: crate::ui::wire::Ink::Braille,
                glyphs: crate::ui::wire::Glyphs::Basic,
                refs: &[],
                open_schema: None,
                details: None,
                fills: false,
            },
            60,
            12,
        );
        assert!(out.contains("Billing"), "{out}");
        assert!(out.contains("service"), "{out}");
        assert!(out.contains("invoice"), "{out}");
        assert!(out.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)), "something was drawn in braille");
    }

    #[test]
    fn the_cursors_shape_is_inverse_and_the_focused_node_too() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut doc = Document::default();
        let a = doc.add(ShapeKind::Box, "Billing", 2.0, 2.0);
        let b = doc.add(ShapeKind::Box, "invoice", 30.0, 2.0);
        let r = doc.connect(RelationKind::Link, a, b).unwrap();
        let scene = |focus_rel| Scene {
            doc: &doc,
            cursor: Some(a),
            focus_rel,
            focus_node: Node::Centre,
            holding: None, pulled: None,
            picked: &[],
            zoom: 1.0, camera: (0.0, 0.0),
            letters: None,
            insert: None, caret: None, marked: None, blink: true,
            selected: false,
            refused: &[],
            reshape: None,
            labels: true,
            grid: true,
            ink: crate::ui::wire::Ink::Braille,
            glyphs: crate::ui::wire::Glyphs::Basic,
            refs: &[],
            open_schema: None,
            details: None,
            fills: false,
        };
        let mut term = Terminal::new(TestBackend::new(60, 10)).unwrap();
        term.draw(|f| f.render_widget(scene(None), f.area())).unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(4, 4)].bg, theme::t().hilite, "inside the cursor's box is tinted");
        assert_eq!(buf[(31, 4)].bg, Color::Reset, "the other box is not");
        let find = |buf: &Buffer, sym: &str| (0..10).flat_map(|y| (0..60).map(move |x| (x, y))).find(|&(x, y)| buf[(x, y)].symbol() == sym);
        let (lx, ly) = find(buf, "B").expect("the label");
        assert_eq!((buf[(lx, ly)].fg, buf[(lx, ly)].bg), (theme::t().inverse, theme::t().yellow), "and its label is reverse");
        term.draw(|f| f.render_widget(scene(Some(r)), f.area())).unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(4, 4)].bg, Color::Reset, "on a relation, the shape is no longer the thing selected");
        let yellow_braille = (0..10)
            .flat_map(|y| (0..60).map(move |x| (x, y)))
            .filter(|&(x, y)| buf[(x, y)].fg == theme::t().yellow && buf[(x, y)].symbol().chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)))
            .count();
        assert!(yellow_braille >= 4, "the focused node is a braille mark, several cells of it: {yellow_braille}");
    }

    /// The focused line was drawn in its turn, among the others: a line drawn after it
    /// took the cell where they crossed, an outline the cell it ended in, and on a diagram
    /// of many lines the one selected went dark wherever another passed.
    #[test]
    fn the_focused_line_is_lit_along_its_whole_path_over_whatever_crosses_it() {
        let mut doc = Document::default();
        let left = doc.add(ShapeKind::Box, "", 2.0, 10.0);
        let right = doc.add(ShapeKind::Box, "", 60.0, 10.0);
        let top = doc.add(ShapeKind::Box, "", 31.0, 1.0);
        let bottom = doc.add(ShapeKind::Box, "", 31.0, 20.0);
        let across = doc.connect(RelationKind::Link, left, right).unwrap();
        // Drawn after it, and crossing it.
        doc.connect(RelationKind::Link, top, bottom).unwrap();
        let pts = doc.route(doc.relation(across).unwrap()).unwrap();
        let (from, to) = (pts[0], pts[pts.len() - 1]);
        assert_eq!(from.1.round(), to.1.round(), "the line runs straight across");
        let row = from.1.round() as u16;
        let between = (from.0.round() as u16 + 1)..(to.0.round() as u16);
        for ink in [crate::ui::wire::Ink::Lines, crate::ui::wire::Ink::Braille] {
            let draw = |focus_rel| {
                let mut buf = Buffer::empty(Rect::new(0, 0, 80, 26));
                Scene { focus_rel, grid: false, ..plain(&doc, ink) }.render(buf.area, &mut buf);
                buf
            };
            // Not focused, the crossing is the later line's: the cell is not this line's alone.
            // The braille's dots for a line through a cell's middle fall in the row above.
            let row = if ink == crate::ui::wire::Ink::Braille { row - 1 } else { row };
            let lit = |buf: &Buffer| between.clone().filter(|x| [theme::t().bright, theme::t().yellow].contains(&buf[(*x, row)].fg)).count();
            assert_eq!(lit(&draw(None)), 0, "{ink:?}");
            // Focused: every cell of it, end to end, in the focused line's colour — the
            // yellow is the node the cursor is on.
            let buf = draw(Some(across));
            assert_eq!(lit(&buf), between.len(), "{ink:?}: every cell between its ends is lit");
            if ink == crate::ui::wire::Ink::Lines {
                assert!(between.clone().all(|x| ["─", "◆", "◇"].contains(&buf[(x, row)].symbol())), "{ink:?}: its own glyph in every cell, the crossing too");
                assert!(between.clone().all(|x| buf[(x, row)].modifier.contains(Modifier::BOLD)));
            }
            // The line that crosses it is still drawn either side of it.
            let crossing = (pts[0].0 + pts[pts.len() - 1].0) / 2.0;
            let column = (0..80u16).find(|x| buf[(*x, row - 2)].symbol() != " " && (*x as f64 - crossing).abs() < 12.0 && buf[(*x, row + 2)].symbol() != " ").is_some();
            assert!(column, "{ink:?}: the other line is above and below it");
        }
    }

    /// A document's cells as the screen lays them, fills and all.
    fn laid(doc: &Document) -> Buffer {
        let area = Rect::new(0, 0, 80, 30);
        let mut buf = Buffer::empty(area);
        Scene { fills: true, grid: true, ..plain(doc, crate::ui::wire::Ink::Lines) }.render(area, &mut buf);
        buf
    }

    fn sized(doc: &mut Document, kind: ShapeKind, at: (f64, f64), size: (f64, f64)) -> ElementId {
        let id = doc.add(kind, "", at.0, at.1);
        let e = doc.element_mut(id).unwrap();
        (e.w, e.h) = size;
        id
    }

    #[test]
    fn panning_clips_a_native_image_without_restarting_its_rows_or_columns() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let mut doc = Document::on(crate::ontology::View::Freeform);
        let id = sized(&mut doc, ShapeKind::Box, (2.0, 2.0), (30.0, 12.0));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 2).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        doc.element_mut(id).unwrap().image = Some(crate::bitmap::Bitmap::try_from(STANDARD.encode(bytes.into_inner())).unwrap());
        sized(&mut doc, ShapeKind::Box, (10.0, 5.0), (12.0, 6.0));
        let area = Rect::new(1, 2, 22, 10);
        let mut buf = Buffer::empty(area);
        let mut graphics = crate::graphics::Graphics::default();
        graphics.enabled = true;
        let scene = Scene { fills: true, camera: (5.0, 4.0), ..plain(&doc, crate::ui::wire::Ink::Lines) };
        scene.render_with_images(area, &mut buf, &mut graphics);
        let first = &buf[(1, 2)];
        assert_eq!(first.symbol(), "\u{10eeee}\u{30d}\u{30e}", "row one, column two");
        assert_eq!(first.fg, Color::Rgb(0, 0, 1));
        assert!(!buf[(8, 5)].symbol().starts_with(crate::graphics::PLACEHOLDER), "the nearer box covers it");
    }

    #[test]
    fn a_grouping_is_washed_and_one_inside_it_has_the_ground_again_turn_about() {
        let _mode = theme::test_lock();
        let mut doc = Document::default();
        sized(&mut doc, ShapeKind::Account, (2.0, 2.0), (60.0, 24.0));
        let location = sized(&mut doc, ShapeKind::Location, (6.0, 5.0), (50.0, 18.0));
        sized(&mut doc, ShapeKind::Network, (10.0, 8.0), (30.0, 10.0));
        let buf = laid(&doc);
        let (page, account, inner, network) = (buf[(70, 15)].bg, buf[(4, 15)].bg, buf[(8, 15)].bg, buf[(20, 12)].bg);
        assert_eq!(page, Color::Reset, "nothing is laid on the page");
        assert_ne!(account, theme::t().ground, "the outermost is washed");
        assert_eq!(inner, theme::t().ground, "the one inside it is the ground again");
        assert_eq!(network, account, "and the one inside that is washed as the first");
        // The wash reaches the cells the outline is drawn in, and no further.
        assert_eq!((buf[(2, 2)].bg, buf[(62, 26)].bg, buf[(63, 15)].bg, buf[(1, 15)].bg), (account, account, Color::Reset, Color::Reset));
        // Left open, it lays nothing, and what is inside it turns on what is under that.
        doc.element_mut(location).unwrap().fill = crate::model::Fill::None;
        let buf = laid(&doc);
        assert_eq!((buf[(8, 15)].bg, buf[(20, 12)].bg), (account, theme::t().ground));
        // The cells a picture is rasterised from lay none of it.
        let mut bare = Buffer::empty(Rect::new(0, 0, 80, 30));
        plain(&doc, crate::ui::wire::Ink::Lines).render(bare.area, &mut bare);
        assert!(bare.content.iter().all(|c| c.bg == Color::Reset));
    }

    #[test]
    fn a_thing_is_filled_in_its_layer_s_colour_over_what_it_stands_on_and_as_the_shape_it_is() {
        let _mode = theme::test_lock();
        let mut doc = Document::default();
        sized(&mut doc, ShapeKind::Network, (2.0, 2.0), (40.0, 14.0));
        let node = sized(&mut doc, ShapeKind::Node, (6.0, 5.0), (14.0, 5.0));
        let alone = sized(&mut doc, ShapeKind::Node, (50.0, 5.0), (14.0, 5.0));
        let round = sized(&mut doc, ShapeKind::Ellipse, (50.0, 14.0), (20.0, 9.0));
        let buf = laid(&doc);
        let (wash, on_wash, on_page) = (buf[(30, 12)].bg, buf[(12, 7)].bg, buf[(56, 7)].bg);
        assert!(on_wash != wash && on_page != Color::Reset && on_wash != on_page, "a ground of its own, mixed over the one beneath: {on_wash:?} {on_page:?}");
        assert_eq!(buf[(6, 5)].bg, on_wash, "out to the cells of its outline");
        // An ellipse is filled as an ellipse: its middle, and not the corner of its box.
        assert_ne!(buf[(60, 18)].bg, Color::Reset);
        assert_eq!(buf[(50, 14)].bg, Color::Reset);
        // `none` leaves it open; a colour of its own is that colour's tint.
        doc.element_mut(node).unwrap().fill = crate::model::Fill::None;
        doc.element_mut(alone).unwrap().fill = crate::model::Fill::Colour(crate::ontology::Paint::Purple.into());
        doc.element_mut(round).unwrap().opacity = 50;
        let after = laid(&doc);
        assert_eq!(after[(12, 7)].bg, wash);
        assert!(after[(56, 7)].bg != on_page && after[(56, 7)].bg != Color::Reset);
        assert_ne!(after[(60, 18)].bg, buf[(60, 18)].bg, "and a fill fades with its shape");
    }

    #[test]
    fn where_two_groupings_cross_the_overlap_is_hatched_and_a_nesting_is_not() {
        let _mode = theme::test_lock();
        let hatched = |buf: &Buffer, (x0, y0, x1, y1): (u16, u16, u16, u16)| (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|p| ["╱", "╲", "╳"].contains(&buf[*p].symbol())).count();
        let mut doc = Document::default();
        sized(&mut doc, ShapeKind::Network, (2.0, 2.0), (30.0, 12.0));
        let inner = sized(&mut doc, ShapeKind::Network, (6.0, 5.0), (12.0, 6.0));
        assert_eq!(hatched(&laid(&doc), (0, 0, 80, 30)), 0, "one inside another is told by its ground");
        // Dragged across the first's edge, the two cross where they overlap.
        doc.element_mut(inner).unwrap().x = 26.0;
        let buf = laid(&doc);
        assert!(hatched(&buf, (27, 6, 32, 11)) >= 5, "the overlap is hatched");
        assert_eq!(hatched(&buf, (0, 0, 80, 30)), hatched(&buf, (26, 5, 33, 12)), "and nowhere else");
        // Every row of it: the grid's dots are four cells apart as the hatch is, and took
        // every fourth row from it when the hatch was laid first.
        assert!((6..11).all(|y| hatched(&buf, (27, y, 32, y + 1)) > 0));
        // A word written there takes its cells.
        assert_eq!(buf[(29, 5)].symbol(), "n", "{:?}", (26..38).map(|x| buf[(x, 5)].symbol()).collect::<String>());
    }

    /// The dimmest words written on a laid ground are a kind's tag and a line's label, in
    /// the muted ink there; a name is in the ink. Each is held to reading on the deepest
    /// ground there is — a thing on a wash — for every layer, in both modes.
    #[test]
    fn the_words_on_a_laid_ground_still_read() {
        for theme in [&theme::DARK, &theme::LIGHT] {
            let rgb = |c: Color| match c {
                Color::Rgb(r, g, b) => [r, g, b],
                _ => panic!("the palette is rgb"),
            };
            for layer in theme.layers {
                let wash = toward(rgb(theme.ground), rgb(layer), WASH);
                let card = toward(wash, rgb(layer), CARD);
                let card = Color::Rgb(card[0], card[1], card[2]);
                assert!(theme::contrast(theme.muted, card) >= 3.0, "a tag on {layer:?}: {:.2}", theme::contrast(theme.muted, card));
                assert!(theme::contrast(theme.ink, card) >= 4.5, "a name on {layer:?}: {:.2}", theme::contrast(theme.ink, card));
            }
        }
    }

    #[test]
    fn a_painted_shape_and_a_wide_painted_link_draw_in_their_colour() {
        use ratatui::{backend::TestBackend, Terminal};
        use crate::ontology::Paint;
        let mut doc = Document::default();
        let a = doc.add(ShapeKind::Box, "", 2.0, 2.0);
        let b = doc.add(ShapeKind::Box, "", 40.0, 2.0);
        let r = doc.connect(RelationKind::Link, a, b).unwrap();
        doc.element_mut(b).unwrap().color = Some(Paint::Purple.into());
        let dots = |doc: &Document| {
            let mut term = Terminal::new(TestBackend::new(60, 10)).unwrap();
            let scene = Scene {
                doc,
                cursor: None,
                focus_rel: None,
                focus_node: Node::Centre,
                holding: None, pulled: None,
                picked: &[],
                zoom: 1.0, camera: (0.0, 0.0),
                letters: None,
                insert: None, caret: None, marked: None, blink: true,
                selected: false,
                refused: &[],
                reshape: None,
                labels: true,
                grid: false,
                ink: crate::ui::wire::Ink::Braille,
                glyphs: crate::ui::wire::Glyphs::Basic,
                refs: &[],
                open_schema: None,
                details: None,
                fills: false,
            };
            term.draw(|f| f.render_widget(scene, f.area())).unwrap();
            let buf = term.backend().buffer().clone();
            let count = |c: Color| (0..10).flat_map(|y| (0..60).map(move |x| (x, y))).filter(|&(x, y)| buf[(x, y)].fg == c && buf[(x, y)].symbol() != " ").count();
            (count(theme::paint(Paint::Purple)), count(theme::paint(Paint::Red)), count(theme::t().structure))
        };
        let (purple, _, grey_before) = dots(&doc);
        assert!(purple > 10, "the painted box is purple");
        doc.element_mut(b).unwrap().stroke = 3;
        let (thick, _, _) = dots(&doc);
        assert!(thick > purple, "a heavier stroke lights more cells: {thick} > {purple}");
        {
            let rel = doc.relation_mut(r).unwrap();
            let mut n = rel.notation();
            n.color = Some(Paint::Red.into());
            n.width = 3;
            rel.style = Some(n);
        }
        let (_, red, grey_after) = dots(&doc);
        assert!(red > 0, "the painted link is red");
        assert!(grey_after < grey_before, "and no longer grey");
    }

    #[test]
    fn a_label_sits_where_its_alignment_says() {
        let mut doc = Document::default();
        let id = doc.add(ShapeKind::Box, "hi", 0.0, 0.0);
        let e = doc.element(id).unwrap();
        assert_eq!(label_lines(e, "hi")[0].0, (e.w - 2.0) / 2.0, "centred");
        let mut e = e.clone();
        e.text.align = Align::Left;
        e.text.valign = VAlign::Top;
        assert_eq!((label_lines(&e, "hi")[0].0, label_lines(&e, "hi")[0].1), (1.0, 1.0));
        e.text.align = Align::Right;
        e.text.valign = VAlign::Bottom;
        assert_eq!((label_lines(&e, "hi")[0].0, label_lines(&e, "hi")[0].1), (e.w - 3.0, e.h - 2.0));
        e.kind = ShapeKind::Node;
        e.text.valign = VAlign::Top;
        assert_eq!(label_lines(&e, "hi")[0].1, 2.0, "under the kind's tag on a typed shape");
    }

    /// What the screen reads with the camera at a place, in line art.
    fn seen(doc: &Document, camera: (f64, f64), zoom: f64, w: u16, h: u16) -> Vec<String> {
        let scene = Scene { camera, zoom, ..plain(doc, crate::ui::wire::Ink::Lines) };
        screen(scene, w, h).lines().map(str::to_string).collect()
    }

    #[test]
    fn words_are_kept_at_the_edge_of_the_view_and_never_outside_their_shape() {
        // On screen where they are set: left alone.
        assert_eq!(kept(12.0, 4.0, (1.0, 60.0), (10.0, 40.0)), 12.0);
        // Run off the near edge: written at it. Off the far edge: against it.
        assert_eq!(kept(3.0, 4.0, (1.0, 60.0), (10.0, 40.0)), 10.0);
        assert_eq!(kept(50.0, 4.0, (1.0, 60.0), (10.0, 40.0)), 36.0);
        // No further than the shape goes: the words leave with the last of it.
        assert_eq!(kept(3.0, 4.0, (1.0, 9.0), (10.0, 40.0)), 5.0);
        assert_eq!(kept(50.0, 4.0, (48.0, 60.0), (10.0, 40.0)), 48.0);
        // Set outside the shape, there is nothing to keep them in.
        assert_eq!(kept(0.0, 4.0, (1.0, 60.0), (10.0, 40.0)), 0.0);
    }

    #[test]
    fn a_shape_longer_than_the_view_keeps_its_kind_and_name_on_screen_while_any_of_it_is() {
        let mut doc = Document::default();
        let wide = sized(&mut doc, ShapeKind::Service, (0.0, 0.0), (120.0, 6.0));
        doc.element_mut(wide).unwrap().label = "billing".into();
        let tag = doc.element(wide).unwrap().tag();
        let all = |rows: &[String]| rows.join("\n");
        // Its middle is where they are set, and the view is of its right-hand end.
        let rows = seen(&doc, (90.0, 0.0), 1.0, 30, 8);
        assert!(all(&rows).contains("billing") && all(&rows).contains(&tag), "{}", all(&rows));
        // And of its left-hand end: against the far edge of the view.
        let rows = seen(&doc, (0.0, 0.0), 1.0, 30, 8);
        assert!(rows.iter().any(|r| r.ends_with("billing")), "{}", all(&rows));
        // Past the end of it they are gone with it.
        let rows = seen(&doc, (121.0, 0.0), 1.0, 30, 8);
        assert!(!all(&rows).contains("billing") && !all(&rows).contains(&tag));

        // Down a tall one: the kind on the view's first row, the name under it.
        let mut doc = Document::default();
        let tall = sized(&mut doc, ShapeKind::Service, (0.0, 0.0), (20.0, 60.0));
        doc.element_mut(tall).unwrap().label = "billing".into();
        let rows = seen(&doc, (0.0, 40.0), 1.0, 30, 8);
        assert!(rows[0].contains(&tag) && rows[1].contains("billing"), "{}", all(&rows));
        // Its last rows: the two go no lower than its inside.
        let rows = seen(&doc, (0.0, 58.0), 1.0, 30, 8);
        assert!(rows[0].contains(&tag) && rows[1].contains("billing"), "{}", all(&rows));
        // One row of its inside left, the name has it; on its outline alone, nothing.
        let rows = seen(&doc, (0.0, 59.0), 1.0, 30, 8);
        assert!(rows[0].contains("billing"), "{}", all(&rows));
        let rows = seen(&doc, (0.0, 60.0), 1.0, 30, 8);
        assert!(!all(&rows).contains("billing"), "{}", all(&rows));
        // From further off, its name alone, kept the same way.
        let rows = seen(&doc, (0.0, 44.0), 2.0, 30, 8);
        assert!(all(&rows).contains("billing"), "{}", all(&rows));
    }

    #[test]
    fn boxes_run_off_the_top_write_their_names_one_under_the_other_and_what_is_in_them_under_those() {
        let mut doc = Document::default();
        let outer = sized(&mut doc, ShapeKind::Network, (0.0, 0.0), (60.0, 80.0));
        let inner = sized(&mut doc, ShapeKind::Network, (4.0, 4.0), (50.0, 70.0));
        let thing = sized(&mut doc, ShapeKind::Node, (10.0, 10.0), (20.0, 50.0));
        doc.element_mut(outer).unwrap().label = "estate".into();
        doc.element_mut(inner).unwrap().label = "subnet".into();
        doc.element_mut(thing).unwrap().label = "host".into();
        let rows = seen(&doc, (0.0, 30.0), 1.0, 70, 12);
        let row_of = |word: &str| rows.iter().position(|r| r.contains(word)).unwrap_or_else(|| panic!("{word} is not on screen:\n{}", rows.join("\n")));
        assert_eq!((row_of("estate"), row_of("subnet"), row_of("host")), (1, 3, 5), "{}", rows.join("\n"));
        // Each is written where it would start with the whole of it in view.
        let col_of = |word: &str| rows[row_of(word)].find(word).unwrap();
        assert!(col_of("estate") < col_of("subnet"));
        // All of it in view, nothing is moved.
        let rows = seen(&doc, (0.0, 0.0), 1.0, 70, 12);
        assert!(rows[1].contains("estate") && rows[5].contains("subnet"), "{}", rows.join("\n"));
    }

    #[test]
    fn the_camera_moves_the_picture_and_a_typed_label_shows_its_cursor() {
        let mut doc = Document::default();
        let a = doc.add(ShapeKind::Node, "db", 40.0, 30.0);
        let scene = |camera, insert| Scene {
            doc: &doc,
            cursor: Some(a),
            focus_rel: None,
            focus_node: Node::Centre,
            holding: None, pulled: None,
            picked: &[],
            camera,
            zoom: 1.0,
            letters: None,
            insert,
            caret: None,
            marked: None,
            blink: true,
            selected: false,
            refused: &[],
            reshape: None,
            labels: true,
            grid: true,
            ink: crate::ui::wire::Ink::Braille,
            glyphs: crate::ui::wire::Glyphs::Basic,
            refs: &[],
            open_schema: None,
            details: None,
            fills: false,
        };
        assert!(!screen(scene((0.0, 0.0), None), 30, 10).contains("db"), "off screen");
        assert!(screen(scene((38.0, 28.0), None), 30, 10).contains("db"), "the camera brings it in");
        assert!(screen(scene((38.0, 28.0), Some((Target::Element(a), "dat"))), 30, 10).contains("dat█"));
    }
}
