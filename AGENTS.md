# AGENTS.md

Notes for agents working on shapes. `README.md` is the user's guide and `DESIGN.md` is the architecture; this is what to hold in your head so that changes land as *this* project rather than as a generic Rust TUI.

---

## 1. This is a modelling tool, not a drawing program

A box here is a **kind of thing** and a line is a **kind of relationship**, and the whole value of the tool is that the pairing means something. Almost every mistake worth catching in this repo is a mistake about the ontology wearing the clothes of a UI problem.

The model is **five layers** — data, infrastructure, ontology, application, business — and three sentences hold it together. Hold them before anything else:

1. **A layer is its lines.** Each has a handful of kinds and its own kinds of line: relationships with a cardinality, network links with a bandwidth, link types, requests and events, sequence and trigger. The palette is limited on purpose; a test refuses a layer that grows past ten kinds.
2. **Layers do not connect.** A line joins two things on one layer. `allowed` refuses any layer's line whose ends are on two, and says to refer instead. An architecture tab is five `Document`s, one a layer — not one document filtered — so nothing can be joined, grouped or moved across them by accident.
3. **What crosses layers is a reference.** `ontology::refers` says what may refer to what and what it means. It is data on an element (`Element.refs`), never a relation, never drawn as a line. A reference points down — from a thing to one on any layer beneath it, business over application over ontology over infrastructure over data — and only in the pairs `refers` names, each with its verb. The model is a knowledge graph: what may be said is limited to what people say of two things, so a new connection is a new named pair, never a loosened catch-all. Most pairs are one layer down, and what follows from two in a row is derived (`ontology::derived`), never stored. A pair is named across layers only where nothing in between could derive it: software *runs on* a node and *sits behind* a gateway — application *qua deployment*. Do not name a pair the chain already derives (a service and its database): it would be said twice. Two entities relate to each other; one database stores them both.

**A frame draws this; it does not loosen it.** A frame (`View::Frame`) is a third kind of tab: one `Document` holding shapes of any layer, to show part of a model. There, and only there, a reference is a line — `RelationKind::Refers` — and so is what is derived — `RelationKind::Derived` — because both ends are on one diagram. Both are judged by `ontology::says`, which is `refers` and `derived` asked of two kinds and adds no pair of its own. The verb is asked each time (`Document::caption`) and never stored on the line. A frame's shapes are copies and carry no `refs`; the workbench's registry takes no entry and no edge from a frame. To let a frame say something new, add the pair to `refers` or the chain to `derived` — never a case to `says`.

**Where a thing is drawn is a statement too.** A shape wholly inside a box says something of it — a network *is provisioned in* an account — and a box partly over another *spans* it. `ontology::holds` and `ontology::spans` name the pairs and the verbs; `Document::held` reads them off position, every time, and nothing is stored: no relation is made when a shape is dragged in, and a grouping still has no member list. The verb comes from the two kinds, never from a label, so a new thing to be inside is a new kind of box — the infrastructure layer has four (network, datacenter, location, account) for that reason.

- **The ontology is the single source of truth.** `ontology::allowed` is the grammar of lines and `ontology::refers` of references, and `ontology::holds` of what a box says of what is in it; `ShapeKind::ALL` and `RelationKind::ALL` are the vocabulary; `RelationKind::facts` is what a line carries. The palette, the pickers, `:lint`, the header's `⚠` count, the manual's generated pages and `--ontology` all read them. Never write a second copy of any of it — not in the manual, not in a doc, not in a test fixture. If you need the rules in words, generate them. (`README.md` has one table of each, for a reader with no app in front of them; when the grammar changes, that is the copy to remember.)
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
7. **A line and a reference are never both the answer.** For any pair of kinds, `allowed` passes some layer's line or `refers` passes, never both — a test walks every pair. If you add a kind, decide which. A frame's `Refers` line is not a second answer: it is the reference, drawn, and `allowed` passes it exactly where `refers` does. Likewise a pair is said or derived, never both — a test walks every chain.

## 3. How this codebase is written

### Tables describe; `mod.rs` acts

