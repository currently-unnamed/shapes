//! The two workbenches — asked for when the app starts without them, and changed later
//! from `:preferences` (Preferences on the File menu).
//!
//! shapes works in two folders and only two. The HOME workbench is the one it opens to,
//! every time: the shared one, the model of record. The PERSONAL workbench is the reader's
//! own: somewhere to work that is not home, switched to at any time (`:personal`, and
//! `:home` back), and from which a diagram is PROMOTED into home when it is ready (`U` on
//! its row). Both are needed before anything else, so a run that finds either missing
//! opens on this dialog and will not go past it — there is nothing to draw in until there
//! is somewhere to keep it.
//!
//! Two paths, typed. A `~` is the home folder; a folder that is not there is made. They
//! are kept in the config file, never in a diagram's.
//!
//! The dialog only takes the two paths. Checking them, making the folders, writing the
//! config file and saying what came of it are the app's (`App::set_workbenches`).

use super::{chrome, theme};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use std::path::PathBuf;

pub const WIDTH: u16 = 84;

/// The two fields, in the order they are asked: which is which, what it is called, and
/// what it is for in a line.
pub const FIELDS: [(&str, &str); 2] = [
    ("HOME WORKBENCH", "opens at startup — :home switches to it"),
    ("PERSONAL WORKBENCH", ":personal switches to it — U on a row there promotes it to home"),
];

/// What a click in the dialog takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Field(usize),
    Save,
}

pub struct State {
    /// The two paths as typed: home, then personal.
    pub paths: [super::input::Input; 2],
    /// Which of the two the keys go to.
    pub sel: usize,
    /// Raised at startup because one of them is missing: it cannot be closed without both.
    pub required: bool,
    /// Why the last attempt was refused, or what is missing.
    pub error: Option<String>,
    /// Esc was pressed once on a dialog that is required: the next one quits.
    pub leaving: bool,
    /// What the environment names for each (`HOME_WORKBENCH`, `PERSONAL_WORKBENCH`), if it
    /// names one: that is what the app uses whatever is typed here, and the dialog says so.
    pub env: [Option<PathBuf>; 2],
    /// Where each field and the button were drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// The whole dialog, as drawn: a click outside it closes it, unless it is required.
    pub area: std::cell::Cell<Rect>,
}

impl State {
    pub fn new(paths: [String; 2], required: bool) -> State {
        // On the first that still wants an answer.
        let sel = paths.iter().position(|p| p.trim().is_empty()).unwrap_or(0);
        let paths = paths.map(super::input::Input::new);
        State { paths, sel, required, error: None, leaving: false, env: [None, None], drawn: Default::default(), area: Default::default() }
    }

    pub fn move_by(&mut self, delta: isize) {
        self.sel = (self.sel as isize + delta).rem_euclid(2) as usize;
    }

    /// A character typed into the field the keys are on, or — `None` — the last taken off.
    pub fn retype(&mut self, c: Option<char>) {
        match c {
            Some(c) => self.paths[self.sel].push(c),
            None => {
                self.paths[self.sel].pop();
            }
        }
        self.error = None;
        self.leaving = false;
    }

    /// What is under the pointer that a click would take, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        let a = self.area.get();
        col >= a.x && col < a.right() && row >= a.y && row < a.bottom()
    }
}

/// How tall the dialog is: for each field its name, what it is for, the path and a gap;
/// the button, the line for what is wrong, a line an environment variable that is set,
/// and the panel's own title strip, margin and hint.
pub fn height(state: &State, avail: u16) -> u16 {
    (17 + state.env.iter().flatten().count() as u16).min(avail)
}

