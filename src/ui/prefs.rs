//! The workbenches — asked for when the app starts without a home, and changed later from
//! `:preferences` (Preferences on the File menu).
//!
//! shapes works in any number of folders, each by a name. The first is the HOME workbench:
//! the one it opens to, every time, and the one a diagram is PROMOTED into when it is ready
//! (`U` on its row in any other). The rest are whatever the reader has a use for — their
//! own folder to work in, a reference architecture to read — switched to by name
//! (`:switch <name>`, `gw`, the button at the diagram's corner; `:home` back). Home is
//! needed before anything else, so a run that finds it missing opens on this dialog and
//! will not go past it — there is nothing to draw in until there is somewhere to keep it.
//! (There were two and only two once, home and personal, each a field of its own here.)
//!
//! A row is a name and a folder's path, both typed. A `~` is the home folder; a folder
//! that is not there is made. They are kept in the config file, never in a diagram's.
//!
//! A folder's path being typed is offered the folders it could go on to, in a list under
//! the field (`State.offer`): tab and the arrows stand on one, enter or a click takes it,
//! and one taken is offered what is in it. The app says what they are
//! (`App::offer_folders`, by `workbench::folders_typed`): the dialog reads no disk.
//!
//! The dialog holds a draft: rows are added, taken off and put first here, and nothing is
//! checked or kept until it is saved. Checking them, making the folders, writing the
//! config file and saying what came of it are the app's (`App::set_workbenches`).

use super::input::Input;
use super::{chrome, theme};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use std::path::PathBuf;

pub const WIDTH: u16 = 84;

/// How wide the column of names is: a name is one word, and [`NAME_MAX`] characters at most.
pub const NAME_WIDTH: u16 = 20;

/// The longest a name may be: it is the label of the button at the diagram's corner, on a
/// row with five others.
pub const NAME_MAX: usize = 16;

/// How many folders the list under a path shows at once: the rest are stood on to be seen.
pub const OFFERED: usize = 8;

/// What the rows are, said under them: the first, and the others.
pub const ROWS: [&str; 2] = ["first row: the home workbench — opens at startup, :home switches to it", "other rows: :switch <name> switches to it — U on a workbench's row moves it to another"];

/// The buttons along the foot, in the order they are drawn: what each says, and the key
/// that presses it — a letter is the field's, so each is a letter with ctrl.
pub const BUTTONS: [(Hit, &str); 4] = [(Hit::Add, " Add ^n "), (Hit::Remove, " Remove ^d "), (Hit::Home, " Set as home ^t "), (Hit::Save, " Save ")];

/// What a click in the dialog takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// The name of a row, and its folder: the keys go there.
    Name(usize),
    Path(usize),
    /// A folder offered under the path being typed, by its place in `State.offer`.
    Offer(usize),
    Add,
    Remove,
    Home,
    Save,
}

impl Hit {
    /// Whether it is pressed and let go, as a button is, and not picked by the press.
    pub fn is_button(self) -> bool {
        !matches!(self, Hit::Name(_) | Hit::Path(_) | Hit::Offer(_))
    }
}

/// One workbench as typed: what it is called, and where its folder is.
pub struct Row {
    pub name: Input,
    pub path: Input,
}

pub struct State {
    /// The workbenches as typed, home first.
    pub rows: Vec<Row>,
    /// Which row the keys are on, and which of its two fields.
    pub sel: usize,
    pub on_path: bool,
    /// The folders the path the keys are in could go on to, each as it would then be
    /// typed: listed under the field while there are any. The app's to say.
    pub offer: Vec<String>,
    /// Which of them is stood on, if one is: the one `enter` takes. None until tab or an
    /// arrow goes to one — `enter` with none stood on saves, as it does with no list.
    pub lit: Option<usize>,
    /// Raised at startup because there is no home: it cannot be closed without one.
    pub required: bool,
    /// Why the last attempt was refused, or what is missing.
    pub error: Option<String>,
    /// Esc was pressed once on a dialog that is required: the next one quits.
    pub leaving: bool,
    /// What the environment names (`HOME_WORKBENCH`, `PERSONAL_WORKBENCH`), if it names
    /// one: that is what the app uses whatever is typed here, and the dialog says so.
    pub env: [Option<PathBuf>; 2],
    /// Where each field and button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// The whole dialog, as drawn: a click outside it closes it, unless it is required.
    pub area: std::cell::Cell<Rect>,
}

