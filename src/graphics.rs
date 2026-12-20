//! Kitty virtual placements. The terminal owns the pixels, ratatui owns the cells,
//! so clipping, covering a diagram with a dialog and moving it all use the same diff.
use std::collections::HashMap;
use std::io::{self, Write};

use base64::{Engine, engine::general_purpose::STANDARD};
use ratatui::{buffer::Cell, style::Color};

use crate::bitmap::Bitmap;
use crate::model::ElementId;

pub fn enabled(get: impl Fn(&str) -> Option<String>) -> bool {
    match get("SHAPES_GRAPHICS").as_deref() {
        Some("blocks") => return false,
        Some("kitty") => return true,
        _ => {}
    }
    let term = get("TERM").unwrap_or_default();
    if term == "dumb" || get("TMUX").is_some() || get("STY").is_some() || term.starts_with("screen") || term.starts_with("tmux") {
        return false;
    }
    // An editor launched from Ghostty can inherit its resources directory.
    match get("TERM_PROGRAM").as_deref() {
        Some("ghostty" | "kitty") => true,
        Some(_) => false,
        None => matches!(term.as_str(), "xterm-ghostty" | "xterm-kitty")
            || get("KITTY_WINDOW_ID").is_some() || get("GHOSTTY_RESOURCES_DIR").is_some(),
    }
}

#[derive(Default)]
pub struct Graphics {
    pub enabled: bool,
    next_id: u32,
    shown: HashMap<ElementId, Placement>,
    frame: HashMap<ElementId, Placement>,
}

struct Placement {
    id: u32,
    image: Bitmap,
    opacity: u8,
    size: (i64, i64),
}

impl Graphics {
    /// A shape id can name a different image after undo or a tab change.
    pub fn place(&mut self, shape: ElementId, image: &Bitmap, opacity: u8, size: (i64, i64)) -> Option<u32> {
        if !self.enabled || size.0 > MARKS.len() as i64 || size.1 > MARKS.len() as i64 {
            return None;
        }
        let id = match self.shown.get(&shape) {
            Some(old) if old.image == *image && old.opacity == opacity => old.id,
            _ => {
                // A true-colour foreground carries a nonzero 24-bit id.
                self.next_id = self.next_id % 0xff_ffff + 1;
                self.next_id
            }
        };
        self.frame.insert(shape, Placement { id, image: image.clone(), opacity, size });
        Some(id)
    }

    /// Called once before ratatui writes the frame. Only free our own images.
    pub fn send(&mut self, out: &mut impl Write) -> io::Result<()> {
        for (shape, old) in &self.shown {
            if self.frame.get(shape).is_none_or(|new| new.id != old.id) {
                write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", old.id)?;
            }
        }
        for (shape, new) in &self.frame {
            let id = new.id;
            if let Some(old) = self.shown.get(shape).filter(|old| old.id == id) {
                if old.size == new.size { continue; }
                // Lowercase i keeps the pixels for the replacement placement.
                write!(out, "\x1b_Ga=d,d=i,i={id},q=2\x1b\\")?;
            } else {
                new.upload(out)?;
            }
            let (cols, rows) = new.size;
            write!(out, "\x1b_Ga=p,U=1,i={id},c={cols},r={rows},q=2\x1b\\")?;
        }
        std::mem::swap(&mut self.shown, &mut self.frame);
        self.frame.clear();
        Ok(())
    }
}

impl Placement {
    fn upload(&self, out: &mut impl Write) -> io::Result<()> {
        // Direct transmission works across SSH. Each packet holds at most 4096
        // base64 bytes. Quiet mode keeps protocol replies out of the key stream.
        write!(out, "\x1b_Ga=t,i={},", self.id)?;
        if self.image.mime() == "image/png" && self.opacity == 100 {
            out.write_all(b"f=100,")?;
            let mut chunks = self.image.encoded().as_bytes().chunks(4096);
            while let Some(chunk) = chunks.next() {
                packet(out, chunk, chunks.len() != 0)?;
            }
        } else {
            // Kitty accepts PNG and raw pixels. Stream decoded JPEG or adjusted
            // alpha a packet at a time to avoid another full-size image allocation.
            let pixels = self.image.pixels();
            write!(out, "f=32,s={},v={},", pixels.width(), pixels.height())?;
            let mut chunks = pixels.as_raw().chunks(3072);
            let mut rgba = [0; 3072];
            let mut encoded = [0; 4096];
            while let Some(chunk) = chunks.next() {
                let data = &mut rgba[..chunk.len()];
                data.copy_from_slice(chunk);
                if self.opacity < 100 {
                    for alpha in data.iter_mut().skip(3).step_by(4) {
                        *alpha = (u16::from(*alpha) * u16::from(self.opacity) / 100) as u8;
                    }
                }
                let len = STANDARD.encode_slice(data, &mut encoded).unwrap();
                packet(out, &encoded[..len], chunks.len() != 0)?;
            }
        }
        Ok(())
    }
}

