//! The drawing-layer browser — `:stack`.
//!
//! Most diagram tools have layers and show you none of them: "to front" and "to back" and
//! that is all. This is the picture editor's answer instead — the stack, top layer first, each
//! shown or hidden, unlocked or locked, with what sits on it counted; the one new things go on
//! marked; things moved between them — and under the layer the selection is on, what is on
//! it: its shapes in the order they are drawn, front first, and its lines. A panel, docked
//! on the right like the sheet, with the keyboard while it is up.

use super::{chrome, theme};
use crate::model::Document;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 40;

pub struct State {
    /// Index into the stack as shown — top first.
    pub sel: usize,
    /// A name being typed, for a new layer or a rename of the selected one.
    pub editing: Option<(Naming, super::input::Input)>,
    /// `g` was pressed: the next `]` or `[` goes all the way.
    pub g: bool,
}

/// The most rows of a layer's shapes and lines listed under it.
const LISTED: usize = 14;

/// How tall the browser is: the stack, the selected layer's things under it, and the
/// panel's own rows.
pub fn height(st: &State, doc: &Document) -> u16 {
    let listed = st.selected(doc).map_or(0, |id| {
        let (els, rels) = doc.layer_count(id);
        (els + rels).min(LISTED) + usize::from(els + rels > LISTED)
    });
    (doc.layers.len() + listed + 6) as u16
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Naming {
    New,
    Rename,
}

impl State {
    pub fn new(doc: &Document) -> State {
        // Start on the current layer.
        let n = doc.layers.len();
        let sel = doc.layers.iter().position(|l| l.id == doc.metadata.layer).map(|i| n - 1 - i).unwrap_or(0);
        State { sel, editing: None, g: false }
    }

    /// The layer id at the selection: the stack is shown top first.
    pub fn selected(&self, doc: &Document) -> Option<u32> {
        let n = doc.layers.len();
        if n == 0 {
            return None;
        }
        doc.layers.get(n - 1 - self.sel.min(n - 1)).map(|l| l.id)
    }

    pub fn move_by(&mut self, delta: isize, doc: &Document) {
        let n = doc.layers.len() as isize;
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n) as usize;
        }
    }

    pub fn select(&mut self, id: u32, doc: &Document) {
        let n = doc.layers.len();
        if let Some(i) = doc.layers.iter().position(|l| l.id == id) {
            self.sel = n - 1 - i;
        }
    }
}

pub struct Browser<'a> {
    pub state: &'a State,
    pub doc: &'a Document,
    /// The layer the cursor's shape or relation is on, to mark it.
    pub cursor_layer: Option<u32>,
    /// The shape the cursor is on, to mark it in the list.
    pub cursor: Option<crate::model::ElementId>,
    /// The picked set, marked the same way.
    pub picked: &'a [crate::model::ElementId],
}

