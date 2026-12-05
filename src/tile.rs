use std::fmt;

/// A tile identifier: 32-byte SHA-256 digest stored as 16 hex chars.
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

    /// Return the pixel at (px, py) relative to the tile's top-left.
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

    /// Set the pixel at (px, py) relative to the tile's top-left.
    pub fn set_pixel(&mut self, px: u32, py: u32, color: [u8; 4]) {
        assert!(px < self.width && py < self.height);
        let offset = ((py * self.width + px) * 4) as usize;
        self.data[offset..offset + 4].copy_from_slice(&color);
    }

    /// Return the tile's size in bytes.
    pub fn size_bytes(&self) -> usize {
        self.data.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}