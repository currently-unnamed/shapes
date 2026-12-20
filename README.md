# shapes

Shapes is a modeling language for Enterprise Architecture.

## Install

With Homebrew, on macOS or Linux:

```
brew install currently-unnamed/tap/shapes
```

On Windows, in PowerShell:

```
powershell -ExecutionPolicy Bypass -c "irm https://github.com/currently-unnamed/shapes/releases/latest/download/shapes-installer.ps1 | iex"
```

From the source, on any of the three, with Rust 1.85 or later:

```
git clone https://github.com/currently-unnamed/shapes
cd shapes
cargo install --path .
```

`cargo install` puts `shapes` in `~/.cargo/bin`. To build without installing, run
`cargo build --release`; the binary is `target/release/shapes`.

Run `shapes` to start, and `:help` inside it for the manual.

### Upgrade

`:upgrade` inside the app, or `shapes --upgrade` from the shell, installs the newest
release the way the copy was installed: with `brew upgrade` for a Homebrew install, and
with `shapes-update` — which the Windows and shell installers put beside `shapes` — for
theirs. A copy built from the source is told the version; pull and `cargo install` again.

The app asks for the newest release at startup, once a day at most, and says when there
is one. `:updates off` in the app, or `SHAPES_NO_UPDATE_CHECK` set in the environment,
stops it asking.

## For the best experience

**We recommend Ghostty on macOS and Linux.** It is the terminal we have fully
tested Shapes on. Start with its default settings and bundled font.

1. Install Ghostty for your platform, then open a local Ghostty window.
   [Download Ghostty](https://ghostty.org/download)
2. Check the characters Shapes uses by pasting this command into the shell.
   You should see diagonal strokes, a box corner, braille dots, and a solid
   upper-half block. An empty square or a gap indicates a missing glyph.

   ```sh
   printf '%s\n' '🮠🮡🮢  ┌  ⠿  ▀'
   ```

3. Install Shapes using the [install instructions](#install), then run
   `shapes`. If prompted, select two different folders for your home and
   personal workbenches. Inside Shapes, type `:glyphs auto` and press Enter.
   Type `:glyphs` and press Enter to check the result. In a local Ghostty
   window, it should report rich mode.
4. If you normally use tmux or SSH, repeat the checks in that session.
   For tmux, also check that you can drag a shape with the mouse.

For other terminals, use UTF-8, 24-bit color, mouse reporting, and a monospace
font or built-in support for the characters above.

- **Diagonal lines.** `:glyphs auto` selects rich diagonals by terminal name.
  Rich mode uses 15 characters from Symbols for Legacy Computing (U+1FBA0–U+1FBAE).
  If diagonals appear as squares or gaps, run `:glyphs` to see the active setting,
  then `:glyphs basic` for readable lines.

### Full-resolution images

Run Shapes directly in a current version of Ghostty or kitty. Shapes automatically
sends the original image at full resolution using the
[Kitty graphics protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders).
The terminal scales it to fit the shape. Drag a corner to see more detail.
This works with images in saved diagrams and in either glyph mode.

To check your setup, open a freeform diagram, type `:image /path/to/photo.png`
and press Enter. If you see colored blocks, try the same diagram outside tmux
or screen. Shapes uses block previews in those sessions and in unrecognized
terminals.

- In Ghostty, leave [`image-storage-limit`](https://ghostty.org/docs/config/reference#image-storage-limit)
  at its default. If you set it to `0`, remove that setting and open a new
  window to re-enable images.
- If a compatible terminal goes undetected (for example over SSH), run
  `SHAPES_GRAPHICS=kitty shapes` on the machine running Shapes. The terminal
  must support Kitty Unicode placeholders.
- If you see blank cells or missing characters, run `SHAPES_GRAPHICS=blocks shapes`
  to use the block preview. Omit the variable to restore automatic detection.
- If the image area exceeds 297 columns or 297 rows, Shapes uses blocks.
  Resize the shape or zoom out to return to native graphics.

### Images on a freeform diagram

Copy an image or screenshot to your desktop clipboard, focus a freeform diagram,
and press **Ctrl+V** (Control+V on macOS). If your terminal captures that key,
type `:image` and press Enter. On Linux, install `wl-clipboard` for Wayland or
`xclip` for X11. Clipboard paste reads from the desktop running Shapes.

Drop a PNG or JPEG file onto the canvas in a terminal that sends dropped paths as
bracketed paste. You can also type `:image /path/to/file.png` and press Enter.
Over SSH, use a path on the machine running Shapes. Drag the image to move it,
or drag a corner to resize it. Saving the diagram embeds the image, so you can
move or share the file with its pictures.

## Gallery

One diagram, a notional multi-account cloud landing zone, on the infrastructure layer:
in the terminal, and exported three ways.

![The landing zone open in shapes in a terminal](assets/screenshot-tui-diagram.png)

The diagram in the terminal, where it is drawn and edited. The menu bar is in the
colour of the layer on screen, and the panel at the bottom right lists the five
architecture layers with the infrastructure layer selected.

![The landing zone exported on a light sheet](assets/notional-landing-zone-light-infrastructure.png)

The same diagram exported on a light sheet. Organizations, accounts and networks are
dashed boxes, and what is drawn inside one is in it. The title block along the bottom
carries the title, description, project, revision, date, workbench, file, layer and
sheet number. A preview is stamped DRAFT.

![The landing zone exported on a dark sheet](assets/notional-landing-zone-dark-infrastructure.png)

The dark sheet: the same layout and title block on a dark ground.

![The landing zone exported as a blueprint](assets/notional-landing-zone-blueprint-infrastructure.png)

The blueprint: the same sheet in white on blue.

## Licence

Copyright (c) 2026 Jesse Anderson

shapes is free software: you can redistribute it and/or modify it under the terms of
the GNU General Public License, version 3, as published by the Free Software
Foundation. It is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See the GNU General Public License for more details: the full
text is in [LICENSE](LICENSE).
