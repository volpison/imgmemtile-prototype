// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! The history file: everything needed to reopen a store besides the tile files.
//!
//! This module only turns a history into text and back, and checks that a file makes sense.
//! It does not know about the tile folder or the RAM budget. The format is written down in
//! `docs/technical/file-format.md`.

use crate::error::StoreError;
use crate::history::{Branch, HistoryNode, HistoryTree};
use crate::tile::TileId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Says what kind of file this is.
pub const FILE_TYPE: &str = "tile-undo-manifest";
/// The format version this program writes.
pub const SCHEMA_VERSION: u32 = 1;
/// The lowest program format version that can open the files this program writes.
pub const MIN_READER_VERSION: u32 = 1;

/// The saved history, as it is written to the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub file_type: String,
    pub schema_version: u32,
    pub min_reader_version: u32,
    pub tile_size: u32,
    /// The next tile ID to hand out, so a reopened store never reuses an ID.
    pub next_tile_id: u64,
    pub current_branch: String,
    pub branches: Vec<SavedBranch>,
    pub nodes: Vec<SavedNode>,
    /// Fields this version does not know. They are written back unchanged.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedBranch {
    pub name: String,
    /// The node whose pixels the image shows.
    pub node: usize,
    /// The newest node of the branch.
    pub tip: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedNode {
    /// Index of the parent node; `null` for the first node only.
    pub parent: Option<usize>,
    pub changes: Vec<SavedChange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedChange {
    pub x: u32,
    pub y: u32,
    /// The tile ID as 32 hex characters.
    pub tile: String,
}

fn damaged(what: impl Into<String>) -> StoreError {
    StoreError::ManifestDamaged(what.into())
}

pub(crate) fn parse_tile_id(hex: &str) -> Result<TileId, StoreError> {
    if hex.len() != 32 || !hex.is_ascii() {
        return Err(damaged(format!(
            "tile ID \"{hex}\" is not 32 hex characters"
        )));
    }
    let mut bytes = [0u8; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| damaged(format!("tile ID \"{hex}\" is not hex")))?;
    }
    Ok(TileId(bytes))
}

/// The counter inside a tile ID (the first 8 bytes, little-endian).
pub(crate) fn counter_of(id: &TileId) -> u64 {
    let mut first = [0u8; 8];
    first.copy_from_slice(&id.0[..8]);
    u64::from_le_bytes(first)
}

impl Manifest {
    /// Describe a history. Only nodes that some branch can reach are kept, and they are
    /// renumbered, so history that nothing can reach any more is not saved.
    ///
    /// `extra` is what an earlier file held that this version does not understand.
    pub fn capture(
        history: &HistoryTree,
        current_branch: &str,
        tile_size: u32,
        next_tile_id: u64,
        extra: BTreeMap<String, serde_json::Value>,
    ) -> Self {
        // A node is kept if it is on the way from the root to some branch's tip or cursor.
        let mut keep = vec![false; history.nodes.len()];
        for branch in history.branches.values() {
            for start in [branch.tip, branch.node] {
                let mut at = Some(start);
                while let Some(idx) = at {
                    if keep[idx] {
                        break;
                    }
                    keep[idx] = true;
                    at = history.nodes[idx].parent;
                }
            }
        }

        // Parents always come before their children, so keeping the order keeps that true.
        let mut new_index = vec![0usize; history.nodes.len()];
        let mut nodes = Vec::new();
        for (old, node) in history.nodes.iter().enumerate() {
            if !keep[old] {
                continue;
            }
            new_index[old] = nodes.len();
            let mut changes: Vec<SavedChange> = node
                .changes
                .iter()
                .map(|(&(x, y), id)| SavedChange {
                    x,
                    y,
                    tile: id.to_string(),
                })
                .collect();
            changes.sort_by_key(|change| (change.x, change.y));
            nodes.push(SavedNode {
                parent: node.parent.map(|parent| new_index[parent]),
                changes,
            });
        }

        let mut branches: Vec<SavedBranch> = history
            .branches
            .values()
            .map(|branch| SavedBranch {
                name: branch.name.clone(),
                node: new_index[branch.node],
                tip: new_index[branch.tip],
            })
            .collect();
        branches.sort_by(|a, b| a.name.cmp(&b.name));

        Self {
            file_type: FILE_TYPE.to_string(),
            schema_version: SCHEMA_VERSION,
            min_reader_version: MIN_READER_VERSION,
            tile_size,
            next_tile_id,
            current_branch: current_branch.to_string(),
            branches,
            nodes,
            extra,
        }
    }

