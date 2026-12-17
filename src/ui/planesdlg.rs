//! The planes exporter — `gx`, or the button on the layers' legend.
//!
//! The planes are the tab's layers stood one over another, and a picture of all five is
//! often more than is wanted: the question is usually about two or three of them. This is
//! where they are chosen. A tick a layer, top of the stack first, as the legend has them;
//! under them how the picture is written — its format, the folder it goes in and its name —
//! and a line that says what choosing has done: how many planes, and how many things are
//! still joined by way of a layer left out. Those are not lost with the layer: they are
//! drawn dashed, each saying what it is linked through (`planes::Stack::only`).
//!
//! Where it goes is picked, not typed: the folder row opens the folder walk every open
//! dialog here has (`browse::Folder`), in the dialog's own place — into a folder, up out of
//! one, and "here" for the one being looked at; a picture already there can be picked to be
//! written over, which takes its name and its format too.
//!
//! It only chooses. `p` asks for a look and `enter` for the file, and the app makes either
//! from the same stack, by the path `:planes` takes — so what is seen in the preview is
//! what is written.
//!
//! The buttons answer the hand on them: lit under the pointer, pushed in while the button
//! of the mouse is down on one, and done when it comes up there — so a press can be
//! thought better of by sliding off before letting go, as on any button.

use super::{browse, chrome, theme};
use crate::ontology::Layer;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use std::path::PathBuf;

/// The formats a picture of the planes is written in, by the ending that names each.
pub const FORMATS: [&str; 4] = ["png", "svg", "pdf", "html"];

pub const WIDTH: u16 = 60;

/// Whether a file's name is a picture this dialog could have written: brought to the front
/// of the folder walk, and what picking a file there writes over.
fn picture(name: &str) -> bool {
    FORMATS.iter().any(|f| name.to_ascii_lowercase().ends_with(&format!(".{f}")))
}

/// What a row of the dialog is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    /// One of the tab's layers, by its place in `State.layers`.
    Layer(usize),
    Format,
    Folder,
    File,
}

/// What a click, or a key, asks of the app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Nothing,
    Close,
    /// Render what is chosen to a scratch file and open it.
    Preview,
    /// Write what is chosen to the file named.
    Export,
}

/// Something a click lands on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(Row),
    Preview,
    Export,
    /// A row of the folder walk, by its place among the entries.
    Entry(usize),
    /// The walk's two buttons: take the folder being looked at, or leave it as it was.
    Here,
    Back,
}

impl Hit {
    /// Whether it is a button: lit under the pointer, pushed in while pressed, and done
    /// when the mouse's button comes up on it. Everything else answers the press.
    pub fn is_button(self) -> bool {
        matches!(self, Hit::Preview | Hit::Export | Hit::Here | Hit::Back)
    }
}

pub struct State {
    /// The tab's layers, top of the stack first, each with how many shapes are drawn on it
    /// and whether its plane is in the picture.
    pub layers: Vec<(Layer, usize, bool)>,
    pub sel: usize,
    pub format: usize,
    /// The folder the file is written in.
    pub folder: PathBuf,
    /// The file's name without its ending: the format gives that.
    pub name: super::input::Input,
    /// The name is being typed: letters go into it.
    pub typing: bool,
    /// The folder is being picked: the walk, in the dialog's place, until it is.
    pub picking: Option<browse::Folder>,
    /// The button the mouse's button went down on, until it comes up.
    pub pressed: Option<Hit>,
    /// Where each thing a click takes was drawn — written by the draw, read by a click.
    pub drawn: std::cell::RefCell<Vec<(Rect, Hit)>>,
    pub area: std::cell::Cell<Option<Rect>>,
}

impl State {
    /// `layers` as the tab has them — data first — with how many shapes are on each. Every
    /// layer with something drawn on it starts ticked: an empty plane says nothing.
    pub fn new(layers: &[(Layer, usize)], folder: PathBuf, name: String) -> State {
        let any = layers.iter().any(|(_, n)| *n > 0);
        let layers = layers.iter().rev().map(|(l, n)| (*l, *n, *n > 0 || !any)).collect();
        State { layers, sel: 0, format: 0, folder, name: name.into(), typing: false, picking: None, pressed: None, drawn: Default::default(), area: Default::default() }
    }

    pub fn rows(&self) -> Vec<Row> {
        (0..self.layers.len()).map(Row::Layer).chain([Row::Format, Row::Folder, Row::File]).collect()
    }

