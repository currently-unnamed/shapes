# shapes

Shapes is a modeling language for Enterprise Architecture. It's also a practice and a view of how Enterprise Architecture should be done and the artifacts it should deliver: the blueprints.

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
