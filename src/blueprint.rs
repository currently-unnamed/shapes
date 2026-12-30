//! The blueprint: a picture set on a sheet, the way a drawing in a plan set is — a border,
//! the title above the drawing, room round it, and a title block that says what the drawing
//! is, when it was rendered and whether it is a draft.
//!
//! It is put round a picture that is already made. Every vector format and the clean PNG
//! are one `Picture`, so one function ([`sheet`]) frames them all; the terminal's PNG is
//! pixels by the time it gets here, and [`around`] sets those pixels on the same sheet.
//! Both lay the sheet out with [`layout`], which is the one place its geometry is decided.
//!
//! What the block says comes in two halves. What somebody typed is the tab's
//! (`model::TitleBlock`). What is true of this one rendering — the date, draft or final,
//! the workbench, the file, the layer — is given by whoever renders, in a [`Stamp`], and
//! is never stored.

use std::collections::BTreeMap;
use std::path::Path;

use image::RgbaImage;

use crate::export::{Item, Picture, CELL_W};
use crate::model::{Decision, Place, Review, TitleBlock};

/// Everything a title block shows, for one rendering.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stamp {
    pub title: String,
    pub description: String,
    pub project: String,
    pub revision: String,
    pub drawn_by: String,
    pub place: Place,
    /// The day it was rendered, `2026-12-13`.
    pub date: String,
    /// A preview is a draft; what is exported to be handed on is final.
    pub draft: bool,
    pub workbench: String,
    pub file: String,
    pub layer: String,
    /// Which sheet of the tab's this is: `2 of 3`. A tab's layers are a set of sheets.
    pub sheet: String,
    /// The portfolio this sheet was exported in, and which piece of evidence it is of
    /// how many: `3 of 12`. Both empty for a sheet exported on its own, and then the
    /// block has no cells for them.
    pub portfolio: String,
    pub evidence: String,
}

impl Stamp {
    /// A stamp for today, from what the tab's block says. `title` is what the sheet is
    /// called when the block names nothing; the workbench, file and layer are the
    /// caller's to fill in.
    pub fn of(block: &TitleBlock, title: &str, draft: bool) -> Stamp {
        Stamp {
            title: if block.title.trim().is_empty() { title.to_string() } else { block.title.clone() },
            description: block.description.clone(),
            project: block.project.clone(),
            revision: block.revision.clone(),
            drawn_by: block.drawn_by.clone(),
            place: block.place,
            date: today(),
            draft,
            ..Stamp::default()
        }
    }

    /// The two words of the status cell.
    pub fn status(&self) -> (&'static str, &'static str) {
        if self.draft { ("DRAFT", "preview") } else { ("FINAL", "distributable") }
    }
}

/// A tab's sheets: its layers that have anything drawn, by their place in the tab, the
/// topmost first — business down to data, as the legend stands them and as a model is
/// read. The one place the order is decided: a sheet's number, the order sheets are
/// rendered in, a portfolio's evidence and the pages of a collated PDF all follow it. They
/// ran from the data up once, the order the layers are kept in, and an export read from
/// the bottom of the model to the top.
pub fn sheets<'a>(layers: impl IntoIterator<Item = &'a crate::model::Document>) -> Vec<usize> {
    let mut drawn: Vec<usize> = layers.into_iter().enumerate().filter(|(_, d)| !d.elements.is_empty()).map(|(i, _)| i).collect();
    drawn.reverse();
    drawn
}

/// Which sheet of its tab's a sheet is: `2 of 3`. `at` is the layer it is of, or `None`
/// for the review sheet, which is the last; `review` is whether the tab has one. A layer
/// with nothing drawn is no sheet of the set, and is the only sheet there is. The one
/// place a sheet is numbered — the app, a portfolio and the command line all ask here.
pub fn numbered<'a>(layers: impl IntoIterator<Item = &'a crate::model::Document>, review: bool, at: Option<usize>) -> String {
    let drawn = sheets(layers);
    let of = drawn.len() + review as usize;
    match at {
        None => format!("{of} of {of}"),
        Some(at) => match drawn.iter().position(|&i| i == at) {
            Some(n) => format!("{} of {of}", n + 1),
            None => "1 of 1".to_string(),
        },
    }
}

