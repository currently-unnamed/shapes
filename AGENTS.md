# AGENTS.md

Notes for agents working on shapes. `README.md` is the user's guide and `DESIGN.md` is the architecture; this is what to hold in your head so that changes land as *this* project rather than as a generic Rust TUI.

---

## 1. This is a modelling tool, not a drawing program

A box here is a **kind of thing** and a line is a **kind of relationship**, and the whole value of the tool is that the pairing means something. Almost every mistake worth catching in this repo is a mistake about the ontology wearing the clothes of a UI problem.

The model is **five layers** — data, infrastructure, ontology, application, business — and three sentences hold it together. Hold them before anything else:

1. **A layer is its lines.** Each has a handful of kinds and its own kinds of line: relationships with a cardinality, network links with a bandwidth, link types, requests and events, sequence and trigger. The palette is limited on purpose; a test refuses a layer that grows past eight kinds.
2. **Layers do not connect.** A line joins two things on one layer. `allowed` refuses any line whose ends are on two, and says to refer instead. An architecture tab is five `Document`s, one a layer — not one document filtered — so nothing can be joined, grouped or moved across them by accident.
3. **What crosses layers is a reference.** `ontology::refers` says what may refer to what and what it means. It is data on an element (`Element.refs`), never a relation, never drawn as a line. A thing refers only to the layer directly beneath its own — business to application to ontology to infrastructure to data — and what it has to do with anything further down is derived (`ontology::derived`), never stored. Two entities relate to each other; one database stores them both.

- **The ontology is the single source of truth.** `ontology::allowed` is the grammar of lines and `ontology::refers` of references; `ShapeKind::ALL` and `RelationKind::ALL` are the vocabulary; `RelationKind::facts` is what a line carries. The palette, the pickers, `:lint`, the header's `⚠` count, the manual's generated pages and `--ontology` all read them. Never write a second copy of any of it — not in the manual, not in a doc, not in a test fixture. If you need the rules in words, generate them. (`README.md` has one table of each, for a reader with no app in front of them; when the grammar changes, that is the copy to remember.)
- **The rules are advisory and must stay so.** The app draws what it is asked and *marks* what the rules refuse — a line, and a reference just the same. Do not add a refusal to `Document::connect`, `toggle_ref` or a picker; add a reason to `allowed` or `refers`. A tool that will not let you draw the wrong line is a tool people stop using.
- **Reasons are the product.** Every `Err` is a `&'static str` someone reads at the moment it can change their mind. It must say what the thing is for and what to do instead — "a topic is published to, not requested — a request waits for an answer and a topic never gives one" — never "not allowed". A test refuses reasons shorter than a sentence.
- **The plain link is always allowed and always last.** That is what makes the picker's default the most specific line the rules permit. Do not reorder `RelationKind::ALL` without knowing that — it also runs family by family and layer by layer, and tests hold both.

## 2. The hard constraints

1. **Nothing may describe a kind that does not exist.** Add a kind to the enum and to `ALL`, and the tests demand its name, slug, short tag, layer, category, shape, tagline and summary. Forget one and the build says which.
2. **Every idiom builds and lints clean.** An idiom that teaches a refused relation fails `every_idiom_builds_and_lints_clean`. If you change a rule and an idiom breaks, the rule is probably wrong — idioms are the diagrams architects actually draw.
3. **`--ontology` is byte-stable.** Every object is a `serde_json::Map` (sorted); never enable `preserve_order`. The spec is a prompt-cache prefix and a key in a different order is a silent miss. The same goes for anything map-shaped in the file: a relation's facts are a `BTreeMap`.
4. **The command table is the only description of what keys do.** New key → new `Cmd` in `keymap::COMMANDS`, with a `what` for every context, an `avail` with a reason, and a `run` if the menu can replay it. The dispatcher in `ui/mod.rs` must not act on a key the table does not gate. Two tests hold this: no two commands live on one key in one place, and the footer stays under six.
5. **The manual's links resolve.** `|tag|` must name a `*tag*` somewhere; a test walks every page. Tags are single tokens.
6. **A file format change carries a note** on `CURRENT_VERSION` (a diagram) or `WORKSPACE_VERSION` (the file) in `model.rs`, and keeps older files opening: `#[serde(default)]` on anything new. Removing or renaming a kind is the hard case — the file names kinds by their serde name — and `legacy.rs` is where it is handled: it rewrites the JSON before it is read, and it is the only place a removed name is written down.
7. **A line and a reference are never both the answer.** For any pair of kinds, `allowed` passes some specific line or `refers` passes, never both — a test walks every pair. If you add a kind, decide which.

