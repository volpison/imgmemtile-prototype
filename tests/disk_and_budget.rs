// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! Tiles on disk: the RAM budget, failed writes, and damaged or missing tile files.

use std::collections::HashMap;
use std::path::PathBuf;
use tile_undo::codec::Codec;
use tile_undo::store::{StoreConfig, TileStore};
use tile_undo::tile::{Tile, TileId};

const SIZE: u32 = 256;
const TILE: u32 = 32;
/// 32 x 32 pixels x 4 bytes.
const TILE_BYTES: usize = 4096;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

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

    fn tile_file(&self, id: &TileId) -> PathBuf {
        self.0.join(format!("{id}.bin"))
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Paint some tiles and commit them one at a time, so that with a tiny budget they leave RAM.
/// Returns the tile ID of the tile at (0, 0).
fn paint_and_commit(store: &TileStore) -> TileId {
    let first = store.write_pixel(0, 0, RED).unwrap();
    store.commit_changes(&first).unwrap();
    for i in 1..4 {
        let more = store.write_pixel(i * TILE, 0, GREEN).unwrap();
        store.commit_changes(&more).unwrap();
    }
    first[&(0, 0)]
}

/// The same painting under different RAM budgets must give the same pixels.
fn paint_a_big_image(store: &TileStore) -> Vec<[u8; 4]> {
    let mut expected = vec![[0u8; 4]; (SIZE * SIZE) as usize];
    for commit in 0..6u32 {
        let mut changes = HashMap::new();
        for i in 0..400u32 {
            let x = (i * 37 + commit * 11) % SIZE;
            let y = (i * 53 + commit * 7) % SIZE;
            let color = [commit as u8 + 1, (i % 251) as u8, (x % 251) as u8, 255];
            changes.extend(store.write_pixel(x, y, color).unwrap());
            expected[(y * SIZE + x) as usize] = color;
        }
        store.commit_changes(&changes).unwrap();
    }
    expected
}

fn assert_same_pixels(store: &TileStore, expected: &[[u8; 4]], what: &str) {
    for y in 0..SIZE {
        for x in 0..SIZE {
            assert_eq!(
                store.read_pixel(x, y).unwrap(),
                expected[(y * SIZE + x) as usize],
                "{what}: pixel ({x}, {y})"
            );
        }
    }
}

#[test]
fn the_same_pixels_under_any_ram_budget() {
    // 64 tiles of 4 KiB: "no limit", 64 MiB, and a budget of only 8 tiles.
    let budgets = [
        ("unlimited", usize::MAX / 2),
        ("64mib", 64 << 20),
        ("small", 8 * TILE_BYTES),
    ];
    let mut results = Vec::new();
    for (name, budget) in budgets {
        let dir = TestDir::new(&format!("budget-{name}"));
        let store = dir.store(budget);
        let expected = paint_a_big_image(&store);
        assert_same_pixels(&store, &expected, name);
        if budget < usize::MAX / 2 {
            assert!(
                store.ram_usage().unwrap() <= budget,
                "{name}: RAM use is over the budget after commits"
            );
        }
        results.push(expected);
    }
    assert!(results.windows(2).all(|pair| pair[0] == pair[1]));
}

#[test]
fn a_failed_write_keeps_the_tile_in_ram_and_can_be_retried() {
    let dir = TestDir::new("write-fails");
    let store = dir.store(TILE_BYTES);

    let changes = store.write_pixel(0, 0, RED).unwrap();
    // A folder where the tile file should go makes the final rename fail on every system.
    let blocker = dir.tile_file(&changes[&(0, 0)]);
    std::fs::create_dir(&blocker).unwrap();

    let error = store.commit_changes(&changes).unwrap_err();
    assert!(error.to_string().contains("IO error"), "{error}");

    // The edit is still there, and no half-written file is left behind.
    assert_eq!(store.read_pixel(0, 0).unwrap(), RED);
    let leftovers: Vec<_> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".tmp_"))
        .collect();
    assert!(leftovers.is_empty(), "left behind: {leftovers:?}");

    // Once the problem is gone, the same commit works.
    std::fs::remove_dir(&blocker).unwrap();
    store.commit_changes(&changes).unwrap();
    assert_eq!(store.read_pixel(0, 0).unwrap(), RED);
    assert!(blocker.is_file());
}

#[test]
fn a_failed_commit_does_not_enter_the_history() {
    let dir = TestDir::new("write-fails-history");
    let store = dir.store(1 << 20);

    let changes = store.write_pixel(0, 0, RED).unwrap();
    let blocker = dir.tile_file(&changes[&(0, 0)]);
    std::fs::create_dir(&blocker).unwrap();
    assert!(store.commit_changes(&changes).is_err());

    // Nothing was committed, so there is nothing to undo.
    store.discard_pending().unwrap();
    assert!(store.undo().is_err());
    assert_eq!(store.read_pixel(0, 0).unwrap(), [0u8; 4]);
}

#[test]
fn a_missing_tile_file_is_reported() {
    let dir = TestDir::new("missing");
    // Room for one tile, so the first tile is only on disk.
    let store = dir.store(TILE_BYTES);
    let id = paint_and_commit(&store);

    std::fs::remove_file(dir.tile_file(&id)).unwrap();

    let error = store.read_pixel(0, 0).unwrap_err().to_string();
    assert!(error.contains("missing"), "{error}");
    assert!(error.contains(&id.to_string()), "{error}");
    // Other tiles are not disturbed.
    assert_eq!(store.read_pixel(3 * TILE, 0).unwrap(), GREEN);
}

