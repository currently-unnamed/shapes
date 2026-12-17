# shapes — design

A terminal diagramming tool for enterprise and solution architecture, driven like vim, with an ontology under it. This document is the architecture and the reasoning: what was decided, and why the obvious alternative was wrong.

## Stack

| Concern | Choice | Why |
| --- | --- | --- |
| Language | Rust | A single binary, no runtime, and the type system holds the ontology's invariants. |
| TUI | `ratatui` 0.30 | The `Canvas` widget with braille markers draws real curves — an ellipse is an ellipse, not a box of `─`. |
| Terminal | `crossterm` 0.29 | Ships with ratatui; raw mode and the alternate screen and nothing else needed. |
| Files | `serde` + `serde_json` | Human-readable, diffable, hand-editable diagrams. |

No other dependencies. There is nothing to configure and nothing that can fail at runtime that is not a file.

## The idea, in one paragraph

Every diagramming tool lets you draw a box and a line. What makes a drawing a *model* is that the boxes are kinds of thing and the lines are kinds of relationship, and that some pairings mean something while others are nonsense. So this tool starts from the **ontology** — five layers, a handful of kinds of shape on each, each layer's own kinds of line, one function that says which line may join which pair, and one that says what may refer to what across the layers — and everything else is a way of instantiating it: the palette lists it, the relation picker reads it, `:lint` checks against it, the manual is generated from it, and `--ontology` emits it for a model that has never seen the app. The TUI is vim's grammar applied to that: motions, an operator or two, a `:` line, and a single command table that the menu, the footer and the dispatcher all read.

## Layout

```
src/
  main.rs            args, terminal init, the loop, teardown
  model.rs           Document: elements, relations, metadata. What undo clones and the file is.
  persistence.rs     save / load / validate
  legacy.rs          files from before the five layers: the picture kept, the old kinds dropped
  drawio_export.rs   :export — a draw.io file with the notation mapped
  foundry_import.rs  :import — a Foundry ontology export, kept with the workbench, known by RID, never drawn whole
  registry.rs        every distinct element under a workbench's folder, once, and how they connect; the record of what each says
  check.rs           --check: a file's findings and the workbench's, kept apart, in lines or JSON
  tree.rs            what an import was organised into: the nodes :tree shows
  shapes.rs          outlines as braille primitives; where a relation leaves a box
  layout.rs          :layout — by flow, or in rows by kind
  ontology/
    mod.rs           layers, kinds, relations, views, the rules, references, and the rules in words
    idiom.rs         worked shapes, built and linted by the tests
    emit.rs          --ontology (JSON, byte-stable) and a diagram's findings for --check
    doc.rs           the ontology's reference page and definition; each layer's checks beyond its lines
    tests.rs         the anti-drift tests
  ui/
    mod.rs           App: state, on_key, draw, run_excmd — the one place anything happens
    keymap.rs        every command, once: keys, what they do, and when
    help.rs          the ? menu, rendered from keymap
    excmd.rs         the : vocabulary, and Tab-completion by argument shape
    cmdline.rs       the : line's editing state (history, recall, cycling)
    wildmenu.rs      the completion popup
    palette.rs       :add — a search over the kinds of the layer on screen
    relpick.rs       the relation-kind picker: the layer's own lines
    refpick.rs       the reference picker: what a shape refers to on the other layers
    tree.rs          :tree — an export's resources by group, to start a diagram from
    expandpick.rs    e — what a placed shape is really connected to, to add
    grep.rs          g/ in the workbench — a search of what every diagram draws
    conflictpick.rs  a newer export: what changed, and keep or take for each type drawn differently
    browse.rs        a folder, walked — the start dialog's and :import's
    importdlg.rs     :import with no path
    legend.rs        the legend of the tab's layers, bottom right; folds to a chip
    manual.rs        :help — prose pages plus generated pages
    canvas.rs        the diagram: braille outlines and relations, text over the top
    chrome.rs        the app's own look: panel, hint, marker
    theme.rs         the accent palette
    splash.rs        the title screen
```

## The ontology

### Five layers, each with its own lines

An enterprise is looked at five ways, and each way is a **layer**: **data** (what is stored), **infrastructure** (what it runs on), **ontology** (what it means), **application** (what the software does), **business** (what the organisation does). A layer is a small vocabulary — a handful of kinds of thing, one or more of them a box to draw around the others — and, more to the point, its own kinds of *line*. Relationships with a cardinality on the data layer. Network links with a bandwidth and routes with a port on the infrastructure. Link types on the ontology. Requests, publishing and subscribing on the application layer. Sequence and trigger on the business layer. A layer is what its lines can say.

Thirty-nine kinds across the five, and thirty-three plain shapes beside them for a freeform tab. Each kind has a full name, a slug you type, a short tag drawn inside its box, a shape, a layer, a category, a one-line tagline and a paragraph. **A kind with any of those missing does not build**: the tests walk `ShapeKind::ALL` and refuse silence. A test also refuses a layer that grows past eight kinds — the palette is limited on purpose, and a layer that has become a catalogue has stopped being a vocabulary.

The order — data, infrastructure, ontology, application, business — is the order they are listed and switched through. It is not a stack with a direction: no layer realizes or serves another, because no line crosses between them at all.

### Shapes carry the distinction

A terminal cannot draw an icon in the corner of a box, so the *outline* has to do the work: an entity is the ruled box of every ER diagram, a node is a plain box, a database the cylinder everyone already reads as one, a gateway a hexagon because traffic comes at it from several sides, somebody else's network a cloud; a service is square and its API rounded; a process is a chevron, a task rounded, an event round, a decision a diamond; and every box around things, on every layer, is dashed and open. The short tag is printed inside as well, so nothing rests on the reader knowing the code.

### The rules are one function, and they are advisory

`ontology::allowed(relation, src, dst) -> Result<(), &'static str>` is the entire grammar of lines. It asks its questions in the order of the model: is it the plain link (always fine); are both ends things with a kind; **are they on one layer**; is the line one of that layer's own; and only then, does that layer's grammar allow the pair. The third question is the one the whole design stands on. A line from a service to an entity is refused, not because the two are unrelated but because *how* they are related is not a line of either layer — it has no cardinality and no protocol — and the reason says what to do instead: refer to it.

**The app never refuses a line.** A diagram is a sketch before it is a model, and a tool that will not let you draw the wrong line is a tool you stop using. Instead: the picker offers the allowed kinds first and dims the rest *with the reason beside them*; a refused relation is drawn red and marked; `:lint` lists every one; the header counts them. The rules teach rather than police. The reasons are `&'static str` so that the picker, the status line and `--check` all print the same words for the same refusal — one string, three places.

The plain link is always allowed and always sorted *last*, so the picker's default is the most specific line the rules permit — `Enter` twice draws the best line, never the vaguest. And the picker lists only the layer's own lines: the other layers' are not merely refused, they are off the menu, because a list of twenty-one with sixteen refused for the same reason teaches nothing.

### References are the other half of the grammar

