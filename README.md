# shapes

Architecture diagrams as a model. shapes is a diagramming tool with an ontology under it: every box is a kind of thing, every line is a kind of relationship, and the rules say which may join which. A diagram is a JSON file that can be drawn by hand, generated from code, linted in CI and exported as PNG, SVG, PDF, HTML or draw.io. For compatibility and portability, shapes is a Terminal UI.

shapes is to Visio and draw.io what LaTeX is to Microsoft Word. LaTeX is not a what-you-see-is-what-you-get document editor: you say what a thing is — a section, a citation, an equation — and the typesetting follows. shapes is not a what-you-see-is-what-you-get diagramming tool: you say what a thing is and what it has to do with another, and where a line runs, what a tag reads and what a box says of what is in it follow from that.

C4 is nearer: it too is a model before it is a picture. C4 names four levels of detail and leaves what a box and a line mean to whoever draws them. shapes names the kinds of thing and the kinds of line on each of five layers, and checks a diagram against them.

- **Five layers:** data, infrastructure, ontology, application and business. Each has its own kinds and its own lines; what crosses layers is a named reference — a service *runs on* a node, an object type *is embodied by* a database.
- **Rules that explain themselves:** a line the rules refuse is still drawn, marked, and listed with what is wrong and what to draw instead.
- **Position means something:** a node drawn inside a network *is on* it; a network inside an account *is provisioned in* it. No line is needed to say so.
- **Summaries:** a high-level diagram whose boxes stand for what the model draws in them, and whose lines are read from the model.
- **Review and export:** each diagram can carry a review with findings and a decision, sealed to the drawings it was of, and is exported on a titled sheet.

## Diagrams from code through Ontology

Diagramming is not second nature for engineers, and the tooling in the industry has lagged behind the evolution of AI. shapes provides an ontology that defines a grammar for an LLM to produce well-formed and validated architecture diagrams within the five-layer framework. With modern tools, architecture diagramming can be streamlined and teams with heavy workloads can use it to diagram neglected brownfield or greenfield efforts at both a low-level and a high-level.

The ontology is published by the tool itself. `shapes --ontology` prints the whole grammar as JSON: every kind and the facts it carries, every line and what it may join, every reference and its verb, what being drawn inside a box means, the file format, and the rules in words. Given that and a codebase, a language model can write a diagram file — from Terraform, CloudFormation, Bicep or program code — and `shapes --check` says whether the result holds to the grammar.

```
shapes --ontology > ontology.json     # the grammar, for the model's prompt
# the model reads ontology.json and the code, and writes stage.json
shapes --check stage.json             # exit 0 clean, 1 with each refusal and its reason
shapes --render stage.json stage.png --layer infrastructure --clean
```

Because the output is byte-stable, `ontology.json` can be cached as a prompt prefix.

### What the check catches

`--check` reads every line, reference and nesting against the grammar and gives a reason a model can act on. Four mistakes put into the example below on purpose — a request between two machines, a route that starts at a database, a route that ends on a security group, and a service that refers to a database — and what it said of each:

```
relation 3: terraform-asg-example requests terraform-up-and-running — on the
  infrastructure layer the lines are networking — a network link with its bandwidth,
  or a route for the traffic allowed across it
relation 4: terraform-up-and-running routes to terraform-asg-example — a database or a
  storage service answers traffic, it does not start it — draw the route from the node
  or gateway that calls it
relation 5: terraform-asg-example routes to terraform-example-alb — a security group, a
  datacenter, a location, an account, an organization, a workspace or a project is a
  box around what is in it, not a thing on the network — draw the line to the network,
  the gateway or the dataset inside it
reference: hello world web server → terraform-up-and-running (infrastructure) —
  software runs on a node and sits behind a gateway — refer to those; the database or
  storage it uses is derived from the object types it applies
```

The check is of the diagram against the grammar. It does not read the code: a resource left out, or one read wrongly, is a valid diagram of something else. Each shape can carry where it was defined (`rid`: a Terraform address, an ARN, a resource ID), so a reader can go from a shape to its source and back.

### Your own standards

The grammar is the same for everyone. What an organisation holds its designs to on top of it is its own, and is read from the workbench's markdown pages. No standards ship with the app.

