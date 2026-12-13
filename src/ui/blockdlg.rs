//! The title block's dialog — `:titleblock`.
//!
//! What a tab says of itself on every picture made of it: six rows, in the export dialog's
//! grammar — `j`/`k` to a row, `i` or `enter` to type into it, `h`/`l` to choose where the
//! block is put. It holds a copy of the tab's block and writes nothing: `App::set_block`
//! is the one writer, and is given the copy after every change. A click on a row is that
//! row's key — `i` on one that is typed, `l` on the block's place — and the button is `esc`.

use super::{chrome, theme};
use crate::model::{Place, TitleBlock};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

/// What a click in the dialog lands on: a row, or its button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(usize),
    /// The button: what is typed is kept as it is typed, so all it does is close.
    Go,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Title,
    Description,
    Project,
    Revision,
    DrawnBy,
    Place,
}

impl Field {
    pub const ALL: [Field; 6] = [Field::Title, Field::Description, Field::Project, Field::Revision, Field::DrawnBy, Field::Place];

    fn name(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Description => "description",
            Field::Project => "project",
            Field::Revision => "revision",
            Field::DrawnBy => "drawn by",
            Field::Place => "block",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Field::Title => "blank: the tab's name",
            Field::Description => "a sentence or two",
            Field::Project => "text",
            Field::Revision => "A, B, 1.2",
            Field::DrawnBy => "a name",
            Field::Place => "bottom / side",
        }
    }

    pub fn typed(self) -> bool {
        self != Field::Place
    }
}

pub struct State {
    pub block: TitleBlock,
    pub sel: usize,
    pub editing: Option<String>,
    /// Where each row and the button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
}

impl State {
    pub fn new(block: TitleBlock) -> State {
        State { block, sel: 0, editing: None, drawn: Default::default() }
    }

    /// What is under the pointer that a click would take, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn field(&self) -> Field {
        Field::ALL[self.sel.min(Field::ALL.len() - 1)]
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = Field::ALL.len() as isize;
        self.sel = (self.sel as isize + delta).rem_euclid(n) as usize;
    }

    pub fn value(&self, f: Field) -> &str {
        match f {
            Field::Title => &self.block.title,
            Field::Description => &self.block.description,
            Field::Project => &self.block.project,
            Field::Revision => &self.block.revision,
            Field::DrawnBy => &self.block.drawn_by,
            Field::Place => self.block.place.name(),
        }
    }

    /// `h`/`l`: the block's place has two, so either way is the other.
    pub fn cycle(&mut self) {
        if self.field() == Field::Place {
            self.block.place = match self.block.place {
                Place::Bottom => Place::Side,
                Place::Side => Place::Bottom,
            };
        }
    }

    pub fn step_in(&mut self) {
        if self.field().typed() {
            self.editing = Some(self.value(self.field()).to_string());
        }
    }

    /// Keep what was typed in the row it was typed into.
    pub fn commit(&mut self, text: &str) {
        let text = text.trim().to_string();
        match self.field() {
            Field::Title => self.block.title = text,
            Field::Description => self.block.description = text,
            Field::Project => self.block.project = text,
            Field::Revision => self.block.revision = text,
            Field::DrawnBy => self.block.drawn_by = text,
            Field::Place => {}
        }
        self.editing = None;
    }
}

pub const WIDTH: u16 = 84;
pub const HEIGHT: u16 = Field::ALL.len() as u16 + 6;

/// The button: what it says, what it is, and that it is the one that goes ahead.
const BUTTONS: [(&str, Hit, bool); 1] = [(" Done ", Hit::Go, true)];

pub struct Dialog<'a> {
    pub state: &'a State,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let inner = chrome::panel(buf, area, "title block — drawn on every picture of this tab", theme::t().green);
        let hint = match s.editing.is_some() {
            true => " type, then enter or esc to leave the field",
            false => " click a row to change it   j/k field   i type   h/l bottom or side   esc close",
        };
        let body = chrome::hint(buf, inner, hint);
        let mut lines: Vec<Line> = vec![Line::raw("")];
        let mut drawn = Vec::new();
        for (i, f) in Field::ALL.iter().enumerate() {
            if body.y + 1 + (i as u16) < body.bottom() {
                drawn.push((Rect { x: body.x, y: body.y + 1 + i as u16, width: body.width, height: 1 }, Hit::Row(i)));
            }
            let on = i == s.sel;
            let name = format!("{}{:<12}", chrome::marker(on), f.name());
            let (value, vs) = match (&s.editing, on) {
                (Some(t), true) => (format!("{t}█"), Style::new().fg(theme::t().green).bold()),
                _ => (s.value(*f).to_string(), if on { Style::new().fg(theme::t().ink).bold() } else { Style::new().fg(theme::t().muted) }),
            };
            let ns = if on { Style::new().fg(theme::t().inverse).bg(theme::t().green).bold() } else { Style::new().fg(theme::t().green) };
            // A long description shows its end: that is where the typing is.
            let room = (body.width as usize).saturating_sub(13 + 2 + 26);
            let value: String = if value.chars().count() > room { format!("…{}", value.chars().skip(value.chars().count() - room + 1).collect::<String>()) } else { value };
            let pad = room.saturating_sub(value.chars().count());
            lines.push(Line::from(vec![
                Span::styled(name, ns),
                Span::raw("  "),
                Span::styled(value, vs),
                Span::raw(" ".repeat(pad)),
                Span::styled(format!("  {}", f.unit()), Style::new().fg(theme::t().dim)),
            ]));
        }
        // The buttons, under the rows: what `enter` and `esc` do, for a hand on the mouse.
        let y = body.y + lines.len() as u16 + 1;
        lines.push(Line::raw(""));
        let mut spans = vec![Span::raw(" ")];
        let mut x = body.x + 1;
        for (label, hit, colour) in BUTTONS {
            if y < body.bottom() {
                drawn.push((Rect { x, y, width: label.chars().count() as u16, height: 1 }, hit));
            }
            spans.push(Span::styled(label, Style::new().fg(theme::t().inverse).bg(if colour { theme::t().green } else { theme::t().muted }).bold()));
            spans.push(Span::raw("  "));
            x += label.chars().count() as u16 + 2;
        }
        lines.push(Line::from(spans));
        *s.drawn.borrow_mut() = drawn;
        Paragraph::new(lines).render(body, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_what_is_typed_into_it_and_the_block_s_place_has_two() {
        let mut s = State::new(TitleBlock::default());
        s.step_in();
        assert_eq!(s.editing.as_deref(), Some(""));
        s.commit("  Landing zone ");
        assert_eq!((s.block.title.as_str(), s.editing.is_none()), ("Landing zone", true));
        s.cycle();
        assert_eq!(s.block.place, Place::Bottom, "h and l do nothing on a row that is typed");
        s.move_by(-1);
        assert_eq!(s.field(), Field::Place);
        s.step_in();
        assert!(s.editing.is_none(), "and the place is chosen, not typed");
        s.cycle();
        assert_eq!((s.block.place, s.value(Field::Place)), (Place::Side, "side"));
        s.cycle();
        assert_eq!(s.block.place, Place::Bottom);
    }
}
