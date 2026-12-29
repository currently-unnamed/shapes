# shapes

Architecture diagrams as a model, in the terminal. shapes is a diagramming tool driven
like vim, with an ontology under it: every box is a kind of thing, every line is a kind
of relationship, and the rules say which may join which. A diagram is a JSON file that
can be drawn by hand, generated from code, linted in CI and exported as PNG, SVG, PDF,
HTML or draw.io.

shapes is to Visio and draw.io what LaTeX is to Microsoft Word. LaTeX is not a
what-you-see-is-what-you-get document editor: you say what a thing is — a section, a
citation, an equation — and the typesetting follows. shapes is not a
what-you-see-is-what-you-get diagramming tool: you say what a thing is and what it has
to do with another, and where a line runs, what a tag reads and what a box says of what
is in it follow from that.

C4 is nearer: it too is a model before it is a picture. C4 names four levels of detail
and leaves what a box and a line mean to whoever draws them. shapes names the kinds of
thing and the kinds of line on each of five layers, and checks a diagram against them.

- **Five layers:** data, infrastructure, ontology, application and business. Each has
  its own kinds and its own lines; what crosses layers is a named reference — a service
  *runs on* a node, an object type *is embodied by* a database.
- **Rules that explain themselves:** a line the rules refuse is still drawn, marked, and
  listed with what is wrong and what to draw instead.
- **Position means something:** a node drawn inside a network *is on* it; a network
  inside an account *is provisioned in* it. No line is needed to say so.
- **Summaries:** a high-level diagram whose boxes stand for what the model draws in
  them, and whose lines are read from the model.
- **Review and export:** each diagram can carry a review with findings and a decision,
  sealed to the drawings it was of, and is exported on a titled sheet.

## Diagrams from code

The ontology is published by the tool itself. `shapes --ontology` prints the whole
grammar as JSON: every kind and the facts it carries, every line and what it may join,
every reference and its verb, what being drawn inside a box means, the file format, and
the rules in words. Given that and a codebase, a language model can write a diagram
file — from Terraform, CloudFormation, Bicep or program code — and `shapes --check`
says whether the result holds to the grammar.

```
shapes --ontology > ontology.json     # the grammar, for the model's prompt
# the model reads ontology.json and the code, and writes stage.json
shapes --check stage.json             # exit 0 clean, 1 with each refusal and its reason
shapes --render stage.json stage.png --layer infrastructure --clean
```

Because the output is byte-stable, `ontology.json` can be cached as a prompt prefix.

### What the check catches

`--check` reads every line, reference and nesting against the grammar and gives a
reason a model can act on. Four mistakes put into the example below on purpose — a
request between two machines, a route that starts at a database, a route that ends on a
security group, and a service that refers to a database — and what it said of each:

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

The check is of the diagram against the grammar. It does not read the code: a resource
left out, or one read wrongly, is a valid diagram of something else. Each shape can
carry where it was defined (`rid`: a Terraform address, an ARN, a resource ID), so a
reader can go from a shape to its source and back.

### A worked example

