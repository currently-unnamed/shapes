# Restructure: one repo, two apps

A plan to execute in a fresh session. Nothing in it is done yet.

## Goal

- The repository is renamed **`shapes`** and holds both front ends.
- The terminal app is **`tui-shapes`**. The desktop app is **`gui-shapes`**.
- Both install from Homebrew under those names.
- They share one model, one file format and one set of rules: a file saved by either opens in the
  other, unchanged.

## Where things stand (measured, not assumed)

- One crate, `shapes` 0.1.0, edition 2024. About 32,000 lines; `src/ui/mod.rs` alone is ~8,900.
- 332 tests pass, 26 are ignored (the `eyeball_*` ones). `cargo build` has zero warnings.
  `cargo clippy` has exactly five long-standing "boolean expression can be simplified" notes.
- Released with `dist` (cargo-dist 0.33): `dist-workspace.toml`, `.github/workflows/release.yml`
  (generated) and `ci.yml`. One Homebrew formula today, `shapes`, in `currently-unnamed/homebrew-tap`.
- `AGENTS.md` is the house style and is binding: read it first. In particular, the source is
  hand-formatted — **do not run `cargo fmt`** — and "a rule has exactly one home".
- `GUI.md` is the earlier plan for a GUI. It agrees with this one on the main point: the editor
  (`App`, in `ui/mod.rs`) is the only part that is truly bound to the terminal.

### What depends on the terminal today

Only these files import `ratatui` or `crossterm`:

| File | What it uses | Why it matters |
|---|---|---|
| `src/main.rs` | crossterm | the terminal setup and the CLI flags |
| `src/render.rs` | ratatui `Buffer`, `Rect`, `Color`, `Widget`; `ui::canvas`, `ui::theme`, `ui::wire` | the terminal-style picture (cells through a monospace font) |
| `src/export.rs` | ratatui `Color`; `ui::canvas`, `ui::theme` | the terminal-style vector picture, and `write`, which dispatches to `render` |
| `src/ui/*.rs` | all of them except `form.rs`, `excmd.rs`, `cmdline.rs` | the editor and its panels |

Terminal-free already: `model`, `ontology/*`, `layout`, `shapes`, `legacy`, `persistence`, `fonts`,
`drawio_export`, `clean`, `planes`, `mock`, `gallery`, `config`, and `ui/form.rs`, `ui/excmd.rs`,
`ui/cmdline.rs`.

### The couplings that have to be cut for a core crate

These are the only places a terminal-free module reaches into `ui`:

1. `clean.rs` calls `ui::canvas::label_lines` (five places). It is pure geometry — where a label's
   lines sit in a shape — and takes no ratatui type. It belongs in core.
2. `clean.rs` and `planes.rs` call `ui::theme::layer_rgb`. `theme.rs` stores colours as ratatui
   `Color`. Core needs the layer colours as plain `[u8; 3]`.
3. `ui/form.rs` is terminal-free but imports `super::canvas::Target`. `Target` is a plain enum and
   moves to core with `form`.
4. `export.rs` mixes two things: the picture types and vector writers (`Picture`, `Item`, `svg`,
   `pdf`, `html`, `write_picture`, `Options`, `Format`) which are core, and the terminal-style
   `picture()` plus the `Format::Png` branch of `write` that calls `render::to_png`, which are not.
5. `gallery.rs` writes each layer in two looks, clean and terminal. The terminal look needs `render`.
6. `ui/keymap.rs` uses crossterm's `KeyCode`/`KeyEvent` as its key type.

## Target layout

```
shapes/
  Cargo.toml                 [workspace] members = ["crates/*"], shared version and profile
  crates/
    shapes-core/             lib — no ratatui, no crossterm
    tui-shapes/              bin "tui-shapes"
    gui-shapes/              bin "gui-shapes"
  examples/                  mock.json, order.json and their pictures
  README.md DESIGN.md AGENTS.md PLANES.md GUI.md
  dist-workspace.toml
  .github/workflows/
```

| Crate | Holds | Depends on |
|---|---|---|
| `shapes-core` | `model`, `ontology`, `layout`, `shapes`, `legacy`, `persistence`, `fonts`, `clean`, `planes`, `mock`, `drawio_export`, the core half of `export`, the clean half of `gallery`, `form` (+ `Target`), `label_lines`, the layer palette as RGB | serde, serde_json, fontdue, image |
| `tui-shapes` | `main`, `config`, `render`, the terminal half of `export` and `gallery`, all of `ui/` | shapes-core, ratatui, crossterm |
| `gui-shapes` | the window, pointer and menus | shapes-core, a GUI toolkit (undecided) |

