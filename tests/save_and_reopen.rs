// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! Save an image, close it, open it again: every branch must show the same pixels.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use tile_undo::store::{StoreConfig, TileStore, TileSync};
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

    fn config(&self, ram_budget_bytes: usize) -> StoreConfig {
        StoreConfig {
            disk_path: self.0.clone(),
            ram_budget_bytes,
        }
    }

    fn store(&self, ram_budget_bytes: usize) -> TileStore {
        TileStore::new(self.config(ram_budget_bytes), TILE).unwrap()
    }

    fn open(&self, ram_budget_bytes: usize) -> TileStore {
        TileStore::open(self.config(ram_budget_bytes)).unwrap()
    }

    fn manifest(&self) -> PathBuf {
        self.0.join("manifest.json")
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
    let mut changes: HashMap<(u32, u32), TileId> = HashMap::new();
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

/// The canvases that the work below leaves on each branch.
struct Work {
    master: Canvas,
    undone: Canvas,
    /// `feature` as it is shown (its cursor is one step behind its tip).
    feature: Canvas,
    /// `feature` after a redo.
    feature_redone: Canvas,
}

/// master: A, B, undo, C (B goes to `master-undone`). `feature` starts from master's C, gets D
/// and E, and is then undone once, so its cursor is behind its tip.
fn make_work(store: &TileStore) -> Work {
    let mut master = Canvas::blank();
    stroke(store, &mut master, (2, 2), (28, 4), RED);
    let after_a = master.clone();
    let mut undone = master.clone();
    stroke(store, &mut undone, (2, 20), (28, 22), GREEN);

    store.undo().unwrap();
    let mut master = after_a;
    stroke(store, &mut master, (10, 8), (10, 28), BLUE);

    store.create_branch("master", "feature").unwrap();
    store.switch_branch("feature").unwrap();
    let mut feature = master.clone();
    stroke(store, &mut feature, (2, 14), (28, 16), WHITE);
    let at_d = feature.clone();
    stroke(store, &mut feature, (24, 2), (24, 28), GREEN);
    store.undo().unwrap();

    Work {
        master,
        undone,
        feature: at_d,
        feature_redone: feature,
    }
}

fn check_all_branches(store: &TileStore, work: &Work, what: &str) {
    for round in 0..2 {
        store.switch_branch("master").unwrap();
        assert_shows(
            store,
            &work.master,
            &format!("{what}: master, round {round}"),
        );
        store.switch_branch("master-undone").unwrap();
        assert_shows(
            store,
            &work.undone,
            &format!("{what}: undone, round {round}"),
        );
        store.switch_branch("feature").unwrap();
        assert_shows(
            store,
            &work.feature,
            &format!("{what}: feature, round {round}"),
        );
    }
}

fn reopened_image_shows_every_branch(name: &str, ram_budget_bytes: usize) {
    let dir = TestDir::new(name);
    let work = {
        let store = dir.store(ram_budget_bytes);
        let work = make_work(&store);
        store.save().unwrap();
        work
    };

    let store = dir.open(ram_budget_bytes);
    assert_eq!(store.current_branch().unwrap(), "feature");
    assert_eq!(
        store.branch_names().unwrap(),
        ["feature", "master", "master-undone"]
    );
    assert_shows(&store, &work.feature, "right after opening");

    // Redo still works on the branch that was undone before saving.
    store.redo().unwrap();
    assert_shows(&store, &work.feature_redone, "redo after opening");
    store.undo().unwrap();

    check_all_branches(&store, &work, "reopened");
}

#[test]
fn a_reopened_image_shows_every_branch() {
    reopened_image_shows_every_branch("reopen", 1 << 20);
}

#[test]
fn a_reopened_image_shows_every_branch_with_a_tiny_budget() {
    // Room for two tiles, so nearly every read comes from disk.
    reopened_image_shows_every_branch("reopen-tiny", 2 * TILE_BYTES);
}

#[test]
fn an_image_saved_twice_and_reopened_twice_is_still_the_same() {
    let dir = TestDir::new("reopen-twice");
    let work = {
        let store = dir.store(1 << 20);
        let work = make_work(&store);
        store.save().unwrap();
        work
    };
    {
        let store = dir.open(1 << 20);
        store.save().unwrap();
    }
    let store = dir.open(1 << 20);
    check_all_branches(&store, &work, "second reopen");
}

#[test]
fn work_after_reopening_does_not_disturb_old_tiles() {
    let dir = TestDir::new("reopen-then-work");
    let mut work = {
        let store = dir.store(1 << 20);
        let work = make_work(&store);
        store.save().unwrap();
        work
    };
    let old_files = dir.tile_files();

    let store = dir.open(1 << 20);
    store.switch_branch("master").unwrap();
    let new_tiles = stroke(&store, &mut work.master, (2, 26), (28, 28), WHITE);

    // New tiles got IDs that no old tile file had, so no old file was overwritten.
    assert!(new_tiles.is_disjoint(&old_files));
    check_all_branches(&store, &work, "after new work");
}

#[test]
fn saving_with_uncommitted_edits_is_refused_until_they_are_discarded() {
    let dir = TestDir::new("save-pending");
    let store = dir.store(1 << 20);
    store.write_pixel(1, 1, RED).unwrap();

    let message = store.save().unwrap_err().to_string();
    assert!(message.contains("not committed"), "{message}");
    assert!(!dir.manifest().exists());

    store.discard_pending().unwrap();
    store.save().unwrap();
    assert!(dir.manifest().is_file());
}

#[test]
fn a_crash_after_a_commit_but_before_a_save_loses_only_that_commit() {
    let dir = TestDir::new("crash");
    let mut canvas = Canvas::blank();
    let saved = {
        let store = dir.store(1 << 20);
        stroke(&store, &mut canvas, (2, 2), (28, 4), RED);
        store.save().unwrap();
        let saved = canvas.clone();
        // Committed (the tile files are on disk), but the history file is not updated.
        stroke(&store, &mut canvas, (2, 20), (28, 22), GREEN);
        saved
    };
    let before = dir.tile_files();

    let store = dir.open(1 << 20);
    assert_shows(&store, &saved, "last saved state");

    // The tiles of the lost commit are left over. New work must not reuse their IDs.
    let mut again = saved.clone();
    let new_tiles = stroke(&store, &mut again, (2, 26), (28, 28), BLUE);
    assert!(new_tiles.is_disjoint(&before));
    assert_shows(&store, &again, "new work after the crash");

    // Purge removes the leftovers and nothing that the saved history needs.
    store.save().unwrap();
    assert!(store.purge().unwrap() > 0);
    assert_shows(&store, &again, "after purge");
}

#[test]
fn purge_never_leaves_the_saved_history_pointing_at_deleted_tiles() {
    let dir = TestDir::new("purge-saved");
    let mut master = Canvas::blank();
    {
        let store = dir.store(1 << 20);
        stroke(&store, &mut master, (2, 2), (28, 4), RED);
        store.create_branch("master", "x").unwrap();
        store.switch_branch("x").unwrap();
        let mut x = master.clone();
        stroke(&store, &mut x, (2, 20), (28, 22), GREEN);
        store.save().unwrap();

        store.switch_branch("master").unwrap();
        store.delete_branch("x").unwrap();
        assert!(store.purge().unwrap() > 0);
        // No save here: the program "crashes" after the purge.
    }

    let store = dir.open(2 * TILE_BYTES);
    assert_eq!(store.branch_names().unwrap(), ["master"]);
    assert_shows(&store, &master, "after purge and reopening");
}

#[test]
fn purge_does_not_create_a_history_file() {
    let dir = TestDir::new("purge-no-file");
    let store = dir.store(1 << 20);
    let mut canvas = Canvas::blank();
    stroke(&store, &mut canvas, (2, 2), (28, 4), RED);

    store.purge().unwrap();

    assert!(!dir.manifest().exists());
}

#[test]
fn a_folder_with_a_saved_image_is_not_started_over() {
    let dir = TestDir::new("not-over");
    {
        let store = dir.store(1 << 20);
        store.save().unwrap();
    }

    let message = TileStore::new(dir.config(1 << 20), TILE)
        .err()
        .unwrap()
        .to_string();
    assert!(message.contains("already holds a saved image"), "{message}");
    // Opening works, and the failed start did not leave the folder locked.
    dir.open(1 << 20);
}

#[test]
fn opening_a_folder_without_a_saved_image_says_so() {
    let dir = TestDir::new("nothing-to-open");

    let message = TileStore::open(dir.config(1 << 20))
        .err()
        .unwrap()
        .to_string();
    assert!(message.contains("no saved image"), "{message}");
    // Opening must not create the folder.
    assert!(!dir.0.exists());
}

/// A history file that cannot be used must be refused, and must not leave the folder locked.
fn a_bad_history_file_is_refused(name: &str, text: &str, expected: &str) {
    let dir = TestDir::new(name);
    {
        let store = dir.store(1 << 20);
        store.save().unwrap();
    }
    std::fs::write(dir.manifest(), text).unwrap();

    let message = TileStore::open(dir.config(1 << 20))
        .err()
        .unwrap()
        .to_string();
    assert!(message.contains(expected), "{name}: {message}");

    // The folder is free again: put a good file back and open it.
    std::fs::remove_file(dir.manifest()).unwrap();
    TileStore::new(dir.config(1 << 20), TILE).unwrap();
}

#[test]
fn damaged_history_files_are_refused_and_release_the_folder() {
    a_bad_history_file_is_refused("bad-garbage", "not json at all", "damaged");
    a_bad_history_file_is_refused("bad-empty", "", "damaged");
    a_bad_history_file_is_refused("bad-foreign", "{ \"hello\": 1 }", "not a history file");
    a_bad_history_file_is_refused(
        "bad-newer",
        "{ \"file_type\": \"tile-undo-manifest\", \"min_reader_version\": 99 }",
        "newer version",
    );
}

#[test]
fn unknown_fields_in_the_history_file_survive_a_reopen_and_save() {
    let dir = TestDir::new("unknown-fields");
    {
        let store = dir.store(1 << 20);
        store.save().unwrap();
    }
    let text = std::fs::read_to_string(dir.manifest()).unwrap();
    let text = text.replacen("{\n", "{\n  \"from_the_future\": \"keep me\",\n", 1);
    std::fs::write(dir.manifest(), text).unwrap();

    {
        let store = dir.open(1 << 20);
        store.save().unwrap();
    }

    let text = std::fs::read_to_string(dir.manifest()).unwrap();
    assert!(text.contains("from_the_future"), "{text}");
    assert!(text.contains("keep me"), "{text}");
}

#[test]
fn a_missing_tile_file_is_found_when_it_is_needed() {
    let dir = TestDir::new("missing-after-open");
    let mut canvas = Canvas::blank();
    let tiles = {
        let store = dir.store(1 << 20);
        let tiles = stroke(&store, &mut canvas, (2, 2), (28, 4), RED);
        store.save().unwrap();
        tiles
    };
    let gone = tiles.iter().next().unwrap();
    std::fs::remove_file(dir.0.join(format!("{gone}.bin"))).unwrap();

    // Opening works; reading the pixels of the lost tile does not.
    let store = dir.open(1 << 20);
    let mut failures = 0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            if let Err(e) = store.read_pixel(x, y) {
                assert!(e.to_string().contains("missing"), "{e}");
                assert!(e.to_string().contains(gone.as_str()), "{e}");
                failures += 1;
            }
        }
    }
    assert!(failures > 0, "a lost tile must not be silently replaced");
}

