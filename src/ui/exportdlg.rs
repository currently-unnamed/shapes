//! The export dialog — `:export` with nothing after it.
//!
//! What is exported is the blueprint: the clean picture on its sheet, on paper or on a
//! dark ground. The terminal's own picture — its cells through a font — is `:render`'s,
//! and is not offered here: it was once a `style` row, and on a light ground it wrote
//! labels the ground hid.
//!
//! A click on a row is that row's key — `i` on one that is typed, `l` on one that is
//! chosen — the wheel over a row is `h` and `l`, and the two buttons are `enter` and `esc`.
//!
//! The questions any diagram tool's image dialog asks, in the panel grammar everything else
//! here uses: `j`/`k` to a field, `i` to type into it, `h`/`l` to cycle a choice, `Enter` to
//! export. The size is shown rather than asked: the diagram sets it, the zoom scales it, and
//! typing a width or a height sets the zoom that gives it.

use super::{chrome, theme};
use crate::export::{Appearance, Collate, Format, Options};
use crate::model::Document;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use std::path::PathBuf;

/// What a click in the dialog lands on: a row, or one of its buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(usize),
    /// The button that does what the dialog is for, and closes it.
    Go,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Format,
    File,
    Zoom,
    Width,
    Height,
    Transparent,
    Appearance,
    Border,
    Grid,
    Status,
    /// A PDF's sheets in one file. Last, so the rows above it are where they were.
    Collate,
}

impl Field {
    pub const ALL: [Field; 11] = [
        Field::Format,
        Field::File,
        Field::Zoom,
        Field::Width,
        Field::Height,
        Field::Transparent,
        Field::Appearance,
        Field::Border,
        Field::Grid,
        Field::Status,
        Field::Collate,
    ];

    fn name(self) -> &'static str {
        match self {
            Field::Format => "format",
            Field::File => "file",
            Field::Zoom => "zoom",
            Field::Width => "width",
            Field::Height => "height",
            Field::Transparent => "transparent",
            Field::Appearance => "appearance",
            Field::Border => "border",
            Field::Grid => "grid",
            Field::Status => "status",
            Field::Collate => "collate",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Field::Format => "png svg pdf html xml",
            Field::File => "path — one file a layer",
            Field::Zoom => "percent",
            Field::Width | Field::Height => "px — sets the zoom",
            Field::Transparent => "yes / no (png, svg, html)",
            Field::Appearance => "light / dark / blueprint",
            Field::Border => "cells",
            Field::Grid => "yes / no",
            Field::Status => "draft / final",
            Field::Collate => "pdf — sheets in one file",
        }
    }

    pub fn typed(self) -> bool {
        matches!(self, Field::File | Field::Zoom | Field::Width | Field::Height | Field::Border)
    }
}

pub struct State {
    pub options: Options,
    pub file: PathBuf,
    pub sel: usize,
    pub editing: Option<super::input::Input>,
    /// Where each row and button was drawn, written by the draw and read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// Exporting a portfolio: the folder of diagrams and how many it holds. Then `file`
    /// is the folder its own folder is made in, and a sheet's size is each sheet's own.
    pub portfolio: Option<(PathBuf, usize)>,
    /// Where a portfolio goes when the folder row is left blank.
    fallback: PathBuf,
}

impl State {
    /// Opened for a tab: the file is the tab's name in `folder` — where renders go
    /// (`App::renders_folder`) — in the format's own extension.
    pub fn new(tab_name: &str, grid: bool, folder: &std::path::Path) -> State {
        // The blueprint, as `V` shows it, on paper until dark is asked for. It opens on
        // draft: a sheet is final when someone has said so, not because the row was
        // passed over. `:export <file>` asks nothing and is still final.
        let options = Options { grid, draft: true, ..Options::blueprint() };
        let mut s = State { options, file: PathBuf::new(), sel: 0, editing: None, drawn: Default::default(), portfolio: None, fallback: PathBuf::new() };
        s.file = folder.join(format!("{}.{}", slug(tab_name), s.options.format.extension()));
        s
    }

