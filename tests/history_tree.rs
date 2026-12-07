// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors
// SPDX-License-Identifier: MIT

//! Undo, redo and branches, checked against plain pixel buffers.

use std::collections::HashMap;
use std::path::PathBuf;
use tile_undo::store::{StoreConfig, TileStore};

const SIZE: u32 = 32;
const TILE: u32 = 8;
/// 8 x 8 pixels x 4 bytes.
const TILE_BYTES: usize = 256;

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

/// A test "stroke": round dots along a line, committed as one step. It is not a real brush.
fn stroke(
    store: &TileStore,
    canvas: &mut Canvas,
    from: (i32, i32),
    to: (i32, i32),
    radius: i32,
    color: [u8; 4],
) {
    let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
    let mut changes = HashMap::new();
    for step in 0..=steps {
        let cx = from.0 + (to.0 - from.0) * step / steps;
        let cy = from.1 + (to.1 - from.1) * step / steps;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let (x, y) = (cx + dx, cy + dy);
                if dx * dx + dy * dy > radius * radius
                    || x < 0
                    || y < 0
                    || x >= SIZE as i32
                    || y >= SIZE as i32
                {
                    continue;
                }
                changes.extend(store.write_pixel(x as u32, y as u32, color).unwrap());
                canvas.pixels[(y as u32 * SIZE + x as u32) as usize] = color;
            }
        }
    }
    store.commit_changes(&changes).unwrap();
}

fn stroke_a(store: &TileStore, canvas: &mut Canvas) {
    stroke(store, canvas, (2, 2), (20, 6), 1, RED);
}

fn stroke_b(store: &TileStore, canvas: &mut Canvas) {
    stroke(store, canvas, (4, 20), (28, 24), 2, GREEN);
}

