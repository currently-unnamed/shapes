//! A newer release, found and installed: the app asks now and then what the newest release
//! is, says when it is not this one, and `:upgrade` installs it the way this copy was
//! installed.
//!
//! A release is one tag, published twice by `dist` (`dist-workspace.toml`): to GitHub, with
//! the installers, and a minute or so later to the Homebrew tap, as the formula. So the
//! question has two places to be asked and this copy asks the one it would upgrade from —
//! the tap's formula for a copy brew installed, the repository's latest release for any
//! other. Asked of the release, a brew copy would be told of a version `brew upgrade`
//! does not have yet.
//!
//! [`How`] is the one place it is decided how this copy was installed, read off where the
//! executable is: under a `Cellar`, brew installed it and brew upgrades it; with
//! `shapes-update` beside it, `dist`'s installer did, and that is `dist`'s own updater
//! (`install-updater` in `dist-workspace.toml`); anything else — `cargo install`, a build
//! from the source, an install from before the updater was shipped — is told the version
//! and not upgraded, since there is nothing here that knows how.
//!
//! Asked with `curl`, which macOS and Windows ship and a Linux nearly always has: the
//! tree has no HTTP client, and one is a TLS stack in the binary to fetch a line of text
//! a day. With no `curl`, or no network, nothing is found and nothing is said.
//!
//! The asking is on a thread ([`Check`]), as the workbench's watch is: a network that
//! does not answer holds no key. The upgrade is not — it is run by `main` after the app
//! has quit and the terminal is the shell's again (`App::take_upgrade`): brew and the
//! updater write to the terminal, and Windows does not let a running program's file be
//! replaced under it. Once it has worked, the new version is started in this process's
//! place (`upgrade_and_reopen`), so the app comes back as the quit left it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

/// This release.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const NAME: &str = env!("CARGO_PKG_NAME");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// The tap the formula is published to, as `dist-workspace.toml` names it
/// (`owner/homebrew-tap`): read from that file by `build.rs`, so it is written once.
const TAP: Option<&str> = option_env!("SHAPES_TAP");

/// How often a running app asks again: a session is left open for days.
pub const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// How long an answer is good for from one run to the next: an app started twenty times
/// a day asks once.
pub const FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// How long `curl` is given, in seconds: a network that drops packets answers nothing,
/// and the thread is not to be left waiting on it for ever.
const PATIENCE: &str = "10";

/// Set to anything, nothing is asked on its own: for a machine whose network is not to be
/// used unasked, without writing to anybody's config. `:upgrade` still asks — it is asked for.
pub const OFF: &str = "SHAPES_NO_UPDATE_CHECK";

/// The name of the asking thread, for the panic hook in `main`: a panic there ends the
/// asking and nothing else.
pub const THREAD: &str = "shapes-update";

/// How this copy was installed, which is how it is upgraded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// By Homebrew: `brew` is the one of the prefix this copy is in.
    Brew(PathBuf),
    /// By `dist`'s installer, which put its updater beside the executable.
    Updater(PathBuf),
    /// Some other way: nothing here upgrades it.
    Other,
}

impl How {
    /// How the running executable was installed.
    pub fn here() -> How {
        // The file itself, not a link to it: brew's `bin/shapes` is a link into the Cellar.
        match std::env::current_exe().and_then(|exe| exe.canonicalize()) {
            Ok(exe) => How::of(&exe, |p| p.is_file()),
            Err(_) => How::Other,
        }
    }

    /// [`Self::here`]'s rule, of a path: `there` says whether a file exists, so that it is
    /// tested without one.
    pub fn of(exe: &Path, there: impl Fn(&Path) -> bool) -> How {
        if let Some(prefix) = exe.ancestors().find(|a| a.file_name().is_some_and(|n| n == "Cellar")).and_then(Path::parent) {
            // The prefix's own brew — a machine may have two — or whichever is on the path.
            let own = prefix.join("bin").join("brew");
            return How::Brew(if there(&own) { own } else { PathBuf::from("brew") });
        }
        let updater = exe.with_file_name(format!("{NAME}-update{}", std::env::consts::EXE_SUFFIX));
        if there(&updater) { How::Updater(updater) } else { How::Other }
    }

    /// Where this copy is started from once it is upgraded, given where the running
    /// executable is: brew's link in the prefix's `bin`, for a copy in the `Cellar` —
    /// brew removes the old version's folder as it upgrades, so the file running now is
    /// gone — and for any other copy the same file, which the updater writes over.
    pub fn launcher(exe: &Path) -> PathBuf {
        match exe.ancestors().find(|a| a.file_name().is_some_and(|n| n == "Cellar")).and_then(Path::parent) {
            Some(prefix) => prefix.join("bin").join(format!("{NAME}{}", std::env::consts::EXE_SUFFIX)),
            None => exe.to_path_buf(),
        }
    }

