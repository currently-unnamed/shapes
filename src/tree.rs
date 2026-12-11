//! What an import was organised into, before any of it is drawn: the nodes the model tree
//! (`ui::tree`, `:tree`) folds, searches and picks from. No `ratatui` here — the reader that
//! builds a tree (`foundry_import::Index::tree`) and the panel that shows one meet at this
//! type, the way `workbench::Node` sits between the folder on disk and its panel.
//!
//! Ephemeral: built whenever the workbench's export is read, and never part of a workspace
//! this app saves. Nothing about *how a model came in* belongs in what it *is* — a shape
//! keeps the RID of the resource it is (`Element.rid`), which is identity, and nothing of
//! the tree it was picked from.

#[derive(Debug)]
pub enum ModelNode {
    /// A group of resources — one of a Foundry export's own type groups.
    Folder { name: String, children: Vec<ModelNode>, expanded: bool },
    /// A single Foundry ontology resource — an object type or an action — named by `id` into
    /// the resident `foundry_import::Index` rather than by a tab already built, since nothing
    /// is built until it is picked. Picking it starts a fresh tab holding just this one
    /// element. `children` is an object type's own actions and link types — empty, and so
    /// never shown as foldable, for anything else.
    Resource { name: String, id: String, children: Vec<ModelNode>, expanded: bool },
    /// One of an object type's own link types, nested under it: `from`/`to` are the two
    /// object type ids in the direction the link's own cardinality means. Picking it places
    /// both ends and the line between them in one step — the tree's shortcut for what would
    /// otherwise take picking the object type, then `e`, then this same connection.
    Link { name: String, from: String, to: String },
}
