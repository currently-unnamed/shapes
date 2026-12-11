//! The reference picker — `R` on a shape; `:refer`.
//!
//! A line joins two things on one layer. What a thing on one layer has to do with a thing on
//! another is a *reference*: the entity is stored in that database, the service runs on that
//! node. It cannot be drawn by carrying a line to the other shape, because the other shape
//! is not on screen — it is on another layer. So it is picked from a list: everything on the
//! tab's other layers, layer by layer.
//!
//! It has the relation picker's grammar, for the same reason. The things the rules let this
//! shape refer to come first and lit, with the verb the reference would say; the rest are
//! dimmed with the reason beside them. The rules are advisory, so a dimmed row can still be
//! chosen — the reference is kept and marked, and `:lint` lists it — but the reason is on
//! screen at the one moment it can change a mind.
//!
//! Enter makes a reference or takes it away; the list stays open, because a service refers
//! to several things. Underneath is the other direction, which is never stored and always
//! asked: what refers to *this*.

use super::{chrome, theme};
use crate::model::{Document, Element, ElementId, Ref, REFERENCE_GONE};
use crate::ontology::{self, Layer, ShapeKind};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// Something this shape could refer to — or does, and should not, or no longer can.
pub struct Row {
    pub to: Ref,
    pub name: String,
    /// The target's kind; `None` when the target is gone and only the reference is left.
    pub kind: Option<ShapeKind>,
    /// The verb the reference says, or why the rules refuse it.
    pub says: Result<&'static str, &'static str>,
    /// Whether the shape refers to it now.
    pub on: bool,
}

pub struct State {
    pub from: ElementId,
    pub sel: usize,
    /// Every candidate on the other layers, allowed first, then the refused.
    pub rows: Vec<Row>,
    /// What refers to this shape, from the other layers: `(layer, name, verb or reason)`.
    pub by: Vec<(Layer, String, Result<&'static str, &'static str>)>,
    /// Why this shape's kind refers to nothing at all, if that is so — said once, in place
    /// of a list in which every row would be refused for the same reason.
    pub nothing: Option<&'static str>,
}

impl State {
    /// The picker for `from`, an element of `here`, among the tab's `layers` — `here`
    /// itself included; it is skipped, since nothing on one's own layer is referred to.
    pub fn new(from: &Element, here: &Document, layers: &[&Document]) -> State {
        let home = here.metadata.view;
        let nothing = ontology::refers_to_nothing(from.kind);
        let mut rows = Vec::new();
        // A kind that refers to nothing has no candidates worth listing — only, below, any
        // reference it was given anyway, so that it can be taken away.
        for d in layers.iter().filter(|d| d.metadata.view != home && nothing.is_none()) {
            let Some(layer) = d.metadata.view.layer() else { continue };
            // A thing with a kind: a note or a boundary is not something to depend on, and
            // listing every one of them refused would bury the rows that matter.
            for t in d.elements_in_order().into_iter().filter(|t| !t.kind.is_sketch() && !t.kind.is_composite()) {
                let to = Ref { layer, id: t.id };
                rows.push(Row { to, name: t.display(), kind: Some(t.kind), says: ontology::refers(from.kind, t.kind), on: from.refs.contains(&to) });
            }
        }
        // A reference that is not among the candidates — its target deleted, or made by a
        // kind that refers to nothing: still listed, so it can be taken away.
        for to in &from.refs {
            if !rows.iter().any(|r| r.to == *to) {
                let target = layers.iter().find(|d| d.metadata.view.layer() == Some(to.layer)).and_then(|d| d.element(to.id));
                rows.push(match target {
                    Some(t) => Row { to: *to, name: t.display(), kind: Some(t.kind), says: ontology::refers(from.kind, t.kind), on: true },
                    None => Row { to: *to, name: "(gone)".into(), kind: None, says: Err(REFERENCE_GONE), on: true },
                });
            }
        }
        // Stable, so each half keeps the layers' order and each layer its diagram's.
        rows.sort_by_key(|r| r.says.is_err());

        // The other direction: who, on the other layers, refers to this.
        let mut by = Vec::new();
        if let Some(here_layer) = home.layer() {
            let me = Ref { layer: here_layer, id: from.id };
            for d in layers.iter().filter(|d| d.metadata.view != home) {
                let Some(layer) = d.metadata.view.layer() else { continue };
                for e in d.elements_in_order().into_iter().filter(|e| e.refs.contains(&me)) {
                    by.push((layer, e.display(), ontology::refers(e.kind, from.kind)));
                }
            }
        }
        // Open on what it already refers to, if anything: that is what `R` is most often
        // pressed to look at.
        let sel = rows.iter().position(|r| r.on).unwrap_or(0);
        State { from: from.id, sel, rows, by, nothing }
    }

