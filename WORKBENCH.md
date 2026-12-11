# The Architecture Workbench — plan

Status: in progress. Decisions taken on 2026-12-11 are marked **decided**; the table under
*Bringing the old line across* says what is built.

## Goal

Several people work on one architecture and merge with git, the way a team merges code. Today
a workspace is one JSON file, and two people who each add a shape cannot merge it. coArchi
solved the same problem for Archi by exploding the model into one small file per thing inside
a git repository and putting the model back together on load. This is that idea, fitted to
what shapes stores, inside the thing this project already named: the **Architecture
Workbench**.

Git is the user's (**decided**): the app writes files that merge well and reads whatever a
merge leaves, and never runs git.

## Prior art: the Workbench on `origin/main`

The name and half the feature already exist — upstream, not here. `origin/main` (through
v0.1.7, 2026-09-28) carries 18 commits this branch does not have, and this branch's three
"rebuild architecture" commits started from `23aba9d`, before them. What those commits
built (`fccbfd2` coArchi, `7cd0276` context menus and workbenches, `0a40a0b` building
workbench):

| piece | where upstream | what it is |
|---|---|---|
| The workbench's filesystem | `src/workbench.rs` (255 lines, no terminal types) | A real folder of folders and diagram files: `scan`, `new_folder`, `new_diagram`, `rename`, `move_to`, `delete`, and `sanitize` for typed and imported names. Every folder is shown, empty or not — "org structure under active management". |
| The panel | `src/ui/workbench.rs` | Docked on the left, `W` / `:workbench <path>` / `:wb`. `n N r m p d`, `/` to narrow by name, `g/` to grep what is drawn inside every diagram. |
| Remembered workbenches | `config.rs`: `workbenches`, `sessions` | Every folder opened, most recent first; the tabs left open in each, restored once on reopening. The start dialog's third choice. |
| The element registry | `src/registry.rs` | Every distinct element across every diagram under the root, once — identity by `api_name`, else label, within a kind. Drift between diagrams is resolved silently (the sighting with the most properties wins). |
| Conflicts | `src/ui/conflictpick.rs` | Only for a Foundry ontology import that disagrees with the registry: keep or take, one at a time. In memory, never written back. (Here it is different, on purpose — see below.) |
| coArchi import | `src/archimate_import.rs`, `--import-coarchi <src> <dst>` | A coArchi repository read straight to a workbench: one file a view, folders mirroring the repository's. |

What that Workbench does not do is the thing this plan is for: each row is still one
monolithic workspace file, so two people editing one diagram still cannot merge. And its
registry guesses identity from names, because nothing had an id that survived a file.

## Bringing the old line across

**Decided:** the rebuild is the future, and what the old line did comes across to it — "how
it behaved then is how it should behave now". Upstream is the specification; the code is
written against this branch's `App` and its five layers.

| what | upstream | here |
|---|---|---|
| Windows support | `2eac539` | **done** — `%APPDATA%` for the config, the Windows build target and PowerShell installer, CI on Windows; and two things upstream never had: fonts are looked for in the Windows font folders, and a preview opens through `start` |
| draw.io import | `src/drawio_import.rs`, `:import` | **done** — see below for what changed |
| The Workbench's filesystem and panel | `src/workbench.rs`, `src/ui/workbench.rs` | **done** — `W`, `:workbench`, `:wb`; a row is one workspace file, opened as added tabs that save back to it |
| Remembered workbenches, sessions, the start dialog's third choice | `config.rs`, `ui/start.rs` | **done** |
| The element registry and the panel's *elements* section | `src/registry.rs` | **done** — reads every layer of every tab; a reference is an edge too |
| `g/` — grep across every diagram | `src/ui/grep.rs` | **done** |
| Foundry ontology import, `:tree`, `e` expand | `src/foundry_import.rs`, `ui/tree.rs`, `ui/expandpick.rs` | **done** |
| The conflict dialog | `src/ui/conflictpick.rs` | **done** |
| The import browser (`:import` with no path) | `src/ui/importdlg.rs` | **done** — on the one folder walk the start dialog uses (`ui/browse.rs`) |
| coArchi and ArchiMate import | `src/archimate_import.rs`, `--import-coarchi` | **not wanted** (decided) |

Where the Workbench now differs from upstream, each on purpose:

- **Opening a row does not make a clean session dirty.** Upstream asked "unsaved changes?"
  on `:q` straight after opening or restoring.
