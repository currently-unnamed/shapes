//! The question `^t` asks: which of the three kinds of diagram the new tab is.
//!
//! Three tiles, one under another, because there are three kinds and the choice shapes
//! everything after it — what the palette offers, whether the rules have anything to say,
//! whether the tab has layers. Asked up front, once, rather than discovered later by
//! finding the palette full of things you did not want. Architecture is first, so enter
//! alone makes one.
//!
//! A tile is the kind's picture on the left — the start dialog's own (`start::picture`),
//! smaller — and its name and a few words on the right. A click on a tile selects that
//! kind; a click off the panel backs out, as esc does.
//!
//! The tab's name is asked here too, in a field over the tiles, and enter makes nothing
//! until it has one. It was once asked afterwards, on a `:tabrename` line the tab's making
//! opened — which esc dismissed, leaving a "diagram N" nobody had chosen. The letters are
//! the field's, so the kind is chosen with the arrows and tab, never j/k.
//!
//! The `+` after the tabs, and `n` and `F` in the workbench's panel, ask the same question
//! the same way ([`Makes`]): what they make is a diagram in a file of its own, and only
//! the title says so.

use super::{chrome, start, theme};
use crate::ontology::View;
use ratatui::prelude::*;

/// What enter makes of the name and the kind.
#[derive(Default, Clone, PartialEq, Eq, Debug)]
pub enum Makes {
    /// `^t`: a tab of the file that is open.
    #[default]
    Tab,
    /// The `+` after the tabs: a diagram in a file of its own, named as the tab is, in the
    /// workbench's folder.
    File,
    /// `n` or `F` in the workbench's panel: the same, in the folder the cursor was in.
    FileIn(std::path::PathBuf),
}

/// The dialog's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    /// Make it, as enter does — refused, as enter is, until it has a name.
    Create,
    /// Close, as esc does.
    Cancel,
}

#[derive(Default)]
pub struct State {
    pub sel: usize,
    /// The tab's name, as typed so far.
    pub name: String,
    /// What was wrong with the last enter, said on the dialog until the next key.
    pub error: Option<String>,
    pub makes: Makes,
    /// Where each tile was drawn, with which of [`KINDS`] it is — written by the draw and
    /// read by a click and by the pointer resting.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// Where its two buttons were drawn: what enter and esc do, for a hand on the mouse.
    pub buttons: std::cell::RefCell<Vec<(Rect, Button)>>,
    /// Where the whole panel was drawn: a click off it backs out.
    pub area: std::cell::Cell<Option<Rect>>,
}

/// The three kinds, in the order they are offered.
pub const KINDS: [View; 3] = View::KINDS;

impl State {
    pub fn new() -> State {
        State::default()
    }

    /// The question asked for something other than a tab, with `view` the kind selected
    /// to begin with.
    pub fn making(makes: Makes, view: View) -> State {
        State { makes, sel: KINDS.iter().position(|k| *k == view).unwrap_or(0), ..State::default() }
    }

    pub fn picked(&self) -> View {
        KINDS[self.sel.min(KINDS.len() - 1)]
    }

    pub fn move_by(&mut self, delta: isize) {
        self.sel = (self.sel as isize + delta).rem_euclid(KINDS.len() as isize) as usize;
    }

    /// The name, if one has been typed: what enter needs before it makes the tab.
    pub fn named(&self) -> Option<&str> {
        Some(self.name.trim()).filter(|n| !n.is_empty())
    }

    /// A character typed into the name, or `None` for backspace.
    pub fn retype(&mut self, c: Option<char>) {
        match c {
            Some(c) => self.name.push(c),
            None => {
                self.name.pop();
            }
        }
    }

    /// The tile at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// The button at a screen cell, and where it is.
    pub fn button(&self, col: u16, row: u16) -> Option<(Rect, Button)> {
        chrome::hit(&self.buttons.borrow(), col, row)
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        self.area.get().is_some_and(|a| col >= a.x && col < a.right() && row >= a.y && row < a.bottom())
    }
}

