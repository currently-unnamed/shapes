//! The add palette — `:add` with no name. A search, not a list.
//!
//! Every letter typed is a query, so the arrows — not `j`/`k` — move the selection. It matches
//! on what a kind *is* as well as on its name, because the thing you cannot remember is never
//! the term: typing `server` finds Node, typing `database` finds Data Object. Rows are grouped
//! by layer, and only the layers the diagram's view is about are offered — a menu of
//! possibilities rather than of choices. `:add <kind>` skips the search entirely.
//!
//! Opened off a shape, it is also a menu of lines. Above the kinds come the SUGGESTED
//! lines from here — [`ontology::suggestions`], a relation and a kind together, grouped by
//! family — so that an object type opens with its schema on top: link-type, implements,
//! uses, backed-by. Nothing is hidden to make room for them; every kind is still listed
//! below, and picking one of those asks the relation afterwards, as it always has.

use super::{chrome, theme};
use crate::ontology::{self, Family, Layer, RelationKind, ShapeKind, View};
use crate::shapes::{self, CurvePrimitive};
use ratatui::prelude::*;
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Line as CLine, Points};
use ratatui::widgets::Paragraph;

/// How tall the picked kind's picture is, in rows.
const PICTURE_ROWS: u16 = 5;

/// A kind as a braille picture `width` cells by `rows`: its outline at its own
/// proportions, in its layer's colour — what the shape will look like on the diagram,
/// before it is added. The one place a kind is drawn small: the picked row here, and
/// each tile of the palette down the left of the diagram (`toolbox`).
pub fn picture(kind: ShapeKind, width: u16, rows: u16) -> impl Widget {
    let (w, h) = kind.default_size();
    // Fit the shape to the picture's box with a cell of margin, keeping its proportions.
    let (bw, bh) = (width as f64, rows as f64);
    let scale = ((bw - 2.0) / w).min((bh - 1.0) / h).min(1.0);
    let (sw, sh) = (w * scale, h * scale);
    let (x, y) = ((bw - sw) / 2.0, (bh - sh) / 2.0);
    let colour = theme::layer_color(kind.layer());
    Canvas::default()
        .marker(Marker::Braille)
        .x_bounds([0.0, bw])
        .y_bounds([0.0, bh])
        .paint(move |ctx| {
            let flip = |yy: f64| bh - yy;
            for prim in shapes::outline(kind.shape(), x, y, sw, sh) {
                match prim {
                    CurvePrimitive::Points(pts) => {
                        let p: Vec<(f64, f64)> = pts.into_iter().map(|(px, py)| (px, flip(py))).collect();
                        ctx.draw(&Points { coords: &p, color: colour });
                    }
                    CurvePrimitive::Lines(ls) => {
                        for (a, b) in ls {
                            ctx.draw(&CLine { x1: a.0, y1: flip(a.1), x2: b.0, y2: flip(b.1), color: colour });
                        }
                    }
                }
            }
        })
}

pub struct State {
    /// Index into `entries()` — the suggested lines, then `rows()` — *not* into
    /// `ShapeKind::ALL`: the list under the cursor is the filtered one, so that is the list
    /// the cursor indexes.
    pub sel: usize,
    pub filter: super::input::Input,
    pub view: View,
    pub purpose: Purpose,
    /// Opened out of a handle: which of the eight directions the new shape goes, as a handle
    /// index (clockwise from top-left). Shown as a compass, and changeable before confirming.
    pub dir: Option<usize>,
    /// The compass has the keys: hjkl and yubn move the direction instead of typing.
    pub compass: bool,
    /// Where each pickable row was last drawn, and which entry it is — written by the draw,
    /// read by a click. The list scrolls and has headings between its rows, so only the
    /// draw knows where a row is; keeping what it knew is the alternative to a second copy
    /// of the layout that a click would have to keep in step.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// How far the list is scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
}

/// A direction's key, arrow and name, by handle index.
pub const DIRS: [(char, &str, &str); 8] = [
    ('y', "↖", "up-left"),
    ('k', "↑", "up"),
    ('u', "↗", "up-right"),
    ('l', "→", "right"),
    ('n', "↘", "down-right"),
    ('j', "↓", "down"),
    ('b', "↙", "down-left"),
    ('h', "←", "left"),
];

/// The handle a direction key names, if it is one.
pub fn dir_of(c: char) -> Option<usize> {
    DIRS.iter().position(|(k, _, _)| *k == c.to_ascii_lowercase())
}