- **A restore says what actually came back**, and keeps the panel up if nothing did.
- **A saved session lists only the tabs under that workbench**, not every sourced tab.
- **The wheel moves through the rows**, and a click is ignored while the delete question is up.

Known and left as upstream had them, to fix when a row becomes a folder (step 3): a tab
whose file is renamed, moved or deleted in the panel keeps its old path, so a bare `:w`
recreates the file there; and dirtiness is one flag for the whole session, so a bare `:w`
on one workbench tab marks unrelated unsaved tabs saved.

Where the five layers change what an import means:

- **A foreign draw.io line is a plain link wearing its look**, not the kind that happens to
  be drawn the same way. Upstream matched a line's style against every kind's notation; with
  five layers that would label a stranger's dashed arrow "publishes" and have `:lint` refuse
  it on a freeform tab.
- **An imported diagram is the layer it holds**: plain shapes make a freeform tab; shapes of
  a layer make an architecture tab showing that layer.
- **A line with a loose end is left out and counted**, where upstream refused the whole file.
  draw.io files in the wild have them.
- **A Foundry datasource has no kind of its own any more.** Upstream drew a `Datasource`
  joined to its object type by a `BackedBy` line. Here that is exactly what a reference
  says: an object type *is embodied by* a database or storage on the infrastructure layer,
  and what backs it is derived. So the import makes the datasource an infrastructure
  `storage` and the object type refers to it — nothing is drawn between them. `e` lists it
  with the reference's own verb ("is embodied by"), places the storage on the
  infrastructure layer as that layer's undo step, and leaves the view where it is. This is
  the one place the Foundry import cannot behave as it did, and is yours to overrule.

Where the Foundry import now differs from upstream, each on purpose (**decided**
2026-12-11: "identity should always be checked against the RID"):

- **A shape carries its RID, saved** (`Element.rid`). Upstream kept where a shape came from
  in memory, by element id: `e` did nothing on a diagram opened from a file, and after an
  undo a hand-added shape could inherit a deleted one's connections. What a shape is known
  as is now read off the shape (`ui::known`) — its RID, or the registry's name for one that
  has none — and nothing is remembered beside it.
- **The RID is the only match.** The importer turns an export's own ids into RIDs as it
  reads; the registry's identity is the RID where there is one (`Ident::Rid`) and a name
  only where there is not. A hand-drawn `Customer` is never taken for the export's.
- **The export is the workbench's, and kept in it**: `foundry.ontology` in the root, a
  byte-for-byte copy, read when the workbench is opened. `:import` no longer empties the
  session — it draws nothing, so it replaces nothing.
- **A second import is an update.** What changed since the last export is said; a type
  drawn differently is asked about, and "take" rewrites the shapes that draw it — an edit in
  an open diagram, a rewritten file otherwise — where upstream changed only the registry's
  memory and forgot it at the next rescan; a type the export no longer defines is marked for
  `:lint` (`Index::gone`).

Still open: a line has no RID, so a link type removed in Foundry is counted in what
changed but not marked on the diagrams that draw it; `--check <file>` has no workbench and
so no export to judge by; and a diagram saved before shapes kept their RID has none — its
shapes are matched to nothing until each is given one (`rid`, in the properties dialog).

## The two words

**Decided:** the root folder a team shares — the git repository — is the **Architecture
Workbench**. Inside it are ordinary folders, and **workspaces**: what `model::Workspace` has
always been, one architecture's tabs and layers. A workspace is a folder too (**decided**:
"a folder should be the space for the workspace"), so the single file stops being how a
workspace is kept and becomes how one is exchanged.

## Why the one file does not merge (measured on `examples/mock.json`)

1. **Ids collide.** `ElementId` is a `u32` handed out in order, per layer
   (`Document::alloc_element_id`). Two people who each add a shape to the infrastructure layer
   both make element 7. Git merges that without a conflict, and `persistence::validate`
   then refuses the whole file: "element id 7 is used twice". Worse, a reference
   (`Ref { layer, id }`) or a line written against one person's 7 now means the other's.
2. **Everything is one array in one file.** Drawing order is the order of `elements`, so two
   additions are two edits at the same place — the end of the array — and conflict.
3. **Counters are shared lines.** `next_element_id` and `next_relation_id` change on every
   addition; two additions always conflict there.
4. **What I am looking at is in the file.** `Workspace.current`, `Tab.layer` and
   `Metadata.layer` (the drawing layer new shapes go on) change when someone turns a page,
   and conflict with everyone else who did.
