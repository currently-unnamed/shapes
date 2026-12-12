//! The problems — a click on the header's `⚠`; `g!`; `:problems`. What the rules refuse, listed.
//!
//! The header counts what is refused on the whole tab, and a count is a question: *which*?
//! `:lint` answers with the first and goes there, which is right for one and tedious for nine.
//! This is the list: every refused line and every refused reference, on every layer, a row
//! each, with the whole of the reason for the one the selection is on — one at a time, in
//! full, where a row has no room for it. Enter goes to it: its layer, the cursor on it, and
//! the reason said again on the footer where the work is.
//!
//! It lists what [`App::problem_list`] finds, which is also what the header counts, so the
//! number and the rows cannot differ. Nothing in it can be changed: the fix is on the diagram.

use super::{chrome, theme};
use crate::model::{ElementId, RelationId};
use crate::ontology::Layer;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// What a problem is a problem with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    /// A line the rules refuse, between two things on one layer.
    Line(RelationId),
    /// A reference the rules refuse, or one whose target is gone — made by this element.
    Reference(ElementId),
    /// A shape itself: one the workbench's ontology export no longer defines.
    Thing(ElementId),
}

#[derive(Clone, Debug)]
pub struct Row {
    /// Which of the tab's diagrams it is on, and that diagram's layer — `None` on a sketch.
    pub at: usize,
    pub layer: Option<Layer>,
    pub what: What,
    /// The two ends, in words: "orders-pg → Order (ontology)".
    pub who: String,
    /// What kind of thing was refused: the line's kind, or "reference".
    pub kind: String,
    pub why: &'static str,
}

pub struct State {
    pub rows: Vec<Row>,
    pub sel: usize,
    /// How far the list is scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
    /// Where each row was drawn, written by the draw and read by a click — the list has a
    /// heading wherever the layer changes, so only the draw knows where a row is.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// The whole panel, as drawn: a click outside it closes it.
    pub area: std::cell::Cell<Rect>,
}

impl State {
    pub fn new(rows: Vec<Row>) -> State {
        State { rows, sel: 0, scroll: Default::default(), drawn: Default::default(), area: Default::default() }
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

    /// The row at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn row_at(&self, col: u16, row: u16) -> Option<usize> {
        self.hovered(col, row).map(|(_, i)| i)
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        let a = self.area.get();
        col >= a.x && col < a.right() && row >= a.y && row < a.bottom()
    }
}

pub const WIDTH: u16 = 100;
/// Lines kept under the list for the picked row's reason, and the rule above them.
const REASON: usize = 4;

pub fn height(state: &State, avail: u16) -> u16 {
    let headings = state.rows.iter().map(|r| r.at).collect::<std::collections::BTreeSet<_>>().len();
    ((state.rows.len() + headings + REASON + 3) as u16).min(avail)
}

pub struct Panel<'a> {
    pub state: &'a State,
}

impl Widget for Panel<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(area);
        let n = s.rows.len();
        let inner = chrome::panel(buf, area, &format!("{n} thing{} the rules refuse — on this tab", if n == 1 { "" } else { "s" }), theme::t().red);
        let body = chrome::hint(buf, inner, " j/k pick   enter go to it   click picks, double click goes   esc");
        let dim = Style::new().fg(theme::t().dim);
        // The list above, the picked row's reason below it.
        let list_h = (body.height as usize).saturating_sub(REASON);
        let mut lines: Vec<(Line, Option<usize>)> = Vec::new();
        let mut last: Option<usize> = None;
        for (i, r) in s.rows.iter().enumerate() {
            if last != Some(r.at) {
                last = Some(r.at);
                let (name, color) = r.layer.map_or(("freeform", theme::t().sand), |l| (l.name(), theme::layer_color(l)));
                lines.push((Line::styled(format!(" ── {name}"), Style::new().fg(color)), None));
            }
            let on = i == s.sel;
            let who = if on { Style::new().fg(theme::t().inverse).bg(theme::t().red).bold() } else { Style::new().fg(theme::t().ink) };
            lines.push((Line::from(vec![Span::raw(format!(" {} ", chrome::marker(on))), Span::styled(r.who.clone(), who), Span::styled(format!("  {}", r.kind), dim)]), Some(i)));
        }
        // Keep the picked row in sight.
        let cur = lines.iter().position(|(_, i)| *i == Some(s.sel)).unwrap_or(0);
        let off = s.scroll.offset(cur, lines.len(), list_h);
        let mut drawn = Vec::new();
        let mut out: Vec<Line> = Vec::new();
        for (k, (line, i)) in lines.into_iter().skip(off).take(list_h).enumerate() {
            if let Some(i) = i {
                drawn.push((Rect { x: body.x, y: body.y + k as u16, width: body.width, height: 1 }, i));
            }
            out.push(line);
        }
        *s.drawn.borrow_mut() = drawn;
        while out.len() < list_h {
            out.push(Line::raw(""));
        }
        // The reason, whole: the one thing a row has no room for.
        if let Some(r) = s.picked() {
            out.push(Line::styled(format!(" {}", r.who), Style::new().fg(theme::t().red).bold()));
            for l in chrome::wrap(r.why, (body.width as usize).saturating_sub(2)).into_iter().take(REASON - 1) {
                out.push(Line::styled(format!(" {l}"), Style::new().fg(theme::t().ink)));
            }
        }
        Paragraph::new(out).render(body, buf);
    }
}
