// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! Purge: deleting a branch, then removing only the tile files nothing can reach any more.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use tile_undo::store::{StoreConfig, TileStore};
use tile_undo::tile::TileId;

const SIZE: u32 = 32;
const TILE: u32 = 8;
/// 8 x 8 pixels x 4 bytes.
const TILE_BYTES: usize = 256;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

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

    /// The IDs of all tile files in the folder.
    fn tile_files(&self) -> HashSet<String> {
        std::fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.len() == 36 && name.ends_with(".bin"))
            .map(|name| name[..32].to_string())
            .collect()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the image should look like, kept as a plain buffer.
#[derive(Clone)]
struct Canvas {
    pixels: Vec<[u8; 4]>,
}

impl Canvas {
    fn blank() -> Self {
        Self {
            pixels: vec![[0u8; 4]; (SIZE * SIZE) as usize],
        }
    }
}

/// A test "stroke": a line of round dots, committed as one step. It is not a real brush.
/// Returns the IDs of the tiles that this commit wrote.
fn stroke(
    store: &TileStore,
    canvas: &mut Canvas,
    from: (i32, i32),
    to: (i32, i32),
    color: [u8; 4],
) -> HashSet<String> {
    let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
    let mut changes = HashMap::new();
    for step in 0..=steps {
        let cx = from.0 + (to.0 - from.0) * step / steps;
        let cy = from.1 + (to.1 - from.1) * step / steps;
        for dy in -1..=1i32 {
            for dx in -1..=1i32 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= SIZE as i32 || y >= SIZE as i32 {
                    continue;
                }
                changes.extend(store.write_pixel(x as u32, y as u32, color).unwrap());
                canvas.pixels[(y as u32 * SIZE + x as u32) as usize] = color;
            }
        }
    }
    store.commit_changes(&changes).unwrap();
    changes.values().map(|id| id.to_string()).collect()
}

fn assert_shows(store: &TileStore, expected: &Canvas, what: &str) {
    for y in 0..SIZE {
        for x in 0..SIZE {
            assert_eq!(
                store.read_pixel(x, y).unwrap(),
                expected.pixels[(y * SIZE + x) as usize],
                "{what}: pixel ({x}, {y})"
            );
        }
    }
}

/// Three lines of work: `master`, `x` (two strokes, to be deleted) and `y` (one stroke).
/// Deleting `x` and purging must remove exactly the tiles that only `x` used.
fn run_purge_scenario(name: &str, ram_budget_bytes: usize) {
    let dir = TestDir::new(name);
    let store = dir.store(ram_budget_bytes);

    let mut master = Canvas::blank();
    let shared = stroke(&store, &mut master, (2, 2), (28, 4), RED);

    store.create_branch("master", "x").unwrap();
    store.switch_branch("x").unwrap();
    let mut x = master.clone();
    let mut only_x = stroke(&store, &mut x, (3, 10), (27, 12), GREEN);
    only_x.extend(stroke(&store, &mut x, (3, 3), (3, 28), BLUE));

    store.switch_branch("master").unwrap();
    let after_d = stroke(&store, &mut master, (2, 16), (28, 18), WHITE);

    store.create_branch("master", "y").unwrap();
    store.switch_branch("y").unwrap();
    let mut y = master.clone();
    let after_e = stroke(&store, &mut y, (20, 2), (20, 28), GREEN);
    store.switch_branch("master").unwrap();

    // Tiles only x wrote. Tiles that another commit wrote again have other IDs, so these
    // sets do not overlap.
    let kept: HashSet<String> = shared
        .iter()
        .chain(&after_d)
        .chain(&after_e)
        .cloned()
        .collect();
    assert!(only_x.is_disjoint(&kept));
    let before = dir.tile_files();
    assert_eq!(before, kept.union(&only_x).cloned().collect());

    store.delete_branch("x").unwrap();
    let deleted = store.purge().unwrap();

    assert_eq!(deleted, only_x.len());
    assert_eq!(dir.tile_files(), kept, "{name}: files left after purge");

    // Everything that is left is still pixel-identical.
    assert_shows(&store, &master, "master after purge");
    store.switch_branch("y").unwrap();
    assert_shows(&store, &y, "y after purge");
    store.switch_branch("master").unwrap();
    assert_shows(&store, &master, "master again");

    // Nothing more to remove, and a second purge changes nothing.
    assert_eq!(store.purge().unwrap(), 0);
    assert_eq!(dir.tile_files(), kept);
}

#[test]
fn purge_removes_only_what_the_deleted_branch_used() {
    run_purge_scenario("purge-branch", 1 << 20);
}

#[test]
fn purge_removes_only_what_the_deleted_branch_used_with_a_tiny_budget() {
    // Tiles come back from disk, so a tile that purge wrongly deleted would be noticed.
    run_purge_scenario("purge-branch-tiny", 2 * TILE_BYTES);
}

#[test]
fn nothing_is_removed_while_every_branch_exists() {
    let dir = TestDir::new("purge-nothing");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();
    stroke(&store, &mut canvas, (2, 2), (28, 4), RED);
    store.create_branch("master", "other").unwrap();
    store.switch_branch("other").unwrap();
    stroke(&store, &mut canvas, (3, 10), (27, 12), GREEN);

    let before = dir.tile_files();
    assert_eq!(store.purge().unwrap(), 0);
    assert_eq!(dir.tile_files(), before);
}

#[test]
fn purge_also_drops_the_removed_tiles_from_ram() {
    let dir = TestDir::new("purge-ram");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();
    stroke(&store, &mut canvas, (2, 2), (28, 4), RED);
    store.create_branch("master", "x").unwrap();
    store.switch_branch("x").unwrap();
    let only_x = stroke(&store, &mut canvas, (3, 10), (27, 12), GREEN);
    store.switch_branch("master").unwrap();
    store.delete_branch("x").unwrap();

    let cached = store.cache_size().unwrap();
    assert_eq!(store.purge().unwrap(), only_x.len());
    assert_eq!(store.cache_size().unwrap(), cached - only_x.len());
}

#[test]
fn purge_leaves_other_files_alone_and_removes_leftover_temporary_files() {
    let dir = TestDir::new("purge-other-files");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();
    stroke(&store, &mut canvas, (2, 2), (28, 4), RED);

    let notes = dir.0.join("notes.txt");
    let short = dir.0.join("short.bin");
    let not_hex = dir.0.join(format!("{}.bin", "z".repeat(32)));
    let temporary = dir.0.join(format!(".tmp_{}.bin", "0".repeat(32)));
    for path in [&notes, &short, &not_hex, &temporary] {
        std::fs::write(path, b"x").unwrap();
    }

    assert_eq!(store.purge().unwrap(), 0);

    assert!(notes.exists() && short.exists() && not_hex.exists());
    assert!(!temporary.exists(), "a leftover temporary file is removed");
    assert!(dir.0.join(".lock").exists(), "the folder lock stays");
}

#[test]
fn purge_does_not_touch_edits_that_are_not_committed_yet() {
    let dir = TestDir::new("purge-pending");
    let store = dir.store(2 * TILE_BYTES);
    let mut canvas = Canvas::blank();
    stroke(&store, &mut canvas, (2, 2), (28, 4), RED);

    let changes = store.write_pixel(20, 20, GREEN).unwrap();
    assert_eq!(store.purge().unwrap(), 0);
    assert_eq!(store.read_pixel(20, 20).unwrap(), GREEN);

    store.commit_changes(&changes).unwrap();
    assert_eq!(store.read_pixel(20, 20).unwrap(), GREEN);
    assert!(dir.tile_file(&changes[&(2, 2)]).is_file());
}