5. **Loading is all or nothing.** A relation whose end was deleted on the other branch makes
   the file unopenable. After a merge that is the normal case, not corruption.

## The folder

```
acme-architecture/                    the Workbench: a git repository
  .gitignore                          local.json, everywhere
  retail/                             an ordinary folder — org structure
    order-to-cash/                    a workspace: it holds a workspace.json
      workspace.json                  format version; the tabs, in order, by id
      local.json                      which tab and layer are showing — never committed
      tabs/
        3f6c1e0a-…/                   one tab
          tab.json                    its name
          data/
            layer.json                page settings, drawing layers
            elements/9b2d7c44-….json  one shape
            relations/0e51a8f3-….json one line
          infrastructure/ …           the same, for each of the five
```

A freeform tab has one layer folder, `freeform/`. The mock model is 1 file of 669 lines today
and would be 49 files, most of them under 15 lines.

**Named by UUID alone** (**decided**). A file's name never changes, so a rename in the app is
an edit to one line of one file and never a file rename, which git handles badly when someone
else edited the same thing. A tab's folder is named the same way: its name is in `tab.json`.
The cost is that a pull request lists files by UUID; `shapes --changes` (step 7) says what a
commit did in words.

**One thing, one file.** A shape, with its geometry, look, schema rows and references; or a
line, with its ends, labels and facts. Adding, changing or deleting one touches one file, so
two people working on different things never meet.

**One field, one line.** Files are written with sorted keys, one per line, and a trailing
newline — the rule `--ontology` already keeps for byte stability. Then git merges two edits
to the *same* shape too, when they are to different fields: one person moves it (`x`, `y`)
while another renames it (`label`). A schema's rows are one row per line for the same reason.

**A save writes only what changed.** Unchanged files are not rewritten, so a commit shows
what was done and nothing else. Deleting a shape deletes its file.

## What has to change in the model

**A stable id.** `Element`, `Relation` and `Tab` each get `uid` — a UUID (version 4), made
once when the thing is made and never changed. (A new dependency: the `uuid` crate, or
sixteen bytes from the system and the formatting by hand. The source of the bytes is passed
in, so tests give a counter.) In the folder it is the file's name, and
a line's ends and a reference's target are written as UUIDs. The `u32` ids stay what they are
in memory — the handle every command, test and undo step uses — and are simply numbered on
load; they and the two counters are not written to the folder at all. The single file keeps
its `u32`s and gains the `uid`, so a workspace exported to a file and brought back is the
same workspace.

This is a format change: a note on `CURRENT_VERSION` (4) and, for a tab's id, on
`WORKSPACE_VERSION` (5); `#[serde(default)]` on `uid`; and an
older file is given uids as it is opened.

**Drawing order as a field.** Order in the array becomes `z` on each shape and line: a number
with gaps (10, 20, 30…), ties broken by uid. `raise` renumbers only what it moves. Without
this, order would need a list file that every addition edits — the conflict the folder exists
to remove.

**View state out of the shared files.** `current`, `Tab.layer` and `Metadata.layer` are
written to `local.json`. In an exported file they stay where they are.

**A merged tree always opens.** A line whose end is gone, or a file git left
with conflict markers, does not refuse the workspace. The line is kept and listed by `:lint`
as "a line whose end is gone" — the same treatment a reference to something deleted already
gets, and for the same reason. A file with markers is named, skipped, and counted in the
header's `⚠`. The rules stay advisory; so does the loader.

Each of these has one home: `persistence.rs` grows a `folder` half (read a tree to a
`Workspace`, write a `Workspace` to a tree), and nothing above it knows which form it has.

## Steps

Each ends green — tests, zero warnings, the five clippy notes — and is its own commit.

0. **Bring the old line across** (above) — the Workbench as it behaved, with a row still one
   workspace file. Steps 3 onward then change what a row is.
1. **Stable ids.** `uid` on elements, relations and tabs, made on `add`, `connect` and a new
   tab, kept through undo as the same one and through copy/paste as a *new* one. Format
   note; old files gain ids on open.
   *Tests:* `a_uid_is_made_once_and_survives_a_save`, `a_pasted_shape_is_a_new_thing`,
   `an_old_file_is_given_uids_and_opens`.
2. **Order as `z`.** Replace array order with the field; `raise` and the drawing-layer
   browser use it.
   *Tests:* the existing raise tests, unchanged in meaning;
   `two_shapes_added_apart_keep_an_order_that_does_not_depend_on_who_merged_first`.