#[test]
fn a_tile_counter_with_no_successor_is_an_error_not_a_wrap_around() {
    let dir = TestDir::new("counter-exhausted");
    {
        let store = dir.store(1 << 20);
        store.save().unwrap();
    }
    let text = std::fs::read_to_string(dir.manifest()).unwrap();
    assert!(text.contains("\"next_tile_id\": 1,"), "{text}");
    let text = text.replace(
        "\"next_tile_id\": 1,",
        "\"next_tile_id\": 18446744073709551615,",
    );
    std::fs::write(dir.manifest(), text).unwrap();

    let store = dir.open(1 << 20);
    let error = store.write_pixel(1, 1, RED).unwrap_err().to_string();
    assert!(error.contains("used up"), "{error}");
    // Nothing changed: there is no half-made edit, and saving still works.
    assert_eq!(store.read_pixel(1, 1).unwrap(), [0u8; 4]);
    store.save().unwrap();
}

#[test]
fn a_tile_file_with_the_highest_counter_stops_opening_and_releases_the_folder() {
    let dir = TestDir::new("file-exhausted");
    {
        let store = dir.store(1 << 20);
        store.save().unwrap();
    }
    let stray = dir
        .0
        .join(format!("ffffffffffffffff{}.bin", "0".repeat(16)));
    std::fs::write(&stray, b"x").unwrap();

    let message = TileStore::open(dir.config(1 << 20))
        .err()
        .unwrap()
        .to_string();
    assert!(message.contains("used up"), "{message}");

    // The folder is free again once the stray file is gone.
    std::fs::remove_file(&stray).unwrap();
    dir.open(1 << 20);
}

