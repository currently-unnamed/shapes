//! The legend — the architecture's layers, bottom right of the diagram; `gk` folds it.
//!
//! An architecture tab is one model seen five ways, and two things have to be on screen for
//! that to be usable: which of the five you are looking at, and what the others are. They
//! were in the header once, and the header was too full to be read — a file name, the tabs,
//! five layers and the counts on one line. So they are here instead, the way a map keeps
//! its key in a corner: a small stack of the layers, business on top and data at the
//! bottom, each a bar of its own colour — which is also what the colours on the diagram
//! mean. The one on screen is at full strength with a marker either side; the others are
//! there, quieter. The number beside a layer is how many shapes are drawn on it, so the
//! stack also says how much of the model exists.
//!
//! It sits over the diagram, so it folds: collapsed it is one chip naming the layer on
//! screen — the answer to "where am I" never leaves — and `gk`, or a click on it, opens it
//! again. A click on a layer's bar turns to that layer.

use super::{chrome, theme};
use crate::ontology::Layer;
use ratatui::prelude::*;

/// Wide enough for the longest name, centred in its bar, with a marker either side and a
/// count after it.
pub const WIDTH: u16 = 26;

/// Its title — the words the user's own sketch of it used.
pub const TITLE: &str = "Architecture Layers";

pub struct Legend<'a> {
    /// The tab's layers in their own order — data first — each with how many shapes are
    /// drawn on it.
    pub layers: &'a [(Layer, usize)],
    /// Which of them is on screen.
    pub showing: usize,
    pub open: bool,
    /// The tab is a frame: all five are on screen at once, on the one diagram. The legend
    /// is then only the key to the colours — every bar at full strength, none marked, none
    /// to turn to, and no planes to export — and the number is how many shapes of that
    /// layer the frame has.
    pub frame: bool,
}

/// What a click on the legend means.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// Fold it, or open it.
    Toggle,
    /// Turn to this layer — an index into the tab's layers.
    Layer(usize),
    /// Open the planes exporter: choose layers, and have a picture of them stood together.
    Export,
}

/// The legend's button, under the layers: what it opens is about the stack it is under.
pub const EXPORT: &str = "export planes…";

impl Legend<'_> {
    /// Where it goes: the bottom-right corner of `body`, a cell in from the edges. `None`
    /// when there is nothing to show — a freeform tab has no layers — or no room.
    pub fn area(&self, body: Rect) -> Option<Rect> {
        if self.layers.len() < 2 {
            return None;
        }
        // Open, it needs its title, a bar a layer, its button and a line of keys; on a
        // terminal too small for that it is the chip, which fits anywhere.
        let full = self.layers.len() as u16 + if self.frame { 2 } else { 3 };
        let (w, h) = match self.open && body.height >= full + 4 && body.width >= WIDTH + 12 {
            true => (WIDTH, full),
            false => (self.chip().chars().count() as u16, 1),
        };
        (body.width > w + 1 && body.height > h).then(|| Rect { x: body.right() - w - 1, y: body.bottom() - h, width: w, height: h })
    }

    /// The legend folded: the layer on screen, and nothing else.
    fn chip(&self) -> String {
        match self.frame {
            true => " ▸ frame ".into(),
            false => format!(" ▸ {} ", self.layers.get(self.showing).map_or("", |(l, _)| l.name())),
        }
    }

    /// What a click at a screen cell means, given where the legend was drawn.
    pub fn hit(&self, area: Rect, col: u16, row: u16) -> Option<Hit> {
        if col < area.x || col >= area.right() || row < area.y || row >= area.bottom() {
            return None;
        }
        // The chip, the title and the line of keys all fold or unfold; a bar is its layer,
        // and the row under the bars is the button.
        let n = self.layers.len() as u16;
        if self.frame {
            return Some(Hit::Toggle);
        }
        match row - area.y {
            r if area.height > 1 && r >= 1 && r <= n => Some(Hit::Layer((n - r) as usize)),
            r if area.height > 1 && r == n + 1 => Some(Hit::Export),
            _ => Some(Hit::Toggle),
        }
    }
}