3. **The workspace is a folder.** `persistence` reads and writes the tree; the app opens a
   folder, `:w` writes it, and a new workspace is made as one. A `.json` given on the command
   line still opens, and `:w` then asks once where its folder should go. `shapes --export
   <folder> <file.json>` and `--import <file.json> <folder>` are the exchange.
   *Tests:* `a_workspace_survives_the_folder_and_back_byte_for_byte` (anti-drift, over every
   idiom and the mock), `a_save_touches_only_the_files_of_what_changed`,
   `the_folder_is_byte_stable`, `an_old_file_opens_and_is_saved_as_a_folder`.
4. **Merges that open.** The advisory loader; `:lint` and `--check <folder>` report dangling
   ends and unreadable files, so CI can refuse a bad merge.
   *Tests:* real merges, made with git in a temp repository —
   `two_people_adding_shapes_to_one_layer_merge_clean`,
   `a_move_and_a_rename_of_one_shape_merge_clean`,
   `deleting_a_shape_someone_else_drew_a_line_to_opens_and_is_listed`,
   `a_file_left_with_conflict_markers_is_named_not_fatal`.
5. **The Workbench's filesystem.** `src/workbench.rs` from upstream, with a workspace as a
   leaf; its own tests come with it, plus `a_folder_with_a_workspace_json_is_a_row_to_open`.
6. **The Workbench panel.** `W`, `:workbench`, the start dialog's third choice, the
   remembered list and sessions — rewritten against this branch's `App`, commands in the
   table first. `g/` reads the folder form.
7. **The manual and the README**: a `|workbench|` page (upstream's is the draft), the layout
   above, and how to set up a repository. Then, if wanted: `shapes --changes` and `:changes`,
   which say what differs from the last commit shape by shape. They read `git status` and
   write nothing — the one place the app looks at git at all, and yours to veto.

## The two histories

`main` here and `origin/main` diverged at `23aba9d`: upstream has 18 commits this branch
lacks (through v0.1.7), this branch has the five-layer rebuild. **Decided:** the rebuild
is the future and features are brought across on purpose, as above. Still to do, and
yours: keep upstream's history reachable under another name (a `v0-line` branch or tag)
before `main` is ever pushed over it, and decide where releases resume from — the rebuild's
crate is `shapes` 0.1.0, and upstream's last release was `vim-shapes` 0.1.7.

## Where this sits with the restructure

Steps 1–5 are model, persistence and a terminal-free module: all of it belongs in what
`RESTRUCTURE.md` calls `shapes-core`. Steps 1 and 2 are easier before the crate split (one
crate to change). Recommended order: finish bringing the old line across, commit what is outstanding, steps
1–2 here, the crate split, then steps 3–7.

## Still yours to decide

1. **Keeping upstream's history and the next version number**, above.
2. **Geometry with the shape, or apart?** Archi keeps a model element separate from its boxes
   on diagrams, so layout churn never touches the model. Here a shape is one box on one
   layer, and one-field-per-line already lets a move and an edit merge. *Recommended: keep
   them in one file.* Splitting `x y w h` into a sibling `layout/` folder later is mechanical.
3. **UUID version.** Version 4 (random) is the plan. Version 7 sorts by creation time, which
   makes a folder listing read in the order things were made, and leaks when. *Recommended:
   4.*

## Risks

- **Ids in tests.** Many tests compare whole documents; a random id breaks equality. The
  generator takes its source as an argument (as `Glyphs::detect` takes the environment), and
  tests give it a counter.
- **Old files in the wild.** Every released version wrote single files. They must keep
  opening for good: step 3's `an_old_file_opens_and_is_saved_as_a_folder` is the promise.
- **Two forms, one truth.** The byte-for-byte round-trip test in step 3 is what keeps the
  folder from drifting from the file. It must run over every idiom, not one fixture.
- **Case-insensitive filesystems.** UUIDs are written lowercase, so two never differ by case
  on macOS or Windows.
- **Many small files.** A large model is thousands of files. Loading reads them all; the
  byte-stable writer must not rewrite them all. Measure on a generated 5,000-shape workspace
  before step 3 is called done.
- **Undo across a pull.** If the folder changes on disk while the app has it open, the app's
  copy is stale. Step 3 detects it on `:w` (the files' modification times) and refuses to
  overwrite, as an editor does; reloading is `:open`.
