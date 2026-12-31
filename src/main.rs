mod bitmap;
mod blueprint;
mod check;
mod clean;
mod config;
mod draft;
mod drawio_export;
mod drawio_import;
mod export;
mod fonts;
mod foundry_import;
mod gallery;
mod graphics;
mod lettering;
mod layout;
mod legacy;
mod mock;
mod model;
mod ontology;
mod persistence;
mod portfolio;
mod planes;
mod registry;
mod render;
mod shapes;
mod standards;
mod summary;
mod tree;
mod ui;
mod update;
mod watch;
mod workbench;

use std::io::{self, Stdout};

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, supports_keyboard_enhancement, EnterAlternateScreen, LeaveAlternateScreen};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the terminal was asked for the kitty keyboard protocol — so the teardown, which
/// the panic hook also runs, knows whether there is anything to pop.
static ENHANCED: AtomicBool = AtomicBool::new(false);
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use ui::App;

const USAGE: &str = "\
shapes — architecture diagrams in five layers, in the terminal

  shapes [file.json]        open the app (empty, or on a file)
  shapes <folder>           open that folder as a workbench, its panel up
  shapes --light | --dark   the palette for this run; :theme sets and keeps one
  shapes --version          the version, and exit
  shapes --upgrade          install the newest release, if it is newer than this one, and exit
  shapes --check <file>     lint a file and exit: 0 clean, 1 if the rules refuse anything
  shapes --check <folder>   lint every diagram of that workbench, then list under between
                            diagrams each shape two of them draw in different boxes of a kind;
                            exit as for a file
  shapes --check <file> --workbench <folder>
                            lint the file, and list what other diagrams of that workbench
                            draw in a different box
  shapes --check ... --json the same as JSON: each finding with its scope — file, review
                            (a tab's review, held to its rules), workbench or portfolio
                            (a folder's review of every diagram under it)
  shapes --mock <file> [order | source]
                            write a mock architecture — a shop's order-to-cash on all five layers, or
                            with `source` a source system and the path its data takes into Foundry, or
                            with `order` one object type followed through them — and exit
  shapes --planes <file> [--tab N]
                            the tab's layers as one stack, in words: what rests on what, and exit
  shapes --ontology         the whole ontology, as JSON, and exit
  shapes --gallery <dir>    a picture of every kind and line, layer by layer, and exit
  shapes --render <file> <out.png> [--tab N] [--layer <name>] [--clean | --planes [--derived | --only data,ontology]] [--px 20] [--font <path>]
                                render one layer to a PNG — through a monospace font, or --clean as V shows
                                it — or with --planes the whole tab, its layers stood over one another;
                                --only keeps the layers named, joined through the ones left out
";

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            print!("{USAGE}");
            return Ok(());
        }
        // The version is the crate's, read at build time: the one a release's tag names
        // and the formula installs, so there is no second number to keep in step.
        Some("--version" | "-V") => {
            println!("shapes {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        // The upgrade `:upgrade` runs, with no app to quit first.
        Some("--upgrade") => std::process::exit(update::from_the_command_line()),
        Some("--ontology") => {
            println!("{}", serde_json::to_string_pretty(&ontology::emit::spec()).expect("the spec serializes"));
            return Ok(());
        }
        Some("--gallery") => {
            let Some(dir) = args.get(1) else {
                eprintln!("usage: shapes --gallery <dir>");
                std::process::exit(2);
            };
            // The pictures are on paper, whatever the terminal is: the light palette.
            ui::theme::set_mode(ui::theme::Mode::Dark, ui::theme::Source::Flag);
            return match gallery::write(std::path::Path::new(dir)) {
                Ok(written) => {
                    for p in written {
                        println!("{}", p.display());
                    }
                    Ok(())
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
        }
        Some("--render") => {
            let (Some(file), Some(out)) = (args.get(1), args.get(2)) else {
                eprintln!("usage: shapes --render <file> <out.png> [--tab N] [--layer <name>] [--clean] [--draft] [--px 20] [--font <path>]");
                std::process::exit(2);
            };
            let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
            let ws = match persistence::load(std::path::Path::new(file)) {
                Ok(ws) => ws,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    std::process::exit(1);
                }
            };
            let tab = flag("--tab").and_then(|n| n.parse::<usize>().ok()).map(|n| n.saturating_sub(1)).unwrap_or(ws.current);
            let Some(t) = ws.tabs.get(tab) else {
                eprintln!("no tab {} — the file has {}", tab + 1, ws.tabs.len());
                std::process::exit(1);
            };
            // The layer that was showing, unless one is asked for by name.
            let diagram = match flag("--layer") {
                None => t.current(),
                Some(name) => match ontology::View::parse(&name).and_then(|v| t.layers.iter().find(|d| d.metadata.view == v)) {
                    Some(d) => d,
                    None => {
                        let has: Vec<&str> = t.layers.iter().map(|d| d.metadata.view.name()).collect();
                        eprintln!("no layer {name} on tab {} — it has {}", t.name, has.join(", "));
                        std::process::exit(1);
                    }
                },
            };
            let px: f32 = flag("--px").and_then(|p| p.parse().ok()).unwrap_or(20.0);
            // The sheet the picture is set on: the tab's title block, final unless --draft.
            let stamp = |layer: &str| blueprint::Stamp {
                file: std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                layer: layer.to_string(),
                sheet: match t.layers.iter().position(|d| std::ptr::eq(d, diagram)) {
                    Some(at) if layer != "all five" => blueprint::numbered(&t.layers, t.review.enabled, Some(at)),
                    _ => "1 of 1".to_string(),
                },
                ..blueprint::Stamp::of(&t.block, diagram.metadata.title.as_deref().unwrap_or(&t.name), args.iter().any(|a| a == "--draft"))
            };
            let o = export::Options { grid: ws.grid, font: flag("--font"), block: Some(stamp(diagram.metadata.view.name())), ..export::Options::default() };
            // --clean is the desktop picture `V` shows, with what the layer refers to on the others.
            // --planes is the whole tab: its layers stood one over another, and what crosses.
            if args.iter().any(|a| a == "--planes") {
                let docs: Vec<&model::Document> = t.layers.iter().collect();
                let stack = planes::compose(&docs);
                if stack.planes.is_empty() {
                    eprintln!("{} is a freeform sketch — it has no layers to stand over one another", t.name);
                    std::process::exit(1);
                }
                // --only data,ontology keeps the planes of the layers named: what is joined
                // by way of one left out is still joined, and says what it is linked through.
                let p = match flag("--only") {
                    Some(named) => {
                        let mut keep: Vec<ontology::Layer> = Vec::new();
                        for word in named.split(',').map(str::trim).filter(|w| !w.is_empty()) {
                            match ontology::Layer::FIVE.into_iter().find(|l| l.name().starts_with(&word.to_ascii_lowercase())) {
                                Some(l) => keep.push(l),
                                None => {
                                    eprintln!("{word:?} is not a layer — {}", ontology::Layer::FIVE.map(|l| l.name()).join(", "));
                                    std::process::exit(1);
                                }
                            }
                        }
                        planes::picture(&stack.only(&keep), &docs, true, &export::Options::preview())
                    }
                    // What was said, a layer down each; --derived adds what follows from it, dashed.
                    None => planes::picture(&stack, &docs, args.iter().any(|a| a == "--derived"), &export::Options::preview()),
                };
                let p = blueprint::sheet(p, &stamp("all five"), export::Options::preview().scale(), false);
                return match export::write_picture(&p, &t.name, std::path::Path::new(out)) {
                    Ok(said) => {
                        println!("{}: {said}", t.name);
                        Ok(())
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
            }
            if args.iter().any(|a| a == "--clean") {
                let docs: Vec<&model::Document> = t.layers.iter().collect();
                let o = export::Options { referred: diagram.referred(&docs), font: o.font, block: o.block, ..export::Options::preview() };
                return match export::write(diagram, &t.name, &o, std::path::Path::new(out)) {
                    Ok(said) => {
                        println!("{}: {said} → {out}", t.name);
                        Ok(())
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
            }
            return match render::to_png(diagram, &o, px, std::path::Path::new(out)) {
                Ok((cw, ch, w, h)) => {
                    println!("{}: {cw}x{ch} cells → {w}x{h} px → {out}", t.name);
                    Ok(())
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
        }
        Some("--mock") => {
            let Some(file) = args.get(1) else {
                eprintln!("usage: shapes --mock <file> [{}]", mock::ALL.iter().map(|i| i.name).collect::<Vec<_>>().join(" | "));
                std::process::exit(2);
            };
            let path = std::path::Path::new(file);
            // It is a file to keep working in, and what is at that path may be one too.
            if path.exists() {
                eprintln!("{file} already exists — name a file that does not");
                std::process::exit(1);
            }
            // Which one: the company, unless another is named.
            let example = match args.get(2) {
                None => mock::ALL[0],
                Some(name) => match mock::named(name) {
                    Some(e) => e,
                    None => {
                        eprintln!("no example called {name} — there is {}", mock::ALL.iter().map(|i| i.name).collect::<Vec<_>>().join(", "));
                        std::process::exit(1);
                    }
                },
            };
            let ws = mock::workspace(example);
            if let Err(e) = persistence::save(&ws, path) {
                eprintln!("{file}: {e}");
                std::process::exit(1);
            }
            let t = &ws.tabs[0];
            println!("{}: {} elements on {} layers → {file}", t.name, t.layers.iter().map(|d| d.elements.len()).sum::<usize>(), t.layers.len());
            println!("  shapes {file}                              open it — gl turns the layers, gV stands them up as planes");
            println!("  shapes --planes {file}                     the stack, in words");
            println!("  shapes --render {file} out.png --planes    the stack, drawn");
            return Ok(());
        }
        Some("--planes") => {
            let Some(file) = args.get(1) else {
                eprintln!("usage: shapes --planes <file> [--tab N]");
                std::process::exit(2);
            };
            let ws = match persistence::load(std::path::Path::new(file)) {
                Ok(ws) => ws,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    std::process::exit(1);
                }
            };
            let tab = args.iter().position(|a| a == "--tab").and_then(|i| args.get(i + 1)).and_then(|n| n.parse::<usize>().ok()).map(|n| n.saturating_sub(1)).unwrap_or(ws.current);
            let Some(t) = ws.tabs.get(tab) else {
                eprintln!("no tab {} — the file has {}", tab + 1, ws.tabs.len());
                std::process::exit(1);
            };
            let docs: Vec<&model::Document> = t.layers.iter().collect();
            let stack = planes::compose(&docs);
            if stack.planes.is_empty() {
                eprintln!("{} is a freeform sketch — it has no layers to stand over one another", t.name);
                std::process::exit(1);
            }
            print!("{}", stack.listing());
            return Ok(());
        }
        Some("--standards") => {
            // A workbench's catalogue of principles and standards, as its pages have it:
            // what a design or a review is drafted against, beside --ontology.
            let Some(root) = args.get(1).map(std::path::Path::new).filter(|p| p.is_dir()) else {
                eprintln!("usage: shapes --standards <folder>");
                std::process::exit(2);
            };
            let catalogue = standards::read(root);
            if catalogue.is_empty() {
                eprintln!("{} has no catalogue of standards — list its pages in {}, one a line", root.display(), standards::PAGES);
                std::process::exit(1);
            }
            println!("{}", serde_json::to_string_pretty(&catalogue.json()).expect("the catalogue serializes"));
            return Ok(());
        }
        Some("--check") => {
            // The path is the word that is no flag; --workbench takes the word after it.
            let mut path = None;
            let mut workbench = None;
            let mut json = false;
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "--json" => json = true,
                    "--workbench" => workbench = rest.next(),
                    _ if path.is_none() => path = Some(a),
                    _ => path = None,
                }
            }
            let Some(path) = path.filter(|_| workbench.is_some() || !args.iter().any(|a| a == "--workbench")) else {
                eprintln!("usage: shapes --check <file | folder> [--workbench <folder>] [--json]");
                std::process::exit(2);
            };
            // Judged and put into words in `check`: a file's findings under the file, and
            // what the diagrams of a workbench say against each other apart from them.
            let checked = match check::run(std::path::Path::new(path), workbench.map(std::path::Path::new)) {
                Ok(checked) => checked,
                Err(why) => {
                    eprintln!("{why}");
                    std::process::exit(2);
                }
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&checked.json()).expect("the report serializes"));
            } else {
                print!("{}", checked.text());
            }
            if checked.clean() {
                return Ok(());
            }
            std::process::exit(1);
        }
        _ => {}
    }

    // The palette: a flag, the config file, the terminal's hint, or dark.
    let flag = args.iter().find_map(|a| match a.as_str() {
        "--light" => Some(ui::theme::Mode::Light),
        "--dark" => Some(ui::theme::Mode::Dark),
        _ => None,
    });
    let config = config::load();
    let (mode, from) = ui::theme::choose(flag, config.theme.as_deref(), std::env::var("COLORFGBG").ok().as_deref());
    ui::theme::set_mode(mode, from);
    if let Some(i) = config.ink.as_deref().and_then(ui::wire::Ink::parse) {
        ui::wire::set_ink(i);
    }
    let (glyphs, said) = ui::wire::choose_glyphs(config.glyphs.as_deref(), |k| std::env::var(k).ok());
    ui::wire::set_glyphs(glyphs, said);
    let args: Vec<String> = args.into_iter().filter(|a| a != "--light" && a != "--dark").collect();

    install_panic_hook();
    let mut terminal = init_terminal()?;

    let mut app = App::new();
    app.graphics.enabled = graphics::enabled(|key| std::env::var(key).ok());
    app.enhanced_keys = ENHANCED.load(Ordering::Relaxed);
    app.drafts = draft::folder();
    app.watch_every = Some(watch::EVERY);
    app.record_writer = registry::Writer::start();
    app.read_behind = true;
    app.remember_named_workbenches(config.named_workbenches(), [std::env::var(config::HOME_WORKBENCH).ok(), std::env::var(config::PERSONAL_WORKBENCH).ok()]);
    app.remember_workbenches(config.workbenches);
    app.config_file = config::path();
    app.remember_bench_width(config.workbench_width);
    app.remember_page_share(config.markdown_share);
    app.toolbox = config.toolbox.unwrap_or(true);
    app.bench_files = config.workbench_files.unwrap_or(true);
    app.details = config.details.unwrap_or(false);
    // Asked on a thread, so the app is up before the network answers — and not at all
    // where the config or the environment says not to.
    app.update_ask = Some(update::latest);
    app.reveal = Some(export::open_with_system);
    app.installed = update::How::here();
    app.check_updates(config.check_updates.unwrap_or(true) && std::env::var_os(update::OFF).is_none(), config.update_checked, config.update_latest);
    if let Some(path) = args.first() {
        // A file on the command line skips the title screen and the start dialog: you asked
        // for the diagram. A folder is a workbench, and comes up with its panel showing.
        app.loading = false;
        if let Err(e) = app.open_given(std::path::PathBuf::from(path)) {
            restore_terminal()?;
            eprintln!("{path}: {e}");
            std::process::exit(1);
        }
        app.offer_drafts();
    } else {
        // Nothing named: straight to the home workbench, no title screen — or, until both
        // workbenches are set and there, the dialog that asks for them and will not be
        // closed without them.
        app.boot();
    }

    // Caught, so that the session can be written as a draft on the way down: the panic
    // hook has the terminal to put right and cannot reach the app. What the app holds in
    // the middle of an edit that panicked may be half made; it is written all the same and
    // checked like any file when it is read back, which is the worst a draft can be.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut terminal, &mut app)));
    let kept = !matches!(result, Ok(Ok(()))) && app.keep_draft();
    // A picture still being written when the app was quit: waited for below, once the
    // terminal is the shell's again. A file cut short opens as nothing.
    let job = app.take_job();
    // A save whose reading of the workbench is still being made: taken here, so that the
    // record follows what was saved before the writer is waited for — not after a panic,
    // when what the app holds may be half made.
    if matches!(result, Ok(Ok(()))) {
        app.settle_saved();
    }
    // The registry's record, still being written: waited for below, for the same reason.
    let writer = app.take_record_writer();
    // An upgrade asked for by `:upgrade`: run below, for the same reason.
    let upgrade = app.take_upgrade();
    // The lock on the draft goes with the app: the next start is free to offer it.
    drop(app);
    let result = match result {
        Ok(result) => {
            restore_terminal()?;
            if let Some(writer) = writer {
                if writer.writing() {
                    eprintln!("the registry is being written — shapes closes when it is");
                }
                for why in writer.finish() {
                    eprintln!("the registry is not written — {why}");
                }
            }
            if let Some(job) = job {
                eprintln!("{} — shapes closes when it is written", job.what());
                eprintln!("{}", job.wait().0);
            }
            if let (Ok(()), Some(how)) = (&result, upgrade) {
                std::process::exit(update::upgrade_and_reopen(&how));
            }
            result
        }
        Err(panic) => {
            // What was handed over is still written: it is the record as it was decided.
            if let Some(writer) = writer {
                writer.finish();
            }
            if kept {
                eprintln!("{DRAFT_KEPT}");
            }
            std::panic::resume_unwind(panic)
        }
    };
    if result.is_err() && kept {
        eprintln!("{DRAFT_KEPT}");
    }
    result
}

/// Said on the way out of a run that ended some way other than a quit.
const DRAFT_KEPT: &str = "unsaved work is kept as a draft — start shapes to restore it";

/// How many events are answered before the screen is drawn again, at most: enough that a
/// burst is caught up with in one frame, and few enough that a frame always comes.
const BURST: usize = 64;

/// Whether an event is not worth answering because another is already waiting behind it:
/// the pointer moving with no button down. Only where the pointer is *now* is drawn, and a
/// terminal sends a move for every cell crossed — far faster than a frame can be drawn — so
/// answering each in turn is what made the tint under the pointer trail the pointer. A
/// press, a release, a drag, the wheel and every key are always answered: those are edits.
fn stale(event: &Event, another_waiting: bool) -> bool {
    another_waiting && matches!(event, Event::Mouse(m) if m.kind == event::MouseEventKind::Moved)
}

fn run(terminal: &mut Terminal<CrosstermBackend<Stdout>>, app: &mut App) -> io::Result<()> {
    let mut pointer = ui::Pointer::Plain;
    let mut accepting_drop = false;
    loop {
        // Before the draw, so that a job found ended is said on this frame. While one
        // runs the loop wakes a tick at a time, to draw how far it has got.
        let tick = app.job_tick();
        // The same for a save into the workbench: its reading of the folder is taken
        // before the draw, and the footer's mark turns while it is made.
        let saving = app.save_tick();
        // The same for the workbench's folder: what was found changed on disk is taken
        // before the draw.
        app.watch_tick();
        // And for the registry's record: a write that failed on its thread is said.
        app.record_tick();
        // And for a newer release: what the check found is said on this frame.
        app.update_tick();
        terminal.try_draw(|frame| {
            app.draw(frame);
            app.graphics.send(&mut io::stdout().lock())
        })?;
        // After the draw, which is what says where the workbench's edge is.
        // Ask for a file path as one paste only while the diagram has the keys.
        // Editors and command prompts retain their ordinary terminal paste behaviour.
        if app.accepts_drop() != accepting_drop {
            accepting_drop = app.accepts_drop();
            if accepting_drop {
                if let Err(e) = execute!(io::stdout(), event::EnableBracketedPaste)
                    && e.kind() != io::ErrorKind::Unsupported
                {
                    return Err(e);
                }
            } else {
                execute!(io::stdout(), event::DisableBracketedPaste)?;
            }
        }
        let wanted = app.pointer_shape();
        if wanted != pointer {
            pointer = wanted;
            set_pointer(match pointer {
                ui::Pointer::Plain => "default",
                ui::Pointer::Resize => "col-resize",
            })?;
        }
        // What a dialog copied is given to the clipboard here: only the loop writes to
        // the terminal.
        if let Some(text) = app.take_copied() {
            copy(&text)?;
        }
        // A draft is written in a pause, not on a clock of its own: the loop waits for a
        // key only as long as the draft can wait, and writes it if none came. With nothing
        // to write it waits as it always did, for as long as it takes.
        let draft = app.draft_wait(std::time::Instant::now());
        // And no longer than a cut string under the pointer takes to be written whole.
        // Nor than the `+` that shows the palette takes to come round to its glow.
        // Nor than a cursor being typed at takes to turn on or off.
        let wait = [draft, tick, saving, app.tip_wait(), app.pulse_wait(), app.caret_wait(), app.copied_wait()].into_iter().flatten().min();
        match waited(app, wait)? {
            Waited::Event => {}
            // Something to take: the next turn takes it, and draws it.
            Waited::Found => continue,
            Waited::Out => {
                // Whichever was waited for: the draft if it was the draft that ran out.
                if draft.is_some_and(|due| wait.is_some_and(|wait| due <= wait)) {
                    app.write_drafts();
                }
                continue;
            }
        }
        // Wait for one event, then take whatever else has arrived meanwhile before drawing
        // again: one frame for a burst, not a frame an event with the rest queued behind.
        let mut next = event::read()?;
        let mut answered = 0;
        loop {
            let waiting = event::poll(std::time::Duration::ZERO)?;
            if !stale(&next, waiting) {
                match next {
                    Event::Key(key) if key.kind == KeyEventKind::Press => app.on_key(key),
                    Event::Paste(path) if app.accepts_drop() => app.drop_image(&path),
                    Event::Mouse(mouse) => app.on_mouse(mouse),
                    _ => {}
                }
            }
            answered += 1;
            // Stopped before the next is read, never after: an event read is one answered.
            if !waiting || app.should_quit || answered >= BURST {
                break;
            }
            next = event::read()?;
        }
        // Not over a page with changes that are not saved: it is said there, and the
        // app goes on.
        if app.quitting() {
            app.persist_workbench_session();
            app.end_draft();
            // An empty frame releases the last visible images.
            return app.graphics.send(&mut io::stdout().lock());
        }
    }
}

/// How a wait for an event ended.
enum Waited {
    /// One is there to be read.
    Event,
    /// The time ran out with none.
    Out,
    /// The watch on the workbench's folder has found something changed, or the check for
    /// a newer release has its answer.
    Found,
}

/// Wait for an event: as long as `wait`, or with none as long as it takes. While a
/// workbench's folder is watched the wait is a glance at a time, asking the watch between
/// glances whether it has anything — which is a look at a queue, not a turn of the loop:
/// an app left idle on a shared folder draws nothing and serializes nothing until there
/// is something to show. The check for a newer release is asked after the same way.
fn waited(app: &App, wait: Option<std::time::Duration>) -> io::Result<Waited> {
    let until = wait.map(|w| std::time::Instant::now() + w);
    loop {
        let left = until.map(|u| u.saturating_duration_since(std::time::Instant::now()));
        let found = match (app.watch_waiting(), app.update_waiting()) {
            (watch, None) => watch,
            (watch, Some(update)) => Some(update || watch.unwrap_or(false)),
        };
        let glance = match (found, left) {
            // Nothing watched: one wait, for all of it.
            (None, None) => return Ok(Waited::Event),
            (None, Some(left)) => return Ok(if event::poll(left)? { Waited::Event } else { Waited::Out }),
            (Some(true), _) => return Ok(Waited::Found),
            (Some(false), None) => watch::GLANCE,
            (Some(false), Some(left)) => left.min(watch::GLANCE),
        };
        if event::poll(glance)? {
            return Ok(Waited::Event);
        }
        if left.is_some_and(|left| left <= glance) {
            return Ok(Waited::Out);
        }
    }
}

fn init_terminal() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    // Ask for the mouse. Without this a click never reaches the app at all: the terminal
    // keeps it for its own menu — and inside tmux, tmux does, which is how a right-click
    // meant to add a shape brought up tmux's pane menu instead. tmux hands the mouse to
    // whatever is running in the pane once that program has asked for it, so this one
    // request is what makes a click mean the same thing in tmux and out of it.
    execute!(stdout, EnableMouseCapture)?;
    // A plain terminal sends shift+ctrl+h as the same byte as ctrl+h, and the app has a
    // move on one and a linked shape on the other. The kitty keyboard protocol tells them
    // apart; ask for it where the terminal has it, and the app knows either way.
    if supports_keyboard_enhancement().unwrap_or(false)
        && execute!(stdout, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)).is_ok()
    {
        ENHANCED.store(true, Ordering::Relaxed);
    }
    Terminal::new(CrosstermBackend::new(stdout))
}

/// Whether the pointer's shape was ever asked for, and so has to be given back.
static POINTER_SET: AtomicBool = AtomicBool::new(false);

/// Ask the terminal for a pointer shape, by its CSS name: OSC 22, which Ghostty, kitty,
/// foot and xterm take, and a terminal that does not know it drops. The app only says
/// which; this is the one place the sequence is written.
fn set_pointer(name: &str) -> io::Result<()> {
    use std::io::Write;
    POINTER_SET.store(true, Ordering::Relaxed);
    let mut out = io::stdout();
    write!(out, "\x1b]22;{name}\x1b\\")?;
    out.flush()
}

/// Text as base64, for the terminal's clipboard: the standard alphabet, padded.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            match i <= chunk.len() {
                true => out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char),
                false => out.push('='),
            }
        }
    }
    out
}

