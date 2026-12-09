# Tests

```
cargo fmt --check
cargo clippy --all-targets
cargo test
node --test "scripts/*.test.mjs"
node scripts/check-docs.mjs
node scripts/check-headers.mjs
```

CI runs the Rust checks on Windows and Linux. Clippy warnings are shown but do not fail the run yet.

## Test files

- `tests/pixel_buffer.rs`: the store gives the same pixels as a plain buffer, with a large and a tiny RAM budget.
- `tests/history_tree.rs`: undo, redo and branches. Each branch is compared with a plain buffer after switching back and forth, also with a tiny budget. Also covers uncommitted edits, deleting branches and purge.
- `tests/disk_and_budget.rs`: the same pixels under any RAM budget, a failed write (a folder blocks the tile file), and missing or damaged tile files (flipped pixel or checksum, cut off, empty, bad header, wrong ID).
- `tests/purge.rs`: deleting a branch and purging removes exactly the tile files only that branch used (also with a tiny RAM budget); other files, temporary files and uncommitted edits are handled correctly.
- `src/manifest.rs` (unit tests): the history round trip, the checks that refuse nonsense, and reading and writing real JSON (tests whose names start with `json_`).
- `tests/save_and_reopen.rs`: save, close and open again, comparing every branch with a plain buffer (also with a tiny RAM budget); redo after opening; new work after opening does not reuse tile IDs; a crash between a commit and a save; purge keeps the saved history usable; bad, foreign and newer history files; a missing tile file found when needed.