/// Damage the tile file in some way and check the store refuses to use it.
fn damaged_tile_is_reported(name: &str, damage: impl Fn(&mut Vec<u8>)) {
    let dir = TestDir::new(name);
    let store = dir.store(TILE_BYTES);
    let id = paint_and_commit(&store);

    let path = dir.tile_file(&id);
    let mut bytes = std::fs::read(&path).unwrap();
    damage(&mut bytes);
    std::fs::write(&path, bytes).unwrap();

    let error = store.read_pixel(0, 0).unwrap_err().to_string();
    assert!(error.contains("damaged"), "{name}: {error}");
    assert!(error.contains(&id.to_string()), "{name}: {error}");
    // Again: the bad tile must not have been cached as if it were fine.
    assert!(store.read_pixel(0, 0).is_err(), "{name}: second read");
    assert_eq!(store.read_pixel(3 * TILE, 0).unwrap(), GREEN);
}

#[test]
fn a_changed_pixel_in_a_tile_file_is_reported() {
    damaged_tile_is_reported("flip-pixel", |bytes| bytes[44] ^= 0x01);
}

#[test]
fn a_changed_checksum_is_reported() {
    damaged_tile_is_reported("flip-crc", |bytes| {
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
    });
}

#[test]
fn a_cut_off_tile_file_is_reported() {
    damaged_tile_is_reported("truncated", |bytes| bytes.truncate(bytes.len() / 2));
}

#[test]
fn an_empty_tile_file_is_reported() {
    damaged_tile_is_reported("empty", |bytes| bytes.clear());
}

#[test]
fn a_tile_file_with_a_damaged_header_is_reported() {
    damaged_tile_is_reported("header", |bytes| {
        bytes[32..40].copy_from_slice(&[0xFF; 8]);
    });
}

#[test]
fn a_tile_file_with_another_tiles_id_is_reported() {
    damaged_tile_is_reported("wrong-id", |bytes| bytes[16] ^= 0x80);
}

#[test]
fn a_tile_file_of_another_size_is_reported_and_not_used() {
    let dir = TestDir::new("wrong-size");
    // Room for one tile, so the first tile is only on disk.
    let store = dir.store(TILE_BYTES);
    let id = paint_and_commit(&store);

    // A tile that is intact in itself (right ID, right checksum) but 16 x 16 instead of 32 x 32,
    // as if it came from another image.
    let other = Tile::new(id, 0, 0, TILE / 2, TILE / 2);
    std::fs::write(dir.tile_file(&id), other.to_bytes()).unwrap();

    let error = store.read_pixel(0, 0).unwrap_err().to_string();
    assert!(error.contains("damaged"), "{error}");
    assert!(error.contains("pixels"), "{error}");
    // The store is still usable afterwards.
    assert_eq!(store.read_pixel(3 * TILE, 0).unwrap(), GREEN);
}

#[test]
fn flushing_every_tile_file_gives_the_same_pixels_and_leaves_no_temporary_files() {
    let dir = TestDir::new("sync-tiles");
    let store = dir.store(8 * TILE_BYTES);
    store.set_sync_tiles(true).unwrap();
    let expected = paint_a_big_image(&store);
    assert_same_pixels(&store, &expected, "synced");

    let leftovers = std::fs::read_dir(&dir.0)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp_"))
        .count();
    assert_eq!(leftovers, 0, "temporary files were left behind");
}

/// The bytes of all tile files in a folder.
fn tile_bytes_on_disk(dir: &TestDir) -> u64 {
    std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".bin"))
        .map(|e| e.metadata().unwrap().len())
        .sum()
}

#[test]
fn compressed_tile_files_give_the_same_pixels_and_take_less_disk() {
    // A tiny budget, so the tiles are read back from the files.
    let plain_dir = TestDir::new("codec-raw");
    let plain = plain_dir.store(TILE_BYTES * 2);
    let expected = paint_a_big_image(&plain);

    let packed_dir = TestDir::new("codec-rle");
    let packed = packed_dir.store(TILE_BYTES * 2);
    packed.set_tile_codec(Codec::Rle).unwrap();
    let again = paint_a_big_image(&packed);
    assert_eq!(expected, again);

    assert_same_pixels(&packed, &expected, "compressed, read back from disk");
    assert!(
        tile_bytes_on_disk(&packed_dir) < tile_bytes_on_disk(&plain_dir) / 2,
        "{} against {}",
        tile_bytes_on_disk(&packed_dir),
        tile_bytes_on_disk(&plain_dir)
    );
}

#[test]
fn raw_and_compressed_files_can_sit_in_one_folder() {
    let dir = TestDir::new("codec-mixed");
    let store = dir.store(TILE_BYTES * 2);
    let first = store.write_pixel(0, 0, RED).unwrap();
    store.commit_changes(&first).unwrap();
    store.set_tile_codec(Codec::Rle).unwrap();
    for i in 1..5 {
        let more = store.write_pixel(i * TILE, 0, GREEN).unwrap();
        store.commit_changes(&more).unwrap();
    }
    store.set_tile_codec(Codec::Raw).unwrap();
    let last = store.write_pixel(5 * TILE, 0, GREEN).unwrap();
    store.commit_changes(&last).unwrap();
    assert_eq!(store.read_pixel(0, 0).unwrap(), RED);
    for i in 1..6 {
        assert_eq!(store.read_pixel(i * TILE, 0).unwrap(), GREEN);
    }
}
