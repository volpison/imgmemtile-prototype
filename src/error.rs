// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use std::fmt;

#[derive(Debug)]
pub enum StoreError {
    IoError(std::io::Error),
    BranchNotFound(String),
    NodeNotFound(usize),
    TileNotFound(String),
    CorruptTile(String),
    CacheError(String),
    HistoryError(String),
    FolderInUse(String),
    UncommittedEdits,
    /// The history file cannot be read or does not make sense.
    ManifestDamaged(String),
    /// The history file is from a newer version of the program.
    ManifestTooNew,
    /// The file is not a history file of this program.
    ManifestForeign,
    /// A number the file holds cannot be kept exactly, so the file is not opened.
    ManifestNumber(String),
    /// The folder has no saved image to open.
    NothingToOpen(String),
    /// The folder already holds a saved image, so a new one cannot be started in it.
    FolderHoldsAnImage(String),
    /// There is no tile ID left to hand out.
    TileIdsExhausted,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::IoError(e) => write!(f, "IO error: {}", e),
            StoreError::BranchNotFound(name) => write!(f, "Branch not found: {}", name),
            StoreError::NodeNotFound(idx) => write!(f, "Node not found: {}", idx),
            StoreError::TileNotFound(id) => write!(
                f,
                "The tile file {}.bin is missing from the tile folder. It may have been deleted or moved; \
                 put it back, or go back to an earlier version.",
                id
            ),
            StoreError::CorruptTile(what) => write!(
                f,
                "The tile file {} is damaged and was not used. Restore it from a backup, \
                 or go back to an earlier version.",
                what
            ),
            StoreError::CacheError(msg) => write!(f, "Cache error: {}", msg),
            StoreError::HistoryError(msg) => write!(f, "History error: {}", msg),
            StoreError::UncommittedEdits => write!(
                f,
                "There are edits that are not committed yet. Commit them or discard them first."
            ),
            StoreError::ManifestDamaged(what) => write!(
                f,
                "The history file is damaged and was not used ({}). Restore it from a backup.",
                what
            ),
            StoreError::ManifestTooNew => write!(
                f,
                "This file was saved by a newer version of the program. Update the program to open it."
            ),
            StoreError::ManifestNumber(field) => write!(
                f,
                "The history file has a number in \"{}\" that this version cannot keep exactly (only whole numbers up to 64 bits are kept), so it was not opened. \
                 Open it with a newer version of the program.",
                field
            ),
            StoreError::NothingToOpen(path) => write!(
                f,
                "There is no saved image in the folder {}. Choose the folder of a saved image, \
                 or start a new one.",
                path
            ),
            StoreError::FolderHoldsAnImage(path) => write!(
                f,
                "The folder {} already holds a saved image. Open it, or choose an empty folder \
                 for a new image.",
                path
            ),
            StoreError::TileIdsExhausted => write!(
                f,
                "This image has used up all its tile numbers, so it cannot take new edits. \
                 This should never happen; the history file or the tile folder may be damaged."
            ),
            StoreError::ManifestForeign => write!(
                f,
                "This is not a history file of this program, so it was not opened."
            ),
            StoreError::FolderInUse(path) => write!(
                f,
                "The folder {} is already used by another tile store. Close the other one, \
                 or choose another folder. If the program crashed, delete the file .lock in that folder.",
                path
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::IoError(e)
    }
}

impl From<String> for StoreError {
    fn from(msg: String) -> Self {
        StoreError::HistoryError(msg)
    }
}

impl From<&str> for StoreError {
    fn from(msg: &str) -> Self {
        StoreError::HistoryError(msg.to_string())
    }
}
