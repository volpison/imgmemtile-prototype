# Roadmap: tiles, memory and history prototype

## The question
Can you edit an image larger than the RAM budget and keep history branches
at a reasonable disk cost?

## Done when
- Strokes on two branches reload pixel-identical.
- Purge frees only tiles that no remaining branch uses.
- RAM and disk use are measured and written down.

## Starting values (change them if measurements say so)
| Setting | Value |
|---|---|
| Language | Rust, headless (no window, no GPU) |
| Image | 8192 x 8192 RGBA8 (256 MiB decoded) |
| Tile | 256 x 256 px (256 KiB) |
| RAM budget for tiles | 64 MiB |
| Time limit | 4 to 6 weeks, part-time |

## How it works
- An image version is a table: tile position -> tile ID.
- Saved tiles never change. An edit creates new tiles (copy-on-write).
- A history node holds its parent and the tiles it changed.
- A branch is a name pointing at a node.
- Over budget, the least recently used tile leaves RAM, after it is safely on disk.

## Steps
Finish and test each step before starting the next.

### 0. Setup
- [ ] Cargo library crate, README with the question above, MIT license
- [ ] `cargo fmt --check`, `cargo clippy`, `cargo test` in CI (Windows and Linux)

### 1. Tiles in RAM
- [x] Tile, tile ID and tile table; absent tiles count as blank
- [x] Read and write pixels across tile edges
- Check: compare with a plain full-size buffer on a small image (done: `tests/pixel_buffer.rs`)

### 2. History tree
- [x] A test "stroke": fill a circle along a line (not a real brush)
- [x] Commit, undo, redo
- [x] Undo then edit creates a sibling branch; switch between branches
- Check: each branch gives the same pixels after switching back and forth

### 3. Disk and budget
- [x] Store tiles on disk with a checksum; write to a temporary file, then rename
- [x] LRU eviction under the RAM budget; reload on demand
- [x] If a write fails, keep the tile in RAM and report the error
- Check: same pixels with a 64 MiB budget as with no limit
- Check: a damaged or missing tile file is reported, never used silently

### 4. Purge
- [x] Delete a branch, then remove only unreachable tiles
- Check: all remaining branches are still pixel-identical

### 5. Save and reopen
- [x] Save history and branches with a `schema_version`
- Check: close, reopen and compare every branch

### 6. Measure
- [x] A command-line tool that runs the measurements: `cargo run --release --bin measure -- --help` (the numbers below still have to be run on real hardware)
- [x] Disk use after 100 and 1,000 strokes, reload time (see RESULTS.md)
- [x] Peak memory of the whole program: 75 to 78.5 MiB on Linux with a 64 MiB cache (not measured on Windows)
- [x] Compare tile sizes 128, 256 and 512 (four runs: an HDD twice and two SSDs)
- [ ] Try one compression method and record size and speed (run-length coding is built and measured once on synthetic strokes, `measure --codec rle`; a better method, LZ4, and a test on real painted images are still to do)
- [x] Write RESULTS.md: hardware, build mode, settings, numbers, decision (compression and Windows memory still to do)

## What it is not
- No window, pen input, real brush, layers or adjustments
- No color management or other pixel formats yet
- No merging or collaboration
- No crash recovery
- Not the final file format