## 3. How this codebase is written

### Tables describe; `mod.rs` acts

`keymap::COMMANDS` says what a key can do and when; `excmd::COMMANDS` says what a typed word names; the ontology says what a relation may join. Their predicates are read-only on purpose — a predicate that could reach into the `App` could also change it, and "what can I press right now" must never do anything. Behaviour lives in `App::on_key` and `App::run_excmd`, after a `checkpoint`, so every edit is one undo step.

### A rule has exactly one home

`Document::members` is where "what is inside a grouping" is decided (by position). `App::movable` is where "what does a move apply to" is decided. `Document::lint` is where a diagram's relations are judged, and `Document::referred` its references — the header, `:lint`, the chips and `--check` read those, and the pickers ask `allowed` and `refers` directly for a pair that is not drawn yet. `End::compound` is where a crow's-foot end is taken apart, for every renderer. `props::refuses` is where it is decided which row keys belong to which layer. When you find the same decision made twice, that is a bug that has not happened yet: delete one, don't keep them in step.

### Comments say *why*

Doc comments carry the argument, not the mechanics. Constants explain their number. When you fix something subtle, leave a note that says what went wrong and why the obvious version was wrong; when you are about to change code that has one, read it first.

### Tests are sentences

`a_refused_kind_is_still_drawn_and_marked`, `dirtiness_is_a_comparison_so_undo_makes_it_clean_again`. Drive the app the way fingers do (`press(&mut app, "vl ")`) rather than calling handlers — a test that built its own state and called the handler would pass while the key did nothing. Three kinds worth writing deliberately: **anti-drift** tests between two halves that can disagree, **real-path** tests through `on_key`, and **invariant** tests on the tables.

### Chrome

No box-drawing character in `chrome.rs` — a test says so. Panels are a filled ground and a title strip. Colours come from `theme.rs` only; a layer's colour is the same everywhere it appears. The footer shows what is live and stays short; the menu is the cheatsheet.

## 4. Working here

```
cargo test       # must be green; ~270 tests, well under a second
cargo build      # must be ZERO warnings
cargo clippy     # five long-standing "boolean can be simplified" notes; add none
```

A change is not finished until:

- the tests pass and there are no warnings — both, every time;
- **the manual is updated** (`ui/manual.rs`) for anything a user would look up. `:help` is how features are found;
- **new keys are in the keymap table**, new `:` commands in `excmd::COMMANDS` with a `what`;
- **a new kind or relation has its prose** — the tests will insist — and, for a kind, an answer in `refers`: what it may refer to, or a reason it refers to nothing;
- **a new fact a line carries is declared** in `RelationKind::facts`, not added as a field of the sheet: the sheet lists what is declared;
- the source stays hand-formatted: don't run `cargo fmt`.

To eyeball a screen without a terminal: `cargo test eyeball -- --ignored --nocapture` renders a diagram, the menu, the palette and the picker to text.

In the app, `:debug` opens a panel of live state down the right-hand side — mode, cursor, focused relation and its ports, reshape state, tab, camera, undo depth, the last keys and what the command table made of each. When a user reports a key that "does nothing", the `last key` row is the first thing to ask for: it says whether the table refused it, and why.

## 5. Things that look like bugs and are not