fn stroke_c(store: &TileStore, canvas: &mut Canvas) {
    stroke(store, canvas, (10, 10), (10, 28), 2, BLUE);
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

#[test]
fn undo_and_redo_step_through_strokes() {
    let dir = TestDir::new("undo-redo");
    let store = dir.store(1 << 20);

    let blank = Canvas::blank();
    let mut canvas = Canvas::blank();
    stroke_a(&store, &mut canvas);
    let after_a = canvas.clone();
    stroke_b(&store, &mut canvas);
    let after_b = canvas;

    assert_shows(&store, &after_b, "after both strokes");
    store.undo().unwrap();
    assert_shows(&store, &after_a, "undo once");
    store.undo().unwrap();
    assert_shows(&store, &blank, "undo twice");
    assert!(store.undo().is_err());

    store.redo().unwrap();
    assert_shows(&store, &after_a, "redo once");
    store.redo().unwrap();
    assert_shows(&store, &after_b, "redo twice");
    assert!(store.redo().is_err());
}

/// Stroke A, stroke B, undo, stroke C: the undone stroke B must live on, and every branch
/// must show the same pixels however often we switch back and forth.
fn branches_keep_their_pixels(name: &str, ram_budget_bytes: usize) {
    let dir = TestDir::new(name);
    let store = dir.store(ram_budget_bytes);

    let mut canvas = Canvas::blank();
    stroke_a(&store, &mut canvas);
    let after_a = canvas.clone();
    stroke_b(&store, &mut canvas);
    let after_ab = canvas;

    store.undo().unwrap();
    let mut after_ac = after_a.clone();
    stroke_c(&store, &mut after_ac);

    assert_eq!(store.current_branch().unwrap(), "master");
    assert_eq!(store.branch_names().unwrap(), ["master", "master-undone"]);
    assert_shows(&store, &after_ac, "master after the new stroke");

    for round in 0..3 {
        store.switch_branch("master-undone").unwrap();
        assert_shows(&store, &after_ab, &format!("undone branch, round {round}"));
        store.switch_branch("master").unwrap();
        assert_shows(&store, &after_ac, &format!("master, round {round}"));
    }

    // The kept branch can be undone and redone like any other.
    store.switch_branch("master-undone").unwrap();
    store.undo().unwrap();
    assert_shows(&store, &after_a, "undone branch, undo");
    store.redo().unwrap();
    assert_shows(&store, &after_ab, "undone branch, redo");
}

#[test]
fn editing_after_an_undo_keeps_the_old_strokes_on_a_branch() {
    branches_keep_their_pixels("branches", 1 << 20);
}

#[test]
fn branches_keep_their_pixels_with_a_tiny_budget() {
    // Room for two tiles: switching branches reloads tiles from disk all the time.
    branches_keep_their_pixels("branches-tiny", 2 * TILE_BYTES);
}

#[test]
fn every_undone_stroke_gets_its_own_branch() {
    let dir = TestDir::new("many-undone");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();

    stroke_a(&store, &mut canvas);
    store.undo().unwrap();
    let mut second = Canvas::blank();
    stroke_b(&store, &mut second);
    store.undo().unwrap();
    let mut third = Canvas::blank();
    stroke_c(&store, &mut third);

    assert_eq!(
        store.branch_names().unwrap(),
        ["master", "master-undone", "master-undone-2"]
    );
    store.switch_branch("master-undone").unwrap();
    assert_shows(&store, &canvas, "first undone stroke");
    store.switch_branch("master-undone-2").unwrap();
    assert_shows(&store, &second, "second undone stroke");
    store.switch_branch("master").unwrap();
    assert_shows(&store, &third, "master");
}

#[test]
fn a_branch_made_by_hand_already_keeps_the_old_work() {
    let dir = TestDir::new("by-hand");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();

    stroke_a(&store, &mut canvas);
    store.create_branch("master", "keep").unwrap();
    store.undo().unwrap();
    let mut other = Canvas::blank();
    stroke_b(&store, &mut other);

    assert_eq!(store.branch_names().unwrap(), ["keep", "master"]);
    store.switch_branch("keep").unwrap();
    assert_shows(&store, &canvas, "the hand-made branch");
}

#[test]
fn undo_redo_and_switching_refuse_uncommitted_edits_until_they_are_discarded() {
    let dir = TestDir::new("pending");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();
    stroke_a(&store, &mut canvas);
    let after_a = canvas.clone();
    stroke_b(&store, &mut canvas);
    let after_ab = canvas;
    store.create_branch("master", "other").unwrap();
    // One step back, so that both undo and redo have somewhere to go.
    store.undo().unwrap();

    // Paint over a pixel of the committed stroke without committing.
    let (x, y) = (2, 2);
    assert_eq!(store.read_pixel(x, y).unwrap(), RED);
    store.write_pixel(x, y, GREEN).unwrap();
    assert_eq!(store.read_pixel(x, y).unwrap(), GREEN);

    let message = store.switch_branch("other").unwrap_err().to_string();
    assert!(message.contains("not committed"), "{message}");
    let message = store.undo().unwrap_err().to_string();
    assert!(message.contains("not committed"), "{message}");
    let message = store.redo().unwrap_err().to_string();
    assert!(message.contains("not committed"), "{message}");

    store.discard_pending().unwrap();
    assert_eq!(store.read_pixel(x, y).unwrap(), RED);
    assert_shows(&store, &after_a, "after discarding");

    // Now the same calls work.
    store.redo().unwrap();
    assert_shows(&store, &after_ab, "redo after discarding");
    store.undo().unwrap();
    store.switch_branch("other").unwrap();
    store.switch_branch("master").unwrap();
}

#[test]
fn the_current_branch_cannot_be_deleted() {
    let dir = TestDir::new("delete-current");
    let store = dir.store(1 << 20);

    store.create_branch("master", "other").unwrap();
    store.switch_branch("other").unwrap();

    let message = store.delete_branch("other").unwrap_err().to_string();
    assert!(message.contains("current branch"), "{message}");
    assert!(store.delete_branch("master").is_err());

    store.switch_branch("master").unwrap();
    store.delete_branch("other").unwrap();
    assert_eq!(store.branch_names().unwrap(), ["master"]);
}

fn purge_keeps_what_is_needed(name: &str, ram_budget_bytes: usize) {
    let dir = TestDir::new(name);
    let store = dir.store(ram_budget_bytes);

    let mut canvas = Canvas::blank();
    stroke_a(&store, &mut canvas);
    let after_a = canvas.clone();
    stroke_b(&store, &mut canvas);
    let after_ab = canvas;

    // Redo still needs the undone stroke.
    store.undo().unwrap();
    store.purge().unwrap();
    store.redo().unwrap();
    assert_shows(&store, &after_ab, "redo after purge");

    // Undo then edit: the kept branch needs it.
    store.undo().unwrap();
    let mut after_ac = after_a;
    stroke_c(&store, &mut after_ac);
    store.purge().unwrap();
    store.switch_branch("master-undone").unwrap();
    assert_shows(&store, &after_ab, "kept branch after purge");

    // Deleting the branch frees what only it used, and nothing else.
    store.switch_branch("master").unwrap();
    store.delete_branch("master-undone").unwrap();
    assert!(store.purge().unwrap() > 0);
    assert_shows(&store, &after_ac, "master after the branch was deleted");
}

#[test]
fn purge_keeps_everything_that_undo_redo_and_branches_still_need() {
    purge_keeps_what_is_needed("purge", 1 << 20);
}

#[test]
fn purge_keeps_what_is_needed_with_a_tiny_budget() {
    // Tiles come back from disk, so a tile that purge wrongly deleted would be noticed.
    purge_keeps_what_is_needed("purge-tiny", 2 * TILE_BYTES);
}
