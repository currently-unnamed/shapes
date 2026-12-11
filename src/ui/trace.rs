//! The trace — `gs` on a shape; `:trace`. What it rests on, and what rests on it.
//!
//! `R` makes references and `gr` follows one. Neither answers the question the stack is for:
//! standing on this database, what is here *because of it*? The trace is that reading, for
//! one thing: every riser that leaves it and every riser that reaches it, each in words, on
//! every layer at once. It is read from [`planes::compose`], so it says what the drawn stack
//! and `--planes` say — the verbs read back from the far end, and what is derived through two
//! references in a row, are worked out there and nowhere else.
//!
//! It changes nothing: there is nothing in it to make or take away, only somewhere to go.
//! Enter goes to the thing on the row — its layer, the cursor on it — and `gR` comes back.

use super::{chrome, theme};
use crate::model::{ElementId, Ref};
use crate::ontology::{self, Layer};
use crate::planes::Stack;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub struct Row {
    /// The thing at the other end, which enter goes to.
    pub end: Ref,
    pub name: String,
    /// What is said, from this shape's end: "is stored in", "stores", "embodies" — or, of a
    /// reference the rules refuse, why.
    pub says: Result<&'static str, &'static str>,
    /// Worked out from two references in a row, and kept nowhere.
    pub derived: bool,
    /// It is this shape that rests on the other — a row of the first half.
    pub down: bool,
}

pub struct State {
    pub name: String,
    pub layer: Layer,
    pub sel: usize,
    /// What it rests on, then what rests on it.
    pub rows: Vec<Row>,
}

impl State {
    /// The trace of the thing `id` on `layer`, read off the stack. A refused reference is a
    /// row from the end that made it — that is where it can be mended — and is not read back
    /// from the other, where there is nothing true to say of it.
    pub fn new(stack: &Stack, layer: Layer, id: ElementId) -> State {
        let me = Ref { layer, id };
        let called = |end: Ref| stack.name(end).unwrap_or_else(|| "(gone)".into());
        let mut rows: Vec<Row> = stack.down(layer, id).map(|r| Row { end: r.to, name: called(r.to), says: r.says, derived: r.derived, down: true }).collect();
        for r in stack.up(layer, id) {
            if let Some(verb) = r.says.ok().and_then(ontology::read_back) {
                rows.push(Row { end: r.from, name: called(r.from), says: Ok(verb), derived: r.derived, down: false });
            }
        }
        State { name: called(me), layer, sel: 0, rows }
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
}

pub const WIDTH: u16 = 96;

pub fn height(state: &State, avail: u16) -> u16 {
    // The rows, a heading for each half that has any, the title and the hint.
    let halves = [true, false].into_iter().filter(|d| state.rows.iter().any(|r| r.down == *d)).count();
    ((state.rows.len() + halves + 3) as u16).min(avail)
}

pub struct Panel<'a> {
    pub state: &'a State,
}

impl Widget for Panel<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let inner = chrome::panel(buf, area, &format!("{} — on the {} layer, and through the stack", s.name, s.layer.name()), theme::layer_color(s.layer));
        let body = chrome::hint(buf, inner, " j/k pick   enter go there (gR comes back)   esc");
        let dim = Style::new().fg(theme::t().dim);
        let mut out: Vec<Line> = Vec::new();
        let mut half: Option<bool> = None;
        for (i, r) in s.rows.iter().enumerate() {
            if half != Some(r.down) {
                half = Some(r.down);
                out.push(Line::styled(if r.down { " it rests on" } else { " resting on it" }, dim));
            }
            let on = i == s.sel;
            let accent = theme::layer_color(r.end.layer);
            let lead = match r.says {
                Ok(verb) => format!("{} {verb} ", chrome::marker(on)),
                Err(_) => format!("{} refers to ", chrome::marker(on)),
            };
            let name = if on { Style::new().fg(theme::t().inverse).bg(accent).bold() } else { Style::new().fg(accent).bold() };
            let mut spans = vec![Span::styled(lead, Style::new().fg(theme::t().ink)), Span::styled(r.name.clone(), name), Span::styled(format!("  {}", r.end.layer.name()), dim)];
            if r.derived {
                spans.push(Span::styled("  derived — through the entity that backs it", dim));
            }
            if let Err(why) = r.says {
                spans.push(Span::styled(format!("  {why}"), Style::new().fg(theme::t().red)));
            }
            out.push(Line::from(spans));
        }
        // Keep the picked row in sight in a short window.
        let cur = out.len().min(s.sel + 2);
        let off = cur.saturating_sub(body.height as usize);
        Paragraph::new(out.into_iter().skip(off).collect::<Vec<_>>()).render(body, buf);
    }
}
