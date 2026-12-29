# High-level diagrams: a summary tab

Status: built, but for what the last section lists as left. The business-to-data chains it relies on
are built (`ontology::derived`: work *is supported by* the database its software uses, and
*concerns* the entity behind the object type it concerns).

This replaces an earlier plan that drew a box *shut* on a frame. That plan put two sets of
rules in one tab: a frame's contents are read off position, its lines are stored and it works
from a bare file, and a shut box reversed all three. The frame is left as it is.

## What is wanted

An architecture review needs a high-level diagram (HLD) of many low-level diagrams (LLDs):
`Order to cash` → `Commerce` → `Orders DB`, rather than twelve services, four APIs and a topic.

## How it is used

The home workbench is the one repository of every LLD and HLD of the enterprise. A new
application is taken in there as a proposal, and the pull request that carries it holds the
discussion while it is checked in, reworked and refined.

1. **Intake.** A team feeds what it has — a PRD, a diagram of another system — and
   `--ontology` to an LLM. From a PRD alone it asks for a coarse model: a `System` box for each
   system named, one placeholder service in each carrying the lines intended, the data stores,
   the external systems, the process and a few tasks. A team at home in the process asks for
   the whole LLD.
2. **Proposal.** The diagrams are marked experimental (`X` on the file's row in the workbench)
   and checked in. They are part of the model from then on, and say so wherever they are seen.
3. **The HLD.** A summary tab, with the process, the systems, the data stores and the external
   systems placed. Its lines are the model's. A tile reads `Commerce · 1` while the design is
   one placeholder and `Commerce · 12` once it is worked down; nobody redraws it.
4. **Review.** `--check`, a review of the tab (`:review`), the sheet for the board. A diagram
   the board turns down is out of the model; one it approves has its mark taken off.

Top-down and bottom-up are the same steps: only how much is under the summary differs.

## The idea: a fourth kind of tab

| Tab | What is on it | Its lines |
|---|---|---|
| architecture | a layer of the model, drawn | drawn and stored; the model itself |
| frame | shapes you pick, of any layer | lines you pick, stored, judged by `says` |
| **summary** | shapes you pick, of any layer | **every line the model has among them, worked out, never stored** |
| freeform | plain shapes | plain links |

A summary (`View::Summary`) is one `Document`, as a frame is. Three rules hold it:

1. **A box stands for what the model draws in it.** A `System`, an `Account`, a `Schema` on a
   summary is drawn as a tile with a count (`Commerce · 12`). Nothing is drawn inside it.
   Its members are the registry's nestings (`Registry.nestings`), followed down, never
   position on the summary. Position on a summary says nothing: `Document::held` is not
   asked there.
2. **Each model thing is stood for by the nearest of itself and its boxes that is on the
   summary.** Place `Commerce` and its services are stood for by it. Place `Orders service`
   beside it and that one service stands for itself, the other eleven for `Commerce`. Place
   `Retail platform` only and it stands for `Commerce` and everything in it. This one rule
   settles nesting, a member drawn beside its box, and lines between two boxes.
3. **Every line is worked out.** For each line and reference the model has, the two ends are
   replaced by what stands for them. Ends that come to the same shape are dropped. Lines
   that come to the same two shapes with the same kind and verb are one line with a count
   (`×3`). A chain of references is followed through things nothing on the summary stands
   for, and stops at one something does — as a frame's chain stops at a thing on the frame.
   Nothing is kept in the file but the shapes and where they are.

Result for the example: `Order to cash —realizes→ Commerce` and `Commerce —uses→ Orders DB`.
Take `Commerce` off and the chain runs through: `Order to cash —is supported by→ Orders DB`.

To see inside a box, go to the diagram that draws it open, or place its members. There is no
open and shut.

## The grammar does not change

A summary adds no pair and no verb. That is the line this plan must not cross.

- A line's kind and verb come from the two **things** the model joins, never from the boxes
  that stand for them. A `System` still refers to nothing; `Commerce —uses→ Orders DB` is
  `says(Service, Database)`, said of a member.
- `allowed`, `refers`, `derived` and `holds` are asked exactly as the layers and the frame ask
  them. `ontology::sums_up` is the only new table, and it says which boxes stand for their
  contents — a fact about presentation, not about what may be said.
- Where a pair is both said and derived (*uses*), the derived line is dropped, by the one
  decision `planes::compose` already makes. Do not make it a second time.
- The registry takes no entry, edge or nesting from a summary, as it takes none from a frame.

## What a summary is not given

- **No stored lines.** `doc.relations` stays empty. Connecting, deleting or labelling a line
  is refused, each with what to do instead: `a summary's lines are the model's — draw this on
  its layer`.
- **No layers, references or planes**, as a frame has none.
- **No lines without a workbench.** A summary opened from a bare file draws its shapes and
  says once where its lines are read from.
- **No unsaved work of other tabs.** The registry is what the files and the export say, as
  it is for a frame's name completions.

## One home each

| Concern | Home | Note |
|---|---|---|
| The tab kind | `View::Summary`, last in `View::ALL`; `View::KINDS` is four | Serde name `summary`. Noted on `WORKSPACE_VERSION`; older files are untouched. |
| What a frame and a summary share | `View::crosses_layers()` | Copies, no `refs`, kept to the model's shapes in a workbench, nothing taken into the registry. `is_frame()` is left where the answer is the frame's own. |
| Which boxes stand for their contents | `ontology::sums_up(kind)` | A reason for each box that does not: network, security group, role, plain grouping. Printed by `--ontology` under `summary`, and in the manual's page. |
| The model's edges, export and diagrams merged | `summary::edges` | `App::expand_rows` and `App::link_to_what_is_here` still merge their own (left, below). |
| What stands for a thing, and the lines | `summary::Model::stands`, `Model::lines` → `Summed` | Pure functions of a registry, an export and a document. |
| Drawing | `summary::drawn` — the document cloned with the lines added as relations | The screen (`App::as_drawn`) and every picture are handed the copy; nothing that edits, saves or lints is. |
| Pictures | `:export`, `:render`, `V` take `as_drawn`; `portfolio::export` is handed the workbench's root and reads the model itself | |
| The review | `Review.lines`: `Summed::digest` at the seal, in `App::set_review`; compared in `blueprint::Reviewed::standing` | `Review.of` is unchanged. Listed in `ontology::review`'s fields. |
| Keys | `keymap::COMMANDS`: `o`, `e`, `R`, `g`, `gs`, `gf`, `gx`, `gV`, `^u`/`^d` each refuse a summary with what to do; `enter` opens the diagram that draws the shape | `keymap::SUMMARY_LINES` is the one sentence. |
| Making one | the new-tab dialog's fourth tile, `:tabnew summary`, `S` in the workbench | |
| Experimental | `Workspace.experimental`, set by `workbench::set_experimental`, `X` in the workbench; `Registry::proposed` | A thing only experimental files draw, or whose status is experimental, is drawn experimental on a summary. |
| `:lint` | `Summed::idle` (a box that stands for nothing), `App::not_borne_out` (shapes the model lacks), lines a file came with | Said, not counted. |
| Words | the manual's `*summary*` page, `AGENTS.md`, `DESIGN.md`, a rule in `RULES` | |

## Decisions taken

1. **The proposal stage.** A box's lines come from its members, so a proposal is a coarse
   model on the layers — a system with one service in it and what it uses — in a file marked
   experimental (`X`), checked into the home workbench on a branch. The pull request carries
   the discussion. The summary over it draws those shapes and lines as experimental. When the
   design is accepted the mark is taken off; nothing is redrawn.
2. **A role and a process do not stand for their tasks.** `sums_up` gives the reason.
3. **A line shows its verbs and counts** — `realizes · uses ×3`. Nothing lists what is behind
   a line yet.
4. **A thing in two boxes both on the summary** has its lines from each.
5. **The review is sealed to the lines as well as the shapes** (`Review.lines`), compared
   wherever a model is in hand.
6. **A line's layout is the summary's; the line is not.** Lines that route themselves cut
   through shapes, and a summary is in part a presentation. Bends, ports, route and the
   label's place are kept in the file by the two shapes a line joins (`Document.laid`), set
   by the keys and the mouse that set them on any diagram. No kind, verb or fact is kept.
7. **A derived chain stops at the first thing a shape on the summary stands for.**
8. **Everything said from one shape to another is one line**, since lines between the same
   two shapes route over each other.

## Left

- A panel, on a line, of the model's lines behind it with their facts; `enter` on a row to
  that diagram.
- `e` on a summary (offer what the model joins to what is drawn).
- `App::expand_rows`, `App::link_to_what_is_here` and `App::workbench_references` sharing
  `summary::edges`.
- `--check` says nothing of a summary's boxes; `:lint` does.
- `as_drawn` works the lines out again every frame. Not measured on a large workbench; keep
  the answer by the registry's reading if it shows.
- A worked example over `shapes --mock`.