`ontology::refers(src, dst) -> Result<&'static str, &'static str>` says what a thing on one layer may *refer* to on a layer beneath it, and what the reference means. Down is where a reference may go, not what it may say: the model is a knowledge graph, and the pairs that may refer are named one by one, each with its verb, so that only what people actually say of two things can be said. Most are one layer down: a task realizes a service, a service applies an object type, an object type is embodied by a database, a database stores an entity. A pair is named across more than one layer only where nothing in between could bear it out, and where software is deployed is that case. Software is spoken of as what it means (application *qua ontology*: it applies object types) and as something deployed (application *qua deployment*: it runs on a node, sits behind a gateway). The second is a fact about the infrastructure that no object type bears out — a service with no object type still runs somewhere — so it cannot be derived and is said: a service, microservice, API or micro UI *runs on* a node and *sits behind* a gateway, and a function *runs on* a node. An ontology application is the hosted case of the same thing: it *is kept in* a repository on the infrastructure — and it may refer to anything on the ontology and infrastructure layers, each pair with its verb, and to nothing on the data layer, which only the infrastructure has. What it *uses* (a database, a dataset, a data connection) is the one pair that may be both said and derived; the verb is the same either way, and the planes list it once. The platform application it runs on is on the application layer too, so that is not a reference: the application is drawn inside the platform, and `holds` says *runs on* by position. The platform is a box and a thing as the application is, and as a whole it refers to the infrastructure layer only — the ontology is applied by the applications on it. These two are the only boxes that refer. An application is spoken of *qua grouping* — its functions, routes and config, drawn inside it and part of it by position (`holds`) — and *qua whole* — software, which refers. `ShapeKind::is_thing` is the one place it is decided which boxes are things; every other box still refers to nothing. The repository is referred to from the whole, never from a part: a function inside the application is in that repository by being part of the application, and saying it again would be saying it twice. What keeps data is still reached only through the object type. Otherwise, what a thing has to do with a layer further down is not a reference: `ontology::derived` says what two references in a row mean of their ends (the service uses the database), and it is worked out each time and never stored. `Ok` carries the verb; `Err` the reason, which says what the thing *does* refer to. It is the one place the pairing is decided, and a test holds that no pair of kinds is ever answered by both functions — two things are joined by a line or by a reference, never either.

A reference is data on the element that makes it (`Element.refs`, each a layer and an id), not a relation, and it is never drawn as a line: the thing it points at is on another layer, in another diagram, and not on screen. It is written under its shape in the target layer's colour, picked from a list (`R`) that has the relation picker's grammar — allowed first, refused dimmed with the reason — and followed with `gr`. The other direction, what refers to *this*, is never stored and always asked.

They are advisory in the same way. A reference the table refuses is kept and marked. So is one whose target has been deleted: deleting a database does not reach into the data layer to remove the references to it, because that layer has its own undo, and a reference that vanished silently would be worse than one that says it is broken. `Document::referred` looks every reference up and judges it, and the chips, `:lint`, the header's count and `--check` all read that one function.

This is what the user's own example asked for — *two entities connect to each other, and both refer to one database* — and it is what makes five diagrams one model. Ask what breaks if this database goes, and the answer is a walk along references.

### What a shape carries

A shape has the same thing a line has: `ShapeKind::facts()` declares, per kind, what a thing is like beside its name — a database's engine, type, version and instance type; a node's CPU and memory; a topic's retention; a task's duration — and the element holds them in a sorted map. The sheet lists exactly the declared ones after the label, each kind's page in the manual lists them, and `--ontology` emits them under `carries`. It is where what is read out of Terraform, Bicep or CloudFormation goes, and the declared list is what keeps that from being every attribute a provider has.

Three things are not facts, because the model already has a way to say each and a second would disagree with the first. Where a thing is — region, network, account, security group — is a box it is drawn inside. What may reach it is a route. What it is called where it was defined is its `rid`. A test refuses a fact named for any of them.

A fact may be chosen from a list (`Fact::choices`): a database's engine and type are. The list is advisory, as every rule is — a value that is not on it is kept and `:lint` says so — and it is what a picture can pick a mark by. One fact per kind may be written in the shape's tag in place of the kind's word (`Element::fact_said`).

Tags are the exception: a sorted map of names and values that no table declares, because they are whoever provisioned the thing's to choose.

An entity's attribute carries its `column_type` — `varchar(255)` — and its `default`, beside the base type: what DDL is read into.

### What a line carries

Some of what a line says cannot be a look. A relationship's cardinality can: it is the two **ends**, in crow's-foot notation — `End::ExactlyOne`, `ZeroOrOne`, `OneOrMany`, `ZeroOrMany`, each two marks that every renderer draws by taking the end apart (`End::compound`) — and there is deliberately no separate field for it to disagree with. But a network link's bandwidth and a request's protocol are not ends. They are **facts**: `RelationKind::facts()` declares, per kind, what a line carries, the relation holds them in a sorted map, the sheet lists exactly the declared ones after the labels, and a line with no label of its own is labelled by them. One of them may be `essential` — a network link's bandwidth — and `:lint` asks for it, because how much can pass is the question that layer exists to answer.

### A line can be led

A line's route — straight, orthogonal, curved — is where it goes when nobody has said. **Bends** are somebody saying: places the line is made to pass through, tail to head, kept on the relation. With bends an orthogonal line stays orthogonal — each stretch between two of them is one corner, turning the way the line left its first shape — so dragging a bend moves two legs and every angle stays square; any other line runs straight from bend to bend. An end with no port leaves its shape toward the first bend rather than toward the other shape.

It is the same thing from the keyboard and the mouse. `b` puts a bend where the cursor is on the line and takes it in hand (a mode of its own, like placing a label: `hjkl` drag, `tab` the next, `x` out, `0` straighten). Pressing on a line and dragging does it the way a desktop tool does — on a bend, that bend; on the middle leg of an orthogonal line with no bends, the leg, which is only its `elbow` and needs no bend at all; anywhere else, a new bend where it was pressed. Bends are places on the page: they go with a line whose two shapes move together, stay when only one does, turn round with `reverse`, and are dropped by `:layout`.

### Views are the layer on screen

A diagram's `View` is which layer it is — or `Freeform`. It decides what the palette offers (`View::shows`: the layer's kinds, and a note and a caption, since a comment on a model is never out of place) and what the picker offers (`View::offers`). It narrows the menu and nothing else: `:add <kind>` still adds a kind of another layer when asked by name, and `:lint` lists it as outside the view rather than refusing it.

### A frame is some of the model, drawn

The five layers are the model and the planes are all of it at once. Neither is the picture somebody wants in a meeting: three things from three layers and what they have to do with each other. A **frame** is that — ArchiMate's *view* — and it is a third kind of tab: one `Document` whose view is `View::Frame`, on which shapes of any layer stand together, each in its layer's colour and marked with its layer (`Document::layer_mark`, read by every picture).

It does not loosen the grammar; it draws it. Layers still do not connect on a layer. On a frame, what is a reference between two layers is a line, because both ends are at last on one diagram: `RelationKind::Refers` for a pair `refers` names, `RelationKind::Derived` for a pair `derived` reaches by a chain of kinds — the thing in between left off, which is what a frame is for. Both are judged by `ontology::says`, which is `refers` and `derived` asked of kinds and nothing of its own, inside `allowed` — so `Document::lint`, the picker and `--ontology` needed no second rule. They are two kinds and not one so that a line's look stays its kind's (`Relation::notation`): solid for what is said, dashed for what follows, as the planes draw them. The verb is never stored. `Document::caption` asks `says` of the two ends each time, tail to head, so a line drawn upward reads back and a line cannot disagree with the rules; a label typed on it is the user's and wins. A test holds that every chain between two kinds comes to one verb, and that nothing derived is also said.

A frame is its own diagram and not a projection: its shapes are copies, matched to the workbench the way every shape is (`registry::Key`), and in a workbench it holds only what the model has (a name typed there has to be a shape of the registry's, and a shape stays in the box the model draws it in — see AGENTS.md §6), though a shape pasted onto it may still be one the layers lack. So it is judged twice. By the rules, like any diagram — that is the `⚠`. And against the workbench's layers, in `:lint` only: a line no layer bears out, a shape no layer has, said and counted nowhere, because a sketch is not an error. The other direction is closed: `registry::build` reads a frame's shapes as sightings of what the layers have and takes no entry and no edge from it. A frame that said a service uses a database would otherwise put that into the workbench with nothing on any layer under it.

Getting things onto one is the existing paths, taught one case each: `i` from the workbench draws a shape's references as lines, and a derived line to what is already there only where everything between the two is off the frame (`planes::Stack::only`'s walk, over the workbench); `e` offers the same as rows; `gf` composes the tab's stack and copies one shape's whole column — what it rests on and what rests on it — a layer to a row.

