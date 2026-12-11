# Planes: seeing the whole stack

Status: plan only. Nothing here is built; the 2D view comes first and is now in the draw.io style.

## What a plane says about the one below it
The verbs live in `ontology::refers`; `README.md` has the table. Your five sentences, as built:

| Sentence | How it is held |
|---|---|
| Data is stored in infrastructure | A reference: entity → database/storage, "is stored in". |
| Infrastructure stores data | The same reference read from the other end (`ontology::read_back`). Never stored. |
| Infrastructure embodies an ontology | Derived (`ontology::derived`): an object type is backed by an entity that is stored in a database, so the database embodies the object type. Never stored. |
| Applications apply an ontology | A reference: service/microservice/micro UI/API → object type, action type, function, "applies". |
| The business process realizes the application | A reference: process/task → service, microservice, micro UI, API, external system, "realizes". |

The infrastructure still refers to nothing. Both readings of it are worked out from the references
other layers make, each time, so they cannot disagree with them.

## The shape's three corners (the clean render, draw.io sized)
Top-left 9px: the shape's type. Centre 12px: its name. Bottom-left 9px: what it refers to, in the ink
of the layer it points at, red when the rules refuse it or the target is gone. Fills are paper; the
layer is said by ink, so it reads at a glance without a pastel per layer.

## What "Hosting Type" is
It is the reference, not a caption to be typed: the bottom-left text is the name of what the shape
refers to on another plane (`Element.refs`), set with `R`. No new field is needed.

## The view
Five layers stay five `Document`s (AGENTS.md: layers do not connect). A plane view is a *read-only
composition*, never a sixth document: it lays the five out as stacked planes, bottom to top
(data, infrastructure, ontology, application, business), and draws each element's `refs` as
vertical risers between planes. References are the only thing that crosses; the view shows them
and never creates a line.

1. **Stack (isometric)**: each layer a tilted sheet, risers drawn from a reference's two ends.
2. **Trace**: select an element, light the chain of references up and down the stack.
3. **Slice**: collapse to two adjacent planes side by side for a close look.
4. **Gaps**: a plane's elements with no reference up or down, and dangling (red) refs, from `referred`.

## Steps
1. **Done.** Verbs renamed, `read_back` and `derived` added, with tests.
2. **Done.** `planes::compose` reads a tab's layers as a `Stack` (planes from the ground up, a riser
   per reference, derived risers marked). `shapes --planes <file>` prints it in words.
3. **Done.** `planes::picture` lays each layer's own clean picture on a leaning sheet, the sheets
   one over another from data up, with a riser for every reference in the colour of the layer it
   points at — dashed when derived, red when refused. `shapes --render <file> <out> --planes`.
4. **Done.** In the app: `gV` / `:planes` renders the stack and opens it; `gs` / `:trace` lists, for
   the cursor's shape, what it rests on and what rests on it through every layer, and enter goes
   there (`gR` comes back).

`shapes --mock <file>` writes a mock architecture (a shop's order-to-cash on all five layers) to try
all of this on.

## Still open
- The manual (`ui/manual.rs`) has no page for the planes, the trace, `--mock`, `--planes` or `--clean`.
- Where many risers converge on one thing their verbs can still crowd each other.
- A riser between layers that are not neighbours passes over the sheets between them.
- Text on a sheet is carried by its middle and shrunk, so a shape's several references, set side by
  side on the flat layer, stand a little apart on the sheet.