**1. Write the entries.** On any markdown page under the workbench, an entry is a heading that starts with an id — capitals, digits, a full stop — and the bullets under it that start with a bold label. The rest of the page is not read.

```
#### REL5. Backups are kept apart

- **Standard:** A database has a backup in another account.
- **Level:** Required for tier 1.
- **Keeps:** I3
- **Requires:** database says backup when tier is tier 1
- **Test:** Each database says its backup.
```

| Label | What it is |
|---|---|
| `Statement` or `Standard` | The entry in a sentence. The only label an entry must have. |
| `Level`, `Binds`, `Test` | Where it applies, who it binds, how it is shown. Your own words. |
| `Keeps` | The ids of the entries it keeps to: a standard's principles. |
| `Check` | The names of the checks of `shapes --check` that show it holds. `:help standards` lists them. |
| `Requires`, `Recommends` | What it asks of a diagram. Several have a semicolon between. |
| `Applies` | A condition on every requirement of the entry; before a page's first entry, of the page. |

**2. Say what an entry asks,** where a diagram can show it. A requirement names kinds and facts as `shapes --ontology` lists them:

```
database says backup
database or storage is in security group
object type refers to dataset
ontology application is referred to by process or task
```

and may end in `when` and conditions, with `and` between: `provider is aws`, `classification is confidential or above`, `tier is tier 1`, `proposed`, `existing`. An entry with no requirement is still one a review can cite.

**3. Name the pages.** In the workbench's folder, write the file `standards.pages`: one page a line, by its path from the folder. Where two pages number their entries alike, give each a prefix.

```
# The principles and standards of this workbench.
Framework/Principles.md
AWS = Framework/Standards - AWS.md
AZ = Framework/Standards - Azure.md
```

An entry of the second page is then cited as `AWS/REL5`.

**4. Read it back.** `shapes --standards <folder>` prints every entry as it was read. `shapes --check <folder>` lists, under `standards of <folder>`, what did not read — a page that is not there, an id on two pages, a requirement that names a kind or a fact the ontology does not have — and, under each diagram, every shape that does not have what an entry asks:

```
standard AWS/REL5: orders-pg says no backup — Backups are kept apart (asked of database
  says backup when tier is tier 1 and provider is aws)
```

`--check` exits 1 while a gap is listed. Where a hook or a pipeline runs it, add requirements a few at a time, or accept what stands (below) before the first run.

**5. Review against it.** In the app a gap is a row of the problems list (`g!`) and a mark on the shape. `f` on the row adds it to the tab's review as a finding that cites the entry. In `:review`, `c` on a finding types what it cites and `a` accepts it until a day, with who and why: it stays on record, is not listed as a problem until the day after, and counts as a condition of the approval. A decision records which revision of the standards it was entered against, and the check says when they have changed since.

The pages are the workbench's and are shared with it, as its diagrams are. `:help standards` is the reference.

### A review and its sign-off

A review is a tab's: its findings, its recommendations and its decision are kept in the diagram's file. A decision is entered in the app and nowhere else.

**1. See what the check lists.** Open the diagram in its workbench and press `g!`. Each row is a line of `shapes --check`: what the grammar refuses, and every gap against the standards.

**2. Carry each line as a finding.** `f` on a row adds it to the tab's review as a finding, citing the entry where the line is a standard's. `:review` opens the review. Add a finding for what no check lists, on `ADD`: `i`, type it, `enter`.

A first draft can be written into the file instead, by a person or a model handed `shapes --ontology`. `:help review-rules` has the steps. A draft leaves the decision pending.

**3. Weigh every finding.** `h` / `l` on a finding sets its weight.

| Weight | What it asks |
|---|---|
| `must` | To be put right before the diagram is approved. |
| `should` | To be put right, and a condition of the approval until it is. |
| `note` | An observation, with nothing to be done. |

**4. Answer what is to be put right.** Add a recommendation for every finding that weighs `must` or `should`. `1` to `9` on a recommendation sets the findings it answers.

**5. Accept what stands for now.** `a` on a finding accepts it: type who accepts it, the last day it stands as `2027-06-30`, and why, and cite the standard it deviates from with `c`. Until that day the line is not listed as a problem, and a `must` that is accepted is a condition of the approval. The day after, the line is listed again and the check lists the finding as lapsed: put it right, or accept it again with a later day.

