// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors
// SPDX-License-Identifier: MIT

//! The store must give the same pixels as a plain full-size buffer.

use std::collections::HashMap;
use std::path::PathBuf;
use tile_undo::store::{StoreConfig, TileStore};

const SIZE: u32 = 16;
const TILE: u32 = 4;
/// 4 x 4 pixels x 4 bytes.
const TILE_BYTES: usize = 64;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A folder for one test's tiles, removed when the test ends.
struct TestDir(PathBuf);

impl TestDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tile-undo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn store(&self, ram_budget_bytes: usize) -> TileStore {
        let config = StoreConfig {
            disk_path: self.0.clone(),
            ram_budget_bytes,
        };
        TileStore::new(config, TILE).unwrap()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Paint with several writes per commit, later commits painting over earlier ones, and
/// compare every pixel with a plain buffer after each commit.
fn compare_with_a_plain_buffer(name: &str, ram_budget_bytes: usize) {
    let dir = TestDir::new(name);
    let store = dir.store(ram_budget_bytes);
    let mut expected = vec![[0u8; 4]; (SIZE * SIZE) as usize];
    let mut overwrites = 0;

    for commit in 0..8u32 {
        let mut changes = HashMap::new();
        for i in 0..12u32 {
            let x = (i * 5 + commit) % SIZE;
            let y = (i / 3 + commit) % SIZE;
            let color = [commit as u8 + 1, i as u8, 0, 255];
            changes.extend(store.write_pixel(x, y, color).unwrap());
            if expected[(y * SIZE + x) as usize] != [0u8; 4] {
                overwrites += 1;
            }
            expected[(y * SIZE + x) as usize] = color;
        }
        store.commit_changes(&changes).unwrap();

        for y in 0..SIZE {
            for x in 0..SIZE {
                assert_eq!(
                    store.read_pixel(x, y).unwrap(),
                    expected[(y * SIZE + x) as usize],
                    "pixel ({x}, {y}) after commit {commit}"
                );
            }
        }
    }

    assert!(overwrites > 0, "the workload should paint over old pixels");
}

#[test]
fn store_matches_a_plain_buffer() {
    compare_with_a_plain_buffer("buffer", 1 << 20);
}

#[test]
fn store_matches_a_plain_buffer_with_a_tiny_budget() {
    // Room for two tiles: nearly every read has to reload a tile from disk.
    compare_with_a_plain_buffer("buffer-tiny", 2 * TILE_BYTES);
}

#[test]
fn two_edits_in_one_tile_before_a_commit_are_both_kept() {
    let dir = TestDir::new("same-tile");
    let store = dir.store(1 << 20);

    let mut changes = store.write_pixel(0, 0, RED).unwrap();
    changes.extend(store.write_pixel(1, 0, GREEN).unwrap());
    store.commit_changes(&changes).unwrap();

    assert_eq!(store.read_pixel(0, 0).unwrap(), RED);
    assert_eq!(store.read_pixel(1, 0).unwrap(), GREEN);
}

#[test]
fn the_newest_commit_wins() {
    let dir = TestDir::new("newest");
    let store = dir.store(1 << 20);

    for color in [RED, GREEN, BLUE] {
        let changes = store.write_pixel(2, 3, color).unwrap();
        store.commit_changes(&changes).unwrap();
    }

    assert_eq!(store.read_pixel(2, 3).unwrap(), BLUE);
}

#[test]
fn each_commit_gets_a_new_tile_id() {
    let dir = TestDir::new("ids");
    let store = dir.store(1 << 20);

    let first = store.write_pixel(0, 0, RED).unwrap();
    store.commit_changes(&first).unwrap();
    let second = store.write_pixel(0, 0, GREEN).unwrap();

    assert_ne!(first[&(0, 0)], second[&(0, 0)]);
}

#[test]
fn different_tiles_get_different_ids() {
    let dir = TestDir::new("ids-apart");
    let store = dir.store(1 << 20);

    let a = store.write_pixel(0, 0, RED).unwrap();
    let b = store.write_pixel(TILE, 0, GREEN).unwrap();

    assert_ne!(a[&(0, 0)], b[&(1, 0)]);
}

#[test]
fn an_uncommitted_edit_can_be_read_back() {
    let dir = TestDir::new("pending-read");
    let store = dir.store(1 << 20);

    store.write_pixel(5, 5, RED).unwrap();

    assert_eq!(store.read_pixel(5, 5).unwrap(), RED);
}

#[test]
fn a_committed_tile_that_left_ram_comes_back_from_disk() {
    let dir = TestDir::new("reload");
    // Room for exactly one tile.
    let store = dir.store(TILE_BYTES);

    let a = store.write_pixel(0, 0, RED).unwrap();
    store.commit_changes(&a).unwrap();
    let b = store.write_pixel(TILE, 0, GREEN).unwrap();
    store.commit_changes(&b).unwrap();

    assert_eq!(store.read_pixel(0, 0).unwrap(), RED);
    assert_eq!(store.cache_size().unwrap(), 1);
    assert_eq!(store.ram_usage().unwrap(), TILE_BYTES);
    assert_eq!(store.read_pixel(TILE, 0).unwrap(), GREEN);
}

#[test]
fn edits_that_are_not_committed_yet_stay_in_ram_over_budget() {
    let dir = TestDir::new("pinned");
    // Room for one tile, but three tiles are edited before the commit.
    let store = dir.store(TILE_BYTES);

    let mut changes = HashMap::new();
    for (i, color) in [RED, GREEN, BLUE].into_iter().enumerate() {
        changes.extend(store.write_pixel(i as u32 * TILE, 0, color).unwrap());
    }
    assert_eq!(store.cache_size().unwrap(), 3);

    store.commit_changes(&changes).unwrap();

    // Once they are on disk, the budget applies again straight away.
    assert_eq!(store.cache_size().unwrap(), 1);
    assert_eq!(store.ram_usage().unwrap(), TILE_BYTES);

    for (i, color) in [RED, GREEN, BLUE].into_iter().enumerate() {
        assert_eq!(store.read_pixel(i as u32 * TILE, 0).unwrap(), color);
    }
}

#[test]
fn a_second_store_cannot_use_a_folder_that_is_in_use() {
    let dir = TestDir::new("folder-lock");
    let first = dir.store(1 << 20);

    let second = TileStore::new(
        StoreConfig {
            disk_path: dir.0.clone(),
            ram_budget_bytes: 1 << 20,
        },
        TILE,
    );
    assert!(second.is_err());
    assert!(second.err().unwrap().to_string().contains("already used"));

    // The first store is not disturbed, and the folder is free again once it is gone.
    let changes = first.write_pixel(0, 0, RED).unwrap();
    first.commit_changes(&changes).unwrap();
    assert_eq!(first.read_pixel(0, 0).unwrap(), RED);
    drop(first);
    assert!(TileStore::new(
        StoreConfig {
            disk_path: dir.0.clone(),
            ram_budget_bytes: 1 << 20,
        },
        TILE
    )
    .is_ok());
}
