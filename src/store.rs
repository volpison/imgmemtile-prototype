use crate::error::StoreError;
use crate::history::HistoryTree;
use crate::tile::{Tile, TileId};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct StoreConfig {
    pub disk_path: PathBuf,
    pub ram_budget_bytes: usize,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            disk_path: PathBuf::from("/tmp/tile-undo"),
            ram_budget_bytes: 64 * 1024 * 1024,
        }
    }
}

struct CachedTile {
    tile: Tile,
    bytes: usize,
}

struct TileCache {
    map: HashMap<(u32, u32), CachedTile>,
    used_bytes: usize,
    max_bytes: usize,
}

impl TileCache {
    fn new(max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            used_bytes: 0,
            max_bytes,
        }
    }

    fn insert(&mut self, x: u32, y: u32, tile: Tile) {
        let bytes = tile.size_bytes();
        while self.used_bytes + bytes > self.max_bytes && !self.map.is_empty() {
            let lru_key = self.map.keys().min().copied().unwrap();
            self.evict(lru_key);
        }
        self.map.insert((x, y), CachedTile { tile, bytes });
        self.used_bytes += bytes;
    }

    fn evict(&mut self, key: (u32, u32)) {
        if let Some(entry) = self.map.remove(&key) {
            self.used_bytes -= entry.bytes;
        }
    }

    fn get(&self, x: u32, y: u32) -> Option<&Tile> {
        self.map.get(&(x, y)).map(|e| &e.tile)
    }

    fn contains(&self, x: u32, y: u32) -> bool {
        self.map.contains_key(&(x, y))
    }
}

pub struct TileStore {
    disk_path: PathBuf,
    tile_table: HashMap<(u32, u32), TileId>,
    cache: Mutex<TileCache>,
    pub history: HistoryTree,
    current_branch: String,
}

impl TileStore {
    pub fn new(config: StoreConfig) -> Result<Self, StoreError> {
        let disk_path = config.disk_path;
        let ram_budget = config.ram_budget_bytes;

        fs::create_dir_all(&disk_path)?;

        let mut history = HistoryTree::new();
        history.init_master();

        Ok(Self {
            disk_path,
            tile_table: HashMap::new(),
            cache: Mutex::new(TileCache::new(ram_budget)),
            history,
            current_branch: "master".to_string(),
        })
    }

    fn tile_pos(&self, img_x: u32, img_y: u32, tile_size: u32) -> (u32, u32) {
        (img_x / tile_size, img_y / tile_size)
    }

    fn local_coord(&self, img_x: u32, img_y: u32, tile_size: u32) -> (u32, u32) {
        (img_x % tile_size, img_y % tile_size)
    }

