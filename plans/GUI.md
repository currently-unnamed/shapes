# A GUI for shapes — plan

There was no plan for one before this. This is it: what a GUI would be, what the code
already gives it, what has to change first, and the decisions that are yours. Nothing here
is built.

## What it is for

The terminal app is the editor for people who live in a terminal. A GUI is for everyone
else who has to read, review and adjust the same model: the five layers, the limited
palette, references, lint — the same file, the same rules, drawn at pixel resolution and
driven by a pointer as much as by keys. It is a second front end to one model, not a second
product. A file saved by either opens in the other, unchanged.

## What the code already gives a GUI

Most of the app does not know it is in a terminal.

| piece | where | terminal-bound? |
|---|---|---|
| The model, file format, old-file upgrade | `model.rs`, `persistence.rs`, `legacy.rs` | no |
| The ontology: kinds, lines, `allowed`, `refers`, facts, idioms, checks | `ontology/` | no |
| Layouts | `layout.rs` | no |
| Shape outlines and line routes, as points and segments | `shapes.rs`, `Document::route` | no |
| **The diagram as a vector picture** — polygons, polylines, text, in pixels | `clean.rs`, `export::Picture` | no |
| Exports: SVG, PDF, PNG, draw.io | `export.rs`, `clean.rs`, `drawio_export.rs` | no |
| What every field of the sheet is, and the one function that writes it | `ui/form.rs` | no |
| What every key and `:` command does, and when it is allowed | `ui/keymap.rs`, `ui/excmd.rs` | only the key type |
| Picker logic: palette, relation picker, reference picker, legend | the `State` half of each `ui/*.rs` | no — only their `Widget` half is |
| The editor itself: cursor, modes, undo, tabs, layers, every command | `ui/mod.rs` (7,300 lines) | **yes** |

Two of these matter most. `clean::picture` already turns a diagram into a list of drawing
primitives — it is what the SVG and PDF exports are made from — so a GUI canvas is that list
painted to a window, plus overlays. And the command tables already describe every action
and its availability as data, so menus, a toolbar, shortcuts and a command palette can all be
generated from them, the way `?` and the footer are today.

The one piece that is bound to the terminal is the one that matters: `App`, in
`ui/mod.rs`. It holds the editor's state and behaviour and also draws with ratatui and reads
crossterm key events. That is the work.

## What has to change first

**1. A library and a binary.** Today the crate is one binary. Split it into a library —
everything in the "no" rows above — and the terminal binary that uses it. Mechanical, and it
changes nothing a user sees.

**2. The editor without the terminal.** Lift the editor out of `ui/mod.rs` into a core that
knows nothing of ratatui or crossterm: the state (`doc`, tabs and parked layers, cursor,
modes, undo, the pickers' `State`s) and the behaviour (`on_key`, `on_mouse`, `run_excmd`),
taking a key and pointer type of its own rather than crossterm's. What stays behind is what
is truly the terminal's: `draw`, the widgets, and the translation of terminal events into
the core's. This is the large and risky step — the tests drive the app through `on_key`,
which is what makes it safe to do in small moves with the suite green at each one.

Both steps are worth doing whether or not a GUI follows: they are what the file is asking
for at 7,300 lines.

## The GUI itself

**Recommended: a native Rust GUI with `egui` (`eframe`), which also builds for the web.**

- It links the library directly: the model, the rules and the editor core are the same
  code, not a port, so the two front ends cannot drift.
- One language, one build, one binary; `eframe` also compiles to WebAssembly, so a
  browser build — a viewer first — comes from the same code later.
- Immediate-mode drawing suits this app: each frame paints `clean::picture`'s primitives and
  asks the command table what is available, which is how the terminal front end already
  works.

The alternatives, and why not first:

- **A web app (TypeScript, canvas or SVG) over the core compiled to WebAssembly.** The best
  result for sharing and embedding, and the most work: a second language, a binding layer
  to keep in step, and every panel rebuilt in a web framework.
- **Tauri.** The web app above, packaged as a desktop app. Same costs, plus a shell.

What the first version does, in order:

1. **Viewer.** Open a file; tabs; the legend; turn between layers; pan and zoom; the
   diagram painted from `clean::picture`; reference chips; `:lint` results as a list.
   Read-only. Useful on its own for reviewing a model, and it proves the library split.
2. **Selection and the sheet.** Click to select; the property sheet as a side panel built
   from `form::fields`, written through `form::apply`.
3. **Editing with the pointer.** Drag shapes; drag a line's bends and an orthogonal line's
   middle leg (the logic exists — `Grip`, `add_bend`); resize by handles; rubber-band
   selection; the palette as a panel to drag kinds from; connect by dragging from a handle,
   then the relation picker; the reference picker.
4. **The keyboard.** The same keys, from the same command table, for people who want them;
   a command palette over `excmd`.
5. **Web build.** The viewer in a browser, from a file or a URL.

## Decisions that are yours

1. **Desktop first, or web first?** The recommendation above assumes desktop first with a
   web viewer later. If the main use is sharing a model with people who will not install
   anything, web first changes the toolkit choice.
2. **Does the GUI keep the cell grid?** Positions in the file are whole terminal cells. The
   simplest and safest answer is yes: the GUI snaps to the same grid, and a file looks the
   same in both. Free pixel positions would mean a file the terminal cannot show
   faithfully.
3. **Viewer, or editor?** A viewer is a small fraction of the work and may be most of the
   value for reviewers. It is also the right first milestone either way.
4. **One editor or two?** If the GUI edits, the terminal app stays the same product or
   becomes the power-user front end to it. This plan assumes both stay, on one core.

## Risks

- **The extraction (step 2) is the real cost**, not the GUI. Budget for it first and
  separately.
- **Fonts and text measurement.** The model sizes boxes in cells and wraps labels by
  character count. A GUI with a proportional font has to either keep a monospace face or
  measure text for real; the clean exports already made the first choice.
- **Two front ends, one set of rules.** The discipline that already exists — tables
  describe, one function writes, tests drive the real path — is what keeps them the same.
  A GUI feature that bypasses `form::apply` or the command table is where they would start
  to differ.