    /// Check that the numbers in the file make sense, so that nothing later can index out of
    /// range or loop. A file that fails is refused whole; it is never half used.
    pub fn validate(&self) -> Result<(), StoreError> {
        if self.file_type != FILE_TYPE {
            return Err(StoreError::ManifestForeign);
        }
        if self.schema_version == 0 {
            return Err(damaged("schema_version is 0"));
        }
        if self.tile_size == 0 || self.tile_size > 1024 {
            return Err(damaged(format!(
                "tile_size {} is not between 1 and 1024",
                self.tile_size
            )));
        }
        if self.next_tile_id == 0 {
            return Err(damaged("next_tile_id is 0"));
        }

        if self.nodes.is_empty() {
            return Err(damaged("there are no history nodes"));
        }
        for (index, node) in self.nodes.iter().enumerate() {
            match (index, node.parent) {
                (0, None) => {}
                (0, Some(_)) => return Err(damaged("the first node has a parent")),
                (_, None) => return Err(damaged(format!("node {index} has no parent"))),
                (_, Some(parent)) if parent >= index => {
                    return Err(damaged(format!(
                        "node {index} has a parent that does not come before it"
                    )))
                }
                _ => {}
            }
            let mut seen = HashSet::new();
            for change in &node.changes {
                let id = parse_tile_id(&change.tile)?;
                let counter = counter_of(&id);
                if counter == 0 || counter >= self.next_tile_id {
                    return Err(damaged(format!(
                        "tile {} is not covered by next_tile_id {}",
                        change.tile, self.next_tile_id
                    )));
                }
                if !seen.insert((change.x, change.y)) {
                    return Err(damaged(format!(
                        "node {index} changes the tile at ({}, {}) twice",
                        change.x, change.y
                    )));
                }
            }
        }

        if self.branches.is_empty() {
            return Err(damaged("there are no branches"));
        }
        let mut names = HashSet::new();
        for branch in &self.branches {
            if branch.name.is_empty() {
                return Err(damaged("a branch has no name"));
            }
            if !names.insert(branch.name.as_str()) {
                return Err(damaged(format!("branch \"{}\" appears twice", branch.name)));
            }
            if branch.node >= self.nodes.len() || branch.tip >= self.nodes.len() {
                return Err(damaged(format!(
                    "branch \"{}\" points at a node that does not exist",
                    branch.name
                )));
            }
            // The cursor must lie on the way from the root to the tip.
            let mut at = Some(branch.tip);
            let mut on_the_way = false;
            while let Some(idx) = at {
                if idx == branch.node {
                    on_the_way = true;
                    break;
                }
                at = self.nodes[idx].parent;
            }
            if !on_the_way {
                return Err(damaged(format!(
                    "branch \"{}\" is not on the way to its newest node",
                    branch.name
                )));
            }
        }
        if !names.contains("master") {
            return Err(damaged("there is no branch called master"));
        }
        if !names.contains(self.current_branch.as_str()) {
            return Err(damaged(format!(
                "the current branch \"{}\" does not exist",
                self.current_branch
            )));
        }
        Ok(())
    }