**6. Save the draft.** `s` writes the review with the diagram's file and closes. The tab's name ends in `✎` while a review is in progress. `shapes --check <file> --workbench <folder>` lists, under `review:`, each rule the review does not hold to.

**7. Decide.** Fill in `REVIEWED BY` and `ROLE`, write the `SUMMARY`, and set `DECISION` with `h` / `l`. A blank `REVIEWED ON` is set to today.

| Decision | What the findings are to be |
|---|---|
| approved | None weighs `must` or `should`. |
| approved with conditions | None weighs `must`, but one that is accepted. One weighs `should`, or is a `must` that is accepted: the condition. |
| not approved | One weighs `must` and is not accepted. |

The decision is saved with a digest of the tab's shapes and lines, and with the revision of the standards it was entered against. Save the file with `:w`.

A diagram that is not approved is out of the workbench's model: its shapes are not in the registry, and the workbench lists it under `not approved`. A diagram with no review, or one in progress, is in the model.

**8. Sign off.** In `:review`, turn `REVIEW SHEET` on. `:export` then writes the review as the last sheet of the tab: the decision, the reviewer, the findings and recommendations in full, the two digests, and a row to sign. The sheet says `CHANGED SINCE THE REVIEW` when the drawings exported are not the drawings reviewed.

**9. Review again.** When the diagram or the standards change, press `N` in `:review`: the review is filed in the history and the next begins, with the reviewer and the role kept. A filed review is not edited.

A folder has a review of its own, of every diagram under it: `R` on the folder in the workbench, or `:portfolioreview <folder>`. It is entered the same way and kept in the folder as `portfolio.review`. Its decision takes no diagram out of the model.

In the workbench, `v` lists the diagrams by where each is in being reviewed: no review, in progress, approved, not approved. `:help review-rules` is the reference.

### A worked example