#[test]
fn flushing_at_save_gives_the_same_reopened_image() {
    for (name, mode) in [
        ("sync-at-save", TileSync::AtSave),
        ("sync-every-tile", TileSync::EveryTile),
    ] {
        let dir = TestDir::new(name);
        let work = {
            let store = dir.store(8 * TILE_BYTES);
            store.set_tile_sync(mode).unwrap();
            let work = make_work(&store);
            store.save().unwrap();
            // A second save has nothing left to flush and must still work.
            store.save().unwrap();
            work
        };

        let store = dir.open(8 * TILE_BYTES);
        assert_shows(&store, &work.feature, name);
        check_all_branches(&store, &work, name);
    }
}

#[test]
fn a_tile_file_that_is_gone_does_not_stop_a_save_that_flushes_at_save() {
    let dir = TestDir::new("sync-at-save-gone");
    let store = dir.store(8 * TILE_BYTES);
    store.set_tile_sync(TileSync::AtSave).unwrap();

    let changes = store.write_pixel(0, 0, RED).unwrap();
    store.commit_changes(&changes).unwrap();
    // The tile file disappears before the save flushes it (a purge can do this).
    for id in changes.values() {
        std::fs::remove_file(dir.0.join(format!("{id}.bin"))).unwrap();
    }
    store.save().unwrap();
}
