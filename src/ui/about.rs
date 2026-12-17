//! `:about`, and About on the Help menu: what this is, which release of it, whose it is
//! and under what licence — and where its source is, with a button that copies that
//! address.
//!
//! Everything it says is the package's own: the version and the repository are
//! `Cargo.toml`'s, the licence is the `LICENSE` file as it is in the tree, and the day
//! of the release is the day of the commit it was built from (`build.rs`). Nothing is
//! written here a second time to go stale.
//!
//! The dialog copies nothing itself. The button and `c` say so to the app
//! (`App::copy_repository`), which hands the address to the loop to give the terminal —
//! a draw cannot write to it — and holds a word beside the button for a moment to say
//! it was done.

use super::{chrome, theme};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// Whose it is.
pub const BY: &str = "Currently Unnamed";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASED: &str = env!("SHAPES_RELEASED");
pub const LICENCE: &str = env!("CARGO_PKG_LICENSE");
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// The licence as it is in the tree, word for word.
const TERMS: &str = include_str!("../../LICENSE");

/// What the button says: the mark for a copy, the word, and where it goes.
pub const COPY: &str = " ⧉ copy → ";
/// What is said beside it once the address is copied.
pub const COPIED: &str = "repo url copied!";

pub const WIDTH: u16 = 84;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Copy the repository's address.
    Copy,
    Close,
}

#[derive(Default)]
pub struct State {
    /// How far the licence is scrolled, in lines.
    pub top: usize,
    /// Where each button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl State {
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    /// The licence, wrapped to a width: a line of the file a paragraph, an empty one kept.
    fn terms(width: usize) -> Vec<String> {
        TERMS.trim().split('\n').flat_map(|line| if line.trim().is_empty() { vec![String::new()] } else { chrome::wrap(line, width.max(1)) }).collect()
    }

    /// The wheel, and `j` / `k`: the licence a line up or down, no further than its end.
    pub fn scroll(&mut self, down: bool, width: usize, room: usize) {
        self.scroll_by(if down { 1 } else { -1 }, width, room);
    }

    /// The licence moved by so many lines — a page is the room it has — and no further
    /// than its start or its end. It is some hundreds of lines.
    pub fn scroll_by(&mut self, lines: isize, width: usize, room: usize) {
        let last = Self::terms(width).len().saturating_sub(room);
        self.top = self.top.saturating_add_signed(lines).min(last);
    }
}

/// How tall the dialog is: as tall as there is room for, to its limit.
pub fn height(screen: u16) -> u16 {
    screen.saturating_sub(4).clamp(12, 30)
}

/// The rows the licence has in a dialog of this height, and its width: what a scroll is
/// kept within.
pub fn terms_room(area: Rect) -> (usize, usize) {
    ((area.width as usize).saturating_sub(6), (area.height as usize).saturating_sub(14))
}