    pub fn picked(&self) -> Option<&Row> {
        self.rows.get(self.sel)
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.rows.len();
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
        }
    }

    /// Put the selection back on the same target after the list is rebuilt.
    pub fn keep(mut self, on: Option<Ref>) -> State {
        if let Some(at) = on.and_then(|to| self.rows.iter().position(|r| r.to == to)) {
            self.sel = at;
        }
        self
    }
}

pub const WIDTH: u16 = 100;

pub fn height(state: &State, avail: u16) -> u16 {
    let by = if state.by.is_empty() { 0 } else { state.by.len() + 2 };
    // A kind that refers to nothing says why, in up to two lines at this width.
    let said = if state.nothing.is_some() { 2 } else { 0 };
    ((lines(state).len().max(1) + said + by + 3) as u16).min(avail)
}

enum Line_ {
    /// Where the lit half ends and the refused half begins.
    Refused,
    Layer(Layer, bool),
    Item(usize),
}

/// The rows with their headings: a layer heading wherever the layer changes, and once more
/// after the refused divider, since both halves run in layer order.
fn lines(state: &State) -> Vec<Line_> {
    let mut out = Vec::new();
    let mut last: Option<(Layer, bool)> = None;
    for (i, r) in state.rows.iter().enumerate() {
        let lit = r.says.is_ok();
        if !lit && last.is_none_or(|(_, l)| l) {
            out.push(Line_::Refused);
        }
        if last != Some((r.to.layer, lit)) {
            out.push(Line_::Layer(r.to.layer, lit));
        }
        last = Some((r.to.layer, lit));
        out.push(Line_::Item(i));
    }
    out
}

pub struct Picker<'a> {
    pub state: &'a State,
    pub doc: &'a Document,
}

