//! The two searches of a workbench that open over it as a list of hits, each one `enter` away
//! from opening a file: `g/` and `^p`. One dialog, because they are one grammar — a query, a
//! flat list, ↑/↓ and enter — and what differs is only what is looked through ([`Search`]).
//!
//! `g/` from the workbench is a content search over every diagram under its root, not just the
//! names already on screen. `workbench.rs`'s own `/` only ever sees a row's name; this reads
//! `registry::Entry` instead, so a query matches a shape's label, its `ShapeKind`, its
//! `api_name`, or a property's — "which diagrams touch `orderId`" answers with the object
//! type that has it, wherever it is drawn, not with a row literally called that. One row per
//! `(entry, file)` pair, grep's own grain: a shape seen in three files is three rows, each
//! one `enter` away from opening that file, so a match is never a name you still have to go
//! find a file for by hand.
//!
//! `^p` is the file finder an editor has under the same key: every diagram and page of the
//! portfolio, by its path from the workbench's folder, narrowed by a fuzzy match ([`fuzzy`])
//! as letters are typed. The files are taken once, as it opens, from the panel's reading of
//! the folder — not read off the disk at every key; the watch reads the folder again behind it.

use std::path::{Path, PathBuf};

use super::{chrome, theme};
use crate::registry;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 72;

pub fn height(avail: u16) -> u16 {
    avail.saturating_sub(2).clamp(8, 30)
}

/// What a search looks through.
#[derive(Clone, Debug, PartialEq)]
pub enum Search {
    /// `g/`: what the registry says every diagram draws.
    Shapes,
    /// `^p`: the portfolio's files, each with whether it is a page, as the panel read them.
    Files(Vec<(PathBuf, bool)>),
}

pub struct State {
    pub search: Search,
    pub query: super::input::Input,
    pub sel: usize,
    /// How far the hits are scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
    /// Where each hit was drawn, written by the draw and read by a click and by the pointer
    /// resting: the list scrolls under the query line, so only the draw knows.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
}

impl State {
    /// `g/`: the search of what is drawn.
    pub fn new() -> State {
        State { search: Search::Shapes, query: Default::default(), sel: 0, scroll: Default::default(), drawn: Default::default() }
    }

    /// `^p`: the finder, over these files.
    pub fn files(files: Vec<(PathBuf, bool)>) -> State {
        State { search: Search::Files(files), ..State::new() }
    }

    /// The hit at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn retype(&mut self, f: impl FnOnce(&mut super::input::Input)) {
        f(&mut self.query);
        self.sel = 0;
    }

    /// A key of the field's cursor — the arrows along it, `home`, `end`, `delete` — given
    /// to it. Whether it was one. What `delete` takes is a change to what is searched
    /// for, and the list starts again from its top.
    pub fn cursor_key(&mut self, k: crossterm::event::KeyEvent) -> bool {
        let before = self.query.to_string();
        let was = self.query.key(k);
        if self.query.as_str() != before {
            self.sel = 0;
        }
        was
    }

    pub fn move_by(&mut self, delta: isize, n: usize) {
        if n == 0 {
            self.sel = 0;
            return;
        }
        self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
    }

    /// What the query finds, in the order it is listed: the one place either search is
    /// answered, for the draw, a key and a click alike. `root` is where a file's path is
    /// named from — what the finder matches against.
    pub fn hits(&self, registry: Option<&registry::Registry>, root: Option<&Path>) -> Vec<Hit> {
        match &self.search {
            Search::Shapes => registry.map(|r| results(&self.query, r)).unwrap_or_default(),
            Search::Files(files) => found_files(&self.query, files, root),
        }
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub found: Found,
}

/// What a hit is, beside the file it opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// A shape `g/` found drawn in the file.
    Shape { name: String, kind: crate::ontology::ShapeKind },
    /// A file `^p` found: whether it is a page, its path as listed, and which of that
    /// path's characters the query matched, by place, to be lit.
    File { page: bool, named: String, marks: Vec<usize> },
}