    /// The layers whose planes are in the picture.
    pub fn chosen(&self) -> Vec<Layer> {
        self.layers.iter().filter(|(_, _, on)| *on).map(|(l, ..)| *l).collect()
    }

    /// The file's name: what was typed, and the ending its format gives.
    pub fn file(&self) -> String {
        format!("{}.{}", self.name.trim(), FORMATS[self.format])
    }

    /// The whole of where the picture is written.
    pub fn path(&self) -> PathBuf {
        self.folder.join(crate::workbench::sanitize(&self.file()))
    }

    fn toggle(&mut self, at: usize) {
        if let Some((_, _, on)) = self.layers.get_mut(at) {
            *on = !*on;
        }
    }

    fn cycle(&mut self, forward: bool) {
        let n = FORMATS.len();
        self.format = if forward { (self.format + 1) % n } else { (self.format + n - 1) % n };
    }

    /// Open the folder walk, on the folder the file is going in now.
    fn pick(&mut self) {
        self.picking = Some(browse::Folder::at(self.folder.clone(), picture));
    }

    /// Take the folder the walk is looking at.
    fn take_here(&mut self) {
        if let Some(walk) = self.picking.take() {
            self.folder = walk.dir;
        }
    }

    /// A picture picked in the walk is the file to write over: its folder, its name and —
    /// by its ending — its format.
    fn take_file(&mut self, file: PathBuf) {
        let ending = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
        if let (Some(at), Some(stem), Some(dir)) = (ending.and_then(|e| FORMATS.iter().position(|f| *f == e)), file.file_stem(), file.parent()) {
            self.format = at;
            self.name = stem.to_string_lossy().to_string().into();
            self.folder = dir.to_path_buf();
            self.picking = None;
        }
    }

    pub fn key(&mut self, k: crossterm::event::KeyEvent) -> Outcome {
        use crossterm::event::KeyCode;
        if let Some(walk) = &mut self.picking {
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') => self.picking = None,
                KeyCode::Char(' ') | KeyCode::Char('c') => self.take_here(),
                _ => {
                    if let Some(file) = walk.key(k) {
                        self.take_file(file);
                    }
                }
            }
            return Outcome::Nothing;
        }
        if self.typing {
            match k.code {
                // The arrows along the name, home, end and delete are its cursor's.
                _ if self.name.key(k) => {}
                KeyCode::Esc | KeyCode::Enter => self.typing = false,
                KeyCode::Backspace => {
                    self.name.pop();
                }
                KeyCode::Char(c) => self.name.push(c),
                _ => {}
            }
            return Outcome::Nothing;
        }
        let rows = self.rows();
        let n = rows.len();
        match (k.code, rows[self.sel.min(n - 1)]) {
            (KeyCode::Esc | KeyCode::Char('q'), _) => return Outcome::Close,
            (KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab, _) => self.sel = (self.sel + 1) % n,
            (KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab, _) => self.sel = (self.sel + n - 1) % n,
            (KeyCode::Char(' '), Row::Layer(at)) => self.toggle(at),
            (KeyCode::Char('a'), _) => {
                // All of them — or, when all are in, none.
                let all = self.layers.iter().all(|(_, _, on)| *on);
                for (_, _, on) in &mut self.layers {
                    *on = !all;
                }
            }
            (KeyCode::Char('h') | KeyCode::Left, Row::Format) => self.cycle(false),
            (KeyCode::Char('l') | KeyCode::Right | KeyCode::Char(' '), Row::Format) => self.cycle(true),
            (KeyCode::Char('i') | KeyCode::Char(' ') | KeyCode::Char('l') | KeyCode::Right, Row::Folder) => self.pick(),
            (KeyCode::Char('i') | KeyCode::Char(' '), Row::File) => self.typing = true,
            (KeyCode::Char('p'), _) => return Outcome::Preview,
            (KeyCode::Enter | KeyCode::Char('e'), _) => return Outcome::Export,
            _ => {}
        }
        Outcome::Nothing
    }

    /// The wheel: the folder walk's list, while it is up.
    pub fn wheel(&mut self, down: bool) {
        if let Some(walk) = &mut self.picking {
            walk.scroll(down);
        }
    }

    /// The mouse's button going down at a screen cell. On a button of the dialog's it is
    /// only held — pushed in, and done when it comes up there ([`State::release`]). On
    /// anything else it is the click: a layer is ticked, the format turned, the folder
    /// walk opened, the name's typing begun; in the walk, a row is stood on and entered.
    pub fn press(&mut self, col: u16, row: u16) -> Outcome {
        let Some((_, hit)) = self.hovered(col, row) else {
            return if self.contains(col, row) { Outcome::Nothing } else { Outcome::Close };
        };
        self.typing = false;
        match hit {
            h if h.is_button() => self.pressed = Some(h),
            Hit::Row(r) => {
                self.sel = self.rows().iter().position(|o| *o == r).unwrap_or(self.sel);
                match r {
                    Row::Layer(at) => self.toggle(at),
                    Row::Format => self.cycle(true),
                    Row::Folder => self.pick(),
                    Row::File => self.typing = true,
                }
            }
            Hit::Entry(i) => {
                if let Some(walk) = &mut self.picking {
                    walk.sel = i;
                    let enter = crossterm::event::KeyEvent::new(crossterm::event::KeyCode::Enter, crossterm::event::KeyModifiers::NONE);
                    if let Some(file) = walk.key(enter) {
                        self.take_file(file);
                    }
                }
            }
            _ => {}
        }
        Outcome::Nothing
    }

    /// The mouse's button coming up: the button it went down on is done, if it came up on
    /// that button — and let go either way.
    pub fn release(&mut self, col: u16, row: u16) -> Outcome {
        let Some(pressed) = self.pressed.take() else { return Outcome::Nothing };
        if self.hovered(col, row).map(|(_, h)| h) != Some(pressed) {
            return Outcome::Nothing;
        }
        match pressed {
            Hit::Preview => Outcome::Preview,
            Hit::Export => Outcome::Export,
            Hit::Here => {
                self.take_here();
                Outcome::Nothing
            }
            Hit::Back => {
                self.picking = None;
                Outcome::Nothing
            }
            _ => Outcome::Nothing,
        }
    }

    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, Hit)> {
        self.drawn.borrow().iter().copied().find(|(r, _)| col >= r.x && col < r.right() && row >= r.y && row < r.bottom())
    }

    pub fn contains(&self, col: u16, row: u16) -> bool {
        self.area.get().is_some_and(|a| col >= a.x && col < a.right() && row >= a.y && row < a.bottom())
    }
}

