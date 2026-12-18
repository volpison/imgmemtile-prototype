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

## Measuring (roadmap step 6)

```
cargo run --release --bin measure -- --help
cargo run --release --bin measure -- --size 16384 --ram 64MiB --dir D:\bench --disk-limit 4GiB --tile 128,256,512
cargo run --release --bin measure -- --size 16384 --ram 64MiB --dir "$HOME/bench" --disk-limit 4GiB --tile 128,256,512
```

To see what flushing tile files costs, run the same command without a flushing option, with `--sync-tiles` (flush each tile file as it is written) and with `--sync-at-save` (flush the files written since the last save, all together, just before the history file is written), on the same drive. The report says in its settings table which way tile files were flushed, and its save time includes the flushing for `--sync-at-save`. The two options cannot be mixed, and `--sync-at-save` cannot be used with `--skip-reload`.

The first example is for Windows, the second for Linux and macOS (`$HOME/bench` is under your home folder; use any other folder you can write to). A path that is not absolute on the system you run on is refused.

The tool paints strokes on a large image with a small RAM budget, makes branches, saves, reopens, checks pixels and purges, then prints a Markdown report. Always use `--release`: a debug build is many times slower. Everything is written into a new folder inside `--dir` and removed at the end (`--keep` leaves it). The folder must be given as a full path; a drive letter alone, such as `E:`, is refused. To compare drives, run the same command with a different `--dir`. The defaults are 16384 x 16384 pixels, 64 MiB of RAM, a 2 GiB disk limit and tile size 256.

The disk limit belongs to the test: it counts the tile bytes it has written and checks the count after each whole stroke, so it is an estimate and not a cap: the tool can write up to one stroke more than the limit before it stops (with very big tiles, several megabytes). The store has no limit of its own yet. The report does not print the folder path, only a plain drive letter on Windows (a network share is not shown either), so it can be pasted into the repository. Each tile size may be listed only once. The report shows memory of the whole program only on Linux.

### Soft brush and bigger strokes

By default the test paints small strokes (20 dabs of radius 10 pixels) with solid colour, so the first measurements stay comparable. Two things can be changed:

- `--codec rle` stores the pixels of tile files run-length coded (default `raw`); the disk numbers in the report are the real sizes of the files, so the two can be compared. Use it together with `--brush soft` and a realistic `--radius`, or the result says little. The disk limit still counts raw tile sizes, so with `--codec rle` the test may stop earlier than the real disk use would make necessary.
- `--brush soft` gives the dabs soft edges, grain in opacity and colour, and build-up where they overlap. The strokes touch almost the same tiles as with the hard brush (the faint outer ring of a dab is not written, so a stroke at a tile edge can skip a tile), so **the disk use of the uncompressed tiles changes only a little**. It matters for compression: solid colour compresses far better than real painting, so a compression test must use `--brush soft`. The pixels are written over what was there, not blended with it, which is a simplification.
- `--radius N` and `--dabs N` make a stroke wider or longer. A bigger stroke touches more tiles, and **that is what costs disk**. In a small test in the sandbox (a 4096 x 4096 image, tile 256, 100 strokes), radius 40 with 60 dabs used about 4.5 times the disk of the default stroke (208 MiB against 46 MiB). This is not a measurement on your hardware, and the real cost per stroke in an editor depends on how people paint.

## Test files

- `src/measure.rs` (unit tests): reading sizes and options, refusing bad settings, strokes that repeat exactly for one seed, a small run with the report, the disk limit, and a folder that cannot be used. The run with a reload has a name starting with `json_`.
- `tests/pixel_buffer.rs`: the store gives the same pixels as a plain buffer, with a large and a tiny RAM budget.
- `tests/history_tree.rs`: undo, redo and branches. Each branch is compared with a plain buffer after switching back and forth, also with a tiny budget. Also covers uncommitted edits, deleting branches and purge.
- `tests/disk_and_budget.rs`: the same pixels under any RAM budget, a failed write (a folder blocks the tile file), and missing or damaged tile files (flipped pixel or checksum, cut off, empty, bad header, wrong ID).
- `tests/purge.rs`: deleting a branch and purging removes exactly the tile files only that branch used (also with a tiny RAM budget); other files, temporary files and uncommitted edits are handled correctly.
- `src/manifest.rs` (unit tests): the history round trip, the checks that refuse nonsense, and reading and writing real JSON (tests whose names start with `json_`).
- `tests/save_and_reopen.rs`: save, close and open again, comparing every branch with a plain buffer (also with a tiny RAM budget); redo after opening; new work after opening does not reuse tile IDs; a crash between a commit and a save; purge keeps the saved history usable; bad, foreign and newer history files; a missing tile file found when needed.
