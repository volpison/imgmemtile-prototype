// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! How the pixels of a tile are stored inside a tile file.
//!
//! Pure functions: bytes in, bytes out. Nothing here touches the disk.
//!
//! `Rle` repeats-of-whole-pixels coding (4 bytes at a time, RGBA8). Each step starts with one
//! control byte `c`:
//! - `c` from 0 to 127: a literal run, the next `c + 1` pixels are copied as they are;
//! - `c` from 128 to 255: the next single pixel is repeated `c - 128 + 2` times (2 to 129).
//!
//! It is a simple baseline, to see how far the cheapest method goes before adding a crate.
//! Painted tiles with flat or empty areas shrink a lot; photographic noise does not (and a
//! tile that would not shrink is stored raw).

/// The way the pixels are stored in a tile file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Codec {
    /// The pixels as they are.
    #[default]
    Raw,
    /// Runs of equal pixels (see the module text).
    Rle,
}

impl Codec {
    /// The number stored in the tile file header.
    pub fn id(self) -> u8 {
        match self {
            Codec::Raw => 0,
            Codec::Rle => 1,
        }
    }

    pub fn from_id(id: u8) -> Option<Codec> {
        match id {
            0 => Some(Codec::Raw),
            1 => Some(Codec::Rle),
            _ => None,
        }
    }
}

const PIXEL: usize = 4;
const MAX_LITERAL: usize = 128;
const MAX_REPEAT: usize = 129;

/// Run-length encode RGBA8 pixels. `data.len()` must be a multiple of 4.
pub fn rle_encode(data: &[u8]) -> Vec<u8> {
    debug_assert!(data.chunks_exact(PIXEL).remainder().is_empty());
    let count = data.len() / PIXEL;
    let px = |i: usize| &data[i * PIXEL..i * PIXEL + PIXEL];
    let mut out = Vec::new();
    let mut i = 0;
    while i < count {
        // How many equal pixels start here?
        let mut run = 1;
        while i + run < count && run < MAX_REPEAT && px(i + run) == px(i) {
            run += 1;
        }
        if run >= 2 {
            out.push(128 + (run - 2) as u8);
            out.extend_from_slice(px(i));
            i += run;
            continue;
        }
        // A literal run lasts until two equal pixels in a row start (or the limit).
        let start = i;
        i += 1;
        while i < count && i - start < MAX_LITERAL && !(i + 1 < count && px(i) == px(i + 1)) {
            i += 1;
        }
        out.push((i - start - 1) as u8);
        out.extend_from_slice(&data[start * PIXEL..i * PIXEL]);
    }
    out
}

/// Undo `rle_encode`. `expected_len` is the number of bytes the pixels must have; the output
/// never grows past it, so damaged input cannot use up memory.
pub fn rle_decode(data: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(expected_len);
    let mut i = 0;
    while i < data.len() {
        let c = data[i] as usize;
        i += 1;
        if c < 128 {
            let len = (c + 1) * PIXEL;
            let chunk = data
                .get(i..i + len)
                .ok_or("compressed tile data is cut off")?;
            if out.len() + len > expected_len {
                return Err("compressed tile data is longer than the tile".to_string());
            }
            out.extend_from_slice(chunk);
            i += len;
        } else {
            let times = c - 128 + 2;
            let pixel = data
                .get(i..i + PIXEL)
                .ok_or("compressed tile data is cut off")?;
            if out.len() + times * PIXEL > expected_len {
                return Err("compressed tile data is longer than the tile".to_string());
            }
            for _ in 0..times {
                out.extend_from_slice(pixel);
            }
            i += PIXEL;
        }
    }
    if out.len() != expected_len {
        return Err("compressed tile data is shorter than the tile".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8]) -> usize {
        let packed = rle_encode(data);
        assert_eq!(rle_decode(&packed, data.len()).unwrap(), data);
        packed.len()
    }

    #[test]
    fn empty_input_roundtrips() {
        assert_eq!(roundtrip(&[]), 0);
    }

    #[test]
    fn a_flat_tile_becomes_very_small() {
        let data = vec![0u8; 256 * 256 * 4];
        // 65,536 pixels in runs of 129: 509 runs of 5 bytes (the last one is shorter).
        assert!(roundtrip(&data) < 3000);
    }

    #[test]
    fn noise_roundtrips_and_grows_a_little() {
        let mut x = 12345u32;
        let data: Vec<u8> = (0..4000 * 4)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                (x >> 24) as u8
            })
            .collect();
        let size = roundtrip(&data);
        assert!(size > data.len());
        // At most one control byte for every 128 pixels.
        assert!(size <= data.len() + data.len() / (128 * 4) + 1);
    }

    #[test]
    fn mixed_runs_and_literals_roundtrip() {
        let mut data = Vec::new();
        for n in 0..1000u32 {
            let p = if n % 7 < 3 {
                [9, 9, 9, 255]
            } else {
                [n as u8, (n >> 8) as u8, 1, 2]
            };
            for _ in 0..(1 + n % 5) {
                data.extend_from_slice(&p);
            }
        }
        roundtrip(&data);
    }

    #[test]
    fn runs_longer_than_the_limits_roundtrip() {
        let mut data = vec![7u8; 1000 * 4];
        data.extend((0..300u32).flat_map(|n| [n as u8, (n >> 3) as u8, n as u8 ^ 0x55, 1]));
        roundtrip(&data);
    }

    #[test]
    fn damaged_input_is_an_error() {
        // Cut off in the middle of a literal run.
        assert!(rle_decode(&[1, 1, 2, 3, 4], 8).is_err());
        // Cut off in the middle of a repeated pixel.
        assert!(rle_decode(&[130, 1, 2], 16).is_err());
        // More pixels than the tile has.
        assert!(rle_decode(&[255, 1, 2, 3, 4], 16).is_err());
        assert!(rle_decode(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8).is_err());
        // Fewer pixels than the tile has.
        assert!(rle_decode(&[0, 1, 2, 3, 4], 8).is_err());
    }

    #[test]
    fn codec_ids_roundtrip_and_unknown_ids_are_none() {
        for codec in [Codec::Raw, Codec::Rle] {
            assert_eq!(Codec::from_id(codec.id()), Some(codec));
        }
        assert_eq!(Codec::from_id(200), None);
    }
}