/// Why the palette is open — and therefore what it says about each row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    /// Adding a shape.
    Add,
    /// Opening a new shape off `from`, related to it. Every kind is still offered, but the
    /// ones that can take only an association from here are dimmed: a menu of possibilities.
    Relate(ShapeKind),
}

impl State {
    pub fn new(view: View) -> State {
        State { sel: 0, filter: Default::default(), view, purpose: Purpose::Add, dir: None, compass: false, scroll: Default::default(), drawn: Default::default() }
    }

    /// The pickable row at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// The entry drawn at a screen cell, if a pickable row is there.
    pub fn entry_at(&self, col: u16, row: u16) -> Option<usize> {
        self.hovered(col, row).map(|(_, i)| i)
    }

    pub fn relating(view: View, from: ShapeKind, dir: Option<usize>) -> State {
        State { purpose: Purpose::Relate(from), dir, ..State::new(view) }
    }

    /// Whether a specific relation — not merely an association or a link — can run from
    /// the shape this palette was opened off to a shape of kind `k`.
    pub fn specific(&self, k: ShapeKind) -> bool {
        match self.purpose {
            Purpose::Add => true,
            Purpose::Relate(from) => RelationKind::ALL.iter().any(|r| r.is_specific() && ontology::allowed(*r, from, k).is_ok()),
        }
    }

    fn query(&self) -> String {
        self.filter.trim().to_ascii_lowercase()
    }

    fn matches(k: ShapeKind, f: &str) -> bool {
        f.is_empty()
            || k.name().to_ascii_lowercase().contains(f)
            || k.slug().contains(f)
            || k.short().contains(f)
            || k.tagline().to_ascii_lowercase().contains(f)
            || k.layer().name().contains(f)
    }

    /// The kinds this palette is showing, filtered and in layer order.
    pub fn rows(&self) -> Vec<ShapeKind> {
        let f = self.query();
        ShapeKind::ALL.into_iter().filter(|k| self.view.shows(*k) && Self::matches(*k, &f)).collect()
    }

    /// The suggested lines from the shape this palette was opened off, filtered: typing
    /// `impl` finds implements as readily as `interface` finds the interface.
    pub fn suggested(&self) -> Vec<(RelationKind, ShapeKind)> {
        let Purpose::Relate(from) = self.purpose else { return Vec::new() };
        let f = self.query();
        ontology::suggestions(from, self.view)
            .into_iter()
            .filter(|(r, k)| Self::matches(*k, &f) || r.name().contains(&f) || r.family().name().contains(&f))
            .collect()
    }

    /// Everything the cursor can land on, in order: the suggested lines, then every kind.
    pub fn entries(&self) -> Vec<(Option<RelationKind>, ShapeKind)> {
        let mut out: Vec<(Option<RelationKind>, ShapeKind)> = self.suggested().into_iter().map(|(r, k)| (Some(r), k)).collect();
        out.extend(self.rows().into_iter().map(|k| (None, k)));
        out
    }

    pub fn picked(&self) -> Option<ShapeKind> {
        self.entries().get(self.sel).map(|e| e.1)
    }

    /// The relation the picked row already names, when it is a suggested line.
    pub fn via(&self) -> Option<RelationKind> {
        self.entries().get(self.sel).and_then(|e| e.0)
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.entries().len();
        if n == 0 {
            self.sel = 0;
            return;
        }
        self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
    }

    /// The diagram under the palette turned to another layer: offer that layer's kinds.
    /// What was typed is kept — it is still what is being looked for — and the selection
    /// and the scroll go back to the top, as they do when the list changes under a search.
    pub fn turn_to(&mut self, view: View) {
        self.view = view;
        self.sel = 0;
        self.scroll = Default::default();
    }

    pub fn retype(&mut self, f: impl FnOnce(&mut super::input::Input)) {
        f(&mut self.filter);
        self.sel = 0;
    }

    /// A key of the field's cursor — the arrows along it, `home`, `end`, `delete` — given
    /// to it. Whether it was one. What `delete` takes is a change to what is searched
    /// for, and the list starts again from its top.
    pub fn cursor_key(&mut self, k: crossterm::event::KeyEvent) -> bool {
        let before = self.filter.to_string();
        let was = self.filter.key(k);
        if self.filter.as_str() != before {
            self.sel = 0;
        }
        was
    }
}

pub const WIDTH: u16 = 100;

