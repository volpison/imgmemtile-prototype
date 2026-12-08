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

Written by `manifest.rs`; the store does not use it yet (roadmap step 5, second part). It will sit in the tile folder next to the tile files. It is JSON, so a person can read it.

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
4. Unknown fields at the top level are kept and written back. Numbers inside them are kept exactly if they fit in a 64-bit integer. A bigger number would be rounded when saved, so such a file is refused with a plain message instead of being changed (this also catches floating-point numbers of 2^63 or more). Unknown fields inside a branch, a node or a change are refused, because this version has nowhere to keep them. So a future version that adds such a field must raise `min_reader_version`.
5. Branch names can hold any characters; JSON escaping takes care of them.

### Writing

The file is written to `.tmp_manifest.json`, flushed to disk (`sync_all`), and then renamed over the old one, so a crash leaves the old file or the new one. The folder itself is not synced after the rename, so a power cut right after saving can still bring back the old file. The temporary file is removed if anything fails.

### Version history

| `schema_version` | Change |
|---|---|
| 1 | First version. |

