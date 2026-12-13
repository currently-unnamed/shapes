# shapes

Enterprise architecture, driven like vim: one key per action, everything on the keyboard, the whole diagram on screen. A model here is one enterprise seen **five ways** — its **data**, its **infrastructure**, its **ontology**, its **applications** and its **business** — each a layer with a handful of kinds and its own kind of line. You put down entities, nodes, object types, services and processes, join them with lines that *mean* something, say what each rests on in the layers beneath, and the tool tells you when a line says something an architect would not — without leaving the terminal.

This README is the user's guide: how to build and run it, how to get help while you're inside it, and a tour of the workflow. `DESIGN.md` is the architecture and the reasoning; `AGENTS.md` is for anyone (or anything) changing the code.

---

## Prerequisites

- **Rust** — a recent stable toolchain (the crate is on the 2024 edition, so **Rust 1.85 or newer**). Install from <https://rustup.rs>.
- **A truecolor terminal with a font that has braille.** Every modern one qualifies: Ghostty, Kitty, WezTerm, Alacritty, iTerm2, Windows Terminal.

Nothing else. No accounts, no network.

---

## Build & run

```sh
cargo build --release
cargo run --release                          # the title screen, then a dialog: a new diagram, or open one
cargo run --release -- diagrams/example.json # opens a file
cargo install --path .                       # puts `shapes` on your PATH
```

Two headless modes print and exit:

```sh
shapes --version              # the version
shapes --check diagram.json   # lint a file, every layer: relations and references the rules refuse, elements off their layer
shapes --ontology             # the whole ontology as JSON — layers, kinds, relations, references, rules, idioms
shapes --render d.json out.png [--tab N] [--layer <name>] [--px 20] [--font <path>] [--draft]   # one layer of one tab as a PNG, on its sheet
```

`cargo test` runs the suite. The source is hand-formatted; please don't run `cargo fmt` over it.

---

## Getting help while you're in the app

You are never more than one key from help:

- **`a` / `:add`** — the **palette**: a search over the kinds of shape the layer offers, with a braille picture of the picked kind, at its own proportions and in its layer's colour, beside what it is.
- **`?`** — the **command menu**. Every command, with the ones you can use *right here* in colour and the rest dimmed with the reason they're out of reach. This is the most useful key to learn: it always answers "what can I do from where I'm standing?", and pressing a command's key inside the menu runs it.
- **`:help`** (or `:h`) — the **manual**. `:help <topic>` jumps to a page: `:help layers`, `:help relations`, `:help references`, `:help service`, `:help request`. Every kind of shape and every kind of relation has a page, generated from the ontology. Follow `|links|` with `Tab` and `Enter`; `^o` goes back; `q` closes. With the mouse: the wheel scrolls, a click on a link follows it, and `contents`, `back` and `close` are on the title strip.
- **The footer** — the bottom line shows the few keys that act on whatever the cursor is on *right now*. It stays short on purpose; `?` is the full list.
- **`:`** — the command line. `Tab` completes command names, kinds of shapes, layers, idiom names and file paths. It is reachable from anywhere — every mode, every panel, the manual, the start dialog — except while a label is being typed, where the colon is text and `Esc` is one key away.

If you get lost: **`Esc`** backs out of whatever you're in, one step at a time.

If something looks wrong: **`:debug`** opens a panel down the right-hand side with the app's state, live — the mode, what the cursor is on, the tab, the camera, the last keys pressed and what the command table made of each. `:debug` again closes it. Include what it says in a bug report.

---

## The ink

The diagram is drawn in one of two inks. **Lines** is the default: box-drawing line art — `┌─┐`, the arc corners `╭╮╰╯`, the diagonals `╱╲`, heavy, double and dashed rules — the characters every terminal draws itself, so a line is a line and a screenshare can follow it. Every shape is a stencil exact to the cell — a stadium for an ellipse, a cylinder with a rim, a scalloped cloud, a note with its corner folded, a document on a wave, a cube, block arrows — closed, symmetric where the shape is, and the same every frame; one too small for its picture is drawn as its box. A line that meets a box becomes a tee, an orthogonal route turns on a rounded elbow, and the ends are `▶ ▷ ◆ ● ┤ ⟩` and their kin. **Braille** is the other ink: dots at four times the resolution, curves that curve, and the look the tool started with. `:ink lines` or `:ink braille` switches, and the choice is kept in the config file beside the theme. The PNG rendering follows the ink; the clean picture never was braille.

Box drawing has a slash for a cell's own diagonal and nothing for any other slope, so a slanted line is runs joined by small elbows. Some terminals also draw the fifteen *diagonal segments* of Symbols for Legacy Computing (U+1FBA0–1FBAE), which carry a line from one row to the next in a single column: with them a link reads as one line at any slope, and a wide diamond or triangle has sides at its own slope and a point at each corner. `:glyphs rich` uses them, `:glyphs basic` never does, and `:glyphs auto` — the default — says rich for Ghostty, kitty, WezTerm and the VTE terminals and basic for everything else. If slanted lines show as boxes or blanks, `:glyphs basic`.

## Light and dark

The app has two palettes, gruvbox dark and gruvbox light, and everything on screen is drawn from one of them: the roles (text, hints, a panel's ground, the cursor's tint) and the accents (the cursor's yellow, a refusal's red, each layer's colour, the ten named paints). A file that says `aqua` looks like aqua on either ground; a hex is itself. The mode is chosen at start — `--light` or `--dark`, else the config file, else the `COLORFGBG` hint most terminals export, else dark — and `:theme dark | light | auto` switches it and keeps the choice. The export dialog opens in the mode's appearance; the draw.io file is always paper, so a named colour goes out in its light value. `:debug` names the mode and where it came from.

## The screen

- **The header** (top) — a **menu bar** along the first row, always there — the app's name, then File, Tabs, View, Shapes, Diagram, Workbench and Help. A click on a word drops its menu, over anything else that is up, with the rest of the app faded behind it; a click on the word again, `esc`, or a click elsewhere closes it. Under the name itself, open a workbench, save all changes (`:wa` — every open diagram to its own file), save all and quit (`:wqa`), quit (`:q`); and to the right of it File, Tabs, View, Shapes, Diagram, Workbench and Help, each a menu that drops under its word (`←` `→` or the pointer go along the bar): every `:` command there is, named in a word or a few with the command beside it, and one that takes a word from a short list (Grid, Theme, Layer…) a menu of those words in its turn; on the row under the bar, starting directly under the name, a `≡ workbench` button (a click shows or hides the workbench, as `W`), the file name (with `●` when there's unsaved work), the tabs — which wrap onto further rows of the header when they do not fit, never running under its right-hand end — and after them a `+`: click it, type a name and select a kind on the dialog `^t` also opens, press `Enter`, and a new diagram file is made and opened as a tab (`:newdiagram <name>` makes an architecture one) — in the workbench's folder, or with no workbench the folder the app was started in. At the right of the row under the menu bar, a red `⚠ n` if anything on *any* layer is something the rules refuse, and the layer of the element under the cursor. How much is drawn — `N elements · N relations` — is at the bottom left of the diagram, just above the footer.
- **The legend** (bottom right, over the diagram) — *Architecture Layers*: a stack of the tab's five layers, business on top and data at the bottom, each a bar of its own colour, which is also what the colours on the diagram mean. The layer on screen is at full strength and marked `▸ ◂`; the number beside a layer is how many shapes are drawn on it. `gk` (or `:legend`) folds it to a single chip that still names the layer on screen, and opens it again. A click on a bar turns to that layer; a click on the title, or the chip, folds and unfolds. Under the bars is a button, **export planes…** (`gx`): the planes exporter, where you tick which layers stand over one another, pick a format (png, svg, pdf, html), a folder and a name, look at the result (`p`) or write the file (`enter`). The folder starts as the workbench's (or the one the open file is in) and is picked by walking to it: the folder row opens the folder browser — `enter` into a folder, `h` up, `space` or the **Here** button for the one you are looking at — and picking a picture already there takes its name and format, to write over it. The dialog's buttons light under the pointer and push in while the mouse button is down; they act when it comes up on them, so sliding off first cancels. It says how many links are kept through the layers you left out; those are drawn dashed, each saying what it is *linked through*. A freeform tab has no layers and no legend.
- **The diagram** — shapes in braille, coloured by layer, over faint dots that mark the canvas (`:grid` toggles them; `:diagram` sets their spacing and colour, the ground, the page and the diagram-wide looks). The cursor's element is yellow.
- **The footer** (bottom) — the keys live for the thing under the cursor; the command line; questions; messages.

