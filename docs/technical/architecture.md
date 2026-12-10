# Architecture

| File in `src/` | What it does |
|---|---|
| `tile.rs` | A tile, its ID and its bytes on disk |
| `history.rs` | History nodes and branches: commit, undo, redo, branch (no disk access) |
| `manifest.rs` | The history file: turns a history into text and back, and checks it (no tile folder access) |
| `store_cache.rs` | Tiles held in RAM, least recently used leaves first |
| `store_inner.rs` | Reading, writing, committing, disk access, purge, save and open |
| `store.rs` | The public, thread-safe wrapper |
| `error.rs` | Error type |

`store_inner.rs` mixes tile rules with disk access. Splitting it is a later change of its own.
