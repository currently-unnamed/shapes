//! Work that takes longer than a frame, done off the loop's thread.
//!
//! Writing a picture is the slow thing the app does: a sheet is rasterised a pixel at a
//! time and a portfolio is dozens of them. Done on the loop's thread it held the screen
//! still — no draw, no key answered — until the last file was on disk, and nothing said
//! that anything was happening at all. A [`Job`] is that work on a thread of its own,
//! given everything it needs by value so that the diagram can go on being edited under
//! it: what is written is the diagram as it was when the job was started.
//!
//! The app holds at most one (`App.job`). The loop asks after it once a turn
//! (`App::job_tick`) and, while one runs, wakes every [`TICK`] to draw how far it is —
//! [`Job::label`], at the right-hand end of the footer. What it has to say when it ends
//! is a status line like any other.
//!
//! The thread is told nothing and cannot be stopped: it writes what it was given and
//! says so. A quit waits for it (`main`), since a picture cut short is a file that opens
//! as nothing.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use super::Tone;

/// How often the loop wakes while a job runs: often enough that the mark turns smoothly,
/// seldom enough that an idle app waiting on a long export is not busy itself.
pub const TICK: Duration = Duration::from_millis(100);

/// The name of a job's thread. The panic hook in `main` reads it: a panic there is the
/// job's, said on the status line when the job is found ended, and must not put the
/// terminal back under an app that is still running.
pub const THREAD: &str = "shapes-job";

/// The mark that turns while a job runs, a frame a [`TICK`].
const TURNING: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// What the thread sends back.
enum Said {
    /// It has started on the nth sheet of so many, counting from one.
    Sheet(usize, usize),
    /// It has ended, and this is the status line.
    Done(String, Tone),
}

pub struct Job {
    /// What is being done, as the footer says it: `exporting orders.png`.
    what: String,
    /// The sheet it is on, from one, and how many it writes — noughts until it says. A
    /// job of one sheet never does, and is not counted.
    on: usize,
    of: usize,
    started: Instant,
    heard: Receiver<Said>,
}

impl Job {
    /// Start `work` on a thread of its own. It is handed a way to say which sheet it has
    /// started on, and of how many, and returns the status line for when it is done.
    /// `Err` is the thread not starting, in words.
    pub fn start(what: String, work: impl FnOnce(&dyn Fn(usize, usize)) -> (String, Tone) + Send + 'static) -> Result<Job, String> {
        let (say, heard) = mpsc::channel();
        let sheet = say.clone();
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn(move || {
                // A send fails only when nobody is listening any more, and then there is
                // nobody to tell.
                let (said, tone) = work(&move |n, of| drop(sheet.send(Said::Sheet(n, of))));
                drop(say.send(Said::Done(said, tone)));
            })
            .map_err(|e| format!("{what} was not started: {e}"))?;
        Ok(Job { what, on: 0, of: 0, started: Instant::now(), heard })
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    /// Hear what the thread has said since the last time, without waiting. `Some` is the
    /// job ended, and the status line it ends with.
    pub fn poll(&mut self) -> Option<(String, Tone)> {
        loop {
            match self.heard.try_recv() {
                Ok(Said::Sheet(n, of)) => (self.on, self.of) = (n, of),
                Ok(Said::Done(said, tone)) => return Some((said, tone)),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(self.cut_short()),
            }
        }
    }

    /// Wait for the job to end, and take the status line it ends with.
    pub fn wait(mut self) -> (String, Tone) {
        loop {
            match self.heard.recv() {
                Ok(Said::Sheet(n, of)) => (self.on, self.of) = (n, of),
                Ok(Said::Done(said, tone)) => return (said, tone),
                Err(_) => return self.cut_short(),
            }
        }
    }

    /// The thread went without saying it was done: it panicked.
    fn cut_short(&self) -> (String, Tone) {
        (format!("{} did not finish — run it again", self.what), Tone::Bad)
    }

    /// The footer's words for it at `now`: the mark, what is being done, which sheet of
    /// how many where there are several, and the seconds so far.
    pub fn label(&self, now: Instant) -> String {
        let sheet = if self.of > 1 { format!(" — sheet {} of {}", self.on.clamp(1, self.of), self.of) } else { String::new() };
        turning(&format!("{}{sheet}", self.what), self.started, now)
    }
}

/// The footer's words for anything done off the loop's thread since `started`: the mark,
/// turned a frame a [`TICK`], what is being done, and the seconds so far. The one place
/// the mark is turned — a job's and a save's reading of the workbench are the same sign.
pub fn turning(what: &str, started: Instant, now: Instant) -> String {
    let spent = now.saturating_duration_since(started);
    let mark = TURNING[(spent.as_millis() / TICK.as_millis()) as usize % TURNING.len()];
    format!("{mark} {what} · {} s", spent.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_says_which_sheet_it_is_on_and_ends_with_its_status_line() {
        let (go, wait) = mpsc::channel::<()>();
        let mut job = Job::start("exporting x".into(), move |sheet| {
            sheet(2, 3);
            wait.recv().ok();
            ("exported x".into(), Tone::Good)
        })
        .unwrap();
        // Held on its second sheet until it is let go: running, and saying where it is.
        while job.on != 2 {
            assert!(job.poll().is_none(), "it has not ended");
            std::thread::yield_now();
        }
        let said = job.label(job.started + Duration::from_millis(2300));
        assert!(said.ends_with("exporting x — sheet 2 of 3 · 2 s"), "{said}");
        assert_eq!(said.chars().next(), Some(TURNING[3]), "the mark turns a frame a tick");
        go.send(()).unwrap();
        assert_eq!(job.wait(), ("exported x".to_string(), Tone::Good));
    }

    #[test]
    fn one_sheet_is_not_counted() {
        let job = Job::start("rendering a preview".into(), |_| (String::new(), Tone::Note)).unwrap();
        assert!(job.label(job.started).ends_with("rendering a preview · 0 s"));
        job.wait();
    }

    #[test]
    fn a_job_that_panics_is_said_not_to_have_finished() {
        let job = Job::start("exporting x".into(), |_| panic!("the job's own")).unwrap();
        assert_eq!(job.wait(), ("exporting x did not finish — run it again".to_string(), Tone::Bad));
    }
}
