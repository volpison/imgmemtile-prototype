// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

use std::fmt;
// No imports needed — we only use crc32fast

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

    /// Serialize tile to bytes: [16-byte id][32-bit width LE][32-bit height LE][pixel data][4-byte CRC32]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(16 + 4 + 4 + self.data.len() + 4);
        buf.extend_from_slice(&self.id.0);
        buf.extend_from_slice(&self.width.to_le_bytes());
        buf.extend_from_slice(&self.height.to_le_bytes());
        buf.extend_from_slice(&self.data);
        let crc = crc32fast::hash(&self.data);
        buf.extend_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Deserialize tile from bytes. Returns error if checksum fails or data is corrupt.
    pub fn from_bytes(data: &[u8], expected_id: &TileId) -> Result<Self, String> {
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
        bytes[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        bytes[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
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
        // Flip a byte in the pixel data (offset 24, first pixel byte).
        bytes[24] ^= 0xff;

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
}