`keymap::COMMANDS` says what a key can do and when; `excmd::COMMANDS` says what a typed word names; the ontology says what a relation may join. Their predicates are read-only on purpose — a predicate that could reach into the `App` could also change it, and "what can I press right now" must never do anything. Behaviour lives in `App::on_key` and `App::run_excmd`, after a `checkpoint`, so every edit is one undo step.

### A rule has exactly one home

`Document::members` is where "what is inside a grouping" is decided (by position) — for a move, a shape by its centre. `Document::held` is where what position *says* is decided, and is stricter: all of the shape inside, or a box across a box. They are two questions; do not make one answer the other. `App::movable` is where "what does a move apply to" is decided. `Document::lint` is where a diagram's relations are judged, and `Document::referred` its references — the header, `:lint`, the chips and `--check` read those, and the pickers ask `allowed` and `refers` directly for a pair that is not drawn yet. `End::compound` is where a crow's-foot end is taken apart, for every renderer. `props::refuses` is where it is decided which row keys belong to which layer. When you find the same decision made twice, that is a bug that has not happened yet: delete one, don't keep them in step.

### Comments say *why*

Doc comments carry the argument, not the mechanics. Constants explain their number. When you fix something subtle, leave a note that says what went wrong and why the obvious version was wrong; when you are about to change code that has one, read it first.

### Tests are sentences

`a_refused_kind_is_still_drawn_and_marked`, `dirtiness_is_a_comparison_so_undo_makes_it_clean_again`. Drive the app the way fingers do (`press(&mut app, "vl ")`) rather than calling handlers — a test that built its own state and called the handler would pass while the key did nothing. Three kinds worth writing deliberately: **anti-drift** tests between two halves that can disagree, **real-path** tests through `on_key`, and **invariant** tests on the tables.

### Chrome

No box-drawing character in `chrome.rs` — a test says so. Panels are a filled ground and a title strip. Colours come from `theme.rs` only; a layer's colour is the same everywhere it appears. The footer shows what is live and stays short; the menu is the cheatsheet.

## 4. What the app says

**The app instructs. It does not argue, explain itself, or sell.** Everything a user reads — a dialog's title, a prompt, a field's caption, a hint line, a status message, a refusal, a menu label, a `what` in either command table, a tagline or summary in the ontology, every page of the manual — does one of three things: says what this is, says what to do, or says what happened. Nothing else belongs in it.

The title of the dialog that asks for the two workbenches is `please select your workbenches`. It was once `welcome to shapes — two workbenches to set, and then it opens`: a greeting, a count, and a promise, none of which tells anyone what to do.

Write it so:

- **Say the step.** Name the thing, the key or the click, and the result: `type a folder path — tab: other field — enter: save`. A prompt is a request in plain words: *select*, *type*, *choose*, *press*.
- **A refusal is what is wrong and what to do instead**, and stops. `choose two different folders`, not `the two must be different folders — personal is where your own work is, home where it is promoted to`. Where the user needs a fact about the model to choose the right line — what a kind is for — give that fact in one plain clause (§1, *Reasons are the product*); that is instruction. A reason why the rule is a good rule is not.
- **Describe the thing, not the app's opinion of it.** `home workbench — opens at startup`, not `the shared model, the one of record`.
- **The manual is a reference**: what a thing is, the steps, the keys, what each does. Present tense, second person or imperative.

Never, in anything a user reads:

- a greeting, a slogan, or a claim about the tool (`welcome`, `a tool people stop using`, `the whole value is…`);
- a contrast that argues (`a MODEL, not a picture`; `not X but Y` used to persuade rather than to tell two things apart);
- the design's justification or history (`because…` about why the app is built this way; `it was once…`; `so that nobody…`);
- the app as a character with intentions (`shapes works in two folders and only two`, `the app asks, as it always did`);
- what other tools do, or what the user would otherwise have suffered;
- words that rate instead of describe: *simply, just, of course, powerful, deliberate, honest, the point is, on purpose*.

**Where the argument goes instead:** in a comment or a doc comment, in `DESIGN.md`, in this file. §3's *Comments say why* still holds and is not touched by this: the reasoning is for whoever changes the code, and the user is given the result of it. When you move a sentence out of the app because it argues, keep it as a comment beside the code if it is still worth knowing.