There is no free cursor. The cursor is always **on an element**, and `h j k l` hop to the nearest element in that direction. A count hops further: `3l`. The view follows the cursor, moving as little as it can.

**The mouse** does what a hand on one expects. A **click** stands on the shape or the line under the pointer (or, on the legend, turns to the layer clicked, and on a tab's name in the header, to that tab); a click on the **empty canvas** deselects — the cursor comes off everything and every shape is its own colour again, until the next key puts it back where it was — and a **drag on the empty canvas** moves the view, the diagram coming with the pointer. **Hovering** a shape gives it an arrow off each side: **click an arrow** for a new shape that way, already related (it is `o`), or **drag an arrow** to pull a line out of the shape — it follows the pointer — and let go on another shape to join the two, with the picker asking which kind of line. A line can also be pulled from **anywhere on a shape's outline**: the place under the pointer is marked `×`; **press there and drag** to another shape, and the line is attached where it was pressed and at the place on the other shape's outline nearest where it is dropped — marked `×` while the line is over that shape. The line is made at right angles, and while it is pulled it is drawn as it will be made: straight out of the side it leaves and straight into the side it arrives at, going round where it has to (set `route` on its sheet to make it straight or curved). Each end keeps its place on its shape when the shape is moved or resized. To move where a line meets a shape, click the line and then **drag its end**: it goes along the shape's outline in the cell the pointer is in (or the nearest of the outline to it), and stays attached there; pressed a cell beside the end, the end stays that far from the pointer. A **double click** on a shape types its label, and on a line the label of whichever of its three nodes — tail, middle, head — is nearest the pointer; a **drag** on the inside of a shape moves it and whatever is inside it, and a drag on a line bends it (see *Relations*); a line's label longer than 32 cells is **cut short on screen**, ending in `…`, and shown whole in a small panel while the pointer rests on it or the cursor is on that node of the line (exports and renders have every word); a **drag on a line's label** moves the label and leaves the line where it is, as `T` does; a **drag on a corner** resizes it, the opposite corner staying where it is; **ctrl+click** on a shape picks it, or puts it back — it starts picking, as `v` does, with the shape the cursor is on — and **ctrl+drag on the empty canvas** pulls out a box that picks every shape wholly inside it; while picking, a drag on a picked shape moves the picked set and a click on the empty canvas stops the picking; a **right click** on a shape or a line raises a **menu** of what can be done to it — properties, label, a connected shape, what it refers to, copy, delete — each shown with the key that does the same, and a right click on the empty canvas raises a menu for the diagram — add a shape *there* (exactly as `a`, centred on the place clicked), render a preview (`V`), render the planes (`gV`), or render only some of the planes (`:planes data ontology business`: the layers named — add a file name, `:planes data ontology out.svg`, to write it there as an export instead of opening a preview, and `shapes --render <file> out.png --planes --only data,ontology` does the same from the shell; and two things joined by way of a layer left out are still joined, by a dashed riser that says *linked through* it); and the **wheel** — two fingers on a trackpad — does nothing on the diagram: drag the empty canvas to move the view. While a label is being typed, a click anywhere off that shape — or, for a line's label, off that line — finishes it and keeps what was typed, so a shape just added can be left unnamed by clicking away. In every list — the palette, the pickers, the workbench, a folder — the wheel moves the list and leaves the selection where it is: a click or a key picks. In the palette a click picks a row and a double click adds it; in the relation picker the wheel moves through the kinds, a click on one draws it, and a click off the picker backs out; in the start dialog a click on *new* or *open* turns to it, a click picks the kind of diagram and a double click submits the form, and in its folder a click stands on a row, a double click goes into the folder or opens the file, and the wheel moves through the rows. In any dialog, whatever a click would take — a row, a tab, a field, a swatch, a picture — is **tinted while the pointer is on it**, and so is a bar of the *Architecture Layers* in the corner; the tint is not the pick, which stays where the keyboard left it until you click. A whole drag is one undo step. Nothing here is something a key cannot do. The app asks the terminal for the mouse, so a click means the same thing inside tmux as out of it (tmux hands the mouse to the program in the pane once it has asked; with `set -g mouse on` and the default bindings nothing needs changing). The price is the terminal's own: to select text with the mouse, hold `shift` (`option` in some terminals) while dragging.

---

## The first minute

```
:add            the palette — type what you mean (a "server" finds Node), enter adds it
Customer        type the label, then esc
o               a NEW shape off this one, already related: pick its kind in the palette,
                then (on an architecture tab) the kind of relation, then type its label
gl              the next layer of the tab — the legend, bottom right, says which
R               what this shape refers to on the other layers: pick it, enter
:w flow.json    save
```

That `o` is how most of a diagram gets drawn: stand on a shape, open the next one off it. `^h ^j ^k ^l` do the same in a direction, `^y ^u ^b ^n` at a corner, and the new shape lands that way, joined handle to facing handle. Two shapes that already exist are joined by hand: `Enter` takes hold of a relation, `h j k l` carries it to the other shape, `Enter` drops it and the picker asks which kind.

To look round a finished one first: `:idiom stack` stamps a small model on all five layers — two entities, a database, two object types, a service behind an API, a task — with every reference between them. `gl` turns through the layers and `gr` follows a reference down.

---

## Tabs: three kinds of diagram

The file holds every tab, the way a draw.io file holds pages. A tab is one of three kinds, chosen when it is made, and it stays that kind:

- **architecture** — a model in five layers. The default: it is what the tool is for, and what `Enter` alone makes.
- **frame** — some of a model on one diagram: shapes of any layer side by side, and what crosses layers drawn as a line. See [Frames](#frames).
- **freeform** — plain shapes, like a whiteboard. No ontology, nothing refused. For brainstorming before anything has a kind.

A **right click on a tab's name** raises a menu: rename (`gn`), close (`gc` or `^w`, `:tabclose` — with unsaved changes a dialog asks: `s` save and close, `y` close without saving, `n` or `esc` keep it open — `j`/`k` and `Enter`, or a click, pick an answer). `^t` makes a new tab: its dialog asks for the name and the kind (type the name, `↑`/`↓` or a click selects the kind, `Enter` makes it — the name is required, `Esc` cancels). `:tabnew freeform notes` does the same in one line (`:tabnew frame overview` for a frame). `gt` / `gT` move between tabs, `:tab N` jumps, `:tabs` lists, `:tabrename <name>` renames, `:tabclose` closes (asking if the diagram is unsaved).

---

## The five layers

An architecture tab is one model seen five ways. Each layer is a diagram of its own — its own shapes, its own lines, its own cursor, view and undo — and each answers one question:

| layer | the question | the kinds | the lines | what a line carries |
|---|---|---|---|---|
| **data** | what is stored | entity, schema | identifying and non-identifying relationships | a cardinality at each end, in crow's-foot notation |
| **infrastructure** | what it runs on | node, database, storage, dataset, artifact, gateway, data connection, external network, transform, network, datacenter, location, account, organization, workspace, project | network link, route, input, output, deploys | bandwidth and medium; protocol and port |
| **ontology** | what it means | object type, interface, action type, function, shared property, value type, object type group | link type, implements, extends, uses, an action's verbs | cardinality, and the link's names |
| **application** | what the software does | service, microservice, monolith, serverless function, micro UI, API, topic, external system, system | request, publishes, subscribes, stream | protocol, method and path; the message and its schema |
| **business** | what the organisation does | process, task, event, decision, role | sequence, trigger | the condition a sequence is taken on |

Turning to a layer says what it is, on the footer, in that layer's own colour. `gl` and `gL` turn to the next and previous layer, `3gl` to the third, and `:view <layer>` (or `:layer`) to one by name or prefix — `:view infra`. The palette offers only the layer's own kinds, plus a note and a caption; the picker offers only the layer's own lines, plus the plain link. That is the point of it: on the data layer nobody is choosing between a relationship and a firewall rule.

**The layers never connect.** A line joins two things on one layer, in that layer's terms — a relationship has a cardinality, a network link a bandwidth, a request a protocol — and a line from a service to an entity would have to be one of those and is none of them. Drawn anyway, it is marked and the reason says what to do instead: *refer* to it.

## References

What a thing on one layer has to do with a thing on a layer beneath it is a **reference**. A reference points down, to any layer beneath, and only the pairs in the table below may be made, each with what it says. Work realizes software; software applies the ontology; an object type is embodied by the database that keeps it; the database stores the entities. Four steps down, the data at the bottom referring to nothing. One kind of reference goes further than the next layer: where software is deployed. A service, a microservice, an API or a micro UI **runs on** a node and **sits behind** a gateway, and a function runs on a node — "this function runs on a lambda". Whatever a thing has to do with a layer further down is *derived* from those steps and never stored: a service applies an object type that a database embodies, so the service uses the database. That is what makes the five layers one model rather than five pictures.

`R` on a shape (or `:refer`) opens the **reference picker**: everything on the tab's other layers, layer by layer — what this shape may refer to first and lit, with what the reference would say; the rest dimmed with the reason. `Enter` makes a reference or takes it away, and the list stays open, since a service refers to several things. Its last lines are the other direction, which is never stored and always asked: what refers to *this*. Stand on a database and press `R` to see every entity stored in it and every service that uses it.

A reference is written under the shape that makes it — `⇢ orders-pg`, in the colour of the layer it points at — and never drawn as a line. `gr` follows one to its layer and puts the cursor on its target (`2gr` the second); `gR` comes back. With the mouse, a reference lights and underlines while the pointer is on it, and a click follows it.

| from | may refer to | and it says |
|---|---|---|
| process, task | service, microservice, monolith, serverless function, micro UI, API, external system | realizes |
| service, microservice, monolith, serverless function, micro UI, API | object type, action type, function | applies |
| service, microservice, monolith, serverless function, micro UI, API, function | node | runs on |
| service, microservice, monolith, serverless function, micro UI, API | gateway | sits behind |
| object type | database, storage | is embodied by |
| object type | transform | is constructed by |
| database, storage | entity | stores |
| transform | entity | outputs |

A **transform** is infrastructure: the code that builds data from data, Foundry's word for a step of a pipeline. Its inputs reach it along **input** lines on the infrastructure layer — from the database or storage that keeps the raw data, or from the transform before it — and it is not on the network, so nothing is cabled or routed to it. The dataset it writes is the entity it outputs; the object type it builds refers to it. An object type that is only ever edited has a transform and no dataset.

What a transform writes is drawn too: an **output** line from the transform to the **dataset** it builds, so a pipeline reads dataset, transform, dataset. A **dataset** is a named, versioned table — Foundry's dataset, a lakehouse table — and not the **storage** it sits in, which is the bucket or the volume; what it holds is an entity on the data layer, and an object type is embodied by the last one. A **data connection** is what a source system is read through — Foundry's Data Connection source: a network link or a route joins it to the source's database, an input line takes what it reads to the transform that syncs it, and an output line may land a dataset from it directly. An **account**, an **organization**, a **workspace** and a **project** say whose a thing is and who is given access to it, each drawn inside the one it belongs to: Foundry is an enrollment (an account) holding an organization, a workspace and a project; an AWS organization holds its accounts. `shapes --mock model.json source` writes a source system and the path its data takes into Foundry, to the dataset an object type is embodied by.

**Delivery** is work, and is drawn on the business layer: the process that builds and releases, and the tasks in it. What it makes is an **artifact** on the infrastructure layer — a container image, a package, a version of a Foundry Marketplace product — which the task or the process refers to (*delivers*) and which the software on the application layer refers to as what it *is packaged as*. A **deploys** line takes the artifact to where it lands: the node it runs on, or the **project** it is installed into. It is the one line that may end on a box.

What follows from two of those in a row is derived, shown in the trace (`gs`) and by `--planes`, and drawn only when asked (`--planes --derived`):

| from | to, further down | derived as | through |
|---|---|---|---|
| process, task | object type, action type, function | concerns | the software it realizes |
| process, task | node, gateway | is supported by | the software it realizes, where that runs on the node or sits behind the gateway |
| service, microservice, monolith, serverless function, micro UI, API | database, storage | uses | the object type it applies, where a database embodies it |
| object type | entity | is backed by | the database that embodies it, or the transform that constructs it |
| service, microservice, monolith, serverless function, micro UI, API | entity | reads and writes | the object type it applies, and what backs that |

References point down, at what a thing rests on, never back — the data refers to nothing. Like the rules for lines they are advisory: one the table refuses is kept, written in red, counted in the header and listed by `:lint`. So is one whose target has since been deleted: deleting a database does not reach into the data layer to tidy up — the entities that referred to it say so, and undo on the infrastructure layer mends it. `:help references` has the table as the app knows it.

---

## Frames

The five layers hold the model, and the planes (`gV`, `gx`) draw all of it. A **frame** is for part of it: a tab of one diagram on which shapes of any layer stand together, arranged by hand.

- **Each shape says its layer.** It is drawn in its layer's colour and carries the layer's name on its top edge — `data`, `infra`, `ontology`, `app`, `business`. The legend, bottom right, is the key to the five colours, with how many shapes of each the frame has.
- **`gf`** (`:frame`, or *Frame of this shape* on a shape's right-click menu) on a shape of an architecture tab makes a frame of it: the shape, everything it rests on and everything that rests on it, a layer to a row, each reference between them a line. The layers are not changed — a shape on a frame is a copy.
- **`^t` → frame** (`:tabnew frame`) makes an empty one, and **`F`** in the workbench panel a new file holding one. `a` offers every kind of the five layers; `i` on a shape in the workbench puts it on the frame, joined to what is already there; `e` lists what a shape connects to that is not there yet.
- **Two shapes of one layer** are joined by that layer's lines, as on the layer.
- **Two shapes of two layers** are joined by one of a frame's two lines, and the picker puts the one the pair allows first:

| line | joins | says | drawn |
|---|---|---|---|
| **reference** | a pair the references table above names | that pair's verb — *applies*, *is embodied by*, *stores* | solid |
| **derived** | a pair the derived table above names, the shape in between left off the frame | that pair's verb — *uses*, *is backed by*, *reads and writes* | dashed |

The verb is the line's label, read from its tail to its head — drawn the other way round it reads back (*is used by*). It is asked of the two shapes each time and not kept on the line; a label typed on the line (`t`) is shown instead. A pair neither table names is refused: drawn, marked, and listed by `:lint`, like any refused line.

`:lint` on a frame, once the rules refuse nothing, says which of its lines the workbench's layers do not have, and how many of its shapes are not in the workbench. Neither is counted as a problem. A frame adds nothing to the workbench's shapes: those are read from the layers.

---

## Rendering

`V` previews the current tab: a PNG in a scratch file, opened with whatever opens pictures on your machine, no questions asked. It is the *clean* picture, the way a desktop diagram tool draws one: white paper, a ruled grid, solid outlines, filled arrowheads, sans-serif labels. `:export` writes the tab as **blueprints**: that same clean picture on its sheet, one file for each layer that has anything drawn (`claims-data.png`, `claims-application.png`, each numbered *2 of 3*), or one file for a frame or a freeform tab. Bare, it opens the export dialog — PNG, SVG, PDF or HTML, with zoom, size, a transparent ground, border, grid, final or draft, and the appearance: `light` (black on paper), `dark`, or `blueprint` (white line on blue) — and `:export file.svg` writes the format the extension names, on paper and final. XML (draw.io), `.md` and `.json` write the layer on screen in one file. A **portfolio** is a folder of diagrams exported together: `:portfolio` (the folder of the file on screen), `:portfolio <folder>`, or `E` on a folder in the workbench opens the same dialog with a destination folder in place of the file — `~/shapes` when left blank — and writes every sheet of every diagram under the folder into a new folder named after it. Each sheet is numbered as evidence, on its title block (*PORTFOLIO audit · EVIDENCE 3 of 12*) and at the front of its file's name (`03-zone-infrastructure.png`). `:render out.png` writes the layer on screen as a picture — an export is always of one layer. It is not a redrawing: the cells, exactly as the terminal shows them, braille and all, are rasterised through a real monospace font, so what is on screen and what is in the file are one rendering. Most monospace fonts have no braille, so a small stack of fonts is tried per glyph, the way a terminal falls back. `\` presents the diagram alone on screen, framed the way the rendering is.

The words of a blueprint are drawn in **Shapes' own lettering** — Shapes Sans for names, titles and values, Shapes Condensed for kind tags, line captions and the title block's captions — defined in the source as pen strokes (`src/lettering.rs`), so no font is read from the machine and a PNG, an SVG and a PDF of one diagram are the same drawing everywhere. In SVG, HTML and PDF the words are also present as unseen text, so they can be searched and selected. A shape given a `font` of its own is still set in that font from the machine, and `:render`'s terminal picture is still set in a monospace font. Every picture is set on a **sheet**, as a drawing in a plan set is: a border, the tab's title above the diagram, room round it, and a **title block**. `:titleblock` (`:tb`) opens its dialog — the title, a description, the project, a revision and who drew it, and whether the block runs along the bottom (the default) or down the side, for a tall diagram. Those are the tab's and are saved with the file, so an architecture tab's five layers share them. The rest of the block is read when the picture is made and is never stored: the date rendered, the workbench, the file, the layer, the version of shapes, and the status. A preview (`V`, `gV`) is a **draft** and says DRAFT across the diagram; an export, a `:render` and planes written to a file are **final**, with the status cell filled. The export dialog's `status` row, or `--draft` on `shapes --render`, writes a draft to a file.

---

## Elements

**Add** with `:add` (the palette, a search) or `:add <kind>` to skip it: `:add entity`, `:add service`, `:add node`. Kinds are completed on `Tab` and resolve on a unique prefix. Every kind has a full name (`External System`), a slug you type (`external-system`) and a short tag drawn inside its box.

Every shape is of a **kind**, and a kind belongs to one of the five **layers** above. The palette offers the kinds of the layer you are on. `:add service` on the data layer still adds one — the tool never refuses — and `:lint` lists it as outside its layer. `:help layers` lists every kind with a line each; `:help service` says what one is for, which lines it can take, and what it may refer to.

**Plain shapes** are what a freeform tab is made of, the general palette any diagramming tool has: `box`, `rounded-box`, `square`, `circle`, `ellipse`, `triangle`, `diamond`, `parallelogram`, `trapezoid`, `hexagon`, `cylinder`, `cloud`, `text` (a label with no outline), and the flowchart and misc shapes — `predefined-process`, `document`, `internal-storage`, `cube`, `step`, `tape`, `note`, `card`, `callout`, `stick-figure`, `data-storage`, `delay`, `display`, `manual-input`, `off-page`, `block-arrow`, `double-arrow`, `and`, `or`. Each is drawn in braille and exported to draw.io as its own shape. They mean whatever you write in them and the rules leave them alone: a line between two is a plain link whose look is yours. On a layer of the architecture only `note` and `text` are offered — a comment on a model is never out of place, but the palette there is limited on purpose, so that what is drawn is a model.

**Add** a shape on its own with `a` (or `:add`): the palette, and the new shape lands by the cursor, unconnected. **Label** with `t` — text (esc or enter when done). The text tab has the label's look: `bold`, `italic`, `underline` (the terminal's own, and the family's own faces in the pictures where it has them, faked where it does not), `text colour`, a `label band` under it for a label on a busy line or the grid, `wrap` (off cuts it to one line with an ellipsis), `label width` in cells (blank is the shape's inside, wider spills outside), `padding` in cells kept clear of the edge, `font`, `size`, `align` and `valign`. **Place the label** with `T`: `hjkl` drag it anywhere, outside the shape too, `HJKL` four cells at a time, `0` puts it back, `esc` leaves it; the same on any of a relation's three labels, and every export honours it. **Configure** with `c`, on a shape or a relation, always (or *Properties* on the right-click menu): a small dialog right beside the thing, in three tabs — style, text, arrange — a name and a value a row, closed by `esc` or a click anywhere off it. Every property is there, each in its own unit — the label as text, the kind as a kind of shape, x, y, width and height as whole cells, and how the label is set: `align` (left / centre / right) and `valign` (top / middle / bottom), which the screen honours, and `font` (any family on this machine, cycled or typed by prefix) and `size` (px), which `:render` honours, since a terminal has one font; on the style tab, `look` (the eight fill-and-line pairs every diagram tool offers: paper, grey, blue, green, orange, yellow, red, purple), `fill` (`auto` for the layer's own colour, `none`, or any colour), `outline` (off leaves the fill and the label), `colour` for the line (a palette name or any hex, or blank for the layer's own; `Enter` on any colour field opens the picker: the palette, recent colours, and a swatch grid), `line` (solid, dashed, dotted), `stroke` (1 to 3 dots) and `opacity` (10 to 100 %). On screen a fill is a tint of its colour under the shape and opacity fades the shape toward the ground; a grouping's fill is a paler tint, a grouping inside it has the ground again, turn about, and where two groupings overlap with neither inside the other the overlap is hatched. The exports fill, dash and blend for real. `j`/`k` pick a field, `i` steps in, type, `esc` leaves it, and the diagram behind changes at once; `h`/`l` cycle a kind; `t` goes straight to the text. Each field left is one undo step. **Move** with `H J K L` (a count moves further), or four cells at a time with `^H ^J ^K ^L` (shift+ctrl); relations follow, at their ports. Terminals that speak the kitty keyboard protocol (kitty, WezTerm, Ghostty, iTerm2, Alacritty) tell shift+ctrl from ctrl; in one that does not (Terminal.app), `^h ^j ^k ^l` on the diagram are the move too, and linked shapes come from `o`, the corners `^y ^u ^b ^n`, or `i` then a side. `:debug` says which kind you have. **Lean** with `<` `>` (sideways) and `{` `}` (up and down), a cell each way, a count further, inside the shape too: a rectangle becomes a parallelogram, and any shape leans the same way; `skew x` and `skew y` on the arrange tab set them in cells. The draw.io file gets a parallelogram for a sideways lean. **Resize** with `- = _ +`, or **step into** the shape with `i`: a handle appears on each side and corner of its box. A handle is a *port*, where a relation attaches, and it is also what you drag. `h j k l` walk the handles; `Enter` on an open one takes hold, then `h j k l` drag it a cell and `^h ^j ^k ^l` (or `H J K L`) drag it four, `Esc` lets go. On a handle with a relation attached (a ring), `Enter` picks up that end: walk to an open handle and `Enter` places it, `Esc` puts it back; `x` disconnects it. `^h ^j ^k ^l` on an open handle open a **linked shape** on that side, `^y ^u ^b ^n` at that corner, and `o` out of whichever handle you stand on; the add dialog then shows a compass, and the direction can still be changed there with the same chords, or `Tab` onto the compass and `h j k l` / `y u b n`. `Esc` steps back out. **Delete** with `d`, or the delete or backspace key — it asks first, in a dialog naming what goes: `y` or `enter` deletes, `n` or `esc` keeps it, and a click on either answer gives it; on a relation those two keys remove it, as `x` does. **Copy / paste** with `y` / `p`. **Undo / redo** with `u` / `^r`; every edit is one step.

Every layer has a **box to draw around things**, and it has a name of its own: a **schema** (data), a **network**, a **datacenter**, a **location**, an **account**, an **organization**, a **workspace** and a **project** (infrastructure), an **object type group** (ontology), a **system** (application), a **role** — a lane (business); on a freeform tab, a plain **grouping**. It is a dashed box, and whatever is drawn inside it moves with it — membership is by position, so dragging an element in is how it joins. A box takes no lines of its own: the things inside it do. A network is the exception: two networks are linked.

**Where a shape is drawn says where it is.** A shape wholly inside a box says something of the box, by the two kinds, and a box drawn partly over another spans it. Nothing is stored and no line is drawn: drag the shape out and it is unsaid. `gs` on a shape lists the boxes it is in; `:lint` goes to a shape inside a box that cannot hold its kind.

| the box | what is inside it | and it says |
|---|---|---|
| schema | entity | belongs to |
| network | node, database, storage, gateway, data connection | is on |
| datacenter | node, database, storage, dataset, artifact, gateway, data connection, transform, network | is hosted in |
| location | node, database, storage, dataset, artifact, gateway, data connection, transform, network, datacenter | is located in |
| account, organization, workspace, project | node, database, storage, dataset, artifact, gateway, data connection, transform, network | is provisioned in |
| account, organization, workspace, project | location | is used by |
| account | organization | is part of |
| organization | account | is part of |
| account, organization | workspace | is part of |
| account, organization, workspace | project | is part of |
| object type group | any ontology kind | is grouped in |
| system | any application kind | is part of |
| role | process, task, event, decision | is done by |
| schema, network, datacenter, location, account, organization, workspace, project, system, role | a box of the same kind | is part of |
| datacenter, location, account, organization, workspace, project | a network drawn partly over it | spans |
| location | an account, an organization, a workspace or a project drawn partly over it | spans |

**Pan** the view without moving the cursor: `zh zj zk zl` a step (a count: further), `zH zJ zK zL` half a screen, shift+arrows the same, or `zv` for a view mode where `hjkl` pan freely until `esc`. The view stays where you put it until the cursor next moves; `zz` brings it back. **Find** things with `f` (every element wears a letter; press one), `/` (search labels; `n`/`N` step), `gg`/`G` (first / last, reading order), `zz` (centre the view).

---

## Relations

The quickest way to draw is `o`: on a shape, it opens a new shape off it, already related. The palette asks the kind of shape (the ones that can take a specific relation from here lit, the rest dimmed), then on an architecture tab the picker asks the kind of relation, and then you are typing the new label. On a freeform tab there is no picker: a plain link is drawn.

Two shapes that already exist are joined in two moves. `Enter` on an element takes hold of one; `h j k l` (or `f`) carries it to another element — the line follows, dashed; `Enter` drops it. `Esc` lets go.

Dropping opens the **picker**: the lines of the layer you are on, the ones the rules allow between *these two* elements first and lit, the rest dimmed with the reason. The first lit row is the most specific line the rules permit, so `Enter` twice draws the best line. A dimmed row can still be chosen — the tool never refuses a line. It is drawn, marked `⚠`, and `:lint` lists it.

A relation is a stop on the walk like any shape: `h j k l` land on it, at the middle of its line, and carry on from it. On one:

| key | does |
|---|---|
| `Enter` or `r` | change its kind |
| `x` | remove it |
| `t` | label it |
| `s` | the shape of the line: straight → orthogonal (right-angled) → curved |
| `b` | bend it: a break where the cursor is on the line, in hand — `hjkl` drag it, `b` adds another, `tab` the next, `x` takes one out, `0` straightens, `esc` done |
| `c` | its properties: its kind and look, its three labels, its ports, and `reverse` |
| `Tab` | its next node: tail, centre, head — each with its own label |
| `gd` | go to the element at this end (`^o` comes back) |
| `^o` `^i` | back and forward along where the cursor has been, as in vim — every jump and click on a shape, and every turn to another layer or tab (a key, the legend, a tab's name, a reference followed); one list across the whole app. In a terminal without the kitty keyboard protocol `^i` arrives as `Tab`, so only `^o` is there |
| `Esc` | back to the element |

`c` on a relation opens its properties: its kind and its look — a `look` preset for the line colour, `route` (straight; orthogonal, which leaves along the longer axis, turns, crosses and turns in, with `elbow` on the arrange tab setting where in cells from the tail; curved), line (solid, dashed, dotted), width (1 to 3 dots), either end (arrows, triangles, diamonds, dots, and the entity-relationship ends), `end size` (small, normal, large), colour, and `opacity`; its three labels, with their own `font`, `size`, `bold`, `italic`, `text colour` and `label band`, and `label at`, where along the line the centre label sits — `auto` (half way, or the nearest place clear of other lines, labels and shapes) or a per cent that keeps it there; and, on the arrange tab, the port at each end and `reverse`, which swaps the ends of a line drawn the wrong way round. A kind gives the look its default, and a setting made here becomes the relation's own.

**Bending a line.** A line is led through its bends, tail to head. A right-angled line stays right-angled while it is — each stretch between two bends is one corner, so moving a bend moves two legs and every angle stays square — and any other line runs straight from bend to bend. With the mouse it works as in a desktop tool: press on a line and pull. On the middle leg of a right-angled line the leg slides across and nothing else changes; anywhere else a bend is made where you pressed and follows the pointer; on a bend, that bend moves. The end beside the bend in hand comes with it: it lets go of the handle it was held at and, on a right-angled line, leaves its shape level with the bend, sliding along the shape's edge as you drag — so a leg pulled level with a shape runs straight out of it instead of jogging to reach the middle of a side. A line's bends are marked on it while the cursor is on the line. They move with the line when both its shapes move together, and `:layout` drops them, since it puts everything somewhere new.

On the **data layer** the two ends of a relationship *are* its cardinality, in crow's-foot notation, and there is no other field for it. Each end is two marks: the one nearest the entity says how many at most (a bar for one, a crow's foot for many), the one behind it how few (a bar for one, a ring for none) — `exactly-one`, `zero-or-one`, `one-or-many`, `zero-or-many`. A relationship runs from the parent to the child and starts as exactly one parent to zero or many children; `c`, then `tail` or `head`, changes an end. It is solid if the child's key includes the parent's (identifying) and dashed if it does not.

Some lines carry something a look cannot say — a network link its **bandwidth**, a route its protocol and port, a request its protocol, method and path. They are fields on the relation's sheet, straight after its labels, and a line with no label of its own is labelled by what it carries: a link reads `10 Gbps`. `:lint` asks for a network link's bandwidth, because how much can pass is what that layer is there to say.

Every kind of line is described in `:help relation-kinds`, and each has its own page. The one lesson worth knowing first: **a line never crosses layers.** `:help rules` has the rest.

---

## Views, layouts, lint, idioms

- **`:view <layer>`** (or `:layer`, or `gl` / `gL`) turns an architecture tab to another of its layers; bare, it says which one this is. The palette and the picker follow.
- **`:layout`** arranges the layer by flow — columns by how far downstream things sit along their lines: parent to child, caller to called, this task then that. **`:layout kinds`** stacks it in rows by kind instead, for an inventory. Either is one undo step.
- **`:lint`** finds what the rules refuse — a line, a reference, a reference whose target is gone — and goes to it, turning to another layer if that is where it is. Then it says what each layer still wants beyond its lines: an entity with no primary key, a relationship with no foreign key behind it, a network link with no bandwidth, an object type with no title. The header's `⚠ n` is the whole tab's count, always.
- **`:idiom <name>`** stamps a worked shape — `erd` (data); `network` (infrastructure); `object-link`, `interface`, `action` (ontology); `request`, `events` (application); `process`, `value-chain` (business); and `stack`, the one that draws on all five and refers between them. An idiom goes on its own layer wherever you ask for it. Every one is built and linted by the test suite, so what it teaches is a shape the rules pass. `:help idioms` explains each.

---

## The diagram itself

`:diagram` (or `c` on an empty diagram) opens the properties of the diagram itself. **Style**: `rounded` gives every box corners; `sketch` draws every outline by an unsteady hand, deterministically, on screen and in every export; `shadow` puts a shade under each shape in the exports; `background` and `grid colour` set the two grounds. **Text**: the title. **Arrange**: the grid on or off, `grid style` (`auto` is dots on screen and ruled on paper; `dots` or `lines` say one way everywhere), `grid size` in cells (the density, on screen and in every picture), `page view` (the page's dashed edge on the canvas, and exports framed to the page rather than to the shapes), `paper` (US Letter, Legal, Tabloid, Executive, A0 to A7, B4, B5, 16:9, 16:10, 4:3, or `WxH` in cells), `orientation`, and a `page width` and `page height` that make it custom. Every colour field in the app is the same picker: ten palette names or any hex, typed, cycled, or chosen from the swatch grid with `Enter`.

## The data layer

The data layer is an entity-relationship diagram in its usual syntax. An **entity** is drawn as a box with a header and a compartment of rows, its **attributes**: a mark, the name, the type — `⚿ id  integer` for a primary-key attribute, `⇢ customer_id  integer` for a foreign key, `*` after a name that may not be null, `uq` after the type of a unique one. `P` (or `:props`) on an entity opens the **attribute browser**: `n` new, `r` rename, `t` cycles the type and `T` types one, `p` primary key (a key may be several attributes, so each is its own switch), `f` foreign key, `u` unique, `*` not null, `J`/`K` reorder, `d` delete. Relationships and their cardinality are under *Relations*, above. An entity refers to the database or storage it lives in.

## The ontology layer

The third layer is a data platform's ontology, in Palantir Foundry's own words: what the data *means*, between the data layer that stores it and the applications that use it. `:view ontology` looks at it. Its kinds: **object types** with their properties, **link types** whose ends are the cardinality (a bar for `one`, a crow's foot for `many`; one-to-many by default, crow to crow for many-to-many; the centre label is the link's name and the end labels the API name on each side; its properties hold its `description`, its `foreign key` and its `rid`, which are not written along the line), **interfaces** that object types `implement` and other interfaces `extend`, **action types** drawn as nodes of their own and joined by their verbs (`creates`, `modifies`, `deletes`, `links`, `unlinks`, `calls` a function), **shared properties**, **value types** and **object type groups**. What backs an object type is not drawn here: it is an entity on the data layer, and the object type refers to it.

An object type is its properties, so it is drawn as a box with a header and a compartment of rows: a mark, the name, the base type — `⚿ code  string` for the primary key, `✎` for the title, `✱` for a shared property, `[]` for an array, `‹Email›` for a value type, `*` for a required parameter. `P` (or `:props`) on an object type, an interface or an action type opens the **property browser**, docked down the right: `n` new, `r` rename, `t` cycles the base type and `T` types one, `p` primary key, `l` title, `s` shared, `[` array, `*` required, `v` value type, `a` API name, `J`/`K` reorder, `d` delete. The box grows to hold its rows. The properties dialog adds `api name`, `rid` (what a Foundry export knows the type by), `plural`, `description`, `aliases` (an object type's other names), `status` (experimental keeps its outline and is said in a word right under the shape, above its schema marker — and by a `~` on a property's row; deprecated fades with a `†`) and `visibility`.

Two exports pay for the view: `:export ontology.md` writes the diagram as a reference page — object types with property tables and the entity that backs each, link types with cardinality, interfaces with implementers, actions with parameters and rules — and `:export ontology.json` writes a plain definition in the SDK's casing (`apiName`, `primaryKey`, `baseType`). Draw.io gets real UML class cells. `:lint` and `--check` add the schema's own checks: no primary key, two of them, a title that is not a string, an unnamed link type, an interface nothing implements, an action with no rule.

## Drawing layers

Not the five layers of the architecture — those are what a diagram is *about*. These are what one diagram is *drawn on*: every shape and relation sits on a drawing layer, and they are a stack. Most tools hide that behind "to front" and "to back"; here `:stack` opens a browser like a picture editor's: the stack top first, each layer shown or hidden (`space`), locked or not (`l`), with what sits on it counted, the current one (where new things go, `Enter`) marked. `n` makes a new layer, `r` renames, `J`/`K` reorder, `d` deletes (its things drop to the layer beneath), and `m` moves the cursor's shape or relation, or the picked set, onto the selected layer. A hidden layer cannot be stood on; a locked one refuses every change with the reason. Within a layer, the properties dialog's Arrange tab has to front, to back, bring forward, send backward, the layer itself, a per-item lock, and snap to grid. None of it is written to the file until a second layer exists.

---

## Groupings

A grouping is a box drawn round other shapes, and membership is *where things sit*: a shape belongs to a grouping when its centre is inside the box. There is nothing to join and nothing stored — drag a shape in and it has joined, drag it out and it has left. Moving a grouping moves everything inside it. It draws open and dashed so what is inside stays legible.

`g` on a picked set wraps it: a box round their bounds, behind them, and the line opens to name it. `gp` goes up to the grouping the cursor's shape is inside, `gu` dissolves the one under the cursor — the box goes and what was inside stays where it is. The box `g` makes is the layer's own: a schema on the data layer, a network on the infrastructure, a role's lane on the business layer.

## Picking several elements

`v` starts picking; `space` picks the element under the cursor (or puts it back); `h j k l` move between elements as usual. Then `H J K L` move the picked set together (`^H ^J ^K ^L` four cells; relations to shapes left behind follow their moved end), `- =` and `_ +` stretch it narrower or wider and shorter or taller (places and sizes scale together, as when a desktop tool's group is dragged by a corner; a count stretches further), `y` copies it with the relations among it, and `dd` deletes it (`d` asks, and a second `d` is the yes; delete and backspace are `d` here too). `c` opens the properties of the set: only what the shapes share, with `mixed` where they differ, and a value set there is set on all of them at once — one undo step. Its arrange tab ends with the set's own actions: align left / centre / right / top / middle / bottom and match width / height, all to the first picked shape (the one the cursor was on at `v`), and distribute across / down, which keep the two ends and space the rest evenly. `Esc` stops picking.

---

## Files

| command | does |
|---|---|
| `:w [path]` | save — to the file opened, or the path given; on a tab the workbench opened, bare `:w` goes back to that tab's own file, its sibling tabs with it |
| `:o <path>` | open (asks if there is unsaved work; `:o!` doesn't) |
| `:wa` / `:wqa` | save every open diagram, each to its own file (`:wall`) — and then quit (`:wqall`; `:qwa` and `:xa` too) |
| `:newdiagram <name>` | a new diagram file, opened as a tab beside what is open (`:nd`; the `+` after the tabs) — in the workbench's folder, or with no workbench the folder the app was started in; a name already taken is refused |
| `:n` | start an empty diagram |
| `:q` / `:q!` | quit / quit without asking |
| `ZZ` / `ZQ` | `:wq` and `:q!`, as vim chords |
| `:export` | the export dialog: the tab as blueprints, one file a layer — png, svg, pdf, html; file, zoom, size, transparent, light / dark / blueprint, border, grid, final or draft. The file starts in `~/shapes/<workbench>` |
| `:import <file.drawio>` | a draw.io file as a new workspace of one tab. A file this app exported comes back with every kind as it was; anyone else's comes in as plain shapes and plain links wearing the lines they were drawn with. A shape it does not know is a box; a line with a loose end is left out and counted |
| `:import <export.json>` | a Palantir Foundry ontology export, told by what it holds. It draws **nothing** and replaces nothing — a real export is a tangle if drawn at once — and opens `:tree`. It needs a workbench open and is refused without one, because the workbench keeps it: a copy, `foundry.ontology` in the workbench's folder, read back whenever the workbench is opened, so `:tree`, `e` and `:lint` need no import the next day. What it defines goes into the workbench's shapes at once. A shape placed from it carries its description and its rows' descriptions — an object type its aliases too — and a link type is labelled with the API name at each end, its description kept in its properties (`c`). A shape placed from it carries its **RID**, saved with the shape — the only thing a shape is ever matched to an export by |
| `:import <newer.json>` | the same ontology, exported again: an update. It says what changed since the export before — types new, changed and gone, by RID, so a rename is a change — then asks about each type a diagram draws differently, one at a time (`k` keep, `i` take, `K` / `I` for all that are left). Taking brings every shape that is that type up to date: in an open diagram as an edit (`u` undoes, `:w` keeps), in a file that is not open by rewriting it. A type Foundry no longer defines stays drawn and is marked — the header's `⚠` counts it and `:lint` goes to it. A shape with no RID is never matched or changed; give it one in the properties dialog (`rid`) |
| `:import` | with no path: a folder browser, the start dialog's — `enter` on a file imports it |
| `:tree` | what the Foundry export holds: every object type and action, one group per type group, an object type's own actions and link types folded under it. Type to search; `enter` on an object type or an action starts a fresh architecture tab, on the ontology layer, holding just it; on a link, a tab with both its ends and the line |
| `e` | expand: on a shape picked from `:tree` or from the workbench's shapes, list what it is really connected to — in the export, or in the workbench's other diagrams — that is not on this tab yet; `enter` adds one, `a` adds all. A connection on the same layer is a line; one that crosses layers is a **reference**, never a line — the dataset that backs a Foundry object type becomes a storage on the infrastructure layer, which the object type is embodied by. What is said by where a shape is drawn is a **nesting**, and no line either: on a shape, the box it is directly in is drawn around it; on a box, what it holds is put inside it, the box and the boxes around it made larger if there is no room — a step at a time, the datacenter from the network and the location from the datacenter |
| start dialog → `workbench` | type a folder (a name, a path, or `~/…`) and press enter: it is made if it is not there, opened as the workbench and remembered; under it, the ones opened before |
| `:workbench <dir>` | the Architecture Workbench: a folder of diagram files, docked on the left as a live tree (`:wb`; `W`, `space w` or bare `:workbench` shows and hides it, or offers the folders opened before). `enter` opens a file's tabs beside the ones already open, `n` / `N` make a diagram or a folder, `F` a file holding a frame, `r` renames, `m` then `p` move, `d` deletes from disk (a dialog asks first, and opens on keeping it), `/` narrows by name, `g/` searches what is drawn inside every diagram (label, kind, API name, a property's name) and opens the file a hit is in. A diagram's row ends in the kind of diagram its file holds — `arch`, `frame`, `free`, one word for each kind of tab in it. Under the files, **Drag a diagram's row onto a folder** to move it there; a **right click** on a row raises a menu of what can be done to it — on a diagram: open, rename, move, mark deprecated (`D`: it stays and still opens, struck through in the list), delete, and new diagram or folder beside it. Not pinned, the panel lies over the diagram, which stays where it is; pinned, it takes its own column and the diagram moves over. Not pinned, opening something from the panel or clicking the diagram beside it hides it; pinned, it stays up and the diagram beside it is used as usual — a click on either side says which has the keys. Pin it with `P`, or the circle at the end of its title strip (`○` not pinned, `●` pinned). **shapes**: every distinct thing drawn anywhere under the folder, once, by layer then kind — object types under the Foundry export's type groups, and an action under each object type it manages (`→`/`←` show and fold them) — with a count when more than one diagram draws it — a click stands on it; a **double click** (or `i`) puts it in the diagram that is open, joined by the lines the export or the other diagrams have between it and what is already drawn there; **ctrl+click** (or `enter`) starts a fresh tab holding just it. A diagram's row is the same: a click selects, a double click or ctrl+click opens it. It remembers the folders opened and what was left open in each; the start dialog offers them as its third choice. shapes works in **two workbenches**, and both must be set: **home**, which it opens to every time it is started with nothing named — the shared model — and **personal**, your own space. A run that finds either missing (not set, or its folder not there) opens on a dialog that asks for the two folders and cannot be closed without them (`~` is your home folder; a folder not there is made; they must be different folders, neither inside the other). `:home` and `:personal` (both on the Workbench menu) switch between them; the panel's title says which it is on. `U` on a row of the personal workbench **promotes** it into home — the diagram, or the folder and all in it, moved to the same place under home's folder, never over something already there. `:preferences` (Preferences on the File menu) is the same dialog later, to move either. They are `home_workbench` and `personal_workbench` in the config file; the environment variables `HOME_WORKBENCH` and `PERSONAL_WORKBENCH`, when set to a folder, come before them (`HOME_WORKBENCH=~/team-arch shapes`), and the dialog says so while one is |
| `:portfolio [folder]` | export a folder of diagrams as a portfolio: every sheet, numbered as evidence, in a new folder named after it under `~/shapes` or the folder typed (`E` on a folder in the workbench) |
| `:export <file.svg>` | the format the extension names, at the defaults |
| `V` | preview: the tab as a PNG, opened at once |
| `:title <name>` | name the diagram |
| `:ink` | `lines` (box drawing, the default) or `braille` — how the diagram is drawn; kept in the config file |
| `:glyphs` | `basic`, `rich` or `auto` — which characters the line ink may use; `rich` steps a slanted line between rows with no elbow, on a terminal that draws the glyphs; kept in the config file |
| `:theme` | `dark`, `light` or `auto` — the palette, kept in `~/.config/shapes/config.json`; bare, says which is on and why. `--light` / `--dark` on the command line for one run |
| `:grid` | toggle the canvas dots (`:grid on` / `:grid off`); the diagram's own setting, saved with it |
| `:view <layer>` | turn to another layer of the tab (`:layer`, `gl` / `gL`) |
| `:frame [name]` | a frame of the cursor's shape, in a new tab (`gf`) — see [Frames](#frames) |
| `:refer` | what the cursor's shape refers to on the other layers (`R`); `gr` follows one, `gR` comes back |
| `:stack` | the drawing-layer browser |
| `:props` | the rows of the cursor's entity, object type, interface or action type (`P`) |
| `:diagram` | the properties of the diagram: rounded, sketch, shadow, background, grid, paper (`:dia`, `:page`) |
| `:render <out.png> [px] [font]` | this tab as a PNG: the cells, braille and all, drawn through a monospace font |
| `\` | present — the diagram alone, as `:render` writes it; `esc` comes back |

The file holds every tab, and every layer of each. It is JSON, pretty-printed, naming kinds by name (`"kind": "object_type"`), so it diffs and can be edited by hand. A file that names an element that isn't there is refused whole rather than opened half-broken.

**Older files still open.** A diagram saved before the five layers was drawn in a vocabulary that no longer exists — business, application and technology kinds joined by lines that crossed what are now layers — so there is no honest translation of its meaning. What is kept is the picture: each old kind becomes the plain shape it was drawn as, each old relation a plain link wearing its old look, and the tab opens as a freeform sketch to model from, with a note saying how many were converted. A tab that was only an ontology opens on the ontology layer, unchanged. Nothing on disk changes until you `:w`.

Unsaved work is a **comparison** against what was last saved, not a flag: undo back to the saved state and the diagram is clean again.

---

## Feedback

- The in-app manual (`:help`) is the source of truth for anything this README skims.
- Diagrams are plain JSON (`:w`), so a surprising one is easy to attach to a bug report; `shapes --check` on it says what the tool thinks.
- `cargo test` should pass on a clean checkout with zero warnings from `cargo build`.

## License

MIT — see [LICENSE](LICENSE).
