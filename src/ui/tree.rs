//! The model tree — `:tree` — a fold-and-search browser over what an import organised: a
//! Foundry ontology export's type groups, each holding its object types, and each of those
//! its own actions and link types (Group > Object Type > Action Type or Link Type — the same
//! hierarchy the export itself has). A real export can turn into hundreds of rows, and
//! nothing is drawn until one is picked, so there is no tab to turn to and no header to find
//! one in: this is where a diagram of an import starts.
//!
//! Every letter typed is a query, same as the add palette — the arrows move the selection,
//! not `j`/`k`, so a group or a resource named after either letter is never unreachable.
//! `enter` picks a leaf (a resource starts a fresh tab; a link places both its ends and the
//! line between them) or, on a group, toggles it open. An object type is both at once —
//! `enter` picks it, `→` (separately) reveals its own actions and link types — since picking
//! it and browsing what it connects to are different things to want. A group with nothing
//! under it never appears at all: there is nowhere for it to send you.

use super::{chrome, theme};
use crate::tree::ModelNode;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

pub const WIDTH: u16 = 64;

pub fn height(avail: u16) -> u16 {
    avail.saturating_sub(2).clamp(8, 40)
}

pub struct State {
    /// Index into `rows(nodes, &self.filter)` — the *shown* list, filter and folds applied,
    /// the same way the add palette's selection indexes its own filtered rows.
    pub sel: usize,
    pub filter: super::input::Input,
    /// Where each row was drawn, written by the draw and read by a click and by the pointer
    /// resting: the list scrolls under a search line, so only the draw knows where a row is.
    pub drawn: std::cell::RefCell<Vec<(Rect, usize)>>,
    /// How far the list is scrolled: the wheel's to move, the selection's to bring back.
    pub scroll: chrome::Scroll,
}

impl State {
    pub fn new() -> State {
        State { sel: 0, filter: Default::default(), scroll: Default::default(), drawn: Default::default() }
    }

    /// The row at a screen cell, and where it is.
    pub fn hovered(&self, col: u16, row: u16) -> Option<(Rect, usize)> {
        chrome::hit(&self.drawn.borrow(), col, row)
    }

    pub fn move_by(&mut self, delta: isize, rows: &[Row]) {
        let n = rows.len();
        if n == 0 {
            self.sel = 0;
            return;
        }
        self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
    }

    pub fn retype(&mut self, f: impl FnOnce(&mut super::input::Input)) {
        f(&mut self.filter);
        self.sel = 0;
    }