fn packet(out: &mut impl Write, data: &[u8], more: bool) -> io::Result<()> {
    write!(out, "q=2,m={};", u8::from(more))?;
    out.write_all(data)?;
    out.write_all(b"\x1b\\")?;
    if more { out.write_all(b"\x1b_G")?; }
    Ok(())
}

pub const PLACEHOLDER: char = '\u{10eeee}';

/// Explicit coordinates let a clipped or partially obscured row start anywhere.
pub fn paint(cell: &mut Cell, id: u32, col: i64, row: i64) {
    let [_, r, g, b] = id.to_be_bytes();
    let mut symbol = [0; 12]; // three Unicode scalars, at most four bytes each
    let mut len = 0;
    for ch in [PLACEHOLDER, MARKS[row as usize], MARKS[col as usize]] {
        len += ch.encode_utf8(&mut symbol[len..]).len();
    }
    cell.set_symbol(std::str::from_utf8(&symbol[..len]).unwrap()).set_fg(Color::Rgb(r, g, b));
}

// The protocol's ordered row and column indices, independent of the host Unicode version.
// https://github.com/kovidgoyal/kitty/blob/master/gen/rowcolumn-diacritics.txt
const MARKS: &[char] = &[
    '\u{305}', '\u{30d}', '\u{30e}', '\u{310}', '\u{312}', '\u{33d}', '\u{33e}', '\u{33f}', '\u{346}',
    '\u{34a}', '\u{34b}', '\u{34c}', '\u{350}', '\u{351}', '\u{352}', '\u{357}', '\u{35b}', '\u{363}',
    '\u{364}', '\u{365}', '\u{366}', '\u{367}', '\u{368}', '\u{369}', '\u{36a}', '\u{36b}', '\u{36c}',
    '\u{36d}', '\u{36e}', '\u{36f}', '\u{483}', '\u{484}', '\u{485}', '\u{486}', '\u{487}', '\u{592}',
    '\u{593}', '\u{594}', '\u{595}', '\u{597}', '\u{598}', '\u{599}', '\u{59c}', '\u{59d}', '\u{59e}',
    '\u{59f}', '\u{5a0}', '\u{5a1}', '\u{5a8}', '\u{5a9}', '\u{5ab}', '\u{5ac}', '\u{5af}', '\u{5c4}',
    '\u{610}', '\u{611}', '\u{612}', '\u{613}', '\u{614}', '\u{615}', '\u{616}', '\u{617}', '\u{657}',
    '\u{658}', '\u{659}', '\u{65a}', '\u{65b}', '\u{65d}', '\u{65e}', '\u{6d6}', '\u{6d7}', '\u{6d8}',
    '\u{6d9}', '\u{6da}', '\u{6db}', '\u{6dc}', '\u{6df}', '\u{6e0}', '\u{6e1}', '\u{6e2}', '\u{6e4}',
    '\u{6e7}', '\u{6e8}', '\u{6eb}', '\u{6ec}', '\u{730}', '\u{732}', '\u{733}', '\u{735}', '\u{736}',
    '\u{73a}', '\u{73d}', '\u{73f}', '\u{740}', '\u{741}', '\u{743}', '\u{745}', '\u{747}', '\u{749}',
    '\u{74a}', '\u{7eb}', '\u{7ec}', '\u{7ed}', '\u{7ee}', '\u{7ef}', '\u{7f0}', '\u{7f1}', '\u{7f3}',
    '\u{816}', '\u{817}', '\u{818}', '\u{819}', '\u{81b}', '\u{81c}', '\u{81d}', '\u{81e}', '\u{81f}',
    '\u{820}', '\u{821}', '\u{822}', '\u{823}', '\u{825}', '\u{826}', '\u{827}', '\u{829}', '\u{82a}',
    '\u{82b}', '\u{82c}', '\u{82d}', '\u{951}', '\u{953}', '\u{954}', '\u{f82}', '\u{f83}', '\u{f86}',
    '\u{f87}', '\u{135d}', '\u{135e}', '\u{135f}', '\u{17dd}', '\u{193a}', '\u{1a17}', '\u{1a75}', '\u{1a76}',
    '\u{1a77}', '\u{1a78}', '\u{1a79}', '\u{1a7a}', '\u{1a7b}', '\u{1a7c}', '\u{1b6b}', '\u{1b6d}', '\u{1b6e}',
    '\u{1b6f}', '\u{1b70}', '\u{1b71}', '\u{1b72}', '\u{1b73}', '\u{1cd0}', '\u{1cd1}', '\u{1cd2}', '\u{1cda}',
    '\u{1cdb}', '\u{1ce0}', '\u{1dc0}', '\u{1dc1}', '\u{1dc3}', '\u{1dc4}', '\u{1dc5}', '\u{1dc6}', '\u{1dc7}',
    '\u{1dc8}', '\u{1dc9}', '\u{1dcb}', '\u{1dcc}', '\u{1dd1}', '\u{1dd2}', '\u{1dd3}', '\u{1dd4}', '\u{1dd5}',
    '\u{1dd6}', '\u{1dd7}', '\u{1dd8}', '\u{1dd9}', '\u{1dda}', '\u{1ddb}', '\u{1ddc}', '\u{1ddd}', '\u{1dde}',
    '\u{1ddf}', '\u{1de0}', '\u{1de1}', '\u{1de2}', '\u{1de3}', '\u{1de4}', '\u{1de5}', '\u{1de6}', '\u{1dfe}',
    '\u{20d0}', '\u{20d1}', '\u{20d4}', '\u{20d5}', '\u{20d6}', '\u{20d7}', '\u{20db}', '\u{20dc}', '\u{20e1}',
    '\u{20e7}', '\u{20e9}', '\u{20f0}', '\u{2cef}', '\u{2cf0}', '\u{2cf1}', '\u{2de0}', '\u{2de1}', '\u{2de2}',
    '\u{2de3}', '\u{2de4}', '\u{2de5}', '\u{2de6}', '\u{2de7}', '\u{2de8}', '\u{2de9}', '\u{2dea}', '\u{2deb}',
    '\u{2dec}', '\u{2ded}', '\u{2dee}', '\u{2def}', '\u{2df0}', '\u{2df1}', '\u{2df2}', '\u{2df3}', '\u{2df4}',
    '\u{2df5}', '\u{2df6}', '\u{2df7}', '\u{2df8}', '\u{2df9}', '\u{2dfa}', '\u{2dfb}', '\u{2dfc}', '\u{2dfd}',
    '\u{2dfe}', '\u{2dff}', '\u{a66f}', '\u{a67c}', '\u{a67d}', '\u{a6f0}', '\u{a6f1}', '\u{a8e0}', '\u{a8e1}',
    '\u{a8e2}', '\u{a8e3}', '\u{a8e4}', '\u{a8e5}', '\u{a8e6}', '\u{a8e7}', '\u{a8e8}', '\u{a8e9}', '\u{a8ea}',
    '\u{a8eb}', '\u{a8ec}', '\u{a8ed}', '\u{a8ee}', '\u{a8ef}', '\u{a8f0}', '\u{a8f1}', '\u{aab0}', '\u{aab2}',
    '\u{aab3}', '\u{aab7}', '\u{aab8}', '\u{aabe}', '\u{aabf}', '\u{aac1}', '\u{fe20}', '\u{fe21}', '\u{fe22}',
    '\u{fe23}', '\u{fe24}', '\u{fe25}', '\u{fe26}', '\u{10a0f}', '\u{10a38}', '\u{1d185}', '\u{1d186}', '\u{1d187}',
    '\u{1d188}', '\u{1d189}', '\u{1d1aa}', '\u{1d1ab}', '\u{1d1ac}', '\u{1d1ad}', '\u{1d242}', '\u{1d243}', '\u{1d244}',
];

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;

    fn bitmap(format: ImageFormat) -> Bitmap {
        let pixels = image::RgbImage::from_pixel(40, 20, image::Rgb([120, 50, 200]));
        let mut bytes = io::Cursor::new(Vec::new());
        pixels.write_to(&mut bytes, format).unwrap();
        Bitmap::try_from(STANDARD.encode(bytes.into_inner())).unwrap()
    }

    #[test]
    fn graphics_follow_the_terminal_unless_the_user_chooses() {
        let auto = |vars: &[(&str, &str)]| enabled(|key| vars.iter().find(|v| v.0 == key).map(|v| v.1.to_owned()));
        assert!(auto(&[("TERM_PROGRAM", "ghostty")]));
        assert!(auto(&[("TERM", "xterm-kitty")]));
        assert!(!auto(&[("TERM", "xterm-256color")]));
        assert!(!auto(&[("TERM_PROGRAM", "vscode"), ("GHOSTTY_RESOURCES_DIR", "/ghostty")]));
        assert!(!auto(&[("TERM_PROGRAM", "ghostty"), ("TMUX", "yes")]));
        assert!(!auto(&[("TERM", "screen-256color"), ("KITTY_WINDOW_ID", "5")]));
        assert!(!auto(&[("TERM", "xterm-ghostty"), ("SHAPES_GRAPHICS", "blocks")]));
        assert!(auto(&[("SHAPES_GRAPHICS", "kitty")]));
    }

    fn draw(g: &mut Graphics) -> String {
        let mut bytes = Vec::new();
        g.send(&mut bytes).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn moving_reuses_the_image_and_resizing_replaces_only_its_placement() {
        let png = bitmap(ImageFormat::Png);
        let mut g = Graphics::default();
        assert_eq!(g.place(7, &png, 100, (8, 4)), None);
        g.enabled = true;
        let id = g.place(7, &png, 100, (8, 4)).unwrap();
        let first = draw(&mut g);
        assert!(first.contains(&format!("a=t,i={id},f=100,q=2,m=0;{}\x1b\\", png.encoded())));
        assert!(first.contains(&format!("a=p,U=1,i={id},c=8,r=4,q=2")));
        assert_eq!(g.place(7, &png, 100, (8, 4)), Some(id));
        assert!(draw(&mut g).is_empty());
        assert_eq!(g.place(7, &png, 100, (12, 6)), Some(id));
        let resized = draw(&mut g);
        assert!(!resized.contains("a=t"));
        assert!(resized.contains(&format!("a=d,d=i,i={id},")));
        assert!(resized.contains(&format!("a=p,U=1,i={id},c=12,r=6,")));
        let next = g.place(7, &png, 50, (12, 6)).unwrap();
        assert_ne!(id, next);
        assert!(draw(&mut g).contains(&format!("a=d,d=I,i={id},")));
        assert!(g.place(7, &png, 50, (298, 6)).is_none());
        assert!(draw(&mut g).contains(&format!("a=d,d=I,i={next},")));
        assert!(draw(&mut g).is_empty());
    }

    #[test]
    fn jpeg_and_translucent_png_packets_reassemble_to_the_full_pixel_grid() {
        for (format, opacity) in [(ImageFormat::Jpeg, 100), (ImageFormat::Png, 50)] {
            let image = bitmap(format);
            let mut g = Graphics { enabled: true, ..Default::default() };
            g.place(3, &image, opacity, (8, 4));
            let sent = draw(&mut g);
            let (_, payload) = sent.split_once("f=32,s=40,v=20,q=2,m=1;").unwrap();
            let (first, last) = payload.split_once("\x1b\\\x1b_Gq=2,m=0;").unwrap();
            assert_eq!(first.len(), 4096);
            let pixels = STANDARD.decode(format!("{first}{}", last.split('\x1b').next().unwrap())).unwrap();
            let mut expected = image.pixels().clone();
            for pixel in expected.pixels_mut() { pixel[3] = if opacity == 100 { 255 } else { 127 }; }
            assert_eq!(pixels, expected.into_raw());
        }
    }
}