The invariant, to be held by a test or a CI step: **`shapes-core` builds with neither ratatui nor
crossterm in its dependency tree** (`cargo tree -p shapes-core | grep -E "ratatui|crossterm"` prints
nothing).

## Steps

Each step ends green: all tests pass, zero warnings, the same five clippy notes and no others. Commit
after each. Do not combine steps.

### Step 0 — start clean

- `git status`: commit or stash anything outstanding before moving a single file.
- Record the baseline: `cargo test` (332 passed, 26 ignored), `cargo build`, `cargo clippy`.
- Regenerate nothing yet.

### Step 1 — workspace, with no code moved between crates

Pure mechanics, so that every later diff is about code and not paths.

1. Make the root `Cargo.toml` a workspace: `[workspace] members = ["crates/*"]`, `resolver = "3"`,
   `[workspace.package]` with `version`, `edition`, `license`, `repository`, `homepage`, and keep
   `[profile.dist]` at the root.
2. `git mv src crates/tui-shapes/src`. Create `crates/tui-shapes/Cargo.toml`: package name
   `tui-shapes`, `[[bin]] name = "tui-shapes"`, the current dependencies, fields inherited from the
   workspace.
3. Fix what names the binary or the paths:
   - `USAGE` and every `eprintln!("usage: shapes …")` in `main.rs` → `tui-shapes`.
   - Temp-file and config names that contain `shapes` (`shapes-preview-…`, `shapes-planes-…`,
     `~/.config/shapes/config.json`): **leave the config path alone** so existing settings survive;
     note it in `DESIGN.md`. Scratch-file names may change.
   - `include_str!`/relative paths, if any; `examples/` paths in docs.
4. Verify: tests, warnings, clippy as the baseline. `cargo run -p tui-shapes -- --help`.

### Step 2 — carve out `shapes-core`

Move modules one group at a time, compiling between groups. Order matters: cut each coupling first,
then move.

1. **Layer colours as RGB.** Put the two palettes' layer accents in core as `[u8; 3]` (beside
   `Layer::pastel` in `ontology`, which already holds the paper fills). `ui/theme.rs` builds its
   ratatui `Color`s from those, so each colour still has one home. `layer_rgb` moves to core.
2. **`label_lines`** and what it needs (`chrome::wrap` is its one dependency — move the wrap
   function, or a copy of the algorithm, into core and have `chrome` call it).
3. **`form` and `Target`** into core. `Target` is defined in `ui/canvas.rs`; move it and re-export
   it from `canvas` so the TUI's imports do not all change at once.
4. **Split `export.rs`.** Core keeps `Picture`, `Item`, `Options`, `Format`, `Style`, `Appearance`,
   `frame_of`, `svg`, `html`, `pdf`, `write_picture`, `open_with_system`, and a `write` that handles
   the clean style and the non-picture formats. The terminal-style `picture()` and the terminal PNG
   branch move to `tui-shapes` (next to `render.rs`), which wraps core's `write` and handles
   `Style::Terminal` itself.
5. **Split `gallery.rs`** the same way: core writes the clean pages; the TUI adds the `-terminal`
   pages.
6. Create `crates/shapes-core` and `git mv` into it: `model`, `ontology/`, `layout`, `shapes`,
   `legacy`, `persistence`, `fonts`, `clean`, `planes`, `mock`, `drawio_export`, and the core halves
   from 4 and 5. `lib.rs` declares them `pub`.
7. In `tui-shapes`, replace `crate::model` etc. with `shapes_core::model`. A `use shapes_core::{…}`
   re-export block at the top of `main.rs` keeps the churn small; do it properly, not with a glob
   that hides what is used.
8. Visibility: items that were `pub(crate)` and are now used across the crate boundary become `pub`.
   Do not widen anything else.
