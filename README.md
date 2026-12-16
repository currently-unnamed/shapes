# shapes

Shapes is a modeling language for Enterprise Architecture. It's also a practice and a view of how Enterprise Architecture should be done and the artifacts it should deliver: the blueprints.

## Install

With Homebrew, on macOS or Linux:

```
brew install currently-unnamed/tap/shapes
```

From the source, with Rust 1.85 or later:

```
git clone https://github.com/currently-unnamed/shapes
cd shapes
cargo install --path .
```

`cargo install` puts `shapes` in `~/.cargo/bin`. To build without installing, run
`cargo build --release`; the binary is `target/release/shapes`.

Run `shapes` to start, and `:help` inside it for the manual.

## Licence

Copyright (c) 2026 Jesse Anderson

shapes is free software: you can redistribute it and/or modify it under the terms of
the GNU General Public License, version 3, as published by the Free Software
Foundation. It is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See the GNU General Public License for more details: the full
text is in [LICENSE](LICENSE).