impl Widget for Picker<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let name = self.doc.element(s.from).map(|e| e.display()).unwrap_or_else(|| "?".into());
        let accent = self.doc.element(s.from).map_or(theme::t().yellow, |e| theme::layer_color(e.kind.layer()));
        let inner = chrome::panel(buf, area, &format!("{name} refers to — on the other layers"), accent);
        let body = chrome::hint(buf, inner, " j/k pick   enter refer / stop   g go there   esc");
        let cols = body.width as usize;
        let dim = Style::new().fg(theme::t().dim);
        let all = lines(s);
        let by_rows = if s.by.is_empty() { 0 } else { s.by.len() + 2 };
        let view = (body.height as usize).saturating_sub(by_rows);
        let cur = all.iter().position(|r| matches!(r, Line_::Item(i) if *i == s.sel)).unwrap_or(0);
        let off = cur.saturating_sub(view.saturating_sub(2)).min(all.len().saturating_sub(view));
        let mut out: Vec<Line> = Vec::new();
        match s.nothing {
            // Said once, wrapped, rather than beside every row.
            Some(why) => out.extend(chrome::wrap(why, cols.saturating_sub(2)).into_iter().map(|l| Line::styled(format!(" {l}"), dim))),
            None if all.is_empty() => out.push(Line::styled(" nothing on the other layers yet — gl turns to one, and what is drawn there is listed here", dim)),
            None => {}
        }
        for row in all.iter().skip(off).take(view) {
            let i = match row {
                Line_::Refused => {
                    out.push(Line::styled(" refused from here — kept anyway, and marked", dim.bold()));
                    continue;
                }
                Line_::Layer(l, lit) => {
                    let ls = if *lit { Style::new().fg(theme::layer_color(*l)).italic() } else { dim.italic() };
                    out.push(Line::from(vec![Span::styled(format!(" ── {} ", l.name()), ls), Span::styled(format!("· {}", l.tagline()), dim.italic())]));
                    continue;
                }
                Line_::Item(i) => *i,
            };
            let r = &s.rows[i];
            let on = i == s.sel;
            let colour = theme::layer_color(r.to.layer);
            // A tick for a reference that is made; the row's own colours for the rest.
            let head = format!("{}{} {:<24} {:<12}", chrome::marker(on), if r.on { "✓" } else { " " }, clip(&r.name, 24), r.kind.map_or("", |k| k.short()));
            let (hs, ts) = match (on, r.says.is_ok()) {
                (true, _) => (Style::new().fg(theme::t().inverse).bg(colour).bold(), Style::new().fg(theme::t().ink)),
                (false, true) => (Style::new().fg(colour).bold(), Style::new().fg(theme::t().muted)),
                (false, false) => (dim, dim),
            };
            // A reason is about the shape that refers, so a run of refused rows shares one:
            // it is written beside the first of the run, and beside whichever row the
            // selection is on, and the rows between are left quiet.
            let repeats = i > 0 && s.rows[i - 1].says == r.says && !on && !r.on;
            let tail = match r.says {
                Ok(verb) => format!(" {verb}"),
                Err(_) if repeats => String::new(),
                Err(why) => format!("  · {why}"),
            };
            let room = cols.saturating_sub(head.chars().count());
            out.push(Line::from(vec![Span::styled(head, hs), Span::styled(clip(&tail, room), if r.says.is_err() && r.on { ts.fg(theme::t().red) } else { ts })]));
        }
        if !s.by.is_empty() {
            out.push(Line::raw(""));
            out.push(Line::styled(" referred to by", dim.bold()));
            for (layer, who, says) in &s.by {
                let (verb, style) = match says {
                    Ok(v) => (*v, Style::new().fg(theme::t().muted)),
                    Err(_) => ("refers to this, and the rules refuse it", Style::new().fg(theme::t().red)),
                };
                out.push(Line::from(vec![
                    Span::styled(format!("   {:<24} ", clip(who, 24)), Style::new().fg(theme::layer_color(*layer)).bold()),
                    Span::styled(format!("{:<14}", layer.name()), dim),
                    Span::styled(verb.to_string(), style),
                ]));
            }
        }
        Paragraph::new(out).render(body, buf);
    }
}