/// Every `(matching entry, file it is in)` pair, sorted by name then kind, an entry's files
/// in the order the folder lists them — empty for an empty query, the same as a real `grep`
/// with nothing to look for finds nothing rather than everything.
pub fn results(query: &str, registry: &registry::Registry) -> Vec<Hit> {
    let mut entries: Vec<&registry::Entry> = registry.entries.values().filter(|e| e.matches(query)).collect();
    // By kind after the name: the registry is a map, and two kinds of one name would
    // otherwise come out in whichever order it happened to hold them this run.
    entries.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.key.kind.name().cmp(b.key.kind.name())));
    let mut out = Vec::new();
    for e in entries {
        out.extend(e.seen_paths.iter().map(|path| Hit { path: path.clone(), found: Found::Shape { name: e.name.clone(), kind: e.key.kind } }));
    }
    out
}

/// The files the finder's query matches, best first; ties go to the shorter path and then
/// to the folder's order. Unlike `g/`, nothing typed lists every file: a finder is browsed
/// before it is narrowed, and the portfolio is the list there is.
pub fn found_files(query: &str, files: &[(PathBuf, bool)], root: Option<&Path>) -> Vec<Hit> {
    let mut scored: Vec<(i64, usize, Hit)> = Vec::new();
    for (at, (path, page)) in files.iter().enumerate() {
        let named = slashed(root.and_then(|r| path.strip_prefix(r).ok()).unwrap_or(path));
        let Some((score, marks)) = fuzzy(query, &named) else { continue };
        scored.push((score, at, Hit { path: path.clone(), found: Found::File { page: *page, named, marks } }));
    }
    let len = |h: &Hit| match &h.found {
        Found::File { named, .. } => named.chars().count(),
        Found::Shape { .. } => 0,
    };
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| len(&a.2).cmp(&len(&b.2))).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, h)| h).collect()
}

/// A path under the workbench as the finder names it: its parts joined by `/` on every
/// machine. `display` writes Windows' `\`, so the same workbench read `Janus UI\notes.md`
/// there and `Janus UI/notes.md` everywhere else, and a `/` typed into the finder lit
/// nothing on Windows.
fn slashed(path: &Path) -> String {
    let named = path.display().to_string();
    if std::path::MAIN_SEPARATOR == '/' { named } else { named.replace(std::path::MAIN_SEPARATOR, "/") }
}

/// Whether `query` is found in `text` the way an editor's file finder finds it, how well,
/// and which characters of `text` it lit. Each word of the query, split at spaces, must be
/// found in order — its letters in `text` in that order, anything between them — and all
/// of the words must be: `jan del` finds `Janus UI/07-janus-ui-delivery.json`. Case is
/// ignored, unless the word has a capital in it (as fzf's smart case).
///
/// A word is placed where it scores best, not where it is first found: letters that run
/// together, a letter at the start of a word of the path (after `/`, `-`, `_`, a space or
/// a dot, or a capital after a small letter), and letters in the file's own name rather
/// than its folders all score more; each letter skipped between two of the word's scores
/// less. Taken where each letter is first found, `ui` in `Janus/07-janus-ui-delivery.json`
/// would light the `u` of `Janus` and the next `i`, and score that path no better than any
/// other with a `u` and then an `i` in it. An empty query finds everything, lighting nothing.
pub fn fuzzy(query: &str, text: &str) -> Option<(i64, Vec<usize>)> {
    let chars: Vec<char> = text.chars().collect();
    let name_from = chars.iter().rposition(|c| *c == '/' || *c == '\\').map_or(0, |i| i + 1);
    let mut total = 0i64;
    let mut marks: Vec<usize> = Vec::new();
    for word in query.split_whitespace() {
        let (score, lit) = place(word, &chars, name_from)?;
        total += score;
        marks.extend(lit);
    }
    marks.sort_unstable();
    marks.dedup();
    Some((total, marks))
}

/// What each letter matched is worth, and what each skipped costs. The start of a word is
/// worth most, more than a run: a finder is typed by the first letters of the words of a
/// path (`jud` for `janus-ui-delivery`) at least as often as by a stretch of one.
const MATCHED: i64 = 16;
const RUN: i64 = 12;
const WORD_START: i64 = 24;
const IN_NAME: i64 = 8;
const GAP: i64 = 1;