### Idioms are answers, not merely legal shapes

Small diagrams every architect draws over and over, each a worked example of one layer's lines: an ERD with both kinds of relationship; the path a request takes through a network; an object link, an interface, an action; a request through an API; one publisher and two subscribers; a process with a decision; a value chain. An idiom belongs to a layer and is stamped there, wherever it is asked for. And one, `stack`, draws on all five — two entities, a database, two object types, a service behind an API, a task — with every reference between them, because what the layers have to do with each other is the one thing a single layer's idiom cannot show. **Every idiom is built and linted by the tests**: it becomes a real tab, laid out, and the rules must pass every relation and every reference in it. An idiom that quietly taught a forbidden line would be a lesson in the wrong direction, and the build refuses it.

### Emitted, not written

`shapes --ontology` walks the same tables the palette and the picker read and prints them as JSON, with the rules *tabulated*: for each relation, which sources may take it to which targets; and for references, what each kind may refer to and what the reference says. A hand-written spec is a second copy of the truth, and a second copy of the truth is a lie with a delay on it. Every object is a sorted map and a test asserts the output is the same bytes twice, because the spec is meant to be the cached prefix of a prompt and a prompt cache matches on exact bytes.

## Starting

Opened with no file, the app assumes a new diagram and asks the two questions a new one needs answered, or offers to open an old one. One panel, always the same size — a dialog that changed shape with the window would be a different dialog every time — in two halves: the choice on the left, and on the right whatever that choice needs. `Tab` walks the halves and, within the new-diagram form, the name and then the kind. The two kinds are drawn as small braille pictures rather than named — five bars in the layers' colours, none of them joined, against a box and a circle with a line — because the difference between a model and a whiteboard is a picture. Architecture is the one already picked. Opening walks the working directory like any open dialog: up first, then folders, then diagram files, then the rest. `^Enter` confirms from anywhere once everything is valid, and because some terminals deliver it as a bare `Enter`, `Enter` on the last thing in each half confirms as well. A new diagram is named and placed but not written until `:w`, which is vim's own bargain. `Esc` goes on with an unnamed diagram; a file on the command line skips the dialog entirely.

## The mouse is a courtesy

The app is a keyboard's, and nothing can be done with the mouse that a key does not already do. But a diagram is a picture, and a hand that reaches for the mouse over a picture expects certain things of it: a click to select, a double click to rename, a drag to move, a right-click to put something *here*, the wheel to scroll. So those are what it does. A click stands on the shape or line under the pointer (a jump, so `^o` returns); a double click is `t`; a drag moves a shape with what is inside it, or bends a line; a right click is `a` with the place chosen; the wheel pans, or moves through the palette's list. The terminal reports presses and movement and nothing more, so a double click is two presses on one cell within half a second, noticed by the app.

Two things a pointer can do that a cursor on a shape cannot. It can be *over* a shape without being on it, so a hovered shape wears an arrow off each side: clicked, an arrow is `o` out of that side — a new shape, already related; rested on, it offers the three kinds most worth opening that way (`ontology::neighbours`, the grammar asked and not a list), and a click on one is `o` with the kind chosen — and dragged, it is a relation in hand that follows the pointer to another shape and is dropped there, the same drop `enter` makes. And it can take hold of *nothing*: pressed on the empty canvas and pulled, it moves the view, the page coming with the pointer; pressed and let go where it was, it is a click, which a diagram tool's user expects to deselect: the cursor comes off everything and every shape is its own colour again. The keyboard still has to be standing somewhere, so the next key puts the cursor back where it was — for a motion that is the whole of the move.

A whole drag is one undo step, taken when the pointer first moves — so a click that goes nowhere changes nothing and leaves nothing to undo. Where a dialog's rows are is known only to its draw (the list scrolls, and has headings between its rows), so the draw records where it put each pickable thing and a click reads that back: the alternative was a second copy of the layout for the click to keep in step.

It has to *ask* for the mouse (`EnableMouseCapture`), and that is the whole of what makes it work the same in tmux as out of it. A terminal keeps unclaimed clicks for itself, and so does tmux: before the app asked, a right-click inside tmux raised tmux's own pane menu and never arrived. Once a program in a pane has asked, tmux's default bindings pass the click through.

A right click is gated by the command table exactly as `a` is — `on_mouse` asks the `a` command's own `avail` and says its reason when refused — because the rule that the dispatcher acts on nothing the table does not gate is a rule about actions, not about keys. And the mouse is the diagram's only while the keyboard is: with a picker, the palette or the `:` line up, a click does nothing.

## The cursor is inverse

The shape under the cursor has its inside tinted and its label drawn black on yellow; the focused node of a link is drawn the same way. An outline in a different colour was the first design and it was too subtle to find on a busy diagram — a cursor has to be the one thing on the screen you cannot miss. The tint is the cursor's own yellow, dimmed, so the two read as one thing.

## The ontology layer

