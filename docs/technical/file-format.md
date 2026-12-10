# File format

Only tiles are written to disk, plus a `.lock` file while a store is using the folder (if a crash leaves it behind, delete it). History and branches are not saved yet, and there is no `schema_version`; both belong to roadmap step 5. Nothing here is stable.

Each tile is a file named after its ID, ending in `.bin`:

| Bytes | Content |
|---|---|
| 16 | Tile ID (a counter in the first 8 bytes, little-endian; all zeros is never used) |
| 4 | Width, little-endian |
| 4 | Height, little-endian |
| width x height x 4 | RGBA8 pixels |
| 4 | CRC32 of the pixels only |

When a tile is read, the ID, the size (checked against the length of the pixels) and the checksum must all match, or the file is refused. The checksum does not cover the header, so a damaged size that still fits the length (for example width and height swapped) would not be noticed. A later format version could cover the whole file.

## The history file (`manifest.json`)

Written by `manifest.rs` when the store saves, and read when it opens an image. It sits in the tile folder next to the tile files. It is JSON, so a person can read it.

```json
{
  "file_type": "tile-undo-manifest",
  "schema_version": 1,
  "min_reader_version": 1,
  "tile_size": 256,
  "next_tile_id": 3,
  "current_branch": "master",
  "branches": [
    { "name": "master", "node": 1, "tip": 2 }
  ],
  "nodes": [
    { "parent": null, "changes": [] },
    { "parent": 0, "changes": [ { "x": 0, "y": 0, "tile": "01000000000000000000000000000000" } ] },
    { "parent": 1, "changes": [ { "x": 1, "y": 0, "tile": "02000000000000000000000000000000" } ] }
  ]
}
```

| Field | Meaning |
|---|---|
| `file_type` | Always `tile-undo-manifest`. Any other value is refused as "not a history file of this program". |
| `schema_version` | The version of this layout. |
| `min_reader_version` | The lowest program format version that can open the file. A program whose own version is lower refuses it. |
| `tile_size` | Tile width and height in pixels, 1 to 1024. |
| `next_tile_id` | The next tile ID to hand out, so a reopened store never reuses one. It must be above every tile ID in the file. |
| `current_branch` | The branch the image was showing when saved. |
| `branches` | `node` is where the branch is (what the image shows); `tip` is its newest node, which redo can reach. `node` must lie on the way from the root to `tip`. There must be a branch called `master`. |
| `nodes` | The history. The first node has `"parent": null`; every other node's parent comes earlier in the list. `changes` gives the tile ID that each tile position got in that commit. |

Only nodes that some branch can reach are saved, and they are renumbered. So deleting a branch and saving drops its history from the file, and purge removes its tile files.

### Rules for reading

1. Anything that is not JSON, or has another `file_type`, is refused before anything else is looked at.
2. A file with a `min_reader_version` above this program's is refused with "saved by a newer version", even if its other fields look strange.
3. The file is then checked as a whole: sizes, parent order, branch positions, duplicate names, tile IDs, and `next_tile_id`. A file that fails is refused whole, never half used.
4. Unknown fields at the top level are kept and written back. Inside them, only whole numbers that fit in 64 bits are kept exactly. A fraction, an exponent or a bigger integer could come out different when saved, so such a file is refused with a plain message instead of being changed. Unknown fields inside a branch, a node or a change are refused, because this version has nowhere to keep them. So a future version that adds such a field must raise `min_reader_version`.
5. Branch names can hold any characters; JSON escaping takes care of them.

### Writing

The file is written to `.tmp_manifest.json`, flushed to disk (`sync_all`), and then renamed over the old one, so a crash leaves the old file or the new one. Where the system allows it (Linux and macOS) the folder is synced after the rename too, so a power cut right after saving cannot bring the old file back. Windows cannot open a folder this way, so nothing is done there. The temporary file is removed if anything fails.

### Version history

| `schema_version` | Change |
|---|---|
| 1 | First version. |

### Saving and opening an image

- `save` writes the history file. It needs every edit to be committed or discarded first, because edits that are not committed are not part of the history.
- `open` reads the history file, takes the folder lock and builds the same branches, cursors and tips. The tile size comes from the file. Tile files are read only when a pixel needs them, so a missing or damaged tile shows up then, with its own message.
- A folder with a history file cannot be started over with `new`; it must be opened. This is checked after the folder lock is taken, so another store that saved just before cannot be overwritten.
- A tile file whose size differs from the image's tile size is refused when it is read, as damaged.
- If no tile ID is left (the counter in the history file, or a tile file in the folder, is at the maximum), opening or editing fails with a plain message instead of wrapping around.
- `purge` first rewrites the history file, if there is one, and only then deletes tile files. So after a crash of the program, the file never names a tile that was deleted, and a reopen includes the commits made since the last save (purge saved them). The folder is synced after the rename where the system allows it (Linux and macOS); on Windows it is not, so a power cut right after a purge there can in theory bring back the old file.
- Tile files are written when a commit happens, but the history file only when the image is saved. After a crash the last saved history is what opens; tiles of later commits stay as unused files. When opening, the next tile ID is set above every tile file in the folder, so those files are never overwritten. Purge removes them.

