# Architecture

| File in `src/` | What it does |
|---|---|
| `tile.rs` | A tile, its ID and its bytes on disk |
| `history.rs` | History nodes and branches: commit, undo, redo, branch (no disk access) |
| `store_cache.rs` | Tiles held in RAM, least recently used leaves first |
| `store_inner.rs` | Reading, writing, committing, disk access and purge |
| `store.rs` | The public, thread-safe wrapper |
| `error.rs` | Error type |

`store_inner.rs` mixes tile rules with disk access. Splitting it is a later change of its own.