/// The digest of a tab's drawings: SHA-256 over every layer's shapes and lines as the
/// file holds them, in the layers' order. What a review is of (`model::Review.of`). The
/// shapes and the lines and nothing else: a camera, a cursor or a title block is not what
/// was approved, and moving a shape is — where a thing is drawn is a statement.
pub fn digest<'a>(layers: impl IntoIterator<Item = &'a crate::model::Document>) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for d in layers {
        h.update(d.metadata.view.name().as_bytes());
        h.update([0]);
        h.update(serde_json::to_vec(&d.elements).unwrap_or_default());
        h.update([0]);
        // A summary's lines are the model's and are in no file: while it is open its
        // document holds them, laid out, and they are no part of what the file says.
        // What they were at a review is sealed apart (`Review.lines`).
        let lines: &[crate::model::Relation] = if d.metadata.view.is_summary() { &[] } else { &d.relations };
        h.update(serde_json::to_vec(lines).unwrap_or_default());
        h.update([0]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The digest of a diagram file: [`digest`] over every tab's layers, tab after tab. What
/// a portfolio's review holds of each diagram under its folder
/// (`model::PortfolioReview.diagrams`).
pub fn file_digest(ws: &crate::model::Workspace) -> String {
    digest(ws.tabs.iter().flat_map(|t| &t.layers))
}

/// Whether a diagram file's drawings are not the ones its own review was of: some tab's
/// review has a decision and a digest, and the tab's drawings now have another. A tab with
/// no decision, or one whose digest was never recorded, has nothing to have changed from.
pub fn changed_since_review(ws: &crate::model::Workspace) -> bool {
    ws.tabs.iter().any(|t| t.review.decision != Decision::Pending && !t.review.of.is_empty() && t.review.of != digest(&t.layers))
}

/// A path under `folder` as a portfolio's review names it: from the folder, `/` between
/// on every system — the file is shared.
pub fn path_from(folder: &Path, path: &Path) -> String {
    let rest = path.strip_prefix(folder).unwrap_or(path);
    rest.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/")
}

/// The diagrams of the portfolio under `folder` (`portfolio::diagrams`) as they are on
/// disk, each by its path from the folder with its digest. A file that does not open has
/// no digest and is not in the list: nobody can have reviewed it.
pub fn portfolio_digests(folder: &Path) -> BTreeMap<String, String> {
    crate::portfolio::diagrams(folder).iter().filter_map(|path| crate::persistence::load(path).ok().map(|ws| (path_from(folder, path), file_digest(&ws)))).collect()
}

/// The digest of a portfolio: SHA-256 over its diagrams' paths and digests, in the
/// paths' order. What a portfolio's review is of (`PortfolioReview.review.of`).
pub fn set_digest(diagrams: &BTreeMap<String, String>) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (path, digest) in diagrams {
        h.update(path.as_bytes());
        h.update([0]);
        h.update(digest.as_bytes());
        h.update([0]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// What a sheet's LAYER cell says of a diagram: the layer it is — or, of a frame or a
/// summary, which are of no one layer, the layers its shapes are of, the business first
/// as the legend has them.
pub fn layers_on(doc: &crate::model::Document) -> String {
    use crate::ontology::Layer;
    let view = doc.metadata.view;
    if !view.crosses_layers() {
        return view.name().to_string();
    }
    let on: Vec<&str> = Layer::FIVE.into_iter().rev().filter(|l| doc.elements.iter().any(|e| e.kind.layer() == *l)).map(|l| l.name()).collect();
    if on.is_empty() { view.name().to_string() } else { format!("{}: {}", view.name(), on.join(", ")) }
}

/// Today, as `YYYY-MM-DD`, by the clock on the wall. The standard library knows the time
/// but not the time zone, and a sheet rendered in the evening must not carry tomorrow's
/// date; so the system's `date` is asked where there is one, and the day in UTC is the
/// answer where there is not.
pub fn today() -> String {
    if !cfg!(windows) {
        let asked = std::process::Command::new("date").arg("+%Y-%m-%d").stderr(std::process::Stdio::null()).output();
        if let Ok(out) = asked {
            let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if said.len() == 10 && said.chars().all(|c| c.is_ascii_digit() || c == '-') {
                return said;
            }
        }
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    civil((secs / 86_400) as i64)
}

/// A count of days since 1970-01-01 as a date. (Howard Hinnant's `civil_from_days`.)
fn civil(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

// ─── the sheet's measures, in units ─────────────────────────────────────
//
// One unit is a cell's width at the picture's zoom, so the sheet's type keeps its size
// beside the diagram's own whatever the diagram's extent: a block is as tall under a small
// drawing as under a large one, the way a plan set's is.

/// Paper left outside the border.
const MARGIN: f64 = 2.5;
/// The border's weight.
const BORDER: f64 = 0.45;
/// The weight of the rules inside it.
const RULE: f64 = 0.15;
/// Room between the drawing and the rules round it.
const PAD: f64 = 4.0;
/// The strip the title is in, above the drawing.
const STRIP: f64 = 9.0;
/// The block's height along the bottom, and its width down the side.
const BLOCK_BOTTOM: f64 = 21.0;
const BLOCK_SIDE: f64 = 46.0;
/// The least a sheet is across with the block under it: narrower, and the block's six
/// columns have no room for what they say.
const MIN_ACROSS: f64 = 150.0;
/// The type: a cell's caption, its value, the title in the strip, the status's word.
const CAPTION: f64 = 1.45;
const VALUE: f64 = 2.6;
const TITLE: f64 = 4.6;
const STATUS: f64 = 4.0;
/// How far a cell's type is let down, a step at a time, to say what it has to in full.
const SHRINK: [f64; 4] = [1.0, 0.85, 0.7, 0.58];
/// A row is this many times its type's size — the writers' own figure (`CELL_H / 16`).
const ROW: f64 = 1.25;
/// The side block's rows, top to bottom: what each is called and how tall it is.
const SIDE_ROWS: [(&str, f64); 13] = [
    ("title", 13.0),
    ("description", 22.0),
    ("project", 7.5),
    ("revision", 7.5),
    ("date rendered", 7.5),
    ("drawn by", 7.5),
    ("workbench", 7.5),
    ("file", 7.5),
    ("portfolio", 7.5),
    ("evidence", 7.5),
    ("layer", 7.5),
    ("sheet", 7.5),
    ("status", 15.0),
];
/// How far the draft's mark leans, in degrees, and how much of it shows.
const LEAN: f64 = 22.0;
const FAINT: f64 = 0.13;
/// The mark's red, on paper and on a dark ground — where the paper's red is lost.
const MARK_RED: [u8; 3] = [150, 30, 30];
const MARK_RED_DARK: [u8; 3] = [251, 73, 52];

/// A sheet laid out for a picture of a size: how big it is, where the picture goes on it,
/// and what is drawn round the picture.
pub struct Sheet {
    pub width: u32,
    pub height: u32,
    /// Where the picture's top-left corner is put.
    pub at: (f64, f64),
    /// The border, the title, the block.
    pub items: Vec<Item>,
    /// A draft's mark across the drawing — apart from the rest because it goes over the
    /// picture, and the rest goes round it.
    pub mark: Option<Item>,
}

/// How wide `text` sets at `size`, to wrap and to fit by.
fn wide(text: &str, size: f64, bold: bool, mono: bool) -> f64 {
    // A sheet is lettered, and a word is as wide as the pen makes it; a terminal picture's
    // sheet is set in the terminal's own type, one width a character.
    if mono {
        return text.chars().count() as f64 * size * 0.6;
    }
    crate::lettering::width(text, size, crate::lettering::style_for(None, bold).unwrap_or(crate::lettering::Style::new(crate::lettering::Cut::Sans, crate::lettering::Weight::Regular)))
}

/// `text` cut to `width`, with three dots where it was cut. (Not an ellipsis: the PDF's
/// fonts are Latin-1, and it would be written as a question mark.)
fn cut(text: &str, size: f64, bold: bool, mono: bool, width: f64) -> String {
    if wide(text, size, bold, mono) <= width {
        return text.to_string();
    }
    let mut kept: String = text.to_string();
    while !kept.is_empty() && wide(&format!("{kept}..."), size, bold, mono) > width {
        kept.pop();
    }
    format!("{}...", kept.trim_end())
}

/// `text` in lines no wider than `width`, broken at spaces, and no more than `most` of
/// them: the last is cut if there is more to say.
fn wrap(text: &str, size: f64, bold: bool, mono: bool, width: f64, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if line.is_empty() || wide(&longer, size, bold, mono) <= width {
            line = longer;
        } else {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > most {
        let rest = lines.split_off(most.max(1) - 1).join(" ");
        lines.push(rest);
    }
    lines.into_iter().map(|l| cut(&l, size, bold, mono, width)).collect()
}

/// What a sheet is lettered with: the unit, the ink, the grey of a caption, and whose
/// type it is. The block's cells and the review sheet's are drawn by the one pen.
struct Pen {
    u: f64,
    ink: [u8; 3],
    grey: [u8; 3],
    mono: bool,
}

impl Pen {
    /// A cell's caption is the small type, and is set condensed; the rest is the sans.
    #[allow(clippy::too_many_arguments)]
    fn say(&self, items: &mut Vec<Item>, x: f64, y: f64, text: String, color: [u8; 3], size: f64, bold: bool) {
        let font = (size <= CAPTION * self.u + 1e-9 && !self.mono).then(|| crate::lettering::CONDENSED.to_string());
        items.push(Item::Text { x, y, text, color, font, size, bold, italic: false, underline: false, band: None })
    }

    /// A cell: its rule, its caption, and what it says in as many lines as fit.
    #[allow(clippy::too_many_arguments)]
    fn cell(&self, items: &mut Vec<Item>, x: f64, y: f64, cw: f64, ch: f64, caption: &str, value: &str, size: f64, bold: bool) {
        let (u, mono) = (self.u, self.mono);
        items.push(Item::Polyline { pts: vec![(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch), (x, y)], color: self.ink, width: RULE * u, dash: None });
        self.say(items, x + 1.2 * u, y + 0.8 * u, caption.to_uppercase(), self.grey, CAPTION * u, false);
        // In the cell's type if it fits; in smaller type, a step at a time, if that is
        // what it takes to say all of it — a frame's five layers, a long file name — and
        // cut only when the smallest will not hold it.
        let fitted = SHRINK.iter().map(|k| size * k).map(|size| {
            let most = (((ch - 3.4 * u) / (size * ROW * u)).floor() as usize).max(1);
            (size, wrap(value, size * u, bold, mono, cw - 2.4 * u, most))
        });
        let whole = |lines: &[String]| value.ends_with("...") || !lines.iter().any(|l| l.ends_with("..."));
        let (size, lines) = fitted.clone().find(|(_, lines)| whole(lines)).or(fitted.clone().next_back()).unwrap_or((size, Vec::new()));
        for (i, line) in lines.into_iter().enumerate() {
            self.say(items, x + 1.2 * u, y + 3.2 * u + i as f64 * size * ROW * u, line, self.ink, size * u, bold);
        }
    }
}

/// Lay a sheet out for a picture `width` by `height` pixels. `scale` is the picture's zoom
/// (1.0 is 100 %), `dark` whether its ground is, `mono` whether its type is the terminal's.
pub fn layout(width: u32, height: u32, s: &Stamp, scale: f64, dark: bool, mono: bool) -> Sheet {
    let u = CELL_W * scale.max(0.1);
    let (ink, paper) = if dark { ([235, 219, 178], [29, 32, 33]) } else { ([0, 0, 0], [255, 255, 255]) };
    let grey = crate::ontology::mix(ink, paper, 0.55);
    let side = s.place == Place::Side;
    let (pw, ph) = (width as f64, height as f64);

    // The drawing's room: the picture and its padding, or more where the block needs it —
    // and then the picture sits in the middle of it.
    let block = if side { BLOCK_SIDE * u } else { BLOCK_BOTTOM * u };
    // A sheet of a portfolio has two cells more: which portfolio, and which evidence.
    let filed = !s.evidence.is_empty();
    let side_rows: Vec<(&str, f64)> = SIDE_ROWS.into_iter().filter(|(name, _)| filed || !matches!(*name, "portfolio" | "evidence")).collect();
    let rows: f64 = side_rows.iter().map(|r| r.1).sum::<f64>() * u;
    let room_w = (pw + 2.0 * PAD * u).max(if side { 0.0 } else { MIN_ACROSS * u });
    let room_h = (ph + 2.0 * PAD * u).max(if side { rows - STRIP * u } else { 0.0 });
    let inner_w = room_w + if side { block } else { 0.0 };
    let inner_h = STRIP * u + room_h + if side { 0.0 } else { block };
    let edge = (MARGIN + BORDER) * u;
    let (x0, y0) = (edge, edge);
    let (w, h) = (inner_w + 2.0 * edge, inner_h + 2.0 * edge);
    let at = (x0 + (room_w - pw) / 2.0, y0 + STRIP * u + (room_h - ph) / 2.0);

    let mut items: Vec<Item> = Vec::new();
    let rule = |items: &mut Vec<Item>, a: (f64, f64), b: (f64, f64)| items.push(Item::Polyline { pts: vec![a, b], color: ink, width: RULE * u, dash: None });
    let pen = Pen { u, ink, grey, mono };
    let say = |items: &mut Vec<Item>, x: f64, y: f64, text: String, color: [u8; 3], size: f64, bold: bool| pen.say(items, x, y, text, color, size, bold);

    // The border: one heavy line, its middle half its weight in from the margin.
    let b = (MARGIN + BORDER / 2.0) * u;
    items.push(Item::Polyline { pts: vec![(b, b), (w - b, b), (w - b, h - b), (b, h - b), (b, b), (w - b, b)], color: ink, width: BORDER * u, dash: None });

    // The title, above the drawing, and what the sheet is beside it.
    let (word, kind) = s.status();
    let stated = format!("{word} — {kind}");
    let stated_w = wide(&stated, 2.2 * u, true, mono);
    let title = cut(&s.title, TITLE * u, true, mono, room_w - 3.0 * PAD * u - stated_w);
    say(&mut items, x0 + PAD * u, y0 + (STRIP - TITLE * ROW) * u / 2.0, title, ink, TITLE * u, true);
    say(&mut items, x0 + room_w - PAD * u - stated_w, y0 + (STRIP - 2.2 * ROW) * u / 2.0, stated, if s.draft { grey } else { ink }, 2.2 * u, true);
    rule(&mut items, (x0, y0 + STRIP * u), (x0 + room_w, y0 + STRIP * u));

    let cell = |items: &mut Vec<Item>, x: f64, y: f64, cw: f64, ch: f64, caption: &str, value: &str, size: f64, bold: bool| pen.cell(items, x, y, cw, ch, caption, value, size, bold);
    // The status: filled when the sheet is final, so that the two are told apart at a
    // glance and in a photocopy.
    let status = |items: &mut Vec<Item>, x: f64, y: f64, cw: f64, ch: f64| {
        let (fg, dim) = if s.draft { (ink, grey) } else { (paper, crate::ontology::mix(paper, ink, 0.3)) };
        if !s.draft {
            items.push(Item::Polygon { pts: vec![(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch)], fill: ink, stroke: None });
        }
        items.push(Item::Polyline { pts: vec![(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch), (x, y)], color: ink, width: RULE * u, dash: None });
        say(items, x + 1.2 * u, y + 0.8 * u, "STATUS".into(), dim, CAPTION * u, false);
        say(items, x + 1.2 * u, y + 3.4 * u, word.into(), fg, STATUS * u, true);
        say(items, x + 1.2 * u, y + 3.4 * u + STATUS * ROW * u, kind.into(), fg, 2.0 * u, false);
        // What it was rendered with, small, at the foot of the cell.
        say(items, x + 1.2 * u, y + ch - (CAPTION * ROW + 0.8) * u, format!("shapes {}", env!("CARGO_PKG_VERSION")), dim, CAPTION * u, false);
    };
    let value = |name: &str| -> &str {
        match name {
            "title" => &s.title,
            "description" => &s.description,
            "project" => &s.project,
            "revision" => &s.revision,
            "date rendered" => &s.date,
            "drawn by" => &s.drawn_by,
            "workbench" => &s.workbench,
            "file" => &s.file,
            "layer" => &s.layer,
            "portfolio" => &s.portfolio,
            "evidence" => &s.evidence,
            _ => &s.sheet,
        }
    };

    if side {
        // Down the right-hand side, the rows stood on the sheet's bottom edge.
        let x = x0 + room_w;
        rule(&mut items, (x, y0), (x, y0 + inner_h));
        let mut y = y0 + inner_h - rows;
        for (name, tall) in side_rows {
            let ch = tall * u;
            match name {
                "status" => status(&mut items, x, y, block, ch),
                "title" => cell(&mut items, x, y, block, ch, name, value(name), 3.4, true),
                "description" => cell(&mut items, x, y, block, ch, name, value(name), 2.3, false),
                _ => cell(&mut items, x, y, block, ch, name, value(name), VALUE, false),
            }
            y += ch;
        }
    } else {
        // Along the bottom: the words, then the facts two to a column, then the status.
        let y = y0 + STRIP * u + room_h;
        let columns: Vec<(f64, &str, &str)> = match filed {
            false => vec![(0.30, "title", "description"), (0.14, "project", "revision"), (0.12, "date rendered", "drawn by"), (0.18, "workbench", "file"), (0.12, "layer", "sheet")],
            true => vec![(0.25, "title", "description"), (0.12, "project", "revision"), (0.11, "date rendered", "drawn by"), (0.15, "workbench", "file"), (0.13, "portfolio", "evidence"), (0.11, "layer", "sheet")],
        };
        let mut x = x0;
        for (share, upper, lower) in columns {
            let cw = inner_w * share;
            // The title's cell is a third of the block and the description has the rest;
            // every other column is halved.
            let top = if upper == "title" { block / 3.0 } else { block / 2.0 };
            cell(&mut items, x, y, cw, top, upper, value(upper), if upper == "title" { 3.0 } else { VALUE }, upper == "title");
            cell(&mut items, x, y + top, cw, block - top, lower, value(lower), if lower == "description" { 2.3 } else { VALUE }, false);
            x += cw;
        }
        status(&mut items, x, y, x0 + inner_w - x, block);
    }

    // A draft says so across the drawing, faintly: a crop of it still reads as a draft.
    let mark = s.draft.then(|| {
        let lean = LEAN.to_radians();
        // Five letters set about 3.6 em across; leant, they span this much each way.
        let (span_w, span_h) = (3.6 * lean.cos() + lean.sin(), 3.6 * lean.sin() + lean.cos());
        let size = (pw * 0.8 / span_w).min(ph * 0.8 / span_h).max(u);
        Item::Mark { text: "DRAFT".into(), centre: (at.0 + pw / 2.0, at.1 + ph / 2.0), size, angle: LEAN, color: if dark { MARK_RED_DARK } else { MARK_RED }, opacity: FAINT }
    });

    Sheet { width: w.ceil() as u32, height: h.ceil() as u32, at, items, mark }
}

/// An item, moved.
fn moved(item: Item, by: (f64, f64)) -> Item {
    let m = |p: (f64, f64)| (p.0 + by.0, p.1 + by.1);
    match item {
        Item::Image { at, size, bitmap, opacity } => Item::Image { at: m(at), size, bitmap, opacity },
        Item::Line { a, b, color, width } => Item::Line { a: m(a), b: m(b), color, width },
        Item::Dot { p, color } => Item::Dot { p: m(p), color },
        Item::Polyline { pts, color, width, dash } => Item::Polyline { pts: pts.into_iter().map(m).collect(), color, width, dash },
        Item::Polygon { pts, fill, stroke } => Item::Polygon { pts: pts.into_iter().map(m).collect(), fill, stroke },
        Item::Text { x, y, text, color, font, size, bold, italic, underline, band } => Item::Text { x: x + by.0, y: y + by.1, text, color, font, size, bold, italic, underline, band },
        Item::Mark { text, centre, size, angle, color, opacity } => Item::Mark { text, centre: m(centre), size, angle, color, opacity },
    }
}

/// A picture, set on its sheet: the same picture, moved in, with the border, the title and
/// the block round it and — on a draft — the mark across it. With the block `off` it is the
/// picture as it was: this and [`around`] are the one place that is decided, so every
/// writer of a drawing — export, render, planes, portfolio, the preview — follows it.
pub fn sheet(p: Picture, s: &Stamp, scale: f64, dark: bool) -> Picture {
    if s.place == Place::Off {
        return p;
    }
    frame(p, s, scale, dark)
}

/// [`sheet`] whatever the block's place: a review sheet is framed even with the block off.
fn frame(p: Picture, s: &Stamp, scale: f64, dark: bool) -> Picture {
    let laid = layout(p.width, p.height, s, scale, dark, p.mono);
    let mut items: Vec<Item> = p.items.into_iter().map(|i| moved(i, laid.at)).collect();
    items.extend(laid.items);
    items.extend(laid.mark);
    Picture { width: laid.width, height: laid.height, ground: p.ground, items, mono: p.mono }
}

/// A review, and what the sheet says beside it that the reviewer did not type.
pub struct Reviewed<'a> {
    pub review: &'a Review,
    /// What the sheets before it are of, in their order: `business`, `application`.
    pub sheets: Vec<String>,
    /// The digest of the drawings as they are exported ([`digest`]) — or, of a
    /// portfolio's review, of its diagrams ([`set_digest`]).
    pub now: String,
    /// Of a portfolio's review, the diagrams it is of: each under the folder now, and
    /// each that was reviewed and is gone. `None` for a tab's review, which is of sheets.
    pub diagrams: Option<Vec<Diagram>>,
    /// Of a summary's review, the digest of the lines the model gives its shapes now
    /// (`summary::Summed::digest`); `None` where there is no model to ask.
    pub lines_now: Option<String>,
}

/// One diagram on a portfolio's review sheet: its path from the folder, where its own
/// review is — nothing for one that is no longer there — and how it stands against the
/// portfolio's review.
pub struct Diagram {
    pub path: String,
    pub state: Option<crate::model::ReviewState>,
    pub drift: crate::model::Drift,
}

impl<'a> Reviewed<'a> {
    /// A tab's review: of `sheets`, whose drawings' digest is `now`.
    pub fn tab(review: &'a Review, sheets: Vec<String>, now: String) -> Reviewed<'a> {
        Reviewed { review, sheets, now, diagrams: None, lines_now: None }
    }

    /// The same, of a summary: with what the model says among its shapes now.
    pub fn with_lines(self, lines_now: Option<String>) -> Reviewed<'a> {
        Reviewed { lines_now, ..self }
    }

    /// The review of the portfolio under `folder`, as the folder is on disk now.
    pub fn portfolio(kept: &'a crate::model::PortfolioReview, folder: &Path) -> Reviewed<'a> {
        let now = portfolio_digests(folder);
        let state = |path: &str| crate::persistence::load(&folder.join(path)).ok().map(|ws| ws.review_state());
        let diagrams = kept.drift(&now).into_iter().map(|(path, drift)| Diagram { state: if drift == crate::model::Drift::Removed { None } else { state(&path) }, path, drift }).collect();
        Reviewed { review: &kept.review, sheets: Vec::new(), now: set_digest(&now), diagrams: Some(diagrams), lines_now: None }
    }
}

impl Reviewed<'_> {
    /// Whether the drawings exported are the drawings reviewed, in words; and whether
    /// they are not. Of a portfolio's review, the diagrams: and where they are not, how
    /// many have changed, are new and are gone.
    pub fn standing(&self) -> (String, bool) {
        use crate::model::Drift;
        let r = self.review;
        let what = if self.diagrams.is_some() { "diagrams" } else { "drawings" };
        if r.decision == Decision::Pending {
            ("no decision is recorded".into(), false)
        } else if r.of.is_empty() {
            (format!("the {what} reviewed are not recorded"), true)
        } else if r.of == self.now && !r.lines.is_empty() && self.lines_now.as_ref().is_some_and(|now| *now != r.lines) {
            // A summary's shapes are as they were and the model under them is not: the
            // lines on the sheets before this one are not the lines the reviewer saw.
            ("CHANGED SINCE THE REVIEW — the model's lines among these shapes have changed — the decision is of the lines reviewed".into(), true)
        } else if r.of == self.now {
            ("unchanged since the review".into(), false)
        } else if let Some(diagrams) = &self.diagrams {
            let counted: Vec<String> = [Drift::Changed, Drift::Added, Drift::Removed].into_iter().filter_map(|d| Some(diagrams.iter().filter(|x| x.drift == d).count()).filter(|n| *n > 0).map(|n| format!("{n} {}", d.name()))).collect();
            (format!("CHANGED SINCE THE REVIEW — {} — the decision is of the diagrams reviewed", counted.join(", ")), true)
        } else {
            ("CHANGED SINCE THE REVIEW — the decision is of the drawings reviewed".into(), true)
        }
    }
}

/// A digest in eights, so that a cell can break it and an eye can compare it.
fn eights(digest: &str) -> String {
    let chars: Vec<char> = digest.chars().collect();
    chars.chunks(8).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// The review sheet's rows: how tall the decision's is, a row of facts, and the row left
/// empty to be signed.
const REVIEW_DECISION: f64 = 13.0;
const REVIEW_FACTS: f64 = 10.5;
const REVIEW_SIGNED: f64 = 14.0;
/// A note's type, how far its text is set in from its number, and the room between two.
const NOTE: f64 = 2.3;
const NOTE_INDENT: f64 = 6.0;
const NOTE_GAP: f64 = 1.0;
/// The history's columns: where each starts, as a share of the sheet, and what it is.
const HISTORY: [(f64, &str); 6] = [(0.0, "review"), (0.06, "reviewed on"), (0.2, "revision"), (0.3, "reviewed by"), (0.52, "decision"), (0.76, "drawings — sha-256, first 16")];

/// The columns of a portfolio's diagrams: where each starts, as a share of the sheet.
const DIAGRAMS: [(f64, &str); 3] = [(0.0, "diagram"), (0.58, "its review"), (0.78, "since this review")];

/// The review sheet: the last sheet of a tab's set, on the sheet every drawing is on —
/// the same border, strip and title block, from the same [`layout`] — with the review
/// where the drawing would be. Top to bottom: the decision and whether the drawings are
/// the ones reviewed; who reviewed, as what, when, and which sheets; the two digests; the
/// summary; the findings and the recommendations, numbered and in full; the reviews
/// before this one; and a row to sign.
///
/// Nothing the reviewer wrote is cut: the sheet is as tall as it needs. Everything else is a
/// cell, drawn by the block's own pen. `ground` is the paper, as a drawing's picture has
/// it; `None` is transparent.
pub fn review(r: &Reviewed, s: &Stamp, scale: f64, dark: bool, ground: Option<[u8; 3]>) -> Picture {
    let u = CELL_W * scale.max(0.1);
    let (ink, paper) = if dark { ([235, 219, 178], [29, 32, 33]) } else { ([0, 0, 0], [255, 255, 255]) };
    let pen = Pen { u, ink, grey: crate::ontology::mix(ink, paper, 0.55), mono: false };
    // As wide as the narrowest sheet's drawing room: the block under it then fits as it is.
    let w = (MIN_ACROSS - 2.0 * PAD) * u;
    let review = r.review;
    let mut items: Vec<Item> = Vec::new();
    let mut y = 0.0;

    let (standing, differs) = r.standing();
    // Which review of the tab's this is: the one after those in its history.
    // A portfolio's review is the same sheet, of diagrams where a tab's is of drawings.
    let (whose, what) = if r.diagrams.is_some() { ("portfolio", "diagrams") } else { ("architecture", "drawings") };
    let nth = format!("{whose} review {} — decision", review.history.len() + 1);
    pen.cell(&mut items, 0.0, y, w * 0.5, REVIEW_DECISION * u, &nth, &review.decision.name().to_uppercase(), STATUS, true);
    pen.cell(&mut items, w * 0.5, y, w * 0.5, REVIEW_DECISION * u, what, &standing, VALUE, differs);
    y += REVIEW_DECISION * u;

    let mut x = 0.0;
    // Who drafted it is a cell only where someone other than the reviewer did, so a
    // review a reviewer wrote is the sheet it was.
    // What was reviewed: a tab's sheets by name, or how many diagrams the portfolio's
    // decision was entered of — they are listed below, a row each.
    let (of, sheets) = match &r.diagrams {
        Some(diagrams) => ("diagrams reviewed", diagrams.iter().filter(|d| d.drift != crate::model::Drift::Added).count().to_string()),
        None => ("sheets reviewed", r.sheets.join(", ")),
    };
    let mut facts = vec![(0.25, "reviewed by", review.reviewer.as_str()), (0.2, "role", review.role.as_str()), (0.15, "reviewed on", review.date.as_str()), (0.4, of, sheets.as_str())];
    if !review.drafted_by.is_empty() {
        facts = vec![(0.2, "reviewed by", review.reviewer.as_str()), (0.15, "role", review.role.as_str()), (0.2, "drafted by", review.drafted_by.as_str()), (0.15, "reviewed on", review.date.as_str()), (0.3, of, sheets.as_str())];
    }
    for (share, caption, value) in facts {
        pen.cell(&mut items, x, y, w * share, REVIEW_FACTS * u, caption, value, VALUE, false);
        x += w * share;
    }
    y += REVIEW_FACTS * u;

    pen.cell(&mut items, 0.0, y, w * 0.5, REVIEW_FACTS * u, &format!("{what} reviewed — sha-256"), &eights(&review.of), VALUE, false);
    pen.cell(&mut items, w * 0.5, y, w * 0.5, REVIEW_FACTS * u, &format!("{what} exported — sha-256"), &eights(&r.now), VALUE, false);
    y += REVIEW_FACTS * u;

    // A box of the sheet's width from `top` to `y`, at least a row of facts tall.
    let boxed = |items: &mut Vec<Item>, top: f64, y: f64| -> f64 {
        let y = (y + 1.0 * u).max(top + REVIEW_FACTS * u);
        items.push(Item::Polyline { pts: vec![(0.0, top), (w, top), (w, y), (0.0, y), (0.0, top)], color: ink, width: RULE * u, dash: None });
        y
    };
    // The summary: a paragraph, in full.
    let top = y;
    pen.say(&mut items, 1.2 * u, y + 0.8 * u, "SUMMARY".into(), pen.grey, CAPTION * u, false);
    y += 3.2 * u;
    let summary = if review.summary.is_empty() { "No summary is recorded." } else { &review.summary };
    // A line each of what was written, each wrapped: a summary is typed over several
    // lines, and its line breaks are the reviewer's.
    for written in summary.split('\n') {
        let wrapped = wrap(written, NOTE * u, false, false, w - 2.4 * u, usize::MAX);
        for line in wrapped.into_iter().chain(written.trim().is_empty().then(String::new)) {
            pen.say(&mut items, 1.2 * u, y, line, ink, NOTE * u, false);
            y += NOTE * ROW * u;
        }
    }
    y = boxed(&mut items, top, y);
    // The findings and the recommendations, in full: each under its number, wrapped and
    // never cut.
    // A finding is set after its weight, and a recommendation before the findings it
    // answers; one with neither is its words, as it always was.
    // And after its words, what it is a finding under and whether it is accepted: the
    // entries of the workbench's standards it cites, and who accepted it until when.
    let findings: Vec<String> = review
        .findings
        .iter()
        .map(|f| {
            let mut said = if f.weight.name().is_empty() { f.says.clone() } else { format!("{} — {}", f.weight.name().to_uppercase(), f.says) };
            if !f.cites.is_empty() {
                said.push_str(&format!(" [{}]", f.cites.join(", ")));
            }
            if let Some(a) = &f.accepted {
                said.push_str(&format!(" ACCEPTED by {} until {}: {}", a.by, a.until, a.why));
            }
            said
        })
        .collect();
    let recommendations: Vec<String> = review
        .recommendations
        .iter()
        .map(|r| match r.answers.as_slice() {
            [] => r.says.clone(),
            answers => format!("{} (finding {})", r.says, answers.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
        })
        .collect();
    for (caption, listed, none) in [("FINDINGS", &findings, "No findings are recorded."), ("RECOMMENDATIONS", &recommendations, "No recommendations are recorded.")] {
        let top = y;
        pen.say(&mut items, 1.2 * u, y + 0.8 * u, caption.into(), pen.grey, CAPTION * u, false);
        y += 3.2 * u;
        if listed.is_empty() {
            pen.say(&mut items, 1.2 * u, y, none.into(), ink, NOTE * u, false);
            y += NOTE * ROW * u;
        }
        for (n, note) in listed.iter().enumerate() {
            pen.say(&mut items, 1.2 * u, y, format!("{}", n + 1), ink, NOTE * u, true);
            for line in wrap(note, NOTE * u, false, false, w - (NOTE_INDENT + 1.2) * u, usize::MAX) {
                pen.say(&mut items, NOTE_INDENT * u, y, line, ink, NOTE * u, false);
                y += NOTE * ROW * u;
            }
            y += NOTE_GAP * u;
        }
        y = boxed(&mut items, top, y);
    }
    // Of a portfolio: the diagrams, a row each — the file, where its own review is, and
    // whether it is as it was when this review's decision was entered. Those under the
    // folder first, then the ones that were reviewed and are gone.
    if let Some(diagrams) = &r.diagrams {
        let top = y;
        pen.say(&mut items, 1.2 * u, y + 0.8 * u, "DIAGRAMS".into(), pen.grey, CAPTION * u, false);
        y += 3.2 * u;
        if diagrams.is_empty() {
            pen.say(&mut items, 1.2 * u, y, "No diagram is under the folder.".into(), ink, NOTE * u, false);
            y += NOTE * ROW * u;
        } else {
            for (share, caption) in DIAGRAMS {
                pen.say(&mut items, share * w + 1.2 * u, y, caption.to_uppercase(), pen.grey, CAPTION * u, false);
            }
            y += CAPTION * ROW * u + 0.6 * u;
        }
        // With no decision there is nothing a diagram has changed from.
        let decided = review.decision != Decision::Pending && !review.of.is_empty();
        for d in diagrams {
            let said = [d.path.clone(), d.state.map_or("", |s| s.name()).to_string(), if decided { d.drift.name().to_string() } else { String::new() }];
            let differs = decided && d.drift != crate::model::Drift::Unchanged;
            for (i, ((share, _), text)) in DIAGRAMS.into_iter().zip(said).enumerate() {
                let room = DIAGRAMS.get(i + 1).map_or(1.0, |next| next.0) - share;
                pen.say(&mut items, share * w + 1.2 * u, y, cut(&text, NOTE * u, false, false, room * w - 2.0 * u), ink, NOTE * u, i == 2 && differs);
            }
            y += NOTE * ROW * u;
        }
        y = boxed(&mut items, top, y);
    }
    // The reviews before this one, the earliest first: a line each — its number, when,
    // of which revision, by whom, what it came to, and the start of the digest of the
    // drawings it was of — and its summary under it.
    let top = y;
    pen.say(&mut items, 1.2 * u, y + 0.8 * u, "REVIEW HISTORY".into(), pen.grey, CAPTION * u, false);
    y += 3.2 * u;
    if review.history.is_empty() {
        pen.say(&mut items, 1.2 * u, y, "No earlier review is recorded.".into(), ink, NOTE * u, false);
        y += NOTE * ROW * u;
    } else {
        for (share, caption) in HISTORY {
            pen.say(&mut items, share * w + 1.2 * u, y, caption.replace("drawings", what).to_uppercase(), pen.grey, CAPTION * u, false);
        }
        y += CAPTION * ROW * u + 0.6 * u;
    }
    for (n, past) in review.history.iter().enumerate() {
        let said = [format!("{}", n + 1), past.date.clone(), past.revision.clone(), past.reviewer.clone(), past.decision.name().to_string(), eights(&past.of.chars().take(16).collect::<String>())];
        for (i, ((share, _), text)) in HISTORY.into_iter().zip(said).enumerate() {
            let room = HISTORY.get(i + 1).map_or(1.0, |next| next.0) - share;
            pen.say(&mut items, share * w + 1.2 * u, y, cut(&text, NOTE * u, i == 0, false, room * w - 2.0 * u), ink, NOTE * u, i == 0);
        }
        y += NOTE * ROW * u;
        for line in wrap(&past.summary, NOTE * u, false, false, w * (1.0 - HISTORY[1].0) - 2.4 * u, usize::MAX) {
            pen.say(&mut items, HISTORY[1].0 * w + 1.2 * u, y, line, pen.grey, NOTE * u, false);
            y += NOTE * ROW * u;
        }
        y += NOTE_GAP * u;
    }
    y = boxed(&mut items, top, y);

    pen.cell(&mut items, 0.0, y, w * 0.6, REVIEW_SIGNED * u, "signature of the reviewer", "", VALUE, false);
    pen.cell(&mut items, w * 0.6, y, w * 0.4, REVIEW_SIGNED * u, "date signed", "", VALUE, false);
    y += REVIEW_SIGNED * u;

    frame(Picture { width: w.ceil() as u32, height: y.ceil() as u32, ground, items, mono: false }, s, scale, dark)
}

/// The blue of a blueprint's ground, and the white of its line.
const BLUE: [u8; 3] = [22, 72, 138];
const WHITE: [u8; 3] = [246, 249, 255];

/// A dark picture as a blueprint: white line on blue. Every colour becomes a white as
/// strong as the colour was bright — the dark ground is the blue, the ink is the white,
/// and a tint between them is a blue a little lighter — so what was told apart by colour
/// is still told apart, by weight. Done to the whole picture, sheet and all, once it is
/// made: a second palette through the picture's builder would be a second copy of every
/// choice it makes.
pub fn cyanotype(p: Picture) -> Picture {
    // How bright a colour is, from the dark ground (0) to the dark ink (1).
    let bright = |c: [u8; 3]| (0.299 * c[0] as f64 + 0.587 * c[1] as f64 + 0.114 * c[2] as f64) / 255.0;
    let (lo, hi) = (bright([29, 32, 33]), bright([235, 219, 178]));
    let blue = |c: [u8; 3]| crate::ontology::mix(BLUE, WHITE, ((bright(c) - lo) / (hi - lo)).clamp(0.0, 1.0));
    let items = p
        .items
        .into_iter()
        .map(|i| match i {
            Item::Line { a, b, color, width } => Item::Line { a, b, color: blue(color), width },
            image @ Item::Image { .. } => image,
            Item::Dot { p, color } => Item::Dot { p, color: blue(color) },
            Item::Polyline { pts, color, width, dash } => Item::Polyline { pts, color: blue(color), width, dash },
            Item::Polygon { pts, fill, stroke } => Item::Polygon { pts, fill: blue(fill), stroke: stroke.map(|(c, w)| (blue(c), w)) },
            Item::Text { x, y, text, color, font, size, bold, italic, underline, band } => Item::Text { x, y, text, color: blue(color), font, size, bold, italic, underline, band: band.map(blue) },
            // The mark is the line's white, seen through: red on blue is mud.
            Item::Mark { text, centre, size, angle, opacity, .. } => Item::Mark { text, centre, size, angle, color: WHITE, opacity },
        })
        .collect();
    Picture { width: p.width, height: p.height, ground: p.ground.map(blue), items, mono: p.mono }
}

/// Pixels, set on their sheet — the terminal's PNG, which is rasterised from cells and is
/// never a `Picture`. The sheet is drawn, the pixels are put where the picture goes, and a
/// draft's mark is drawn over them. `ground` is what the pixels were drawn on; `None` is
/// transparent.
pub fn around(img: &RgbaImage, s: &Stamp, scale: f64, dark: bool, ground: Option<[u8; 3]>) -> RgbaImage {
    if s.place == Place::Off {
        return img.clone();
    }
    let laid = layout(img.width(), img.height(), s, scale, dark, false);
    let mut out = crate::clean::raster(&Picture { width: laid.width, height: laid.height, ground, items: laid.items, mono: false });
    image::imageops::replace(&mut out, img, laid.at.0.round() as i64, laid.at.1.round() as i64);
    if let Some(mark) = laid.mark {
        let over = crate::clean::raster(&Picture { width: laid.width, height: laid.height, ground: None, items: vec![mark], mono: false });
        image::imageops::overlay(&mut out, &over, 0, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(draft: bool, place: Place) -> Stamp {
        Stamp {
            title: "Claims".into(),
            description: "How a claim is taken in, checked and paid, and what each step is run by.".into(),
            project: "Intake".into(),
            revision: "B".into(),
            drawn_by: "A. N. Other".into(),
            place,
            date: "2026-12-13".into(),
            draft,
            workbench: "architecture".into(),
            file: "claims.json".into(),
            layer: "application".into(),
            sheet: "2 of 3".into(),
            portfolio: String::new(),
            evidence: String::new(),
        }
    }

    fn texts(items: &[Item]) -> Vec<String> {
        items.iter().filter_map(|i| match i { Item::Text { text, .. } => Some(text.clone()), _ => None }).collect()
    }

    fn picture() -> Picture {
        let items = vec![Item::Polyline { pts: vec![(0.0, 0.0), (2000.0, 900.0)], color: [1, 2, 3], width: 2.0, dash: None }];
        Picture { width: 2000, height: 900, ground: Some([255, 255, 255]), items, mono: false }
    }

    #[test]
    fn a_sheet_is_the_picture_moved_in_with_a_border_a_title_and_a_block_round_it() {
        let p = sheet(picture(), &stamp(false, Place::Bottom), 1.0, false);
        assert!(p.width > 2000 && p.height > 900, "the sheet is bigger than what is on it");
        // The picture's own line is still there, whole, and has moved in from the corner.
        let Some(Item::Polyline { pts, .. }) = p.items.first() else { panic!("the picture comes first") };
        assert_eq!((pts[1].0 - pts[0].0, pts[1].1 - pts[0].1), (2000.0, 900.0));
        assert!(pts[0].0 > (MARGIN + BORDER + PAD) * CELL_W - 0.01 && pts[0].1 > (MARGIN + BORDER + STRIP + PAD) * CELL_W - 0.01, "padded: {:?}", pts[0]);
        let said = texts(&p.items);
        for want in ["Claims", "Intake", "B", "A. N. Other", "2026-12-13", "architecture", "claims.json", "application", "2 of 3", "FINAL", "distributable", "TITLE", "DESCRIPTION", "DATE RENDERED"] {
            assert!(said.iter().any(|t| t == want), "the sheet does not say {want:?}: {said:?}");
        }
        assert!(said.iter().any(|t| t.starts_with("shapes ")), "what it was rendered with");
    }

    #[test]
    fn everything_on_a_sheet_is_inside_its_border_wherever_the_block_is_put() {
        for place in [Place::Bottom, Place::Side] {
            for draft in [true, false] {
                let p = sheet(picture(), &stamp(draft, place), 2.0, false);
                let (w, h) = (p.width as f64, p.height as f64);
                let m = MARGIN * CELL_W * 2.0 - 0.01;
                let inside = |q: &(f64, f64)| q.0 >= m && q.1 >= m && q.0 <= w - m && q.1 <= h - m;
                for i in &p.items {
                    match i {
                        Item::Polyline { pts, .. } | Item::Polygon { pts, .. } => assert!(pts.iter().all(inside), "{place:?}: {i:?} leaves the sheet"),
                        Item::Text { x, y, text, size, bold, .. } => assert!(inside(&(*x, *y)) && inside(&(x + wide(text, *size, *bold, false), y + size * ROW)), "{place:?}: {text:?} leaves the sheet"),
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn with_the_block_off_a_drawing_is_on_no_sheet_and_a_review_still_is() {
        let p = picture();
        let off = sheet(p.clone(), &stamp(true, Place::Off), 1.0, false);
        assert_eq!((off.width, off.height, off.items.len()), (p.width, p.height, p.items.len()), "no border, no block, no mark");
        let img = RgbaImage::new(40, 20);
        assert_eq!(around(&img, &stamp(false, Place::Off), 1.0, false, None).dimensions(), (40, 20));
        let review = Review::default();
        let said = texts(&super::review(&Reviewed::tab(&review, vec![], String::new()), &stamp(false, Place::Off), 1.0, false, None).items);
        assert!(said.iter().any(|t| t == "PROJECT"), "a review sheet keeps its block: {said:?}");
    }

    #[test]
    fn the_block_goes_under_the_drawing_or_beside_it() {
        let under = sheet(picture(), &stamp(false, Place::Bottom), 1.0, false);
        let beside = sheet(picture(), &stamp(false, Place::Side), 1.0, false);
        assert!(beside.width > under.width, "a block beside the drawing makes the sheet wider");
        assert!(under.height as f64 >= 900.0 + (BLOCK_BOTTOM + STRIP) * CELL_W, "and one under it, taller");
        let at = |p: &Picture, t: &str| p.items.iter().find_map(|i| match i { Item::Text { text, x, y, .. } if text == t => Some((*x, *y)), _ => None }).unwrap();
        assert!(at(&under, "PROJECT").1 > 900.0, "under: the block is below the drawing");
        assert!(at(&beside, "PROJECT").0 > 2000.0, "beside: the block is right of it");
    }

    #[test]
    fn a_draft_is_marked_across_the_drawing_and_a_final_sheet_is_not() {
        let draft = sheet(picture(), &stamp(true, Place::Bottom), 1.0, false);
        let Some(Item::Mark { text, centre, size, opacity, .. }) = draft.items.last() else { panic!("the mark is drawn last, over everything") };
        assert_eq!(text, "DRAFT");
        assert!(*opacity < 0.3, "faint: the drawing reads through it");
        assert!(*size > 100.0 && *size * 3.6 < 2000.0, "as big as the drawing takes: {size}");
        let Some(Item::Polyline { pts, .. }) = draft.items.first() else { panic!() };
        assert_eq!(*centre, (pts[0].0 + 1000.0, pts[0].1 + 450.0), "in the middle of the drawing");
        assert!(texts(&draft.items).iter().any(|t| t == "DRAFT") && texts(&draft.items).iter().any(|t| t == "preview"));

        let done = sheet(picture(), &stamp(false, Place::Bottom), 1.0, false);
        assert!(!done.items.iter().any(|i| matches!(i, Item::Mark { .. })), "nothing across a final sheet");
        assert!(!texts(&done.items).iter().any(|t| t == "DRAFT"));
        // And its status is filled, in the border's ink.
        assert!(done.items.iter().any(|i| matches!(i, Item::Polygon { fill: [0, 0, 0], .. })));
        assert!(!draft.items.iter().any(|i| matches!(i, Item::Polygon { .. })));
    }

    #[test]
    fn a_small_drawing_gets_a_sheet_wide_enough_for_its_block_and_sits_in_the_middle() {
        let small = Picture { width: 300, height: 120, ground: None, items: vec![Item::Dot { p: (0.0, 0.0), color: [0; 3] }], mono: true };
        let p = sheet(small, &stamp(false, Place::Bottom), 1.0, false);
        assert!(p.width as f64 >= MIN_ACROSS * CELL_W);
        let Some(Item::Dot { p: (x, _), .. }) = p.items.first() else { panic!() };
        assert!((x + 150.0 - p.width as f64 / 2.0).abs() < 1.0, "centred across: {x} on {}", p.width);
        assert!(p.mono && p.ground.is_none(), "the picture's own ground and type are kept");
    }

    #[test]
    fn what_does_not_fit_a_cell_is_wrapped_and_then_cut() {
        let lines = wrap("one two three four five six seven eight nine ten", 10.0, false, false, 60.0, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with("..."), "{lines:?}");
        assert!(lines.iter().all(|l| wide(l, 10.0, false, false) <= 60.0));
        assert_eq!(cut("short", 10.0, false, false, 500.0), "short");
        assert_eq!(wrap("", 10.0, false, false, 100.0, 3), Vec::<String>::new(), "an empty field is an empty cell");
    }

    #[test]
    fn a_cell_with_more_to_say_than_fits_says_it_smaller_before_it_is_cut() {
        let long = Stamp { layer: "frame: business, application, ontology, infrastructure, data".into(), ..stamp(false, Place::Bottom) };
        let p = sheet(picture(), &long, 1.0, false);
        let lines: Vec<(String, f64)> = p.items.iter().filter_map(|i| match i { Item::Text { text, size, .. } if text.contains("frame:") || text.contains("data") || text.contains("ontology") => Some((text.clone(), *size)), _ => None }).collect();
        let said: String = lines.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(said, long.layer, "all of it, across its lines");
        assert!(lines.iter().all(|(_, size)| *size < VALUE * CELL_W), "in smaller type than a cell's own");
    }

    #[test]
    fn a_sheet_of_a_portfolio_says_which_and_which_evidence_it_is_and_no_other_sheet_has_the_cells() {
        for place in [Place::Bottom, Place::Side] {
            let alone = texts(&sheet(picture(), &stamp(false, place), 1.0, false).items);
            assert!(!alone.iter().any(|t| t == "PORTFOLIO" || t == "EVIDENCE"), "{place:?}");
            let filed = Stamp { portfolio: "audit".into(), evidence: "3 of 12".into(), ..stamp(false, place) };
            let said = texts(&sheet(picture(), &filed, 1.0, false).items);
            for want in ["PORTFOLIO", "audit", "EVIDENCE", "3 of 12", "SHEET", "2 of 3"] {
                assert!(said.iter().any(|t| t == want), "{place:?}: {want:?} is not on the sheet");
            }
        }
    }

    #[test]
    fn a_stamp_takes_the_block_s_title_or_the_one_it_is_given() {
        let mut block = TitleBlock::default();
        assert_eq!(Stamp::of(&block, "tab 1", true).title, "tab 1");
        block.title = "Landing zone".into();
        block.place = Place::Side;
        let s = Stamp::of(&block, "tab 1", false);
        assert_eq!((s.title.as_str(), s.place, s.draft), ("Landing zone", Place::Side, false));
        assert_eq!(s.date.len(), 10);
    }

    #[test]
    fn a_blueprint_is_white_line_on_blue_and_what_was_brighter_is_whiter() {
        let dark = Picture { ground: Some([29, 32, 33]), ..sheet(picture(), &stamp(true, Place::Bottom), 1.0, true) };
        let p = cyanotype(dark);
        assert_eq!(p.ground, Some(BLUE));
        let Some(Item::Polyline { color: border, .. }) = p.items.iter().find(|i| matches!(i, Item::Polyline { pts, .. } if pts.len() == 6)) else { panic!("the border") };
        assert_eq!(*border, WHITE, "the ink is the white");
        // Nothing is left that is not between the blue and the white.
        let between = |c: &[u8; 3]| (0..3).all(|k| c[k] >= BLUE[k] && c[k] <= WHITE[k]);
        for i in &p.items {
            match i {
                Item::Polyline { color, .. } | Item::Text { color, .. } | Item::Mark { color, .. } => assert!(between(color), "{i:?}"),
                _ => {}
            }
        }
        // A caption is fainter than what it captions.
        let ink = |t: &str| p.items.iter().find_map(|i| match i { Item::Text { text, color, .. } if text == t => Some(color[0]), _ => None }).unwrap();
        assert!(ink("PROJECT") < ink("Intake"));
    }

    fn reviewed(decision: Decision, of: &str) -> Review {
        Review {
            enabled: true,
            reviewer: "R. E. Viewer".into(),
            role: "principal architect".into(),
            drafted_by: String::new(),
            date: "2026-12-15".into(),
            decision,
            summary: "The claims estate is sound as drawn, with one gap in how it is reached.".into(),
            findings: vec!["The gateway has no second zone; one is to be added before the first release.".into(), "Claims data is stored in one region, as the policy asks.".into()],
            recommendations: vec!["Draw the second zone and review again before release.".into()],
            of: of.into(),
            lines: String::new(),
            standards: String::new(),
            history: vec![crate::model::Past { reviewer: "R. E. Viewer".into(), date: "2026-11-02".into(), decision: Decision::Rejected, revision: "A".into(), summary: "Nothing was drawn of how a claim is paid.".into(), of: "0123456789abcdef".repeat(4), ..Default::default() }],
        }
    }

    #[test]
    fn the_review_sheet_says_what_a_finding_cites_and_who_accepted_it() {
        let mut r = reviewed(Decision::Conditional, "abc");
        r.findings[0].cites = vec!["AWS/REL2".into(), "I3".into()];
        r.findings[0].accepted = Some(crate::model::Accepted { by: "R. E. Viewer".into(), until: "2027-06-30".into(), why: "Funded for the spring.".into() });
        let said = Reviewed::tab(&r, vec!["application".into()], "abc".into());
        let s = Stamp { layer: "review".into(), sheet: "2 of 2".into(), ..stamp(false, Place::Bottom) };
        let all = texts(&super::review(&said, &s, 1.0, false, Some([255, 255, 255])).items).join(" ");
        assert!(all.contains("[AWS/REL2, I3]") && all.contains("ACCEPTED by R. E. Viewer until 2027-06-30:"), "{all}");
    }

    #[test]
    fn the_review_sheet_is_the_drawings_own_sheet_with_the_review_where_the_drawing_is() {
        let now = "ab".repeat(32);
        for place in [Place::Bottom, Place::Side] {
            let review = reviewed(Decision::Conditional, &now);
            let said = Reviewed::tab(&review, vec!["application".into(), "data".into()], now.clone());
            let s = Stamp { layer: "review".into(), sheet: "3 of 3".into(), ..stamp(false, place) };
            let p = super::review(&said, &s, 1.0, false, Some([255, 255, 255]));
            let all = texts(&p.items);
            for want in ["APPROVED WITH CONDITIONS", "unchanged since the review", "R. E. Viewer", "principal architect", "2026-12-15", "application, data", "REVIEWED BY", "SHEETS REVIEWED", "SUMMARY", "FINDINGS", "RECOMMENDATIONS", "REVIEW HISTORY", "ARCHITECTURE REVIEW 2 — DECISION", "2026-11-02", "A", "not approved", "01234567 89abcdef", "Nothing was drawn of how a claim is paid.", "SIGNATURE OF THE REVIEWER", "DATE SIGNED", "1", "2"] {
                assert!(all.iter().any(|t| t == want), "{place:?}: the review does not say {want:?}: {all:?}");
            }
            // The sheet round it is the one a drawing has: its strip, its block, its status.
            for want in ["Claims", "PROJECT", "Intake", "review", "3 of 3", "FINAL", "DATE RENDERED"] {
                assert!(all.iter().any(|t| t == want), "{place:?}: the sheet does not say {want:?}");
            }
            // Both digests, whole, in eights; and every note, whole, however many lines.
            let joined = all.join(" ");
            assert_eq!(joined.matches("abababab").count(), 16, "{place:?}: two digests of eight eights");
            for note in review.findings.iter().map(|f| &f.says).chain(review.recommendations.iter().map(|r| &r.says)).chain([&review.summary]) {
                let words: Vec<&str> = note.split_whitespace().collect();
                assert!(words.iter().all(|w| all.iter().any(|t| t.split_whitespace().any(|said| said == *w))), "{place:?}: a note is cut");
            }
            assert!(!all.iter().any(|t| t.ends_with("...")), "{place:?}: nothing on it is cut: {all:?}");
            // And everything is inside the border.
            let (w, h) = (p.width as f64, p.height as f64);
            let m = MARGIN * CELL_W - 0.01;
            let inside = |q: &(f64, f64)| q.0 >= m && q.1 >= m && q.0 <= w - m && q.1 <= h - m;
            for i in &p.items {
                match i {
                    Item::Polyline { pts, .. } | Item::Polygon { pts, .. } => assert!(pts.iter().all(inside), "{place:?}: {i:?} leaves the sheet"),
                    Item::Text { x, y, text, size, bold, .. } => assert!(inside(&(*x, *y)) && inside(&(x + wide(text, *size, *bold, false), y + size * ROW)), "{place:?}: {text:?} leaves the sheet"),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn a_review_sheet_grows_with_its_notes_and_cuts_none() {
        let mut review = reviewed(Decision::Approved, "");
        let short = Reviewed::tab(&review, vec![], String::new());
        let before = super::review(&short, &stamp(false, Place::Bottom), 1.0, false, None).height;
        review.findings = (0..40).map(|n| format!("Finding {n}: the service has no owner recorded and no route from the gateway is drawn to it.").into()).collect();
        let long = Reviewed::tab(&review, vec![], String::new());
        let p = super::review(&long, &stamp(false, Place::Bottom), 1.0, false, None);
        assert!(p.height > before + 40 * (NOTE * ROW * CELL_W) as u32, "a line at least for every note");
        let all = texts(&p.items);
        assert!(all.iter().any(|t| t == "40") && all.iter().any(|t| t.starts_with("Finding 39:")));
        review = Review::default();
        let none = Reviewed::tab(&review, vec![], String::new());
        let said = texts(&super::review(&none, &stamp(false, Place::Bottom), 1.0, false, None).items);
        for want in ["No summary is recorded.", "No findings are recorded.", "No recommendations are recorded.", "No earlier review is recorded.", "ARCHITECTURE REVIEW 1 — DECISION"] {
            assert!(said.iter().any(|t| t == want), "{want:?}: {said:?}");
        }
    }

    #[test]
    fn a_review_says_whether_the_drawings_exported_are_the_drawings_reviewed() {
        let standing = |decision, of: &str, now: &str| {
            let review = reviewed(decision, of);
            let r = Reviewed::tab(&review, vec![], now.into());
            let (said, differs) = r.standing();
            (said.to_string(), differs)
        };
        assert_eq!(standing(Decision::Pending, "", "aa"), ("no decision is recorded".to_string(), false));
        assert_eq!(standing(Decision::Approved, "aa", "aa"), ("unchanged since the review".to_string(), false));
        let (said, differs) = standing(Decision::Approved, "aa", "bb");
        assert!(differs && said.starts_with("CHANGED SINCE THE REVIEW"), "{said}");
        assert!(standing(Decision::Rejected, "", "bb").1, "a decision with no digest is not one of these drawings");
    }

    #[test]
    fn a_digest_is_of_the_shapes_and_lines_and_of_nothing_else() {
        use crate::model::Document;
        use crate::ontology::{ShapeKind, View};
        let mut d = Document::on(View::Freeform);
        let id = d.add(ShapeKind::Box, "router", 2.0, 2.0);
        let was = digest([&d]);
        assert_eq!(was.len(), 64);
        assert_eq!(digest([&d.clone()]), was, "the same drawing, the same digest");
        d.metadata.title = Some("Edge".into());
        assert_eq!(digest([&d]), was, "a title is not what was reviewed");
        d.elements.iter_mut().find(|e| e.id == id).unwrap().x += 1.0;
        assert_ne!(digest([&d]), was, "where a shape is drawn is");
    }

    #[test]
    fn a_tab_s_sheets_are_numbered_from_the_top_layer_with_the_review_last() {
        use crate::model::Document;
        use crate::ontology::{ShapeKind, View};
        let mut layers: Vec<Document> = View::FIVE.into_iter().map(Document::on).collect();
        layers[0].add(ShapeKind::Box, "low", 2.0, 2.0);
        layers[3].add(ShapeKind::Box, "high", 2.0, 2.0);
        assert_eq!((numbered(&layers, false, Some(3)), numbered(&layers, false, Some(0))), ("1 of 2".to_string(), "2 of 2".to_string()));
        assert_eq!((numbered(&layers, true, Some(3)), numbered(&layers, true, Some(0)), numbered(&layers, true, None)), ("1 of 3".to_string(), "2 of 3".to_string(), "3 of 3".to_string()));
        assert_eq!(numbered(&layers, false, Some(1)), "1 of 1", "a layer with nothing drawn is the only sheet there is");
    }

    /// `SHAPES_OUT=<dir> cargo test eyeball_the_review_sheet -- --ignored`: the review
    /// sheet on paper, dark and blue, with the block under it and beside it, to look at.
    #[test]
    #[ignore]
    fn eyeball_the_review_sheet() {
        let Ok(out) = std::env::var("SHAPES_OUT") else { return };
        let mut review = reviewed(Decision::Conditional, &"3fa9c1d2".repeat(8));
        review.findings.push("The claims service is deployed to one node. A second is to be drawn, and the route from the gateway to both, before this is approved without conditions.".into());
        for (name, dark, place, now) in [("light-bottom", false, Place::Bottom, "3fa9c1d2".repeat(8)), ("dark-side", true, Place::Side, "77e0b1aa".repeat(8))] {
            let said = Reviewed::tab(&review, vec!["business".into(), "application".into(), "data".into()], now);
            let s = Stamp { layer: "review".into(), sheet: "4 of 4".into(), ..stamp(name == "dark-side", place) };
            let p = super::review(&said, &s, 2.0, dark, Some(if dark { [29, 32, 33] } else { [255, 255, 255] }));
            crate::clean::raster(&p).save(std::path::Path::new(&out).join(format!("review-{name}.png"))).unwrap();
        }
    }

    #[test]
    fn a_day_count_is_a_date() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(20_800), "2026-12-13");
        assert_eq!(civil(19_782), "2024-02-29");
    }

    /// `SHAPES_EYEBALL=<file.json> SHAPES_OUT=<dir> cargo test eyeball_the_sheets -- --ignored`:
    /// the file's showing layer in both styles on both grounds, to look at.
    #[test]
    #[ignore]
    fn eyeball_the_sheets() {
        use crate::export::{Appearance, Format, Options, Style};
        let (Ok(file), Ok(out)) = (std::env::var("SHAPES_EYEBALL"), std::env::var("SHAPES_OUT")) else { return };
        let ws = crate::persistence::load(std::path::Path::new(&file)).unwrap();
        let t = &ws.tabs[ws.current];
        for (style, sn) in [(Style::Clean, "clean"), (Style::Terminal, "terminal")] {
            for (appearance, an) in [(Appearance::Light, "light"), (Appearance::Dark, "dark"), (Appearance::Blue, "blue")] {
                let block = Some(Stamp { layer: t.current().metadata.view.name().into(), sheet: "1 of 1".into(), ..Stamp::of(&t.block, &t.name, an == "dark") });
                let o = Options { format: Format::Png, style, appearance, block, zoom: if style == Style::Clean { 200 } else { 100 }, ..Options::default() };
                let path = std::path::Path::new(&out).join(format!("eyeball-{sn}-{an}.png"));
                println!("{}", crate::export::write(t.current(), &t.name, &o, &path).unwrap());
            }
        }
    }

    #[test]
    fn pixels_are_set_on_the_same_sheet_a_picture_is() {
        if crate::render::find_font(None).is_none() {
            eprintln!("no font on this machine — sheet raster test skipped");
            return;
        }
        let img = RgbaImage::from_pixel(600, 300, image::Rgba([9, 9, 9, 255]));
        let out = around(&img, &stamp(true, Place::Bottom), 1.0, true, Some([29, 32, 33]));
        let laid = layout(600, 300, &stamp(true, Place::Bottom), 1.0, true, false);
        assert_eq!((out.width(), out.height()), (laid.width, laid.height));
        let (x, y) = (laid.at.0.round() as u32, laid.at.1.round() as u32);
        assert_eq!(out.get_pixel(x + 2, y + 2).0, [9, 9, 9, 255], "the pixels are where the picture goes");
        assert_eq!(out.get_pixel(1, 1).0, [29, 32, 33, 255], "on the ground they were drawn on");
    }
}
