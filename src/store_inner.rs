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

/// Internal state — behind a Mutex in TileStore.
pub struct StoreInner {
    disk_path: PathBuf,
    tile_table: HashMap<(u32, u32), TileId>,
    cache: TileCache,
    pub history: HistoryTree,
    current_branch: String,
    tile_size: u32,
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

        let mut history = HistoryTree::new();
        history.init_master();

        Ok(Self {
            disk_path,
            tile_table: HashMap::new(),
            cache: TileCache::new(ram_budget),
            history,
            current_branch: "master".to_string(),
            tile_size,
        })
    }

    fn tile_pos(&self, img_x: u32, img_y: u32) -> (u32, u32) {
        (img_x / self.tile_size, img_y / self.tile_size)
    }

    fn local_coord(&self, img_x: u32, img_y: u32) -> (u32, u32) {
        (img_x % self.tile_size, img_y % self.tile_size)
    }

    pub fn read_pixel(&mut self, img_x: u32, img_y: u32) -> Result<[u8; 4], StoreError> {
        let (tx, ty) = self.tile_pos(img_x, img_y);
        let (lx, ly) = self.local_coord(img_x, img_y);

        let head = self
            .history
            .head(&self.current_branch)
            .ok_or(StoreError::BranchNotFound(self.current_branch.clone()))?;

        let mut color = [0u8; 4];
        let mut idx = head;
        loop {
            // Collect tile_id BEFORE dropping the borrow on self.history.
            let tile_id = self
                .history
                .node(idx)
                .ok_or(StoreError::NodeNotFound(idx))?
                .changes
                .get(&(tx, ty))
                .copied();

            if let Some(tile_id) = tile_id {
                let tile = self.load_tile(&tile_id)?;
                color = tile.pixel(lx, ly);
            }

            let parent = self
                .history
                .node(idx)
                .ok_or(StoreError::NodeNotFound(idx))?
                .parent;

            match parent {
                Some(parent) => idx = parent,
                None => break,
            }
        }

        Ok(color)
    }

    pub fn write_pixel(
        &mut self,
        img_x: u32,
        img_y: u32,
        color: [u8; 4],
    ) -> Result<HashMap<(u32, u32), TileId>, StoreError> {
        let (tx, ty) = self.tile_pos(img_x, img_y);
        let (lx, ly) = self.local_coord(img_x, img_y);

        let mut tile = self.load_tile_for_position(tx, ty)?;

        tile.set_pixel(lx, ly, color);
        let _new_id = self.compute_tile_id(&tile);

        let id = self.cache.insert(tile);

        let mut map = HashMap::new();
        map.insert((tx, ty), id);
        Ok(map)
    }

    fn load_tile_for_position(&mut self, tx: u32, ty: u32) -> Result<Tile, StoreError> {
        let head = self
            .history
            .head(&self.current_branch)
            .ok_or(StoreError::BranchNotFound(self.current_branch.clone()))?;

        let mut tile_id: Option<TileId> = None;
        let mut idx = head;

        loop {
            let node = self
                .history
                .node(idx)
                .ok_or(StoreError::NodeNotFound(idx))?;

            if let Some(id) = node.changes.get(&(tx, ty)) {
                tile_id = Some(*id);
            }

            let parent = node.parent;

            match parent {
                Some(parent) => idx = parent,
                None => break,
            }
        }

        if let Some(id) = tile_id {
            self.load_tile(&id)
        } else {
            Ok(Tile::new(
                TileId([0u8; 16]),
                tx,
                ty,
                self.tile_size,
                self.tile_size,
            ))
        }
    }

    pub fn commit_changes(
        &mut self,
        changes: &HashMap<(u32, u32), TileId>,
    ) -> Result<usize, StoreError> {
        for (_pos, tile_id) in changes.iter() {
            let tile_bytes = {
                if let Some(entry) = self.cache.map.get(&tile_id) {
                    entry.tile.to_bytes()
                } else {
                    return Err(StoreError::TileNotFound(tile_id.to_string()));
                }
            };

            self.persist_tile(&tile_id, &tile_bytes)?;
        }

        let head = self
            .history
            .head(&self.current_branch)
            .ok_or(StoreError::BranchNotFound(self.current_branch.clone()))?;

        let new_node = self.history.commit(head, changes);

        for (&pos, &id) in changes {
            self.tile_table.insert(pos, id);
        }

        self.history.switch(&self.current_branch, new_node)?;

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

        let tile = Tile::from_bytes(&data, id).map_err(|msg| StoreError::CorruptTile(msg))?;

        self.cache.insert(tile.clone());

        Ok(tile)
    }

    fn persist_tile(&self, id: &TileId, data: &[u8]) -> Result<(), StoreError> {
        let temp_path = self.disk_path.join(format!(".tmp_{}.bin", id));
        let final_path = self.disk_path.join(format!("{}.bin", id));

        {
            let mut file = fs::File::create(&temp_path).map_err(|e| StoreError::IoError(e))?;
            file.write_all(data).map_err(|e| StoreError::IoError(e))?;
            file.flush().map_err(|e| StoreError::IoError(e))?;
        }

        fs::rename(&temp_path, &final_path).map_err(|e| StoreError::IoError(e))?;

        Ok(())
    }

    fn compute_tile_id(&self, tile: &Tile) -> TileId {
        let mut hash = crc32fast::hash(&tile.data);
        hash ^= (tile.x as u32).wrapping_mul(0x9e3779b9);
        hash ^= (tile.y as u32).wrapping_mul(0x9e3779b9);

        let mut id_bytes = [0u8; 16];
        id_bytes[0..4].copy_from_slice(&hash.to_le_bytes());
        id_bytes[4..12].copy_from_slice(&tile.data[0..8]);
        TileId(id_bytes)
    }

    pub fn purge(&mut self) -> Result<usize, StoreError> {
        let mut referenced = std::collections::HashSet::new();

        for branch in self.history.branches.values() {
            let mut idx = branch.node;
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

    pub fn switch_branch(&mut self, name: &str) -> Result<(), StoreError> {
        if self.history.head(name).is_none() {
            return Err(StoreError::BranchNotFound(name.to_string()));
        }
        self.current_branch = name.to_string();
        Ok(())
    }
}
