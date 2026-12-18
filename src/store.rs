// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use crate::codec::Codec;
use crate::error::StoreError;
// HistoryTree is accessible via StoreInner, not directly in this module.
use crate::tile::TileId;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use crate::store_inner::StoreInner;

/// Configuration for the tile store.
#[derive(Clone)]
pub struct StoreConfig {
    pub disk_path: PathBuf,
    pub ram_budget_bytes: usize,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            disk_path: PathBuf::from("/tmp/tile-undo"),
            ram_budget_bytes: 64 * 1024 * 1024,
        }
    }
}

/// When tile files are flushed to disk (`sync_all`). See `TileStore::set_tile_sync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileSync {
    /// Never. Fastest; a power cut can leave tile files empty or cut off.
    #[default]
    Off,
    /// Every tile file as it is written. Slow, especially on a hard disk.
    EveryTile,
    /// All tile files written since the last save, as part of the next save and before the
    /// history file is written, so that a saved history never names a tile that is not on disk.
    AtSave,
}

/// The main image store: tiles on disk, LRU in RAM, history tree.
pub struct TileStore {
    inner: Mutex<StoreInner>,
}

impl TileStore {
    pub fn new(config: StoreConfig, tile_size: u32) -> Result<Self, StoreError> {
        let inner = StoreInner::new(config, tile_size)?;
        Ok(Self {
            inner: Mutex::new(inner),
        })
    }

    /// Open an image that was saved with `save`. The tile size comes from the saved history.
    pub fn open(config: StoreConfig) -> Result<Self, StoreError> {
        let inner = StoreInner::open(config)?;
        Ok(Self {
            inner: Mutex::new(inner),
        })
    }

    /// Flush every tile file to disk before it is renamed into place (`sync_all`). This is
    /// slower, and it lowers the risk of a tile file with empty or cut-off contents after a
    /// power cut. It does not guarantee that the file survives: the folder is not synced after
    /// the rename (Windows cannot do that), so the new name may still be lost. It is off by
    /// default, and only applies to tiles written afterwards. The history file is flushed on
    /// every save, but it is only written when `save` is called, so work since the last save
    /// can still be lost.
    pub fn set_sync_tiles(&self, on: bool) -> Result<(), StoreError> {
        self.set_tile_sync(if on {
            TileSync::EveryTile
        } else {
            TileSync::Off
        })
    }

    /// Choose when tile files are flushed to disk: never, as each is written, or all at once
    /// as part of `save`. `AtSave` keeps a list of the tile files written since the last save
    /// and flushes them just before the history file is written, so a saved history never
    /// names a tile file that was not flushed. It is cheaper than `EveryTile`, because the
    /// wait happens once per save instead of once per tile. The same limits apply as for
    /// `set_sync_tiles`: the folder is not synced, and work since the last save can be lost.
    /// A list that is waiting stays until the next save, also if the mode is changed.
    pub fn set_tile_sync(&self, mode: TileSync) -> Result<(), StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.set_tile_sync(mode);
        Ok(())
    }

    /// Choose how the pixels of tile files written from now on are stored: as they are
    /// (`Codec::Raw`, the default) or run-length coded (`Codec::Rle`, smaller when a tile has
    /// flat areas). Tiles in RAM stay uncompressed, and files already on disk are not changed.
    /// Files with different methods can sit in one folder; each says how it was written.
    pub fn set_tile_codec(&self, codec: Codec) -> Result<(), StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.set_codec(codec);
        Ok(())
    }

    /// Save the history so the image can be opened again. Commit or discard edits first.
    pub fn save(&self) -> Result<(), StoreError> {
        self.lock()?.save()
    }

    pub fn read_pixel(&self, img_x: u32, img_y: u32) -> Result<[u8; 4], StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.read_pixel(img_x, img_y)
    }

    pub fn write_pixel(
        &self,
        img_x: u32,
        img_y: u32,
        color: [u8; 4],
    ) -> Result<HashMap<(u32, u32), TileId>, StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.write_pixel(img_x, img_y, color)
    }

    pub fn commit_changes(
        &self,
        changes: &HashMap<(u32, u32), TileId>,
    ) -> Result<usize, StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.commit_changes(changes)
    }

    pub fn purge(&self) -> Result<usize, StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.purge()
    }

    pub fn ram_usage(&self) -> Result<usize, StoreError> {
        let inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        Ok(inner.ram_usage())
    }

    pub fn cache_size(&self) -> Result<usize, StoreError> {
        let inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        Ok(inner.cache_size())
    }

    pub fn switch_branch(&self, name: &str) -> Result<(), StoreError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))?;
        inner.switch_branch(name)
    }

    pub fn create_branch(&self, from: &str, to: &str) -> Result<(), StoreError> {
        self.lock()?.create_branch(from, to)
    }

    pub fn delete_branch(&self, name: &str) -> Result<(), StoreError> {
        self.lock()?.delete_branch(name)
    }

    /// Step the current branch back one commit.
    pub fn undo(&self) -> Result<(), StoreError> {
        self.lock()?.undo()
    }

    /// Step the current branch forward one commit.
    pub fn redo(&self) -> Result<(), StoreError> {
        self.lock()?.redo()
    }

    /// Throw away the edits made since the last commit.
    pub fn discard_pending(&self) -> Result<(), StoreError> {
        self.lock()?.discard_pending();
        Ok(())
    }

    pub fn current_branch(&self) -> Result<String, StoreError> {
        Ok(self.lock()?.current_branch_name())
    }

    /// All branch names, sorted.
    pub fn branch_names(&self) -> Result<Vec<String>, StoreError> {
        Ok(self.lock()?.branch_names())
    }

    fn lock(&self) -> Result<MutexGuard<'_, StoreInner>, StoreError> {
        self.inner
            .lock()
            .map_err(|e| StoreError::CacheError(e.to_string()))
    }
}
