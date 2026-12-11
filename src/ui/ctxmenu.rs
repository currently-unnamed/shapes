//! The context menu — what a right-click on a shape or a line raises.
//!
//! A short list, at the pointer, of what can be done to the thing clicked: its properties,
//! its label, a connected shape, what it refers to, copy, delete. It is the answer to "what
//! can I do with this" for a hand that is already on the mouse — the same question `?`
//! answers for a hand on the keyboard, narrowed to one thing.
//!
//! Nothing on it is its own. Every entry is a command from the command table, shown with
//! the key that does it — so the menu teaches the keys as it is used — and run by replaying
//! that key, so there is still exactly one path through which anything happens. An entry
//! the table refuses here is dimmed, and choosing it says why.
//!
//! It goes as easily as it came: `esc`, or a click anywhere off it.

use super::keymap::{Avail, Cmd};
use super::{chrome, theme};
use ratatui::prelude::*;

/// One thing the menu offers: what it says, and the command that does it.
pub struct Entry {
    pub label: String,
    pub cmd: &'static Cmd,
    /// Whether the command table allows it where the cursor now is.
    pub avail: Avail,
}

pub struct State {
    /// What it is about — a shape's name, a line's kind — for its title.
    pub title: String,
    /// The colour of the thing it is about.
    pub accent: Color,
    /// The screen cell the pointer was at: the menu opens from there.
    pub at: (u16, u16),
    pub entries: Vec<Entry>,
    pub sel: usize,
    /// Where it was last drawn — written by the draw, read by a click.
    pub drawn: std::cell::Cell<Rect>,
}

/// Wide enough for the longest entry and the key beside it.
pub const WIDTH: u16 = 32;

impl State {
    pub fn new(title: String, accent: Color, at: (u16, u16), entries: Vec<Entry>) -> State {
        // Open on the first thing that can be done.
        let sel = entries.iter().position(|e| e.avail.ok()).unwrap_or(0);
        State { title, accent, at, entries, sel, drawn: Default::default() }
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.entries.len() as isize;
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n) as usize;
        }
    }

    #[cfg(test)]
    pub fn picked(&self) -> Option<&Entry> {
        self.entries.get(self.sel)
    }

    /// Where it goes: down and right of the pointer, pulled back inside `within`.
    pub fn area(&self, within: Rect) -> Rect {
        let (w, h) = (WIDTH.min(within.width), (self.entries.len() as u16 + 1).min(within.height));
        let x = (self.at.0 + 1).min(within.right().saturating_sub(w)).max(within.x);
        let y = self.at.1.min(within.bottom().saturating_sub(h)).max(within.y);
        Rect { x, y, width: w, height: h }
    }

    /// The entry at a screen cell, if the cell is on one; `None` on the title or off the menu.
    pub fn entry_at(&self, col: u16, row: u16) -> Option<usize> {
        let a = self.drawn.get();
        let inside = col >= a.x && col < a.right() && row > a.y && row < a.bottom();
        inside.then(|| (row - a.y - 1) as usize).filter(|i| *i < self.entries.len())
    }

    /// Whether a screen cell is on the menu at all.
    pub fn contains(&self, col: u16, row: u16) -> bool {
        let a = self.drawn.get();
        col >= a.x && col < a.right() && row >= a.y && row < a.bottom()
    }
}

pub struct Menu<'a> {
    pub state: &'a State,
}

impl Widget for Menu<'_> {
    fn render(self, within: Rect, buf: &mut Buffer) {
        let s = self.state;
        let area = s.area(within);
        s.drawn.set(area);
        let inner = chrome::panel(buf, area, &s.title, s.accent);
        for (i, e) in s.entries.iter().enumerate() {
            let y = inner.y + i as u16;
            if y >= area.bottom() {
                break;
            }
            let on = i == s.sel;
            let style = match (on, e.avail.ok()) {
                (true, true) => Style::new().fg(theme::t().inverse).bg(s.accent).bold(),
                (true, false) => Style::new().fg(theme::t().dim).bg(theme::t().grid),
                (false, true) => Style::new().fg(theme::t().ink),
                (false, false) => Style::new().fg(theme::t().dim),
            };
            // The entry, and the key that does the same from the keyboard.
            let key = e.cmd.keys;
            let room = (area.width as usize).saturating_sub(key.chars().count() + 3);
            let label: String = e.label.chars().take(room).collect();
            buf.set_stringn(area.x, y, format!("{}{label:<room$} {key} ", chrome::marker(on)), area.width as usize, style);
            if !on {
                buf.set_stringn(area.right().saturating_sub(key.chars().count() as u16 + 1), y, key, key.chars().count(), Style::new().fg(theme::t().dim));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::keymap;
    use ratatui::{backend::TestBackend, Terminal};

    fn entry(label: &str, keys: &str, avail: Avail) -> Entry {
        Entry { label: label.into(), cmd: keymap::COMMANDS.iter().find(|c| c.keys == keys).expect("a command with those keys"), avail }
    }

    #[test]
    fn the_menu_opens_at_the_pointer_on_the_first_thing_that_can_be_done_and_shows_the_keys() {
        let s = State::new("CRM".into(), theme::t().aqua, (10, 4), vec![entry("Refer to…", "R", Avail::No("a freeform tab has no other layers")), entry("Properties…", "c", Avail::Yes), entry("Delete", "d", Avail::Yes)]);
        assert_eq!(s.picked().map(|e| e.label.as_str()), Some("Properties…"), "not on the one that is refused");
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| f.render_widget(Menu { state: &s }, f.area())).unwrap();
        let area = s.drawn.get();
        assert_eq!((area.x, area.y, area.height), (11, 4, 4), "down and right of the pointer, a row an entry under its title");
        let buf = term.backend().buffer();
        let row = |y: u16| (area.x..area.right()).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
        assert!(row(4).contains("CRM"));
        assert!(row(6).contains("Properties…") && row(6).trim_end().ends_with('c'), "the entry, and its key: {:?}", row(6));
        assert_eq!(buf[(area.x + 3, 5)].fg, theme::t().dim, "what the table refuses here is dimmed");
        // A click is on an entry, on the title, or off the menu.
        assert_eq!((s.entry_at(area.x + 3, 6), s.entry_at(area.x + 3, 4), s.entry_at(area.x - 1, 6)), (Some(1), None, None));
        assert!(s.contains(area.x + 3, 4) && !s.contains(area.x - 1, 6));
    }

    #[test]
    fn the_menu_is_pulled_back_inside_the_screen() {
        let s = State::new("x".into(), theme::t().aqua, (78, 23), vec![entry("Properties…", "c", Avail::Yes), entry("Delete", "d", Avail::Yes)]);
        let a = s.area(Rect::new(0, 0, 80, 24));
        assert_eq!((a.right(), a.bottom()), (80, 24), "{a:?}");
    }
}