[`examples/terraform-two-tier/stage.json`](examples/terraform-two-tier/stage.json) was drawn from the staging web cluster and MySQL database in [terraform-up-and-running-code](https://github.com/brikis98/terraform-up-and-running-code/tree/3rd-edition/code/terraform/03-terraform-state/file-layout-example/stage) — about 150 lines of Terraform in two states — and passes `--check` as written. [`draw.py`](examples/terraform-two-tier/draw.py) beside it is the script that wrote the file, each shape commented with the resource it was read from.

![The Terraform example on the infrastructure layer](assets/terraform-two-tier-infrastructure.png)

| Terraform | Drawn as |
|---|---|
| `provider "aws" { region = "us-east-2" }` | a location, `us-east-2` |
| `data.aws_vpc.default` | a network inside the location |
| `aws_security_group.alb`, `.instance` | security groups inside the network |
| `aws_lb.example` with its listener and target group | a gateway inside its security group |
| `aws_autoscaling_group.example` and its launch configuration | a node (`t2.micro`, 2 to 10) inside its security group |
| `aws_db_instance.example` | a database (`mysql`, `db.t2.micro`) inside the location |
| security group ingress, the listener rule | routes, each with its protocol, port and source |
| `user-data.sh` | a service on the application layer that *runs on* the node and *sits behind* the gateway |

Set out this way the picture shows two things the Terraform says and a reader may miss: the instances accept port 8080 from anywhere, not only from the load balancer, and no route is defined from the instances to the database.

### Other sources tried

The same was done by hand with three more public samples. Each diagram passed `--check` as first written; each folder has the diagram and the script that wrote it.

| Source | Example | What was drawn |
|---|---|---|
| Bicep | [`bicep-linux-vm`](examples/bicep-linux-vm) — `vm-simple-linux` from azure-quickstart-templates | a resource group, a virtual network, its subnet, the security group and the VM in it, and the one inbound rule as a route: tcp 22 from anywhere |
| Bicep | [`bicep-web-sql`](examples/bicep-web-sql) — `web-app-sql-database` from azure-quickstart-templates | an app service plan and a SQL database in a resource group, the site as a service that runs on the plan, and two routes to the database: the site's, and the firewall rule that admits any Azure service |
| CloudFormation | [`cloudformation-rds-replica`](examples/cloudformation-rds-replica) — `RDS_MySQL_With_Read_Replica` from aws-cloudformation-templates | the database in its security group, the replica in none and joined to it by a `replicates` line, and the rule that admits another group said in the security group's `admits` fact |

![The Bicep VM example on the infrastructure layer](assets/bicep-linux-vm-infrastructure.png)

![The CloudFormation example on the infrastructure layer](assets/cloudformation-rds-replica-infrastructure.png)

### Landing zones

Three landing zones were drawn the same way. All three pass `--check`.

A rule set on an organization, an account or a project is drawn inside it as a policy, and what sends its logs to a store as a service inside it with a route to the store. A diagram is one case of its code: a shape's `when` fact says the condition it is made under, and its `for each` fact what the code makes one of it for — every account a stack set lands in, each zone.

| Source | Example | What was drawn |
|---|---|---|
| Bicep | [`bicep-landing-zone`](examples/bicep-landing-zone) — the management groups, hub networking, logging, spoke networking, peering and diagnostic settings modules of Azure/ALZ-Bicep | eleven management groups as organizations inside each other, each with where its logs go, three subscriptions as accounts, their resource groups, the hub network with its four subnets, the bastion, the firewall and the two gateways, the log workspace, the DDoS plan and the private DNS zones as managed services, the spoke network and the peering between the two |
| Terraform | [`terraform-gcp-foundation`](examples/terraform-gcp-foundation) — stages 0 to 4 of terraform-example-foundation, hub and spoke | the organization, nine folders, thirty-three projects, the hub and three spoke networks with their subnets in two regions, each region one location drawn across all four, the connectivity hub and the links to it, each business unit's networks and key ring, and on the organization and the folders their policies and where the logs go. A second diagram, `by-region.json`, draws the same subnets by region with each service project across the subnets shared with it |
| CloudFormation | [`cloudformation-landing-zone`](examples/cloudformation-landing-zone) — the organization template from the AWS Security Blog, the organization trail of aws-security-reference-architecture-examples, and automated-multi-account-network | the organization root, three organizational units and five accounts with their service control and tag policies, the organization trail with its log group, key, secrets and bucket across three accounts, a transit gateway in each of three regions with the peerings between them, and in the member account a network a region, each attached to its region's gateway with the route table's entry as a route |

![The Azure landing zone on the infrastructure layer](assets/bicep-landing-zone-infrastructure.png)

![The GCP foundation on the infrastructure layer](assets/terraform-gcp-foundation-infrastructure.png)

![The AWS landing zone on the infrastructure layer](assets/cloudformation-landing-zone-infrastructure.png)

A box says one thing of what is in it, and a sheet has room for one arrangement. What the first diagram leaves unsaid is drawn in a second, of the same shapes: same kind, name, `rid` and facts. `shapes --check examples/terraform-gcp-foundation` reads the two files as one model of ninety-six things, thirty of them drawn in both.

![The GCP foundation's subnets by region](assets/terraform-gcp-foundation-by-region.png)

## Install

With Homebrew, on macOS or Linux:

```
brew install currently-unnamed/tap/shapes
```

On Windows, in PowerShell:

```
powershell -ExecutionPolicy Bypass -c "irm https://github.com/currently-unnamed/shapes/releases/latest/download/shapes-installer.ps1 | iex"
```

From the source, on any of the three, with Rust 1.85 or later:

```
git clone https://github.com/currently-unnamed/shapes
cd shapes
cargo install --path .
```

`cargo install` puts `shapes` in `~/.cargo/bin`. To build without installing, run `cargo build --release`; the binary is `target/release/shapes`.

Run `shapes` to start, and `:help` inside it for the manual.

### Upgrade

`:upgrade` inside the app, or `shapes --upgrade` from the shell, installs the newest release the way the copy was installed: with `brew upgrade` for a Homebrew install, and with `shapes-update` — which the Windows and shell installers put beside `shapes` — for theirs. A copy built from the source is told the version; pull and `cargo install` again.

The app asks for the newest release at startup, once a day at most, and says when there is one. `:updates off` in the app, or `SHAPES_NO_UPDATE_CHECK` set in the environment, stops it asking.

## For the best experience

**We recommend Ghostty on macOS and Linux.** It is the terminal we have fully tested Shapes on. Start with its default settings and bundled font.

1. Install Ghostty for your platform, then open a local Ghostty window. [Download Ghostty](https://ghostty.org/download)
2. Check the characters Shapes uses by pasting this command into the shell. You should see diagonal strokes, a box corner, braille dots, and a solid upper-half block. An empty square or a gap indicates a missing glyph.

   ```sh
   printf '%s\n' '🮠🮡🮢  ┌  ⠿  ▀'
   ```

3. Install Shapes using the [install instructions](#install), then run `shapes`. If prompted, set the folders of your workbenches — home and personal are suggested — and press Enter. Inside Shapes, type `:glyphs auto` and press Enter. Type `:glyphs` and press Enter to check the result. In a local Ghostty window, it should report rich mode.
4. If you normally use tmux or SSH, repeat the checks in that session. For tmux, also check that you can drag a shape with the mouse.

For other terminals, use UTF-8, 24-bit color, mouse reporting, and a monospace font or built-in support for the characters above.

- **Diagonal lines.** `:glyphs auto` selects rich diagonals by terminal name. Rich mode uses 15 characters from Symbols for Legacy Computing (U+1FBA0–U+1FBAE). If diagonals appear as squares or gaps, run `:glyphs` to see the active setting, then `:glyphs basic` for readable lines.

### Full-resolution images

Run Shapes directly in a current version of Ghostty or kitty. Shapes automatically sends the original image at full resolution using the [Kitty graphics protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders). The terminal scales it to fit the shape. Drag a corner to see more detail. This works with images in saved diagrams and in either glyph mode.

To check your setup, open a freeform diagram, type `:image /path/to/photo.png` and press Enter. If you see colored blocks, try the same diagram outside tmux or screen. Shapes uses block previews in those sessions and in unrecognized terminals.

- In Ghostty, leave [`image-storage-limit`](https://ghostty.org/docs/config/reference#image-storage-limit) at its default. If you set it to `0`, remove that setting and open a new window to re-enable images.
- If a compatible terminal goes undetected (for example over SSH), run `SHAPES_GRAPHICS=kitty shapes` on the machine running Shapes. The terminal must support Kitty Unicode placeholders.
- If you see blank cells or missing characters, run `SHAPES_GRAPHICS=blocks shapes` to use the block preview. Omit the variable to restore automatic detection.
- If the image area exceeds 297 columns or 297 rows, Shapes uses blocks. Resize the shape or zoom out to return to native graphics.

### Images on a freeform diagram

Copy an image or screenshot to your desktop clipboard, focus a freeform diagram, and press **Ctrl+V** (Control+V on macOS). If your terminal captures that key, type `:image` and press Enter. On Linux, install `wl-clipboard` for Wayland or `xclip` for X11. Clipboard paste reads from the desktop running Shapes.

Drop a PNG or JPEG file onto the canvas in a terminal that sends dropped paths as bracketed paste. You can also type `:image /path/to/file.png` and press Enter. Over SSH, use a path on the machine running Shapes. Drag the image to move it, or drag a corner to resize it. Saving the diagram embeds the image, so you can move or share the file with its pictures.

## Gallery

One diagram, a notional multi-account cloud landing zone, on the infrastructure layer: in the terminal, and exported three ways.

![The landing zone open in shapes in a terminal](assets/screenshot-tui-diagram.png)

The diagram in the terminal, where it is drawn and edited. The menu bar is in the colour of the layer on screen, and the panel at the bottom right lists the five architecture layers with the infrastructure layer selected.

![The landing zone exported on a light sheet](assets/notional-landing-zone-light-infrastructure.png)

The same diagram exported on a light sheet. Organizations, accounts and networks are dashed boxes, and what is drawn inside one is in it. The title block along the bottom carries the title, description, project, revision, date, workbench, file, layer and sheet number. A preview is stamped DRAFT.

![The landing zone exported on a dark sheet](assets/notional-landing-zone-dark-infrastructure.png)

The dark sheet: the same layout and title block on a dark ground.

![The landing zone exported as a blueprint](assets/notional-landing-zone-blueprint-infrastructure.png)

The blueprint: the same sheet in white on blue.

## Licence

Copyright (c) 2026 Jesse Anderson

shapes is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License, version 3, as published by the Free Software Foundation. It is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details: the full text is in [LICENSE](LICENSE).