    /// A key of the field's cursor — the arrows along it, `home`, `end`, `delete` — given
    /// to it. Whether it was one. What `delete` takes is a change to what is searched
    /// for, and the list starts again from its top.
    pub fn cursor_key(&mut self, k: crossterm::event::KeyEvent) -> bool {
        let before = self.filter.to_string();
        let was = self.filter.key(k);
        if self.filter.as_str() != before {
            self.sel = 0;
        }
        was
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    /// Child indices from the roots down to this node — how `toggle` finds it again to fold
    /// or unfold it.
    pub path: Vec<usize>,
    pub depth: usize,
    pub label: String,
    pub kind: RowKind,
}

#[derive(Clone, Debug)]
pub enum RowKind {
    /// Never `false` in the sense of "nothing to show" — a folder that leads to no leaf at
    /// all is never turned into a row to begin with, so every one shown here has something
    /// under it.
    Folder { expanded: bool },
    /// A Foundry ontology resource — an object type or an action. Picking it starts a fresh
    /// tab: nothing was built for it to jump to. `expandable` is only ever true for an object type with
    /// actions or link types of its own to show.
    Resource { id: String, expandable: bool, expanded: bool },
    /// One of an object type's own link types, nested under it. Never foldable.
    Link { from: String, to: String },
}

/// The rows a browser shows right now: every folder's (or expandable resource's) own fold
/// state, unless there is a search, in which case everything that leads to a match is shown
/// regardless of fold state — folding is for browsing you already know the shape of, not for
/// a search.
pub fn rows(nodes: &[ModelNode], filter: &str) -> Vec<Row> {
    let f = filter.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    let mut path = Vec::new();
    walk(nodes, &mut path, 0, &f, &mut out);
    out
}

fn walk(nodes: &[ModelNode], path: &mut Vec<usize>, depth: usize, f: &str, out: &mut Vec<Row>) {
    for (i, node) in nodes.iter().enumerate() {
        path.push(i);
        match node {
            ModelNode::Folder { name, children, expanded } => {
                // Shown only if there is a leaf somewhere underneath — a group of nothing is
                // not something to browse to, and not a match for anything typed either —
                // and, while searching, only along a path to a match.
                let matches = f.is_empty() || name.to_ascii_lowercase().contains(f) || any_match(children, f);
                if has_leaf(children) && matches {
                    let open = *expanded || !f.is_empty();
                    out.push(Row { path: path.clone(), depth, label: name.clone(), kind: RowKind::Folder { expanded: open } });
                    if open {
                        walk(children, path, depth + 1, f, out);
                    }
                }
            }
            ModelNode::Resource { name, id, children, expanded } => {
                let matches = f.is_empty() || name.to_ascii_lowercase().contains(f) || any_match(children, f);
                if matches {
                    let open = *expanded || !f.is_empty();
                    out.push(Row { path: path.clone(), depth, label: name.clone(), kind: RowKind::Resource { id: id.clone(), expandable: !children.is_empty(), expanded: open } });
                    if open {
                        walk(children, path, depth + 1, f, out);
                    }
                }
            }
            ModelNode::Link { name, from, to } => {
                if f.is_empty() || name.to_ascii_lowercase().contains(f) {
                    out.push(Row { path: path.clone(), depth, label: name.clone(), kind: RowKind::Link { from: from.clone(), to: to.clone() } });
                }
            }
        }
        path.pop();
    }
}

fn has_leaf(nodes: &[ModelNode]) -> bool {
    nodes.iter().any(|n| match n {
        ModelNode::Folder { children, .. } => has_leaf(children),
        ModelNode::Resource { .. } | ModelNode::Link { .. } => true,
    })
}

fn any_match(nodes: &[ModelNode], f: &str) -> bool {
    nodes.iter().any(|n| match n {
        ModelNode::Folder { name, children, .. } => name.to_ascii_lowercase().contains(f) || any_match(children, f),
        ModelNode::Resource { name, children, .. } => name.to_ascii_lowercase().contains(f) || any_match(children, f),
        ModelNode::Link { name, .. } => name.to_ascii_lowercase().contains(f),
    })
}

/// Flip a folder's, or an expandable resource's, own fold state. Does nothing to a leaf that
/// has no fold state of its own — a link, or a childless resource.
pub fn toggle(nodes: &mut [ModelNode], path: &[usize]) {
    match get_mut(nodes, path) {
        Some(ModelNode::Folder { expanded, .. }) => *expanded = !*expanded,
        Some(ModelNode::Resource { expanded, children, .. }) if !children.is_empty() => *expanded = !*expanded,
        _ => {}
    }
}

/// Force a folder — or an expandable resource — open — `→` on a folded one, never on an
/// already-open one or a leaf with nothing under it.
pub fn expand(nodes: &mut [ModelNode], path: &[usize]) {
    match get_mut(nodes, path) {
        Some(ModelNode::Folder { expanded, .. }) => *expanded = true,
        Some(ModelNode::Resource { expanded, children, .. }) if !children.is_empty() => *expanded = true,
        _ => {}
    }
}

pub fn collapse(nodes: &mut [ModelNode], path: &[usize]) {
    match get_mut(nodes, path) {
        Some(ModelNode::Folder { expanded, .. }) => *expanded = false,
        Some(ModelNode::Resource { expanded, .. }) => *expanded = false,
        _ => {}
    }
}

fn get_mut<'a>(nodes: &'a mut [ModelNode], path: &[usize]) -> Option<&'a mut ModelNode> {
    let (&i, rest) = path.split_first()?;
    let node = nodes.get_mut(i)?;
    if rest.is_empty() {
        return Some(node);
    }
    match node {
        ModelNode::Folder { children, .. } | ModelNode::Resource { children, .. } => get_mut(children, rest),
        ModelNode::Link { .. } => None,
    }
}

pub struct Browser<'a> {
    pub state: &'a State,
    pub nodes: &'a [ModelNode],
}

