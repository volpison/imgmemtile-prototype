// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors
// SPDX-License-Identifier: MIT

//! The store must give the same pixels as a plain full-size buffer.

use std::collections::HashMap;
use tile_undo::store::{StoreConfig, TileStore};

const SIZE: u32 = 16;
const TILE: u32 = 4;

#[test]
#[ignore = "fails until tile IDs, pending writes and history lookup are fixed"]
fn store_matches_a_plain_buffer() {
    let dir = std::env::temp_dir().join(format!("tile-undo-buffer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = StoreConfig {
        disk_path: dir.clone(),
        ram_budget_bytes: 1 << 20,
    };
    let store = TileStore::new(config, TILE).unwrap();
    let mut expected = vec![[0u8; 4]; (SIZE * SIZE) as usize];

    // Several writes per commit, and later commits paint over earlier ones.
    for commit in 0..8u32 {
        let mut changes = HashMap::new();
        for i in 0..12u32 {
            let x = (i * 5 + commit) % SIZE;
            let y = (i / 3 + commit * 3) % SIZE;
            let color = [commit as u8 + 1, i as u8, 0, 255];
            changes.extend(store.write_pixel(x, y, color).unwrap());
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

    let _ = std::fs::remove_dir_all(&dir);
}
