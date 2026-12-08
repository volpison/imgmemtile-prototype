// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use crate::error::StoreError;
use crate::history::HistoryTree;
use crate::store::StoreConfig;
use crate::store_cache::TileCache;
use crate::tile::{Tile, TileId};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

/// Created in the tile folder while a store uses it, removed when the store is dropped.
const LOCK_FILE: &str = ".lock";

/// Internal state — behind a Mutex in TileStore.
pub struct StoreInner {
    disk_path: PathBuf,
    tile_table: HashMap<(u32, u32), TileId>,
    cache: TileCache,
    pub history: HistoryTree,
    current_branch: String,
    tile_size: u32,
    /// Tiles edited since the last commit, by position. They are pinned in the cache.
    pending: HashMap<(u32, u32), TileId>,
    /// The next tile ID to hand out. Counting up keeps every ID unique.
    next_tile_id: u64,
}

impl Drop for StoreInner {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.disk_path.join(LOCK_FILE));
    }
}

impl StoreInner {
    pub fn new(config: StoreConfig, tile_size: u32) -> Result<Self, StoreError> {
        if tile_size == 0 || tile_size > 1024 {
            return Err(StoreError::IoError(io::Error::new(
                io::ErrorKind::InvalidInput,
                "tile_size must be 1–1024",
            )));
        }

        let disk_path = config.disk_path;
        let ram_budget = config.ram_budget_bytes;

        fs::create_dir_all(&disk_path)?;

        // One live store per folder: tile IDs are only unique within one store.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(disk_path.join(LOCK_FILE))
        {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return Err(StoreError::FolderInUse(disk_path.display().to_string()));
            }
            Err(e) => return Err(e.into()),
        }

        let mut history = HistoryTree::new();
        history.init_master();