impl Widget for Browser<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.state.drawn.borrow_mut().clear();
        let inner = chrome::panel(buf, area, "model tree", theme::t().aqua);
        // Sixty-two columns: the manual (:help tree) has the rest.
        let hint = " type to search   ↑/↓   enter picks   → opens   ← folds   esc";
        let body = chrome::hint(buf, inner, hint);
        if body.height < 2 {
            return;
        }
        let prompt = " > ";
        Paragraph::new(Line::styled(prompt, Style::new().fg(theme::t().aqua).bold())).render(Rect { height: 1, ..body }, buf);
        let from = body.x + prompt.chars().count() as u16;
        self.state.filter.paint(buf, from, body.y, body.right().saturating_sub(from) as usize, super::input::typed());
        let body = Rect { y: body.y + 1, height: body.height.saturating_sub(1), ..body };

        let all = rows(self.nodes, &self.state.filter);
        if all.is_empty() {
            let msg = if self.state.filter.is_empty() { " nothing imported yet — :import a Foundry ontology export".to_string() } else { format!(" nothing matches {:?}", self.state.filter) };
            Paragraph::new(Line::styled(msg, Style::new().fg(theme::t().red))).render(body, buf);
            return;
        }
        let view = body.height as usize;
        let cur = self.state.sel.min(all.len() - 1);
        let off = self.state.scroll.offset(cur, all.len(), view);
        let mut lines: Vec<Line> = Vec::new();
        for (k, (i, row)) in all.iter().enumerate().skip(off).take(view).enumerate() {
            let on = i == cur;
            self.state.drawn.borrow_mut().push((Rect { y: body.y + k as u16, height: 1, ..body }, i));
            let indent = "  ".repeat(row.depth);
            let glyph = match &row.kind {
                RowKind::Folder { expanded: true, .. } => "▾",
                RowKind::Folder { expanded: false, .. } => "▸",
                RowKind::Resource { expandable: true, expanded: true, .. } => "●▾",
                RowKind::Resource { expandable: true, expanded: false, .. } => "●▸",
                RowKind::Resource { expandable: false, .. } => "●",
                RowKind::Link { .. } => "→",
            };
            let text = format!("{indent}{glyph} {}", row.label);
            let base = match &row.kind {
                RowKind::Folder { .. } => theme::t().yellow,
                RowKind::Resource { .. } => theme::t().aqua,
                RowKind::Link { .. } => theme::t().dim,
            };
            let style = if on { Style::new().fg(theme::t().inverse).bg(theme::t().aqua).bold() } else { Style::new().fg(base) };
            lines.push(Line::styled(fit(&text, body.width as usize), style));
        }
        Paragraph::new(lines).render(body, buf);
    }
}