/// How tall the dialog is: its title, a row a layer, the three fields, what it comes to,
/// the buttons and the keys, with a line of air between the parts.
pub fn height(state: &State) -> u16 {
    state.layers.len() as u16 + 11
}

pub struct Dialog<'a> {
    pub state: &'a State,
    /// How many things are joined by way of a layer left out, as the planes chosen stand.
    pub linked: usize,
    /// Where the pointer is, for the buttons to answer it.
    pub pointer: Option<(u16, u16)>,
}

impl Dialog<'_> {
    /// A button, as the hand on it has it: lit under the pointer, pushed in — its colours
    /// turned inside out — while the mouse's button is down on it, and itself otherwise.
    fn button(&self, text: &str, at: Rect, hit: Hit) -> Span<'static> {
        let over = self.pointer.is_some_and(|(col, row)| col >= at.x && col < at.right() && row == at.y);
        let accent = theme::t().structure;
        let style = match (self.state.pressed == Some(hit), over) {
            // Held, and still on it: pushed in. Held and slid off, it is let up again, as
            // a button that will not fire looks.
            (true, true) => Style::new().fg(accent).bg(theme::t().inverse).bold(),
            (false, true) => Style::new().fg(theme::t().inverse).bg(theme::t().bright).bold(),
            _ => Style::new().fg(theme::t().inverse).bg(accent).bold(),
        };
        Span::styled(text.to_string(), style)
    }

    /// A row of buttons along `y`, each where a click finds it.
    fn buttons(&self, y: u16, x0: u16, list: &[(&str, Hit)], drawn: &mut Vec<(Rect, Hit)>, on_screen: bool) -> Line<'static> {
        let mut spans = vec![Span::raw("  ")];
        let mut x = x0 + 2;
        for (i, (text, hit)) in list.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw("   "));
                x += 3;
            }
            let at = Rect { x, y, width: text.chars().count() as u16, height: 1 };
            spans.push(self.button(text, at, *hit));
            if on_screen {
                drawn.push((at, *hit));
            }
            x += at.width;
        }
        Line::from(spans)
    }
}

