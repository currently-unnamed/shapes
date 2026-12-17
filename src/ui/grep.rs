//! `g/` from the workbench — a content search over every diagram under its root, not just the
//! names already on screen. `workbench.rs`'s own `/` only ever sees a row's name; this reads
//! `registry::Entry` instead, so a query matches a shape's label, its `ShapeKind`, its
//! `api_name`, or a property's — "which diagrams touch `orderId`" answers with the object
//! type that has it, wherever it is drawn, not with a row literally called that. One row per
//! `(entry, file)` pair, grep's own grain: a shape seen in three files is three rows, each
//! one `enter` away from opening that file, so a match is never a name you still have to go
//! find a file for by hand.

use std::path::{Path, PathBuf};

use super::{chrome, theme};
use crate::registry;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 72;

pub fn height(avail: u16) -> u16 {
    avail.saturating_sub(2).clamp(8, 30)
}

pub struct State {
    pub query: super::input::Input,
    pub sel: usize,
    /// How far the hits are scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
    /// Where each hit was drawn, written by the draw and read by a click and by the pointer
    /// resting: the list scrolls under the query line, so only the draw knows.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
}

impl State {
    pub fn new() -> State {
        State { query: Default::default(), sel: 0, scroll: Default::default(), drawn: Default::default() }
    }

    /// The hit at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn retype(&mut self, f: impl FnOnce(&mut super::input::Input)) {
        f(&mut self.query);
        self.sel = 0;
    }

    /// A key of the field's cursor — the arrows along it, `home`, `end`, `delete` — given
    /// to it. Whether it was one. What `delete` takes is a change to what is searched
    /// for, and the list starts again from its top.
    pub fn cursor_key(&mut self, k: crossterm::event::KeyEvent) -> bool {
        let before = self.query.to_string();
        let was = self.query.key(k);
        if self.query.as_str() != before {
            self.sel = 0;
        }
        was
    }

    pub fn move_by(&mut self, delta: isize, n: usize) {
        if n == 0 {
            self.sel = 0;
            return;
        }
        self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

#[derive(Clone)]
pub struct Hit {
    pub name: String,
    pub kind: crate::ontology::ShapeKind,
    pub path: PathBuf,
}

/// Every `(matching entry, file it is in)` pair, sorted by name then kind, an entry's files
/// in the order the folder lists them — empty for an empty query, the same as a real `grep`
/// with nothing to look for finds nothing rather than everything.
pub fn results(query: &str, registry: &registry::Registry) -> Vec<Hit> {
    let mut entries: Vec<&registry::Entry> = registry.entries.values().filter(|e| e.matches(query)).collect();
    // By kind after the name: the registry is a map, and two kinds of one name would
    // otherwise come out in whichever order it happened to hold them this run.
    entries.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.key.kind.name().cmp(b.key.kind.name())));
    let mut out = Vec::new();
    for e in entries {
        out.extend(e.seen_paths.iter().map(|path| Hit { name: e.name.clone(), kind: e.key.kind, path: path.clone() }));
    }
    out
}

pub struct Browser<'a> {
    pub state: &'a State,
    pub registry: Option<&'a registry::Registry>,
    /// The workbench's folder: a hit's file is named from here down. Every path under it
    /// starts the same way, and in a row this wide the start is all there would be room for.
    pub root: Option<&'a Path>,
}

impl Widget for Browser<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.state.drawn.borrow_mut().clear();
        let inner = chrome::panel(buf, area, "grep — search inside every diagram", theme::t().aqua);
        let hint = " type to search   ↑/↓ pick   enter opens the file   esc";
        let body = chrome::hint(buf, inner, hint);
        if body.height < 2 {
            return;
        }
        let prompt = " g/";
        Paragraph::new(Line::styled(prompt, Style::new().fg(theme::t().aqua).bold())).render(Rect { height: 1, ..body }, buf);
        let from = body.x + prompt.chars().count() as u16;
        self.state.query.paint(buf, from, body.y, body.right().saturating_sub(from) as usize, super::input::typed());
        let body = Rect { y: body.y + 1, height: body.height.saturating_sub(1), ..body };

        let Some(reg) = self.registry else {
            Paragraph::new(Line::styled(" no workbench open — open one with :workbench", Style::new().fg(theme::t().red))).render(body, buf);
            return;
        };
        let all = results(&self.state.query, reg);
        if all.is_empty() {
            let msg = if self.state.query.trim().is_empty() { " type a label, kind, api name or property".to_string() } else { format!(" nothing matches {:?}", self.state.query) };
            Paragraph::new(Line::styled(msg, Style::new().fg(theme::t().red))).render(body, buf);
            return;
        }
        let view = body.height as usize;
        let cur = self.state.sel.min(all.len() - 1);
        let off = self.state.scroll.offset(cur, all.len(), view);
        let mut lines: Vec<Line> = Vec::new();
        for (k, (i, hit)) in all.iter().enumerate().skip(off).take(view).enumerate() {
            let on = i == cur;
            self.state.drawn.borrow_mut().push((Rect { y: body.y + k as u16, height: 1, ..body }, i));
            let file = self.root.and_then(|root| hit.path.strip_prefix(root).ok()).unwrap_or(&hit.path);
            let text = format!(" {} — {} — {}", hit.name, hit.kind.name(), file.display());
            let style = if on { Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold() } else { Style::new().fg(theme::t().ink) };
            lines.push(Line::styled(fit(&text, body.width as usize), style));
        }
        Paragraph::new(lines).render(body, buf);
    }
}

