# Changelog

All notable changes are listed here (Keep a Changelog, SemVer).

## [Unreleased]

### Added
- Tile files can store their pixels run-length coded (`TileStore::set_tile_codec(Codec::Rle)`, `measure --codec rle`). Off by default. A tile that would not shrink is stored as it is.
- `measure --brush soft`, `--radius` and `--dabs`: soft-edged, grainy strokes and a choice of stroke size, so that disk use and compression can be tested on something closer to real painting. The defaults are unchanged.
- A third way to flush tile files: `TileStore::set_tile_sync(TileSync::AtSave)` flushes the files written since the last save as part of the save, before the history file is written (`measure --sync-at-save`). Off by default.
- An option to flush every tile file to disk as it is written (`TileStore::set_sync_tiles`, and `measure --sync-tiles`), off by default, so that its cost can be measured.
- RESULTS.md: the first measurement of the prototype (1 GiB image, 64 MiB cache, three tile sizes).
- A measuring tool (`cargo run --release --bin measure`): paints a large image on a small RAM budget, makes branches, saves, reopens, checks pixels, purges, and prints a report. The image size, RAM budget, tile sizes, disk limit and the folder (so also the drive) can be chosen.
- Save and reopen: `save` writes the history file and `open` brings back every branch with its position and newest node. Opening a folder without a saved image, or with a damaged, foreign or newer file, gives a plain message and leaves the folder free.
- The history file format (`manifest.rs`): saves branches with their position and newest node, checks a file before using it, refuses files of another kind and files whose minimum reader version is higher than this program's, and keeps unknown top-level fields (a file whose unknown fields hold a number that could not be kept exactly, such as a fraction or an integer beyond 64 bits, is refused rather than changed).
- Early tile, history and disk store code.
- Project guidelines, documentation and automated checks.
- A test that compares the store with a plain pixel buffer, with a large and a tiny RAM budget.
- Tests for undo, redo, branches and purge, checked against plain pixel buffers.
- Tests for save and reopen: every branch compared with plain buffers after reopening (also with a tiny RAM budget), a crash between a commit and a save, purge with a saved history, and bad history files.
- Tests for purge: deleting a branch removes exactly the tile files only that branch used, and every remaining branch keeps its pixels (also with a tiny RAM budget).
- Tests for the RAM budget (same pixels with a small, a 64 MiB and no budget), failed writes, and missing or damaged tile files.

### Changed
- Tile files have a new format (version 2: magic, format version, storage method, stored length). Files written by earlier versions are still read; a file from a newer version is refused with a clear message.
- A new image cannot be started in a folder that already holds a saved image; open it instead.
- Purge updates the saved history before it deletes tile files, so a crash cannot leave a history that names deleted tiles.
- A branch cannot be created with an empty name.
- Purge also drops the tiles it removes from RAM, so a stale copy cannot hide that the file is gone. Edits that are not committed yet are not touched.
- A missing or damaged tile file now gives a plain error that names the tile and says what to do. A damaged file is never used, and never kept in RAM.
- A failed write of a tile leaves no half-written file behind. The edit stays in RAM and the commit can be tried again.
- Undo and redo step along a branch. Editing after an undo keeps the undone work instead of replacing it: on a new branch (such as `master-undone`), unless another branch already keeps that work, in which case no new branch is made.
- Undo, redo and switching branches refuse to run while there are uncommitted edits; they can be discarded first.
- The current branch cannot be deleted.
- A tile folder can be used by one store at a time (a `.lock` file); a second store gets a plain error.

### Fixed
- A tile file with a damaged size in its header could crash the program instead of giving an error.
- New tiles all shared one ID, so edits in different tiles overwrote each other.
- Several edits in one tile before a commit lost all but the last.
- An older tile could win over a newer one when reading.
- Edited tiles that were not saved yet could be dropped from RAM.
- A tile put in the cache twice was counted twice.
- After a commit the RAM budget applies again at once, and many pending tiles no longer slow every new edit.
