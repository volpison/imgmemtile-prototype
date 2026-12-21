// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use std::fmt;

use crate::codec::{rle_decode, rle_encode, Codec};

/// The first 8 bytes of a version 2 tile file.
const MAGIC: &[u8; 8] = b"TILEUNDO";
/// The tile file format this program writes. Version 1 (no magic, raw pixels only) is still read.
const FORMAT_VERSION: u32 = 2;
/// Bytes before the pixels in a version 2 file.
const V2_HEADER: usize = 44;
/// The most a run-length coded pixel can grow when unpacked: 5 stored bytes (control byte and
/// pixel) give at most 129 pixels = 516 bytes. Used to refuse a header that claims far more
/// pixels than the file can hold.
const MAX_RLE_EXPANSION: usize = 104;

/// A tile identifier: 16 bytes, shown as 32 hex characters. The store hands them out from a
/// counter, so two tiles never share one. All zeros means "no tile yet" and is never used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileId(pub [u8; 16]);

impl fmt::Display for TileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in &self.0 {
            write!(f, "{:02x}", byte)?;
        }
        Ok(())
    }
}

/// A single tile's raw pixel bytes (RGBA8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub id: TileId,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Tile {
    pub fn new(id: TileId, x: u32, y: u32, width: u32, height: u32) -> Self {
        let len = (width * height * 4) as usize;
        Self {
            id,
            x,
            y,
            width,
            height,
            data: vec![0u8; len],
        }
    }

    pub fn pixel(&self, px: u32, py: u32) -> [u8; 4] {
        assert!(px < self.width && py < self.height);
        let offset = ((py * self.width + px) * 4) as usize;
        [
            self.data[offset],
            self.data[offset + 1],
            self.data[offset + 2],
            self.data[offset + 3],
        ]
    }

    pub fn set_pixel(&mut self, px: u32, py: u32, color: [u8; 4]) {
        assert!(px < self.width && py < self.height);
        let offset = ((py * self.width + px) * 4) as usize;
        self.data[offset..offset + 4].copy_from_slice(&color);
    }

    pub fn size_bytes(&self) -> usize {
        self.data.len()
    }

    /// Serialize the tile with its pixels as they are (`Codec::Raw`). See `to_bytes_with`.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_bytes_with(Codec::Raw)
    }

    /// Serialize the tile to the tile file layout (version 2, see `docs/technical/file-format.md`):
    /// magic, format version, codec, tile ID, width, height, stored length, stored pixels,
    /// CRC32 of the pixels. If the codec would not make the pixels smaller, they are stored
    /// raw, and the header says so.
    pub fn to_bytes_with(&self, codec: Codec) -> Vec<u8> {
        let packed = match codec {
            Codec::Raw => None,
            Codec::Rle => Some(rle_encode(&self.data)).filter(|p| p.len() < self.data.len()),
        };
        let (used, payload): (Codec, &[u8]) = match &packed {
            Some(p) => (Codec::Rle, p),
            None => (Codec::Raw, &self.data),
        };
        let mut buf = Vec::with_capacity(V2_HEADER + payload.len() + 4);
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        buf.push(used.id());
        buf.extend_from_slice(&[0, 0, 0]);
        buf.extend_from_slice(&self.id.0);
        buf.extend_from_slice(&self.width.to_le_bytes());
        buf.extend_from_slice(&self.height.to_le_bytes());
        buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(payload);
        let crc = crc32fast::hash(&self.data);
        buf.extend_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Deserialize a tile file. Reads version 2 and the older version 1 (raw pixels, no magic).
    /// Returns an error if the file is damaged, or was written by a newer version.
    ///
    /// The size comes from the file itself. A run-length coded file can unpack to at most 104
    /// times its own length, so the memory used is bounded by the file, but for bytes from an
    /// untrusted source use `from_bytes_sized` with the size you expect.
    pub fn from_bytes(data: &[u8], expected_id: &TileId) -> Result<Self, String> {
        Self::from_bytes_sized(data, expected_id, None)
    }

    /// Like `from_bytes`, and with `Some((width, height))` a file of another size is refused as
    /// soon as the header has been read, before any pixels are unpacked. The store uses this,
    /// so a damaged or foreign file cannot make it unpack a huge tile only to refuse it.
    pub fn from_bytes_sized(
        data: &[u8],
        expected_id: &TileId,
        size: Option<(u32, u32)>,
    ) -> Result<Self, String> {
        // A version 2 file starts with the magic. Anything else is read as version 1, which
        // starts with the tile ID (any ID that was valid then still reads).
        // A version 1 file whose ID is exactly what is expected is version 1, even if that ID
        // happens to start with the magic (a version 2 file has the format version there).
        let is_v1_for_this_id = data.len() >= 16 && data[..16] == expected_id.0;
        if data.len() >= MAGIC.len() && &data[..MAGIC.len()] == MAGIC && !is_v1_for_this_id {
            Self::from_bytes_v2(data, expected_id, size)
        } else {
            Self::from_bytes_v1(data, expected_id, size)
        }
    }

    fn from_bytes_v2(
        data: &[u8],
        expected_id: &TileId,
        size: Option<(u32, u32)>,
    ) -> Result<Self, String> {
        // Header, and the CRC at the end.
        if data.len() < V2_HEADER + 4 {
            return Err("data too short for tile".to_string());
        }
        let version = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
        if version > FORMAT_VERSION {
            return Err(format!(
                "this tile file has format version {version}, which is newer than this program understands ({FORMAT_VERSION}); use a newer version of the program"
            ));
        }
        if version != FORMAT_VERSION || data[13..16] != [0, 0, 0] {
            return Err("tile file header is damaged".to_string());
        }
        let codec = Codec::from_id(data[12]).ok_or_else(|| {
            format!(
                "this tile file uses storage method {}, which this program does not know; it may come from a newer version",
                data[12]
            )
        })?;
        if data[16..32] != expected_id.0 {
            return Err("tile ID mismatch".to_string());
        }
        let width = u32::from_le_bytes([data[32], data[33], data[34], data[35]]);
        let height = u32::from_le_bytes([data[36], data[37], data[38], data[39]]);
        Self::check_size(width, height, size)?;
        let stored_len = u32::from_le_bytes([data[40], data[41], data[42], data[43]]) as usize;
        let content_end = data.len() - 4;
        // `content_end` is at least `V2_HEADER` (checked above); no addition that could overflow.
        if stored_len != content_end - V2_HEADER {
            return Err(format!(
                "tile data length {} does not match the length in its header",
                content_end - V2_HEADER
            ));
        }
        let stored = &data[V2_HEADER..content_end];
        let pixel_len = Self::pixel_len(width, height)?;
        // The pixels cannot be more than the file can hold, so a damaged size cannot make the
        // program ask for a huge amount of memory.
        let most = match codec {
            Codec::Raw => stored.len(),
            Codec::Rle => stored.len().saturating_mul(MAX_RLE_EXPANSION),
        };
        if pixel_len > most {
            return Err("tile size in its header does not fit the data in the file".to_string());
        }
        let pixels = match codec {
            Codec::Raw => {
                if stored.len() != pixel_len {
                    return Err(format!(
                        "tile data length {} does not match the size in its header",
                        stored.len()
                    ));
                }
                stored.to_vec()
            }
            Codec::Rle => rle_decode(stored, pixel_len)?,
        };
        let stored_crc = u32::from_le_bytes([
            data[content_end],
            data[content_end + 1],
            data[content_end + 2],
            data[content_end + 3],
        ]);
        if stored_crc != crc32fast::hash(&pixels) {
            return Err("CRC mismatch — tile data is corrupt".to_string());
        }
        Ok(Tile {
            id: *expected_id,
            x: 0,
            y: 0,
            width,
            height,
            data: pixels,
        })
    }

    fn check_size(width: u32, height: u32, size: Option<(u32, u32)>) -> Result<(), String> {
        match size {
            Some((w, h)) if (width, height) != (w, h) => Err(format!(
                "it is {width} x {height} pixels, but this image uses {w} x {h}"
            )),
            _ => Ok(()),
        }
    }

    /// Bytes of pixels for a size from a header, without overflow.
    fn pixel_len(width: u32, height: u32) -> Result<usize, String> {
        u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or_else(|| "tile size in its header is too large".to_string())
    }

    fn from_bytes_v1(
        data: &[u8],
        expected_id: &TileId,
        size: Option<(u32, u32)>,
    ) -> Result<Self, String> {
        // Minimum: 16 (id) + 4 (width) + 4 (height) + 4 (crc) = 28
        if data.len() < 28 {
            return Err("data too short for tile".to_string());
        }

        // Verify ID stored in file matches expected.
        let file_id_bytes = &data[..16];
        if file_id_bytes != &expected_id.0 {
            return Err("tile ID mismatch".to_string());
        }

        let width = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
        let height = u32::from_le_bytes([data[20], data[21], data[22], data[23]]);
        Self::check_size(width, height, size)?;

        let content_end = data.len() - 4; // last 4 bytes are CRC
        let pixel_data = &data[24..content_end];

        // A damaged header can hold huge sizes, so do this sum without overflow.
        let expected_len = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4));
        if expected_len != Some(pixel_data.len() as u64) {
            return Err(format!(
                "tile data length {} does not match the size in its header",
                pixel_data.len()
            ));
        }

        // Verify CRC.
        let stored_crc = u32::from_le_bytes([
            data[content_end],
            data[content_end + 1],
            data[content_end + 2],
            data[content_end + 3],
        ]);
        let computed_crc = crc32fast::hash(pixel_data);
        if stored_crc != computed_crc {
            return Err("CRC mismatch — tile data is corrupt".to_string());
        }

        Ok(Tile {
            id: *expected_id,
            x: 0,
            y: 0,
            width,
            height,
            data: pixel_data.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_size_in_the_header_is_an_error_not_a_crash() {
        let id = TileId([1u8; 16]);
        let mut bytes = Tile::new(id, 0, 0, 4, 4).to_bytes();
        bytes[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        bytes[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Tile::from_bytes(&bytes, &id).is_err());
    }

    #[test]
    fn tile_roundtrip() {
        let id = TileId([0u8; 16]);
        let mut t = Tile::new(id, 0, 0, 4, 4);
        t.set_pixel(1, 2, [255, 128, 0, 200]);
        assert_eq!(t.pixel(1, 2), [255, 128, 0, 200]);
        assert_eq!(t.pixel(0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn tile_id_display() {
        let id = TileId([0xaa, 0xbb, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(format!("{}", id), "aabb0000000000000000000000000000");
    }

    #[test]
    fn tile_serialization_roundtrip() {
        let id = TileId([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
        let mut t = Tile::new(id, 0, 0, 8, 8);
        t.set_pixel(0, 0, [255, 0, 0, 128]);
        t.set_pixel(7, 7, [0, 255, 0, 64]);

        let bytes = t.to_bytes();
        let loaded = Tile::from_bytes(&bytes, &id).unwrap();

        assert_eq!(loaded.id, id);
        assert_eq!(loaded.width, 8);
        assert_eq!(loaded.height, 8);
        assert_eq!(loaded.pixel(0, 0), [255, 0, 0, 128]);
        assert_eq!(loaded.pixel(7, 7), [0, 255, 0, 64]);
    }

    #[test]
    fn tile_corrupt_crc_fails() {
        let id = TileId([0u8; 16]);
        let t = Tile::new(id, 0, 0, 4, 4);
        let mut bytes = t.to_bytes();
        // Flip a byte in the pixel data (offset 44, first pixel byte).
        bytes[44] ^= 0xff;

        let result = Tile::from_bytes(&bytes, &id);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("CRC"));
    }

    #[test]
    fn tile_too_short_fails() {
        let id = TileId([0u8; 16]);
        let result = Tile::from_bytes(&[0; 10], &id);
        assert!(result.is_err());
    }

    /// A file as version 1 wrote it: ID, width, height, raw pixels, CRC32.
    fn version_1_bytes(tile: &Tile) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&tile.id.0);
        buf.extend_from_slice(&tile.width.to_le_bytes());
        buf.extend_from_slice(&tile.height.to_le_bytes());
        buf.extend_from_slice(&tile.data);
        buf.extend_from_slice(&crc32fast::hash(&tile.data).to_le_bytes());
        buf
    }

    fn counter_id(n: u8) -> TileId {
        let mut id = [0u8; 16];
        id[0] = n;
        TileId(id)
    }

    fn painted(id: TileId) -> Tile {
        let mut t = Tile::new(id, 0, 0, 16, 16);
        for y in 0..8 {
            for x in 0..8 {
                t.set_pixel(x, y, [x as u8 * 30, y as u8 * 30, 9, 255]);
            }
        }
        t
    }

    #[test]
    fn a_version_1_file_with_any_id_is_still_read() {
        // An ID that does not end in zeros was valid in version 1 as well.
        let id = TileId([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
        let t = painted(id);
        let loaded = Tile::from_bytes(&version_1_bytes(&t), &id).unwrap();
        assert_eq!(loaded.data, t.data);
    }

    #[test]
    fn a_version_1_file_whose_id_starts_with_the_magic_is_still_read() {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(MAGIC);
        let id = TileId(bytes);
        let t = painted(id);
        let loaded = Tile::from_bytes(&version_1_bytes(&t), &id).unwrap();
        assert_eq!(loaded.data, t.data);
        // And a version 2 file for the same ID reads too.
        let v2 = t.to_bytes_with(Codec::Rle);
        assert_eq!(Tile::from_bytes(&v2, &id).unwrap().data, t.data);
    }

    #[test]
    fn a_tile_larger_than_the_store_allows_still_roundtrips() {
        let id = counter_id(12);
        let t = Tile::new(id, 0, 0, 1025, 1025);
        for codec in [Codec::Raw, Codec::Rle] {
            let bytes = t.to_bytes_with(codec);
            assert_eq!(Tile::from_bytes(&bytes, &id).unwrap().data, t.data);
        }
    }

    #[test]
    fn a_version_1_file_is_still_read() {
        let id = counter_id(5);
        let t = painted(id);
        let loaded = Tile::from_bytes(&version_1_bytes(&t), &id).unwrap();
        assert_eq!(loaded.data, t.data);
    }

    #[test]
    fn the_rle_codec_roundtrips_and_makes_a_painted_tile_smaller() {
        let id = counter_id(6);
        let t = painted(id);
        let raw = t.to_bytes_with(Codec::Raw);
        let packed = t.to_bytes_with(Codec::Rle);
        assert!(packed.len() < raw.len());
        assert_eq!(Tile::from_bytes(&packed, &id).unwrap().data, t.data);
        assert_eq!(Tile::from_bytes(&raw, &id).unwrap().data, t.data);
    }

    #[test]
    fn a_tile_that_does_not_shrink_is_stored_raw() {
        let id = counter_id(7);
        let mut t = Tile::new(id, 0, 0, 16, 16);
        let mut x = 1u32;
        for b in t.data.iter_mut() {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (x >> 24) as u8;
        }
        let bytes = t.to_bytes_with(Codec::Rle);
        assert_eq!(bytes.len(), t.to_bytes_with(Codec::Raw).len());
        assert_eq!(bytes[12], Codec::Raw.id());
        assert_eq!(Tile::from_bytes(&bytes, &id).unwrap().data, t.data);
    }

    #[test]
    fn a_newer_format_version_is_refused_with_a_clear_message() {
        let id = counter_id(8);
        let mut bytes = painted(id).to_bytes();
        bytes[8..12].copy_from_slice(&3u32.to_le_bytes());
        let error = Tile::from_bytes(&bytes, &id).unwrap_err();
        assert!(error.contains("newer"), "{error}");
    }

    #[test]
    fn an_unknown_codec_is_refused_with_a_clear_message() {
        let id = counter_id(9);
        let mut bytes = painted(id).to_bytes();
        bytes[12] = 77;
        let error = Tile::from_bytes(&bytes, &id).unwrap_err();
        assert!(error.contains("newer"), "{error}");
    }

    #[test]
    fn a_damaged_compressed_tile_is_an_error() {
        let id = counter_id(10);
        let t = painted(id);
        let good = t.to_bytes_with(Codec::Rle);
        assert_eq!(good[12], Codec::Rle.id());
        // A changed byte in the packed data: refused by the decoder or by the checksum.
        let mut bad = good.clone();
        bad[V2_HEADER + 1] ^= 0x5a;
        assert!(Tile::from_bytes(&bad, &id).is_err());
        // Cut off.
        assert!(Tile::from_bytes(&good[..good.len() - 7], &id).is_err());
        // A stored length that disagrees with the file.
        let mut bad = good.clone();
        bad[40] = bad[40].wrapping_add(1);
        assert!(Tile::from_bytes(&bad, &id).is_err());
    }

    #[test]
    fn a_header_that_claims_a_huge_tile_is_refused_without_allocating_it() {
        let id = counter_id(11);
        let mut bytes = painted(id).to_bytes_with(Codec::Rle);
        bytes[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        bytes[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Tile::from_bytes(&bytes, &id).is_err());
    }

    #[test]
    fn a_file_of_another_size_is_refused_before_unpacking() {
        let id = counter_id(13);
        let t = painted(id);
        for codec in [Codec::Raw, Codec::Rle] {
            let bytes = t.to_bytes_with(codec);
            assert!(Tile::from_bytes_sized(&bytes, &id, Some((16, 16))).is_ok());
            let error = Tile::from_bytes_sized(&bytes, &id, Some((32, 32))).unwrap_err();
            assert!(error.contains("16 x 16"), "{error}");
        }
        // A small file that claims 32768 x 32768 pixels is refused by the size check, not
        // by trying to unpack 4 GiB.
        let mut bytes = t.to_bytes_with(Codec::Rle);
        bytes[32..36].copy_from_slice(&32768u32.to_le_bytes());
        bytes[36..40].copy_from_slice(&32768u32.to_le_bytes());
        assert!(Tile::from_bytes_sized(&bytes, &id, Some((16, 16))).is_err());
    }
}
