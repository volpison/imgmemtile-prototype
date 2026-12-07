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
