# Architecture

| File in `src/` | What it does |
|---|---|
| `tile.rs` | A tile, its ID and its bytes on disk |
| `codec.rs` | How tile pixels are stored in a file (as they are, or run-length coded) |
| `history.rs` | History nodes and branches: commit, undo, redo, branch (no disk access) |
| `manifest.rs` | The history file: turns a history into text and back, and checks it (no tile folder access) |
| `store_cache.rs` | Tiles held in RAM, least recently used leaves first |
| `store_inner.rs` | Reading, writing, committing, disk access, purge, save and open |
| `store.rs` | The public, thread-safe wrapper |
| `measure.rs` | The measuring tool: options, a repeatable painting workload, the report. Uses the store only through its public functions |
| `bin/measure.rs` | The command line of the measuring tool (reads options, prints the report) |
| `error.rs` | Error type |

`store_inner.rs` mixes tile rules with disk access. Splitting it is a later change of its own.
