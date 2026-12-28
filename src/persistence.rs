//! Save and load. The file is the document, as JSON, pretty-printed so that it diffs and can
//! be edited by hand.
//!
//! Loading treats the file as untrusted: every relation must name two elements that exist, and
//! a file that does not check out is refused whole rather than opened half-broken.

use std::fmt;
use std::path::Path;

use crate::model::{Document, Workspace, CURRENT_VERSION, WORKSPACE_VERSION};
use crate::ontology::View;

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Parse(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "could not read file: {e}"),
            LoadError::Parse(e) => write!(f, "malformed JSON: {e}"),
            LoadError::Invalid(why) => write!(f, "invalid diagram: {why}"),
        }
    }
}

// Room for several embedded images while bounding the JSON buffer before deserialization.
pub(crate) const FILE_LIMIT: u64 = 64 * 1024 * 1024;
const SIZE_ERROR: &str = "split the workspace into files of at most 64 MiB";

pub(crate) fn read_bounded(file: std::fs::File) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > FILE_LIMIT {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, SIZE_ERROR));
    }
    // A file on a share can grow after the metadata call.
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, SIZE_ERROR));
    }
    Ok(bytes)
}

// Bound the work left to layout and cross-diagram checks after linear validation.
pub(crate) fn check_counts(tabs: usize, objects: usize) -> Result<(), &'static str> {
    if tabs > 256 || objects > 8192 {
        return Err("split the workspace into files of up to 256 tabs and 8192 shapes and lines combined");
    }
    Ok(())
}

pub fn save(ws: &Workspace, path: &Path) -> std::io::Result<()> {
    check_counts(ws.tabs.len(), ws.tabs.iter().flat_map(|t| &t.layers)
        .map(|doc| doc.elements.len() + doc.relations.len()).sum()).map_err(std::io::Error::other)?;
    let pixels = ws.tabs.iter().flat_map(|t| &t.layers).flat_map(|d| &d.elements)
        .filter_map(|e| e.image.as_ref()).map(|image| image.pixels().len() as u64 / 4).sum::<u64>();
    crate::bitmap::check_workspace_pixels(pixels).map_err(std::io::Error::other)?;
    let json = serde_json::to_string_pretty(ws).expect("a workspace always serializes");
    if json.len() as u64 > FILE_LIMIT {
        return Err(std::io::Error::other(SIZE_ERROR));
    }
    write_atomic(path, json.as_bytes())
}

/// Write a file so that it is either as it was or whole: the bytes go to a file beside it,
/// are flushed to the disk, and that file is renamed over the old one. `std::fs::write`
/// empties the file first and fills it after, so a crash, a full disk or a pulled cable
/// between the two left a diagram of no bytes where the last good save had been — the one
/// moment the app was asked to keep the work was the one it could lose all of it.
///
/// The file beside it is hidden and is not a `.json`, so a workbench reading its folder in
/// that instant lists no row for it. A symlink is written through, to the file it names,
/// as `std::fs::write` did: renaming over the link would leave the link's target stale. The
/// file's permissions are kept, since the rename would otherwise swap them for a new
/// file's.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let path = if path.is_symlink() { path.canonicalize()? } else { path.to_path_buf() };
    let name = path.file_name().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file name"))?;
    let beside = path.with_file_name(format!(".{}.{}.writing", name.to_string_lossy(), std::process::id()));
    let written = (|| {
        let mut file = std::fs::File::create(&beside)?;
        file.write_all(bytes)?;
        if let Ok(was) = std::fs::metadata(&path) {
            file.set_permissions(was.permissions())?;
        }
        file.sync_all()?;
        std::fs::rename(&beside, &path)
    })();
    if written.is_err() {
        std::fs::remove_file(&beside).ok();
    }
    written
}

pub(crate) fn read_diagram_file(path: &Path) -> std::io::Result<Vec<u8>> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(std::io::Error::other("choose a regular diagram file"));
    }
    read_bounded(std::fs::File::open(path)?)
}

/// Open a file as a workspace. A version-2 file — one bare diagram, before there were tabs —
/// opens as a workspace of one tab named after the file, so nothing saved earlier is lost.
pub fn load(path: &Path) -> Result<Workspace, LoadError> {
    load_noting(path).map(|(ws, _)| ws)
}

/// [`load`], and how many shapes and lines were drawn in the vocabulary from before the five
/// layers and have been turned into plain ones (see [`crate::legacy`]) — so that whoever
/// opened the file can be told its meaning did not come with it.
pub fn load_noting(path: &Path) -> Result<(Workspace, usize), LoadError> {
    let bytes = read_diagram_file(path).map_err(LoadError::Io)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(LoadError::Parse)?;
    drop(bytes);
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "diagram 1".into());
    from_value(value, name)
}

