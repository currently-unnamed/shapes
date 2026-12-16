//! The palette down the left of the diagram — the kinds of shape of the layer on screen,
//! each with its picture, for a hand on the mouse: click one and it is on the diagram, or
//! drag it there and let go where it goes. On screen it is called the palette; in the code it is the toolbox, since
//! `palette` is the dialog `a` raises, which this is not.
//!
//! A shape could be placed with the mouse before this — a right click on the empty
//! canvas is `a`, with the place chosen — but nothing on the screen said so, and a hand
//! that does not know the keys looks for the shapes, to pick one up. It is not a second
//! list: what it shows is what the add dialog lists (`View::shows`, which is the one place
//! a layer's kinds are decided), in that order, drawn by the same picture
//! (`palette::picture`), and what letting go of one does is `a`'s own adding, by
//! `App::add_kind`. It only shows the kinds and says which was pressed; which is in hand,
//! and what letting go does with it, are the app's.
//!
//! (A kind was picked up by one click and placed by a second, on the diagram, until that
//! was found to be one click more than anyone expected: nothing happened on the first.)
//!
//! A kind is a tile: its outline in braille, as the new tab's dialog draws a kind of
//! diagram, and its name beside it. It was a line of text once — a mark and a name — and a
//! name is not what a hand looking for a shape is looking for. Tiles are taller than a
//! screen holds on a layer of many kinds, and on a frame, which is offered every layer's:
//! the wheel moves through them.

use super::{chrome, theme};
use crate::ontology::{ShapeKind, View};
use ratatui::prelude::*;

/// As wide as the column is: a picture, and a kind's short name beside it.
pub const WIDTH: u16 = 24;

/// The narrowest diagram the column is shown beside: under this the diagram needs the room.
pub const LEAVES: u16 = 40;

/// A tile's height: a picture is this many rows of braille, four dots to each.
pub const TILE: u16 = 3;

/// How wide a tile's picture is.
const ICON: u16 = 9;

/// What stands for the plain text kind, which has no outline.
const WORDS: &str = "Abc";

/// How wide the ✕ at the end of the title strip is, and the `+` that brings the column
/// back: the mark and a cell either side of it, as a tab's ✕ is.
pub const BUTTON: u16 = 3;

/// Where the ✕ that hides the column is, in a column drawn at `area`: the end of its
/// title strip. One function, so the draw and a press cannot disagree.
pub fn close(area: Rect) -> Rect {
    Rect { x: area.right().saturating_sub(BUTTON), y: area.y, width: BUTTON.min(area.width), height: 1.min(area.height) }
}

/// The `+` drawn at the diagram's top left corner while the column is hidden: a press
/// on it shows the column again. The plus between two green edges, on the panel's ground.
pub fn draw_open(buf: &mut Buffer, at: Rect) {
    if at.width < BUTTON || at.height == 0 {
        return;
    }
    let edge = Style::new().fg(theme::t().green).bg(theme::t().panel);
    buf.set_string(at.x, at.y, "▌", edge);
    buf.set_string(at.x + 1, at.y, "+", Style::new().fg(theme::t().green).bg(theme::t().panel).bold());
    buf.set_string(at.x + 2, at.y, "▐", edge);
}

/// The kinds a view's palette lists: what its add dialog offers, in the same order.
pub fn kinds(view: View) -> Vec<ShapeKind> {
    ShapeKind::ALL.into_iter().filter(|k| view.shows(*k)).collect()
}

/// One kind as a tile at `at`: its picture, and its short name beside it. `held` is the
/// one in hand — the button is down on it — and the whole tile is pressed, as a button
/// held is anywhere (`App::draw_pressed`): its ground grey from edge to edge, and its
/// picture and its name in the panel's colour on it. It was the grid's tint and an arrow
/// before the name, which on most palettes was the arrow alone. The one under the pointer
/// is tinted, as whatever a click would take is. The one place a tile is drawn — the
/// column's, and the three an arrow offers.
pub fn tile(buf: &mut Buffer, at: Rect, kind: ShapeKind, held: bool, pointer: Option<(u16, u16)>) {
    let colour = theme::layer_color(kind.layer());
    super::palette::picture(kind, ICON, TILE).render(Rect { x: at.x + 1, width: ICON.min(at.width.saturating_sub(1)), ..at }, buf);
    // Text has no outline to draw — it is words on the diagram and nothing round
    // them — so its picture is some.
    if kind == ShapeKind::Text {
        buf.set_stringn(at.x + 1 + (ICON - WORDS.len() as u16) / 2, at.y + TILE / 2, WORDS, ICON as usize, Style::new().fg(colour).italic());
    }
    let text_x = at.x + ICON + 2;
    let room = at.right().saturating_sub(text_x) as usize;
    // The name keeps its place whether or not the tile is held: nothing moves under a press.
    let name = format!("{}{}", chrome::marker(false), kind.short());
    buf.set_stringn(text_x, at.y + TILE / 2, name, room, Style::new().fg(theme::t().ink));
    // Pressed: over everything drawn on the tile, so the picture is part of the button.
    if held {
        let at = at.intersection(buf.area);
        for y in at.y..at.bottom() {
            for x in at.x..at.right() {
                buf[(x, y)].set_fg(theme::t().panel).set_bg(theme::t().dim);
            }
        }
    }
    if !held && pointer.is_some_and(|(col, row)| col >= at.x && col < at.right() && row >= at.y && row < at.bottom()) {
        chrome::hover(buf, at);
    }
}

