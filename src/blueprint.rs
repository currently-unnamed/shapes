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

use image::RgbaImage;

use crate::export::{Item, Picture, CELL_W};
use crate::model::{Place, TitleBlock};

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

/// What a sheet's LAYER cell says of a diagram: the layer it is — or, of a frame, which
/// is of no one layer, the layers its shapes are of, the business first as the legend
/// has them.
pub fn layers_on(doc: &crate::model::Document) -> String {
    use crate::ontology::Layer;
    if !doc.metadata.view.is_frame() {
        return doc.metadata.view.name().to_string();
    }
    let on: Vec<&str> = Layer::FIVE.into_iter().rev().filter(|l| doc.elements.iter().any(|e| e.kind.layer() == *l)).map(|l| l.name()).collect();
    if on.is_empty() { "frame".to_string() } else { format!("frame: {}", on.join(", ")) }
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
    // A cell's caption is the small type, and is set condensed; the rest is the sans.
    let say = |items: &mut Vec<Item>, x: f64, y: f64, text: String, color: [u8; 3], size: f64, bold: bool| {
        let font = (size <= CAPTION * u + 1e-9 && !mono).then(|| crate::lettering::CONDENSED.to_string());
        items.push(Item::Text { x, y, text, color, font, size, bold, italic: false, underline: false, band: None })
    };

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

    // A cell of the block: its rule, its caption, and what it says in as many lines as fit.
    let cell = |items: &mut Vec<Item>, x: f64, y: f64, cw: f64, ch: f64, caption: &str, value: &str, size: f64, bold: bool| {
        items.push(Item::Polyline { pts: vec![(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch), (x, y)], color: ink, width: RULE * u, dash: None });
        say(items, x + 1.2 * u, y + 0.8 * u, caption.to_uppercase(), grey, CAPTION * u, false);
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
            say(items, x + 1.2 * u, y + 3.2 * u + i as f64 * size * ROW * u, line, ink, size * u, bold);
        }
    };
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
        Item::Line { a, b, color, width } => Item::Line { a: m(a), b: m(b), color, width },
        Item::Dot { p, color } => Item::Dot { p: m(p), color },
        Item::Polyline { pts, color, width, dash } => Item::Polyline { pts: pts.into_iter().map(m).collect(), color, width, dash },
        Item::Polygon { pts, fill, stroke } => Item::Polygon { pts: pts.into_iter().map(m).collect(), fill, stroke },
        Item::Text { x, y, text, color, font, size, bold, italic, underline, band } => Item::Text { x: x + by.0, y: y + by.1, text, color, font, size, bold, italic, underline, band },
        Item::Mark { text, centre, size, angle, color, opacity } => Item::Mark { text, centre: m(centre), size, angle, color, opacity },
    }
}

/// A picture, set on its sheet: the same picture, moved in, with the border, the title and
/// the block round it and — on a draft — the mark across it.
pub fn sheet(p: Picture, s: &Stamp, scale: f64, dark: bool) -> Picture {
    let laid = layout(p.width, p.height, s, scale, dark, p.mono);
    let mut items: Vec<Item> = p.items.into_iter().map(|i| moved(i, laid.at)).collect();
    items.extend(laid.items);
    items.extend(laid.mark);
    Picture { width: laid.width, height: laid.height, ground: p.ground, items, mono: p.mono }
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
