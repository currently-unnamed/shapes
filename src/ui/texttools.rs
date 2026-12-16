//! The strip over a note or a text while its words are edited: where the words sit in
//! the shape, across and down, a button to each place and the one in force lit.
//!
//! It is not a second home for the setting. `align` and `valign` are fields of the
//! properties' text tab (`form.rs`), and a button here writes the same field through
//! `form::apply`, by `App::set_text_tool` — the strip only says which was asked for. It
//! is here because the properties dialog cannot be raised while words are being typed,
//! and where the words sit is decided by looking at them.
//!
//! The words on the buttons are the fields' own values (`Align::name`, `VAlign::name`),
//! so the strip and the dialog cannot come to call one place two things.

use super::theme;
use crate::model::{Align, TextStyle, VAlign};
use ratatui::prelude::*;
use std::cell::RefCell;

/// A button of the strip: a place across, or a place down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Across(Align),
    Down(VAlign),
}

impl Tool {
    /// In the order drawn: across, then down.
    pub const ALL: [Tool; 6] = [
        Tool::Across(Align::Left),
        Tool::Across(Align::Centre),
        Tool::Across(Align::Right),
        Tool::Down(VAlign::Top),
        Tool::Down(VAlign::Middle),
        Tool::Down(VAlign::Bottom),
    ];

    /// The field of the text tab it writes, and the value it writes there.
    pub fn field(self) -> (&'static str, &'static str) {
        match self {
            Tool::Across(a) => ("align", a.name()),
            Tool::Down(v) => ("valign", v.name()),
        }
    }

    /// Whether the label is already set so.
    pub fn set(self, text: &TextStyle) -> bool {
        match self {
            Tool::Across(a) => text.align == a,
            Tool::Down(v) => text.valign == v,
        }
    }

    /// The place across after the one in force, round again from the last: what `ctrl+l`
    /// asks for.
    pub fn next_across(text: &TextStyle) -> Tool {
        let at = Align::ALL.iter().position(|a| *a == text.align).unwrap_or(0);
        Tool::Across(Align::ALL[(at + 1) % Align::ALL.len()])
    }

    /// The same, down: what `ctrl+t` asks for.
    pub fn next_down(text: &TextStyle) -> Tool {
        let at = VAlign::ALL.iter().position(|v| *v == text.valign).unwrap_or(0);
        Tool::Down(VAlign::ALL[(at + 1) % VAlign::ALL.len()])
    }

    /// A button's width: its word and a cell either side.
    fn wide(self) -> u16 {
        self.field().1.chars().count() as u16 + 2
    }
}

/// The cell between the three across and the three down.
const GAP: u16 = 1;

/// How wide the strip is.
pub fn width() -> u16 {
    Tool::ALL.iter().map(|t| t.wide()).sum::<u16>() + GAP
}

/// Where the strip goes for a shape drawn at `shape`, on a diagram drawn in `body`: the
/// row over the shape, from its left edge — or the row under it where there is none over
/// it — and moved left as far as it must be to be whole. `None` where the diagram is
/// narrower than the strip, or the shape fills it top to bottom.
pub fn place(shape: Rect, body: Rect) -> Option<Rect> {
    let wide = width();
    if body.width < wide {
        return None;
    }
    let y = if shape.y > body.y {
        shape.y - 1
    } else if shape.bottom() < body.bottom() {
        shape.bottom()
    } else {
        return None;
    };
    Some(Rect { x: shape.x.min(body.right() - wide), y, width: wide, height: 1 })
}

/// Draw the strip at `area`, the buttons in force lit, and say where each was put.
pub fn draw(buf: &mut Buffer, area: Rect, text: &TextStyle, drawn: &RefCell<Vec<(Rect, Tool)>>) {
    let mut drawn = drawn.borrow_mut();
    drawn.clear();
    let rest = Style::new().fg(theme::t().ink).bg(theme::t().panel);
    let lit = Style::new().fg(theme::t().inverse).bg(theme::t().aqua).add_modifier(Modifier::BOLD);
    buf.set_style(area.intersection(buf.area), rest);
    let mut x = area.x;
    for tool in Tool::ALL {
        if tool == Tool::Down(VAlign::ALL[0]) {
            buf.set_string(x, area.y, " ", rest);
            x += GAP;
        }
        let at = Rect { x, y: area.y, width: tool.wide(), height: 1 };
        buf.set_string(at.x, at.y, format!(" {} ", tool.field().1), if tool.set(text) { lit } else { rest });
        drawn.push((at, tool));
        x += at.width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_is_over_the_shape_or_under_it_and_always_whole() {
        let body = Rect { x: 10, y: 2, width: 100, height: 20 };
        let over = place(Rect { x: 20, y: 8, width: 12, height: 4 }, body).unwrap();
        assert_eq!((over.x, over.y, over.width), (20, 7, width()));
        // No row over a shape at the diagram's top: the row under it.
        assert_eq!(place(Rect { x: 20, y: 2, width: 12, height: 4 }, body).unwrap().y, 6);
        // Near the right edge it is moved left, whole.
        assert_eq!(place(Rect { x: 100, y: 8, width: 8, height: 4 }, body).unwrap().right(), body.right());
        // A diagram narrower than the strip has none, and neither has a shape filling it.
        assert!(place(Rect { x: 0, y: 8, width: 8, height: 4 }, Rect { width: width() - 1, ..body }).is_none());
        assert!(place(body, body).is_none());
    }

    #[test]
    fn every_button_writes_a_value_its_field_takes_and_the_keys_go_round() {
        let mut text = TextStyle::default();
        for tool in Tool::ALL {
            let (field, value) = tool.field();
            match tool {
                Tool::Across(a) => assert_eq!((field, Align::parse(value)), ("align", Some(a))),
                Tool::Down(v) => assert_eq!((field, VAlign::parse(value)), ("valign", Some(v))),
            }
        }
        for _ in 0..Align::ALL.len() {
            let Tool::Across(a) = Tool::next_across(&text) else { panic!() };
            assert_ne!(a, text.align);
            text.align = a;
        }
        assert_eq!(text.align, TextStyle::default().align, "round to where it began");
        for _ in 0..VAlign::ALL.len() {
            let Tool::Down(v) = Tool::next_down(&text) else { panic!() };
            text.valign = v;
        }
        assert_eq!(text.valign, TextStyle::default().valign);
    }
}
