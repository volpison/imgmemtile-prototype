// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use crate::tile::TileId;
use std::collections::HashMap;

/// A single node in the history tree.
#[derive(Debug, Clone)]
pub struct HistoryNode {
    /// Parent node, or None for the root.
    pub parent: Option<usize>,
    /// Tiles changed in this commit: position key -> new tile ID.
    pub changes: HashMap<(u32, u32), TileId>,
}

/// A named line of work.
#[derive(Debug, Clone)]
pub struct Branch {
    pub name: String,
    /// Where the branch is now: the node whose pixels the image shows.
    pub node: usize,
    /// The newest node of the branch. After an undo it is ahead of `node`,
    /// and redo moves forward towards it.
    pub tip: usize,
}

/// The full undo history tree.
///
/// Nodes are never removed. Undoing moves a branch back, and editing after an undo keeps the
/// undone work on a branch of its own, so nothing is lost until the user deletes that branch.
#[derive(Debug, Clone)]
pub struct HistoryTree {
    /// All nodes, indexed by position in this Vec.
    pub nodes: Vec<HistoryNode>,
    /// Named branches.
    pub branches: HashMap<String, Branch>,
}

impl Default for HistoryTree {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryTree {
    pub fn new() -> Self {
        let root = HistoryNode {
            parent: None,
            changes: HashMap::new(),
        };
        Self {
            nodes: vec![root],
            branches: HashMap::new(),
        }
    }

    pub fn init_master(&mut self) {
        self.branches.insert(
            "master".to_string(),
            Branch {
                name: "master".to_string(),
                node: 0,
                tip: 0,
            },
        );
    }

    /// Where the branch is now.
    pub fn head(&self, name: &str) -> Option<usize> {
        self.branches.get(name).map(|b| b.node)
    }

    /// The newest node of the branch (what redo can reach).
    pub fn tip(&self, name: &str) -> Option<usize> {
        self.branches.get(name).map(|b| b.tip)
    }

    pub fn node(&self, idx: usize) -> Option<&HistoryNode> {
        self.nodes.get(idx)
    }

    fn add_node(&mut self, parent: usize, changes: &HashMap<(u32, u32), TileId>) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(HistoryNode {
            parent: Some(parent),
            changes: changes.clone(),
        });
        idx
    }

    fn is_ancestor_or_self(&self, ancestor: usize, mut node: usize) -> bool {
        loop {
            if node == ancestor {
                return true;
            }
            match self.nodes[node].parent {
                Some(parent) => node = parent,
                None => return false,
            }
        }
    }

    fn free_name(&self, base: &str) -> String {
        if !self.branches.contains_key(base) {
            return base.to_string();
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|name| !self.branches.contains_key(name))
            .unwrap()
    }

    /// Add a commit to a branch and move the branch onto it.
    ///
    /// If the branch was undone (it has work ahead of where it is), that work first gets a
    /// branch of its own, named like `master-undone`, unless another branch already keeps it.
    pub fn commit(
        &mut self,
        branch: &str,
        changes: &HashMap<(u32, u32), TileId>,
    ) -> Result<usize, String> {
        let (cursor, tip) = {
            let b = self
                .branches
                .get(branch)
                .ok_or_else(|| format!("branch '{}' not found", branch))?;
            (b.node, b.tip)
        };

        if cursor != tip {
            let kept = self
                .branches
                .values()
                .any(|other| other.name != branch && self.is_ancestor_or_self(tip, other.tip));
            if !kept {
                let name = self.free_name(&format!("{branch}-undone"));
                self.branches.insert(
                    name.clone(),
                    Branch {
                        name,
                        node: tip,
                        tip,
                    },
                );
            }
        }

        let idx = self.add_node(cursor, changes);
        let b = self.branches.get_mut(branch).unwrap();
        b.node = idx;
        b.tip = idx;
        Ok(idx)
    }

    /// A new branch that starts where `from_branch` is now.
    pub fn branch(&mut self, from_branch: &str, to_branch: &str) -> Result<(), String> {
        let node = self
            .head(from_branch)
            .ok_or_else(|| format!("source branch '{}' not found", from_branch))?;

        if to_branch.is_empty() {
            return Err("a branch needs a name".to_string());
        }
        if self.branches.contains_key(to_branch) {
            return Err(format!("target branch '{}' already exists", to_branch));
        }

        self.branches.insert(
            to_branch.to_string(),
            Branch {
                name: to_branch.to_string(),
                node,
                tip: node,
            },
        );
        Ok(())
    }

    /// Step the branch back to its parent node. The undone work stays reachable by redo.
    pub fn undo(&mut self, branch: &str) -> Result<usize, String> {
        let node = self
            .head(branch)
            .ok_or_else(|| format!("branch '{}' not found", branch))?;
        let parent = self.nodes[node]
            .parent
            .ok_or_else(|| "nothing to undo".to_string())?;
        self.branches.get_mut(branch).unwrap().node = parent;
        Ok(parent)
    }