- **The properties are a dialog beside the shape, not a docked pane.** `ui/sheet.rs` keeps its name from when it was one. It is modal while it is up (`Mode::Sheet`), closes on `esc` or a click off it, and is placed by `sheet::place`. Do not bring the dock back.
- **The context menu owns nothing.** `ui/ctxmenu.rs` lists commands from `keymap::COMMANDS` and runs them by replaying their keys (`App::run_cmd`). A new thing to do to a shape is a command in the table first, and then, if it earns it, an entry in `App::open_ctx`.
- **Properties are fields in `ui/form.rs`, each with a tab and a unit; `form::apply` is the only writer.** The dialog (`ui/sheet.rs`) only shows them and takes keys. A new property is one field and one arm of `apply`; never write the document from the sheet.
- **The start dialog only appears when no file was given.** `main` sets `loading = false` and opens the file; the dialog is armed by the first key on the title screen when `path` is `None`.
- **The diagram on screen is `App.doc`, not anything in `App.tabs`.** A tab holds its layers parked in slots — one for a freeform tab, five for an architecture one — and the slot of the layer on screen is an empty placeholder until you switch away. `App::layer_docs()` gives the current tab's diagrams with the one on screen in its place; `App::workspace()` assembles the whole file. Each layer has its own cursor, camera and undo, and that is deliberate.
- **`layer` means two things in the code and one in the app.** `ontology::Layer` is one of the five (and `Sketch`). `model::LayerDef` and `Element.layer` are *drawing* layers — the z-order stack, `:stack`, `ui/layers.rs`. The user is only ever told "layer" for the first and "drawing layer" for the second; keep it that way in anything they read.
- **A relationship has no cardinality field.** Its two ends are the cardinality (`End::ExactlyOne` … `ZeroOrMany`). Adding a field would give it something to disagree with.
- **A reference to something deleted stays, in red.** Deleting an element does not reach into another layer to tidy its references: that layer has its own undo. `Document::referred` reports it gone and `:lint` goes to it.
- **An old architecture file opens as a freeform sketch.** That is `legacy.rs` keeping the picture and dropping a vocabulary that has no honest translation — not a failed migration.
- **A shape is matched to a Foundry export by its `rid` and by nothing else.** `Element.rid` is saved with the shape; `ui::known` reads what a shape is known as off the shape, every time. Do not match on a name or an API name "to be helpful", and do not bring back a map kept beside the document: a hand-drawn `Customer` is not the export's until someone gives it the RID, and `e` must work on a diagram opened from a file.
- **`:import` of an ontology export leaves the open tabs alone.** The export is the workbench's — a copy kept as `foundry.ontology` in its folder (not a `.json`, so it is not a row), read when the workbench opens — and it draws nothing, so it replaces nothing and asks nothing about unsaved work. A second import is an update: "take" changes an open diagram as an undo step and rewrites a file that is not open. That write is deliberate.
- **A type the export no longer defines is still drawn.** `Index::gone` is the one place it is judged; `App::problem_list` and `:lint` read it. Advisory, like every other rule.
- **`:add service` works on the data layer.** The view narrows the *palette*, never the command; `:lint` lists the element as outside the view.

- **Selecting text with the mouse needs shift held.** The app captures the mouse (`EnableMouseCapture` in `main.rs`) so that clicks reach it — and reach it through tmux, which otherwise keeps a right-click for its own menu. Do not remove the capture to "fix" text selection. `App::on_mouse` is the one place it is handled: click selects (on the empty canvas, deselects), double click is `t`, drag moves a shape, resizes it by a corner, bends a line or moves the canvas, a hovered shape's arrows open or connect, right click raises the context menu on a shape or a line and is `a` on the empty canvas, the wheel pans or scrolls a list.
- **The cursor can be `None` with shapes on the diagram.** A click on the empty canvas takes it off everything (`App.rested` remembers where it was) and the next key puts it back. Code that reads `self.cursor` already has to handle `None` for an empty diagram; this is the same case. A mouse action that does what a key does goes by that key's path and is gated by its `avail` in the command table. A drag is one checkpoint, taken when the pointer first moves.
- **A dialog's `drawn` field is written by its draw.** `palette::State.drawn` and `start::State.drawn` record where each pickable row or picture was put, for a click to read back. That is deliberate — only the draw knows — and it is the one thing a draw is allowed to write.
- **A refused relation is still drawn.** That is the design; the mark and `:lint` are the enforcement.
- **A grouping has no member list.** Membership is by position. Dragging in is joining.
- **`?` is refused inside the manual.** The manual owns the keyboard; `q` closes it first.
- **`Relation::notation()` is the only place a relation's look is decided.** A plain link carries its own; every other kind's is the kind's. Read it; never read `kind.notation()` directly in a renderer.
- **The PNG renderer draws cells, not shapes.** That is the design: the file is the terminal's picture. Resist redrawing at pixel resolution.
- **Labels are escaped twice in the draw.io export.** Once for HTML (the cell is `html=1`) and once for the XML attribute; draw.io unwraps both.
