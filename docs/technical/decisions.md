# Decision log

- **MIT licence**, the account default.
- **Project guidelines adopted** from project-template. The new-project checklist and stack recipes were left out because none of the recipes is for a Rust library.
- **Clippy warnings do not fail CI yet**, so that fixing them can be a change of its own.
- **Tile IDs come from a counter**, not from the pixels. The first edit of a tile after a commit copies it under a new ID, so older history keeps the old pixels. The old formula (a checksum plus the first two pixels) could give two different tiles the same ID. Left out: IDs from a content hash, which would let identical tiles be shared; that can come later if measurements show it saves space. The counter is not saved yet (roadmap step 5), so a store must start in an empty folder, and only one store may use a folder at a time: it creates a `.lock` file there and refuses to start if one exists. Left out: an operating-system file lock, which would clean up after a crash by itself but needs a newer Rust or a dependency.
- **Edits before a commit are "pending" and pinned in RAM.** A pending tile is not on disk yet, so the cache may not drop it, even if that goes over the RAM budget until the commit. After a commit the cache drops least recently used tiles at once, until it is within budget or only pinned tiles are left. A partial commit leaves the other pending tiles pinned, so the cache can still be over budget then. Further edits to the same pending tile change it in place. Left out: a limit that stops edits when the budget is reached (back-pressure). Back-pressure is still open.
- **Reads see pending edits**, so a stroke in progress shows on screen before it is committed.
- **The newest tile wins.** A read walks from the branch head towards the root and stops at the first node that changed the tile.
- **A branch has a cursor and a tip.** The cursor is the node whose pixels the image shows; the tip is the newest node. Undo moves the cursor to the parent, redo moves one step towards the tip. History nodes are never removed.
- **Editing after an undo keeps the undone work on a new branch**, named like `master-undone` (then `master-undone-2`, and so on), unless another branch already reaches that work. Nothing is lost until the user deletes the branch. These names are provisional. Left out: a sibling-node model without branch names, and asking the user for a name.
- **Purge walks from each branch's tip, not its cursor**, so work that redo can still reach is kept.
- **Undo, redo and switching branches are refused while there are uncommitted edits** ("commit or discard them first"). `discard_pending` throws the edits away. This settles the open question about pending edits on a branch switch. Left out: silently committing or discarding them.
- **The current branch cannot be deleted**, and neither can `master`.
- **The saved format must keep each branch's tip** as well as its cursor (roadmap step 5), otherwise redo would be lost on reopening.