    /// Build the history this file describes. The file is checked first.
    pub fn to_history(&self) -> Result<HistoryTree, StoreError> {
        self.validate()?;

        let mut nodes = Vec::with_capacity(self.nodes.len());
        for saved in &self.nodes {
            let mut changes = HashMap::new();
            for change in &saved.changes {
                changes.insert((change.x, change.y), parse_tile_id(&change.tile)?);
            }
            nodes.push(HistoryNode {
                parent: saved.parent,
                changes,
            });
        }

        let branches = self
            .branches
            .iter()
            .map(|saved| {
                (
                    saved.name.clone(),
                    Branch {
                        name: saved.name.clone(),
                        node: saved.node,
                        tip: saved.tip,
                    },
                )
            })
            .collect();

        Ok(HistoryTree { nodes, branches })
    }

    /// The file as text.
    pub fn to_json(&self) -> Result<String, StoreError> {
        let mut text = serde_json::to_string_pretty(self)
            .map_err(|e| damaged(format!("cannot write the history: {e}")))?;
        text.push('\n');
        Ok(text)
    }

    /// Read a file. A file of another kind or from a newer version is refused with its own
    /// message before anything else is looked at, because it may not fit this layout at all.
    pub fn from_json(text: &str) -> Result<Self, StoreError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| damaged(format!("not valid JSON: {e}")))?;

        match value.get("file_type").and_then(|v| v.as_str()) {
            Some(FILE_TYPE) => {}
            _ => return Err(StoreError::ManifestForeign),
        }
        let minimum = value
            .get("min_reader_version")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| damaged("min_reader_version is missing"))?;
        if minimum > u64::from(SCHEMA_VERSION) {
            return Err(StoreError::ManifestTooNew);
        }

        let manifest: Manifest = serde_json::from_value(value)
            .map_err(|e| damaged(format!("unexpected content: {e}")))?;
        manifest.validate()?;
        // Unknown fields are written back, so they must survive that unchanged. Refuse a file
        // that would be changed by saving it, rather than damage it.
        if let Some((field, _)) = manifest
            .extra
            .iter()
            .find(|(_, value)| holds_a_float(value))
        {
            return Err(StoreError::ManifestNumber(field.clone()));
        }
        Ok(manifest)
    }
}

/// Does this value hold a number that was read as a floating-point number? Only whole numbers
/// that fit in 64 bits are kept exactly; a float (a fraction, an exponent, or an integer beyond
/// 64 bits) may come out different when it is written back.
fn holds_a_float(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Number(n) => n.is_f64(),
        serde_json::Value::Array(items) => items.iter().any(holds_a_float),
        serde_json::Value::Object(fields) => fields.values().any(holds_a_float),
        _ => false,
    }
}

/// Write the file: to a temporary file first, then renamed over the old one, so a crash
/// leaves either the old file or the new one, never half of it.
pub fn save_manifest(manifest: &Manifest, path: &Path) -> Result<(), StoreError> {
    let text = manifest.to_json()?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = path.with_file_name(format!(".tmp_{name}"));

    // The data is flushed to disk before the rename, so a power cut cannot leave the new name
    // pointing at an empty or cut-off file.
    let written = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|_| fs::rename(&temp, path));
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(StoreError::IoError(e));
    }
    sync_folder(path);
    Ok(())
}