pub fn height(avail: u16) -> u16 {
    avail.saturating_sub(2).clamp(8, 32)
}

enum Row {
    /// Above the suggested lines, or above every kind when there were some.
    Section(&'static str),
    Family(Family),
    Line(usize, RelationKind, ShapeKind),
    Head(Layer),
    Item(usize, ShapeKind),
}

fn rows(state: &State) -> Vec<Row> {
    let mut out = Vec::new();
    let suggested = state.suggested();
    let mut family = None;
    for (i, (r, k)) in suggested.iter().enumerate() {
        if i == 0 {
            out.push(Row::Section("suggested — the specific lines from this shape"));
        }
        if family != Some(r.family()) {
            family = Some(r.family());
            out.push(Row::Family(r.family()));
        }
        out.push(Row::Line(i, *r, *k));
    }
    let skip = suggested.len();
    if skip > 0 {
        out.push(Row::Section("every kind of shape — the relation is asked next"));
    }
    let mut layer = None;
    for (i, k) in state.rows().into_iter().enumerate() {
        let i = i + skip;
        if layer != Some(k.layer()) {
            layer = Some(k.layer());
            out.push(Row::Head(k.layer()));
        }
        out.push(Row::Item(i, k));
    }
    out
}

pub struct Palette<'a> {
    pub state: &'a State,
}

/// The palette's own colour: the layer's it adds to. A freeform tab and a frame are no one
/// layer, and take the colour of the plain shapes.
fn accent(view: View) -> ratatui::style::Color {
    theme::layer_color(view.layer().unwrap_or(Layer::Sketch))
}

