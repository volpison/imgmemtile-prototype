// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use crate::tile::{Tile, TileId};
use std::collections::HashMap;

pub struct CachedTile {
    pub tile: Tile,
    bytes: usize,
    order: u64,
}

pub struct TileCache {
    pub map: HashMap<TileId, CachedTile>,
    pub used_bytes: usize,
    max_bytes: usize,
    next_order: u64,
}

impl TileCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            used_bytes: 0,
            max_bytes,
            next_order: 0,
        }
    }

    pub fn insert(&mut self, tile: Tile) -> TileId {
        let bytes = tile.size_bytes();
        let id = tile.id;
        let order = self.next_order;
        self.next_order += 1;

        while self.used_bytes + bytes > self.max_bytes && !self.map.is_empty() {
            let lru_id = self
                .map
                .iter()
                .min_by_key(|(_, entry)| entry.order)
                .map(|(id, _)| *id)
                .unwrap();
            self.evict(lru_id);
        }

        self.map.insert(id, CachedTile { tile, bytes, order });
        self.used_bytes += bytes;

        id
    }

    fn evict(&mut self, id: TileId) {
        if let Some(entry) = self.map.remove(&id) {
            self.used_bytes -= entry.bytes;
        }
    }

    pub fn get(&mut self, id: &TileId) -> Option<&mut Tile> {
        if let Some(entry) = self.map.get_mut(id) {
            entry.order = self.next_order;
            self.next_order += 1;
            Some(&mut entry.tile)
        } else {
            None
        }
    }
}