/// Put text on the clipboard. Two ways, since neither is everywhere: the terminal is
/// asked to (OSC 52) — which reaches the clipboard of the machine the terminal is on,
/// over ssh too, where the terminal allows it — and the machine's own tool is given it,
/// where there is one (`pbcopy`, `wl-copy`, `xclip`), for a terminal that does not. A
/// tool that is not there is passed by; that the terminal may have ignored the request
/// cannot be known.
fn copy(text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut out = io::stdout();
    write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
    out.flush()?;
    for (tool, args) in [("pbcopy", &[][..]), ("wl-copy", &[][..]), ("xclip", &["-selection", "clipboard"][..])] {
        let Ok(mut child) = Command::new(tool).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { continue };
        let given = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
        if child.wait().is_ok_and(|status| status.success()) && given {
            break;
        }
    }
    Ok(())
}

fn restore_terminal() -> io::Result<()> {
    // The shell's pointer is the one for text; ours, left behind, would be an arrow over it.
    if POINTER_SET.swap(false, Ordering::Relaxed) {
        set_pointer("text")?;
        POINTER_SET.store(false, Ordering::Relaxed);
    }
    if ENHANCED.swap(false, Ordering::Relaxed) {
        execute!(io::stdout(), PopKeyboardEnhancementFlags)?;
    }
    // Give the mouse back first, or the shell is left with a terminal that reports every
    // click as escape codes.
    execute!(io::stdout(), event::DisableBracketedPaste, DisableMouseCapture)?;
    disable_raw_mode()?;
    execute!(io::stdout(), LeaveAlternateScreen)?;
    Ok(())
}

