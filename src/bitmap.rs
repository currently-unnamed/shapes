//! A dropped file belongs to the diagram. Undo snapshots share its bytes and decoded pixels.
use std::{fs::File, io::{Cursor, Read}, path::Path, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, RgbaImage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "String")]
pub struct Bitmap(Arc<Data>);

#[derive(Debug)]
struct Data {
    encoded: String,
    format: ImageFormat,
    pixels: RgbaImage,
}

// Bound both the file stored in each diagram and the decoded surface kept for drawing.
const NO_IMAGE: &str = "copy an image to the desktop clipboard, or use :image with a file path";
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;

// Charge before decoding: many small compressed images can expand far beyond the file size.
// Serde calls TryFrom once per image. Each concurrent workspace load has its own counter.
const WORKSPACE_PIXELS: u64 = 32 * 1024 * 1024;
thread_local! { static USED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) }; }

pub fn check_workspace_pixels(pixels: u64) -> Result<(), &'static str> {
    if pixels > WORKSPACE_PIXELS { Err("split the embedded images across files of up to 32 megapixels each") } else { Ok(()) }
}

pub fn within_workspace_budget<T>(load: impl FnOnce() -> T) -> T {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) { USED.set(self.0); }
    }
    let _restore = Restore(USED.replace(Some(0)));
    load()
}

impl PartialEq for Bitmap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.encoded() == other.encoded()
    }
}

impl Bitmap {
    /// Terminal paste events carry text. Read pixels from the desktop clipboard only
    /// when the user asks for them, keeping the same byte and pixel limits as a file.
    pub fn clipboard() -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            // Screenshots can offer only TIFF. Keep PNG and JPEG bytes when present.
            let script = r#"
                ObjC.import('AppKit')
                const board = $.NSPasteboard.generalPasteboard
                let data = board.dataForType('public.png')
                if (!data || !data.length) data = board.dataForType('public.jpeg')
                if (!data || !data.length) {
                    const tiff = board.dataForType('public.tiff')
                    if (!tiff || !tiff.length) throw Error('no image')
                    const rep = $.NSBitmapImageRep.imageRepWithData(tiff)
                    if (rep.pixelsWide * rep.pixelsHigh > 16777216) throw Error('image too large')
                    data = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({}))
                }
                $.NSFileHandle.fileHandleWithStandardOutput.writeData(data)
            "#;
            Self::clipboard_command("/usr/bin/osascript", &["-l", "JavaScript", "-e", script])
        }
        #[cfg(windows)]
        {
            let script = r#"Add-Type -AssemblyName System.Windows.Forms
                $img = [Windows.Forms.Clipboard]::GetImage()
                if (!$img) { exit 1 }
                $stream = New-Object IO.MemoryStream
                $img.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
                $stream.Position = 0
                $stream.CopyTo([Console]::OpenStandardOutput())"#;
            Self::clipboard_command("powershell.exe", &["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
            let read = |mime: &str| if wayland {
                Self::clipboard_command("wl-paste", &["--no-newline", "--type", mime])
            } else {
                Self::clipboard_command("xclip", &["-selection", "clipboard", "-out", "-target", mime])
            };
            match read("image/png") {
                Err(e) if e == NO_IMAGE => read("image/jpeg"),
                result => result,
            }
        }
    }

    fn clipboard_command(tool: &str, args: &[&str]) -> Result<Self, String> {
        use std::process::{Command, Stdio};
        let mut child = Command::new(tool).args(args).stdin(Stdio::null())
            .stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
            .map_err(|e| format!("could not start {tool} — {e}"))?;
        let mut bytes = Vec::new();
        let read = child.stdout.take().unwrap().take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes);
        if read.is_err() || bytes.len() > MAX_BYTES { let _ = child.kill(); }
        let status = child.wait().map_err(|e| e.to_string())?;
        read.map_err(|e| e.to_string())?;
        if bytes.len() <= MAX_BYTES && (!status.success() || bytes.is_empty()) {
            return Err(NO_IMAGE.into());
        }
        Self::decode(&bytes, None)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        if !std::fs::metadata(path).map_err(|e| e.to_string())?.is_file() {
            return Err("choose a PNG or JPEG file".into());
        }
        let file = File::open(path).map_err(|e| e.to_string())?;
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        Self::decode(&bytes, None)
    }

    fn decode(bytes: &[u8], encoded: Option<String>) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err("choose an image under 16 MiB".into());
        }
        let format = image::guess_format(bytes).ok();
        let Some(format @ (ImageFormat::Png | ImageFormat::Jpeg)) = format else {
            return Err("choose a PNG or JPEG file".into());
        };
        let reader = || ImageReader::with_format(Cursor::new(bytes), format);
        let (w, h) = reader().into_dimensions().map_err(|e| e.to_string())?;
        if u64::from(w) * u64::from(h) > MAX_PIXELS || w == 0 || h == 0 {
            return Err("choose an image of up to 16 megapixels".into());
        }
        if let Some(used) = USED.get() {
            let total = used + u64::from(w) * u64::from(h);
            check_workspace_pixels(total)?;
            USED.set(Some(total));
        }
        let pixels = reader().decode().map_err(|e| e.to_string())?.into_rgba8();
        Ok(Self(Arc::new(Data { encoded: encoded.unwrap_or_else(|| STANDARD.encode(bytes)), format, pixels })))
    }

    pub fn pixels(&self) -> &RgbaImage { &self.0.pixels }
    pub fn encoded(&self) -> &str { &self.0.encoded }
    pub fn mime(&self) -> &str { self.0.format.to_mime_type() }

    pub fn sample(&self, x: f64, y: f64) -> image::Rgba<u8> {
        let p = self.pixels();
        *p.get_pixel(((x * p.width() as f64) as u32).min(p.width() - 1), ((y * p.height() as f64) as u32).min(p.height() - 1))
    }
}

impl TryFrom<String> for Bitmap {
    type Error = String;

    fn try_from(encoded: String) -> Result<Self, String> {
        if encoded.len() > MAX_BYTES.div_ceil(3) * 4 {
            return Err("embedded image exceeds 16 MiB".into());
        }
        let bytes = STANDARD.decode(&encoded).map_err(|e| e.to_string())?;
        Self::decode(&bytes, Some(encoded))
    }
}

impl Serialize for Bitmap {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.encoded())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_images_share_one_decode_budget_per_workspace() {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::new(1, 1).write_to(&mut png, ImageFormat::Png).unwrap();
        let encoded = STANDARD.encode(png.into_inner());
        within_workspace_budget(|| {
            USED.set(Some(WORKSPACE_PIXELS - 1));
            assert!(Bitmap::try_from(encoded.clone()).is_ok());
            assert!(Bitmap::try_from(encoded.clone()).unwrap_err().contains("32 megapixels"));
        });
        assert_eq!(USED.get(), None);
        within_workspace_budget(|| assert!(Bitmap::try_from(encoded).is_ok()));
    }
}