        Ok(Self {
            disk_path,
            tile_table: HashMap::new(),
            cache: TileCache::new(ram_budget),
            history,
            current_branch: "master".to_string(),
            tile_size,
            pending: HashMap::new(),
            // 0 is left alone: it is the ID of "no tile yet".
            next_tile_id: 1,
        })
    }

    fn tile_pos(&self, img_x: u32, img_y: u32) -> (u32, u32) {
        (img_x / self.tile_size, img_y / self.tile_size)
    }

    fn local_coord(&self, img_x: u32, img_y: u32) -> (u32, u32) {
        (img_x % self.tile_size, img_y % self.tile_size)
    }

    /// The newest committed tile at `pos` on the current branch, if any.
    ///
    /// Walks from the branch head towards the root and stops at the first node that
    /// changed this tile, so a newer tile always wins over an older one.
    fn committed_tile_id(&self, pos: (u32, u32)) -> Result<Option<TileId>, StoreError> {
        let mut idx = self
            .history
            .head(&self.current_branch)
            .ok_or(StoreError::BranchNotFound(self.current_branch.clone()))?;

        loop {
            let node = self
                .history
                .node(idx)
                .ok_or(StoreError::NodeNotFound(idx))?;
            if let Some(id) = node.changes.get(&pos) {
                return Ok(Some(*id));
            }
            match node.parent {
                Some(parent) => idx = parent,
                None => return Ok(None),
            }
        }
    }

    /// The tile to show at `pos`: an uncommitted edit if there is one, else the committed tile.
    fn current_tile_id(&self, pos: (u32, u32)) -> Result<Option<TileId>, StoreError> {
        if let Some(id) = self.pending.get(&pos) {
            return Ok(Some(*id));
        }
        self.committed_tile_id(pos)
    }

    fn new_tile_id(&mut self) -> TileId {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&self.next_tile_id.to_le_bytes());
        self.next_tile_id += 1;
        TileId(bytes)
    }

    pub fn read_pixel(&mut self, img_x: u32, img_y: u32) -> Result<[u8; 4], StoreError> {
        let pos = self.tile_pos(img_x, img_y);
        let (lx, ly) = self.local_coord(img_x, img_y);

        match self.current_tile_id(pos)? {
            Some(id) => Ok(self.load_tile(&id)?.pixel(lx, ly)),
            None => Ok([0u8; 4]),
        }
    }

    /// Change one pixel. The edit stays pending until `commit_changes`.
    ///
    /// The first edit of a tile after a commit copies it under a new ID, so older versions
    /// stay untouched. Later edits of the same tile change that copy in place.
    pub fn write_pixel(
        &mut self,
        img_x: u32,
        img_y: u32,
        color: [u8; 4],
    ) -> Result<HashMap<(u32, u32), TileId>, StoreError> {
        let pos = self.tile_pos(img_x, img_y);
        let (lx, ly) = self.local_coord(img_x, img_y);

        let id = match self.pending.get(&pos).copied() {
            Some(id) => {
                let tile = self
                    .cache
                    .get(&id)
                    .ok_or_else(|| StoreError::TileNotFound(id.to_string()))?;
                tile.set_pixel(lx, ly, color);
                id
            }
            None => {
                let new_id = self.new_tile_id();
                let mut tile = match self.committed_tile_id(pos)? {
                    Some(old_id) => self.load_tile(&old_id)?,
                    None => Tile::new(new_id, pos.0, pos.1, self.tile_size, self.tile_size),
                };
                tile.id = new_id;
                tile.set_pixel(lx, ly, color);
                self.cache.insert(tile);
                // Not on disk yet: it must stay in RAM until it is committed.
                self.cache.pin(new_id);
                self.pending.insert(pos, new_id);
                new_id
            }
        };

        Ok(HashMap::from([(pos, id)]))
    }

    pub fn commit_changes(
        &mut self,
        changes: &HashMap<(u32, u32), TileId>,
    ) -> Result<usize, StoreError> {
        for tile_id in changes.values() {
            let tile_bytes = match self.cache.map.get(tile_id) {
                Some(entry) => entry.tile.to_bytes(),
                None => return Err(StoreError::TileNotFound(tile_id.to_string())),
            };

            self.persist_tile(tile_id, &tile_bytes)?;
        }

        let new_node = self.history.commit(&self.current_branch, changes)?;

        for (&pos, &id) in changes {
            self.tile_table.insert(pos, id);
            // The tile is on disk now, so it may leave RAM again.
            if self.pending.get(&pos) == Some(&id) {
                self.pending.remove(&pos);
                self.cache.unpin(&id);
            }
        }

        // Committed tiles are on disk, so the RAM budget applies to them again.
        self.cache.shrink_to_budget();

        Ok(new_node)
    }

    fn load_tile(&mut self, id: &TileId) -> Result<Tile, StoreError> {
        if let Some(tile) = self.cache.get(id) {
            return Ok(tile.clone());
        }

        let tile_path = self.disk_path.join(format!("{}.bin", id));

        if !tile_path.exists() {
            return Err(StoreError::TileNotFound(id.to_string()));
        }

        let data = fs::read(&tile_path).map_err(|e| StoreError::IoError(e))?;

        let tile = Tile::from_bytes(&data, id)
            .map_err(|msg| StoreError::CorruptTile(format!("{} ({})", id, msg)))?;

        self.cache.insert(tile.clone());

        Ok(tile)
    }

    fn persist_tile(&self, id: &TileId, data: &[u8]) -> Result<(), StoreError> {
        let temp_path = self.disk_path.join(format!(".tmp_{}.bin", id));
        let final_path = self.disk_path.join(format!("{}.bin", id));

        let written = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&temp_path)?;
            file.write_all(data)?;
            file.flush()?;
            drop(file);
            fs::rename(&temp_path, &final_path)
        })();

        if let Err(e) = written {
            // Do not leave half-written files behind.
            let _ = fs::remove_file(&temp_path);
            return Err(StoreError::IoError(e));
        }

        Ok(())
    }

    pub fn purge(&mut self) -> Result<usize, StoreError> {
        let mut referenced = std::collections::HashSet::new();

        for branch in self.history.branches.values() {
            // From the tip, so tiles that redo can still reach are kept too.
            let mut idx = branch.tip;
            loop {
                let node = self
                    .history
                    .node(idx)
                    .ok_or(StoreError::NodeNotFound(idx))?;
                for &tile_id in node.changes.values() {
                    referenced.insert(tile_id);
                }
                match node.parent {
                    Some(parent) => idx = parent,
                    None => break,
                }
            }
        }

        // Tiles that are no longer reachable must not linger in RAM either: a stale copy would
        // hide the fact that the file is gone. Edits that are not committed yet stay.
        let pending_ids: std::collections::HashSet<TileId> =
            self.pending.values().copied().collect();
        let unreachable: Vec<TileId> = self
            .cache
            .map
            .keys()
            .filter(|id| !referenced.contains(*id) && !pending_ids.contains(*id))
            .copied()
            .collect();
        for id in &unreachable {
            self.cache.discard(id);
        }

        let mut deleted = 0;
        if self.disk_path.exists() {
            for entry in fs::read_dir(&self.disk_path)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension() == Some("bin".as_ref()) {
                    let filename = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");

                    if filename.starts_with(".tmp_") {
                        fs::remove_file(&path).ok();
                        continue;
                    }

                    if filename.len() == 32 {
                        let mut id_bytes = [0u8; 16];
                        let mut valid = true;
                        for i in 0..16 {
                            match u8::from_str_radix(&filename[i * 2..i * 2 + 2], 16) {
                                Ok(byte) => id_bytes[i] = byte,
                                Err(_) => {
                                    valid = false;
                                    break;
                                }
                            }
                        }
                        if valid {
                            let id = TileId(id_bytes);
                            if !referenced.contains(&id) {
                                fs::remove_file(&path)?;
                                deleted += 1;
                            }
                        }
                    }
                }
            }
        }

        Ok(deleted)
    }

    pub fn ram_usage(&self) -> usize {
        self.cache.used_bytes
    }

    pub fn cache_size(&self) -> usize {
        self.cache.map.len()
    }

    fn ensure_no_pending(&self) -> Result<(), StoreError> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(StoreError::UncommittedEdits)
        }
    }

    /// Throw away the edits made since the last commit.
    pub fn discard_pending(&mut self) {
        for (_, id) in self.pending.drain() {
            self.cache.discard(&id);
        }
    }

    pub fn switch_branch(&mut self, name: &str) -> Result<(), StoreError> {
        self.ensure_no_pending()?;
        if self.history.head(name).is_none() {
            return Err(StoreError::BranchNotFound(name.to_string()));
        }
        self.current_branch = name.to_string();
        Ok(())
    }

    /// Step the current branch back one commit.
    pub fn undo(&mut self) -> Result<(), StoreError> {
        self.ensure_no_pending()?;
        self.history.undo(&self.current_branch)?;
        Ok(())
    }

    /// Step the current branch forward one commit.
    pub fn redo(&mut self) -> Result<(), StoreError> {
        self.ensure_no_pending()?;
        self.history.redo(&self.current_branch)?;
        Ok(())
    }

    pub fn current_branch_name(&self) -> String {
        self.current_branch.clone()
    }

    /// All branch names, sorted.
    pub fn branch_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.history.branches.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn create_branch(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        Ok(self.history.branch(from, to)?)
    }

    pub fn delete_branch(&mut self, name: &str) -> Result<(), StoreError> {
        if name == self.current_branch {
            return Err(StoreError::HistoryError(format!(
                "cannot delete '{name}' while it is the current branch; switch to another branch first"
            )));
        }
        Ok(self.history.delete_branch(name)?)
    }
}