/// What the pointer resting on a hovered shape's arrow is offered: a few kinds
/// (`ontology::neighbours`), a tile to each, in a panel beside the arrow. A click on one
/// is a new shape of that kind out of that side, already connected — `o`, with the kind
/// chosen. It only shows the kinds and says which was clicked.
pub struct Offer<'a> {
    pub kinds: &'a [ShapeKind],
    pub pointer: Option<(u16, u16)>,
    pub accent: Color,
    /// Where each kind was drawn, for a click to find it: written by this draw.
    pub drawn: &'a std::cell::RefCell<Vec<(Rect, ShapeKind)>>,
}

/// The title of the panel an arrow offers its kinds in.
pub const OFFER: &str = "new connected shape";

/// How big the panel is that offers `n` kinds: the column's width, a strip and a tile each.
pub fn offer_size(n: usize) -> (u16, u16) {
    (WIDTH, 1 + n as u16 * TILE)
}

impl Widget for Offer<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let mut drawn = self.drawn.borrow_mut();
        drawn.clear();
        let inner = chrome::panel(buf, area, OFFER, self.accent);
        for (n, kind) in self.kinds.iter().enumerate() {
            let at = Rect { x: area.x, y: inner.y + n as u16 * TILE, width: area.width, height: TILE };
            if at.bottom() > area.bottom() {
                break;
            }
            tile(buf, at, *kind, false, self.pointer);
            drawn.push((at, *kind));
        }
    }
}

pub struct Toolbox<'a> {
    pub kinds: &'a [ShapeKind],
    /// The kind in hand: pressed, and not yet let go.
    pub armed: Option<ShapeKind>,
    /// How far the tiles are scrolled: the wheel's to move.
    pub scroll: &'a chrome::Scroll,
    /// Where the pointer is, for the tile under it to be tinted.
    pub pointer: Option<(u16, u16)>,
    /// The strip's colour: the layer's, as the menu bar over it is.
    pub accent: Color,
    /// Where each kind was drawn, for a click to find it: written by this draw.
    pub drawn: &'a std::cell::RefCell<Vec<(Rect, ShapeKind)>>,
}