fn fit(s: &str, room: usize) -> String {
    super::chrome::fit(s, room)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;
    use crate::ontology::ShapeKind;
    use crate::registry::{Entry, Ident, Key};
    use std::collections::HashMap;

    fn reg() -> registry::Registry {
        let mut entries = HashMap::new();
        entries.insert(
            Key { kind: ShapeKind::ObjectType, ident: Ident::Api("customer".into()) },
            Entry {
                rid: None,
                key: Key { kind: ShapeKind::ObjectType, ident: Ident::Api("customer".into()) },
                name: "Customer".into(),
                api_name: Some("customer".into()),
                properties: Vec::new(),
                status: Status::Active,
                facts: Default::default(),
                tags: Default::default(),
                seen_in: 2,
                seen_paths: vec![PathBuf::from("/root/a.json"), PathBuf::from("/root/sub/b.json")],
                drawn: Vec::new(),
            },
        );
        entries.insert(
            Key { kind: ShapeKind::Role, ident: Ident::Name("Ops".into()) },
            Entry {
                rid: None,
                key: Key { kind: ShapeKind::Role, ident: Ident::Name("Ops".into()) },
                name: "Ops".into(),
                api_name: None,
                properties: Vec::new(),
                status: Status::Active,
                facts: Default::default(),
                tags: Default::default(),
                seen_in: 1,
                seen_paths: vec![PathBuf::from("/root/c.json")],
                drawn: Vec::new(),
            },
        );
        registry::Registry { entries, edges: Vec::new(), ..Default::default() }
    }

    #[test]
    fn a_shape_in_several_files_is_one_row_per_file() {
        let hits = results("customer", &reg());
        assert_eq!(hits.len(), 2, "seen in two files — two rows, each openable on its own");
        let mut paths: Vec<&PathBuf> = hits.iter().map(|h| &h.path).collect();
        paths.sort();
        assert_eq!(paths, vec![&PathBuf::from("/root/a.json"), &PathBuf::from("/root/sub/b.json")]);
    }

    #[test]
    fn an_empty_query_finds_nothing_and_a_real_one_ignores_case() {
        assert!(results("", &reg()).is_empty(), "nothing typed, nothing found — not everything");
        assert_eq!(results("OPS", &reg()).len(), 1);
    }

    #[test]
    fn the_browser_draws_a_row_a_hit_and_a_click_finds_the_one_drawn_there() {
        let mut st = State::new();
        let area = Rect::new(0, 0, 60, 10);
        let draw = |st: &State, registry: Option<&registry::Registry>| {
            let mut buf = Buffer::empty(area);
            Browser { state: st, registry, root: Some(Path::new("/root")) }.render(area, &mut buf);
            (0..10).flat_map(|y| (0..60).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect::<String>()
        };
        assert!(draw(&st, Some(&reg())).contains("type a label"), "nothing typed yet: what there is to type");
        st.retype(|q| q.push_str("zzz"));
        assert!(draw(&st, Some(&reg())).contains("nothing matches"));
        assert!(draw(&st, None).contains("no workbench open"));
        st.retype(|q| *q = "customer".into());
        let out = draw(&st, Some(&reg()));
        assert!(out.contains("Customer — Object Type — a.json") && out.contains("Customer — Object Type — sub/b.json"), "a file is named from the workbench's folder down: {out}");
        assert_eq!(st.hovered(5, 1), None, "the query line, which is no hit");
        assert_eq!(st.hovered(5, 2).map(|(_, i)| i), Some(0));
        assert_eq!(st.hovered(5, 3).map(|(_, i)| i), Some(1));
        assert_eq!(st.hovered(5, 4), None, "under the last hit");
        st.move_by(-1, 2);
        assert_eq!(st.sel, 1, "the selection comes round");
    }
}