fn fit(s: &str, room: usize) -> String {
    super::chrome::fit(s, room)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource(name: &str) -> ModelNode {
        ModelNode::Resource { name: name.into(), id: format!("ot.{}", name.to_ascii_lowercase()), children: Vec::new(), expanded: false }
    }

    fn sample() -> Vec<ModelNode> {
        vec![
            ModelNode::Folder {
                name: "Business".into(),
                expanded: false,
                children: vec![ModelNode::Folder { name: "Customer Types".into(), expanded: false, children: vec![resource("Onboarding")] }, resource("Support Journey")],
            },
            ModelNode::Folder { name: "Application".into(), expanded: true, children: vec![resource("Billing Overview")] },
        ]
    }

    #[test]
    fn a_folded_folder_hides_its_children_until_toggled() {
        let mut tree = sample();
        let closed = rows(&tree, "");
        assert_eq!(closed.len(), 3, "Business folded (1 row), Application open with its one resource (2 rows)");
        assert_eq!(closed[0].label, "Business");
        assert!(matches!(closed[0].kind, RowKind::Folder { expanded: false }));
        assert_eq!(closed[1].label, "Application");
        assert_eq!(closed[2].label, "Billing Overview");

        toggle(&mut tree, &[0]);
        let opened = rows(&tree, "");
        assert_eq!(opened.len(), 5, "Business open now reveals its two children");
        assert_eq!(opened[1].label, "Customer Types");
        // Customer Types is itself still folded — its own resource stays hidden.
        assert!(!opened.iter().any(|r| r.label == "Onboarding"));
        assert_eq!(opened[2].label, "Support Journey");

        collapse(&mut tree, &[0]);
        assert_eq!(rows(&tree, "").len(), 3, "and ← folds it again");
    }

    #[test]
    fn searching_ignores_fold_state_and_shows_every_matching_path() {
        let tree = sample();
        let rows = rows(&tree, "onboard");
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        // Business is folded and Customer Types is folded, but the search still surfaces the
        // whole path down to the match.
        assert_eq!(labels, vec!["Business", "Customer Types", "Onboarding"]);
    }

    #[test]
    fn a_folder_with_no_resource_anywhere_under_it_never_appears() {
        let tree = vec![ModelNode::Folder { name: "Empty Category".into(), expanded: true, children: Vec::new() }];
        assert!(rows(&tree, "").is_empty());
    }

    #[test]
    fn a_resource_is_pickable_and_separately_foldable_and_a_link_is_a_plain_leaf() {
        let mut tree = vec![ModelNode::Folder {
            name: "CRM".into(),
            expanded: true,
            children: vec![
                ModelNode::Resource {
                    name: "Customer".into(),
                    id: "ot.customer".into(),
                    expanded: false,
                    children: vec![ModelNode::Link { name: "→ Order".into(), from: "ot.customer".into(), to: "ot.order".into() }],
                },
                ModelNode::Resource { name: "Loose".into(), id: "ot.loose".into(), expanded: false, children: Vec::new() },
            ],
        }];
        let closed = rows(&tree, "");
        assert_eq!(closed.len(), 3, "CRM open, Customer and Loose shown, Customer's own link still folded");
        assert!(matches!(&closed[1].kind, RowKind::Resource { expandable: true, expanded: false, .. }), "Customer has something to expand");
        assert!(matches!(&closed[2].kind, RowKind::Resource { expandable: false, .. }), "Loose has nothing nested under it");

        expand(&mut tree, &[0, 0]);
        let opened = rows(&tree, "");
        assert_eq!(opened.len(), 4);
        assert_eq!(opened[2].label, "→ Order");
        assert!(matches!(&opened[2].kind, RowKind::Link { from, to } if from == "ot.customer" && to == "ot.order"));

        // → on Loose, which has nothing under it, does nothing — it stays a plain leaf.
        expand(&mut tree, &[0, 1]);
        assert!(matches!(&rows(&tree, "")[3].kind, RowKind::Resource { expandable: false, .. }));
    }

    #[test]
    fn selection_wraps_and_a_search_resets_it_to_the_top() {
        let mut s = State::new();
        let tree = sample();
        let rows = rows(&tree, "");
        s.move_by(-1, &rows);
        assert_eq!(s.sel, rows.len() - 1);
        s.retype(|f| f.push_str("billing"));
        assert_eq!(s.sel, 0);
    }

    #[test]
    fn the_browser_draws_its_rows_and_a_click_finds_the_one_drawn_there() {
        let tree = sample();
        let st = State::new();
        let area = Rect::new(0, 0, 40, 10);
        let mut buf = Buffer::empty(area);
        Browser { state: &st, nodes: &tree }.render(area, &mut buf);
        let out: String = (0..10).flat_map(|y| (0..40).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("Business") && out.contains("Billing Overview"), "{out}");
        assert_eq!(st.hovered(5, 0), None, "the title strip");
        assert_eq!(st.hovered(5, 1), None, "the search line, which is no row");
        assert_eq!(st.hovered(5, 2).map(|(_, i)| i), Some(0), "the first row, under it");
        assert_eq!(st.hovered(5, 4).map(|(_, i)| i), Some(2));
        assert_eq!(st.hovered(5, 5), None, "under the last row");
        // With nothing to list, it says how there comes to be something.
        let mut buf = Buffer::empty(area);
        Browser { state: &st, nodes: &[] }.render(area, &mut buf);
        let out: String = (0..10).flat_map(|y| (0..40).map(move |x| (x, y))).map(|at| buf[at].symbol().to_string()).collect();
        assert!(out.contains("nothing imported yet"), "{out}");
    }
}