    /// Opened for a portfolio: `folder`'s `diagrams`, to be written into a folder of its
    /// name made in `into`.
    pub fn portfolio(folder: PathBuf, diagrams: usize, into: PathBuf) -> State {
        State { options: Options { draft: true, ..Options::blueprint() }, file: into.clone(), sel: 0, editing: None, drawn: Default::default(), portfolio: Some((folder, diagrams)), fallback: into }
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

    /// The value a field shows.
    pub fn value(&self, f: Field, doc: &Document) -> String {
        let (w, h) = self.options.size_px(doc);
        match f {
            Field::Width | Field::Height if self.portfolio.is_some() => "each sheet's own".into(),
            Field::Format => self.options.format.name().into(),
            Field::File => self.file.display().to_string(),
            Field::Zoom => format!("{}", self.options.zoom),
            Field::Width => w.to_string(),
            Field::Height => h.to_string(),
            Field::Transparent => yes(self.options.transparent),
            Field::Appearance => match self.options.appearance {
                Appearance::Dark => "dark".into(),
                Appearance::Light => "light".into(),
                Appearance::Blue => "blueprint".into(),
            },
            Field::Border => self.options.border.to_string(),
            Field::Grid => yes(self.options.grid),
            Field::Status => if self.options.draft { "draft".into() } else { "final".into() },
            Field::Collate if self.options.format != Format::Pdf => "no — format pdf collates".into(),
            Field::Collate => match (self.options.collate, self.portfolio.is_some()) {
                (Collate::Separate, _) => "no — one file a sheet".into(),
                (Collate::Sheets, false) => "sheets — the tab's layers in one pdf".into(),
                (Collate::Sheets, true) => "sheets — one pdf a diagram".into(),
                (Collate::Evidence, _) => "evidence — every sheet in one pdf".into(),
            },
        }
    }

    /// `h`/`l` on a choice.
    pub fn cycle(&mut self, delta: isize) {
        match self.field() {
            Field::Format => {
                let i = Format::ALL.iter().position(|f| *f == self.options.format).unwrap_or(0) as isize;
                let n = Format::ALL.len() as isize;
                self.set_format(Format::ALL[(i + delta).rem_euclid(n) as usize]);
            }
            Field::Transparent => self.options.transparent = !self.options.transparent,
            Field::Appearance => {
                self.options.appearance = match self.options.appearance {
                    Appearance::Light => Appearance::Dark,
                    Appearance::Dark => Appearance::Blue,
                    Appearance::Blue => Appearance::Light,
                }
            }
            Field::Grid => self.options.grid = !self.options.grid,
            Field::Status => self.options.draft = !self.options.draft,
            // A PDF's alone; and all of a portfolio as one is a portfolio's alone — a
            // tab's sheets are one diagram's.
            Field::Collate if self.options.format == Format::Pdf => {
                let choices: &[Collate] = if self.portfolio.is_some() { &[Collate::Separate, Collate::Sheets, Collate::Evidence] } else { &[Collate::Separate, Collate::Sheets] };
                let i = choices.iter().position(|c| *c == self.options.collate).unwrap_or(0) as isize;
                self.options.collate = choices[(i + delta).rem_euclid(choices.len() as isize) as usize];
            }
            Field::Zoom => self.options.zoom = (self.options.zoom as i64 + delta as i64 * 25).clamp(10, 800) as u32,
            Field::Border => self.options.border = (self.options.border as i64 + delta as i64).clamp(0, 20) as u32,
            _ => {}
        }
    }

    /// Changing the format changes the file's extension with it, unless the file was typed
    /// by hand to something else.
    fn set_format(&mut self, f: Format) {
        let old = self.options.format;
        self.options.format = f;
        if self.file.extension().map(|e| e.to_string_lossy().to_string()) == Some(old.extension().to_string()) {
            self.file.set_extension(f.extension());
        }
    }

    pub fn step_in(&mut self, doc: &Document) {
        let sized = matches!(self.field(), Field::Width | Field::Height);
        if self.field().typed() && !(sized && self.portfolio.is_some()) {
            self.editing = Some(super::input::Input::new(self.value(self.field(), doc)));
        }
    }

    /// Commit what was typed. An error leaves the field open with the text as it was.
    pub fn commit(&mut self, text: &str, doc: &Document) -> Result<(), String> {
        let text = text.trim();
        let num = |what: &str, lo: u32, hi: u32| -> Result<u32, String> {
            let n: u32 = text.parse().map_err(|_| format!("{what} is a whole number, not {text:?}"))?;
            if n < lo || n > hi {
                return Err(format!("{what} runs from {lo} to {hi}"));
            }
            Ok(n)
        };
        match self.field() {
            // A portfolio's folder: blank is the usual place, and its name picks no format.
            Field::File if self.portfolio.is_some() => self.file = if text.is_empty() { self.fallback.clone() } else { PathBuf::from(text) },
            Field::File => {
                if text.is_empty() {
                    return Err("a file name is needed".into());
                }
                let p = PathBuf::from(text);
                if let Some(f) = Format::of_path(&p) {
                    self.options.format = f;
                }
                self.file = p;
            }
            Field::Zoom => self.options.zoom = num("zoom", 10, 800)?,
            Field::Border => self.options.border = num("border", 0, 20)?,
            Field::Width => {
                let want = num("width", 16, 20000)?;
                let natural = Options { zoom: 100, ..self.options.clone() }.size_px(doc).0.max(1);
                self.options.zoom = ((want as f64 / natural as f64) * 100.0).round().clamp(10.0, 800.0) as u32;
            }
            Field::Height => {
                let want = num("height", 16, 20000)?;
                let natural = Options { zoom: 100, ..self.options.clone() }.size_px(doc).1.max(1);
                self.options.zoom = ((want as f64 / natural as f64) * 100.0).round().clamp(10.0, 800.0) as u32;
            }
            _ => {}
        }
        self.editing = None;
        Ok(())
    }
}

fn yes(b: bool) -> String {
    if b { "yes".into() } else { "no".into() }
}

/// A tab's name as a file name: lower-case, spaces to dashes, nothing a shell would mind.
fn slug(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "diagram".into() } else { s }
}