impl Widget for Palette<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let title = match self.state.purpose {
            Purpose::Add => format!("add — kinds of shapes · {} view", self.state.view.name()),
            Purpose::Relate(from) => format!("open a shape off {} — kinds of shapes · {} view", from.name().to_ascii_lowercase(), self.state.view.name()),
        };
        // The dialog is in the colour of the layer it adds to, as that layer is everywhere
        // else. It was green whatever the layer, which is infrastructure's.
        let accent = accent(self.state.view);
        let inner = chrome::panel(buf, area, &title, accent);
        if inner.height < 4 || inner.width < 30 {
            return;
        }
        let hint = match (self.state.purpose, self.state.dir.is_some(), self.state.compass) {
            (Purpose::Add, ..) if self.state.view.layer().is_some() => " type to search   ↑/↓ pick   enter add   click a layer in the legend: its kinds   esc",
            (Purpose::Add, ..) => " type to search   ↑/↓ pick   enter add   esc",
            (_, true, true) => " hjkl / yubn change the direction   tab back to the search   enter add and relate   esc",
            (_, true, false) => " type to search   ↑/↓ pick   ^hjkl / ^yubn or tab: the direction   enter add and relate   esc",
            (Purpose::Relate(_), ..) => " type to search   ↑/↓ pick   enter add and relate   esc   on top: suggested lines   dimmed: only an association",
        };
        let body = chrome::hint(buf, inner, hint);
        // The search line on top.
        let prompt = " > ";
        Paragraph::new(Line::styled(prompt, Style::new().fg(accent).bold())).render(Rect { height: 1, ..body }, buf);
        let from = body.x + prompt.chars().count() as u16;
        self.state.filter.paint(buf, from, body.y, body.right().saturating_sub(from) as usize, super::input::typed());
        let body = Rect { y: body.y + 1, height: body.height.saturating_sub(1), ..body };

        // Two columns: the list, and what the picked kind is.
        let list_w = (body.width * 11 / 20).clamp(24, 52);
        let list = Rect { width: list_w, ..body };
        let detail = Rect { x: body.x + list_w + 2, width: body.width.saturating_sub(list_w + 2), ..body };

        let all = rows(self.state);
        let view = list.height as usize;
        let cur = all
            .iter()
            .position(|r| matches!(r, Row::Item(i, _) | Row::Line(i, ..) if *i == self.state.sel))
            .unwrap_or(0);
        let off = self.state.scroll.offset(cur, all.len(), view);
        let mut lines: Vec<Line> = Vec::new();
        if all.is_empty() {
            lines.push(Line::styled(
                format!(" nothing matches {:?} in a {} view", self.state.filter, self.state.view.name()),
                Style::new().fg(theme::t().red),
            ));
        }
        let mut drawn = self.state.drawn.borrow_mut();
        drawn.clear();
        for (n, row) in all.iter().skip(off).take(view).enumerate() {
            if let Row::Item(i, _) | Row::Line(i, ..) = row {
                drawn.push((Rect { y: list.y + n as u16, height: 1, ..list }, *i));
            }
            lines.push(match row {
                Row::Section(s) => Line::styled(format!(" {s}"), Style::new().fg(theme::t().bright).bold()),
                // The name only: the list column is too narrow for the tagline, and the
                // picked line's own words are in the detail beside it.
                Row::Family(f) => Line::styled(format!(" ── {}", f.name()), Style::new().fg(theme::t().yellow).italic()),
                Row::Line(i, r, k) => {
                    let on = *i == self.state.sel;
                    let head = format!("{}{:<11}", chrome::marker(on), r.name());
                    let (hs, ks) = if on {
                        let s = Style::new().fg(theme::t().inverse).bg(theme::t().yellow).bold();
                        (s, s)
                    } else {
                        (Style::new().fg(theme::t().yellow).bold(), Style::new().fg(theme::layer_color(k.layer())))
                    };
                    Line::from(vec![Span::styled(head, hs), Span::styled(format!(" → {}", k.name()), ks)])
                }
                Row::Head(l) => Line::styled(
                    format!(" ── {} ", l.name()),
                    Style::new().fg(theme::layer_color(*l)).italic(),
                ),
                Row::Item(i, k) => {
                    let on = *i == self.state.sel;
                    let name = format!("{}{:<22}", chrome::marker(on), k.name());
                    let room = (list.width as usize).saturating_sub(name.chars().count());
                    let tag: String = k.tagline().chars().take(room).collect();
                    let (ns, ts) = if on {
                        (Style::new().fg(theme::t().inverse).bg(accent).bold(), Style::new().fg(theme::t().ink))
                    } else if !self.state.specific(*k) {
                        (Style::new().fg(theme::t().dim), Style::new().fg(theme::t().dim))
                    } else {
                        (Style::new().fg(theme::layer_color(k.layer())), Style::new().fg(theme::t().dim))
                    };
                    Line::from(vec![Span::styled(name, ns), Span::styled(tag, ts)])
                }
            });
        }
        Paragraph::new(lines).render(list, buf);

        // The compass: where the new shape goes, changeable before it is added.
        let detail = match self.state.dir {
            Some(dir) => {
                let on = self.state.compass;
                let title = Style::new().fg(if on { accent } else { theme::t().dim });
                buf.set_stringn(detail.x, detail.y, format!("{}direction   {}", chrome::marker(on), DIRS[dir].2), detail.width as usize, title);
                let cells = [[0usize, 1, 2], [7, 8, 3], [6, 5, 4]];
                for (row, line) in cells.iter().enumerate() {
                    let y = detail.y + 1 + row as u16;
                    if y >= detail.bottom() {
                        break;
                    }
                    for (col, &i) in line.iter().enumerate() {
                        let x = detail.x + 1 + col as u16 * 4;
                        let (glyph, style) = if i == 8 {
                            ("·", Style::new().fg(theme::t().dim))
                        } else if i == dir {
                            (DIRS[i].1, Style::new().fg(theme::t().inverse).bg(if on { accent } else { theme::t().yellow }).bold())
                        } else {
                            (DIRS[i].1, Style::new().fg(if on { theme::t().bright } else { theme::t().dim }))
                        };
                        buf.set_stringn(x, y, format!(" {glyph} "), 3, style);
                    }
                }
                Rect { y: detail.y + 5, height: detail.height.saturating_sub(5), ..detail }
            }
            None => detail,
        };
        // A suggested line: what the relation says, before what the kind is.
        let detail = match (self.state.via(), self.state.purpose) {
            (Some(r), Purpose::Relate(from)) if detail.height > 4 => {
                let mut d: Vec<Line> = vec![Line::from(vec![
                    Span::styled(format!("{} ", from.name()), Style::new().fg(theme::layer_color(from.layer()))),
                    Span::styled(r.verb(), Style::new().fg(theme::t().yellow).bold()),
                    Span::styled(format!(" {}", self.state.picked().map(|k| k.name()).unwrap_or("?")), Style::new().fg(theme::t().ink)),
                ])];
                for l in chrome::wrap(r.tagline(), detail.width as usize) {
                    d.push(Line::styled(l, Style::new().fg(theme::t().muted)));
                }
                d.push(Line::raw(""));
                let used = (d.len() as u16).min(detail.height);
                Paragraph::new(d).render(Rect { height: used, ..detail }, buf);
                Rect { y: detail.y + used, height: detail.height - used, ..detail }
            }
            _ => detail,
        };
        if let Some(k) = self.state.picked() {
            let head: Vec<Line> = vec![
                Line::styled(k.name(), Style::new().fg(theme::layer_color(k.layer())).bold()),
                Line::styled(
                    format!("{} · {} · {}", k.layer().name(), k.category().name(), k.shape().name()),
                    Style::new().fg(theme::t().dim),
                ),
            ];
            Paragraph::new(head).render(Rect { height: 2.min(detail.height), ..detail }, buf);
            // The picture, when there is room for it and the words below.
            let mut rest = Rect { y: detail.y + 2, height: detail.height.saturating_sub(2), ..detail };
            if rest.height >= PICTURE_ROWS + 3 {
                picture(k, rest.width, PICTURE_ROWS).render(Rect { height: PICTURE_ROWS, ..rest }, buf);
                rest = Rect { y: rest.y + PICTURE_ROWS, height: rest.height - PICTURE_ROWS, ..rest };
            }
            let mut d: Vec<Line> = vec![Line::raw("")];
            for l in chrome::wrap(k.summary(), detail.width as usize) {
                d.push(Line::styled(l, Style::new().fg(theme::t().muted)));
            }
            d.push(Line::raw(""));
            d.push(Line::styled(":help ".to_string() + k.slug(), Style::new().fg(theme::t().aqua)));
            Paragraph::new(d).render(rest, buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn the_palette_shows_a_picture_of_the_picked_kind_in_its_layer_s_colour() {
        let mut s = State::new(View::Freeform);
        s.retype(|f| f.push_str("ellipse"));
        let k = s.picked().expect("a kind matched");
        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        term.draw(|f| f.render_widget(Palette { state: &s }, f.area())).unwrap();
        let buf = term.backend().buffer();
        let braille: Vec<&ratatui::buffer::Cell> = buf.content.iter().filter(|c| c.symbol().chars().next().is_some_and(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch))).collect();
        assert!(braille.len() > 12, "an outline in braille: {} cells", braille.len());
        assert!(braille.iter().all(|c| c.fg == theme::layer_color(k.layer())), "in the layer's colour");
        // Too short for a picture and the words: the words win, and no picture is drawn.
        let mut term = Terminal::new(TestBackend::new(100, 9)).unwrap();
        term.draw(|f| f.render_widget(Palette { state: &s }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(!out.chars().any(|ch| ('\u{2801}'..='\u{28ff}').contains(&ch)) && out.contains("Circle"), "{out}");
    }

    #[test]
    fn the_palette_is_in_the_colour_of_the_layer_it_adds_to() {
        let views = [
            (View::Data, Layer::Data),
            (View::Infrastructure, Layer::Infrastructure),
            (View::Ontology, Layer::Ontology),
            (View::Application, Layer::Application),
            (View::Business, Layer::Business),
            // No one layer: the plain shapes' colour.
            (View::Freeform, Layer::Sketch),
            (View::Frame, Layer::Sketch),
            (View::Summary, Layer::Sketch),
        ];
        for (view, layer) in views {
            let s = State::new(view);
            let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
            term.draw(|f| f.render_widget(Palette { state: &s }, f.area())).unwrap();
            let buf = term.backend().buffer();
            // Either mode's: another test may be switching the mode, which is one global.
            let colours = theme::layer_colors(layer);
            assert!(colours.contains(&buf[(1, 0)].bg), "{view:?}: the title strip");
            let on = buf.content.iter().find(|c| c.symbol() == "▸").unwrap_or_else(|| panic!("{view:?}: a row is picked"));
            assert!(colours.contains(&on.bg), "{view:?}: the picked row");
        }
        let [a, b] = [Layer::Infrastructure, Layer::Application].map(theme::layer_colors);
        assert_ne!(a, b, "and the layers' colours are not one colour");
    }

    #[test]
    fn the_palette_matches_on_what_a_kind_is_not_only_its_name() {
        let mut s = State::new(View::Infrastructure);
        s.retype(|f| f.push_str("server"));
        assert!(s.rows().contains(&ShapeKind::Node), "typing server finds Node");
        s.filter = "firewall".into();
        assert_eq!(s.rows(), [ShapeKind::Gateway]);
    }

    #[test]
    fn a_view_narrows_what_the_palette_offers() {
        let s = State::new(View::Infrastructure);
        let rows = s.rows();
        assert!(rows.contains(&ShapeKind::Node) && rows.contains(&ShapeKind::Network));
        assert!(!rows.contains(&ShapeKind::Service), "another layer's kinds are not offered");
        assert!(rows.contains(&ShapeKind::Note) && !rows.contains(&ShapeKind::Box), "a note is; the whiteboard is not");
        assert_eq!(rows.len(), 21, "nineteen kinds — eight of them boxes — and two annotations");
        assert!(rows.contains(&ShapeKind::Transform), "a transform is infrastructure");
    }

    #[test]
    fn the_direction_keys_name_the_eight_handles() {
        assert_eq!(dir_of('l'), Some(3));
        assert_eq!(dir_of('Y'), Some(0));
        assert_eq!(dir_of('n'), Some(4));
        assert_eq!(dir_of('q'), None);
    }

    #[test]
    fn relating_dims_the_kinds_that_can_only_be_plainly_linked_from_here() {
        let s = State::relating(View::Application, ShapeKind::Service, None);
        assert!(s.specific(ShapeKind::Topic), "a service publishes to a topic");
        assert!(!s.specific(ShapeKind::System), "a service and a system boundary can only be plainly linked");
        assert!(!s.specific(ShapeKind::Note), "and so can a service and a note");
        assert!(State::new(View::Application).specific(ShapeKind::System), "adding dims nothing");
    }

    #[test]
    fn an_object_type_opens_with_its_schema_on_top_and_every_kind_still_below() {
        let s = State::relating(View::Ontology, ShapeKind::ObjectType, None);
        let e = s.entries();
        assert_eq!(e.first(), Some(&(Some(RelationKind::LinkType), ShapeKind::ObjectType)), "the schema leads");
        assert!(e.contains(&(Some(RelationKind::Implements), ShapeKind::Interface)));
        assert!(e.contains(&(Some(RelationKind::Uses), ShapeKind::ValueType)));
        let kinds: Vec<ShapeKind> = e.iter().filter(|(r, _)| r.is_none()).map(|(_, k)| *k).collect();
        assert_eq!(kinds, s.rows(), "every kind the view shows is still offered, after the lines");
        assert!(kinds.contains(&ShapeKind::ActionType), "including the ones no suggestion reaches");
    }

    #[test]
    fn suggestions_come_in_family_order_and_answer_to_the_search() {
        let mut s = State::relating(View::Ontology, ShapeKind::ActionType, None);
        let fams: Vec<Family> = s.suggested().iter().map(|(r, _)| r.family()).collect();
        let mut sorted = fams.clone();
        sorted.sort_by_key(|f| Family::ALL.iter().position(|g| g == f));
        assert_eq!(fams, sorted, "grouped: one run per family");
        s.retype(|f| f.push_str("calls"));
        assert_eq!(s.suggested(), vec![(RelationKind::Calls, ShapeKind::Function)], "typing a relation's name finds its lines");
        s.move_by(0);
        assert_eq!((s.via(), s.picked()), (Some(RelationKind::Calls), Some(ShapeKind::Function)));
    }

    #[test]
    fn adding_and_freeform_suggest_nothing() {
        assert!(State::new(View::Ontology).suggested().is_empty());
        assert!(State::relating(View::Freeform, ShapeKind::Box, None).suggested().is_empty());
    }

    #[test]
    fn turned_to_another_layer_it_offers_that_layer_s_kinds_and_keeps_the_search() {
        let mut s = State::new(View::Infrastructure);
        s.retype(|f| f.push('e'));
        s.move_by(2);
        s.turn_to(View::Application);
        assert_eq!((s.sel, s.filter.as_str()), (0, "e"), "from the top, with what was typed");
        let rows = s.rows();
        assert!(rows.contains(&ShapeKind::Service) && !rows.contains(&ShapeKind::Node), "{rows:?}");
    }

    #[test]
    fn the_selection_wraps_and_survives_an_empty_filter() {
        let mut s = State::new(View::Business);
        s.move_by(-1);
        assert_eq!(s.sel, s.rows().len() - 1);
        s.retype(|f| f.push_str("zzzz"));
        s.move_by(1);
        assert_eq!(s.sel, 0);
        assert_eq!(s.picked(), None);
    }
}