The third layer is a data platform's ontology — Palantir Foundry's, in its own words, so a diagram reads to its engineers without a legend: object types, link types, interfaces, action types, shared properties, value types, functions, object type groups. It sits between the data layer and the application layer because that is what an ontology is: what the stored data *means*, to the software that uses it. Its relations have their own grammar (`allowed_ontology`). What it does not have is a datasource: what backs an object type is an entity on the data layer, and the object type refers to it — the one thing the old design drew as a line that was never a line of this layer. The notation borrows what reads: UML-style compartment boxes for object types and interfaces (Graffoo, OWLGrEd, Chowlk), crow's-foot ends for cardinality (entity-relationship — which is exactly Foundry's one-or-many per side), dashed outlines for the abstract and a status shade for the experimental and deprecated (VOWL), and actions as nodes of their own joined by their verbs (Foundry's own ontology graph). VOWL's circles were left out: an object type's properties are the point, and a circle has no room for rows.

An object type is its properties, so an `Element` carries rows — `properties`, one `Property` each with a base type from Foundry's list, marks for the primary key, the title, shared, array, required, a value type — and the box has a header of three rows (tag, name, rule) and a compartment beneath, grown to fit. The same rows are an interface's properties and an action's parameters — and, one layer down, an entity's attributes, where the marks are a primary key that may span several rows, a foreign key, unique and not-null. `props::refuses` is where it is decided which keys belong to which layer's rows. They are edited in a property browser modelled on the layer browser, docked above the sheet, one key per thing a row can be, every change an undo step; the sheet keeps the type's own metadata (API name, plural, status, visibility). Every surface draws the compartment from `Element::row_lines`, and draw.io gets a real UML class — a swimlane with a stacked child cell per row — since that is what its own palette makes.

The view exists for documentation, so two exports come with it: the diagram as a Markdown reference page and as a plain JSON definition in the SDK's casing, both generated from the picture so they cannot drift from it, and the schema's own checks (`ontology::doc::check`) in `:lint` and `--check` — which is also where the data layer's are: an entity with no primary key, a relationship whose child has no foreign key for it, an identifying one whose foreign key is not part of the child's key. Left out on purpose: objects and object sets (instances — a freeform box beside the diagram is the honest example), column mappings from the backing entity, permissions, function bodies and criteria logic (text a box can name, not draw), and Foundry's exact definition format, which is not a public authoring format.

## Tabs, layers, and the two kinds of diagram

A file is a **workspace**: a list of tabs, plus the two things that belong to the workspace rather than to any diagram — which tab was open, and whether the grid is shown. It is the draw.io model of pages.

A tab is one of three kinds, and the kind is chosen when it is made because it shapes everything after. **Architecture**, the default, is one model seen five ways. A **frame** is some of a model on one diagram (above). **Freeform** offers plain shapes only and the rules never have anything to say — the whiteboard a general-purpose tool gives you, for brainstorming before anything has a kind.

**An architecture tab holds five diagrams, one a layer** — not one diagram filtered five ways. That is the decision the rest follows from. The layers do not connect, so nothing drawn on one can be joined to, grouped with or moved by anything on another; each has its own arrangement on the page. Making each a `Document` of its own gets all of that for nothing: grouping by position, selection, layout, undo and export all work on `self.doc`, and `self.doc` is one layer. The alternative — one document, with every loop over its elements remembering to skip the other four layers — would have been a bug that had not happened yet in every one of those loops. A diagram knows which layer it is by its own `View`, and the loader refuses a tab whose five are out of order.

In the app the diagram on screen lives in `App`'s own fields and every other one is **parked** in a slot: its diagram, cursor, camera, undo and jumplist. Switching layer is the same swap switching tab is, one level down (`park`, `unpark`), which keeps every method that says `self.doc` meaning "the diagram you are looking at". Each layer therefore has its own undo, and `u` on the data layer cannot reach into the infrastructure. Which layer is on screen is said by a **legend** in the diagram's bottom-right corner, the way a map keeps its key: a stack of the five, business on top, each a bar of its own colour, the one on screen at full strength and the rest faded toward the panel, with a count of what is drawn on each. It was a strip in the header first, and the header — a file name, the tabs, five layers and the counts on one line — was too full to read. A legend also earns its place twice: it is the only thing on screen that says what the colours *mean*. It sits over the diagram, so it folds (`gk`) to one chip naming the layer on screen; the answer to "where am I" never leaves.

**Older files.** A version-3 tab held one diagram; a version-2 file was one bare diagram. Both still open. But a diagram from before the five layers was drawn in a vocabulary that no longer exists, whose lines crossed what are now layers, and there is no honest translation of that: a component realizing a service is not a request. So `legacy` rewrites the file's JSON before it is read, keeping the *picture* — each old kind becomes the plain shape it was drawn as, each old relation a plain link wearing its old notation — and the tab opens as a freeform sketch to model from, with the status line saying how many were converted. A tab that was only an ontology opens on the ontology layer, unchanged. The old names appear in that one file, as strings, and nowhere else.

`^t` asks the name and the kind in one dialog — a field over three tiles — and makes the tab on enter, which is refused until a name is typed: the name used to be asked afterwards on a `:tabrename` line, and esc there left a "diagram N" nobody chose. Closing a tab asks when its diagram is not on disk; the last tab cannot be closed, because a workspace with no diagram is not a workspace.

## The registry is a record

A workbench's diagrams draw the same things over and over — `Encore` the system is on six of them — and each shape carries its own copy of what the thing says: properties, facts, tags, status, RID, API name. A file has to open alone, so the copies stay. The question is what a copy is compared with.

It was once compared with the other copies. `registry::build` folded the sightings in the order the files were read — the one with the most properties stood for the thing — and a shape that differed from *another file's* was listed. That made every difference symmetric: each of two diagrams was told the other was the existing shape, taking the existing one in the first took the second's and in the second took the first's, one drift was a problem in every diagram that drew the thing, and the only way to settle it was to rewrite all of them at once. Which shape was "existing" changed when a file was renamed.

So what a thing says is kept, once, in the workbench: `registry::Record`, the file `workbench.registry`. A shape is judged against the record and nothing else (`Registry::drawn_otherwise`), which gives a difference a direction — the diagram is out of date (`:convert`, or `:registry` and `u` for every diagram at once), or the record is to be changed (`p`, `m`: one write, and the other diagrams are then the ones out of date). No diagram is ever compared with another, so there is nothing to go round in.

**Only what is said is stored.** Which files draw a thing, its lines and the boxes it is in are read off the diagrams on every scan, as before; a file that held them could disagree with the diagrams about what is drawn, and the diagrams are what is drawn. The same reasoning as a grouping with no member list — and the same exception as a review's digest: the record is stored because it is a decision, and a decision cannot be read back off the things it was made between.

**It is written when the app first changes the folder, or is asked for it — not on opening.** With no file the registry is the old fold, and that is what is first written: every thing the diagrams draw. It was first written only by a decision, which left a workbench nobody had differed in with a registry nobody could find. After that a save adds what a diagram has come to draw, and a thing only one file draws simply follows that file — there is nobody for it to differ from. The watch never writes it, and opening a workbench does not: home is a shared folder, and a session that is only looking must not write there.

**A nesting is not in it yet.** Two diagrams that draw a task in two roles' lanes are still judged against each other (`Registry::elsewhere`) and still have no fix; the box of each kind a thing is in is the next thing the record should hold.

## Links: the plain line, and the three nodes

A relation has three **nodes** — the tail, the centre, the head — and each can carry a label of its own: a cardinality or a role at the ends, the name in the middle. On a relation the cursor is on one of them; `h`/`l` walk along the link, `t` labels the node, `gd` goes to the element at that end. The model stores the three labels as three optional fields, absent from the file when empty, so nothing saved before them changes.

**A plain link** (`RelationKind::Link`) is the line a freeform diagram joins its shapes with: always allowed, meaningless to the rules, and drawn however it is configured. Its look — the line solid, dashed or dotted; either end nothing, an arrow, an open arrow, a triangle, a diamond, a hollow diamond, a dot, or an entity-relationship crow's foot, bar or ring — is stored on the relation as a `Notation` of its own. Every other kind's look is the kind's, and setting the kind clears any look of its own; only a link keeps one. `Relation::notation()` is the one place that choice is made, and the canvas, the export and the manual all read it.

**`o` opens a related shape** off the cursor's in one move: the palette (kinds that can take a specific relation from here lit, the rest dimmed), then on an architecture tab the relation picker, then the new shape's label. On a freeform tab there is no picker: a plain link is drawn and the label is typed at once. The same two tables — the palette's rows and the picker's — that `:add` and `Enter` already read are all it needs; the flow is the composition, not a new mechanism.

## Export, and the preview

`V` is the preview: the tab as a PNG in a scratch file, opened with whatever opens pictures on the machine, nothing asked — the diagram sets the size, each shape its font. `:export` is the dialog any diagram tool has: format, file, zoom, the width and height that zoom gives (typeable, and typing one sets the zoom), a transparent ground, dark or light, border, grid. `:export file.svg` skips it and writes the format the extension names, the way `:w path` skips a question.

Two styles. **Clean** is what `V` previews and what a desktop diagram tool draws: white paper, a ruled grid, solid outlines with a paper fill (the convex hull of the outline, so the grid stops at the edge; a cloud is its five bumps filled and only their outer arcs stroked), filled arrowheads, dashes as a real dash pattern, sans-serif labels. It has its own small vector rasteriser — antialiased strokes by distance, scanline polygons — because a preview that needs no viewer but the one the machine already has was worth two hundred lines. **Terminal** is the braille picture, the terminal's own, kept for those who want the file to be what the screen showed.

Five formats, two kinds. PNG is the raster below, the one export that is exactly the picture on screen. SVG, PDF and HTML are **vector**: one `Picture` of lines, dots and text is built from the same functions the canvas draws with — `shapes::outline`, `shapes::relation`, `canvas::label_lines` — and three small writers serialise it. The relation geometry was pulled out of the canvas's paint calls into pure data for exactly this: one geometry, so five files and one screen cannot disagree about where a line is. The PDF writer is a hundred lines of hand-written PDF with Courier, no compression and no embedded fonts, because a file any reader opens from a writer small enough to read is worth more than a dependency. XML is the draw.io file, for editing on.

## Rendering

`:render <out.png>` writes a tab as a picture, and `--render` does it headlessly. It is not a redrawing at pixel resolution — that would be a nicer picture and a *different* picture from the one on screen, breaking the only claim the export makes, that the thing in the terminal and the thing in the file are one rendering. Instead the diagram is laid out as cells, framed by its bounds with a margin and no chrome, and every cell's glyph is rasterised through a real monospace font at a cell size the font's own metrics decide: the advance across, ascent plus descent plus line gap down.

Braille is the catch. Most monospace fonts have no braille block and a terminal quietly falls back to one that does; so does the renderer, with a small stack of fonts tried per glyph. `\` presents the diagram alone on screen, framed the same way, so what you see is what will be written.

## Properties are a dialog beside the shape

The properties of whatever the cursor is on are a **small dialog right beside it**, in four tabs — style, text, facts, arrange — with different fields for a shape and for a link. The first, second and last are how a thing is drawn; facts is what it is — what its kind declares, its description, RID and tags, Foundry's fields of an ontology type — and is left off a thing that has none. `c` opens it, and so does *Properties* on the menu a right-click raises. It is lean on purpose: a name and a value a row, and what sort of value a field takes said once, on the dialog's last line, for the field under the cursor. It goes as easily as it came — `esc`, or a click anywhere off it — and the click that closes it does nothing else.

It was a pane docked down the right once, that stayed up and followed the cursor, with two focus states. That put a column of settings permanently beside the picture, and left two things on screen wanting the keyboard; nobody who used it liked it. A dialog is asked for, used and gone, and being beside its shape the eye does not have to travel to it (`sheet::place`: to the right if there is room, else the left, else wherever it fits; the diagram's own, which has no place, in the middle). The code still calls it the sheet.

## A right-click is a menu

A right-click on a shape or a line raises a short menu, at the pointer, of what can be done to it. Nothing on it is its own: every entry is a command from the command table, shown with the key that does it — so the menu teaches the keys as it is used — gated by that command's `avail`, and run by replaying its key through the dispatcher, the way `?` runs one. An entry the table refuses here is dimmed, and choosing it says why. On the empty canvas there is nothing to act on, so a right-click there adds a shape.

A shape can lean: `<` and `>` shear it sideways a cell at a time, `{` and `}` up and down, on the diagram or from inside it, and `skew x` and `skew y` on the arrange tab set the leans in cells. The shear is applied in `shapes::drawn`, where every surface gets an outline, with the top edge moved half the skew left and the bottom half right (and the left edge half up, the right half down) so the shape's centre stays on its box; the box itself, its handles and its ports do not lean, which keeps a relation attached where it was. The draw.io file gets a parallelogram for a rectangle leaned sideways, flipped for a left lean; a lean up or down, and any other shape's lean, show only in the pictures, since the desktop tool has no shear for them.

A link has a route: straight, orthogonal or curved, decided once in `shapes::route` as the points the line passes through, and every surface draws the notation along those points — legs in the line's style, the ends turned to the first and last legs, node marks and labels placed by length along the route rather than along the chord. Orthogonal leaves along the longer axis as the eye sees it (a cell is twice as tall as wide), and `elbow` says where the first leg turns; the draw.io file gets that turn as a waypoint. End sizes scale the heads in braille and on paper alike.

A picked set stretches: in visual mode the resize keys scale the set's bounding box by a few cells, and every picked shape's place and size scale with it from the box's top-left, which is what dragging a corner of a desktop tool's group selection does. It stops before the box would fold below one shape's own minimum.

A picked set arranges: its arrange tab ends with align, distribute and match, actions only a set has, to the first picked shape — which is the one the cursor was on when picking began — so "align to the cursor" needs no second notion of a cursor inside the form.

A picked set is a target too. In visual mode `c` opens the properties of every picked shape at once: the fields they all have, by name and unit, with one value where they agree and `mixed` where they do not, and a value set there is written to each of them — checked on every shape first, so a value one refuses changes none, and a locked shape is passed over. The set is the intersection of the shapes' fields rather than a shape's fields, so it stays true the day two kinds of shape stop sharing one.

The diagram is a target too. `:diagram` opens the dialog on it, and `c` lands there when the cursor is on nothing: its looks (rounded, sketch, shadow), its grounds, its title and view, its grid and its page. The three looks apply to everything on the diagram, and they are decided in one place each — `Page::shape` turns a rectangle's corners, `shapes::drawn` sketches an outline from a seed that is the element's id, so a shape wobbles the same way every frame and in every export, and `Element::casts_shadow` says what has a body. The canvas and both picture builders call those, so the screen, the PNG and the draw.io file agree without three copies of the decision.

A label's look — bold, italic, underline, colour, a band, wrap, width, padding — is one `TextStyle`, and a relation carries one for its three labels. On screen bold, italic and underline are the terminal's own; in the pictures the family's bold and italic files are found by the font catalogue from the file suffixes it already reads, and where a family lacks a face it is faked (bold drawn twice a pixel apart, italic sheared a row at a time) rather than silently regular. The PDF uses the four faces of Helvetica and Courier that every reader has. The band is a step off the ground, so a label reads over a line or the grid without a colour of its own.

A shape's style is fill, outline, line colour, line pattern, stroke and opacity, with a `look` over the top: one of the eight fill-and-line pairs every desktop tool offers, read back from the pair it set and `custom` otherwise, so it is never a second source of truth. `auto` fill is the load-bearing default — the layer's pastel on paper and in the draw.io file, so an architecture diagram exports in the colours architects already read, and the paper itself on a dark ground where a pastel would glare. On screen it is a ground under the shape: the layer's accent mixed a little way into whatever the shape stands on, as a cell's background, so outlines, lines and words are drawn on it and nothing is hidden. Groupings are washed the way the clean picture washes them — tint on the page, page on a tint, turn about — and `Document::grounds` is the one place that turn is decided, for both; where groupings cross, the screen hatches in diagonal glyphs by the same count the picture uses (`clean::crossings`). A screen of outlines alone was tried first and was hard to read: three nested groupings were three dashed boxes to count. The cells a PNG is rasterised from do not lay these (`Scene.fills`): they are drawn in the screen's palette and set on the picture's own ground. Opacity has no alpha anywhere: every colour is moved toward the ground by how see-through the shape is, which on a flat ground is what an alpha would show, and what the terminal can do. Dashes are a length pair on a picture line, so a dotted shape and a dotted link are one thing in every writer.

The fields are declared once, in `form.rs`, each with its tab and its unit, and `form::apply` is the only thing that writes one; the sheet is a reader. That is what keeps undo, the file, `:lint` and every export seeing one change made one way — and it is why adding a property is one field in one table.

Left out of the sheet on purpose, and why: gradient, glass and comic looks (decoration with no screen effect and no meaning); line jumps (an artefact of a raster picture with crossings — the orthogonal route and the port choice are the honest fixes); rotation and flip (a rotated label cannot be shown in a terminal, and a shape without its label is not the shape); formatted text, writing direction and automatic font size (HTML in a label, which the file would carry and the screen could never show); per-edge label padding (folded into one `padding`); a draw.io edge-label position (its geometry is a child cell there; the centre label stays centred); and, from the desktop Diagram tab, connection arrows, connection points and guides (mouse aids with nothing to do when the cursor is a shape).

## Drawing layers

Not the five layers of the architecture, which are what a diagram is about; these are what one diagram is drawn on, and the app calls them drawing layers and reaches them with `:stack` so that "layer" means one thing to the person using it. Every shape and relation sits on a drawing layer, and they are a stack drawn back to front; within a layer, document order is drawing order, and the sheet's Arrange tab moves a thing about in it. Most diagram tools have layers and show you none of them — "to front" and "to back" and that is all — so `:stack` is a browser like a picture editor's: the stack top first, each layer shown or hidden, unlocked or locked, what sits on it counted, the one new things go on marked. A hidden layer's things are not drawn and cannot be stood on, and a relation to a hidden shape is hidden with it, because a line to nowhere is a lie. A locked layer's things refuse every change, with the reason, and a single thing can be locked on its own; the lock is enforced in `form::apply` and in the few gestures that move things without it, so there is no third door. Nothing of it reaches the file until a second layer exists: a diagram with the one layer is byte-identical to one from before layers were a thing.

## Handles are ports

Inside a shape (`i`) the eight handles do two jobs, and the second is the one that matters: a handle is a **port**, where a relation attaches. A relation may be anchored to a port at either end (`from_port`, `to_port`, absent by default); unanchored, it leaves wherever the edge faces the other element, and the handle it shows on is simply the nearest one to that point. A port is a handle or, since the mouse can point between handles, any place on the shape's outline (`model::Port`): a pair of shares of the shape's box, across and down, so that the end goes with its shape and keeps its place along a side that is resized. `shapes::rim` is the outline as places along it — what "on the edge" is asked of, for the press, the drop and an end dragged about its shape — and a place in the cell of a side's middle is kept as that side's handle, so the keys that work a handle still work it. A right-angled line leaves and arrives squarely at both ends (`shapes::squared`): out of the side it is attached on and into the side it arrives at, by the fewest corners that will do, and the three-legged line of old wherever that already does. `Document::lead` is the one place a line with no bends is routed — for a relation, and for the line the mouse has in hand (`App::pulled_route`), so what is shown on the way across is what is made. A line pulled from outline to outline is made right-angled, since two places that need not face each other are joined straight only by cutting a corner. What cell a place is in depends on the ink — the lines ink draws a place in the cell it is nearest, the braille ink in the cell it is inside — so the mouse asks `App::cell_of` and never rounds for itself: a place put at the middle of the pointer's cell was drawn, in the lines ink, in the cell beside it. Pressing the outline pulls a line, the inside moves the shape and a corner resizes it; eight handles were all a keyboard could reach, and were never a limit on where a line may meet a shape. `Document::end_points` is the one place the two cases meet, and the canvas, the walk and the renderer all read it.

From a handle, three things: `x` disconnects what is attached there; `Enter` on a patched handle picks up that end and `Enter` on an open one puts it down, with `Esc` returning it where it was, so a line patched the wrong way is one move to fix; and a linked shape opens *out of* a handle — `^hjkl` for the sides, `^yubn` for the corners, `o` for the one you stand on. The new shape lands beside that side or off that corner, further along if something is already there, and the relation is anchored handle to facing handle, so the picture keeps its direction however the shapes are later moved.

The diagonals are the rogue-like's `y u b n`, because a keyboard has no diagonal arrows and those four letters have meant up-left, up-right, down-left and down-right on a terminal for forty years. `o` on a corner handle is the same gesture said the other way round: the handle you are standing on already *is* a direction.

## The palette

Ten named colours — red, orange, yellow, green, aqua, blue, purple, sand, white, grey — that a shape's outline or a link's line can be painted in from its configuration. Named rather than hex, because a colour on a dark terminal is meant to *mean* something, a warning, a path, a group, and not to match a brand; and the values are the theme's own accents, so a painted shape sits in the same picture as an unpainted one. Blank is the default: the layer's colour for a shape, grey for a link. The rules never look at a colour. The draw.io export keeps them as stroke colours.

A link's look — line, width in braille dots, both ends, colour — can be set on **every** relation, not only the plain link. A kind gives the look its default; any setting made becomes the relation's own full `Notation`, so a kind change resetting it is one field going away and not five. Width is drawn as extra strokes a dot to either side in the aspect-corrected space, so a thick line is thick the same amount whichever way it runs.

## Typography

A shape's label has a `TextStyle`: alignment across and down, a font family, a size. The two halves are honoured in the two places they can be. **Alignment is honoured on screen**: `canvas::label_lines` places the wrapped lines by it, and the renderer reads the same function so a label lands in the same rows in the file. **Font and size are honoured in the rendering**: a terminal has one font and one size, so the panel shows them, the file carries them, and `:render` sets each label in its own face, re-measuring the run in pixels for its alignment because a different size changes how wide the text really is. The renderer therefore lays the cells out *without* the labels and draws them itself afterwards, which is the one deliberate departure from "the file is the terminal's picture", made for the one property a terminal cannot show.

The font catalogue (`fonts.rs`) is scanned from the folders a terminal finds its fonts in, by directory listing alone: the file's stem, weight suffix dropped, is the family's name, and the regular face is the file. A name typed into the panel resolves by exact match, then unique prefix, then unique substring, and an ambiguous one is refused with the candidates named. The style stays out of the file while it is the default.

## The grid, and the page

Faint dots every fourth column and every second row — square-ish in cells that are twice as tall as they are wide — so an empty diagram still reads as a surface with a position on it. The diagram can say how it is marked (`grid style`): `auto` is each surface's own way — dots on the screen, where a rule would fight the braille, and ruled on paper, the way a desktop tool draws it — while `dots` and `lines` say one way for every surface. Ruled on screen is box-drawing along every grid row and column with a cross where they meet, in the grid's colour; ruled on paper is a line every quarter step and a heavier one at the step, the way graph paper is; dots on paper is a dot at each step. `grid size` is the density of any of them. They are aligned to the world, so they scroll with the picture, and they are drawn first so anything real overwrites them. `:grid` toggles; the spacing and the colour are the diagram's, on its sheet. The grid is per diagram, not per workspace, because it is part of how a diagram is meant to be read; a file from before that had one switch for every tab, and it is honoured on each tab when opened.

A diagram can be laid out on paper: `page view` draws the page's edge, dashed and dim, from the origin, and every export is then framed to the page instead of to the shapes' bounds — which is how a page prints. Paper sizes are kept in the pixels of a 100 % export, rounded to whole cells (a cell is ten pixels wide and twenty tall), so a page is a whole number of rows and within a millimetre or two of the real sheet. A custom size is stored in cells.

## The wireframe ink

Braille reads badly on a screenshare — a line is a string of pinpricks with the ground showing through — so the screen has two inks and line art is the default. The wireframe (`ui/wire.rs`) does not rasterise curves: every cell holds *connectivity*, which of its neighbours it is joined to and how heavily, and one resolver turns that into the character with those arms — the box-drawing block is exactly that table, with the arc corners for a rounded two-arm cell, the diagonals for the slanted, and the dashed and dotted runs kept only where a cell is a run. Shapes and lines merge into the same cells, so a line ending on a box edge becomes a tee and two lines crossing a cross, which is asciiflow's and Monodraw's model and why their output looks drawn.

**Every shape is a stencil**: a function of its box that lays cells, not a walk along its outline. The walk was tried for everything but the curved shapes and failed in the same three ways each time — a vertex shared by two slanted edges kept whichever was drawn first, a side steeper or flatter than a cell's diagonal turned into a staircase of elbows, and a shape's two halves rounded differently. So a slanted side is a slash a row and never moves more than a column a row (`lean`); a point is slashes in from above and below with posts between (`point_left`, `point_right`); an apex is centred whatever the width, two cells where the box is an even number across and three where it has a middle one (`roof`); an ellipse's rows come from its own equation, each step drawn in the wider of its two rows so the bottom half is the top's reflection (`arcs`, which with one side flat is also the delay and the and-gate). Below three rows or six cells there is no room for a picture and a shape is its box. Three tests walk every shape at nine sizes in both tiers: it draws nothing outside its box and reaches all four edges, it is the same read right to left where the shape is symmetric, and no run or post ends in the air. Two shapes use glyphs from outside box drawing — the stored-data shape is the pieces of a tall parenthesis, which are its curve at any height, and the stick figure's head is a ring.

**The glyph tier** (`:glyphs`, `wire::Glyphs`). Box drawing can leave a cell through the middle of an edge only straight on, so a line at any slope but the cell's diagonal is runs and elbows. The fifteen *light diagonal segments* of Symbols for Legacy Computing (U+1FBA0–1FBAE) join the middles of a cell's edges, and are exactly the fifteen non-empty sets of four strokes — a second resolver table, indexed the same way as the first. With them a line is walked on the half-cell lattice (`Grid::lattice`): it crosses each row's floor at the middle of one cell, and each stretch between crossings is a stroke out of one cell, a run, and a stroke into the last, so the run in one row and the run in the next are joined in a single column. Diamonds, triangles and the off-page connector's foot are drawn on the same lattice, which gives them a caret for an apex and a point at each side. The tier is `basic` unless the terminal is one known to draw the block itself (Ghostty, kitty, WezTerm, the VTE family — read from the environment in `Glyphs::detect`) or the reader says otherwise; it is kept in the config file beside the ink, `auto` being kept as the word and asked again at each start. Decisions worth knowing: the *wedges* of the same block (filled triangles at 1:2 and 2:1) are not used — a filled piece in an outline drawing reads as a different object, and the segments already give a line at every slope; heavy and double lines keep their elbows, since the block has no heavy segment and a heavy line with light steps is two lines; a cell with both an arm and a stroke draws the arm, since no glyph has both; and a PNG rendering is always basic, because it is drawn through a font and the fonts do not have them. Snapping to the lattice is measured from where a line starts with ties going to the nearer cell, so a line and its mirror image snap alike — rounding in absolute coordinates made a diamond's left side differ from its right.

Orthogonal routes leave a shape squarely from the edge they start on, since a route along an edge is invisible in braille and a mess in lines. The ink is the reader's preference, kept in the config file beside the theme; the PNG rendering follows it, and the clean picture never was braille. Left out, and why: a sextant "mosaic" ink (a third answer to the same question, and two inks are enough to maintain), and a plain-ASCII export (wanted for tickets, but it is an export with svgbob's alphabet, not a screen ink).

## Light and dark

Every colour on screen is one of two things. A *role* is what a thing is — ink, a dim hint, a panel's ground, the cursor's tint — and a *accent* has a meaning that must survive a change of ground — the cursor's yellow, a refusal's red, a layer, a named paint. `theme.rs` holds one `Theme` struct of both, in two instances, gruvbox dark and light, behind one accessor that reads a mode atomic; nothing else in the interface names a colour by value, and a test greps `src/ui` for bare greys so a new panel cannot regress. The mode comes from a flag, the config file (`~/.config/shapes/config.json`, the app's first preference, kept apart from the diagram because it is the reader's), the terminal's `COLORFGBG` hint, or dark; `:theme` switches and keeps it. There is no OSC query: the reply arrives among the keys and a handful of terminals answer wrongly, and a variable plus a one-word command covers every case. Named paints have two value tables in the ontology, dark and light, so the screen, a dark picture and a light one each take the value for their ground while the file keeps the name; the draw.io file is paper and takes the light one. A contrast test holds every role to 3:1 on both grounds, and the cursor's inverse label to 3:1 on every accent.

## Colour

A colour anywhere is one type, `Colour`: a palette name, or a hex. It is written to the file as the string the sheet shows — `"purple"`, `"#e6e6e6"` — so a file reads the way the sheet does, and the palette's ten names carry the terminal theme's own accents, whose hexes are the same in every export. One picker serves every colour field: names, recent picks, and a generated grid of twelve hues by eight lightnesses under a row of greys, laid out the way every colour picker is, so the hand knows where teal is. The picker writes nothing itself; what it picks goes back through `form::apply`, the same write typing the name would make.

## The document

`Document` is elements, relations and a little metadata (a title, and the view that says which layer it is). A tab is one of them, or five. Positions are world cells, `y` growing downward the way rows do. Elements have ids; relations name two of them. Removing an element removes every relation on it, because a line to nowhere is a file the loader would rightly refuse.

**A grouping's members are derived, not stored.** A composite *is* the box, so what is in it is what is drawn in it: nothing to keep in sync, nothing that can go stale when something is dragged out. Moving the box moves what is inside; dragging an element in is how it joins.

**Position is a statement, and it is read twice.** Archi makes a relation when an element is dropped into a group, and then has two things — the nesting and the relation — that can disagree. Here the nesting is the relation: `ontology::holds` names what a kind says of a box it is inside (a network *is provisioned in* an account, *is located in* a location; a node *is on* a network) and `ontology::spans` what a box says of one it lies partly over, and `Document::held` asks them of the picture every time. Nothing is kept. The verb comes from the two kinds and never from a label, which is why the infrastructure layer has four boxes — network, datacenter, location, account — where every other layer has one: a box called "AWS Account" that was a network could only ever say *is part of*.

**Lines that run together.** Five links into one gateway are best drawn as a rail with five drops, and then two things went wrong: a drop leaving the rail looked like a line crossing it, and every label, half way along its own line, landed on the rail on top of the others. Neither is fixed by the file — the file says five lines, and it is right. `Document::junctions` finds where two lines of one kind with a shape in common stop running together and every surface draws a dot there, the schematic's convention: a dot is a join, no dot is a crossing. Lines with no shape in common that lie on one another get none; a dot would say they were connected. `Document::label_spots` places every centre label for the whole diagram at once — half way, or the nearest place along its own line that is clear of other lines, labels, shapes and junctions — in file order, so the same file is the same picture. A label placed by hand (`label at`, or dragged) is never moved. Line jumps stay left out; a dot at the join does the work without them.

`held` is stricter than `members` and is a second reading on purpose. A move takes a shape by its centre so that one hanging over the edge still comes along; a claim about the model cannot be that generous, or a region whose centre falls inside a core network is *in* it. So a shape is in a box when all of it is, and a box across another spans it. A part does not span what its whole does — a subnet of a network across two zones is in one of them — so spanning is never worked out through *is part of*; and of nested boxes of one kind only the innermost is said, since the rest follows. A refused place is drawn and listed like a refused line: `:lint`, the header's count, `--check`. The trace (`gs`) is where it is read.

**Loading treats the file as untrusted.** Every relation must name two elements that exist; every box must be possible; a newer format is refused. A file that does not check out is refused whole rather than opened half-broken.

**Dirtiness is a comparison** against the serialized last-saved document, not a flag set on every edit — so undoing back to the saved state correctly reports clean, and quitting asks only when there is really something to lose. Quitting is the one action nothing downstream can catch, so it is the one action that interrupts; `:q!` and `ZQ` skip the question, `:o` and `:n` ask the same question for the same reason.

## The control surface

### Navigation — modal, vim-flavoured

There is no free cursor. The cursor is always **on an element**, and `hjkl` hops to the nearest element in that direction: strictly on that side, minimizing distance along the axis with a penalty off it. A count hops further. A composite is measured from its label, up on its top edge — its centre would coincide with whatever is drawn inside it, and the box would be impossible to hop to or away from.

`Tab` steps the cursor *onto* the element's relations, one at a time, in a stable order (outgoing, then incoming). Everything that acts on a relation — re-kind, remove, label, follow — is gated on standing on one, and the footer changes to say so.

`gd` on a relation goes to its other end; `^o` retraces and `^i` walks forward, the jumplist vim has. `f` puts a letter on every element and jumps to the one you press. `/` searches labels; `n`/`N` step. The camera follows the cursor, moving as little as it can, so travelling along a row nudges the view rather than recentring on every keypress; `zz` recentres on purpose. A large sheet has regions the cursor is not in, so the view can also be panned on its own: `zh zj zk zl`, `zH zJ zK zL`, shift+arrows, and `zv` for a mode where `hjkl` pan until `esc`. A pan marks the view as placed on purpose, and the camera stops following the cursor until the cursor next moves — otherwise the first draw after a pan would snap straight back.

A label can be dragged: `T` enters a mode where `hjkl` move the cursor's label anywhere, the outside of its shape included, and the offset is kept on the text style (or, for a relation, per node), applied in the one function every surface places labels with, so the screen and every export agree. The whole drag is one undo step.

### Shift+ctrl, and the terminal

`^H ^J ^K ^L` (shift+ctrl) move a shape four cells, and `^h ^j ^k ^l` (ctrl) open a linked shape on that side. A plain terminal cannot tell the two apart: shift+ctrl+h and ctrl+h are one byte, and ctrl+h is Backspace. So `main` asks for the kitty keyboard protocol where the terminal has it, and the app knows whether it got it. With it, the chords are what the table says. Without it, on the diagram the ambiguous chord is the **move** — the foundational control — and the linked shape keeps `o`, the corner chords and the reshape mode's sides; the `?` menu says so, and `:debug` names the kind of terminal. Inside a shape nothing changes, because there a ctrl chord already means one thing whether or not shift is down.

### Drawing a relation is two moves

`Enter` on an element takes hold of a relation; travel to another element with the same keys you always use; `Enter` drops it. The line follows the cursor, dashed, so the intent is visible the whole way, and `Esc` lets go without a trace. Dropping opens the picker — see the rules above — and landing on the new relation from the element it was drawn to means `x` undoes a mistake with one more key.

### The command table is the single source of truth

`?` opens a menu of every command, and what it shows depends on where you are standing: on a relation you can re-kind and remove; on an element you can relate and delete. That context is real, so the menu has to model it rather than print a fixed cheatsheet.

The temptation is to write that list next to the dispatcher. Then there are two descriptions of the same rules, and the day one changes is the day the help starts lying. So `ui/keymap.rs` holds **one table**, and everything reads it:

- the **menu** lists it, dimming what you cannot do *and saying why*;
- the **footer** is generated from it;
- **`on_key` refuses from it**. A command the table says is unavailable never reaches its handler, and the reason the footer prints is the same `&'static str` the menu dimmed it with.

**A command is keyed by its keystroke, not by its meaning.** `Enter` means three things depending on what the cursor is on — start a relation, drop one, re-kind one — so both its description and its availability are *functions* of where you are. A test asserts no two commands are ever available on the same key in the same place, because that invariant is what makes the lookup unambiguous.

**The footer is not a cheatsheet — the menu is.** Only two kinds of command earn a place along the bottom: `?` (which leads everywhere else) and the ones that act directly on whatever the cursor is on. A test caps the footer at six commands anywhere you can stand.

**The menu runs commands by replaying keystrokes into the dispatcher**, rather than calling handlers itself. There stays exactly one path through which anything happens.

**Bare keys are grammar; everything else is `:`.** Motions, relating, labelling, moving, deleting, undo, picking — the things vim itself would leave bare. Adding, arranging, checking, file I/O, the manual — `:add`, `:layout`, `:lint`, `:view`, `:refer`, `:idiom`, `:w`, `:help` — live on the `:` line, exactly the way vim keeps `:write` and `:set` off the letters that make up its motions. `ZZ`/`ZQ` are vim's own precedent for the one exception.

### The `:` line

`ui/excmd.rs` is the vocabulary — a flat table of `name`, `aliases`, `op`, `arg`, matched by exact alias first and then by unique prefix of the canonical name (vim's own rule; `:h` is registered as help's alias, not inferred). `ui/cmdline.rs` is the line's editing state, born fresh every time `:` opens; history lives on `App` because it has to outlive the line. What each command **does** lives in `App::run_excmd` — deliberately the opposite shape from `keymap::Cmd`, whose predicates are read-only on purpose so that "what can I press here" can never do anything.

**Tab-completion knows the shape of each command's argument**: `:add` completes kinds, `:view` completes layers, `:idiom` completes idioms, `:help` completes tags, `:w` and `:o` walk the filesystem the way a shell does. The wildmenu opens upward from the line, sized to its own content.

### The palette is a search

`:add` with no name opens it, and every letter thereafter is a query, so the arrows — not `j`/`k` — move the selection. It matches on what a kind *is* as well as its name, because the thing you cannot remember is never the term: typing `server` finds Node, `database` finds Data Object. Rows are grouped by layer and narrowed by the view. Choosing one adds the element beside the cursor and starts its label straight away, because a label is the next thing anyone types.

### Chrome

The rule is not "no borders". It is *the content defines its own edge, and chrome that repeats what the content already says is deleted*. The diagram owns the body and needs no edge — the terminal is the edge. A panel floating over it does need one, or it reads as text that has landed on other text; what it does not need is a drawn rectangle. A filled ground and a title strip separate it more clearly than a line does, and they cost one row instead of two. A `▸` marks the focused row, so rows do not shift sideways when the cursor arrives. There is no box-drawing character in `chrome.rs`, and a test says so.

The palette is a dark palette of a few accents — one for the cursor, one per layer, one for a refusal — and nothing reaches for a colour outside it. The cursor's element is yellow everywhere; a refused relation is red everywhere; a layer's colour is the same on the canvas, in the palette's headings and in the header badge.

### The manual

`:help` is the product, not documentation about it. The prose pages are authored; the layer, element and relation pages are **generated** from the ontology, including, for every kind, the relations it can start and receive — so `:help component` can never describe a component the rules do not have. A test asserts every `|link|` resolves to a real tag. The manual is a surface of its own, with a reader's keys.

## Layouts

**By flow**, the default: columns by rank, the *longest* path to each element from anything that nothing feeds — longest, not shortest, because an element must sit to the right of everything that leads to it. Every layer's lines have a direction worth reading that way: parent to child, caller to called, this task then that. Relations may form cycles, so the relaxation is bounded rather than run to a fixed point: a merely odd layout instead of a hang.

**By kind**: rows in palette order — on the application layer the services, then the APIs, then the topics — and within a row each element pulled toward the mean position of what it relates to in the row above. A diagram is one layer, so there is no stack of layers to draw; what a row can still say is what sort of thing, which is right for an inventory.

Both work in world cells and change nothing; the app applies them as one undo step.

## Export

`:export` writes a draw.io file. The mapping is deliberate rather than pixel-faithful: each kind keeps its shape, each layer takes a pastel of its own colour, and each relation takes the line and arrowheads of its notation. Cells become ten by twenty pixels, roughly a terminal cell's aspect, so the picture keeps its proportions.

## Tests

About two hundred and seventy, in under a second. Names read as claims — `a_refused_kind_is_still_drawn_and_marked`, `dirtiness_is_a_comparison_so_undo_makes_it_clean_again`. Three kinds are deliberate:

- **Anti-drift tests** between two halves that can disagree: every kind described, every idiom clean, every link resolving, the spec the same bytes twice, the rules the app enforces the same rules the spec tabulates, no pair of kinds both joined and referred, every old file name landing on a kind that still exists.
- **Real-path tests** that drive the app the way fingers do — `press(&mut app, "vl ")` — rather than calling handlers.
- **Invariant tests** on the command table: no two commands live on one key in one place; the footer never exceeds six.