[`examples/terraform-two-tier/stage.json`](examples/terraform-two-tier/stage.json) was
drawn from the staging web cluster and MySQL database in
[terraform-up-and-running-code](https://github.com/brikis98/terraform-up-and-running-code/tree/3rd-edition/code/terraform/03-terraform-state/file-layout-example/stage)
— about 150 lines of Terraform in two states — and passes `--check` as written.
[`draw.py`](examples/terraform-two-tier/draw.py) beside it is the script that wrote the
file, each shape commented with the resource it was read from.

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

Set out this way the picture shows two things the Terraform says and a reader may miss:
the instances accept port 8080 from anywhere, not only from the load balancer, and no
route is defined from the instances to the database.

### Other sources tried

The same was done by hand with three more public samples. Each diagram passed `--check`
as first written; each folder has the diagram and the script that wrote it.

| Source | Example | What was drawn |
|---|---|---|
| Bicep | [`bicep-linux-vm`](examples/bicep-linux-vm) — `vm-simple-linux` from azure-quickstart-templates | a resource group, a virtual network, its subnet, the security group and the VM in it, and the one inbound rule as a route: tcp 22 from anywhere |
| Bicep | [`bicep-web-sql`](examples/bicep-web-sql) — `web-app-sql-database` from azure-quickstart-templates | an app service plan and a SQL database in a resource group, the site as a service that runs on the plan, and two routes to the database: the site's, and the firewall rule that admits any Azure service |
| CloudFormation | [`cloudformation-rds-replica`](examples/cloudformation-rds-replica) — `RDS_MySQL_With_Read_Replica` from aws-cloudformation-templates | the database in its security group, the replica in none and joined to it by a `replicates` line, and the rule that admits another group said in the security group's `admits` fact |

![The Bicep VM example on the infrastructure layer](assets/bicep-linux-vm-infrastructure.png)

![The CloudFormation example on the infrastructure layer](assets/cloudformation-rds-replica-infrastructure.png)

### Landing zones

Three landing zones were drawn the same way. All three pass `--check`. The first two
were drawn before the model had a managed service, a link finished by its medium, and
the `policies`, `access` and `logs to` facts, and passed once it did; the third was
drawn after and passed as first written.

| Source | Example | What was drawn |
|---|---|---|
| Bicep | [`bicep-landing-zone`](examples/bicep-landing-zone) — the management groups, hub networking, logging, spoke networking, peering and diagnostic settings modules of Azure/ALZ-Bicep | eleven management groups as organizations inside each other, each with where its logs go, three subscriptions as accounts, their resource groups, the hub network with its four subnets, the bastion, the firewall and the two gateways, the log workspace, the DDoS plan and the private DNS zones as managed services, the spoke network and the peering between the two |
| Terraform | [`terraform-gcp-foundation`](examples/terraform-gcp-foundation) — stages 0 to 4 of terraform-example-foundation, hub and spoke | the organization, nine folders, thirty-three projects, the hub and three spoke networks with their subnets in two regions, each region one location drawn across all four, the connectivity hub and the links to it, each business unit's networks and key ring, and on the organization and the folders their policies and where the logs go. A second diagram, `by-region.json`, draws the same subnets by region with each service project across the subnets shared with it |
| CloudFormation | [`cloudformation-landing-zone`](examples/cloudformation-landing-zone) — the organization template from the AWS Security Blog, the organization trail of aws-security-reference-architecture-examples, and automated-multi-account-network | the organization root, three organizational units and five accounts with their service control and tag policies, the organization trail with its log group, key, secrets and bucket across three accounts, a transit gateway in each of three regions with the peerings between them, and in the member account a network a region, each attached to its region's gateway with the route table's entry as a route |

![The Azure landing zone on the infrastructure layer](assets/bicep-landing-zone-infrastructure.png)

![The GCP foundation on the infrastructure layer](assets/terraform-gcp-foundation-infrastructure.png)

![The AWS landing zone on the infrastructure layer](assets/cloudformation-landing-zone-infrastructure.png)

A box says one thing of what is in it, and a sheet has room for one arrangement. What
the first diagram leaves unsaid is drawn in a second, of the same shapes: same kind,
name, `rid` and facts. `shapes --check examples/terraform-gcp-foundation` reads the two
files as one model of ninety-six things, thirty of them drawn in both.

![The GCP foundation's subnets by region](assets/terraform-gcp-foundation-by-region.png)

### What does not map

Found in the landing zones:

- **Policy, access and logs are words.** An account, an organization, a workspace and a
  project each have `policies`, `access` and `logs to` facts, written under the box's
  name. Nothing checks them: `logs to` names a store and is not a line to it. Role
  definitions and service perimeters have no kind.
- **A route table on no subnet.** A route table's entry is a route with a `destination`,
  from the network it is set on to its next hop. A table attached to nothing has no
  network to start from and is not drawn; the Azure hub's is one.
- **A rule that denies is words.** It is the security group's `denies` fact. Every
  route drawn is traffic allowed.
- **One kind for every managed service.** A key vault, a DNS zone, a queue and a log
  workspace are each a managed service, told apart by `type`. The rules say the same of
  all of them.
- **One arrangement a diagram.** A thing is drawn in the boxes its position can reach.
  A subnet in its network and in its region, or a project across a shared network, may
  need a second diagram of the same shapes.
- **One address in several states.** `module.peering_network` is three networks, one
  in each environment's state. A `rid` names one thing in the workbench: the examples
  write the environment before the address, and `--check` lists one `rid` on two
  shapes of a kind with different names.
- **Templates that do not say where they land.** A stack set puts one template in every
  account of an organizational unit and in each region named, and three separate
  sources do not say how they sit together. The AWS example states what it took: which
  organizational unit holds the trail's accounts and which the network is shared with.
- **Things made by code.** The organization trail is made by a Lambda function behind a
  custom resource, and the member network's subnets by another. The trail is drawn from
  the function's parameters; the subnets are not drawn.
- **Projects with nothing in them.** Ten of the GCP foundation's thirty-three projects
  define no resource at the defaults and are drawn empty.

Found in the first four, and worth knowing before relying on a generated diagram:

- **Things with no kind.** An IAM role has no kind on the infrastructure layer and was
  left out. A secret store and a monitoring component (Application Insights) were left
  out of these four; each is now a managed service.
- **A rule with no caller.** A security group rule is drawn as a route between two
  things. Where the template admits a group defined elsewhere, there is nothing in the
  diagram for the route to start from: the rule is kept in the security group's
  `admits` fact and written under the group's name on the sheet, in words, not as a line.
- **Conditions and parameters.** A diagram is one case: parameters at their defaults,
  each condition taken one way. The CloudFormation example creates its security group
  in two regions only; the diagram shows that case.
- **Resources folded into others.** A network interface, a public address, a listener
  and a target group are how a thing is attached or reached, and are drawn as the route
  or kept as a fact or a tag, not as shapes.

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

`cargo install` puts `shapes` in `~/.cargo/bin`. To build without installing, run
`cargo build --release`; the binary is `target/release/shapes`.

Run `shapes` to start, and `:help` inside it for the manual.

### Upgrade

`:upgrade` inside the app, or `shapes --upgrade` from the shell, installs the newest
release the way the copy was installed: with `brew upgrade` for a Homebrew install, and
with `shapes-update` — which the Windows and shell installers put beside `shapes` — for
theirs. A copy built from the source is told the version; pull and `cargo install` again.

The app asks for the newest release at startup, once a day at most, and says when there
is one. `:updates off` in the app, or `SHAPES_NO_UPDATE_CHECK` set in the environment,
stops it asking.

## For the best experience

**We recommend Ghostty on macOS and Linux.** It is the terminal we have fully
tested Shapes on. Start with its default settings and bundled font.

1. Install Ghostty for your platform, then open a local Ghostty window.
   [Download Ghostty](https://ghostty.org/download)
2. Check the characters Shapes uses by pasting this command into the shell.
   You should see diagonal strokes, a box corner, braille dots, and a solid
   upper-half block. An empty square or a gap indicates a missing glyph.

   ```sh
   printf '%s\n' '🮠🮡🮢  ┌  ⠿  ▀'
   ```

3. Install Shapes using the [install instructions](#install), then run
   `shapes`. If prompted, select two different folders for your home and
   personal workbenches. Inside Shapes, type `:glyphs auto` and press Enter.
   Type `:glyphs` and press Enter to check the result. In a local Ghostty
   window, it should report rich mode.
4. If you normally use tmux or SSH, repeat the checks in that session.
   For tmux, also check that you can drag a shape with the mouse.

For other terminals, use UTF-8, 24-bit color, mouse reporting, and a monospace
font or built-in support for the characters above.

- **Diagonal lines.** `:glyphs auto` selects rich diagonals by terminal name.
  Rich mode uses 15 characters from Symbols for Legacy Computing (U+1FBA0–U+1FBAE).
  If diagonals appear as squares or gaps, run `:glyphs` to see the active setting,
  then `:glyphs basic` for readable lines.

### Full-resolution images

Run Shapes directly in a current version of Ghostty or kitty. Shapes automatically
sends the original image at full resolution using the
[Kitty graphics protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders).
The terminal scales it to fit the shape. Drag a corner to see more detail.
This works with images in saved diagrams and in either glyph mode.

To check your setup, open a freeform diagram, type `:image /path/to/photo.png`
and press Enter. If you see colored blocks, try the same diagram outside tmux
or screen. Shapes uses block previews in those sessions and in unrecognized
terminals.

- In Ghostty, leave [`image-storage-limit`](https://ghostty.org/docs/config/reference#image-storage-limit)
  at its default. If you set it to `0`, remove that setting and open a new
  window to re-enable images.
- If a compatible terminal goes undetected (for example over SSH), run
  `SHAPES_GRAPHICS=kitty shapes` on the machine running Shapes. The terminal
  must support Kitty Unicode placeholders.
- If you see blank cells or missing characters, run `SHAPES_GRAPHICS=blocks shapes`
  to use the block preview. Omit the variable to restore automatic detection.
- If the image area exceeds 297 columns or 297 rows, Shapes uses blocks.
  Resize the shape or zoom out to return to native graphics.

### Images on a freeform diagram

Copy an image or screenshot to your desktop clipboard, focus a freeform diagram,
and press **Ctrl+V** (Control+V on macOS). If your terminal captures that key,
type `:image` and press Enter. On Linux, install `wl-clipboard` for Wayland or
`xclip` for X11. Clipboard paste reads from the desktop running Shapes.

Drop a PNG or JPEG file onto the canvas in a terminal that sends dropped paths as
bracketed paste. You can also type `:image /path/to/file.png` and press Enter.
Over SSH, use a path on the machine running Shapes. Drag the image to move it,
or drag a corner to resize it. Saving the diagram embeds the image, so you can
move or share the file with its pictures.

## Gallery

One diagram, a notional multi-account cloud landing zone, on the infrastructure layer:
in the terminal, and exported three ways.

![The landing zone open in shapes in a terminal](assets/screenshot-tui-diagram.png)

The diagram in the terminal, where it is drawn and edited. The menu bar is in the
colour of the layer on screen, and the panel at the bottom right lists the five
architecture layers with the infrastructure layer selected.

![The landing zone exported on a light sheet](assets/notional-landing-zone-light-infrastructure.png)

The same diagram exported on a light sheet. Organizations, accounts and networks are
dashed boxes, and what is drawn inside one is in it. The title block along the bottom
carries the title, description, project, revision, date, workbench, file, layer and
sheet number. A preview is stamped DRAFT.

![The landing zone exported on a dark sheet](assets/notional-landing-zone-dark-infrastructure.png)

The dark sheet: the same layout and title block on a dark ground.

![The landing zone exported as a blueprint](assets/notional-landing-zone-blueprint-infrastructure.png)

The blueprint: the same sheet in white on blue.

## Licence

Copyright (c) 2026 Jesse Anderson

shapes is free software: you can redistribute it and/or modify it under the terms of
the GNU General Public License, version 3, as published by the Free Software
Foundation. It is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See the GNU General Public License for more details: the full
text is in [LICENSE](LICENSE).