9. Tests move with their code. Tests in core that used `ui` helpers (there are a few: `clean`'s
   tests build `Referred` and use `theme::layer_rgb`; `mock`'s use `planes`) must compile in core
   alone.
10. Add the invariant check to CI (the `cargo tree` line above).

Verify: tests (the count should be unchanged, split across two crates), warnings, clippy.
`cargo run -p tui-shapes -- --mock /tmp/x.json && cargo run -p tui-shapes -- --render /tmp/x.json /tmp/x.png --planes`.

### Step 3 — the tables into core

So that the GUI's menus, shortcuts and command palette come from the same data as the TUI's.

1. Give `keymap` its own key type (`Key { code, ctrl, shift, alt }` and a small `Code` enum) in
   place of crossterm's. The TUI converts crossterm events to it at the edge.
2. Move `keymap` (the `Cmd` table, `Where`, `Avail`, `Section`), `excmd` and `cmdline` to core.
3. Move the **state half** of each picker to core and leave its `Widget` in the TUI: `palette`,
   `relpick`, `refpick`, `trace`, `problems`, `props`, `colour`, `legend`, `tabpick`, `start`,
   `sheet`. Several record where they were drawn (`drawn`, `area`) as ratatui `Rect`s; give core a
   plain `Rect { x, y, width, height }` of its own and convert at the edge.

This step is optional before the GUI starts, but cheap, and it shrinks step 4.

### Step 4 — the editor out of `ui/mod.rs`

The real work, and its own piece of planning. Do not start it in the same session as steps 1–3.

- `App` holds the editing state (cursor, modes, selection, undo, tabs, layers, camera) and every
  command, and also draws with ratatui and reads crossterm events. Split it into an `Editor` in core
  — state plus `on_key(Key)`, `on_mouse(Mouse)`, `run_excmd(&str)` — and a TUI `App` that owns an
  `Editor`, converts events, and draws from it.
- The TUI's tests drive the app through `on_key`/`on_mouse` and read `a.doc`, `a.cursor`,
  `a.status`. They are the safety net: move them to core with the `Editor` and keep them passing
  unchanged in meaning.
- What the editor needs from a front end is small and must be made explicit: the view's size, where
  panels were drawn (for clicks), opening a file with the system viewer, the clock for double
  clicks.
- Write that plan after step 3, against the code as it then is.

### Step 5 — `gui-shapes`

- Its canvas is `clean::picture` painted to a window: the look already refined for `V` and the
  exports. The planes view is `planes::picture`.
- Menus, toolbar and shortcuts are generated from the command tables (step 3).
- Everything else follows from step 4.

## Distribution

- `dist` supports several packages in one workspace. In `dist-workspace.toml`: `members` lists the
  workspace; each binary crate gets its own formula. Set `formula = "tui-shapes"` /
  `"gui-shapes"` per package (`[package.metadata.dist]` in each crate's `Cargo.toml`), keep
  `tap = "currently-unnamed/homebrew-tap"`, then run `dist generate` — **do not hand-edit
  `release.yml`**, it is generated.
- `shapes-core` is not released on its own: `[package.metadata.dist] dist = false`.
- One version for the whole workspace, released together.
- A desktop app distributed as a macOS `.app` bundle is a Homebrew **cask**, not a formula, and
  `dist` does not produce casks. Decide before step 5 whether `gui-shapes` ships as a plain binary
  (a formula, like the TUI) or as a bundle (a cask, published by a separate job).
- The existing `shapes` formula: leave a final release whose caveat points to `tui-shapes`, or
  delete it from the tap. People who installed `shapes` will not be moved automatically.
- Rename the GitHub repository to `shapes` last, after step 1 is merged; GitHub redirects the old
  URL. Then update `repository`/`homepage` in the workspace `Cargo.toml`, the README's install lines
  and the tap's formula URLs.

## Things that will go wrong if not watched

- **`cargo fmt`.** Never. The repo is hand-formatted and a format pass buries the real diff.
- **`git mv`, not delete-and-add,** so history follows the files.
- **Byte-stable `--ontology`.** Moving `ontology/emit.rs` must not change its output; diff the
  output before and after step 2.
- **File format.** `CURRENT_VERSION`/`WORKSPACE_VERSION` live in `model.rs` and move to core
  untouched. No format change belongs in this work.
- **The theme is a global.** `ui/theme.rs` keeps the light/dark mode in a static; tests that switch
  it race with tests that read it. Keep the mode in the TUI; core takes `light: bool` as an
  argument, as `layer_rgb` already does.
- **The manual** (`ui/manual.rs`) names commands and the binary. It is already behind the code in
  places (the planes, the trace, the problems panel, the schema marker, `--mock`, `--planes`,
  `--clean`, the reference rule). Bring it up to date in the TUI crate as its own change, not mixed
  into a move.
- **`AGENTS.md` and `DESIGN.md`** name files by path (`ui/mod.rs`, `model.rs`). Update the paths in
  the step that moves each file.

## Decisions still open

1. The GUI toolkit. It decides formula versus cask and how thin `gui-shapes` can be.
2. Whether the terminal-style picture (`render.rs`, cells through a monospace font) is worth keeping
   as an export once the clean picture is the default everywhere.
3. Whether step 3 happens before the GUI is started or alongside it.