impl Legend<'_> {
    /// Draw it into `area` — the one [`Legend::area`] gave, which is also what a click is
    /// later measured against. `pointer` is where the pointer is resting, when a click there
    /// would be the legend's: what the click would take is shown, by asking [`Legend::hit`]
    /// what that is — the same answer the click gets.
    ///
    /// A dialog's rows sit on the panel's ground and are tinted there (`chrome::hover`). The
    /// legend's are colour already — a bar is its layer's, the title and the chip an
    /// accent — so each answers in its own terms: a bar comes up toward its full colour,
    /// short of the one on screen, and the title and the chip, which fold and unfold it,
    /// turn inside out.
    pub fn draw(&self, area: Rect, buf: &mut Buffer, pointer: Option<(u16, u16)>) {
        let colour_of = |l: Layer| theme::layer_color(l);
        let over = pointer.and_then(|(col, row)| self.hit(area, col, row).map(|h| (h, row)));
        if area.height == 1 {
            let Some((layer, _)) = self.layers.get(self.showing) else { return };
            // A frame is on no one layer: its chip is in the legend's own colour.
            let colour = if self.frame { theme::t().structure } else { colour_of(*layer) };
            let style = match over {
                Some(_) => Style::new().fg(colour).bg(theme::t().inverse).bold(),
                None => Style::new().fg(theme::t().inverse).bg(colour).bold(),
            };
            buf.set_stringn(area.x, area.y, self.chip(), area.width as usize, style);
            return;
        }
        let inner = chrome::panel(buf, area, TITLE, theme::t().structure);
        if let Some((Hit::Toggle, row)) = over
            && row == area.y
        {
            buf.set_style(Rect { height: 1, ..area }, Style::new().fg(theme::t().structure).bg(theme::t().inverse));
        }
        let panel = theme::t().panel;
        // Business on top, data at the bottom: the way a stack is read.
        for (row, (i, (layer, drawn))) in self.layers.iter().enumerate().rev().enumerate() {
            let y = inner.y + row as u16;
            if y >= area.bottom() {
                break;
            }
            let on = self.frame || i == self.showing;
            let pointed = over.is_some_and(|(h, _)| h == Hit::Layer(i));
            // The row's own ground: the tint, under the pointer.
            let ground = if pointed { theme::t().hover } else { panel };
            // The bar: the layer's name centred on its colour. The one on screen is the
            // colour itself; the rest are faded toward the panel, so the stack is still a
            // key to the colours but only one of them shouts.
            let bar_w = inner.width.saturating_sub(5) as usize;
            let bg = if on { colour_of(*layer) } else { theme::fade(colour_of(*layer), if pointed { 75 } else { 45 }, panel) };
            let style = Style::new().fg(theme::t().inverse).bg(bg);
            let name = format!("{:^bar_w$}", layer.name());
            let (left, right) = if on && !self.frame { ("▸", "◂") } else { (" ", " ") };
            let marker = Style::new().fg(theme::t().bright).bg(ground).bold();
            buf.set_string(inner.x, y, left, marker);
            buf.set_stringn(inner.x + 1, y, name, bar_w, if on { style.bold() } else { style });
            buf.set_string(inner.x + 1 + bar_w as u16, y, right, marker);
            // How much is drawn there; nothing, said by saying nothing.
            if pointed {
                buf.set_style(Rect { x: area.x, y, width: 1, height: 1 }, Style::new().bg(ground));
                buf.set_style(Rect { x: inner.x + 2 + bar_w as u16, y, width: area.right().saturating_sub(inner.x + 2 + bar_w as u16), height: 1 }, Style::new().bg(ground));
            }
            if *drawn > 0 {
                let count = format!("{:>3}", (*drawn).min(999));
                buf.set_stringn(inner.x + 2 + bar_w as u16, y, count, 3, Style::new().fg(theme::t().muted).bg(ground));
            }
        }
        // The button, under the stack it is about: the planes of the layers chosen, as a
        // picture. Inside out under the pointer, as the title is.
        if !self.frame {
            let y = area.bottom() - 2;
            let pointed = over.is_some_and(|(h, _)| h == Hit::Export);
            let style = match pointed {
                true => Style::new().fg(theme::t().structure).bg(theme::t().inverse).bold(),
                false => Style::new().fg(theme::t().inverse).bg(theme::t().structure).bold(),
            };
            buf.set_stringn(area.x, y, format!("{:^w$}", EXPORT, w = area.width as usize), area.width as usize, style);
        }
        let keys = if self.frame { " gk fold" } else { " gl next  gk fold  gx ↑" };
        let ground = if over.is_some_and(|(h, row)| h == Hit::Toggle && row == area.bottom() - 1) { theme::t().hover } else { panel };
        buf.set_stringn(area.x, area.bottom() - 1, format!("{keys:<w$}", w = area.width as usize), area.width as usize, Style::new().fg(theme::t().dim).bg(ground));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    const FIVE: [(Layer, usize); 5] = [(Layer::Data, 2), (Layer::Infrastructure, 0), (Layer::Ontology, 0), (Layer::Application, 7), (Layer::Business, 0)];

    fn drawn(l: &Legend, w: u16, h: u16) -> (Vec<String>, Buffer) {
        pointed(l, w, h, None)
    }

    fn pointed(l: &Legend, w: u16, h: u16, pointer: Option<(u16, u16)>) -> (Vec<String>, Buffer) {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| {
            if let Some(area) = l.area(f.area()) {
                l.draw(area, f.buffer_mut(), pointer);
            }
        })
        .unwrap();
        let buf = term.backend().buffer().clone();
        let rows = (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect();
        (rows, buf)
    }

    #[test]
    fn open_it_is_a_stack_of_the_layers_business_on_top_with_the_one_on_screen_marked() {
        let l = Legend { layers: &FIVE, showing: 3, open: true, frame: false };
        let (rows, buf) = drawn(&l, 80, 24);
        let area = l.area(Rect::new(0, 0, 80, 24)).unwrap();
        assert_eq!((area.right(), area.bottom()), (79, 24), "bottom right, a cell in from the edge");
        // The last twenty-seven cells of each row — cells, not bytes: a marker is three.
        let tails: Vec<String> = rows[area.y as usize..].iter().map(|r| r.chars().skip(80 - 27).collect::<String>()).collect();
        let stack: Vec<&str> = tails.iter().map(|r| r.trim()).collect();
        assert!(stack[0].starts_with(TITLE), "{stack:?}");
        let names: Vec<&str> = stack[1..6].iter().map(|r| r.trim_matches(|c: char| !c.is_alphabetic())).collect();
        assert_eq!(names, ["business", "application", "ontology", "infrastructure", "data"]);
        assert!(stack[2].starts_with('▸') && stack[2].contains('◂') && stack[2].ends_with('7'), "the one on screen, and what is on it: {:?}", stack[2]);
        assert!(stack[5].ends_with('2') && !stack[1].contains(char::is_numeric), "a count where something is drawn, nothing where nothing is");
        assert_eq!(stack[6], EXPORT, "the button, under the stack it is about");
        assert!(stack[7].contains("gk fold") && stack[7].contains("gx"));
        // The bar on screen is the layer's own colour; another's is that colour, quieter.
        let mid = area.x + area.width / 2;
        assert_eq!(buf[(mid, area.y + 2)].bg, theme::layer_color(Layer::Application));
        let data = buf[(mid, area.y + 5)].bg;
        assert!(data != theme::layer_color(Layer::Data) && data != theme::t().panel, "faded, not gone");
    }

    #[test]
    fn folded_it_is_one_chip_that_still_says_which_layer_this_is() {
        let l = Legend { layers: &FIVE, showing: 1, open: false, frame: false };
        let (rows, buf) = drawn(&l, 80, 24);
        assert!(rows[23].ends_with(" ▸ infrastructure  "), "{:?}", rows[23]);
        assert!(rows[..23].iter().all(|r| r.trim().is_empty()), "and nothing else");
        let area = l.area(Rect::new(0, 0, 80, 24)).unwrap();
        assert_eq!(buf[(area.x + 3, 23)].bg, theme::layer_color(Layer::Infrastructure));
        // Too small a terminal to open it in, and it is the chip whatever was asked.
        let open = Legend { layers: &FIVE, showing: 1, open: true, frame: false };
        assert_eq!(open.area(Rect::new(0, 0, 80, 9)).map(|a| a.height), Some(1));
        assert_eq!(open.area(Rect::new(0, 0, 30, 24)).map(|a| a.height), Some(1));
        // A freeform tab has no layers, and no legend.
        assert_eq!(Legend { layers: &[(Layer::Sketch, 3)], showing: 0, open: true, frame: false }.area(Rect::new(0, 0, 80, 24)), None);
    }

    #[test]
    fn what_the_pointer_is_on_shows_that_a_click_would_take_it() {
        let l = Legend { layers: &FIVE, showing: 3, open: true, frame: false };
        let area = l.area(Rect::new(0, 0, 80, 24)).unwrap();
        let (_, rest) = drawn(&l, 80, 24);
        let mid = area.x + area.width / 2;
        // A bar: brighter than at rest, not as bright as the one on screen, its row tinted.
        let (_, buf) = pointed(&l, 80, 24, Some((mid, area.y + 5)));
        let (at_rest, hovered) = (rest[(mid, area.y + 5)].bg, buf[(mid, area.y + 5)].bg);
        assert!(hovered != at_rest && hovered != theme::layer_color(Layer::Data), "{hovered:?} against {at_rest:?}");
        assert_eq!(buf[(area.x, area.y + 5)].bg, theme::t().hover, "and the row it is on is tinted beside it");
        assert_eq!(buf[(area.right() - 1, area.y + 5)].bg, theme::t().hover);
        for y in (area.y..area.bottom()).filter(|y| *y != area.y + 5) {
            assert!((area.x..area.right()).all(|x| buf[(x, y)].bg == rest[(x, y)].bg), "row {y} is as it was");
        }
        // The one on screen is already as loud as a bar gets: its bar does not change.
        let (_, buf) = pointed(&l, 80, 24, Some((mid, area.y + 2)));
        assert_eq!(buf[(mid, area.y + 2)].bg, theme::layer_color(Layer::Application));
        // The title and the line of keys fold it, and say so.
        let (_, buf) = pointed(&l, 80, 24, Some((mid, area.y)));
        assert_ne!(buf[(mid, area.y)].bg, rest[(mid, area.y)].bg, "the title");
        let (_, buf) = pointed(&l, 80, 24, Some((mid, area.bottom() - 1)));
        assert_eq!(buf[(mid, area.bottom() - 1)].bg, theme::t().hover, "the line of keys");
        // Off it, nothing.
        let (_, buf) = pointed(&l, 80, 24, Some((area.x - 2, area.y + 2)));
        assert!((area.y..area.bottom()).all(|y| (area.x..area.right()).all(|x| buf[(x, y)].bg == rest[(x, y)].bg)));
        // Folded, the chip turns inside out: still the layer's colour, now as its ink.
        let folded = Legend { open: false, ..l };
        let chip = folded.area(Rect::new(0, 0, 80, 24)).unwrap();
        let (_, buf) = pointed(&folded, 80, 24, Some((chip.x + 1, chip.y)));
        assert_eq!((buf[(chip.x + 3, chip.y)].fg, buf[(chip.x + 3, chip.y)].bg), (theme::layer_color(Layer::Application), theme::t().inverse));
    }

    #[test]
    fn a_click_on_a_bar_is_its_layer_and_anywhere_else_on_it_folds_it() {
        let l = Legend { layers: &FIVE, showing: 0, open: true, frame: false };
        let area = l.area(Rect::new(0, 0, 80, 24)).unwrap();
        assert_eq!(l.hit(area, area.x + 4, area.y), Some(Hit::Toggle), "the title");
        assert_eq!(l.hit(area, area.x + 4, area.y + 1), Some(Hit::Layer(4)), "the top bar is business");
        assert_eq!(l.hit(area, area.x + 4, area.y + 5), Some(Hit::Layer(0)), "the bottom one is data");
        assert_eq!(l.hit(area, area.x + 4, area.y + 6), Some(Hit::Export), "the button under the bars");
        assert_eq!(l.hit(area, area.x + 4, area.y + 7), Some(Hit::Toggle), "the line of keys");
        assert_eq!(l.hit(area, area.x - 1, area.y + 1), None, "beside it is the diagram");
        let folded = Legend { open: false, ..l };
        let chip = folded.area(Rect::new(0, 0, 80, 24)).unwrap();
        assert_eq!(folded.hit(chip, chip.x + 1, chip.y), Some(Hit::Toggle), "the chip opens it");
    }
}