    /// The formula, as brew is told it: `owner/tap/shapes`, or the bare name with no tap known.
    fn formula() -> String {
        match TAP {
            Some(tap) => format!("{}/{NAME}", tap.replacen("/homebrew-", "/", 1)),
            None => NAME.to_string(),
        }
    }

    /// The programs an upgrade runs, in order, each with its arguments. None for a copy
    /// nothing here upgrades.
    pub fn steps(&self) -> Vec<(PathBuf, Vec<String>)> {
        match self {
            // The tap is fetched first: brew upgrades to the formula it has on disk.
            How::Brew(brew) => vec![(brew.clone(), vec!["update".into()]), (brew.clone(), vec!["upgrade".into(), How::formula()])],
            How::Updater(updater) => vec![(updater.clone(), Vec::new())],
            How::Other => Vec::new(),
        }
    }
}

/// A version as three numbers. A pre-release (`1.20.0-rc.1`) is none: it is not offered.
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
    match (parts.next()??, parts.next()??, parts.next()??, parts.next()) {
        (major, minor, patch, None) => Some((major, minor, patch)),
        _ => None,
    }
}

/// Whether `latest` is a later release than `this`. A version that cannot be read is not.
pub fn newer(latest: &str, this: &str) -> bool {
    matches!((numbers(latest), numbers(this)), (Some(l), Some(t)) if l > t)
}

/// The version a formula installs: its `version "1.19.5"` line.
fn in_formula(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find_map(|l| l.strip_prefix("version "))?;
    let version = line.trim().trim_matches('"');
    numbers(version).map(|_| version.to_string())
}

/// The version of the latest release, off the headers of the page that redirects to it:
/// `location: …/releases/tag/v1.19.5`. The redirect and not the API, which answers sixty
/// times an hour to everyone behind one address.
fn in_redirect(headers: &str) -> Option<String> {
    let to = headers.lines().find_map(|l| l.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("location")).map(|(_, to)| to.trim()))?;
    let version = to.rsplit_once("/releases/tag/")?.1.trim_start_matches('v');
    numbers(version).map(|_| version.to_string())
}