pub struct Dialog<'a> {
    pub state: &'a State,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(area);
        let title = if s.required { "please select your workbenches" } else { "preferences — workbenches" };
        let inner = chrome::panel(buf, area, title, theme::t().aqua);
        let hint = match (s.required, s.leaving) {
            (true, true) => " esc again: quit   or type both folders, then enter: save",
            (true, false) => " type a folder path (~ is your home folder)   tab: other field   enter: save   esc: quit",
            (false, _) => " type a folder path (~ is your home folder)   tab: other field   enter: save   esc: cancel",
        };
        let body = chrome::hint(buf, inner, hint);
        let dim = Style::new().fg(theme::t().dim);
        let mut lines: Vec<Line> = Vec::new();
        let mut drawn = Vec::new();
        let mut fields: Vec<(usize, u16, u16)> = Vec::new();
        for (i, (name, what)) in FIELDS.iter().enumerate() {
            let on = i == s.sel;
            lines.push(Line::styled(format!(" {name}"), Style::new().fg(theme::t().bright).bold()));
            lines.push(Line::styled(format!(" {what}"), dim));
            let y = body.y + lines.len() as u16;
            if y < body.bottom() {
                drawn.push((Rect { x: body.x, y, width: body.width, height: 1 }, Hit::Field(i)));
            }
            // The field's row: its marker, and room for the path, which is painted over
            // it once the rest is — the words as they are read, the cursor in the one
            // the keys are in.
            let marker = chrome::marker(on);
            if y < body.bottom() {
                fields.push((i, body.x + marker.chars().count() as u16, y));
            }
            lines.push(Line::styled(format!("{marker:<width$}", width = body.width as usize), Style::new().fg(theme::t().ink).bg(theme::t().grid)));
            if let Some(env) = &s.env[i] {
                let var = if i == 0 { crate::config::HOME_WORKBENCH } else { crate::config::PERSONAL_WORKBENCH };
                lines.push(Line::styled(format!(" {var} is set and is used instead: {}", env.display()), Style::new().fg(theme::t().yellow)));
            }
            lines.push(Line::raw(""));
        }
        let y = body.y + lines.len() as u16;
        let button = " Save ";
        if y < body.bottom() {
            drawn.push((Rect { x: body.x + 1, y, width: button.chars().count() as u16, height: 1 }, Hit::Save));
        }
        lines.push(Line::from(vec![Span::raw(" "), Span::styled(button, Style::new().fg(theme::t().inverse).bg(theme::t().green).bold())]));
        lines.push(Line::raw(""));
        if let Some(why) = &s.error {
            lines.push(Line::styled(format!(" {why}"), Style::new().fg(theme::t().red).bold()));
        }
        *s.drawn.borrow_mut() = drawn;
        Paragraph::new(lines).render(body, buf);
        for (i, x, y) in fields {
            let (room, style) = ((body.right().saturating_sub(x + 1)) as usize, super::input::typed().bg(theme::t().grid));
            match i == s.sel {
                true => s.paths[i].paint(buf, x, y, room, style),
                false => s.paths[i].show(buf, x, y, room, style),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_on_the_first_path_still_wanted_and_the_keys_are_that_field_s() {
        let mut s = State::new(["/team".into(), String::new()], true);
        assert_eq!(s.sel, 1, "home is set: personal is what is asked");
        s.retype(Some('~'));
        s.retype(Some('/'));
        s.retype(Some('x'));
        s.retype(None);
        assert_eq!(s.paths.each_ref().map(|p| p.to_string()), ["/team".to_string(), "~/".to_string()]);
        s.move_by(1);
        assert_eq!(s.sel, 0, "round the two");
        // Typing takes away what was wrong, and a first esc that was only a slip.
        s.error = Some("choose two different folders".into());
        s.leaving = true;
        s.retype(Some('s'));
        assert_eq!((s.error.clone(), s.leaving), (None, false));
    }

    #[test]
    fn both_fields_and_the_button_are_drawn_where_a_click_finds_them() {
        let mut s = State::new(["/team/architecture".into(), "/mine".into()], false);
        s.env = [Some(PathBuf::from("/from/the/environment")), None];
        s.error = Some("choose two different folders".into());
        let area = Rect::new(0, 0, WIDTH, height(&s, 40));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s }.render(area, &mut buf);
        let text: String = (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>() + "\n").collect();
        for want in ["HOME WORKBENCH", "PERSONAL WORKBENCH", "/team/architecture", "/mine", "Save", "HOME_WORKBENCH is set", "/from/the/environment", "two different folders"] {
            assert!(text.contains(want), "{want:?} in\n{text}");
        }
        let hits: Vec<Hit> = s.drawn.borrow().iter().map(|(_, h)| *h).collect();
        assert_eq!(hits, [Hit::Field(0), Hit::Field(1), Hit::Save]);
        let (field, _) = s.drawn.borrow()[1];
        assert_eq!(s.hovered(field.x + 3, field.y).map(|(_, h)| h), Some(Hit::Field(1)));
        assert!(s.contains(area.x + 1, area.y + 1) && !s.contains(area.right(), area.y));
    }
}