/// One word placed in `chars` at its best: a table a letter of the word by a place in the
/// text, of the best score with that letter there, filled a row at a time.
fn place(word: &str, chars: &[char], name_from: usize) -> Option<(i64, Vec<usize>)> {
    let exact = word.chars().any(char::is_uppercase);
    let same = |a: char, b: char| if exact { a == b } else { a.to_lowercase().eq(b.to_lowercase()) };
    let want: Vec<char> = word.chars().collect();
    let n = chars.len();
    let starts = |i: usize| i == 0 || matches!(chars[i - 1], '/' | '\\' | '-' | '_' | ' ' | '.') || (chars[i - 1].is_lowercase() && chars[i].is_uppercase());
    let worth = |i: usize| MATCHED + if starts(i) { WORD_START } else { 0 } + if i >= name_from { IN_NAME } else { 0 };
    // best[j][i]: the best score for the word's first j+1 letters with the last at i, and
    // where the one before it was.
    let mut best: Vec<Vec<Option<(i64, usize)>>> = vec![vec![None; n]; want.len()];
    for i in 0..n {
        if same(want[0], chars[i]) {
            best[0][i] = Some((worth(i), usize::MAX));
        }
    }
    for j in 1..want.len() {
        // `carry` is the best of the row before at a place two or more back, less what
        // the gap from there to here costs — taken a step further each turn, so each
        // place is looked at once. The place just before is a run, and asked apart.
        let mut carry: Option<(i64, usize)> = None;
        for i in 1..n {
            if let Some(c) = carry.as_mut() {
                c.0 -= GAP;
            }
            if let Some((s, _)) = (i >= 2).then(|| best[j - 1][i - 2]).flatten()
                && carry.is_none_or(|(c, _)| s - GAP > c)
            {
                carry = Some((s - GAP, i - 2));
            }
            if !same(want[j], chars[i]) {
                continue;
            }
            let run = best[j - 1][i - 1].map(|(s, _)| (s + RUN, i - 1));
            best[j][i] = match (run, carry) {
                (Some(r), Some(c)) => Some(if r.0 >= c.0 { r } else { c }),
                (r, c) => r.or(c),
            }
            .map(|(s, from)| (s + worth(i), from));
        }
    }
    let last = want.len() - 1;
    let (mut at, (score, _)) = best[last].iter().enumerate().filter_map(|(i, b)| b.map(|b| (i, b))).max_by_key(|(i, (s, _))| (*s, std::cmp::Reverse(*i)))?;
    let mut lit = vec![at];
    for j in (1..=last).rev() {
        at = best[j][at].expect("a placed letter has one placed before it").1;
        lit.push(at);
    }
    lit.reverse();
    Some((score, lit))
}

pub struct Browser<'a> {
    pub state: &'a State,
    pub registry: Option<&'a registry::Registry>,
    /// The workbench's folder: a hit's file is named from here down. Every path under it
    /// starts the same way, and in a row this wide the start is all there would be room for.
    pub root: Option<&'a Path>,
}

impl Widget for Browser<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.state.drawn.borrow_mut().clear();
        let files = matches!(self.state.search, Search::Files(_));
        let (title, hint, prompt) = match files {
            false => ("grep — search inside every diagram", " type to search   ↑/↓ pick   enter opens the file   esc", " g/"),
            true => ("find — a diagram or a page by its path", " type part of a path   ↑/↓ or ^n/^p pick   enter opens it   esc", " ^p "),
        };
        let inner = chrome::panel(buf, area, title, theme::t().aqua);
        let body = chrome::hint(buf, inner, hint);
        if body.height < 2 {
            return;
        }
        Paragraph::new(Line::styled(prompt, Style::new().fg(theme::t().aqua).bold())).render(Rect { height: 1, ..body }, buf);
        let from = body.x + prompt.chars().count() as u16;
        self.state.query.paint(buf, from, body.y, body.right().saturating_sub(from) as usize, super::input::typed());
        let body = Rect { y: body.y + 1, height: body.height.saturating_sub(1), ..body };

        let missing = match files {
            false => self.registry.is_none(),
            true => self.root.is_none(),
        };
        if missing {
            Paragraph::new(Line::styled(" no workbench open — open one with :workbench", Style::new().fg(theme::t().red))).render(body, buf);
            return;
        }
        let all = self.state.hits(self.registry, self.root);
        if all.is_empty() {
            let msg = match () {
                _ if files && self.state.query.trim().is_empty() => " no diagram or page in the portfolio — n in the workbench makes one".to_string(),
                _ if self.state.query.trim().is_empty() => " type a label, kind, api name or property".to_string(),
                _ => format!(" nothing matches {:?}", self.state.query),
            };
            Paragraph::new(Line::styled(msg, Style::new().fg(theme::t().red))).render(body, buf);
            return;
        }
        let view = body.height as usize;
        let cur = self.state.sel.min(all.len() - 1);
        let off = self.state.scroll.offset(cur, all.len(), view);
        let mut lines: Vec<Line> = Vec::new();
        for (k, (i, hit)) in all.iter().enumerate().skip(off).take(view).enumerate() {
            let on = i == cur;
            self.state.drawn.borrow_mut().push((Rect { y: body.y + k as u16, height: 1, ..body }, i));
            let style = if on { Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold() } else { Style::new().fg(theme::t().ink) };
            lines.push(match &hit.found {
                Found::Shape { name, kind } => {
                    let file = self.root.and_then(|root| hit.path.strip_prefix(root).ok()).unwrap_or(&hit.path);
                    Line::styled(fit(&format!(" {} — {} — {}", name, kind.name(), slashed(file)), body.width as usize), style)
                }
                Found::File { page, named, marks } => file_line(named, marks, *page, body.width as usize, style, on),
            });
        }
        Paragraph::new(lines).render(body, buf);
    }
}

