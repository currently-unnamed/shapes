# Planes: seeing the whole stack

Status: plan only. Nothing here is built; the 2D view comes first and is now in the draw.io style.

## What a plane says about the one below it
The rule: **a thing refers only to the layer directly beneath its own.** Everything else is derived.
The verbs live in `ontology::refers` and `ontology::derived`; `README.md` has both tables.

| Step | Direct reference | Read back from below |
|---|---|---|
| Business → application | work **realizes** software | is realized by |
| Application → ontology | software **applies** an object type, action type or function | is applied by |
| Ontology → infrastructure | an object type **is embodied by** a database or storage | embodies |
| Ontology → infrastructure | an object type **is constructed by** a transform | constructs |
| Infrastructure → data | a database or storage **stores** an entity | is stored in |
| Infrastructure → data | a transform **outputs** an entity | is output by |

Derived, never stored: work **concerns** the ontology; software **uses** the database and **reads and
writes** the entities; an object type **is backed by** the entities. The picture draws only the direct
references; `--planes --derived` adds the rest, dashed.

A **transform** is an infrastructure kind (Foundry's term), not a layer: its inputs are `input` lines on the
infrastructure plane, from a database, a storage or the transform before it. Because a transform
outputs its own dataset, an object type constructed by one is backed by exactly that dataset — or by
none, if it is edit-only and the transform outputs nothing.

Known imprecision of deriving (through a database, not a transform): a database that stores several entities makes every object type it
embodies "backed by" all of them, and every service over those object types "read and write" all of
them. The model can no longer say which entity backs which object type.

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
3. **Done.** `planes::picture` sets each layer's own clean picture, flat and at its own size, on a leaning sheet, the sheets
   one over another from data up, with a riser for every direct reference in the colour of the layer it
   points at, red when refused; derived ones only with `--derived`, dashed. `shapes --render <file> <out> --planes`.
4. **Done.** In the app: `gV` / `:planes` renders the stack and opens it; `gs` / `:trace` lists, for
   the cursor's shape, what it rests on and what rests on it through every layer, and enter goes
   there (`gR` comes back).

`shapes --mock <file>` writes a mock architecture (a shop's order-to-cash on all five layers) to try
all of this on.

## Still open
- The manual (`ui/manual.rs`) has no page for the planes, the trace, `--mock`, `--planes` or `--clean`.
- Where many risers converge on one thing their verbs can still crowd each other.
- A riser between layers that are not neighbours passes over the sheets between them.
