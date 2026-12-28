# High-level frames: a box shown shut

Status: plan only. The business-to-data chains it relies on are built (`ontology::derived`:
work *is supported by* the database its software uses, and *concerns* the entity behind the
object type it concerns).

## What is wanted

An architecture review needs a high-level diagram (HLD) of many low-level diagrams (LLDs):
`Order to cash` → `Commerce` → `Orders DB`, rather than twelve services, four APIs and a topic.
It is a frame, since it crosses layers. Two things are missing today:

1. **A frame cannot stand one shape for many.** Its shapes are copies of model shapes, one
   for one, and in a workbench it keeps only the model's shapes
   (`App::frame_keeps_to_the_model`).
2. **A frame cannot show the lines of what it leaves out.** Today a line between two shapes
   is drawn only when both of them are on the frame.

## The idea: a summary is a model box, shown shut

The model already has boxes that stand for what is in them, and the registry already records
what each one holds (`Registry.nestings`, from `holds`, read off position):

| Layer | Box | Holds, verb |
|---|---|---|
| application | `System`, `OntologyApplication`, `PlatformApplication` | *is part of* |
| ontology | `ObjectTypeGroup` | (type group) |
| infrastructure | `Account`, `Organization`, `Workspace`, `Project`, `Datacenter`, `Location` | *is provisioned in* / *is located in* |
| data | `Schema` | *is part of* |

So the HLD box is not a new kind. It is one of these, **shut** on a frame:

- **Shut:** the box is drawn small with a count (`Commerce — 12 inside`), and none of its
  members is drawn on the frame.
- **Members:** the registry's nestings of that box, followed down, *not* what is drawn
  inside it on the frame. That is the one difference from an open box: an open box's
  contents are read off position (`Document::members`); a shut box's are read off the model.
- **Lifted lines:** every line, reference or derived chain the model has between a member
  and something on the frame is drawn once, from the shut box, with its verb. Two
  members that say the same thing of the same far end make one line, labelled `×2`. Different
  verbs to one far end make one line each.

Result for the example: `Order to cash —realizes→ Commerce`, `Commerce —uses→ Orders DB`,
`Order to cash —is supported by→ Orders DB`. All three are worked out every time and never
stored.

## Where the summary comes from (decision needed)

A frame in a workbench holds only the model's shapes. So `Commerce` has to exist in the model:

- **(Recommended) A context diagram on the layer.** Someone draws an application-layer diagram
  with `System` boxes around the services: "Orders service is part of Commerce". It is a
  statement in the model, so it is reviewed, it shows up in the registry, and `:lint` catches
  contradictions (`ontology::holds_alone`: a service drawn in two systems in two files is
  already flagged by `Registry::elsewhere`). The HLD frame then shuts it.
- **(Alternative) A box only the frame defines.** This is quicker to draw, but it breaks
  "a frame holds only the model's shapes" and would need a member list stored on the frame.
  AGENTS.md forbids that for groupings, and `Document::members` exists to avoid it.

The rest of this plan assumes the first option.

## What it touches, one home each

| Concern | Home | Note |
|---|---|---|
| Which boxes may be shut, and whether a lifted line keeps the member's verb | `ontology::sums_up(kind) -> Option<..>` (new, in the ontology) | One table. Say no for `SecurityGroup` and `Network`: they guard and route, they do not stand for what is in them. `Role` is a lane. |
| Whether a box is shut | `Element.shut: bool`, `#[serde(default)]`, only meaningful on a frame | A `CURRENT_VERSION` note; older files open unchanged. It is view state, like a camera, not a statement. |
| A shut box's members | `Registry::inside(key) -> Vec<Key>` (new), off `nestings`, transitive | It is the one place this is answered. `Document::members` is left alone: it answers the open case. |
| Lifted lines | `Registry::lifted(frame_doc) -> Vec<Lifted>` (new): `{from, to, kind, verb, count}` | Asks `ontology::says` / `allowed` for each pair, the same as `i` and `e` do. It adds no rule of its own. |
| Drawing them | `Scene.lifted`, computed once a frame by `App` | `canvas.rs`, `clean.rs`, `export`, `drawio_export` all read it. Exports get it in the job's payload (`App::start_job`), since the job has no registry. |
| Shutting and opening | `Cmd` in `keymap::COMMANDS`: `za` (vim's fold toggle; `zo` is zoom out, `za`/`zc` are free), `:shut` / `:open` in `excmd::COMMANDS` | Shutting takes the members drawn on the frame off it (one undo step). Opening draws them back by `i`'s path (`set_in_its_box`). |
| Two copies of one thing | `:lint` on a frame | A member that is also drawn on its own beside its shut box is listed, not refused. |
| Picking a lifted line | The context menu lists the members behind it; `enter` there opens the box | A lifted line is not a relation, so it cannot be deleted or relabelled. The menu says so. |
| Manual | `ui/manual.rs`, a `*shut*` page, linked from the frame page | It lists the steps and the keys. |

## Decisions to make before building

1. **Summary source.** Go with the context diagram (above)? Or frame-defined boxes?
2. **Business summaries.** A `Process` is already the business layer's high-level thing, but
   its tasks are joined by sequence lines and are not *inside* it. One option: let a shut
   process lift its tasks' references (the tasks reached by its sequence), so
   `Order to cash —realizes→ Commerce` holds even where only the tasks refer. The other:
   leave business shapes as they are.
3. **Nested summaries.** `Commerce` inside `Retail platform`: shut the outer one only, or
   allow both at once. Recommend: a shut box swallows any box inside it, so only the
   outermost shut box is drawn.
4. **How a count reads.** `×3` on the line, or the members' names in a tooltip-style panel on
   hover, the way problems are set out (`App::draw_problems_by_shapes`).
5. **Infrastructure in the executive picture.** Shut an `Account` (`AWS prod — 40 inside`)
   with `Order to cash —is supported by→ AWS prod`? This lifts through *is provisioned in*,
   which reads well, but it is a stronger claim than *is part of*. It stays under
   `ontology::sums_up` either way.

## Slices

1. `ontology::sums_up`, `Registry::inside`, `Registry::lifted`, with invariant tests (every
   lifted verb is one `says` gives; nothing lifted when nothing is shut).
2. `Element.shut`, `za`, `:shut` / `:open`, drawn on the canvas, with real-path tests
   (`press(&mut a, "za")`).
3. Lifted lines in the clean picture, draw.io, PDF/SVG and the portfolio.
4. Manual page, `:lint` for a member drawn twice, and an idiom: an HLD frame over the mock
   (`shapes --mock`) as the worked example.
