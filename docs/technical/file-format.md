# File format

Only tiles are written to disk. History and branches are not saved yet, and there is no `schema_version`; both belong to roadmap step 5. Nothing here is stable.

Each tile is a file named after its ID, ending in `.bin`:

| Bytes | Content |
|---|---|
| 16 | Tile ID (a counter in the first 8 bytes, little-endian; all zeros is never used) |
| 4 | Width, little-endian |
| 4 | Height, little-endian |
| width x height x 4 | RGBA8 pixels |
| 4 | CRC32 of the pixels only |