impl State {
    /// On `rows`, each a name and a path — with none, on one blank row to type into.
    pub fn new(rows: Vec<(String, String)>, required: bool) -> State {
        let mut rows: Vec<Row> = rows.into_iter().map(|(name, path)| Row { name: Input::new(name), path: Input::new(path) }).collect();
        if rows.is_empty() {
            rows.push(Row { name: Input::new(""), path: Input::new("") });
        }
        // On the first folder that still wants an answer.
        let wanted = rows.iter().position(|r| r.path.trim().is_empty());
        State { rows, sel: wanted.unwrap_or(0), on_path: true, offer: Vec::new(), lit: None, required, error: None, leaving: false, env: [None, None], drawn: Default::default(), area: Default::default() }
    }

    /// The field the keys are in.
    pub fn field(&mut self) -> &mut Input {
        let row = &mut self.rows[self.sel];
        if self.on_path { &mut row.path } else { &mut row.name }
    }

    /// To the next field, or the one before: a row's name, its folder, the next row's
    /// name — and round.
    pub fn move_by(&mut self, delta: isize) {
        self.shut();
        let at = (self.sel * 2 + usize::from(self.on_path)) as isize + delta;
        let at = at.rem_euclid(self.rows.len() as isize * 2) as usize;
        (self.sel, self.on_path) = (at / 2, at % 2 == 1);
    }

    /// To the same field of the row below, or above — and round.
    pub fn row_by(&mut self, delta: isize) {
        self.shut();
        self.sel = (self.sel as isize + delta).rem_euclid(self.rows.len() as isize) as usize;
    }

    /// A character typed into the field the keys are on, or — `None` — the last taken off.
    pub fn retype(&mut self, c: Option<char>) {
        match c {
            Some(c) => self.field().push(c),
            None => self.field().pop(),
        }
        self.touched();
    }

    /// The draft is changed: what was wrong is no longer said, and a first esc that was
    /// only a slip is taken back.
    fn touched(&mut self) {
        self.shut();
        self.error = None;
        self.leaving = false;
    }

    /// The list of folders offered is put away: the field it was under is left, or what
    /// is in it has changed and the app is to say again.
    pub fn shut(&mut self) {
        self.offer.clear();
        self.lit = None;
    }

    /// The folders the path the keys are in could go on to, said by the app: listed, with
    /// none stood on. Nothing where the keys are in a name.
    pub fn offered(&mut self, folders: Vec<String>) {
        self.offer = if self.on_path { folders } else { Vec::new() };
        self.lit = None;
    }

    /// To the next folder offered, or the one before, and round: from none, the first or
    /// the last.
    pub fn stand(&mut self, delta: isize) {
        let n = self.offer.len() as isize;
        if n == 0 {
            return;
        }
        let from = self.lit.map_or(if delta > 0 { -1 } else { n }, |at| at as isize);
        self.lit = Some((from + delta).rem_euclid(n) as usize);
    }

    /// The folder offered at a place taken: it is the path, the cursor after it. The
    /// list is put away — the app says what is in the folder taken.
    pub fn take(&mut self, at: usize) {
        let Some(folder) = self.offer.get(at).cloned() else { return };
        *self.field() = Input::new(folder);
        self.touched();
    }

    /// A blank row at the foot, and the keys in its name.
    pub fn add(&mut self) {
        self.rows.push(Row { name: Input::new(""), path: Input::new("") });
        (self.sel, self.on_path) = (self.rows.len() - 1, false);
        self.touched();
    }

    /// The row the keys are on, taken off the list — the last one left is blanked, so
    /// that there is always a row to type into. Nothing on disk is touched.
    pub fn remove(&mut self) {
        match self.rows.len() {
            1 => self.rows[0] = Row { name: Input::new(""), path: Input::new("") },
            _ => {
                self.rows.remove(self.sel);
                self.sel = self.sel.min(self.rows.len() - 1);
            }
        }
        self.touched();
    }

    /// The row the keys are on, put first: the first row is home.
    pub fn make_home(&mut self) {
        let row = self.rows.remove(self.sel);
        self.rows.insert(0, row);
        self.sel = 0;
        self.touched();
    }