/// Ask the system to write the folder's entry for the renamed file to disk too, so a power cut
/// right after saving cannot bring the old file back. This is done where the system allows it
/// (Linux and macOS). Windows cannot open a folder this way, so nothing is done there.
fn sync_folder(file: &Path) {
    #[cfg(unix)]
    if let Some(folder) = file.parent() {
        if let Ok(folder) = fs::File::open(folder) {
            let _ = folder.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Read and check the file.
pub fn load_manifest(path: &Path) -> Result<Manifest, StoreError> {
    let text = fs::read_to_string(path)?;
    Manifest::from_json(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(counter: u64) -> TileId {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&counter.to_le_bytes());
        TileId(bytes)
    }

    fn change(counter: u64) -> HashMap<(u32, u32), TileId> {
        HashMap::from([((0, 0), id(counter))])
    }

    fn capture(tree: &HistoryTree) -> Manifest {
        Manifest::capture(tree, "master", 256, 100, BTreeMap::new())
    }

    /// master: root, a, b. The cursor is on a, so b can still be redone.
    fn undone_once() -> HistoryTree {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.commit("master", &change(1)).unwrap();
        tree.commit("master", &change(2)).unwrap();
        tree.undo("master").unwrap();
        tree
    }

    #[test]
    fn the_cursor_and_the_tip_both_survive() {
        let manifest = capture(&undone_once());
        manifest.validate().unwrap();
        let mut rebuilt = manifest.to_history().unwrap();

        assert_eq!(rebuilt.head("master"), Some(1));
        assert_eq!(rebuilt.tip("master"), Some(2));
        // Redo still works after reopening.
        assert_eq!(rebuilt.redo("master"), Ok(2));
        assert_eq!(rebuilt.node(2).unwrap().changes[&(0, 0)], id(2));
    }

    #[test]
    fn branches_and_changes_come_back_exactly() {
        let mut tree = undone_once();
        tree.commit("master", &change(3)).unwrap(); // makes master-undone
        tree.branch("master", "feature").unwrap();

        let rebuilt = capture(&tree).to_history().unwrap();

        assert_eq!(rebuilt.nodes.len(), tree.nodes.len());
        for name in ["master", "master-undone", "feature"] {
            assert_eq!(rebuilt.head(name), tree.head(name), "{name}");
            assert_eq!(rebuilt.tip(name), tree.tip(name), "{name}");
        }
        for (old, new) in tree.nodes.iter().zip(&rebuilt.nodes) {
            assert_eq!(old.parent, new.parent);
            assert_eq!(old.changes, new.changes);
        }
    }

    #[test]
    fn only_nodes_that_a_branch_can_reach_are_saved() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.commit("master", &change(1)).unwrap(); // node 1
        tree.branch("master", "x").unwrap();
        tree.commit("x", &change(2)).unwrap(); // node 2, only x reaches it
        tree.commit("master", &change(3)).unwrap(); // node 3
        tree.delete_branch("x").unwrap();

        let manifest = capture(&tree);
        assert_eq!(manifest.nodes.len(), 3);
        let rebuilt = manifest.to_history().unwrap();

        // The node after the dropped one moved up, and still has its parent and its tile.
        assert_eq!(rebuilt.head("master"), Some(2));
        assert_eq!(rebuilt.node(2).unwrap().parent, Some(1));
        assert_eq!(rebuilt.node(2).unwrap().changes[&(0, 0)], id(3));
    }

    #[test]
    fn what_this_version_does_not_know_is_kept() {
        let mut extra = BTreeMap::new();
        extra.insert("from_the_future".to_string(), serde_json::Value::Null);
        let mut tree = HistoryTree::new();
        tree.init_master();
        let manifest = Manifest::capture(&tree, "master", 256, 100, extra.clone());
        assert_eq!(manifest.extra, extra);
    }

    fn valid() -> Manifest {
        capture(&undone_once())
    }

    #[test]
    fn a_manifest_from_capture_is_valid() {
        valid().validate().unwrap();
    }

    #[test]
    fn nonsense_is_refused() {
        type Damage = fn(&mut Manifest);
        let cases: [(&str, Damage); 14] = [
            ("tile size 0", |m| m.tile_size = 0),
            ("tile size too big", |m| m.tile_size = 4096),
            ("schema version 0", |m| m.schema_version = 0),
            ("next_tile_id 0", |m| m.next_tile_id = 0),
            ("next_tile_id too small", |m| m.next_tile_id = 2),
            ("no nodes", |m| m.nodes.clear()),
            ("root with a parent", |m| m.nodes[0].parent = Some(1)),
            ("node without a parent", |m| m.nodes[1].parent = None),
            ("parent after the node", |m| m.nodes[1].parent = Some(2)),
            ("tile id is not hex", |m| {
                m.nodes[1].changes[0].tile = "z".repeat(32)
            }),
            ("tile id too short", |m| {
                m.nodes[1].changes[0].tile = "01".to_string()
            }),
            ("same tile twice in a node", |m| {
                let again = m.nodes[1].changes[0].clone();
                m.nodes[1].changes.push(again);
            }),
            ("branch points nowhere", |m| m.branches[0].tip = 99),
            ("current branch is unknown", |m| {
                m.current_branch = "nope".to_string()
            }),
        ];
        for (what, damage) in cases {
            let mut manifest = valid();
            damage(&mut manifest);
            assert!(manifest.validate().is_err(), "{what} should be refused");
        }
    }

    #[test]
    fn more_nonsense_is_refused() {
        // The cursor must be on the way to the tip.
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.commit("master", &change(1)).unwrap();
        tree.branch("master", "side").unwrap();
        tree.commit("master", &change(2)).unwrap();
        let mut manifest = capture(&tree);
        let master = manifest
            .branches
            .iter()
            .position(|b| b.name == "master")
            .unwrap();
        let side = manifest
            .branches
            .iter()
            .position(|b| b.name == "side")
            .unwrap();
        manifest.branches[side].node = manifest.branches[master].tip;
        assert!(manifest.validate().is_err());

        // A name used twice, a missing master, and a foreign file type.
        let mut twice = valid();
        let copy = twice.branches[0].clone();
        twice.branches.push(copy);
        assert!(twice.validate().is_err());

        let mut no_master = valid();
        no_master.branches[0].name = "other".to_string();
        no_master.current_branch = "other".to_string();
        assert!(no_master.validate().is_err());

        let mut foreign = valid();
        foreign.file_type = "something-else".to_string();
        assert!(matches!(
            foreign.validate(),
            Err(StoreError::ManifestForeign)
        ));
    }

    #[test]
    fn a_refused_file_gives_a_plain_message() {
        let mut manifest = valid();
        manifest.tile_size = 0;
        let message = manifest.validate().unwrap_err().to_string();
        assert!(message.contains("damaged"), "{message}");
        assert!(message.contains("backup"), "{message}");
    }

    // The tests below write and read real JSON, so they need serde. Their names start with
    // `json_`.

    #[test]
    fn json_text_round_trips() {
        let mut tree = undone_once();
        tree.commit("master", &change(3)).unwrap();
        let manifest = capture(&tree);

        let text = manifest.to_json().unwrap();
        let loaded = Manifest::from_json(&text).unwrap();

        assert_eq!(loaded, manifest);
        // The same history always gives the same text.
        assert_eq!(loaded.to_json().unwrap(), text);
    }

    #[test]
    fn json_branch_names_with_odd_characters_survive() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.branch("master", "say \"hi\"\\ \u{e9}\u{4e16}\n")
            .unwrap();
        let manifest = capture(&tree);

        let loaded = Manifest::from_json(&manifest.to_json().unwrap()).unwrap();

        assert_eq!(loaded, manifest);
        assert!(loaded
            .to_history()
            .unwrap()
            .head("say \"hi\"\\ \u{e9}\u{4e16}\n")
            .is_some());
    }

    #[test]
    fn json_unknown_top_level_fields_are_written_back() {
        let text = valid().to_json().unwrap().replacen(
            "{\n",
            "{\n  \"from_the_future\": {\"a\": [1, 2, 3]},\n",
            1,
        );

        let loaded = Manifest::from_json(&text).unwrap();
        assert!(loaded.extra.contains_key("from_the_future"));

        let again = Manifest::from_json(&loaded.to_json().unwrap()).unwrap();
        assert_eq!(again.extra, loaded.extra);
    }

    #[test]
    fn json_a_file_that_needs_a_newer_version_is_refused_even_if_it_looks_odd() {
        let text = r#"{ "file_type": "tile-undo-manifest", "min_reader_version": 2,
                        "schema_version": 2, "branches": "now a different shape" }"#;
        assert!(matches!(
            Manifest::from_json(text),
            Err(StoreError::ManifestTooNew)
        ));
    }

    #[test]
    fn json_a_file_of_another_kind_is_refused() {
        for text in [
            r#"{ "hello": "world" }"#,
            r#"{ "file_type": "something-else", "min_reader_version": 1 }"#,
            "[]",
        ] {
            assert!(
                matches!(Manifest::from_json(text), Err(StoreError::ManifestForeign)),
                "{text}"
            );
        }
    }

    #[test]
    fn json_unknown_whole_numbers_that_fit_in_64_bits_are_written_back_exactly() {
        let text = valid().to_json().unwrap().replacen(
            "{\n",
            "{\n  \"big\": 18446744073709551615,\n  \"low\": -9223372036854775808,\n  \"list\": [1, true, null, \"text\"],\n",
            1,
        );

        let loaded = Manifest::from_json(&text).unwrap();
        let again = Manifest::from_json(&loaded.to_json().unwrap()).unwrap();

        assert_eq!(again.extra, loaded.extra);
        let written = loaded.to_json().unwrap();
        assert!(written.contains("18446744073709551615"), "{written}");
        assert!(written.contains("-9223372036854775808"), "{written}");
    }

    #[test]
    fn json_unknown_floating_point_numbers_are_refused_not_rounded() {
        for number in [
            "18446744073709551617",
            "-9223372036854775809",
            "0.5",
            "0.1234567890123456789",
            "1e3",
            "[1, {\"deep\": 18446744073709551617}]",
        ] {
            let text = valid().to_json().unwrap().replacen(
                "{\n",
                &format!("{{\n  \"future_id\": {number},\n"),
                1,
            );
            let error = Manifest::from_json(&text).unwrap_err();
            assert!(matches!(error, StoreError::ManifestNumber(_)), "{number}");
            assert!(error.to_string().contains("future_id"), "{error}");
        }
    }

    #[test]
    fn json_garbage_is_refused_with_a_plain_message() {
        for text in [
            "",
            "not json at all",
            "{ \"file_type\": ",
            "\u{0}\u{1}\u{2}",
        ] {
            let message = Manifest::from_json(text).unwrap_err().to_string();
            assert!(!message.is_empty());
        }
        let message = Manifest::from_json("{ broken").unwrap_err().to_string();
        assert!(message.contains("damaged"), "{message}");
    }

    #[test]
    fn json_unknown_fields_inside_nodes_and_branches_are_refused() {
        let text =
            valid()
                .to_json()
                .unwrap()
                .replacen("\"parent\"", "\"surprise\": 1, \"parent\"", 1);
        assert!(Manifest::from_json(&text).is_err());
    }

    #[test]
    fn json_a_file_in_the_documented_format_loads() {
        let text = r#"{
  "file_type": "tile-undo-manifest",
  "schema_version": 1,
  "min_reader_version": 1,
  "tile_size": 256,
  "next_tile_id": 3,
  "current_branch": "master",
  "branches": [
    { "name": "master", "node": 1, "tip": 2 }
  ],
  "nodes": [
    { "parent": null, "changes": [] },
    { "parent": 0, "changes": [
      { "x": 0, "y": 0, "tile": "01000000000000000000000000000000" } ] },
    { "parent": 1, "changes": [
      { "x": 1, "y": 0, "tile": "02000000000000000000000000000000" } ] }
  ]
}"#;
        let manifest = Manifest::from_json(text).unwrap();
        let mut history = manifest.to_history().unwrap();
        assert_eq!(history.head("master"), Some(1));
        assert_eq!(history.redo("master"), Ok(2));
        assert_eq!(history.node(2).unwrap().changes[&(1, 0)], id(2));
    }

    #[test]
    fn json_save_and_load_use_a_temporary_file_and_leave_none_behind() {
        let dir = std::env::temp_dir().join(format!("tile-undo-manifest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("manifest.json");

        let first = valid();
        save_manifest(&first, &path).unwrap();
        assert_eq!(load_manifest(&path).unwrap(), first);

        // Saving again replaces the file.
        let mut second = valid();
        second.current_branch = "master".to_string();
        second.next_tile_id = 500;
        save_manifest(&second, &path).unwrap();
        assert_eq!(load_manifest(&path).unwrap(), second);

        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["manifest.json"]);

        // A missing file is an error, not an empty history.
        assert!(load_manifest(&dir.join("nope.json")).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
