//! The app's own look, in one place.
//!
//! The rule is not "no borders". It is *the content defines its own edge, and chrome that
//! repeats what the content already says is deleted*. A surface that owns the body needs no
//! edge — the terminal is the edge. A panel floating over the diagram genuinely does need one,
//! or it reads as text that has landed on other text; what it does not need is a drawn
//! rectangle. A filled ground and a title strip separate it more clearly than a line does, and
//! they cost one row instead of two.
//!
//! - **A header line**, not a title bar in a box: the surface's name, then its state.
//! - **A hint line** along the bottom, dim: the keys that work *here*.
//! - **A marker, not a replacement**: `▸` on the focused row, so rows do not shift sideways
//!   when the cursor arrives.
//! - **Fills and spacing carry the structure**, never rules. No box-drawing character lives
//!   in this module.

use super::theme;
use ratatui::prelude::*;
use ratatui::widgets::Clear;

/// What was drawn at a screen cell, and where: the one way a dialog's `drawn` list is read
/// back, for a click and for the pointer resting. (Every dialog had its own copy of this
/// search once, and a hover would have been one more of each.)
pub fn hit<T: Copy>(drawn: &[(Rect, T)], col: u16, row: u16) -> Option<(Rect, T)> {
    drawn.iter().find(|(r, _)| col >= r.x && col < r.right() && row >= r.y && row < r.bottom()).copied()
}

/// How far what lies under the app's menu is faded toward the ground, in parts of 100:
/// enough that the menu is plainly the thing in front, and little enough that the diagram
/// behind it can still be read — the menu is often opened to do something to what is there.
pub const FADE: u16 = 45;

/// Fade everything in `area` toward the ground: each cell's ink and its own ground, a part
/// of the way, so that what is drawn after — a menu — stands in front of it. The palette's
/// colours are all RGB, and those are blended; a cell left in the terminal's own colour
/// has nothing to blend from and is dimmed the terminal's way instead.
pub fn fade(buf: &mut Buffer, area: Rect) {
    let Color::Rgb(gr, gg, gb) = theme::t().ground else { return };
    let toward = |from: u8, to: u8| ((from as u16 * (100 - FADE) + to as u16 * FADE) / 100) as u8;
    let faded = |c: Color| match c {
        Color::Rgb(r, g, b) => Some(Color::Rgb(toward(r, gr), toward(g, gg), toward(b, gb))),
        _ => None,
    };
    let area = area.intersection(buf.area);
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let cell = &mut buf[(x, y)];
            match faded(cell.fg) {
                Some(c) => cell.fg = c,
                None => cell.modifier.insert(Modifier::DIM),
            }
            if let Some(c) = faded(cell.bg) {
                cell.bg = c;
            }
        }
    }
}

/// The tint under the thing the pointer is resting on: laid on the panel's own ground only,
/// so the row the keyboard is on keeps its accent, a chosen picture its ground and a swatch
/// its colour — the pointer says "this is what a click would take", never "this is picked".
pub fn hover(buf: &mut Buffer, rect: Rect) {
    let rect = rect.intersection(buf.area);
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            let cell = &mut buf[(x, y)];
            if cell.bg == theme::t().panel {
                cell.set_bg(theme::t().hover);
            }
        }
    }
}

/// The `▸` that marks the focused row, and the space that keeps every other row in step with
/// it — a marker rather than an indent, so rows do not shift sideways when the cursor arrives.
pub fn marker(on: bool) -> &'static str {
    if on { "▸" } else { " " }
}

/// The hint line along the bottom: the keys that work here. Returns the rect above it.
pub fn hint(buf: &mut Buffer, area: Rect, keys: &str) -> Rect {
    if area.height == 0 {
        return area;
    }
    let y = area.bottom() - 1;
    buf.set_stringn(area.x, y, keys, area.width as usize, Style::new().fg(theme::t().dim));
    Rect { height: area.height - 1, ..area }
}

/// A floating panel's ground and title strip. Returns the rect to draw into.
///
/// A filled ground darker than the terminal's own, so the panel reads as something lying *on*
/// the diagram; a title strip, full width, in the panel's accent; a column of margin either
/// side, because the thing a border was really buying was the gap.
pub fn panel(buf: &mut Buffer, area: Rect, title: &str, accent: Color) -> Rect {
    Clear.render(area, buf);
    if area.height == 0 || area.width == 0 {
        return area;
    }
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let cell = &mut buf[(x, y)];
            cell.set_symbol(" ");
            cell.set_bg(theme::t().panel);
        }
    }
    let bar = format!(" {title}");
    buf.set_stringn(
        area.x,
        area.y,
        format!("{bar:<w$}", w = area.width as usize),
        area.width as usize,
        Style::new().fg(theme::t().inverse).bg(accent).bold(),
    );
    Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(1),
    }
}

/// A rect of `w × h` centred in `area`, clamped to it.
pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

