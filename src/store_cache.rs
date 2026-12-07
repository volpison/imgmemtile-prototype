// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use crate::tile::{Tile, TileId};
use std::collections::{HashMap, HashSet};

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
    /// Tiles that must not leave RAM (edited, not yet on disk).
    pinned: HashSet<TileId>,
}

impl TileCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            used_bytes: 0,
            max_bytes,
            next_order: 0,
            pinned: HashSet::new(),
        }
    }

    /// Put a tile in the cache, making room by dropping the least recently used tiles.
    ///
    /// Pinned tiles are never dropped. If only pinned tiles are left, the cache goes over
    /// its budget instead of losing an unsaved edit.
    pub fn insert(&mut self, tile: Tile) -> TileId {
        let bytes = tile.size_bytes();
        let id = tile.id;
        // Replacing a tile must not count it twice. Its pin is set aside while it is out of
        // the map, so "every pinned tile is in the map" stays true, and put back after.
        let was_pinned = self.pinned.remove(&id);
        self.evict(id);
        let order = self.next_order;
        self.next_order += 1;

        self.make_room(bytes);

        self.map.insert(id, CachedTile { tile, bytes, order });
        self.used_bytes += bytes;
        if was_pinned {
            self.pinned.insert(id);
        }

        id
    }

    /// Drop least recently used tiles until `extra` more bytes fit in the budget.
    fn make_room(&mut self, extra: usize) {
        while self.used_bytes + extra > self.max_bytes {
            // Every pinned tile is in the map, so if they are all pinned nothing can go.
            // Checking this first avoids scanning the whole map for nothing.
            if self.map.len() <= self.pinned.len() {
                break;
            }
            let lru = self
                .map
                .iter()
                .filter(|(id, _)| !self.pinned.contains(id))
                .min_by_key(|(_, entry)| entry.order)
                .map(|(id, _)| *id);
            match lru {
                Some(lru_id) => self.evict(lru_id),
                None => break,
            }
        }
    }

    /// Bring RAM use back within the budget by dropping unpinned tiles, least recently used
    /// first. Pinned tiles stay, so the cache can remain over budget.
    ///
    /// The candidates are sorted once, so a big batch costs n log n, not n squared.
    pub fn shrink_to_budget(&mut self) {
        if self.used_bytes <= self.max_bytes {
            return;
        }
        let mut candidates: Vec<(u64, TileId)> = self
            .map
            .iter()
            .filter(|(id, _)| !self.pinned.contains(id))
            .map(|(id, entry)| (entry.order, *id))
            .collect();
        candidates.sort_unstable_by_key(|(order, _)| *order);
        for (_, id) in candidates {
            if self.used_bytes <= self.max_bytes {
                break;
            }
            self.evict(id);
        }
    }

    /// Keep this tile in RAM until it is unpinned.
    pub fn pin(&mut self, id: TileId) {
        self.pinned.insert(id);
    }

    /// Let this tile be dropped again when room is needed.
    pub fn unpin(&mut self, id: &TileId) {
        self.pinned.remove(id);
    }

    /// Remove a tile from RAM for good, pinned or not. Only for edits that are being thrown away.
    pub fn discard(&mut self, id: &TileId) {
        self.pinned.remove(id);
        self.evict(*id);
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

#[cfg(test)]
mod tests {
    use super::*;

    // 4 x 4 pixels x 4 bytes = 64 bytes per tile.
    fn tile(n: u8) -> Tile {
        Tile::new(TileId([n; 16]), 0, 0, 4, 4)
    }

    #[test]
    fn inserting_the_same_id_again_does_not_count_it_twice() {
        let mut cache = TileCache::new(1000);
        cache.insert(tile(1));
        cache.insert(tile(1));
        assert_eq!(cache.used_bytes, 64);
        assert_eq!(cache.map.len(), 1);
    }

    #[test]
    fn the_least_recently_used_tile_goes_first() {
        let mut cache = TileCache::new(128);
        cache.insert(tile(1));
        cache.insert(tile(2));
        cache.get(&TileId([1; 16]));
        cache.insert(tile(3));
        assert!(cache.map.contains_key(&TileId([1; 16])));
        assert!(!cache.map.contains_key(&TileId([2; 16])));
        assert!(cache.map.contains_key(&TileId([3; 16])));
    }

    #[test]
    fn a_pinned_tile_is_not_dropped() {
        let mut cache = TileCache::new(128);
        cache.insert(tile(1));
        cache.pin(TileId([1; 16]));
        cache.insert(tile(2));
        cache.insert(tile(3));
        assert!(cache.map.contains_key(&TileId([1; 16])));
        assert!(!cache.map.contains_key(&TileId([2; 16])));
        assert_eq!(cache.used_bytes, 128);
    }

    #[test]
    fn only_pinned_tiles_left_means_going_over_budget() {
        let mut cache = TileCache::new(64);
        for n in 1..=3 {
            cache.insert(tile(n));
            cache.pin(TileId([n; 16]));
        }
        assert_eq!(cache.map.len(), 3);
        assert_eq!(cache.used_bytes, 192);
    }

    #[test]
    fn shrinking_drops_unpinned_tiles_until_within_budget() {
        let mut cache = TileCache::new(64);
        for n in 1..=3 {
            cache.insert(tile(n));
            cache.pin(TileId([n; 16]));
        }
        for n in 1..=3 {
            cache.unpin(&TileId([n; 16]));
        }
        cache.shrink_to_budget();
        assert_eq!(cache.used_bytes, 64);
        assert!(cache.map.contains_key(&TileId([3; 16])));
    }

    #[test]
    fn shrinking_keeps_pinned_tiles() {
        let mut cache = TileCache::new(64);
        cache.insert(tile(1));
        cache.pin(TileId([1; 16]));
        cache.insert(tile(2));
        cache.pin(TileId([2; 16]));
        cache.shrink_to_budget();
        assert_eq!(cache.map.len(), 2);
    }

    #[test]
    fn replacing_a_pinned_tile_keeps_it_pinned_and_still_makes_room() {
        let mut cache = TileCache::new(64);
        cache.insert(tile(1));
        cache.pin(TileId([1; 16]));
        cache.insert(tile(2));
        cache.insert(tile(1));
        assert!(!cache.map.contains_key(&TileId([2; 16])));
        assert_eq!(cache.used_bytes, 64);
        // Still pinned: another insert cannot push it out.
        cache.insert(tile(3));
        assert!(cache.map.contains_key(&TileId([1; 16])));
    }

    #[test]
    fn shrinking_a_big_batch_keeps_the_most_recent_tiles() {
        // 20,000 tiles of 64 bytes into a 64 KiB budget (1,024 tiles).
        let mut cache = TileCache::new(64 * 1024);
        let id = |n: u32| {
            let mut bytes = [0u8; 16];
            bytes[..4].copy_from_slice(&n.to_le_bytes());
            TileId(bytes)
        };
        for n in 0..20_000u32 {
            cache.insert(Tile::new(id(n), 0, 0, 4, 4));
            cache.pin(id(n));
        }
        for n in 0..20_000u32 {
            cache.unpin(&id(n));
        }
        cache.shrink_to_budget();
        assert_eq!(cache.used_bytes, 64 * 1024);
        assert!(cache.map.contains_key(&id(19_999)));
        assert!(!cache.map.contains_key(&id(0)));
    }

    #[test]
    fn a_discarded_tile_is_gone_even_if_pinned() {
        let mut cache = TileCache::new(1000);
        cache.insert(tile(1));
        cache.pin(TileId([1; 16]));
        cache.discard(&TileId([1; 16]));
        assert!(cache.map.is_empty());
        assert_eq!(cache.used_bytes, 0);
        // The pin went with it, so the all-pinned shortcut stays right.
        cache.insert(tile(2));
        cache.insert(tile(3));
        assert_eq!(cache.map.len(), 2);
    }

    #[test]
    fn an_unpinned_tile_can_be_dropped_again() {
        let mut cache = TileCache::new(64);
        cache.insert(tile(1));
        cache.pin(TileId([1; 16]));
        cache.unpin(&TileId([1; 16]));
        cache.insert(tile(2));
        assert!(!cache.map.contains_key(&TileId([1; 16])));
    }
}