    /// The rows as typed, each a name and a path, in their order.
    pub fn typed(&self) -> Vec<(String, String)> {
        self.rows.iter().map(|r| (r.name.to_string(), r.path.to_string())).collect()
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

/// How tall the dialog is: the columns' heading, a row a workbench, what the rows are, the
/// buttons, the line for what is wrong, a line an environment variable that is set, each
/// gap between those, and the panel's own title strip, margin and hint.
pub fn height(state: &State, avail: u16) -> u16 {
    (12 + state.rows.len() as u16 + state.env.iter().flatten().count() as u16).min(avail)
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
            _ if !s.offer.is_empty() => " tab ↓ ↑: choose a folder   enter: take it, or save with none chosen   esc: close the list",
            (true, true) => " esc again: quit   or type the home workbench's folder, then enter: save",
            (true, false) => " type a name and a folder path   tab: next field   enter: save   esc: quit",
            (false, _) => " type a name and a folder path   tab: next field   enter: save   esc: cancel",
        };
        let body = chrome::hint(buf, inner, hint);
        let dim = Style::new().fg(theme::t().dim);
        let ground = Style::new().fg(theme::t().ink).bg(theme::t().grid);
        let mut lines: Vec<Line> = Vec::new();
        let mut drawn = Vec::new();
        // Each field's place, to be painted once the rest is: the row, whether it is the
        // folder's, where it starts and how much room it has.
        let mut fields: Vec<(usize, bool, u16, usize)> = Vec::new();
        let name_x = body.x + 1;
        let path_x = name_x + NAME_WIDTH + 1;
        lines.push(Line::styled(format!(" {:<width$} FOLDER (~ is your home folder)", "NAME", width = NAME_WIDTH as usize), Style::new().fg(theme::t().bright).bold()));
        for (i, _) in s.rows.iter().enumerate() {
            let y = body.y + lines.len() as u16;
            if y < body.bottom() {
                let path_w = body.right().saturating_sub(path_x);
                drawn.push((Rect { x: body.x, y, width: NAME_WIDTH + 1, height: 1 }, Hit::Name(i)));
                drawn.push((Rect { x: path_x, y, width: path_w, height: 1 }, Hit::Path(i)));
                fields.push((i, false, y, NAME_WIDTH as usize - 1));
                fields.push((i, true, y, path_w.saturating_sub(1) as usize));
            }
            // The row: its marker, and room for the two fields, each on its own ground
            // with a cell of the panel between them.
            let marker = chrome::marker(i == s.sel);
            let path_w = body.width.saturating_sub(NAME_WIDTH + 2) as usize;
            lines.push(Line::from(vec![Span::styled(format!("{marker:<width$}", width = NAME_WIDTH as usize + 1), ground), Span::raw(" "), Span::styled(" ".repeat(path_w), ground)]));
        }
        lines.push(Line::raw(""));
        for what in ROWS {
            lines.push(Line::styled(format!(" {what}"), dim));
        }
        lines.push(Line::raw(""));
        let y = body.y + lines.len() as u16;
        let mut x = body.x + 1;
        let mut buttons = vec![Span::raw(" ")];
        for (hit, label) in BUTTONS {
            let wide = label.chars().count() as u16;
            if y < body.bottom() {
                drawn.push((Rect { x, y, width: wide, height: 1 }, hit));
            }
            // Save is the one that keeps the draft, and is lit; the rest change it.
            let style = match hit {
                Hit::Save => Style::new().fg(theme::t().inverse).bg(theme::t().green).bold(),
                _ => Style::new().fg(theme::t().bright).bg(theme::t().grid),
            };
            buttons.extend([Span::styled(label, style), Span::raw(" ")]);
            x += wide + 1;
        }
        lines.push(Line::from(buttons));
        lines.push(Line::raw(""));
        for (env, var) in s.env.iter().zip([crate::config::HOME_WORKBENCH, crate::config::PERSONAL_WORKBENCH]) {
            if let Some(env) = env {
                lines.push(Line::styled(format!(" {var} is set and is used instead: {}", env.display()), Style::new().fg(theme::t().yellow)));
            }
        }
        if let Some(why) = &s.error {
            lines.push(Line::styled(format!(" {why}"), Style::new().fg(theme::t().red).bold()));
        }
        // The folders offered, under the path the keys are in and over what is below it —
        // past the dialog's own foot if they run that far. First of what a click finds:
        // a row of the list is over a field or a button.
        let under = fields.iter().find(|(i, on_path, ..)| *i == s.sel && *on_path && s.on_path).map(|(_, _, y, _)| y + 1);
        let mut offered: Vec<(u16, usize)> = Vec::new();
        if let (Some(top), false) = (under, s.offer.is_empty()) {
            let view = s.offer.len().min(OFFERED).min(buf.area.bottom().saturating_sub(top) as usize);
            // The one stood on is kept in sight, about the middle of what is shown.
            let off = s.lit.unwrap_or(0).saturating_sub(view / 2).min(s.offer.len() - view);
            let wide = (s.offer.iter().map(|f| leaf(f).chars().count()).max().unwrap_or(0) as u16 + 2).min(body.right().saturating_sub(path_x));
            for row in 0..view {
                let y = top + row as u16;
                offered.push((y, off + row));
                drawn.insert(row, (Rect { x: path_x, y, width: wide, height: 1 }, Hit::Offer(off + row)));
            }
        }
        let wide = drawn.iter().find(|(_, hit)| matches!(hit, Hit::Offer(_))).map_or(0, |(r, _)| r.width);
        *s.drawn.borrow_mut() = drawn;
        Paragraph::new(lines).render(body, buf);
        for (i, on_path, y, room) in fields {
            let (row, x) = (&s.rows[i], if on_path { path_x } else { name_x });
            let (field, style) = (if on_path { &row.path } else { &row.name }, super::input::typed().bg(theme::t().grid));
            match i == s.sel && on_path == s.on_path {
                true => field.paint(buf, x, y, room, style),
                false => field.show(buf, x, y, room, style),
            }
        }
        for (y, at) in offered {
            let style = match Some(at) == s.lit {
                true => Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold(),
                false => Style::new().fg(theme::t().ink).bg(theme::t().ground),
            };
            let words: String = format!(" {}", leaf(&s.offer[at])).chars().take(wide as usize).collect();
            buf.set_string(path_x, y, format!("{words:<width$}", width = wide as usize), style);
        }
    }
}

