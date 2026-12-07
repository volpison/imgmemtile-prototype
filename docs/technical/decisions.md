# Decision log

- **MIT licence**, the account default.
- **Project guidelines adopted** from project-template. The new-project checklist and stack recipes were left out because none of the recipes is for a Rust library.
- **Clippy warnings do not fail CI yet**, so that fixing them can be a change of its own.
- **Tile IDs come from a counter**, not from the pixels. The first edit of a tile after a commit copies it under a new ID, so older history keeps the old pixels. The old formula (a checksum plus the first two pixels) could give two different tiles the same ID. Left out: IDs from a content hash, which would let identical tiles be shared; that can come later if measurements show it saves space. The counter is not saved yet (roadmap step 5), so a store must start in an empty folder, and only one store may use a folder at a time: it creates a `.lock` file there and refuses to start if one exists. Left out: an operating-system file lock, which would clean up after a crash by itself but needs a newer Rust or a dependency.
- **Edits before a commit are "pending" and pinned in RAM.** A pending tile is not on disk yet, so the cache may not drop it, even if that goes over the RAM budget until the commit. At commit the tiles are on disk, and the cache drops tiles at once until it is within budget again. Further edits to the same pending tile change it in place. Left out: a limit that stops edits when the budget is reached (back-pressure), and what happens to pending edits when the branch is switched. Both are open.
- **Reads see pending edits**, so a stroke in progress shows on screen before it is committed.
- **The newest tile wins.** A read walks from the branch head towards the root and stops at the first node that changed the tile.
