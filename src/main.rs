mod clean;
mod config;
mod drawio_export;
mod drawio_import;
mod export;
mod fonts;
mod foundry_import;
mod gallery;
mod layout;
mod legacy;
mod mock;
mod model;
mod ontology;
mod persistence;
mod planes;
mod registry;
mod render;
mod shapes;
mod tree;
mod ui;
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
shapes — architecture diagrams, driven like vim

  shapes [file.json]        open the app (empty, or on a file)
  shapes --light | --dark   the palette for this run; :theme sets and keeps one
  shapes --check <file>     lint a file and exit
  shapes --mock <file> [order]
                            write a mock architecture — a shop's order-to-cash on all five layers, or
                            with `order` one object type followed through them — and exit
  shapes --planes <file> [--tab N]
                            the tab's layers as one stack, in words: what rests on what, and exit
  shapes --ontology         the whole ontology, as JSON, and exit
  shapes --gallery <dir>    a picture of every kind and line, layer by layer, and exit
  shapes --render <file> <out.png> [--tab N] [--layer <name>] [--clean | --planes [--derived]] [--px 20] [--font <path>]
                                render one layer to a PNG — through a monospace font, or --clean as V shows
                                it — or with --planes the whole tab, its layers stood over one another
";

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            print!("{USAGE}");
            return Ok(());
        }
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
                eprintln!("usage: shapes --render <file> <out.png> [--tab N] [--layer <name>] [--clean] [--px 20] [--font <path>]");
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
            let o = export::Options { grid: ws.grid, font: flag("--font"), ..export::Options::default() };
            // --clean is the desktop picture `V` shows, with what the layer refers to on the others.
            // --planes is the whole tab: its layers stood one over another, and what crosses.
            if args.iter().any(|a| a == "--planes") {
                let docs: Vec<&model::Document> = t.layers.iter().collect();
                let stack = planes::compose(&docs);
                if stack.planes.is_empty() {
                    eprintln!("{} is a freeform sketch — it has no layers to stand over one another", t.name);
                    std::process::exit(1);
                }
                // What was said, a layer down each; --derived adds what follows from it, dashed.
                let p = planes::picture(&stack, &docs, args.iter().any(|a| a == "--derived"), &export::Options::preview());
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
                let o = export::Options { referred: diagram.referred(&docs), font: o.font, ..export::Options::preview() };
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
                eprintln!("{file} is already there — the mock is written to a new file");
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
        Some("--check") => {
            let Some(path) = args.get(1) else {
                eprintln!("usage: shapes --check <file>");
                std::process::exit(2);
            };
            return match persistence::load(std::path::Path::new(path)) {
                Ok(ws) => {
                    let mut clean = true;
                    for t in &ws.tabs {
                        if ws.tabs.len() > 1 {
                            println!("tab {}:", t.name);
                        }
                        // Every layer is checked, and each says which it is: an empty one has
                        // nothing wrong with it and nothing worth a line.
                        let drawn: Vec<_> = t.layers.iter().filter(|d| !d.elements.is_empty()).collect();
                        if drawn.is_empty() {
                            print!("{}", ontology::emit::report(t.current()));
                        }
                        let layers: Vec<&model::Document> = t.layers.iter().collect();
                        for d in drawn {
                            let report = ontology::emit::report(d);
                            // And what it refers to on the other layers: still there, and
                            // something its kind may refer to.
                            let refs = ontology::emit::references(d, &layers);
                            if t.layers.len() > 1 {
                                println!("{}:", d.metadata.view.name());
                            }
                            print!("{report}{refs}");
                            clean &= report.starts_with("ok:") && refs.is_empty();
                        }
                    }
                    if clean { Ok(()) } else { std::process::exit(1) }
                }
                Err(e) => {
                    eprintln!("{path}: {e}");
                    std::process::exit(1);
                }
            };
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
    app.enhanced_keys = ENHANCED.load(Ordering::Relaxed);
    app.remember_workbenches(config.workbenches);
    if let Some(path) = args.first() {
        // A file on the command line skips the title screen and the start dialog: you asked
        // for the diagram.
        app.loading = false;
        if let Err(e) = app.open_path(std::path::PathBuf::from(path)) {
            restore_terminal()?;
            eprintln!("{path}: {e}");
            std::process::exit(1);
        }
    }

    let result = run(&mut terminal, &mut app);
    restore_terminal()?;
    result
}

fn run(terminal: &mut Terminal<CrosstermBackend<Stdout>>, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|frame| app.draw(frame))?;
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => app.on_key(key),
            Event::Mouse(mouse) => app.on_mouse(mouse),
            _ => {}
        }
        if app.should_quit {
            app.persist_workbench_session();
            return Ok(());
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

fn restore_terminal() -> io::Result<()> {
    if ENHANCED.swap(false, Ordering::Relaxed) {
        execute!(io::stdout(), PopKeyboardEnhancementFlags)?;
    }
    // Give the mouse back first, or the shell is left with a terminal that reports every
    // click as escape codes.
    execute!(io::stdout(), DisableMouseCapture)?;
    disable_raw_mode()?;
    execute!(io::stdout(), LeaveAlternateScreen)?;
    Ok(())
}

/// Leaves the terminal sane even if the app panics, instead of leaving the shell stuck in raw
/// mode on the alternate screen.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore_terminal();
        default_hook(info);
    }));
}