pub struct Dialog<'a> {
    pub state: &'a State,
    /// A release newer than this one, when the app has found one: said after the version.
    pub latest: Option<&'a str>,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme::t();
        let inner = chrome::panel(buf, area, "about shapes", t.aqua);
        let body = chrome::hint(buf, inner, " c: copy the repository's address   j/k, wheel, space, g/G: the licence   esc: close");
        let mut drawn = Vec::new();
        let label = |name: &str| Span::styled(format!("  {name:<12}"), Style::new().fg(t.dim));
        let value = |text: &str| Span::styled(text.to_string(), Style::new().fg(t.ink));
        let mut lines = vec![
            Line::raw(""),
            Line::from(vec![Span::raw("  "), Span::styled("shapes", Style::new().fg(t.bright).bold()), Span::styled(format!("  {}", env!("CARGO_PKG_DESCRIPTION")), Style::new().fg(t.muted))]),
            Line::raw(""),
            Line::from(match self.latest {
                Some(found) => vec![label("version"), value(VERSION), Span::styled(format!("  {found} is available — :upgrade installs it"), Style::new().fg(t.aqua))],
                None => vec![label("version"), value(VERSION)],
            }),
            Line::from(vec![label("released"), value(RELEASED)]),
            Line::from(vec![label("by"), value(BY)]),
            Line::from(vec![label("licence"), value(LICENCE)]),
        ];
        // The repository, and after it the button that copies its address.
        let at = Rect { x: body.x + 14 + REPOSITORY.chars().count() as u16 + 2, y: body.y + lines.len() as u16, width: COPY.chars().count() as u16, height: 1 };
        lines.push(Line::from(vec![label("repository"), value(REPOSITORY), Span::raw("  "), Span::styled(COPY, Style::new().fg(t.inverse).bg(t.aqua).bold())]));
        if at.right() <= body.right() && at.y < body.bottom() {
            drawn.push((at, Hit::Copy));
        }
        lines.push(Line::raw(""));
        // The licence, as much of it as there is room for.
        let (width, room) = terms_room(area);
        for line in State::terms(width).into_iter().skip(self.state.top).take(room) {
            lines.push(Line::styled(format!("  {line}"), Style::new().fg(t.muted)));
        }
        while lines.len() + 2 < body.height as usize {
            lines.push(Line::raw(""));
        }
        let y = body.y + lines.len() as u16;
        lines.push(Line::from(vec![Span::raw("  "), Span::styled(" Close ", Style::new().fg(t.inverse).bg(t.muted).bold())]));
        if y < body.bottom() {
            drawn.push((Rect { x: body.x + 2, y, width: 7, height: 1 }, Hit::Close));
        }
        *self.state.drawn.borrow_mut() = drawn;
        Paragraph::new(lines).render(body, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_the_package_s_own_version_date_licence_and_repository_and_draws_its_buttons() {
        let area = Rect::new(0, 0, WIDTH, height(40));
        let mut buf = Buffer::empty(area);
        let state = State::default();
        Dialog { state: &state, latest: None }.render(area, &mut buf);
        assert!(!(0..area.height).any(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>().contains("is available")), "nothing newer is known");
        let out: Vec<String> = (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect()).collect();
        let all = out.join("\n");
        for said in [VERSION, RELEASED, BY, LICENCE, REPOSITORY, "GNU GENERAL PUBLIC LICENSE", "Version 3, 29 June 2007", "⧉ copy →", " Close "] {
            assert!(all.contains(said), "{said}: {all}");
        }
        // The date is one: a year, a month, a day.
        let parts: Vec<&str> = RELEASED.split('-').collect();
        assert!(parts.len() == 3 && parts[0].len() == 4 && parts.iter().all(|p| p.parse::<u32>().is_ok()), "{RELEASED}");
        assert!(REPOSITORY.starts_with("https://"));
        // The copy button is on the repository's row, after the address.
        let (copy, _) = state.drawn.borrow().iter().copied().find(|(_, hit)| *hit == Hit::Copy).expect("drawn");
        assert!(out[copy.y as usize].contains(REPOSITORY) && state.hovered(copy.x + 1, copy.y).map(|(_, hit)| hit) == Some(Hit::Copy));
        // The licence scrolls, and stops at its end.
        let (width, room) = terms_room(area);
        let mut st = State::default();
        let last = State::terms(width).len().saturating_sub(room);
        assert!(last > 100, "all of the licence is there to read: {last}");
        st.scroll(true, width, room);
        assert_eq!(st.top, 1);
        // A page is the room it has; the end is not gone past, nor the start.
        st.scroll_by(room as isize, width, room);
        assert_eq!(st.top, 1 + room);
        st.scroll_by(isize::MAX, width, room);
        assert_eq!(st.top, last);
        st.scroll(false, width, room);
        assert_eq!(st.top + 1, last);
        st.scroll_by(isize::MIN, width, room);
        assert_eq!(st.top, 0);
    }
}