/// A file's row: its path, the letters the query matched lit, and `md` at the end of a
/// page's, as the workbench's rows end. A path too long for the row loses its start, not
/// its end: the file's own name is what is being looked for.
fn file_line(named: &str, marks: &[usize], page: bool, room: usize, style: Style, on: bool) -> Line<'static> {
    let tail = if page { "  md" } else { "" };
    let chars: Vec<char> = named.chars().collect();
    let fits = room.saturating_sub(1 + tail.chars().count());
    let skip = chars.len().saturating_sub(fits);
    let lit = if on { style.underlined() } else { style.fg(theme::t().aqua).bold() };
    let mut spans = vec![Span::styled(if skip > 0 { "…".to_string() } else { " ".to_string() }, style)];
    let from = if skip > 0 { skip + 1 } else { 0 };
    let mut run = String::new();
    let mut run_lit = false;
    for (i, c) in chars.iter().enumerate().skip(from) {
        let m = marks.binary_search(&i).is_ok();
        if m != run_lit && !run.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut run), if run_lit { lit } else { style }));
        }
        run_lit = m;
        run.push(*c);
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, if run_lit { lit } else { style }));
    }
    if page {
        spans.push(Span::styled(tail, if on { style } else { Style::new().fg(theme::t().dim) }));
    }
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    spans.push(Span::styled(" ".repeat(room.saturating_sub(used)), style));
    Line::from(spans)
}