/// Leaves the terminal sane even if the app panics, instead of leaving the shell stuck in raw
/// mode on the alternate screen.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A job's thread panicking is the job not finishing, which the app says when it
        // finds it ended; the app itself is still running, on a terminal it still needs.
        // The same for the thread that watches the workbench's folder: the watching ends.
        // And for the one that asks after a newer release, and the one that writes the
        // registry's record.
        if matches!(std::thread::current().name(), Some(ui::job::THREAD | watch::THREAD | update::THREAD | registry::WRITER)) {
            return;
        }
        let _ = restore_terminal();
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    #[test]
    fn what_is_copied_is_handed_to_the_terminal_as_base64() {
        for (text, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("https://a.b/c", "aHR0cHM6Ly9hLmIvYw==")] {
            assert_eq!(base64(text.as_bytes()), coded, "{text:?}");
        }
    }

    #[test]
    fn only_a_pointer_move_with_something_waiting_behind_it_goes_unanswered() {
        let mouse = |kind| Event::Mouse(MouseEvent { kind, column: 4, row: 2, modifiers: KeyModifiers::NONE });
        assert!(stale(&mouse(MouseEventKind::Moved), true), "where the pointer was is not drawn");
        assert!(!stale(&mouse(MouseEventKind::Moved), false), "the last move is where the pointer is");
        // Everything that does something is answered, however much is waiting.
        for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left), MouseEventKind::Drag(MouseButton::Left), MouseEventKind::ScrollDown] {
            assert!(!stale(&mouse(kind), true), "{kind:?}");
        }
        assert!(!stale(&Event::Key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE)), true));
    }
}
