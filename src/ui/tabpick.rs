//! The question `^t` asks: which of the three kinds of diagram the new tab is.
//!
//! Three tiles, one under another, because there are three kinds and the choice shapes
//! everything after it — what the palette offers, whether the rules have anything to say,
//! whether the tab has layers. Asked up front, once, rather than discovered later by
//! finding the palette full of things you did not want. Architecture is first, so enter
//! alone makes one.
//!
//! A tile is the kind's picture on the left — the start dialog's own (`start::picture`),
//! smaller — and its name and a few words on the right. A click on a tile makes that kind
//! of tab, as enter on it does; a click off the panel backs out, as esc does.

use super::{chrome, start, theme};
use crate::ontology::View;
use ratatui::prelude::*;

#[derive(Default)]
pub struct State {
    pub sel: usize,
    /// Where each tile was drawn, with which of [`KINDS`] it is — written by the draw and
    /// read by a click and by the pointer resting.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// Where the whole panel was drawn: a click off it backs out.
    pub area: std::cell::Cell<Option<Rect>>,
}

/// The three kinds, in the order they are offered.
pub const KINDS: [View; 3] = View::KINDS;

impl State {
    pub fn new() -> State {
        State::default()
    }

    pub fn picked(&self) -> View {
        KINDS[self.sel.min(KINDS.len() - 1)]
    }

    pub fn move_by(&mut self, delta: isize) {
        self.sel = (self.sel as isize + delta).rem_euclid(KINDS.len() as isize) as usize;
    }

    /// The tile at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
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
/// The title, the three tiles with a row between them, a row of air, and the hint.
pub const HEIGHT: u16 = 1 + KINDS.len() as u16 * (TILE + 1) + 1;

pub struct Picker<'a> {
    pub state: &'a State,
}

impl Widget for Picker<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(Some(area));
        let mut drawn = s.drawn.borrow_mut();
        drawn.clear();
        let inner = chrome::panel(buf, area, "new tab — select a kind of diagram", theme::t().aqua);
        let body = chrome::hint(buf, inner, " j/k: select   enter or click: make it   esc: cancel");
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
    }
}