impl Widget for Dialog<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.state;
        s.area.set(Some(area));
        let mut drawn = Vec::new();
        // The folder walk, in the dialog's place: where the picture goes is picked.
        if let Some(walk) = &s.picking {
            let inner = chrome::panel(buf, area, "export planes — where to write it", theme::t().structure);
            let body = chrome::hint(buf, inner, " j/k move  enter into  h up  space here  esc back");
            let list = Rect { height: body.height.saturating_sub(2), ..body };
            drawn.extend(walk.draw(list, buf, true).into_iter().map(|(r, i)| (r, Hit::Entry(i))));
            let y = body.bottom().saturating_sub(1);
            let line = self.buttons(y, body.x, &[(" ␣  Here ", Hit::Here), (" esc  Back ", Hit::Back)], &mut drawn, y >= body.y);
            buf.set_line(body.x, y, &line, body.width);
            *s.drawn.borrow_mut() = drawn;
            return;
        }
        let inner = chrome::panel(buf, area, "export planes — tick the layers to include", theme::t().structure);
        let body = chrome::hint(buf, inner, if s.typing { " type the name — enter or esc when done" } else { " space tick  a all  h/l format  i edit  p look  enter export" });
        let rows = s.rows();
        let on_row = |r: Row| rows.get(s.sel) == Some(&r);
        let picked = Style::new().fg(theme::t().inverse).bg(theme::t().structure).bold();
        let mut lines: Vec<Line> = vec![Line::raw("")];
        // The row the line just written is on, for a click to find it — if it is on screen.
        let place = |drawn: &mut Vec<(Rect, Hit)>, written: usize, hit: Hit| {
            let y = body.y + written as u16 - 1;
            if y < body.bottom() {
                drawn.push((Rect { x: body.x, y, width: body.width, height: 1 }, hit));
            }
        };
        // The layers, as the legend stacks them: a tick, the name in its own colour, and
        // how much is drawn there.
        for (at, (layer, n, on)) in s.layers.iter().enumerate() {
            let here = on_row(Row::Layer(at));
            let tick = if *on { "[x]" } else { "[ ]" };
            let count = match n {
                0 => "nothing drawn".to_string(),
                1 => "1 shape".to_string(),
                n => format!("{n} shapes"),
            };
            let name_style = if here {
                picked
            } else if *on {
                Style::new().fg(theme::layer_color(*layer)).bold()
            } else {
                Style::new().fg(theme::t().dim)
            };
            lines.push(Line::from(vec![
                Span::styled(format!(" {}{tick} {:<16}", chrome::marker(here), layer.name()), name_style),
                Span::styled(format!("  {count}"), Style::new().fg(theme::t().dim)),
            ]));
            place(&mut drawn, lines.len(), Hit::Row(Row::Layer(at)));
        }
        lines.push(Line::raw(""));
        let field = |here: bool, name: &str, value: String| {
            Line::from(vec![
                Span::styled(format!(" {}{name:<8}", chrome::marker(here)), if here { picked } else { Style::new().fg(theme::t().muted) }),
                Span::styled(format!(" {value}"), Style::new().fg(theme::t().ink)),
            ])
        };
        lines.push(field(on_row(Row::Format), "format", FORMATS.iter().enumerate().map(|(i, f)| if i == s.format { format!("‹{f}›") } else { format!(" {f} ") }).collect::<Vec<_>>().join(" ")));
        place(&mut drawn, lines.len(), Hit::Row(Row::Format));
        // The folder by its end, which is what tells one from another, and a mark that it
        // opens something.
        let room = (body.width as usize).saturating_sub(15);
        lines.push(field(on_row(Row::Folder), "folder", format!("{} ▸", browse::fit(&s.folder.display().to_string(), room))));
        place(&mut drawn, lines.len(), Hit::Row(Row::Folder));
        // While it is typed: the name, a cell for its cursor, and the ending — the name
        // painted over the row below, the cursor in it.
        let typed = s.typing.then(|| (format!(" {}{:<8} ", chrome::marker(true), "file").chars().count(), lines.len()));
        lines.push(field(on_row(Row::File), "file", if s.typing { format!("{} .{}", s.name, FORMATS[s.format]) } else { s.file() }));
        place(&mut drawn, lines.len(), Hit::Row(Row::File));
        lines.push(Line::raw(""));
        // What choosing has come to.
        let chosen = s.chosen().len();
        let says = match (chosen, self.linked) {
            (0, _) => (" no layer is ticked — tick one to have a picture".to_string(), theme::t().red),
            (n, 0) => (format!(" {n} plane{} — nothing joined through a hidden layer", if n == 1 { "" } else { "s" }), theme::t().muted),
            (n, l) => (format!(" {n} plane{} — {l} link{} kept through hidden layers, dashed", if n == 1 { "" } else { "s" }, if l == 1 { "" } else { "s" }), theme::t().yellow),
        };
        lines.push(Line::styled(says.0, Style::new().fg(says.1)));
        lines.push(Line::raw(""));
        // The two things to do with it, as buttons for a hand on the mouse.
        let y = body.y + lines.len() as u16;
        lines.push(self.buttons(y, body.x, &[(" p  Preview ", Hit::Preview), (" ⏎  Export ", Hit::Export)], &mut drawn, y < body.bottom()));
        Paragraph::new(lines).render(body, buf);
        if let Some((at, row)) = typed {
            s.name.over(buf, (body.x, body.y + row as u16), at, (body.right(), body.bottom()));
        }
        *s.drawn.borrow_mut() = drawn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{backend::TestBackend, Terminal};

    const FIVE: [(Layer, usize); 5] = [(Layer::Data, 3), (Layer::Infrastructure, 1), (Layer::Ontology, 4), (Layer::Application, 0), (Layer::Business, 0)];

    fn fresh() -> State {
        State::new(&FIVE, PathBuf::from("/team/arch"), "shop".into())
    }

    fn key(s: &mut State, code: KeyCode) -> Outcome {
        s.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn frame(s: &State, linked: usize, pointer: Option<(u16, u16)>) -> Buffer {
        let mut term = Terminal::new(TestBackend::new(70, 24)).unwrap();
        term.draw(|f| f.render_widget(Dialog { state: s, linked, pointer }, chrome::centered(f.area(), WIDTH, height(s)))).unwrap();
        term.backend().buffer().clone()
    }

    fn draw(s: &State, linked: usize) -> Vec<String> {
        let buf = frame(s, linked, None);
        (0..24).map(|y| (0..70).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect()
    }

    /// The cell a word starts at on a row, counted in cells.
    fn col(rows: &[String], row: usize, word: &str) -> u16 {
        rows[row].find(word).map(|b| rows[row][..b].chars().count()).unwrap() as u16
    }

    /// A click: the button down and up in one place.
    fn click(s: &mut State, col: u16, row: u16) -> Outcome {
        match s.press(col, row) {
            Outcome::Nothing => s.release(col, row),
            other => other,
        }
    }

    #[test]
    fn it_opens_on_the_layers_that_have_something_drawn_top_of_the_stack_first() {
        let s = fresh();
        assert_eq!(s.layers.iter().map(|(l, ..)| *l).collect::<Vec<_>>(), [Layer::Business, Layer::Application, Layer::Ontology, Layer::Infrastructure, Layer::Data]);
        assert_eq!(s.chosen(), [Layer::Ontology, Layer::Infrastructure, Layer::Data], "an empty plane says nothing, and is left out to start with");
        assert_eq!((s.file(), s.path()), ("shop.png".to_string(), PathBuf::from("/team/arch/shop.png")));
        // With nothing drawn anywhere there is nothing to prefer: all of them.
        assert_eq!(State::new(&[(Layer::Data, 0), (Layer::Ontology, 0)], PathBuf::from("/x"), "x".into()).chosen().len(), 2);
    }

    #[test]
    fn the_keys_tick_layers_turn_the_format_type_the_name_and_ask_for_a_look_or_the_file() {
        let mut s = fresh();
        // Down to the infrastructure and off with it: the ontology and the data are left.
        for _ in 0..3 {
            key(&mut s, KeyCode::Char('j'));
        }
        assert_eq!(key(&mut s, KeyCode::Char(' ')), Outcome::Nothing);
        assert_eq!(s.chosen(), [Layer::Ontology, Layer::Data]);
        // `a` is all of them, and again none.
        key(&mut s, KeyCode::Char('a'));
        assert_eq!(s.chosen().len(), 5);
        key(&mut s, KeyCode::Char('a'));
        assert!(s.chosen().is_empty());
        key(&mut s, KeyCode::Char(' '));
        // The format, two rows on; then, past the folder, the name, typed.
        key(&mut s, KeyCode::Char('j'));
        key(&mut s, KeyCode::Char('j'));
        key(&mut s, KeyCode::Char('l'));
        assert_eq!(s.file(), "shop.svg");
        key(&mut s, KeyCode::Char('h'));
        key(&mut s, KeyCode::Char('h'));
        assert_eq!(s.file(), "shop.html", "it comes round");
        key(&mut s, KeyCode::Char('j'));
        key(&mut s, KeyCode::Char('j'));
        key(&mut s, KeyCode::Char('i'));
        for c in "-2".chars() {
            key(&mut s, KeyCode::Char(c));
        }
        assert_eq!(key(&mut s, KeyCode::Char('p')), Outcome::Nothing, "a letter is a letter while the name is typed");
        key(&mut s, KeyCode::Backspace);
        assert_eq!(key(&mut s, KeyCode::Enter), Outcome::Nothing, "enter ends the typing, and does not export");
        assert_eq!(s.file(), "shop-2.html");
        assert_eq!((key(&mut s, KeyCode::Char('p')), key(&mut s, KeyCode::Enter), key(&mut s, KeyCode::Esc)), (Outcome::Preview, Outcome::Export, Outcome::Close));
    }

    #[test]
    fn it_says_what_choosing_has_come_to_and_a_click_does_what_the_keys_do() {
        let mut s = fresh();
        let rows = draw(&s, 0);
        assert!(rows.iter().any(|l| l.contains("[x] ontology") && l.contains("4 shapes")), "{rows:#?}");
        assert!(rows.iter().any(|l| l.contains("[ ] business") && l.contains("nothing drawn")));
        assert!(rows.iter().any(|l| l.contains("3 planes — nothing joined through a hidden layer")));
        assert!(rows.iter().any(|l| l.contains("folder") && l.contains("/team/arch ▸")) && rows.iter().any(|l| l.contains("shop.png")));
        // A click on a layer's row ticks it; what is kept through it is said.
        let infra = rows.iter().position(|l| l.contains("infrastructure")).unwrap() as u16;
        assert_eq!(click(&mut s, 20, infra), Outcome::Nothing);
        assert_eq!(s.chosen(), [Layer::Ontology, Layer::Data]);
        let rows = draw(&s, 2);
        assert!(rows.iter().any(|l| l.contains("2 planes — 2 links kept through hidden layers, dashed")), "{rows:#?}");
        // The format turns on a click, and a click off the dialog closes it.
        let format = rows.iter().position(|l| l.contains("format")).unwrap() as u16;
        click(&mut s, 20, format);
        assert_eq!(s.file(), "shop.svg");
        assert_eq!(s.press(0, 0), Outcome::Close);
        // With none ticked it says so, in place of a count.
        key(&mut s, KeyCode::Char('a'));
        key(&mut s, KeyCode::Char('a'));
        assert!(draw(&s, 0).iter().any(|l| l.contains("no layer is ticked")));
    }

    #[test]
    fn a_button_lights_under_the_pointer_is_pushed_in_while_held_and_is_done_when_let_go_on_it() {
        let mut s = fresh();
        let rows = draw(&s, 0);
        let y = rows.iter().position(|l| l.contains("Preview")).unwrap() as u16;
        let (preview, export) = (col(&rows, y as usize, "Preview"), col(&rows, y as usize, "Export"));
        let looks = |s: &State, pointer| {
            let buf = frame(s, 0, pointer);
            ((buf[(preview, y)].fg, buf[(preview, y)].bg), (buf[(export, y)].fg, buf[(export, y)].bg))
        };
        let (idle, lit, pushed) = ((theme::t().inverse, theme::t().structure), (theme::t().inverse, theme::t().bright), (theme::t().structure, theme::t().inverse));
        assert_eq!(looks(&s, None), (idle, idle));
        // Under the pointer: lit — that one, and not the other.
        assert_eq!(looks(&s, Some((preview, y))), (lit, idle));
        // The mouse's button down on it: pushed in, and nothing done yet.
        assert_eq!(s.press(preview, y), Outcome::Nothing);
        assert_eq!(looks(&s, Some((preview, y))), (pushed, idle));
        // Slid off while held, it lets up — and letting go there does nothing.
        assert_eq!(looks(&s, Some((export, y))), (idle, lit), "held, but the pointer is not on it");
        assert_eq!(s.release(export, y), Outcome::Nothing, "thought better of");
        assert_eq!(s.pressed, None);
        // Down and up on it: done.
        s.press(export, y);
        assert_eq!(s.release(export, y), Outcome::Export);
        assert_eq!((s.press(preview, y), s.release(preview, y)), (Outcome::Nothing, Outcome::Preview));
        // A row answers the press itself: it has nothing to be thought better of.
        let data = rows.iter().position(|l| l.contains("[x] data")).unwrap() as u16;
        s.press(20, data);
        assert_eq!((s.chosen(), s.pressed), (vec![Layer::Ontology, Layer::Infrastructure], None));
    }

    #[test]
    fn the_folder_is_picked_by_walking_to_it_and_a_picture_there_can_be_picked_to_write_over() {
        let root = std::env::temp_dir().join(format!("shapes-planesdlg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("exports").join("old")).unwrap();
        std::fs::write(root.join("exports").join("last-week.svg"), "").unwrap();
        std::fs::write(root.join("notes.txt"), "").unwrap();
        let root = root.canonicalize().unwrap();
        let mut s = State::new(&FIVE, root.clone(), "shop".into());
        // The folder row opens the walk, on the folder it has; esc leaves it as it was.
        s.sel = s.rows().iter().position(|r| *r == Row::Folder).unwrap();
        key(&mut s, KeyCode::Char(' '));
        assert_eq!(s.picking.as_ref().map(|w| w.dir.clone()), Some(root.clone()));
        let rows = draw(&s, 0);
        assert!(rows.iter().any(|l| l.contains("where to write it")) && rows.iter().any(|l| l.contains("exports/")) && rows.iter().any(|l| l.contains("Here")), "{rows:#?}");
        assert_eq!(key(&mut s, KeyCode::Esc), Outcome::Nothing, "esc backs out of the walk, not out of the dialog");
        assert_eq!((s.picking.is_none(), s.folder.clone()), (true, root.clone()));
        // Into a folder and "here": that is where it goes now.
        key(&mut s, KeyCode::Char(' '));
        key(&mut s, KeyCode::Char('j'));
        key(&mut s, KeyCode::Enter);
        assert_eq!(s.picking.as_ref().unwrap().dir, root.join("exports"));
        key(&mut s, KeyCode::Char(' '));
        assert_eq!((s.picking.is_none(), s.folder.clone(), s.path()), (true, root.join("exports"), root.join("exports").join("shop.png")));
        // With the mouse: a click on a folder's row goes into it, and Here — down and up
        // on it — takes the folder being looked at.
        s.folder = root.clone();
        let folder_row = draw(&s, 0).iter().position(|l| l.contains("folder")).unwrap() as u16;
        // Drawn as it now stands, so that the row is where the click looks for it.
        draw(&s, 0);
        s.press(20, folder_row);
        let rows = draw(&s, 0);
        let exports = rows.iter().position(|l| l.contains("exports/")).unwrap() as u16;
        s.press(col(&rows, exports as usize, "exports"), exports);
        assert_eq!(s.picking.as_ref().unwrap().dir, root.join("exports"));
        let rows = draw(&s, 0);
        let y = rows.iter().position(|l| l.contains("Here")).unwrap() as u16;
        assert_eq!(click(&mut s, col(&rows, y as usize, "Here"), y), Outcome::Nothing);
        assert_eq!(s.folder, root.join("exports"));
        // A picture already there, picked: its folder, its name and its format are taken.
        s.folder = root.clone();
        // Drawn as it now stands, so that the row is where the click looks for it.
        draw(&s, 0);
        s.press(20, folder_row);
        let rows = draw(&s, 0);
        let exports = rows.iter().position(|l| l.contains("exports/")).unwrap() as u16;
        s.press(col(&rows, exports as usize, "exports"), exports);
        let rows = draw(&s, 0);
        let old = rows.iter().position(|l| l.contains("last-week.svg")).unwrap() as u16;
        s.press(col(&rows, old as usize, "last-week"), old);
        assert_eq!((s.picking.is_none(), s.path()), (true, root.join("exports").join("last-week.svg")));
        // Back, by its button, leaves everything as it was.
        // Drawn as it now stands, so that the row is where the click looks for it.
        draw(&s, 0);
        s.press(20, folder_row);
        let rows = draw(&s, 0);
        let y = rows.iter().position(|l| l.contains("Back")).unwrap() as u16;
        click(&mut s, col(&rows, y as usize, "Back"), y);
        assert_eq!((s.picking.is_none(), s.folder.clone()), (true, root.join("exports")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