fn clip(s: &str, room: usize) -> String {
    if s.chars().count() <= room { s.to_string() } else { s.chars().take(room.saturating_sub(1)).chain(['…']).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tab;
    use crate::ontology::View;

    /// A tab with two entities on the data layer, a database and a node on the infrastructure
    /// layer, an object type on the ontology layer and a service on the application layer.
    fn tab() -> Tab {
        let mut t = Tab::new("model", View::Data);
        t.layers[0].add(ShapeKind::Entity, "customer", 0.0, 0.0);
        t.layers[0].add(ShapeKind::Entity, "order", 40.0, 0.0);
        t.layers[1].add(ShapeKind::Database, "orders-pg", 0.0, 0.0);
        t.layers[1].add(ShapeKind::Node, "k8s", 40.0, 0.0);
        t.layers[1].add(ShapeKind::Network, "prod vpc", 0.0, 20.0);
        t.layers[2].add(ShapeKind::ObjectType, "Order", 0.0, 0.0);
        t.layers[3].add(ShapeKind::Service, "orders", 0.0, 0.0);
        t
    }

    fn docs(t: &Tab) -> Vec<&Document> {
        t.layers.iter().collect()
    }

    #[test]
    fn the_picker_lists_the_other_layers_with_what_may_be_referred_to_first() {
        let t = tab();
        let db = t.layers[1].element(0).unwrap();
        let st = State::new(db, &t.layers[1], &docs(&t));
        let names: Vec<&str> = st.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["customer", "order", "Order", "orders"], "the entities it can store first, on the layer beneath; then what is not beneath it");
        assert_eq!(st.rows[0].says, Ok("stores"));
        assert!(st.rows[2].says.unwrap_err().contains("data layer"), "a database does not refer upward, and the reason says where it does refer");
        assert!(!names.contains(&"k8s") && !names.contains(&"prod vpc"), "nothing on its own layer: that is what lines are for");
        assert!(st.rows.iter().all(|r| !r.on) && st.by.is_empty());
    }

    #[test]
    fn it_opens_on_what_is_already_referred_to_and_says_who_refers_back() {
        let mut t = tab();
        let db = Ref { layer: Layer::Infrastructure, id: 0 };
        let (customer, order) = (Ref { layer: Layer::Data, id: 0 }, Ref { layer: Layer::Data, id: 1 });
        assert!(t.layers[1].toggle_ref(0, customer) && t.layers[1].toggle_ref(0, order), "one database, two entities");
        t.layers[2].toggle_ref(0, db);
        let st = State::new(t.layers[1].element(0).unwrap(), &t.layers[1], &docs(&t));
        assert_eq!(st.picked().map(|r| (r.name.as_str(), r.on)), Some(("customer", true)));
        // And the database, from above: the object type it embodies refers to it.
        let by: Vec<(&str, &str)> = st.by.iter().map(|(l, n, _)| (l.name(), n.as_str())).collect();
        assert_eq!(by, [("ontology", "Order")]);
        assert_eq!(st.by[0].2, Ok("is embodied by"));
        // Seen from an entity: nothing it refers to — said once, not row by row — and the
        // database that stores it.
        let st = State::new(t.layers[0].element(1).unwrap(), &t.layers[0], &docs(&t));
        assert!(st.rows.is_empty() && st.nothing.is_some_and(|why| why.contains("ground")), "the data refers to nothing");
        let by: Vec<(&str, &str)> = st.by.iter().map(|(l, n, _)| (l.name(), n.as_str())).collect();
        assert_eq!(by, [("infrastructure", "orders-pg")]);
        assert_eq!(st.by[0].2, Ok("stores"));
    }

    #[test]
    fn a_reference_to_something_deleted_is_still_listed_so_it_can_be_taken_away() {
        let mut t = tab();
        t.layers[1].toggle_ref(0, Ref { layer: Layer::Data, id: 1 });
        t.layers[0].remove_element(1);
        let st = State::new(t.layers[1].element(0).unwrap(), &t.layers[1], &docs(&t));
        let gone = st.rows.iter().find(|r| r.on).expect("the reference is still there");
        assert_eq!((gone.name.as_str(), gone.kind, gone.says), ("(gone)", None, Err(REFERENCE_GONE)));
        assert_eq!(st.picked().map(|r| r.to), Some(gone.to), "and the picker opens on it");
    }

    #[test]
    fn the_picker_draws_its_layers_a_tick_and_the_reasons() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut t = tab();
        t.layers[1].toggle_ref(0, Ref { layer: Layer::Data, id: 1 });
        let st = State::new(t.layers[1].element(0).unwrap(), &t.layers[1], &docs(&t));
        let mut term = Terminal::new(TestBackend::new(WIDTH, 18)).unwrap();
        term.draw(|f| f.render_widget(Picker { state: &st, doc: &t.layers[1] }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("orders-pg refers to") && out.contains("── data") && out.contains("── application"), "{out}");
        assert!(out.contains("✓ order") && out.contains("stores"), "{out}");
        assert!(out.contains("refused from here") && out.contains("· a database or a storage service refers to the entitie"), "{out}");
        assert_eq!(out.matches("· a database or a storage service refers to").count(), 1, "the reason is the shape's own: said once for the run, not beside every row");
        // Empty, it says how to get something to refer to.
        let lone = Tab::new("empty", View::Infrastructure);
        let mut d = lone.layers[1].clone();
        let id = d.add(ShapeKind::Database, "e", 0.0, 0.0);
        let st = State::new(d.element(id).unwrap(), &d, &lone.layers.iter().collect::<Vec<_>>());
        term.draw(|f| f.render_widget(Picker { state: &st, doc: &d }, f.area())).unwrap();
        let out: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(out.contains("nothing on the other layers yet"), "{out}");
    }
}