pub const WIDTH: u16 = 84;
pub const HEIGHT: u16 = Field::ALL.len() as u16 + 6;

/// The buttons: what each says, what it is, and whether it is the one that goes ahead.
const BUTTONS: [(&str, Hit, bool); 2] = [(" Export ", Hit::Go, true), (" Cancel ", Hit::Cancel, false)];

pub struct Dialog<'a> {
    pub state: &'a State,
    pub doc: &'a Document,
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        let title = match &s.portfolio {
            Some((folder, n)) => format!("export portfolio — {}: {n} diagram{}", crate::portfolio::name(folder), if *n == 1 { "" } else { "s" }),
            None => format!("export — {}", s.options.format.tagline()),
        };
        let inner = chrome::panel(buf, area, &title, theme::t().green);
        let hint = match s.editing.is_some() {
            true => " type, then esc or enter to leave the field",
            false => " click a row to change it   j/k field   i type   h/l cycle   enter export   esc",
        };
        let body = chrome::hint(buf, inner, hint);
        let mut lines: Vec<Line> = vec![Line::raw("")];
        let mut drawn = Vec::new();
        let mut typed_at = None;
        for (i, f) in Field::ALL.iter().enumerate() {
            if body.y + 1 + (i as u16) < body.bottom() {
                drawn.push((Rect { x: body.x, y: body.y + 1 + i as u16, width: body.width, height: 1 }, Hit::Row(i)));
            }
            let on = i == s.sel;
            // A portfolio is written into a folder, where a tab is written to a file.
            let (label, unit) = match (*f, s.portfolio.is_some()) {
                (Field::File, true) => ("folder", "blank: ~/shapes"),
                _ => (f.name(), f.unit()),
            };
            let name = format!("{}{:<12}", chrome::marker(on), label);
            let (value, vs) = match (&s.editing, on) {
                // Painted by its field after the rows are drawn.
                (Some(_), true) => {
                    typed_at = Some(body.y + 1 + i as u16);
                    (String::new(), Style::new().fg(theme::t().green).bold())
                }
                _ => (s.value(*f, self.doc), if on { Style::new().fg(theme::t().ink).bold() } else { Style::new().fg(theme::t().muted) }),
            };
            let ns = if on { Style::new().fg(theme::t().inverse).bg(theme::t().green).bold() } else { Style::new().fg(theme::t().green) };
            let room = (body.width as usize).saturating_sub(13 + 2 + 28);
            let value: String = chrome::fit_end(&value, room);
            let pad = room.saturating_sub(value.chars().count());
            lines.push(Line::from(vec![
                Span::styled(name, ns),
                Span::raw("  "),
                Span::styled(value, vs),
                Span::raw(" ".repeat(pad)),
                Span::styled(format!("  {unit}"), Style::new().fg(theme::t().dim)),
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
        // What is being typed, in its row, with the cursor where it is.
        if let (Some(y), Some(field)) = (typed_at, &s.editing) {
            field.paint(buf, body.x + 13 + 2, y, (body.width as usize).saturating_sub(13 + 2 + 28), Style::new().fg(theme::t().green).bold());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::ShapeKind;

    fn doc() -> Document {
        let mut d = Document::default();
        d.add(ShapeKind::Box, "a", 0.0, 0.0);
        d.add(ShapeKind::Box, "b", 40.0, 0.0);
        d
    }

    #[test]
    fn the_file_follows_the_tab_and_the_format_until_typed_by_hand() {
        let mut s = State::new("Claims Flow", true, std::path::Path::new(""));
        assert_eq!(s.file, PathBuf::from("claims-flow.png"));
        s.cycle(1);
        assert_eq!((s.options.format, s.file.clone()), (Format::Svg, PathBuf::from("claims-flow.svg")));
        s.sel = 1;
        s.step_in(&doc());
        s.commit("out/picture.pdf", &doc()).unwrap();
        assert_eq!(s.options.format, Format::Pdf, "a typed extension picks the format");
        s.sel = 0;
        s.cycle(1);
        assert_eq!(s.options.format, Format::Xml);
        assert_eq!(s.file, PathBuf::from("out/picture.drawio"), "the extension follows the format when it was the old format's");
    }

    #[test]
    fn width_and_height_set_the_zoom_that_gives_them() {
        let mut s = State::new("t", false, std::path::Path::new(""));
        let d = doc();
        let (w, _) = s.options.size_px(&d);
        s.sel = 3;
        s.commit(&(w * 2).to_string(), &d).unwrap();
        assert_eq!(s.options.zoom, 400);
        assert_eq!(s.value(Field::Width, &d), (w * 2).to_string());
        assert!(s.commit("abc", &d).unwrap_err().contains("whole number"));
        s.sel = 2;
        assert!(s.commit("5", &d).unwrap_err().contains("10 to 800"));
    }
}