fn fit(s: &str, room: usize) -> String {
    super::chrome::fit(s, room)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;
    use crate::ontology::ShapeKind;
    use crate::registry::{Entry, Ident, Key};
    use std::collections::HashMap;

    fn reg() -> registry::Registry {
        let mut entries = HashMap::new();
        entries.insert(
            Key { kind: ShapeKind::ObjectType, ident: Ident::Api("customer".into()) },
            Entry {
                rid: None,
                key: Key { kind: ShapeKind::ObjectType, ident: Ident::Api("customer".into()) },
                name: "Customer".into(),
                api_name: Some("customer".into()),
                properties: Vec::new(),
                status: Status::Active,
                facts: Default::default(),
                tags: Default::default(),
                seen_in: 2,
                seen_paths: vec![PathBuf::from("/root/a.json"), PathBuf::from("/root/sub/b.json")],
                drawn: Vec::new(),
            },
        );
        entries.insert(
            Key { kind: ShapeKind::Role, ident: Ident::Name("Ops".into()) },
            Entry {
                rid: None,
                key: Key { kind: ShapeKind::Role, ident: Ident::Name("Ops".into()) },
                name: "Ops".into(),
                api_name: None,
                properties: Vec::new(),
                status: Status::Active,
                facts: Default::default(),
                tags: Default::default(),
                seen_in: 1,
                seen_paths: vec![PathBuf::from("/root/c.json")],
                drawn: Vec::new(),
            },
        );
        registry::Registry { entries, edges: Vec::new(), ..Default::default() }
    }

    #[test]
    fn a_shape_in_several_files_is_one_row_per_file() {
        let hits = results("customer", &reg());
        assert_eq!(hits.len(), 2, "seen in two files — two rows, each openable on its own");
        let mut paths: Vec<&PathBuf> = hits.iter().map(|h| &h.path).collect();
        paths.sort();
        assert_eq!(paths, vec![&PathBuf::from("/root/a.json"), &PathBuf::from("/root/sub/b.json")]);
    }

    #[test]
    fn an_empty_query_finds_nothing_and_a_real_one_ignores_case() {
        assert!(results("", &reg()).is_empty(), "nothing typed, nothing found — not everything");
        assert_eq!(results("OPS", &reg()).len(), 1);
    }

    #[test]
    fn the_browser_draws_a_row_a_hit_and_a_click_finds_the_one_drawn_there() {
        let mut st = State::new();
        let area = Rect::new(0, 0, 60, 10);
        let draw = |st: &State, registry: Option<&registry::Registry>| {
            let mut buf = Buffer::empty(area);
            Browser { state: st, registry, root: Some(Path::new("/root")) }.render(area, &mut buf);
            (0..10).flat_map(|y| (0..60).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect::<String>()
        };
        assert!(draw(&st, Some(&reg())).contains("type a label"), "nothing typed yet: what there is to type");
        st.retype(|q| q.push_str("zzz"));
        assert!(draw(&st, Some(&reg())).contains("nothing matches"));
        assert!(draw(&st, None).contains("no workbench open"));
        st.retype(|q| *q = "customer".into());
        let out = draw(&st, Some(&reg()));
        assert!(out.contains("Customer — Object Type — a.json") && out.contains("Customer — Object Type — sub/b.json"), "a file is named from the workbench's folder down: {out}");
        assert_eq!(st.hovered(5, 1), None, "the query line, which is no hit");
        assert_eq!(st.hovered(5, 2).map(|(_, i)| i), Some(0));
        assert_eq!(st.hovered(5, 3).map(|(_, i)| i), Some(1));
        assert_eq!(st.hovered(5, 4), None, "under the last hit");
        st.move_by(-1, 2);
        assert_eq!(st.sel, 1, "the selection comes round");
    }

    #[test]
    fn the_finder_takes_the_letters_in_order_and_every_word_and_prefers_the_start_of_a_word() {
        assert!(fuzzy("jdl", "Janus UI/07-janus-ui-delivery.json").is_some());
        assert!(fuzzy("ldj", "Janus UI/07-janus-ui-delivery.json").is_none(), "out of order");
        assert!(fuzzy("jan zzz", "Janus UI/07-janus-ui-delivery.json").is_none(), "every word must be found");
        assert!(fuzzy("Jan", "janus.json").is_none(), "a capital asks for case");
        assert!(fuzzy("jan", "Janus.json").is_some(), "no capital ignores it");
        assert_eq!(fuzzy("", "a.json"), Some((0, Vec::new())), "nothing typed finds everything and lights nothing");
        // `ui` is the word `ui`, not the u of Janus and the next i.
        let (_, lit) = fuzzy("ui", "Janus/07-janus-ui-delivery.json").unwrap();
        assert_eq!(lit, vec![15, 16]);
        let files: Vec<(PathBuf, bool)> = ["/r/Janus/11-janus-deployment-pipeline.json", "/r/Janus UI/07-janus-ui-delivery.json", "/r/dashboard.md"].iter().map(|p| (PathBuf::from(p), p.ends_with(".md"))).collect();
        let named = |q: &str| found_files(q, &files, Some(Path::new("/r"))).into_iter().map(|h| h.path.display().to_string()).collect::<Vec<_>>();
        assert_eq!(named("del"), ["/r/Janus UI/07-janus-ui-delivery.json", "/r/Janus/11-janus-deployment-pipeline.json"], "a word's start in the file's name first");
        assert_eq!(named("").len(), 3, "nothing typed lists them all");
        assert_eq!(named("dash"), ["/r/dashboard.md"]);
    }

    #[test]
    fn a_found_file_is_drawn_from_the_workbench_s_folder_with_its_page_marked() {
        let st = State { query: "notes".into(), ..State::files(vec![(PathBuf::from("/r/x/notes.md"), true), (PathBuf::from("/r/a.json"), false)]) };
        let area = Rect::new(0, 0, 60, 10);
        let mut buf = Buffer::empty(area);
        Browser { state: &st, registry: None, root: Some(Path::new("/r")) }.render(area, &mut buf);
        let out: String = (0..10).flat_map(|y| (0..60).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("x/notes.md  md") && !out.contains("a.json"), "{out}");
        let mut buf = Buffer::empty(area);
        Browser { state: &st, registry: None, root: None }.render(area, &mut buf);
        let out: String = (0..10).flat_map(|y| (0..60).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("no workbench open"), "{out}");
    }
}