/// How far a list that does not fit has been scrolled: the first of its lines on screen.
///
/// Two things move it, and they are kept apart. The wheel moves it, and nothing else — the
/// selection stays on the row it was on, even when that row goes out of sight; only a click
/// or a key picks another. And the selection moving brings it back: when the selected line
/// is not the one last seen, the list is moved just far enough to show it, and no further,
/// so a click on a row in view leaves every row where it was.
///
/// It was once worked out from the selection alone, each time, with the selection held
/// about the middle: the wheel had to move the selection to move the list, and a click on
/// a row slid the list out from under the pointer.
///
/// Written by the draw, as a dialog's `drawn` is: only the draw knows how many lines fit.
#[derive(Default, Debug)]
pub struct Scroll {
    top: std::cell::Cell<usize>,
    /// The selected line and how many lines there were when it was last drawn: either
    /// changing means the list is not the one the wheel was turned on.
    seen: std::cell::Cell<Option<(usize, usize)>>,
}

impl Scroll {
    /// How many lines a notch of the wheel moves the list.
    pub const NOTCH: usize = 3;

    /// The first line to draw, of `n`, when `view` fit and line `sel` is the selected one.
    pub fn offset(&self, sel: usize, n: usize, view: usize) -> usize {
        if view == 0 {
            return 0;
        }
        let mut top = self.top.get().min(n.saturating_sub(view));
        if self.seen.get() != Some((sel, n)) {
            if sel < top {
                top = sel;
            } else if sel >= top + view {
                top = sel + 1 - view;
            }
            self.seen.set(Some((sel, n)));
        }
        self.top.set(top);
        top
    }

    /// A notch of the wheel: the list goes a few lines, the selection nowhere. The draw
    /// stops it at the end of the list.
    pub fn wheel(&self, down: bool) {
        let top = self.top.get();
        self.top.set(if down { top.saturating_add(Self::NOTCH) } else { top.saturating_sub(Self::NOTCH) });
    }
}

/// Break `text` into lines no wider than `width`, on spaces. A word longer than the width is
/// cut rather than overflowing.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let w = word.chars().count();
        if cur.is_empty() {
            if w > width {
                cur = word.chars().take(width).collect();
            } else {
                cur = word.to_string();
            }
        } else if cur.chars().count() + 1 + w <= width {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = if w > width { word.chars().take(width).collect() } else { word.to_string() };
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render<F: FnOnce(&mut Buffer, Rect)>(w: u16, h: u16, f: F) -> Vec<String> {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        f(&mut buf, area);
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect()
    }

    /// The panel draws no box — that is the whole grammar, asserted.
    #[test]
    fn a_panel_has_a_title_strip_and_not_one_box_drawing_character() {
        let out = render(20, 5, |b, a| {
            panel(b, a, "add", theme::t().green);
        });
        assert!(out[0].starts_with(" add"), "the strip is the title: {:?}", out[0]);
        let all: String = out.concat();
        for ch in ['╭', '╮', '╰', '╯', '│', '─', '┌', '┐', '└', '┘', '├', '┤'] {
            assert!(!all.contains(ch), "a panel draws no {ch:?}");
        }
    }

    #[test]
    fn a_panel_spends_one_row_on_chrome_where_a_border_spent_two() {
        let area = Rect::new(0, 0, 30, 10);
        let mut buf = Buffer::empty(area);
        let inner = panel(&mut buf, area, "load", theme::t().green);
        assert_eq!(inner.height, 9);
        assert_eq!(inner.y, 1);
        assert_eq!(inner.width, 28, "a column of margin either side");
    }

    #[test]
    fn the_wheel_moves_a_list_and_not_its_selection_and_the_selection_moving_brings_it_back() {
        let s = Scroll::default();
        assert_eq!(s.offset(0, 40, 10), 0);
        // The wheel: three lines a notch, the selection where it was — and out of sight.
        s.wheel(true);
        s.wheel(true);
        assert_eq!(s.offset(0, 40, 10), 6, "the list moved under a selection that did not");
        // A click on a line in view selects it, and nothing moves.
        assert_eq!(s.offset(9, 40, 10), 6);
        // A key walking off the bottom moves it by that much; off the top, the same.
        assert_eq!(s.offset(16, 40, 10), 7);
        assert_eq!(s.offset(2, 40, 10), 2);
        // The wheel stops at either end.
        for _ in 0..30 {
            s.wheel(true);
        }
        assert_eq!(s.offset(2, 40, 10), 30);
        for _ in 0..30 {
            s.wheel(false);
        }
        assert_eq!(s.offset(2, 40, 10), 0);
        // A list that changed under it — a search typed — shows its selection again.
        s.wheel(true);
        assert_eq!(s.offset(2, 5, 10), 0);
        s.wheel(true);
        s.wheel(true);
        assert_eq!(s.offset(2, 40, 10), 2, "forty again is not the forty it was scrolled in: back to the selection");
    }

    #[test]
    fn wrap_breaks_on_spaces_and_cuts_a_word_wider_than_the_line() {
        assert_eq!(wrap("account opening service", 10), vec!["account", "opening", "service"]);
        assert_eq!(wrap("abcdefghijkl", 5), vec!["abcde"]);
        assert_eq!(wrap("a b c", 10), vec!["a b c"]);
        assert!(wrap("", 10).is_empty());
    }
}