impl Widget for Toolbox<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let mut drawn = self.drawn.borrow_mut();
        drawn.clear();
        let inner = chrome::panel(buf, area, "palette", self.accent);
        // The ✕ that hides the column, at the end of the strip and in the strip's own style.
        let close = close(area);
        if close.width == BUTTON && close.height == 1 {
            buf[(close.x + 1, close.y)].set_symbol(super::markdown::CLOSE);
        }
        // Whole tiles only: half a picture is not a shape.
        let view = (inner.height / TILE) as usize;
        if view == 0 {
            return;
        }
        // The tiles stay where the wheel left them, and never past the last: none is
        // selected, so there is nothing for them to follow.
        let off = self.scroll.offset(0, self.kinds.len(), view);
        for (n, kind) in self.kinds.iter().skip(off).take(view).enumerate() {
            let at = Rect { x: area.x, y: inner.y + n as u16 * TILE, width: area.width, height: TILE };
            tile(buf, at, *kind, self.armed == Some(*kind), self.pointer);
            drawn.push((at, *kind));
        }
        // More than fit: said at the foot, where the next ones would be.
        let left = self.kinds.len().saturating_sub(off + view);
        if left > 0 && !inner.height.is_multiple_of(TILE) {
            buf.set_stringn(area.x + 1, area.bottom() - 1, format!("↓ {left} more — the wheel"), area.width.saturating_sub(2) as usize, Style::new().fg(theme::t().dim));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(kinds: &[ShapeKind], armed: Option<ShapeKind>, h: u16) -> (Buffer, Vec<(Rect, ShapeKind)>) {
        let area = Rect::new(0, 0, WIDTH, h);
        let mut buf = Buffer::empty(area);
        let (scroll, drawn) = (chrome::Scroll::default(), Default::default());
        Toolbox { kinds, armed, scroll: &scroll, pointer: None, accent: theme::t().aqua, drawn: &drawn }.render(area, &mut buf);
        (buf, drawn.into_inner())
    }

    fn rows(buf: &Buffer) -> Vec<String> {
        (0..buf.area.height).map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()).collect()
    }

    #[test]
    fn it_shows_what_the_layer_s_add_dialog_offers_a_picture_and_a_name_to_each_and_a_click_finds_it() {
        // Colours are read back: another test's switch of the palette must not land between.
        let _theme = theme::test_lock();
        for view in View::FIVE {
            let kinds = kinds(view);
            assert!(!kinds.is_empty() && kinds.iter().all(|k| view.shows(*k)), "{}", view.name());
            let (buf, drawn) = draw(&kinds, None, kinds.len() as u16 * TILE + 1);
            let rows = rows(&buf);
            assert!(rows[0].starts_with(" palette") && rows[0].ends_with("✕ "), "{rows:#?}");
            assert_eq!(drawn.iter().map(|(_, k)| *k).collect::<Vec<_>>(), kinds, "every kind, in the add dialog's order");
            for (at, kind) in &drawn {
                assert_eq!((at.x, at.width, at.height), (0, WIDTH, TILE), "the whole tile is the kind's to click");
                // Its name beside its picture, on the tile's middle row…
                assert!(rows[at.y as usize + 1].contains(kind.short()), "{}: {:?}", kind.short(), rows[at.y as usize + 1]);
                // …and the picture: braille, in the colour of the kind's layer.
                let dots: Vec<(u16, u16)> = (at.y..at.bottom()).flat_map(|y| (1..=ICON).map(move |x| (x, y))).filter(|at| ('\u{2801}'..='\u{28ff}').contains(&buf[*at].symbol().chars().next().unwrap_or(' '))).collect();
                if *kind == ShapeKind::Text {
                    assert!(dots.is_empty() && rows[at.y as usize + 1].contains(WORDS), "text is words, and no outline: {rows:#?}");
                    continue;
                }
                assert!(dots.len() >= 4, "{} has no picture: {rows:#?}", kind.short());
                assert!(dots.iter().all(|at| buf[*at].fg == theme::layer_color(kind.layer())), "{}", kind.short());
            }
        }
    }

    #[test]
    fn the_kind_in_hand_is_a_whole_tile_pressed_and_a_short_column_shows_whole_tiles_and_says_how_many_more() {
        // Colours are read back: another test's switch of the palette must not land between.
        let _theme = theme::test_lock();
        let kinds = kinds(View::Application);
        let (buf, drawn) = draw(&kinds, Some(kinds[1]), 1 + 2 * TILE + 2);
        assert_eq!(drawn.len(), 2, "two whole tiles under the strip, and not part of a third");
        // The whole of the held tile is pressed — every cell of it, picture and name
        // with the rest — and the one beside it is not.
        let held = drawn[1].0;
        for y in held.y..held.bottom() {
            for x in held.x..held.right() {
                assert_eq!((buf[(x, y)].bg, buf[(x, y)].fg), (theme::t().dim, theme::t().panel), "({x}, {y})");
            }
        }
        assert!((drawn[0].0.x..drawn[0].0.right()).all(|x| buf[(x, drawn[0].0.y)].bg != theme::t().dim));
        // Nothing moves under the press: the name is where it is on every tile.
        let rows = rows(&buf);
        let col = |tile: Rect, kind: ShapeKind| rows[tile.y as usize + 1].find(kind.short());
        assert!(col(held, kinds[1]).is_some() && !rows[held.y as usize + 1].contains('▸'), "{rows:#?}");
        assert_eq!(col(held, kinds[1]).map(|c| rows[held.y as usize + 1][..c].chars().count()), col(drawn[0].0, kinds[0]).map(|c| rows[drawn[0].0.y as usize + 1][..c].chars().count()));
        assert!(rows.last().unwrap().contains(&format!("↓ {} more", kinds.len() - 2)), "{rows:#?}");
        let (_, all) = draw(&kinds, None, kinds.len() as u16 * TILE + 1);
        assert_eq!(all.len(), kinds.len());
    }
}