/// A tile's height: room for its picture, and for its name over its words.
const TILE: u16 = 3;
/// How wide a tile's picture is.
const ICON: u16 = 12;

pub const WIDTH: u16 = 58;
/// The name's caption, its field, and a row of air under them.
const NAME: u16 = 3;
/// The title, the name, the three tiles with a row between them — the row under the last
/// is where a refusal is said — the buttons, a row of air and the hint.
pub const HEIGHT: u16 = 1 + NAME + KINDS.len() as u16 * (TILE + 1) + 2 + 1;

pub struct Picker<'a> {
    pub state: &'a State,
}

impl Widget for Picker<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(Some(area));
        let mut drawn = s.drawn.borrow_mut();
        drawn.clear();
        let title = if s.makes != Makes::Tab { "new diagram file — type a name, select a kind of diagram" } else { "new tab — type a name, select a kind of diagram" };
        let inner = chrome::panel(buf, area, title, theme::t().aqua);
        let body = chrome::hint(buf, inner, " type a name   ↑/↓ or click: select a kind   double click: make it");
        let mut buttons = s.buttons.borrow_mut();
        buttons.clear();
        if body.height < NAME + 2 {
            return;
        }
        // The buttons, along the bottom and set to the right-hand edge, as a dialog's
        // are: each with its key, the one enter gives lit.
        let words = [(" enter  Create ", Button::Create), (" esc  Cancel ", Button::Cancel)];
        let wide: u16 = words.iter().map(|(w, _)| w.chars().count() as u16 + 2).sum::<u16>() - 2;
        let y = body.bottom() - 2;
        let mut x = body.right().saturating_sub(wide + 1).max(body.x);
        for (text, button) in words {
            let w = (text.chars().count() as u16).min(body.right().saturating_sub(x));
            let ground = if button == Button::Create { theme::t().aqua } else { theme::t().muted };
            buf.set_stringn(x, y, text, w as usize, Style::new().fg(theme::t().inverse).bg(ground).bold());
            buttons.push((Rect { x, y, width: w, height: 1 }, button));
            x += w + 2;
        }
        // What is over the buttons is the form's.
        let body = Rect { height: body.height - 2, ..body };
        buf.set_stringn(body.x, body.y, " name", body.width as usize, Style::new().fg(theme::t().bright).bold());
        // The end of a long name is the part being typed: that is what stays in view.
        let room = (body.width as usize).saturating_sub(2);
        let shown: String = s.name.chars().skip(s.name.chars().count().saturating_sub(room)).collect();
        let field = format!(" {shown}█");
        buf.set_stringn(body.x, body.y + 1, format!("{field:<w$}", w = body.width as usize), body.width as usize, Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold());
        if let Some(why) = &s.error {
            buf.set_stringn(body.x, body.bottom() - 1, format!(" {why}"), body.width as usize, Style::new().fg(theme::t().red).bold());
        }
        let body = Rect { y: body.y + NAME, height: body.height - NAME, ..body };
        for (i, view) in KINDS.iter().enumerate() {
            let tile = Rect { x: body.x, y: body.y + i as u16 * (TILE + 1), width: body.width, height: TILE }.intersection(body);
            if tile.height < TILE {
                break;
            }
            let on = i == s.sel;
            drawn.push((tile, i));
            // The picture on the left, lit for the one chosen; then the ground under the
            // whole tile, so the choice reads before its words.
            start::picture(*view, on).render(Rect { x: tile.x + 1, width: ICON.min(tile.width.saturating_sub(1)), ..tile }, buf);
            if on {
                for y in tile.y..tile.bottom() {
                    for x in tile.x..tile.right() {
                        buf[(x, y)].set_bg(theme::t().grid);
                    }
                }
            }
            let text_x = tile.x + ICON + 3;
            let room = tile.right().saturating_sub(text_x) as usize;
            let name = format!("{}{}", chrome::marker(on), view.kind());
            let (ns, ts) = if on { (Style::new().fg(theme::t().aqua).bold(), Style::new().fg(theme::t().ink)) } else { (Style::new().fg(theme::t().bright).bold(), Style::new().fg(theme::t().muted)) };
            buf.set_stringn(text_x, tile.y, name, room, ns);
            buf.set_stringn(text_x + 1, tile.y + 1, view.kind_tagline(), room.saturating_sub(1), ts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn each_kind_is_a_tile_with_its_picture_its_name_and_its_words_and_a_click_finds_it() {
        let mut s = State::new();
        s.move_by(1);
        for c in "Payments".chars() {
            s.retype(Some(c));
        }
        s.error = Some("type a name".into());
        let mut term = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
        term.draw(|f| f.render_widget(Picker { state: &s }, f.area())).unwrap();
        let buf = term.backend().buffer().clone();
        let rows: Vec<String> = buf.content.chunks(WIDTH as usize).map(|r| r.iter().map(|c| c.symbol()).collect()).collect();
        let drawn = s.drawn.borrow().clone();
        assert_eq!(drawn.iter().map(|(_, i)| *i).collect::<Vec<_>>(), [0, 1, 2], "three tiles");
        for (rect, i) in &drawn {
            let view = KINDS[*i];
            assert!(rows[rect.y as usize].contains(view.kind()), "{}: its name", view.kind());
            assert!(rows[rect.y as usize + 1].contains(view.kind_tagline()), "{}: its words, whole", view.kind());
            // The picture is on the left of the words: braille, in the first cells of the tile.
            let icon: String = (rect.y..rect.bottom()).flat_map(|y| (rect.x..rect.x + ICON + 1).map(move |x| (x, y))).map(|(x, y)| buf[(x, y)].symbol().to_string()).collect();
            assert!(icon.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)), "{}: a picture", view.kind());
            assert_eq!(s.hovered(rect.x + 20, rect.y + 1), Some((*rect, *i)), "a click anywhere on it is the tile");
        }
        assert!(rows[drawn[1].0.y as usize].contains("▸frame"), "the one chosen is marked");
        assert_eq!(buf[(drawn[1].0.x + 30, drawn[1].0.y)].bg, theme::t().grid, "and stands on a ground of its own");
        assert_eq!(s.hovered(drawn[0].0.x + 4, drawn[0].0.bottom()), None, "the row between two tiles is neither");
        assert!(s.contains(1, 1) && !s.contains(WIDTH + 2, 1));
        // The name is a field over the tiles, and a refusal is said under them.
        assert!(rows[2].contains("Payments█") && drawn[0].0.y > 2, "{}", rows[2]);
        assert!(rows[HEIGHT as usize - 4].contains("type a name"), "{}", rows[HEIGHT as usize - 4]);
        // Its buttons are under that: what enter and esc do, each with its key.
        let buttons = s.buttons.borrow().clone();
        assert_eq!(buttons.iter().map(|(_, b)| *b).collect::<Vec<_>>(), [Button::Create, Button::Cancel]);
        assert!(rows[HEIGHT as usize - 3].contains(" enter  Create ") && rows[HEIGHT as usize - 3].trim_end().ends_with(" esc  Cancel"), "{}", rows[HEIGHT as usize - 3]);
        assert_eq!((buttons[0].0.y, buttons[1].0.right()), (HEIGHT - 3, WIDTH - 2));
        assert_eq!(s.button(buttons[1].0.x + 1, buttons[1].0.y).map(|(_, b)| b), Some(Button::Cancel));
        assert_eq!(s.button(buttons[0].0.right(), buttons[0].0.y), None, "between the two is neither");
        assert_eq!(s.named(), Some("Payments"));
        s.name = "  ".into();
        assert_eq!(s.named(), None, "spaces are not a name");
    }
}