/// What a folder offered is listed as: its own name and the `/` after it — the path up
/// to it is what is already typed in the field above.
fn leaf(folder: &str) -> &str {
    let named = folder.trim_end_matches('/');
    named.rfind('/').map_or(folder, |at| &folder[at + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(name, path)| (name.to_string(), path.to_string())).collect()
    }

    #[test]
    fn it_opens_on_the_first_folder_still_wanted_and_the_keys_are_that_field_s() {
        let mut s = State::new(rows(&[("home", "/team"), ("personal", "")]), true);
        assert_eq!((s.sel, s.on_path), (1, true), "home is set: personal's folder is what is asked");
        s.retype(Some('~'));
        s.retype(Some('/'));
        s.retype(Some('x'));
        s.retype(None);
        assert_eq!(s.typed(), rows(&[("home", "/team"), ("personal", "~/")]));
        // Field by field, and round: the folder, the first row's name, its folder.
        s.move_by(1);
        assert_eq!((s.sel, s.on_path), (0, false), "round the rows");
        s.move_by(1);
        assert_eq!((s.sel, s.on_path), (0, true));
        s.row_by(-1);
        assert_eq!((s.sel, s.on_path), (1, true), "a row up from the first is the last, in the same field");
        // Typing takes away what was wrong, and a first esc that was only a slip.
        s.error = Some("choose different folders".into());
        s.leaving = true;
        s.retype(Some('s'));
        assert_eq!((s.error.clone(), s.leaving), (None, false));
        // With nothing to show there is still a row to type into.
        assert_eq!(State::new(Vec::new(), true).typed(), rows(&[("", "")]));
    }

    #[test]
    fn a_row_is_added_taken_off_and_put_first_and_the_last_one_left_is_only_blanked() {
        let mut s = State::new(rows(&[("home", "/team"), ("personal", "/mine")]), false);
        s.add();
        assert_eq!((s.rows.len(), s.sel, s.on_path), (3, 2, false), "the keys are in the new row's name");
        for c in "reference".chars() {
            s.retype(Some(c));
        }
        s.move_by(1);
        for c in "/ref".chars() {
            s.retype(Some(c));
        }
        // Put first, it is home; the others keep their order after it.
        s.make_home();
        assert_eq!((s.typed(), s.sel), (rows(&[("reference", "/ref"), ("home", "/team"), ("personal", "/mine")]), 0));
        s.sel = 2;
        s.remove();
        assert_eq!((s.typed(), s.sel), (rows(&[("reference", "/ref"), ("home", "/team")]), 1), "and the keys stay on a row");
        s.remove();
        s.remove();
        assert_eq!(s.typed(), rows(&[("", "")]), "the last is blanked, not taken off");
    }

    #[test]
    fn the_folders_offered_are_listed_under_the_path_stood_on_in_turn_and_one_taken_is_the_path() {
        let mut s = State::new(rows(&[("home", "~/sh"), ("personal", "/mine")]), false);
        let folders: Vec<String> = ["~/shapes/", "~/shared/", "~/shelf/"].map(String::from).into();
        s.offered(folders.clone());
        assert_eq!((s.offer.len(), s.lit), (3, None), "listed, and none stood on until it is asked for");
        // Tab and the arrows go round them, from none to the first — or back to the last.
        s.stand(1);
        s.stand(1);
        assert_eq!(s.lit, Some(1));
        s.stand(-1);
        s.stand(-1);
        assert_eq!(s.lit, Some(2), "round");
        // Drawn under the field, each by its own name, the one stood on first of what a click finds.
        let area = Rect::new(0, 0, WIDTH, height(&s, 40));
        let mut buf = Buffer::empty(Rect::new(0, 0, WIDTH, 40));
        Dialog { state: &s }.render(area, &mut buf);
        let text: Vec<String> = (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
        let field = text.iter().position(|r| r.contains("~/sh")).unwrap();
        for (row, want) in ["shapes/", "shared/", "shelf/"].iter().enumerate() {
            assert!(text[field + 1 + row].contains(want), "{want} under the field in\n{}", text.join("\n"));
        }
        let hits: Vec<Hit> = s.drawn.borrow().iter().take(3).map(|(_, h)| *h).collect();
        assert_eq!(hits, [Hit::Offer(0), Hit::Offer(1), Hit::Offer(2)]);
        let (at, _) = s.drawn.borrow()[1];
        assert_eq!(s.hovered(at.x + 1, at.y).map(|(_, h)| h), Some(Hit::Offer(1)), "over the row of the dialog it lies on");
        assert!(text.last().unwrap().contains("choose a folder"), "{:?}", text.last());
        // One taken is the path, the cursor after it, and the list is put away.
        s.take(2);
        assert_eq!((s.typed()[0].1.as_str(), s.offer.len(), s.lit), ("~/shelf/", 0, None));
        // A list is the path's: in a name there is none, and leaving the field puts it away.
        s.offered(folders.clone());
        s.move_by(1);
        assert!(s.offer.is_empty());
        s.offered(folders.clone());
        assert!(s.offer.is_empty(), "the keys are in a name");
        // More than are shown at once: the one stood on is in sight.
        s.move_by(-1);
        s.offered((0..20).map(|n| format!("~/f{n:02}/")).collect());
        (0..15).for_each(|_| s.stand(1));
        let mut buf = Buffer::empty(Rect::new(0, 0, WIDTH, 40));
        Dialog { state: &s }.render(area, &mut buf);
        let shown = s.drawn.borrow().iter().filter(|(_, h)| matches!(h, Hit::Offer(_))).count();
        assert_eq!(shown, OFFERED);
        assert!(s.drawn.borrow().iter().any(|(_, h)| *h == Hit::Offer(14)));
    }

    #[test]
    fn every_field_and_button_is_drawn_where_a_click_finds_it() {
        let mut s = State::new(rows(&[("home", "/team/architecture"), ("personal", "/mine"), ("reference", "/shared/reference")]), false);
        s.env = [Some(PathBuf::from("/from/the/environment")), None];
        s.error = Some("choose different folders".into());
        let area = Rect::new(0, 0, WIDTH, height(&s, 40));
        let mut buf = Buffer::empty(area);
        Dialog { state: &s }.render(area, &mut buf);
        let text: String = (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>() + "\n").collect();
        for want in ["NAME", "FOLDER", "home", "/team/architecture", "personal", "/mine", "reference", "/shared/reference", "first row: the home workbench", "Add ^n", "Remove ^d", "Set as home ^t", "Save", "HOME_WORKBENCH is set", "/from/the/environment", "choose different folders"] {
            assert!(text.contains(want), "{want:?} in\n{text}");
        }
        let hits: Vec<Hit> = s.drawn.borrow().iter().map(|(_, h)| *h).collect();
        assert_eq!(hits, [Hit::Name(0), Hit::Path(0), Hit::Name(1), Hit::Path(1), Hit::Name(2), Hit::Path(2), Hit::Add, Hit::Remove, Hit::Home, Hit::Save]);
        let (field, _) = s.drawn.borrow()[3];
        assert_eq!(s.hovered(field.x + 3, field.y).map(|(_, h)| h), Some(Hit::Path(1)));
        // A button is where its words are.
        let (save, _) = s.drawn.borrow()[9];
        let said: String = (save.x..save.right()).map(|x| buf[(x, save.y)].symbol().to_string()).collect();
        assert_eq!(said, " Save ");
        assert!(s.contains(area.x + 1, area.y + 1) && !s.contains(area.right(), area.y));
        // And every name is as long as its column has room for.
        assert!(NAME_MAX < NAME_WIDTH as usize);
    }
}