/// A workspace out of JSON already read — a file's, or the one a draft carries (see
/// [`crate::draft`]). The one place the JSON is upgraded, read and checked, so that a draft
/// is trusted no further than a file is. `name` is what a bare diagram's one tab is called.
pub fn from_value(mut value: serde_json::Value, name: String) -> Result<(Workspace, usize), LoadError> {
    // Count both the old one-diagram tab and today's layers before upgrading either.
    let count = |doc: &serde_json::Value| -> Result<usize, LoadError> {
        if !doc.is_object() { return Err(LoadError::Invalid("expected a diagram object".into())); }
        Ok(["elements", "relations"].iter().filter_map(|key| doc.get(key)?.as_array()).map(Vec::len).sum())
    };
    let limit = |tabs, objects| check_counts(tabs, objects).map_err(|why| LoadError::Invalid(why.into()));
    if let Some(tabs) = value.get("tabs").and_then(|v| v.as_array()) {
        limit(tabs.len(), 0)?;
        let mut objects = 0;
        for tab in tabs {
            if !tab.is_object() { return Err(LoadError::Invalid("expected a tab object".into())); }
            if let Some(doc) = tab.get("diagram") {
                objects += count(doc)?;
            } else if let Some(layers) = tab.get("layers").and_then(|v| v.as_array()) {
                if layers.len() > View::FIVE.len() {
                    return Err(LoadError::Invalid("choose a tab with at most five layers".into()));
                }
                for doc in layers { objects += count(doc)?; }
            }
            limit(tabs.len(), objects)?;
        }
    } else {
        limit(1, count(&value)?)?;
    }
    let converted = crate::legacy::upgrade(&mut value);
    let ws: Workspace = crate::bitmap::within_workspace_budget(|| if value.get("tabs").is_some() {
        serde_json::from_value(value)
    } else {
        serde_json::from_value(value).map(|doc| Workspace::single(name, doc))
    }).map_err(LoadError::Parse)?;
    let mut ws = ws;
    // A tab from before tabs had layers arrives holding its one diagram; give it the rest.
    ws.tabs = ws.tabs.into_iter().map(crate::model::Tab::settled).collect();
    validate_workspace(&ws).map_err(LoadError::Invalid)?;
    Ok((ws, converted))
}

pub fn validate_workspace(ws: &Workspace) -> Result<(), String> {
    if ws.version > WORKSPACE_VERSION {
        return Err(format!("format {} is newer than this build reads ({WORKSPACE_VERSION})", ws.version));
    }
    if ws.tabs.is_empty() {
        return Err("a workspace with no tabs".into());
    }
    for t in &ws.tabs {
        // A tab is a whiteboard, a frame, a summary or the five layers, each in its place — the app
        // finds a layer by where it is, so a file that shuffled them would open looking at
        // the wrong one and say nothing.
        let views: Vec<View> = t.layers.iter().map(|d| d.metadata.view).collect();
        if views != [View::Freeform] && views != [View::Frame] && views != [View::Summary] && views != View::FIVE {
            return Err(format!(
                "tab {:?}: a tab holds one freeform diagram, one frame, one summary, or the five layers in order — it holds {}",
                t.name,
                if views.is_empty() { "nothing".to_string() } else { views.iter().map(|v| v.name()).collect::<Vec<_>>().join(", ") }
            ));
        }
        if t.layer >= t.layers.len() {
            return Err(format!("tab {:?}: it is showing layer {}, and has {}", t.name, t.layer.saturating_add(1), t.layers.len()));
        }
        for d in &t.layers {
            validate(d).map_err(|e| format!("tab {:?}, {}: {e}", t.name, d.metadata.view.name()))?;
        }
    }
    Ok(())
}

