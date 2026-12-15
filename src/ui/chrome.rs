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

/// The most cuts kept from one draw. A screen has a few dozen; a picture rendered on a
/// job's thread, which nothing clears, stops here.
const CUTS: usize = 2048;

thread_local! {
    /// What was cut to fit since the last draw began, and what each was cut from: the
    /// words as they were written, and whole. Only the draw knows what it cut, and it
    /// cuts in a dozen modules with no place in hand — so the cut is noted here, and the
    /// place is found afterwards by reading the screen for the words ([`cut_at`]).
    static CUT: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A string cut to the room there is, keeping its start, the cut marked: the one place a
/// string is cut so, for every list, dialog and label. What it was cut from is kept for
/// the pointer resting on it ([`cut_at`]).
pub fn fit(s: &str, room: usize) -> String {
    if s.chars().count() <= room {
        return s.to_string();
    }
    let cut: String = s.chars().take(room.saturating_sub(1)).chain(['…']).collect();
    cut_noted(&cut, s);
    cut
}

/// The same, keeping the end: a path is told apart by its last folder, and what is being
/// typed is typed at the end.
pub fn fit_end(s: &str, room: usize) -> String {
    let n = s.chars().count();
    if n <= room {
        return s.to_string();
    }
    let cut: String = ['…'].into_iter().chain(s.chars().skip(n + 1 - room.max(1))).collect();
    cut_noted(&cut, s);
    cut
}

/// Note that `cut` was written in place of `full`. For a cut made anywhere but [`fit`]:
/// a label wrapped to fewer rows than it has.
pub fn cut_noted(cut: &str, full: &str) {
    let (cut, full) = (cut.trim(), full.split_whitespace().collect::<Vec<_>>().join(" "));
    // The mark alone says nothing of where it is: any … on the screen would be it.
    if cut.chars().count() < 2 {
        return;
    }
    CUT.with_borrow_mut(|all| {
        if all.len() < CUTS && !all.iter().any(|(c, f)| c == cut && *f == full) {
            all.push((cut.to_string(), full));
        }
    });
}

/// Forget what was cut: a draw is beginning, and what it cuts is what is on the screen.
pub fn cuts_forgotten() {
    CUT.with_borrow_mut(Vec::clear);
}

/// The cut string written at a screen cell, if the cell is on one: where it is, and what
/// it was cut from. Read off the screen as drawn — the cells of that row are searched for
/// the words of each cut noted since [`cuts_forgotten`], and the longest that lies under
/// the cell is the one. Asked after everything is drawn and before anything is laid over
/// the answer.
pub fn cut_at(buf: &Buffer, col: u16, row: u16) -> Option<(Rect, String)> {
    let area = buf.area;
    if col < area.x || col >= area.right() || row < area.y || row >= area.bottom() {
        return None;
    }
    let line = |y: u16| -> Vec<char> { (area.x..area.right()).map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' ')).collect() };
    let cells = line(row);
    let at = (col - area.x) as usize;
    CUT.with_borrow(|all| {
        // The longest of the cuts whose words lie under the cell.
        let mut best: Option<(usize, &str)> = None;
        for (cut, _) in all {
            let n = cut.chars().count();
            if n > cells.len() || best.is_some_and(|(_, b)| b.chars().count() >= n) {
                continue;
            }
            // Only where the cell is among the words: a start from `at - n + 1` to `at`.
            let found = (at.saturating_sub(n - 1)..=at.min(cells.len() - n)).find(|&from| cells[from..from + n].iter().copied().eq(cut.chars()));
            if let Some(from) = found {
                best = Some((from, cut));
            }
        }
        let (from, cut) = best?;
        let words: Vec<char> = cut.chars().collect();
        // Two rows of a list cut to the same words — two long names that start alike —
        // were cut from different ones. They were noted in the order they were drawn,
        // which is the order they are read in: this is the nth on the screen, so the nth.
        let from_these: Vec<&String> = all.iter().filter(|(c, _)| c == cut).map(|(_, full)| full).collect();
        let nth = if from_these.len() < 2 {
            0
        } else {
            let count = |cells: &[char], upto: usize| (0..upto.min(cells.len().saturating_sub(words.len() - 1))).filter(|&i| cells[i..i + words.len()] == words[..]).count();
            (area.y..row).map(|y| count(&line(y), usize::MAX)).sum::<usize>() + count(&cells, from)
        };
        let full = from_these[nth.min(from_these.len() - 1)].clone();
        Some((Rect { x: area.x + from as u16, y: row, width: words.len() as u16, height: 1 }, full))
    })
}

/// What a cut string was cut from, written whole over the screen by the string: under it
/// where there is room, else over it, as wide as its longest row and no wider than the
/// screen, a cell of ground either side. Wrapped where the screen is narrower than it.
pub fn tooltip(buf: &mut Buffer, by: Rect, text: &str) {
    let area = buf.area;
    if area.width < 4 || area.height < 2 {
        return;
    }
    let lines = wrap(text, area.width as usize - 2);
    let width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u16 + 2;
    let height = (lines.len() as u16).min(area.height - 1);
    let x = by.x.saturating_sub(1).min(area.right() - width).max(area.x);
    let y = if by.bottom() + height <= area.bottom() { by.bottom() } else { by.y.saturating_sub(height).max(area.y) };
    let style = Style::new().fg(theme::t().inverse).bg(theme::t().yellow);
    for (k, line) in lines.iter().take(height as usize).enumerate() {
        buf.set_string(x, y + k as u16, format!(" {line:<w$} ", w = width as usize - 2), style);
    }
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