/// What `curl` answers. Nothing is sent but the request: no version, no machine, no name.
fn fetch(args: &[&str]) -> Result<String, String> {
    let out = Command::new("curl")
        .args(["--max-time", PATIENCE, "--user-agent", NAME])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "curl is not installed".to_string())?;
    if !out.status.success() {
        return Err("no answer from the network".to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// The newest release a copy installed this way can be upgraded to. An [`Ask`].
pub fn latest(how: &How) -> Result<String, String> {
    if let (How::Brew(_), Some(tap)) = (how, TAP) {
        let text = fetch(&["--fail", "--silent", "--location", &format!("https://raw.githubusercontent.com/{tap}/HEAD/Formula/{NAME}.rb")])?;
        return in_formula(&text).ok_or_else(|| "the formula names no version".to_string());
    }
    let headers = fetch(&["--silent", "--head", &format!("{REPOSITORY}/releases/latest")])?;
    in_redirect(&headers).ok_or_else(|| "the repository names no release".to_string())
}

/// What is asked for the newest release: [`latest`], or in a test something that needs no network.
pub type Ask = fn(&How) -> Result<String, String>;

/// The asking, on its thread: once after `first`, and then every `every` — or with none,
/// the once.
pub struct Check {
    found: Receiver<Result<String, String>>,
    /// An answer come in and not yet taken: asked after ([`Check::waiting`]) many times
    /// for each one there is.
    newest: std::cell::RefCell<Option<Result<String, String>>>,
    /// Held, never sent on: the thread stops when this goes, which is when the check does.
    _held: Sender<()>,
}

impl Check {
    /// `None` is the thread not starting, and nothing is then asked.
    pub fn start(ask: Ask, how: How, first: Duration, every: Option<Duration>) -> Option<Check> {
        let (say, found) = mpsc::channel();
        let (held, gone) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn(move || {
                let mut wait = first;
                // Waiting is listening for the check to go: it goes at once.
                while let Err(RecvTimeoutError::Timeout) = gone.recv_timeout(wait) {
                    if say.send(ask(&how)).is_err() {
                        return;
                    }
                    match every {
                        Some(every) => wait = every,
                        None => return,
                    }
                }
            })
            .ok()?;
        Some(Check { found, newest: None.into(), _held: held })
    }

    /// Whether an answer is in: a look at a queue.
    pub fn waiting(&self) -> bool {
        let mut newest = self.newest.borrow_mut();
        if let Some(answer) = self.found.try_iter().last() {
            *newest = Some(answer);
        }
        newest.is_some()
    }

    /// The answer, once.
    pub fn take(&self) -> Option<Result<String, String>> {
        self.waiting();
        self.newest.borrow_mut().take()
    }
}

/// Run an upgrade, on a terminal that is the shell's: each program is named as it starts
/// and writes what it likes. What the process exits with.
pub fn run(how: &How) -> i32 {
    for (program, args) in how.steps() {
        eprintln!("{} {}", program.display(), args.join(" "));
        let mut command = Command::new(&program);
        command.args(&args);
        // Windows does not let the file of a running program be replaced, and this one is
        // running: the updater is started and left to it, and shapes ends under it.
        if cfg!(windows) && matches!(how, How::Updater(_)) {
            return match command.spawn() {
                Ok(_) => 0,
                Err(e) => {
                    eprintln!("{}: {e}", program.display());
                    1
                }
            };
        }
        match command.status() {
            Ok(status) if status.success() => {}
            Ok(status) => {
                eprintln!("{} did not finish — shapes {VERSION} is still installed", program.display());
                return status.code().unwrap_or(1);
            }
            Err(e) => {
                eprintln!("{}: {e}", program.display());
                return 1;
            }
        }
    }
    0
}

/// `:upgrade`, after the quit: upgrade, and on success start the new version in this
/// process's place, with the arguments this one was started with — the app comes back as
/// a quit leaves it, the new version in front. Where it is started from is asked before
/// the upgrade (`How::launcher`): brew takes the running file away. What to exit with,
/// where the new version is not started.
pub fn upgrade_and_reopen(how: &How) -> i32 {
    let launcher = std::env::current_exe().and_then(|exe| exe.canonicalize()).ok().map(|exe| How::launcher(&exe));
    let code = run(how);
    if code != 0 {
        return code;
    }
    match launcher {
        Some(launcher) => reopen(&launcher),
        None => {
            eprintln!("{START}");
            0
        }
    }
}

/// What is said where the new version is not started here.
const START: &str = "run shapes to start the new version";

/// Start the new version in this process's place. On Windows the updater is still
/// writing the file when shapes ends (`run`), so it is not started there.
#[cfg(unix)]
fn reopen(launcher: &Path) -> i32 {
    use std::os::unix::process::CommandExt;
    // `exec` returns only when the new version could not be started.
    let why = Command::new(launcher).args(std::env::args_os().skip(1)).exec();
    eprintln!("{}: {why} — {START}", launcher.display());
    1
}

#[cfg(not(unix))]
fn reopen(_: &Path) -> i32 {
    eprintln!("{START}");
    0
}

/// `shapes --upgrade`: ask, and upgrade if there is something newer. What to exit with.
pub fn from_the_command_line() -> i32 {
    let how = How::here();
    match latest(&how) {
        Err(why) => {
            eprintln!("the newest release was not found: {why}");
            1
        }
        Ok(found) if !newer(&found, VERSION) => {
            println!("shapes {VERSION} is the newest release");
            0
        }
        Ok(found) if how == How::Other => {
            println!("{}", unmanaged(&found));
            0
        }
        Ok(_) => match run(&how) {
            0 => {
                eprintln!("{START}");
                0
            }
            code => code,
        },
    }
}

/// What a copy nothing here upgrades is told of a newer release.
pub fn unmanaged(found: &str) -> String {
    format!("shapes {found} is available — install it the way this copy was installed: {REPOSITORY}#install")
}

/// What is said when a newer release is found.
pub fn available(found: &str) -> String {
    format!("shapes {found} is available — :upgrade installs it")
}

/// Seconds since 1970, as the config file keeps the time of the last answer.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How long to wait before the first asking of a run, given when the last answer was had:
/// not at all with none, or one older than [`FRESH`] — or from a clock since put back.
pub fn first_after(checked: Option<u64>, now: u64) -> Duration {
    match checked {
        Some(at) if at <= now => FRESH.saturating_sub(Duration::from_secs(now - at)),
        _ => Duration::ZERO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_release_is_newer_and_one_that_cannot_be_read_is_not() {
        assert!(newer("1.19.6", "1.19.5") && newer("v1.20.0", "1.19.5") && newer("2.0.0", "1.99.99"));
        assert!(newer("1.19.10", "1.19.9"), "numbers, not text");
        assert!(!newer("1.19.5", "1.19.5") && !newer("1.19.4", "1.19.5"));
        for unread in ["", "latest", "1.20", "1.20.0-rc.1", "1.2.3.4"] {
            assert!(!newer(unread, "1.19.5"), "{unread}");
        }
    }

    #[test]
    fn the_version_is_read_off_the_formula_and_off_the_redirect() {
        let formula = "class Shapes < Formula\n  desc \"x\"\n  homepage \"https://example.invalid\"\n  version \"1.19.6\"\n  if OS.mac?\n";
        assert_eq!(in_formula(formula).as_deref(), Some("1.19.6"));
        assert_eq!(in_formula("class Shapes < Formula\nend\n"), None);
        let headers = "HTTP/2 302 \r\nserver: x\r\nLocation: https://example.invalid/o/shapes/releases/tag/v1.19.6\r\n\r\n";
        assert_eq!(in_redirect(headers).as_deref(), Some("1.19.6"));
        // A repository with no release redirects to the list of none.
        assert_eq!(in_redirect("HTTP/2 302 \r\nlocation: https://example.invalid/o/shapes/releases\r\n"), None);
    }

    #[test]
    fn where_the_executable_is_says_how_it_is_upgraded() {
        let none = |_: &Path| false;
        // Brew, by its own brew where the prefix has one.
        let exe = Path::new("/opt/homebrew/Cellar/shapes/1.19.5/bin/shapes");
        assert_eq!(How::of(exe, |p| p == Path::new("/opt/homebrew/bin/brew")), How::Brew("/opt/homebrew/bin/brew".into()));
        assert_eq!(How::of(exe, none), How::Brew("brew".into()));
        let steps = How::of(exe, none).steps();
        assert_eq!(steps.len(), 2, "the tap is fetched, then the formula upgraded");
        assert_eq!((steps[0].1.join(" "), steps[1].1[0].as_str()), ("update".to_string(), "upgrade"));
        assert!(steps[1].1[1].ends_with("/shapes") || steps[1].1[1] == "shapes", "{:?}", steps[1].1);
        assert!(!steps[1].1[1].contains("homebrew-"), "brew names a tap without the prefix of its repository");
        // The installer's, by the updater it put beside the executable.
        let exe = Path::new("/home/a/.cargo/bin/shapes");
        let updater = exe.with_file_name(format!("shapes-update{}", std::env::consts::EXE_SUFFIX));
        assert_eq!(How::of(exe, |p| p == updater), How::Updater(updater.clone()));
        assert_eq!(How::Updater(updater.clone()).steps(), vec![(updater, Vec::new())]);
        // Started again from brew's link, since brew takes the old version's folder away;
        // any other copy from where it is.
        assert_eq!(How::launcher(Path::new("/opt/homebrew/Cellar/shapes/1.19.5/bin/shapes")), Path::new(&format!("/opt/homebrew/bin/shapes{}", std::env::consts::EXE_SUFFIX)));
        assert_eq!(How::launcher(exe), exe);
        // Neither: nothing is run.
        assert_eq!(How::of(exe, none), How::Other);
        assert!(How::Other.steps().is_empty());
    }

    #[test]
    fn the_tap_is_the_one_the_releases_are_published_to() {
        // `build.rs` reads it from `dist-workspace.toml`, where `dist` reads it.
        let dist = include_str!("../dist-workspace.toml");
        let tap = TAP.expect("dist-workspace.toml names a tap");
        assert!(dist.contains(&format!("tap = \"{tap}\"")), "{tap}");
    }

    #[test]
    fn an_answer_is_good_for_a_day_from_one_run_to_the_next() {
        assert_eq!(first_after(None, 1_000_000), Duration::ZERO, "never asked");
        assert_eq!(first_after(Some(1_000_000), 1_000_000), FRESH);
        assert_eq!(first_after(Some(1_000_000), 1_000_000 + 3_600), FRESH - Duration::from_secs(3_600));
        assert_eq!(first_after(Some(1_000_000), 1_000_000 + 2 * FRESH.as_secs()), Duration::ZERO);
        assert_eq!(first_after(Some(2_000_000), 1_000_000), Duration::ZERO, "a clock put back");
    }

    #[test]
    fn a_check_asks_once_after_its_wait_and_hands_the_answer_over_once() {
        let check = Check::start(|_| Ok("9.9.9".into()), How::Other, Duration::ZERO, None).expect("a thread");
        let began = std::time::Instant::now();
        while !check.waiting() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(check.take(), Some(Ok("9.9.9".to_string())));
        assert_eq!(check.take(), None);
    }
}