    /// Step the branch forward one commit towards its tip.
    pub fn redo(&mut self, branch: &str) -> Result<usize, String> {
        let (cursor, tip) = {
            let b = self
                .branches
                .get(branch)
                .ok_or_else(|| format!("branch '{}' not found", branch))?;
            (b.node, b.tip)
        };

        // Walk back from the tip to the node just after the cursor.
        let mut next = tip;
        loop {
            if next == cursor {
                return Err("nothing to redo".to_string());
            }
            match self.nodes[next].parent {
                Some(parent) if parent == cursor => break,
                Some(parent) => next = parent,
                None => return Err("nothing to redo".to_string()),
            }
        }
        self.branches.get_mut(branch).unwrap().node = next;
        Ok(next)
    }

    pub fn delete_branch(&mut self, name: &str) -> Result<(), String> {
        if name == "master" {
            return Err("cannot delete master".to_string());
        }
        self.branches
            .remove(name)
            .ok_or_else(|| format!("branch '{}' not found", name))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(n: u8) -> HashMap<(u32, u32), TileId> {
        HashMap::from([((0, 0), TileId([n; 16]))])
    }

    fn names(tree: &HistoryTree) -> Vec<String> {
        let mut names: Vec<String> = tree.branches.keys().cloned().collect();
        names.sort();
        names
    }

    #[test]
    fn commit_moves_the_branch() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        let a = tree.commit("master", &change(1)).unwrap();
        assert_eq!(tree.head("master"), Some(a));
        assert_eq!(tree.tip("master"), Some(a));
    }

    #[test]
    fn undo_and_redo_walk_along_the_branch() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        let a = tree.commit("master", &change(1)).unwrap();
        let b = tree.commit("master", &change(2)).unwrap();

        assert_eq!(tree.undo("master"), Ok(a));
        assert_eq!(tree.undo("master"), Ok(0));
        assert!(tree.undo("master").is_err());
        // The tip stays where it was.
        assert_eq!(tree.tip("master"), Some(b));

        assert_eq!(tree.redo("master"), Ok(a));
        assert_eq!(tree.redo("master"), Ok(b));
        assert!(tree.redo("master").is_err());
    }

    #[test]
    fn editing_after_an_undo_keeps_the_undone_work_on_a_branch() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        let a = tree.commit("master", &change(1)).unwrap();
        let b = tree.commit("master", &change(2)).unwrap();
        tree.undo("master").unwrap();

        let c = tree.commit("master", &change(3)).unwrap();

        assert_eq!(tree.head("master"), Some(c));
        assert_eq!(tree.tip("master"), Some(c));
        assert_eq!(tree.node(c).unwrap().parent, Some(a));
        assert_eq!(names(&tree), ["master", "master-undone"]);
        assert_eq!(tree.head("master-undone"), Some(b));
        assert_eq!(tree.tip("master-undone"), Some(b));
    }

    #[test]
    fn undone_branches_get_unique_names() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.commit("master", &change(1)).unwrap();
        tree.undo("master").unwrap();
        tree.commit("master", &change(2)).unwrap();
        tree.undo("master").unwrap();
        tree.commit("master", &change(3)).unwrap();
        assert_eq!(names(&tree), ["master", "master-undone", "master-undone-2"]);
    }

    #[test]
    fn no_extra_branch_when_another_branch_already_keeps_the_work() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.commit("master", &change(1)).unwrap();
        tree.branch("master", "keep").unwrap();
        tree.undo("master").unwrap();
        tree.commit("master", &change(2)).unwrap();
        assert_eq!(names(&tree), ["keep", "master"]);
    }

    #[test]
    fn a_branch_that_covers_a_later_node_also_keeps_the_earlier_work() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.commit("master", &change(1)).unwrap();
        tree.commit("master", &change(2)).unwrap();
        tree.branch("master", "far").unwrap();
        tree.undo("master").unwrap();
        tree.undo("master").unwrap();
        tree.commit("master", &change(3)).unwrap();
        // "far" is at the old tip, so the undone nodes are already kept.
        assert_eq!(names(&tree), ["far", "master"]);
    }

    #[test]
    fn a_new_branch_starts_where_the_source_is_now() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        let a = tree.commit("master", &change(1)).unwrap();
        tree.commit("master", &change(2)).unwrap();
        tree.undo("master").unwrap();

        tree.branch("master", "feature").unwrap();

        assert_eq!(tree.head("feature"), Some(a));
        assert_eq!(tree.tip("feature"), Some(a));
        assert!(tree.branch("master", "feature").is_err());
    }

    #[test]
    fn a_branch_needs_a_name() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        assert!(tree.branch("master", "").is_err());
        assert_eq!(names(&tree), ["master"]);
    }

    #[test]
    fn master_cannot_be_deleted_but_others_can() {
        let mut tree = HistoryTree::new();
        tree.init_master();
        tree.branch("master", "feature").unwrap();
        assert!(tree.delete_branch("master").is_err());
        tree.delete_branch("feature").unwrap();
        assert!(tree.head("feature").is_none());
    }
}