    pub fn read_pixel(
        &self,
        img_x: u32,
        img_y: u32,
        tile_size: u32,
    ) -> Result<[u8; 4], StoreError> {
        let (tx, ty) = self.tile_pos(img_x, img_y, tile_size);
        let (lx, ly) = self.local_coord(img_x, img_y, tile_size);

        let head = self.history.head(&self.current_branch)
            .ok_or(StoreError::BranchNotFound(
                self.current_branch.clone(),
            ))?;

        let mut color = [0u8; 4];
        let mut idx = head;
        loop {
            let node = self.history.node(idx)
                .ok_or(StoreError::NodeNotFound(idx))?;

            if let Some(tile_id) = node.changes.get(&(tx, ty)) {
                let tile = self.load_tile(tile_id, tx, ty, tile_size)?;
                color = tile.pixel(lx, ly);
            }

            match node.parent {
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
        tile_size: u32,
    ) -> Result<HashMap<(u32, u32), TileId>, StoreError> {
        let (tx, ty) = self.tile_pos(img_x, img_y, tile_size);
        let (lx, ly) = self.local_coord(img_x, img_y, tile_size);

        let mut tile = match self.history.head(&self.current_branch) {
            Some(_head) => {
                let tile_id = self.tile_table.get(&(tx, ty)).copied();
                if let Some(id) = tile_id {
                    self.load_tile(&id, tx, ty, tile_size)?
                } else {
                    Tile::new(
                        TileId([0u8; 16]), tx, ty, tile_size, tile_size,
                    )
                }
            }
            None => {
                return Err(StoreError::BranchNotFound(
                    self.current_branch.clone(),
                ))
            }
        };

        tile.set_pixel(lx, ly, color);
        let new_id = self.compute_tile_id(&tile);

        {
            let mut cache = self.cache.lock()
                .map_err(|e| StoreError::CacheError(e.to_string()))?;
            cache.insert(tx, ty, tile);
        }

        let mut map = HashMap::new();
        map.insert((tx, ty), new_id);
        Ok(map)
    }

    pub fn commit_changes(
        &mut self,
        changes: &HashMap<(u32, u32), TileId>,
    ) -> Result<(), StoreError> {
        let head = self.history.head(&self.current_branch)
            .ok_or(StoreError::BranchNotFound(
                self.current_branch.clone(),
            ))?;

        let new_node = self.history.commit(head, changes);

        for (&pos, &id) in changes {
            self.tile_table.insert(pos, id);
        }

        self.history.switch(&self.current_branch, new_node)?;

        Ok(())
    }

    fn load_tile(
        &self,
        id: &TileId,
        tx: u32,
        ty: u32,
        tile_size: u32,
    ) -> Result<Tile, StoreError> {
        {
            let cache = self.cache.lock()
                .map_err(|e| StoreError::CacheError(e.to_string()))?;

            for entry in cache.map.values() {
                if entry.tile.id == *id {
                    return Ok(entry.tile.clone());
                }
            }
        }

        let tile_path = self.disk_path.join(format!("{}.bin", id));

        if !tile_path.exists() {
            return Err(StoreError::TileNotFound(id.to_string()));
        }

        let data = fs::read(&tile_path).map_err(|e| StoreError::IoError(e))?;

        if data.len() < 16 {
            return Err(StoreError::CorruptTile(id.to_string()));
        }

        let mut id_bytes = [0u8; 16];
        id_bytes.copy_from_slice(&data[..16]);
        if id_bytes != id.0 {
            return Err(StoreError::CorruptTile(id.to_string()));
        }

        let tile_data = data[16..].to_vec();
        let expected_len = (tile_size * tile_size * 4) as usize;
        if tile_data.len() != expected_len {
            return Err(StoreError::CorruptTile(id.to_string()));
        }

        let tile = Tile {
            id: *id,
            x: tx,
            y: ty,
            width: tile_size,
            height: tile_size,
            data: tile_data,
        };

        {
            let mut cache = self.cache.lock()
                .map_err(|e| StoreError::CacheError(e.to_string()))?;
            cache.insert(tx, ty, tile.clone());
        }

        Ok(tile)
    }

    fn compute_tile_id(&self, tile: &Tile) -> TileId {
        let mut id_bytes = [0u8; 16];
        id_bytes.copy_from_slice(&tile.data[..16]);
        TileId(id_bytes)
    }

    pub fn purge(&mut self) -> Result<usize, StoreError> {
        let mut referenced = std::collections::HashSet::new();

        for branch in self.history.branches.values() {
            let mut idx = branch.node;
            loop {
                let node = self.history.node(idx)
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

        for &tile_id in self.tile_table.values() {
            referenced.insert(tile_id);
        }

        let mut deleted = 0;
        if self.disk_path.exists() {
            for entry in fs::read_dir(&self.disk_path)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension() == Some("bin".as_ref()) {
                    let filename = path.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("");

                    if filename.len() == 32 {
                        let mut id_bytes = [0u8; 16];
                        let mut valid = true;
                        for i in 0..16 {
                            if u8::from_str_radix(
                                &filename[i * 2..i * 2 + 2], 16,
                            ).is_err() {
                                valid = false;
                                break;
                            }
                            id_bytes[i] = u8::from_str_radix(
                                &filename[i * 2..i * 2 + 2], 16,
                            ).unwrap_or(0);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn create_store() {
        let config = StoreConfig {
            disk_path: PathBuf::from("/tmp/tile-undo-test"),
            ram_budget_bytes: 64 * 1024 * 1024,
        };
        let store = TileStore::new(config);
        assert!(store.is_ok());
    }
}