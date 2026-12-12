//! The context menu — what a right-click on a shape or a line raises.
//!
//! A short list, at the pointer, of what can be done to the thing clicked: its properties,
//! its label, a connected shape, what it refers to, copy, delete. It is the answer to "what
//! can I do with this" for a hand that is already on the mouse — the same question `?`
//! answers for a hand on the keyboard, narrowed to one thing.
//!
//! (Over the workbench's panel the same menu lists the panel's own keys, the same way.)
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

/// What an entry replays to be done: a command of the command table, by its keys — or,
/// in the menu raised over the workbench's panel, one of the panel's own keys. Either way
/// it is a key, and the one path that key already has.
#[derive(Clone)]
pub enum Act {
    Table(&'static Cmd),
    Bench { keys: &'static str, key: crossterm::event::KeyCode },
    /// A command of the command line, as it is typed: `line` is run as it stands, or —
    /// when it wants something typed after it — put on the command line to be finished.
    Ex { shown: String, line: String, run: bool },
    /// A menu of its own: these entries, opened beside this one as a dropdown's are —
    /// and any of them may be a menu in its turn.
    Menu(Vec<Entry>),
}

/// One thing the menu offers: what it says, and the key that does it.
#[derive(Clone)]
pub struct Entry {
    pub label: String,
    pub act: Act,
    /// Whether it can be done where the cursor now is.
    pub avail: Avail,
}

impl Entry {
    /// The key that does the same from the keyboard, as it is written beside the entry —
    /// or, for a menu within the menu, the mark that it opens.
    pub fn keys(&self) -> &str {
        match &self.act {
            Act::Table(cmd) => cmd.keys,
            Act::Bench { keys, .. } => keys,
            Act::Ex { shown, .. } => shown,
            Act::Menu(_) => "▸",
        }
    }
}

pub struct State {
    /// What it is about — a shape's name, a line's kind — for its title.
    pub title: String,
    /// The colour of the thing it is about.
    pub accent: Color,
    /// The screen cell the pointer was at: the menu opens from there.
    pub at: (u16, u16),
    pub entries: Vec<Entry>,
    /// Hung from a button rather than raised at the pointer: `at` is then the cell its
    /// top-left corner goes in — under the button, in line with it — wherever on the
    /// button the click landed.
    pub dropped: bool,
    /// A menu bar: its entries side by side on one row, each a menu that drops under it.
    /// The app's own is one — its name, then File, Tabs, View… to the right of it, the way
    /// every desktop program lays its menus out. (It was one tall list once, the menus
    /// entries at the foot of it: a list to read down before the menu wanted was found.)
    pub across: bool,
    /// How wide it is: [`WIDTH`], or more for the app's menus, whose entries are a
    /// command's own words and the command beside them.
    pub width: u16,
    pub sel: usize,
    /// The menu open beside the selected entry — a menu within the menu, as a dropdown
    /// has them. It has no title of its own: it is the entry it hangs from, opened out.
    pub sub: Option<Box<State>>,
    /// The place on the diagram the menu was raised at, when it was raised on the empty
    /// canvas: where "add a shape" puts the shape.
    pub place: Option<(f64, f64)>,
    /// Where it was last drawn — written by the draw, read by a click.
    pub drawn: std::cell::Cell<Rect>,
}

/// Wide enough for the longest entry and the key beside it.
pub const WIDTH: u16 = 32;

impl State {
    pub fn new(title: String, accent: Color, at: (u16, u16), entries: Vec<Entry>) -> State {
        // Open on the first thing that can be done.
        let sel = entries.iter().position(|e| e.avail.ok()).unwrap_or(0);
        State { title, accent, at, entries, dropped: false, across: false, width: WIDTH, sel, sub: None, place: None, drawn: Default::default() }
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

    /// The menu the selected entry is, opened beside it — or nothing, if it is not one.
    pub fn open(&mut self) {
        if let Some(Act::Menu(entries)) = self.entries.get(self.sel).map(|e| &e.act) {
            self.sub = Some(Box::new(State { dropped: true, ..State::new(String::new(), self.accent, (0, 0), entries.clone()) }.fitted()));
        }
    }

    /// The innermost menu that is open: the one the keys are for.
    pub fn deepest(&mut self) -> &mut State {
        match self.sub {
            Some(ref mut sub) => sub.deepest(),
            None => self,
        }
    }

    /// Close the innermost menu that is open within this one; `false` if none is.
    pub fn close_deepest(&mut self) -> bool {
        match &mut self.sub {
            Some(sub) if sub.sub.is_some() => sub.close_deepest(),
            Some(_) => {
                self.sub = None;
                true
            }
            None => false,
        }
    }

    /// The pointer at a screen cell, moving or — `click` — pressed, asked of the innermost
    /// menu first, since each lies over the edge of the one it hangs from. Moving over an
    /// entry selects it, closes what hung from the entry before, and opens the menu this
    /// one is, if it is one; a click on an entry that is not a menu is what is `Run`.
    pub fn point(&mut self, col: u16, row: u16, click: bool) -> Point {
        if let Some(sub) = &mut self.sub {
            match sub.point(col, row, click) {
                Point::Outside => {}
                within => return within,
            }
        }
        match self.entry_at(col, row) {
            Some(i) if click && !matches!(self.entries[i].act, Act::Menu(_)) => Point::Run(self.entries[i].clone()),
            Some(i) => {
                if i != self.sel || self.sub.is_none() {
                    self.sel = i;
                    self.sub = None;
                    self.open();
                }
                Point::Inside
            }
            None if self.contains(col, row) => Point::Inside,
            None => Point::Outside,
        }
    }

    /// As wide as its longest entry and the key beside it need, and no wider: a menu of
    /// short words is a narrow one.
    pub fn fitted(mut self) -> State {
        let label = self.entries.iter().map(|e| e.label.chars().count()).max().unwrap_or(0);
        let keys = self.entries.iter().map(|e| e.keys().chars().count()).max().unwrap_or(0);
        self.width = ((label + keys + 6).max(self.title.chars().count() + 2)) as u16;
        self
    }

    /// How many rows its title takes: one, or none for a menu within a menu.
    fn head(&self) -> u16 {
        u16::from(!self.title.is_empty())
    }

    /// A bar's entries, as they lie along it: how far along each starts, and how wide it
    /// is — its word and a space either side.
    fn along(&self) -> Vec<(u16, u16)> {
        let mut x = 0;
        self.entries
            .iter()
            .map(|e| {
                let w = e.label.chars().count() as u16 + 2;
                x += w;
                (x - w, w)
            })
            .collect()
    }

    /// Where the `i`th word of a bar is, the bar drawn within `within` — as far as it shows.
    pub fn word_at(&self, i: usize, within: Rect) -> Option<Rect> {
        let (area, (x, w)) = (self.area(within), *self.along().get(i)?);
        (x < area.width && area.height > 0).then(|| Rect { x: area.x + x, y: area.y, width: w.min(area.width - x), height: 1 })
    }

    /// How many menus are open within this one, one inside the next.
    pub fn depth(&self) -> usize {
        self.sub.as_ref().map_or(0, |s| 1 + s.depth())
    }

    /// On a bar: the menu `delta` along from the one that is open, opened in its place.
    pub fn step(&mut self, delta: isize) {
        self.sub = None;
        self.move_by(delta);
        self.open();
    }

    /// Where it goes: down and right of the pointer, pulled back inside `within`.
    pub fn area(&self, within: Rect) -> Rect {
        if self.across {
            // A bar is where it was put, one row, and runs to the screen's right-hand edge:
            // a strip across the top, past its last word.
            let (x, y) = (self.at.0.clamp(within.x, within.right()), self.at.1.clamp(within.y, within.bottom().saturating_sub(1).max(within.y)));
            return Rect { x, y, width: within.right() - x, height: 1.min(within.height) };
        }
        let (w, h) = (self.width.min(within.width), (self.entries.len() as u16 + self.head()).min(within.height));
        let x = (self.at.0 + u16::from(!self.dropped)).min(within.right().saturating_sub(w)).max(within.x);
        let y = self.at.1.min(within.bottom().saturating_sub(h)).max(within.y);
        Rect { x, y, width: w, height: h }
    }

    /// Where the menu within this one goes: to the right of it, its first entry level with
    /// the entry it hangs from — or to the left, when the screen ends before it would.
    fn sub_area(&self, sub: &State, mine: Rect, within: Rect) -> Rect {
        let (w, h) = (sub.width.min(within.width), (sub.entries.len() as u16).min(within.height));
        if self.across {
            // Under its word on the bar, in line with it; pulled back in at the screen's edge.
            let along = self.along().get(self.sel).map_or(0, |(x, _)| *x);
            let x = (mine.x + along).min(within.right().saturating_sub(w)).max(within.x);
            let y = mine.bottom().min(within.bottom().saturating_sub(h)).max(within.y);
            return Rect { x, y, width: w, height: h };
        }
        let x = if mine.right() + w <= within.right() { mine.right() } else { mine.x.saturating_sub(w).max(within.x) };
        let y = (mine.y + self.head() + self.sel as u16).min(within.bottom().saturating_sub(h)).max(within.y);
        Rect { x, y, width: w, height: h }
    }

    /// The entry at a screen cell, if the cell is on one; `None` on the title or off the menu.
    pub fn entry_at(&self, col: u16, row: u16) -> Option<usize> {
        let a = self.drawn.get();
        if self.across {
            let on = row == a.y && a.height > 0 && col >= a.x && col < a.right();
            return on.then(|| self.along().iter().position(|(x, w)| col >= a.x + x && col < a.x + x + w)).flatten();
        }
        let top = a.y + self.head();
        let inside = col >= a.x && col < a.right() && row >= top && row < a.bottom();
        inside.then(|| (row - top) as usize).filter(|i| *i < self.entries.len())
    }

    /// Whether a screen cell is on the menu at all.
    pub fn contains(&self, col: u16, row: u16) -> bool {
        let a = self.drawn.get();
        col >= a.x && col < a.right() && row >= a.y && row < a.bottom()
    }
}

/// What the pointer did to a menu ([`State::point`]).
pub enum Point {
    /// On no menu at all: a click there closes them.
    Outside,
    /// On a menu, with nothing to run.
    Inside,
    /// A click on an entry: what to do.
    Run(Entry),
}

pub struct Menu<'a> {
    pub state: &'a State,
}

impl Widget for Menu<'_> {
    fn render(self, within: Rect, buf: &mut Buffer) {
        // Each menu, and then the one open within it, beside the entry it hangs from and
        // over whatever is there — as deep as they go.
        let (mut s, mut area) = (self.state, self.state.area(within));
        draw(s, area, buf);
        while let Some(sub) = &s.sub {
            area = s.sub_area(sub, area, within);
            draw(sub, area, buf);
            s = sub;
        }
    }
}

/// One menu, in the place worked out for it: its title strip, if it has a title, and a row
/// an entry under it.
fn draw(s: &State, area: Rect, buf: &mut Buffer) {
    {
        s.drawn.set(area);
        if s.across {
            // The bar: a strip of the accent's colour with dark words on it, and the word
            // whose menu is open the other way round — dark, with the accent's ink.
            let plain = Style::new().fg(theme::t().inverse).bg(s.accent);
            for x in area.x..area.right() {
                buf[(x, area.y)].set_symbol(" ").set_style(plain);
            }
            for (e, (x, w)) in s.entries.iter().zip(s.along()) {
                if x >= area.width {
                    break;
                }
                let on = s.entries.get(s.sel).is_some_and(|picked| std::ptr::eq(picked, e));
                let style = if on { Style::new().fg(s.accent).bg(theme::t().inverse).bold() } else { plain };
                buf.set_stringn(area.x + x, area.y, format!(" {} ", e.label), (w.min(area.width - x)) as usize, style);
            }
            return;
        }
        let inner = match s.head() {
            0 => {
                // No title: only the ground, and the entries from its first row.
                let _ = chrome::panel(buf, area, "", s.accent);
                for x in area.x..area.right() {
                    buf[(x, area.y)].set_style(Style::new().bg(theme::t().panel));
                }
                Rect { height: area.height, ..area }
            }
            _ => chrome::panel(buf, area, &s.title, s.accent),
        };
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
            let key = e.keys();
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

    #[test]
    fn menus_open_within_menus_and_the_pointer_and_the_keys_are_the_innermost_one_s() {
        let leaf = |label: &str| Entry { label: label.into(), act: Act::Ex { shown: format!(":{label}"), line: label.into(), run: true }, avail: Avail::Yes };
        let menu = |label: &str, entries: Vec<Entry>| Entry { label: label.into(), act: Act::Menu(entries), avail: Avail::Yes };
        let mut s = State { dropped: true, ..State::new("app".into(), theme::t().aqua, (0, 1), vec![leaf("quit"), menu("View", vec![leaf("legend"), menu("Grid", vec![leaf("on"), leaf("off")])])]) }.fitted();
        let draw_it = |s: &State| {
            let mut term = Terminal::new(TestBackend::new(60, 20)).unwrap();
            term.draw(|f| f.render_widget(Menu { state: s }, f.area())).unwrap();
        };
        // Opened one within the next, each hangs to the right of its entry, level with it.
        s.sel = 1;
        s.open();
        s.deepest().sel = 1;
        s.deepest().open();
        draw_it(&s);
        let (top, view, grid) = (s.drawn.get(), s.sub.as_ref().unwrap().drawn.get(), s.sub.as_ref().unwrap().sub.as_ref().unwrap().drawn.get());
        assert_eq!((view.x, view.y), (top.right(), top.y + 1 + 1), "beside View, level with it");
        assert_eq!((grid.x, grid.y), (view.right(), view.y + 1), "and Grid's beside Grid");
        assert_eq!(s.deepest().entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["on", "off"]);
        // A click on an entry of the innermost is what is run; on a menu's entry, nothing.
        assert!(matches!(s.point(grid.x + 1, grid.y + 1, true), Point::Run(e) if e.label == "off"));
        assert!(matches!(s.point(view.x + 1, view.y + 1, true), Point::Inside));
        // The pointer over another entry closes what hung from the last; off them all is outside.
        assert!(matches!(s.point(view.x + 1, view.y, false), Point::Inside));
        assert!(s.sub.as_ref().unwrap().sub.is_none(), "over legend: Grid's menu goes");
        assert!(matches!(s.point(top.x + 1, top.y + 1, false), Point::Inside));
        assert!(s.sub.is_none(), "over quit: View's goes too");
        assert!(matches!(s.point(50, 15, true), Point::Outside));
        // Closing is one menu at a time, innermost first.
        s.sel = 1;
        s.open();
        s.deepest().sel = 1;
        s.deepest().open();
        assert!(s.close_deepest() && s.sub.as_ref().is_some_and(|v| v.sub.is_none()));
        assert!(s.close_deepest() && s.sub.is_none() && !s.close_deepest());
        // With no room to the right, a menu hangs to the left of the one it is in.
        let mut narrow = State { dropped: true, ..State::new("app".into(), theme::t().aqua, (40, 1), vec![menu("View", vec![leaf("legend")])]) }.fitted();
        narrow.open();
        draw_it(&narrow);
        assert_eq!(narrow.sub.as_ref().unwrap().drawn.get().right(), narrow.drawn.get().x);
    }

    #[test]
    fn a_bar_lays_its_menus_side_by_side_and_each_drops_under_its_own_word() {
        let leaf = |label: &str| Entry { label: label.into(), act: Act::Ex { shown: format!(":{label}"), line: label.into(), run: true }, avail: Avail::Yes };
        let menu = |label: &str, entries: Vec<Entry>| Entry { label: label.into(), act: Act::Menu(entries), avail: Avail::Yes };
        let mut s = State { across: true, ..State::new(String::new(), theme::t().aqua, (0, 0), vec![menu("app", vec![leaf("quit")]), menu("File", vec![leaf("write"), leaf("edit")]), menu("View", vec![leaf("legend")])]) };
        s.open();
        let mut term = Terminal::new(TestBackend::new(30, 10)).unwrap();
        let mut draw_it = |s: &State| {
            term.draw(|f| f.render_widget(Menu { state: s }, f.area())).unwrap();
            (0..30).map(|x| term.backend().buffer()[(x, 0)].symbol().to_string()).collect::<String>()
        };
        assert_eq!(draw_it(&s).trim_end(), " app  File  View", "one row, a word a menu");
        let (bar, sub) = (s.drawn.get(), s.sub.as_ref().unwrap().drawn.get());
        assert_eq!((bar.x, bar.y, bar.width, bar.height, sub.x, sub.y), (0, 0, 30, 1, 0, 1), "the whole row, and the first open, under its word");
        {
            let mut buf = Buffer::empty(Rect::new(0, 0, 30, 10));
            Menu { state: &s }.render(Rect::new(0, 0, 30, 10), &mut buf);
            assert_eq!((buf[(1, 0)].bg, buf[(1, 0)].fg), (theme::t().inverse, theme::t().aqua), "the open word: dark, in the accent's ink");
            assert_eq!((buf[(7, 0)].bg, buf[(7, 0)].fg, buf[(29, 0)].bg), (theme::t().aqua, theme::t().inverse, theme::t().aqua), "the rest of the strip: the accent, with dark words");
        }
        // The pointer over another word opens that menu, under that word; a click on a
        // word runs nothing, and one on an entry under it is what is run.
        assert!(matches!(s.point(7, 0, false), Point::Inside));
        draw_it(&s);
        let file = s.sub.as_ref().unwrap().drawn.get();
        assert_eq!((s.sel, file.x, file.y, s.deepest().entries.len()), (1, 5, 1, 2));
        assert!(matches!(s.point(7, 0, true), Point::Inside));
        assert!(matches!(s.point(file.x + 1, file.y + 1, true), Point::Run(e) if e.label == "edit"));
        assert!(matches!(s.point(25, 5, true), Point::Outside));
        // A step along the bar is the next menu, open, and round the end to the first.
        s.step(1);
        s.step(1);
        assert_eq!((s.sel, s.depth(), s.deepest().entries[0].label.as_str()), (0, 1, "quit"));
        // At the screen's edge a menu is pulled back in rather than cut off.
        s.at = (20, 0);
        s.step(-1);
        draw_it(&s);
        assert_eq!(s.sub.as_ref().unwrap().drawn.get().right(), 30);
    }

    fn entry(label: &str, keys: &str, avail: Avail) -> Entry {
        Entry { label: label.into(), act: Act::Table(keymap::COMMANDS.iter().find(|c| c.keys == keys).expect("a command with those keys")), avail }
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