impl Widget for Browser<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let inner = chrome::panel(buf, area, "layers — top first", theme::t().purple);
        let hint = match &self.state.editing {
            Some((Naming::New, _)) => " name the new layer — enter, or esc",
            Some((Naming::Rename, _)) => " rename — enter, or esc",
            None => " j/k  ] [ order  space show/hide  l lock  enter current  m move here  n new  r rename  J/K reorder  d delete  esc",
        };
        let body = chrome::hint(buf, inner, hint);
        let mut lines: Vec<Line> = vec![Line::styled(" ● shown ○ hidden 🔒 locked ▸ current ← here", Style::new().fg(theme::t().dim)), Line::raw("")];
        let n = self.doc.layers.len();
        // The name being typed: how far into its row it is, and which row that is.
        let mut field: Option<(usize, usize)> = None;
        for (row, l) in self.doc.layers.iter().rev().enumerate() {
            let on = row == self.state.sel;
            let current = l.id == self.doc.metadata.layer;
            let (els, rels) = self.doc.layer_count(l.id);
            let eye = if l.visible { "●" } else { "○" };
            let lock = if l.locked { "🔒" } else { "  " };
            let name = match &self.state.editing {
                // Its words and a cell for the cursor after them: painted over below.
                Some((Naming::Rename, t)) if on => {
                    field = Some((format!("{}{eye} {lock} ", chrome::marker(current)).chars().count(), lines.len()));
                    format!("{t} ")
                }
                _ => l.name.clone(),
            };
            let here = if self.cursor_layer == Some(l.id) { " ←" } else { "" };
            let text = format!("{}{eye} {lock} {:<16} {els:>3} sh {rels:>3} rel{here}", chrome::marker(current), name);
            let style = match (on, l.visible) {
                (true, _) => Style::new().fg(theme::t().inverse).bg(theme::t().purple).bold(),
                (false, true) => Style::new().fg(theme::t().ink),
                (false, false) => Style::new().fg(theme::t().dim),
            };
            lines.push(Line::styled(fit(&text, body.width as usize), style));
            // Under the selected layer, what is on it: its shapes in the drawing order, the
            // front one first, then its lines. The list begins at the cursor's shape when
            // that is further down than there is room for.
            if on {
                let shapes: Vec<&crate::model::Element> = self.doc.elements.iter().rev().filter(|e| e.layer == l.id).collect();
                let rels: Vec<&crate::model::Relation> = self.doc.relations.iter().filter(|r| r.layer == l.id).collect();
                let name = |id| self.doc.element(id).map_or_else(|| "?".to_string(), |e| e.display());
                let mut rows: Vec<(String, bool)> = shapes
                    .iter()
                    .map(|e| {
                        let marked = self.cursor == Some(e.id) || self.picked.contains(&e.id);
                        (format!("     {:<8} {}{}", e.kind.short(), e.display(), if marked { " ←" } else { "" }), marked)
                    })
                    .collect();
                rows.extend(rels.iter().map(|r| (format!("     {:<8} {} → {}", "line", name(r.from), name(r.to)), false)));
                let from = rows.iter().position(|r| r.1).filter(|at| *at >= LISTED).map_or(0, |at| at + 1 - LISTED);
                let more = rows.len().saturating_sub(from + LISTED);
                for (text, marked) in rows.into_iter().skip(from).take(LISTED) {
                    let style = if marked { Style::new().fg(theme::t().yellow).bold() } else { Style::new().fg(theme::t().muted) };
                    lines.push(Line::styled(fit(&text, body.width as usize), style));
                }
                if more > 0 {
                    lines.push(Line::styled(format!("     … {more} more"), Style::new().fg(theme::t().dim)));
                }
            }
        }
        if let Some((Naming::New, t)) = &self.state.editing {
            field = Some((NEW.chars().count(), lines.len()));
            lines.push(Line::styled(format!("{NEW}{t} "), Style::new().fg(theme::t().green).bold()));
        }
        let _ = n;
        Paragraph::new(lines).render(body, buf);
        if let (Some((at, row)), Some((_, typed))) = (field, &self.state.editing) {
            typed.over(buf, (body.x, body.y + row as u16), at, (body.right(), body.bottom()));
        }
    }
}

/// What the row a new layer is named on begins with.
const NEW: &str = " new: ";

fn fit(s: &str, room: usize) -> String {
    super::chrome::fit(s, room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_shows_the_stack_top_first_and_starts_on_the_current_layer() {
        let mut doc = Document::default();
        let top = doc.add_layer("notes");
        let s = State::new(&doc);
        assert_eq!(s.sel, 0, "the current layer is the new one, which is on top");
        assert_eq!(s.selected(&doc), Some(top));
        let mut s = s;
        s.move_by(1, &doc);
        assert_eq!(s.selected(&doc), Some(0));
        s.move_by(1, &doc);
        assert_eq!(s.selected(&doc), Some(top), "wraps");
    }
}
