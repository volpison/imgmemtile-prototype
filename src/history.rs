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

/// A named branch pointing at a node index.
#[derive(Debug, Clone)]
pub struct Branch {
    pub name: String,
    pub node: usize,
}

/// The full undo history tree.
#[derive(Debug, Clone)]
pub struct HistoryTree {
    /// All nodes, indexed by position in this Vec.
    pub nodes: Vec<HistoryNode>,
    /// Named branches.
    pub branches: HashMap<String, Branch>,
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
            },
        );
    }

    pub fn head(&self, name: &str) -> Option<usize> {
        self.branches.get(name).map(|b| b.node)
    }

    pub fn node(&self, idx: usize) -> Option<&HistoryNode> {
        self.nodes.get(idx)
    }

    /// Commit takes a borrow; clones internally.
    pub fn commit(&mut self, parent: usize, changes: &HashMap<(u32, u32), TileId>) -> usize {
        let _parent_node = self.nodes[parent].clone();
        let new_node = HistoryNode {
            parent: Some(parent),
            changes: changes.clone(),
        };
        let idx = self.nodes.len();
        self.nodes.push(new_node);
        idx
    }

    pub fn branch(&mut self, from_branch: &str, to_branch: &str) -> Result<(), String> {
        let parent_node = self
            .head(from_branch)
            .ok_or_else(|| format!("source branch '{}' not found", from_branch))?;

        if self.branches.contains_key(to_branch) {
            return Err(format!("target branch '{}' already exists", to_branch));
        }

        self.branches.insert(
            to_branch.to_string(),
            Branch {
                name: to_branch.to_string(),
                node: parent_node,
            },
        );
        Ok(())
    }

    pub fn switch(&mut self, branch: &str, node: usize) -> Result<(), String> {
        if !self.branches.contains_key(branch) {
            return Err(format!("branch '{}' not found", branch));
        }
        self.branches.get_mut(branch).unwrap().node = node;
        Ok(())
    }

    pub fn undo(&mut self, branch: &str) -> Result<(), String> {
        let node_idx = self
            .head(branch)
            .ok_or_else(|| format!("branch '{}' not found", branch))?;
        let parent = self.nodes[node_idx]
            .parent
            .ok_or_else(|| "already at root".to_string())?;
        self.branches.get_mut(branch).unwrap().node = parent;
        Ok(())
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

    #[test]
    fn commit_and_undo() {
        let mut tree = HistoryTree::new();
        tree.init_master();

        let mut changes = HashMap::new();
        changes.insert((0, 0), TileId([1u8; 16]));
        let node1 = tree.commit(0, &changes);

        // master still at root after commit (commit creates a new node but doesn't move branches)
        assert_eq!(tree.head("master"), Some(0));

        // Switch master to node1
        tree.switch("master", node1).unwrap();
        assert_eq!(tree.head("master"), Some(node1));

        // Undo goes back to root
        tree.undo("master").unwrap();
        assert_eq!(tree.head("master"), Some(0));

        // Switch forward again
        tree.switch("master", node1).unwrap();
        assert_eq!(tree.head("master"), Some(node1));
    }

    #[test]
    fn branching() {
        let mut tree = HistoryTree::new();
        tree.init_master();

        let mut changes = HashMap::new();
        changes.insert((0, 0), TileId([1u8; 16]));
        let _node1 = tree.commit(0, &changes);

        // master still points at root (0)
        assert_eq!(tree.head("master"), Some(0));

        // Create a sibling branch — both point at root
        tree.branch("master", "feature").unwrap();
        assert_eq!(tree.head("master"), Some(0));
        assert_eq!(tree.head("feature"), Some(0));

        // Delete feature
        tree.delete_branch("feature").unwrap();
        assert!(tree.head("feature").is_none());

        // master still fine
        assert_eq!(tree.head("master"), Some(0));
    }
}