/// What a diagram has to get right before it is opened.
pub fn validate(doc: &Document) -> Result<(), String> {
    if doc.version > CURRENT_VERSION {
        return Err(format!("format {} is newer than this build reads ({CURRENT_VERSION})", doc.version));
    }
    let mut ids = std::collections::HashSet::with_capacity(doc.elements.len());
    for e in &doc.elements {
        if !ids.insert(e.id) {
            return Err(format!("element id {} is used twice", e.id));
        }
        if !(e.w > 0.0 && e.h > 0.0) || !e.x.is_finite() || !e.y.is_finite() {
            return Err(format!("element {} has an impossible box", e.id));
        }
    }
    for r in &doc.relations {
        if !ids.contains(&r.from) || !ids.contains(&r.to) {
            return Err(format!("relation {} names an element that is not there", r.id));
        }
        if r.from == r.to {
            return Err(format!("relation {} joins an element to itself", r.id));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::ShapeKind;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("shapes-{tag}-{}.json", std::process::id()));
        p
    }

    #[test]
    fn oversized_files_are_refused_before_parsing() {
        let path = tmp("oversized");
        std::fs::File::create(&path).unwrap().set_len(FILE_LIMIT + 1).unwrap();
        assert!(load(&path).unwrap_err().to_string().contains(SIZE_ERROR));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn old_and_current_files_share_the_object_limit_before_conversion() {
        let doc = serde_json::json!({"elements": vec![serde_json::Value::Null; 8193]});
        for value in [doc.clone(), serde_json::json!({"tabs":[{"diagram":doc}]}),
                      serde_json::json!({"tabs":[{"layers":[doc]}]})] {
            assert!(from_value(value, "large".into()).unwrap_err().to_string().contains("8192"));
        }
    }

    #[test]
    fn a_save_goes_over_the_file_whole_and_leaves_nothing_beside_it() {
        let dir = std::env::temp_dir().join(format!("shapes-atomic-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("d.json");
        save(&Workspace::single("first".into(), Document::on(View::Freeform)), &path).unwrap();
        save(&Workspace::single("second".into(), Document::on(View::Freeform)), &path).unwrap();
        assert_eq!(load(&path).unwrap().tabs[0].name, "second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "the file written beside it became the file");
        // A save that cannot be made leaves what was there: here, no folder to write in.
        assert!(save(&Workspace::new(), &dir.join("not-there").join("d.json")).is_err());
        // A link is written through, not replaced by a file.
        #[cfg(unix)]
        {
            let link = dir.join("link.json");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            save(&Workspace::single("third".into(), Document::on(View::Freeform)), &link).unwrap();
            assert!(link.is_symlink());
            assert_eq!(load(&path).unwrap().tabs[0].name, "third");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_then_load_round_trips_every_tab() {
        let mut ws = Workspace::new();
        ws.tabs[0].layers[3].add(ShapeKind::Topic, "Ingest", 3.0, 4.0);
        ws.tabs[0].layers[0].add(ShapeKind::Entity, "event", 3.0, 4.0);
        ws.tabs[0].layer = 3;
        ws.tabs.push(crate::model::Tab::new("second", View::Freeform));
        ws.current = 1;
        ws.grid = false;
        let path = tmp("rt");
        save(&ws, &path).expect("save");
        let restored = load(&path).expect("load");
        std::fs::remove_file(&path).ok();
        assert_eq!(restored, ws);
    }

    #[test]
    fn a_single_diagram_file_from_before_tabs_opens_as_one_tab() {
        let path = tmp("v2");
        std::fs::write(
            &path,
            r#"{ "version": 2, "elements": [ { "id": 0, "kind": "node", "label": "db", "x": 0, "y": 0, "w": 4, "h": 4 } ] }"#,
        )
        .unwrap();
        let ws = load(&path).expect("load");
        std::fs::remove_file(&path).ok();
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(ws.tabs[0].current().elements[0].label, "db");
        assert!(ws.tabs[0].name.starts_with("shapes-v2"), "named after the file: {}", ws.tabs[0].name);
        assert!(ws.grid);
    }

    #[test]
    fn load_missing_file_is_an_io_error() {
        match load(Path::new("/nonexistent/shapes-does-not-exist.json")) {
            Err(LoadError::Io(_)) => {}
            other => panic!("expected Io error, got {other:?}"),
        }
    }

    #[test]
    fn load_malformed_json_is_a_parse_error() {
        let path = tmp("bad");
        std::fs::write(&path, "{ not valid json").unwrap();
        let result = load(&path);
        std::fs::remove_file(&path).ok();
        match result {
            Err(LoadError::Parse(_)) => {}
            other => panic!("expected Parse error, got {other:?}"),
        }
    }

    #[test]
    fn a_relation_to_a_missing_element_is_refused_whole() {
        let path = tmp("dangling");
        std::fs::write(
            &path,
            r#"{ "version": 2, "elements": [ { "id": 0, "kind": "node", "x": 0, "y": 0, "w": 4, "h": 4 } ],
                 "relations": [ { "id": 0, "kind": "flow", "from": 0, "to": 9 } ] }"#,
        )
        .unwrap();
        let result = load(&path);
        std::fs::remove_file(&path).ok();
        match result {
            Err(LoadError::Invalid(why)) => assert!(why.contains("not there"), "{why}"),
            other => panic!("expected Invalid, got {other:?}"),
        }
    }
}