A change that adds or edits user-visible text is not finished until that text passes this section. When a test quotes a string you reword, change the test with it.

## 5. Working here

```
cargo test       # must be green; ~540 tests, a second or two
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

## 6. Things that look like bugs and are not

- **The properties are a dialog beside the shape, not a docked pane.** `ui/sheet.rs` keeps its name from when it was one. It is modal while it is up (`Mode::Sheet`), closes on `esc` or a click off it, and is placed by `sheet::place`. Do not bring the dock back.
- **The context menu owns nothing.** `ui/ctxmenu.rs` lists commands from `keymap::COMMANDS` and runs them by replaying their keys (`App::run_cmd`). The app's own menu (a click on its name) is a menu bar (`ctxmenu::State.across`) laid over the header — the name, then File, Tabs, … to its right, each dropping a menu under its word, and menus within those opening beside their entry (`ctxmenu::Act::Menu`, to any depth); it is drawn last, over every panel and dialog; those list the `:` commands, read off `excmd::COMMANDS`, filed by `excmd::Op::menu` and named by `excmd::Op::label` — a new command must say which menu it is in and what it is called there, in four words at most and one if it can be. The sentence in `what` is for the command list, never for a menu. Raised over the workbench's panel it lists the panel's own keys instead (`ctxmenu::Act::Bench`), replayed through `App::workbench_key` — still a key, still one path. A new thing to do to a shape is a command in the table first, and then, if it earns it, an entry in `App::open_ctx`.
- **Properties are fields in `ui/form.rs`, each with a tab and a unit; `form::apply` is the only writer.** The dialog (`ui/sheet.rs`) only shows them and takes keys. A new property is one field and one arm of `apply`; never write the document from the sheet.
- **A run with nothing named never shows the start dialog.** `App::boot` opens the home workbench, or — while either of the two workbenches is wanting (`App::workbenches_wanting`: not set, or its folder gone) — raises the workbenches dialog (`ui/prefs.rs`) *required*: no click or key closes it but setting both, and a second `esc` quits. shapes works in two workbenches, home and personal; `App::set_workbenches` is the only writer of either, the dialog only takes two paths, and the environment's `HOME_WORKBENCH` / `PERSONAL_WORKBENCH` (read once, in `main`, and handed in) come before the config's. `ui/start.rs` is still there — its folder browser is the import's and the exporter's, and a file named on the command line skips all of this — but nothing arms it at startup any more. `:workbench <path>` and `shapes <folder>` still open any folder; that is deliberate for now, not an oversight.
- **A question is a dialog, never a line on the footer.** Quitting, closing a tab or replacing the session over unsaved work, every delete, and a draft found at the start are `Confirm`s, and every one is asked by `ui/ask.rs`: answers as rows, each with its letter, picked by the letter, `enter`, or a click. `App::ask` raises it, `App::question` is the one place a question's words and answers are said, and `App::answered` the one place an answer is carried out — a key and a click both end there. A key that is no answer leaves the question up; `n`, `esc` and a click off the dialog do nothing. It opens on the answer that loses nothing (saving; keeping what would go from disk) and on delete for a shape, which `u` puts back. Do not put a question back on the footer: a mouse cannot answer it there and a hand that does not know vim does not look there.
- **Auto-save writes a draft, never the diagram's file.** `draft.rs` keeps one draft a running session in a folder beside the config file — not in a workbench, where a `.json` is a row and home is shared. `App::draft_wait` is asked once a turn of the loop in `main.rs` and is where a change is noticed, against a baseline of its own (`draft_seen`) and not `dirty()`: saving one workbench file calls the whole session saved. `:w` keeps the draft, `:wall` and a quit clear it, and a run that ends in a panic or an error writes it once more (`App::keep_draft`). A draft whose lock nobody holds is offered at the next start (`App::offer_drafts`); restoring it writes nothing but this session's own draft, and leaves the work unsaved. Do not make the timer write to `Tab.source` or `App.path`.
- **A save is a rename.** `persistence::write_atomic` writes beside the file and renames over it, for diagrams, the config and drafts alike; the file beside it is hidden and not a `.json`. Do not go back to `std::fs::write` for anything a crash must not cut short.
- **The header's first row is the menu bar, always.** `App::closed_bar` draws it every frame and `App::open_app_ctx(word)` makes the same bar with a menu open under a word, so the two are one layout. The workbench's button, the file's name and the tabs start on the row under it; the diagram starts two rows down at least. Promote (`U` in the workbench panel) is a move by the move's own path (`App::workbench_move_saying`), only from the personal workbench, and never over a file home already has.
- **The diagram on screen is `App.doc`, not anything in `App.tabs`.** A tab holds its layers parked in slots — one for a freeform tab, five for an architecture one — and the slot of the layer on screen is an empty placeholder until you switch away. `App::layer_docs()` gives the current tab's diagrams with the one on screen in its place; `App::workspace()` assembles the whole file. Each layer has its own cursor, camera and undo, and that is deliberate.
- **`layer` means two things in the code and one in the app.** `ontology::Layer` is one of the five (and `Sketch`). `model::LayerDef` and `Element.layer` are *drawing* layers — the z-order stack, `:stack`, `ui/layers.rs`. The user is only ever told "layer" for the first and "drawing layer" for the second; keep it that way in anything they read.
- **A relationship has no cardinality field.** Its two ends are the cardinality (`End::ExactlyOne` … `ZeroOrMany`). Adding a field would give it something to disagree with.
- **A reference to something deleted stays, in red.** Deleting an element does not reach into another layer to tidy its references: that layer has its own undo. `Document::referred` reports it gone and `:lint` goes to it.
- **An old architecture file opens as a freeform sketch.** That is `legacy.rs` keeping the picture and dropping a vocabulary that has no honest translation — not a failed migration.
- **A shape is matched to a Foundry export by its `rid` and by nothing else.** `Element.rid` is saved with the shape; `ui::known` reads what a shape is known as off the shape, every time. Do not match on a name or an API name "to be helpful", and do not bring back a map kept beside the document: a hand-drawn `Customer` is not the export's until someone gives it the RID, and `e` must work on a diagram opened from a file.
- **`:import` of an ontology export leaves the open tabs alone.** The export is the workbench's — a copy kept as `foundry.ontology` in its folder (not a `.json`, so it is not a row), read when the workbench opens — and it draws nothing, so it replaces nothing and asks nothing about unsaved work. A second import is an update: "take" changes an open diagram as an undo step and rewrites a file that is not open. That write is deliberate.
- **The workbench lies over the diagram unless it is pinned.** Not pinned it was raised to fetch something: it is drawn over the canvas, which does not move, and a click beside it hides it. Pinned it is a column of the layout, the diagram beside it is used as usual, and `State.blurred` says which of the two has the keys. Do not make the unpinned panel take room from the diagram again.
- **A click in the workbench only selects a diagram or a shape.** The second click of a double brings it in (a diagram opens; a shape is `i`, and `i` draws the lines it has to what is already there), ctrl+click is `enter` on a shape, and a folder or a group still folds on the click.
- **A diagram's row in the workbench answers the button coming up, not going down.** Every other row answers the press. The row is held in between so that it can be dragged onto a folder (`App::bench_drag`); let go where it was pressed, it is the click it always was.
- **A type the export no longer defines is still drawn.** `Index::gone` is the one place it is judged; `App::problem_list` and `:lint` read it. Advisory, like every other rule.
- **`:add service` works on the data layer.** The view narrows the *palette*, never the command; `:lint` lists the element as outside the view.

- **Selecting text with the mouse needs shift held.** The app captures the mouse (`EnableMouseCapture` in `main.rs`) so that clicks reach it — and reach it through tmux, which otherwise keeps a right-click for its own menu. Do not remove the capture to "fix" text selection. `App::on_mouse` is the one place it is handled: click selects (on the empty canvas, deselects), double click is `t`, drag moves a shape by its inside, resizes it by a corner, bends a line or moves the canvas, a hovered shape's arrows open or connect, a press anywhere else on its outline pulls a line attached there (`App::pull_at`; a place on the outline is a `model::Port`, and `shapes::rim` is what the outline is asked of — do not bring back the four fixed points), the end of the focused line moves anywhere along its shape's outline, ctrl+click picks a shape and ctrl+drag on the empty canvas boxes some (`v` and `space`, pressed for the mouse by `App::tap`; while picking, `App::picking_mouse` is the whole of what the mouse does), right click raises the context menu on a shape or a line and is `a` on the empty canvas, the wheel scrolls a list — the list, not its selection: `chrome::Scroll` keeps the two apart, and a click or a key is what picks — and on the diagram moves the view a row a notch (two fingers on a trackpad; it was off for a while because a trackpad sent it by accident, and was asked for back — keep the step that small, and keep it off while the button is down).
- **The cursor can be `None` with shapes on the diagram.** A click on the empty canvas takes it off everything (`App.rested` remembers where it was) and the next key puts it back. Code that reads `self.cursor` already has to handle `None` for an empty diagram; this is the same case. A mouse action that does what a key does goes by that key's path and is gated by its `avail` in the command table. A drag is one checkpoint, taken when the pointer first moves.
- **A dialog's `drawn` field is written by its draw.** `palette::State.drawn` and `start::State.drawn` record where each pickable row or picture was put, for a click to read back. That is deliberate — only the draw knows — and it is the one thing a draw is allowed to write.
- **A frame has no layers, no references and no planes.** `R`, `gs`, `gl`, `gx` and `gV` are refused on one, each with what to do instead. A shape copied or pasted onto a frame loses its `refs`: they named things on another tab's layers. Its legend is the key to the five colours and turns to nothing.
- **A frame's line shows a verb the file does not hold.** `Document::caption` asks `ontology::says`; the draw.io export writes the verb so the file reads, and the import drops it again.
- **`:lint` on a frame says what the workbench's layers do not have, and the header does not count it.** A frame may be drawn ahead of the model. `App::not_borne_out` is the one place it is judged. The schema's checks are skipped on a frame for the same reason.
- **A picture is saved under `~/shapes/<workbench>` unless told otherwise.** `App::renders_folder` is the one place that is decided — the export dialog and the planes exporter start there — and the folder is made only when something is written into it. A path typed after `:export` or `:render` is used as typed.
- **A refused relation is still drawn.** That is the design; the mark and `:lint` are the enforcement.
- **A grouping has no member list.** Membership is by position. Dragging in is joining.
- **Dragging a shape into a box makes no relation.** What it says — *is provisioned in*, *is located in*, *is on* — is read off where it is drawn (`Document::held`) and shown by `gs`, `:lint` and `--check`. Do not store it, and do not derive a span through *is part of*: a subnet of a network across two zones is in one of them.
- **A line's centre label is not always half way along it.** `Document::label_spots` is the one place it is put: half way, unless that is on another line, label, shape or junction, and then the nearest clearer place on its own line. A `label at` or a dragged label is the user's and is never moved; `auto` in the dialog is `None` in the file. A surface that draws every label asks for the spots once (`label_point_in`).
- **A dot on a line is a junction, and it is not stored.** `Document::junctions` finds where two lines of one kind with a shape in common part after running together; the canvas and both pictures draw it. No dot where lines cross, and none where lines with no shape in common overlap.
- **A region is not inside a network its centre falls in.** `held` asks for all of a shape; `members` takes the centre, for moves. A box partly over another spans it or says nothing, and an overlap the rules have no pair for is not marked.
- **`?` is refused inside the manual.** The manual owns the keyboard; `q` closes it first.
- **`Relation::notation()` is the only place a relation's look is decided.** A plain link carries its own; every other kind's is the kind's. Read it; never read `kind.notation()` directly in a renderer.
- **The PNG renderer draws cells, not shapes.** That is the design: the file is the terminal's picture. Resist redrawing at pixel resolution.
- **Labels are escaped twice in the draw.io export.** Once for HTML (the cell is `html=1`) and once for the XML attribute; draw.io unwraps both.
