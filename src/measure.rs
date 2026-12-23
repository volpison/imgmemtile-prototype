// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! The measuring tool: options, a painting workload, and the report.
//!
//! The program itself is `src/bin/measure.rs`. It paints an image that is bigger than the RAM
//! budget, keeps history on branches, saves, reopens, and reports what that cost. It is a test
//! of the store, not part of it: the disk limit here is a limit of the test, and the store has
//! no limit of its own yet.

use crate::codec::Codec;
use crate::error::StoreError;
use crate::store::{StoreConfig, TileStore, TileSync};
use crate::tile::{Tile, TileId};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const KIB: u64 = 1024;
pub const MIB: u64 = 1024 * KIB;
pub const GIB: u64 = 1024 * MIB;

/// Round dabs of this radius (in pixels) make up a stroke.
const DEFAULT_RADIUS: u32 = 10;
/// Dabs per stroke, and the distance between two dabs.
const DEFAULT_DABS: u32 = 20;
/// A stroke starts near the previous one this often (out of 100), as in real painting.
const NEAR_PERCENT: u32 = 70;
const NEAR_DISTANCE: u32 = 300;
/// One painted pixel in this many is remembered, to check the image afterwards.
const SAMPLE_EVERY: u64 = 64;

const COLORS: [[u8; 4]; 6] = [
    [200, 30, 30, 255],
    [30, 160, 40, 255],
    [30, 60, 200, 255],
    [240, 200, 20, 255],
    [140, 40, 160, 255],
    [250, 250, 250, 255],
];

// ---------------------------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------------------------

/// How a stroke looks. The shapes and positions of the strokes are the same for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Brush {
    /// Round dabs of one solid colour with hard edges, as in the first measurements.
    #[default]
    Hard,
    /// Soft edges, a little grain in the opacity and in the colour of every pixel, and
    /// overlapping dabs that build up. Closer to real painting, which has many more
    /// different pixel values and so is harder to compress and costs more disk.
    Soft,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The image is `size` x `size` pixels.
    pub size: u32,
    /// The RAM budget of the tile cache.
    pub ram_bytes: u64,
    /// Where the tile folder is made. The test only uses a new folder inside it.
    pub dir: PathBuf,
    /// The test stops painting when it has written this much.
    pub disk_limit: u64,
    /// One run for each tile size.
    pub tile_sizes: Vec<u32>,
    pub strokes: u32,
    pub branches: u32,
    pub branch_strokes: u32,
    pub seed: u64,
    /// How many remembered pixels to check at the end.
    pub verify: u32,
    pub keep: bool,
    pub skip_reload: bool,
    /// When tile files are flushed to disk (`sync_all`).
    pub tile_sync: TileSync,
    pub brush: Brush,
    /// How the pixels of tile files are stored.
    pub codec: Codec,
    /// Radius of a dab in pixels, and the number of dabs in a stroke. A bigger or longer
    /// stroke touches more tiles, so it costs more disk.
    pub radius: u32,
    pub dabs: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: 16384,
            ram_bytes: 64 * MIB,
            dir: std::env::temp_dir(),
            disk_limit: 2 * GIB,
            tile_sizes: vec![256],
            strokes: 1000,
            branches: 5,
            branch_strokes: 100,
            seed: 1,
            verify: 2000,
            keep: false,
            skip_reload: false,
            tile_sync: TileSync::Off,
            brush: Brush::Hard,
            codec: Codec::Raw,
            radius: DEFAULT_RADIUS,
            dabs: DEFAULT_DABS,
        }
    }
}

pub enum Command {
    Help,
    Run(Options),
}

pub const HELP: &str = "\
measure: paints an image bigger than the RAM budget and reports what it cost.

Usage: measure [options]

  --size N            the image is N x N pixels            (default 16384)
  --ram SIZE          RAM budget of the tile cache         (default 64MiB)
  --dir FOLDER        where to make the tile folder        (default: the system temp folder)
                      Use a full path, for example D:\\bench or /mnt/disk/bench.
                      Only a new folder inside it is used, and it is removed at the end.
  --disk-limit SIZE   stop painting after writing this much (default 2GiB)
  --tile N[,N...]     tile size(s) in pixels, 16 to 1024   (default 256)
  --strokes N         strokes painted on master            (default 1000)
  --branches N        branches made afterwards             (default 5)
  --branch-strokes N  strokes painted on each branch       (default 100)
  --verify N          pixels to check at the end           (default 2000)
  --seed N            starts the pseudo-random strokes     (default 1)
  --radius N          radius of a dab in pixels, 2 to 200      (default 10)
  --dabs N            dabs in a stroke, 1 to 2000              (default 20)
  --brush hard|soft   hard: solid round dabs (the first measurements);
                      soft: soft edges and grain, like real painting   (default hard)
  --codec raw|rle     how tile files store their pixels: as they are, or run-length coded
                      (default raw). Use --brush soft, or the result means little.
  --keep              do not remove the tile folder at the end
  --sync-tiles        flush every tile file to disk as it is written (slow, safer)
  --sync-at-save      flush the tile files all together when the image is saved, before
                      the history file is written (needs the save, so not with --skip-reload)
                      Run with and without these options to see what they cost.
  --skip-reload       do not save, close and reopen the image
  --help              show this text

SIZE is a number of bytes, or a number with KiB, MiB or GiB (KB, MB and GB mean the same).
Use a release build: `cargo run --release --bin measure -- --size 16384`.
A debug build is many times slower and says nothing about speed.
";

/// A size such as `64MiB`, `2GiB`, `512 KB` or `1048576`.
pub fn parse_size(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    let (number, unit) = text.split_at(digits);
    let number: u64 = number
        .parse()
        .map_err(|_| format!("\"{text}\" is not a size. Write it like 64MiB or 2GiB."))?;
    let factor = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => KIB,
        "m" | "mb" | "mib" => MIB,
        "g" | "gb" | "gib" => GIB,
        _ => {
            return Err(format!(
                "\"{text}\" is not a size. Write it like 64MiB or 2GiB."
            ))
        }
    };
    number
        .checked_mul(factor)
        .ok_or_else(|| format!("\"{text}\" is too big."))
}

fn parse_number(flag: &str, text: &str) -> Result<u64, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{flag} needs a whole number, not \"{text}\"."))
}

/// A whole number that must fit in 32 bits; bigger values are refused, never cut down.
fn parse_u32(flag: &str, text: &str) -> Result<u32, String> {
    let n = parse_number(flag, text)?;
    u32::try_from(n).map_err(|_| format!("{flag} {n} is too big."))
}

pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let mut options = Options::default();
    let mut sync_flags = 0;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        i += 1;

        // `--flag value` and `--flag=value` both work.
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            let v = args
                .get(i)
                .ok_or_else(|| format!("{name} needs a value. Run with --help."))?;
            i += 1;
            Ok(v.clone())
        };

        // Options that take no value refuse one, so `--keep=false` is not read as `--keep`.
        if inline.is_some()
            && matches!(
                flag,
                "--help" | "--keep" | "--skip-reload" | "--sync-tiles" | "--sync-at-save"
            )
        {
            return Err(format!("{flag} takes no value. Run with --help."));
        }
        match flag {
            "--help" | "-h" => return Ok(Command::Help),
            "--keep" => options.keep = true,
            "--skip-reload" => options.skip_reload = true,
            "--sync-tiles" | "--sync-at-save" => {
                sync_flags += 1;
                if sync_flags > 1 {
                    return Err(
                        "Use only one of --sync-tiles and --sync-at-save, once.".to_string()
                    );
                }
                options.tile_sync = if flag == "--sync-tiles" {
                    TileSync::EveryTile
                } else {
                    TileSync::AtSave
                };
            }
            "--size" => options.size = parse_u32(flag, &value(flag)?)?,
            "--ram" => options.ram_bytes = parse_size(&value(flag)?)?,
            "--disk-limit" => options.disk_limit = parse_size(&value(flag)?)?,
            "--dir" => options.dir = PathBuf::from(value(flag)?),
            "--tile" => {
                let list = value(flag)?;
                options.tile_sizes = list
                    .split(',')
                    .map(|t| parse_u32(flag, t))
                    .collect::<Result<_, _>>()?;
            }
            "--strokes" => options.strokes = parse_u32(flag, &value(flag)?)?,
            "--branches" => options.branches = parse_u32(flag, &value(flag)?)?,
            "--branch-strokes" => options.branch_strokes = parse_u32(flag, &value(flag)?)?,
            "--verify" => options.verify = parse_u32(flag, &value(flag)?)?,
            "--seed" => options.seed = parse_number(flag, &value(flag)?)?,
            "--radius" => options.radius = parse_u32(flag, &value(flag)?)?,
            "--dabs" => options.dabs = parse_u32(flag, &value(flag)?)?,
            "--codec" => {
                options.codec = match value(flag)?.trim().to_ascii_lowercase().as_str() {
                    "raw" => Codec::Raw,
                    "rle" => Codec::Rle,
                    other => return Err(format!("--codec must be raw or rle, not \"{other}\".")),
                }
            }
            "--brush" => {
                options.brush = match value(flag)?.trim().to_ascii_lowercase().as_str() {
                    "hard" => Brush::Hard,
                    "soft" => Brush::Soft,
                    other => return Err(format!("--brush must be hard or soft, not \"{other}\".")),
                }
            }
            _ => return Err(format!("Unknown option {flag}. Run with --help.")),
        }
    }
    options.check()?;
    Ok(Command::Run(options))
}

impl Options {
    /// Refuse settings that make no sense, with a message that says what to change.
    pub fn check(&self) -> Result<(), String> {
        if self.tile_sync == TileSync::AtSave && self.skip_reload {
            return Err(
                "--sync-at-save needs the save, so it cannot be used with --skip-reload."
                    .to_string(),
            );
        }
        if !self.dir.is_absolute() {
            return Err(format!(
                "--dir must be a full path, for example D:\\bench or /mnt/disk/bench. \
                 \"{}\" is not one (a drive letter alone, like E:, is not a folder).",
                self.dir.display()
            ));
        }
        if self.size < 64 || self.size > 65536 {
            return Err("--size must be between 64 and 65536.".to_string());
        }
        if self.tile_sizes.is_empty() {
            return Err("--tile needs at least one size.".to_string());
        }
        let mut seen = std::collections::HashSet::new();
        for &tile in &self.tile_sizes {
            if !seen.insert(tile) {
                return Err(format!(
                    "--tile {tile} is listed twice. List each tile size once."
                ));
            }
            if !(16..=1024).contains(&tile) {
                return Err(format!("--tile {tile}: tile sizes go from 16 to 1024."));
            }
            if tile > self.size {
                return Err(format!(
                    "--tile {tile} is bigger than the image ({} pixels).",
                    self.size
                ));
            }
        }
        if self.ram_bytes < 64 * KIB {
            return Err("--ram must be at least 64KiB.".to_string());
        }
        if self.disk_limit < MIB {
            return Err("--disk-limit must be at least 1MiB.".to_string());
        }
        if !(2..=200).contains(&self.radius) {
            return Err("--radius must be between 2 and 200.".to_string());
        }
        if self.radius * 2 >= self.size {
            return Err("--radius is too big for this image size.".to_string());
        }
        if !(1..=2000).contains(&self.dabs) {
            return Err("--dabs must be between 1 and 2000.".to_string());
        }
        if self.strokes == 0 {
            return Err("--strokes must be at least 1.".to_string());
        }
        if self.branches > 0 && self.branch_strokes == 0 {
            return Err("--branch-strokes must be at least 1 when there are branches.".to_string());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// The workload
// ---------------------------------------------------------------------------------------------

/// A small pseudo-random generator, so a run can be repeated exactly.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let state = seed ^ 0x9E37_79B9_7F4A_7C15;
        Self(if state == 0 { 1 } else { state })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number from 0 up to, not including, `n`.
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() % u64::from(n.max(1))) as u32
    }
}

const DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// The dab positions of one stroke. It starts near `previous` most of the time, so some tiles
/// are painted again and again, and it wanders in a gently turning line. Only whole numbers
/// are used, so the same seed gives the same strokes on every system.
pub fn plan_stroke(
    rng: &mut Rng,
    size: u32,
    previous: (i32, i32),
    dab_count: u32,
    radius: u32,
) -> Vec<(i32, i32)> {
    // Dabs are spaced at 60% of the radius (6 pixels for the default radius of 10).
    let step = (radius as i32 * 3 / 5).max(2);
    let max = size as i32 - 1;
    let (mut x, mut y) = if rng.below(100) < NEAR_PERCENT {
        let spread = NEAR_DISTANCE * 2 + 1;
        (
            previous.0 + rng.below(spread) as i32 - NEAR_DISTANCE as i32,
            previous.1 + rng.below(spread) as i32 - NEAR_DISTANCE as i32,
        )
    } else {
        (rng.below(size) as i32, rng.below(size) as i32)
    };
    x = x.clamp(0, max);
    y = y.clamp(0, max);

    let mut direction = rng.below(8) as usize;
    let mut dabs = Vec::with_capacity(dab_count as usize);
    for _ in 0..dab_count {
        dabs.push((x, y));
        // Turn one step left, none, or one step right.
        direction = (direction + 7 + rng.below(3) as usize) % 8;
        let (dx, dy) = DIRECTIONS[direction];
        x = (x + dx * step).clamp(0, max);
        y = (y + dy * step).clamp(0, max);
    }
    dabs
}

/// The pixels that were remembered while painting, to check the image afterwards. Not every
/// painted pixel is kept, because the image is meant to be bigger than the memory.
#[derive(Clone, Default)]
pub struct Model {
    sampled: HashMap<(u32, u32), [u8; 4]>,
}

impl Model {
    fn remember(&mut self, x: u32, y: u32, color: [u8; 4]) {
        let key = u64::from(x).wrapping_mul(73_856_093) ^ u64::from(y).wrapping_mul(19_349_663);
        if key % SAMPLE_EVERY == 0 {
            self.sampled.insert((x, y), color);
        }
    }

    /// Up to `count` remembered pixels, spread over all of them, always the same ones.
    fn pick(&self, count: u32) -> Vec<((u32, u32), [u8; 4])> {
        let mut all: Vec<_> = self.sampled.iter().map(|(&p, &c)| (p, c)).collect();
        all.sort_by_key(|(p, _)| *p);
        let stride = (all.len() / count.max(1) as usize).max(1);
        all.into_iter()
            .step_by(stride)
            .take(count as usize)
            .collect()
    }
}

/// A fixed mix of two numbers and a seed, so grain is the same on every system.
fn grain(x: u32, y: u32, seed: u64) -> u32 {
    let mut h = u64::from(x).wrapping_mul(0x9E37_79B1_85EB_CA87)
        ^ u64::from(y).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 32;
    h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^= h >> 32;
    h as u32
}

/// The pixels of one soft stroke: every dab fades from full opacity in the middle to none at
/// the edge, dabs that overlap build up, and the opacity and each colour channel get a little
/// grain. Only whole numbers are used. Pixels are written over what was there (they are not
/// blended with it), which is a simplification; what matters for disk use is that the pixel
/// values are varied.
pub fn soft_pixels(
    dabs: &[(i32, i32)],
    color: [u8; 4],
    size: u32,
    seed: u64,
    radius: u32,
) -> Vec<((u32, u32), [u8; 4])> {
    let radius = radius as i32;
    let r2 = radius * radius;
    let mut coverage: HashMap<(u32, u32), u32> = HashMap::new();
    for &(cx, cy) in dabs {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let (x, y) = (cx + dx, cy + dy);
                let d2 = dx * dx + dy * dy;
                if d2 > r2 || x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
                    continue;
                }
                // 255 in the middle, 0 at the edge, falling off smoothly.
                let t = (255 * (r2 - d2) / r2) as u32;
                let a = t * t / 255;
                let acc = coverage.entry((x as u32, y as u32)).or_insert(0);
                *acc = *acc + a - *acc * a / 255;
            }
        }
    }

    let mut pixels: Vec<_> = coverage
        .into_iter()
        .filter(|&(_, acc)| acc > 0)
        .map(|((x, y), acc)| {
            let g = grain(x, y, seed);
            // Opacity between 75% and 100% of the build-up, colour channels +/- 8.
            let alpha = (acc * (192 + (g & 63)) / 255).min(255) as u8;
            let jitter = |channel: u8, shift: u32| {
                (i32::from(channel) + ((g >> shift) & 15) as i32 - 8).clamp(0, 255) as u8
            };
            (
                (x, y),
                [
                    jitter(color[0], 8),
                    jitter(color[1], 12),
                    jitter(color[2], 16),
                    alpha,
                ],
            )
        })
        .collect();
    // The order of a hash map is not fixed; the order of writing must be.
    pixels.sort_unstable_by_key(|(p, _)| *p);
    pixels
}

/// Paint one stroke and commit it. Returns the number of tiles it wrote.
fn paint_stroke(
    store: &TileStore,
    dabs: &[(i32, i32)],
    color: [u8; 4],
    options: &Options,
    model: &mut Model,
    store_ram_peak: &mut u64,
) -> Result<usize, StoreError> {
    let (size, brush, seed) = (options.size, options.brush, options.seed);
    let radius = options.radius as i32;
    let mut changes: HashMap<(u32, u32), TileId> = HashMap::new();
    match brush {
        Brush::Hard => {
            for &(cx, cy) in dabs {
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        let (x, y) = (cx + dx, cy + dy);
                        if dx * dx + dy * dy > radius * radius
                            || x < 0
                            || y < 0
                            || x >= size as i32
                            || y >= size as i32
                        {
                            continue;
                        }
                        changes.extend(store.write_pixel(x as u32, y as u32, color)?);
                        model.remember(x as u32, y as u32, color);
                    }
                }
            }
        }
        Brush::Soft => {
            for ((x, y), pixel) in soft_pixels(dabs, color, size, seed, options.radius) {
                changes.extend(store.write_pixel(x, y, pixel)?);
                model.remember(x, y, pixel);
            }
        }
    }
    // Edits wait in RAM until the commit, so this is the high point of the stroke.
    *store_ram_peak = (*store_ram_peak).max(store.ram_usage()? as u64);
    store.commit_changes(&changes)?;
    Ok(changes.len())
}

// ---------------------------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Checkpoint {
    pub strokes: u32,
    pub tiles_written: u64,
    pub disk_bytes: u64,
    pub secs: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Verification {
    pub checked: u32,
    pub wrong: u32,
    pub first_problem: Option<String>,
    pub secs: f64,
}

#[derive(Debug, Clone, Default)]
pub struct TileRun {
    pub tile_size: u32,
    /// Size of one full tile file on disk.
    pub tile_file_bytes: u64,
    pub checkpoints: Vec<Checkpoint>,
    pub paint_secs: f64,
    /// Highest RAM use of the tile cache that the store reported.
    pub store_ram_peak: u64,
    /// Highest memory of the whole program when this run ended. The system only keeps one
    /// running maximum, so a later run can only show the same number or a higher one.
    pub process_peak: Option<u64>,
    /// Set when the disk limit stopped painting: the stroke it stopped at.
    pub stopped_at: Option<u32>,
    pub branches_made: u32,
    /// Strokes really painted on all branches together (fewer than asked if the limit stopped it).
    pub branch_strokes_done: u32,
    /// True if the disk limit stopped the branches before all of them were finished.
    pub branch_partial: bool,
    pub branch_tiles_written: u64,
    pub branch_bytes: u64,
    pub branch_secs: f64,
    pub bytes_before_purge: u64,
    pub scanned_bytes: u64,
    pub scanned_files: u64,
    pub save_secs: Option<f64>,
    pub open_secs: Option<f64>,
    pub first_read_secs: Option<f64>,
    pub verification: Verification,
    pub purged_files: u64,
    pub purged_bytes: u64,
    pub purge_secs: f64,
    pub after_purge: Verification,
}

pub struct Results {
    pub runs: Vec<TileRun>,
}

impl Results {
    /// True if every checked pixel was right.
    pub fn ok(&self) -> bool {
        self.runs
            .iter()
            .all(|r| r.verification.wrong == 0 && r.after_purge.wrong == 0)
    }
}

/// Removes the test's own folder, also when something goes wrong, unless it is to be kept.
struct FolderGuard {
    path: PathBuf,
    keep: bool,
}

impl Drop for FolderGuard {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// The total size and number of the tile files in a folder.
pub fn scan_folder(path: &Path) -> std::io::Result<(u64, u64)> {
    let (mut bytes, mut files) = (0, 0);
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".bin") && !name.starts_with(".tmp_") {
            bytes += entry.metadata()?.len();
            files += 1;
        }
    }
    Ok((bytes, files))
}

fn checkpoint_strokes(total: u32) -> Vec<u32> {
    let mut points = Vec::new();
    let mut n = 10u32;
    while n < total {
        points.push(n);
        n = n.saturating_mul(10);
    }
    points.push(total);
    points
}

fn verify(store: &TileStore, models: &[(String, Model)], count: u32) -> Verification {
    let started = Instant::now();
    let mut result = Verification::default();
    for (branch, model) in models {
        if let Err(e) = store.switch_branch(branch) {
            result.wrong += 1;
            result
                .first_problem
                .get_or_insert(format!("cannot switch to {branch}: {e}"));
            continue;
        }
        for ((x, y), expected) in model.pick(count) {
            result.checked += 1;
            match store.read_pixel(x, y) {
                Ok(found) if found == expected => {}
                Ok(found) => {
                    result.wrong += 1;
                    result.first_problem.get_or_insert(format!(
                        "{branch}: pixel ({x}, {y}) is {found:?}, expected {expected:?}"
                    ));
                }
                Err(e) => {
                    result.wrong += 1;
                    result
                        .first_problem
                        .get_or_insert(format!("{branch}: pixel ({x}, {y}): {e}"));
                }
            }
        }
    }
    result.secs = started.elapsed().as_secs_f64();
    result
}

fn describe(e: StoreError) -> String {
    e.to_string()
}

/// Run the whole test once for every tile size.
pub fn run(options: &Options, progress: &mut dyn FnMut(&str)) -> Result<Results, String> {
    options.check()?;
    let mut runs = Vec::new();
    for &tile in &options.tile_sizes {
        runs.push(run_one(options, tile, progress)?);
    }
    Ok(Results { runs })
}

fn run_one(
    options: &Options,
    tile: u32,
    progress: &mut dyn FnMut(&str),
) -> Result<TileRun, String> {
    let folder = options.dir.join(format!(
        "tile-undo-measure-{}-t{}",
        std::process::id(),
        tile
    ));
    std::fs::create_dir_all(&options.dir)
        .and_then(|_| std::fs::create_dir(&folder))
        .map_err(|e| {
            format!(
                "Cannot make the folder {}: {e}. Choose another --dir.",
                folder.display()
            )
        })?;
    let _guard = FolderGuard {
        path: folder.clone(),
        keep: options.keep,
    };

    let config = StoreConfig {
        disk_path: folder.clone(),
        ram_budget_bytes: options.ram_bytes as usize,
    };
    let store = TileStore::new(config.clone(), tile).map_err(describe)?;
    store.set_tile_sync(options.tile_sync).map_err(describe)?;
    store.set_tile_codec(options.codec).map_err(describe)?;

    let mut run = TileRun {
        tile_size: tile,
        tile_file_bytes: Tile::new(TileId([0; 16]), 0, 0, tile, tile)
            .to_bytes()
            .len() as u64,
        ..TileRun::default()
    };
    let limit_tiles = options.disk_limit / run.tile_file_bytes;
    let mut tiles_written: u64 = 0;

    // --- Painting on master -------------------------------------------------------------
    progress(&format!(
        "tile {tile}: painting {} strokes on master",
        options.strokes
    ));
    let mut rng = Rng::new(options.seed);
    let mut master_model = Model::default();
    let mut previous = (options.size as i32 / 2, options.size as i32 / 2);
    let checkpoints = checkpoint_strokes(options.strokes);
    let started = Instant::now();
    for stroke in 1..=options.strokes {
        let dabs = plan_stroke(
            &mut rng,
            options.size,
            previous,
            options.dabs,
            options.radius,
        );
        previous = dabs[0];
        tiles_written += paint_stroke(
            &store,
            &dabs,
            COLORS[stroke as usize % COLORS.len()],
            options,
            &mut master_model,
            &mut run.store_ram_peak,
        )
        .map_err(describe)? as u64;

        if checkpoints.contains(&stroke) {
            let (bytes, _) = scan_folder(&folder).map_err(|e| e.to_string())?;
            run.checkpoints.push(Checkpoint {
                strokes: stroke,
                tiles_written,
                disk_bytes: bytes,
                secs: started.elapsed().as_secs_f64(),
            });
            progress(&format!("tile {tile}: {stroke} strokes done"));
        }
        if tiles_written >= limit_tiles {
            run.stopped_at = Some(stroke);
            progress(&format!(
                "tile {tile}: stopped at stroke {stroke}: the disk limit was reached"
            ));
            break;
        }
    }
    run.paint_secs = started.elapsed().as_secs_f64();

    // --- Branches -----------------------------------------------------------------------
    let mut models = vec![("master".to_string(), master_model.clone())];
    if run.stopped_at.is_none() && options.branches > 0 {
        progress(&format!(
            "tile {tile}: making {} branches of {} strokes",
            options.branches, options.branch_strokes
        ));
        let started = Instant::now();
        let before = tiles_written;
        let (bytes_before_branches, _) = scan_folder(&folder).map_err(|e| e.to_string())?;
        let mut strokes_done = 0u32;
        'branches: for b in 1..=options.branches {
            let name = format!("branch-{b}");
            store.create_branch("master", &name).map_err(describe)?;
            store.switch_branch(&name).map_err(describe)?;
            let mut model = master_model.clone();
            let mut rng = Rng::new(options.seed.wrapping_add(1000 + u64::from(b)));
            let mut previous = (options.size as i32 / 2, options.size as i32 / 2);
            for stroke in 1..=options.branch_strokes {
                let dabs = plan_stroke(
                    &mut rng,
                    options.size,
                    previous,
                    options.dabs,
                    options.radius,
                );
                previous = dabs[0];
                tiles_written += paint_stroke(
                    &store,
                    &dabs,
                    COLORS[(stroke + b) as usize % COLORS.len()],
                    options,
                    &mut model,
                    &mut run.store_ram_peak,
                )
                .map_err(describe)? as u64;
                strokes_done += 1;
                if tiles_written >= limit_tiles {
                    run.branch_partial = b < options.branches || stroke < options.branch_strokes;
                    run.stopped_at = Some(options.strokes + stroke);
                    models.push((name, model));
                    run.branches_made = b;
                    progress(&format!("tile {tile}: stopped: the disk limit was reached"));
                    break 'branches;
                }
            }
            models.push((name, model));
            run.branches_made = b;
            store.switch_branch("master").map_err(describe)?;
        }
        run.branch_secs = started.elapsed().as_secs_f64();
        run.branch_tiles_written = tiles_written - before;
        run.branch_strokes_done = strokes_done;
        // What is really on disk, so a compressed run shows its real size.
        let (bytes_now, _) = scan_folder(&folder).map_err(|e| e.to_string())?;
        run.branch_bytes = bytes_now.saturating_sub(bytes_before_branches);
    }

    // Anything not committed (a stop in the middle of a stroke cannot happen: strokes are
    // committed whole) is nothing to save; switch to master so the saved image opens there.
    store.switch_branch("master").map_err(describe)?;
    let (bytes, files) = scan_folder(&folder).map_err(|e| e.to_string())?;
    run.bytes_before_purge = bytes;
    run.scanned_bytes = bytes;
    run.scanned_files = files;

    // --- Save, close, reopen, check -----------------------------------------------------
    let store = if options.skip_reload {
        store
    } else {
        progress(&format!("tile {tile}: saving and reopening"));
        let started = Instant::now();
        store.save().map_err(describe)?;
        run.save_secs = Some(started.elapsed().as_secs_f64());
        drop(store);

        let started = Instant::now();
        let reopened = TileStore::open(config).map_err(describe)?;
        reopened
            .set_tile_sync(options.tile_sync)
            .map_err(describe)?;
        reopened.set_tile_codec(options.codec).map_err(describe)?;
        run.open_secs = Some(started.elapsed().as_secs_f64());

        let started = Instant::now();
        reopened.read_pixel(0, 0).map_err(describe)?;
        run.first_read_secs = Some(started.elapsed().as_secs_f64());
        reopened
    };

    progress(&format!("tile {tile}: checking pixels on every branch"));
    run.verification = verify(&store, &models, options.verify);

    // --- Delete the branches and purge --------------------------------------------------
    if models.len() > 1 {
        progress(&format!("tile {tile}: deleting the branches and purging"));
        store.switch_branch("master").map_err(describe)?;
        for (name, _) in models.iter().skip(1) {
            store.delete_branch(name).map_err(describe)?;
        }
        let started = Instant::now();
        run.purged_files = store.purge().map_err(describe)? as u64;
        run.purge_secs = started.elapsed().as_secs_f64();
        let (after, _) = scan_folder(&folder).map_err(|e| e.to_string())?;
        run.purged_bytes = bytes.saturating_sub(after);
    }
    run.after_purge = verify(&store, &models[..1], options.verify);

    drop(store);
    run.process_peak = peak_process_memory();
    Ok(run)
}

// ---------------------------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------------------------

pub fn format_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes >= GIB {
        format!("{:.2} GiB", b / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.1} MiB", b / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.1} KiB", b / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

fn format_secs(secs: f64) -> String {
    if secs >= 100.0 {
        format!("{secs:.0} s")
    } else if secs >= 1.0 {
        format!("{secs:.1} s")
    } else if secs >= 0.001 {
        format!("{:.0} ms", secs * 1000.0)
    } else {
        format!("{:.0} µs", secs * 1_000_000.0)
    }
}

fn optional_secs(secs: Option<f64>) -> String {
    secs.map(format_secs)
        .unwrap_or_else(|| "not measured".to_string())
}

/// The highest memory the whole program used so far, if the system tells us (Linux only).
/// It includes the test's own bookkeeping and the tile cache, so it is an upper bound for the store.
pub fn peak_process_memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * KIB)
}

fn total_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * KIB)
}

/// Where the files were, without the path itself: a path can hold an account name, and the
/// report is meant to be pasted into the repository. Only the drive letter is kept.
fn where_it_was(dir: &Path) -> String {
    match dir.components().next() {
        // Only a plain drive letter is shown. A network share (`\\server\share`) can name a
        // person or a machine, so it is not shown at all.
        Some(std::path::Component::Prefix(prefix)) => match prefix.kind() {
            std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter) => {
                format!("a folder on drive `{}:` (path not shown)", letter as char)
            }
            _ => "a folder chosen with --dir (path not shown)".to_string(),
        },
        _ => "a folder chosen with --dir (path not shown)".to_string(),
    }
}

/// The report, as Markdown that can be pasted into RESULTS.md.
pub fn render_markdown(options: &Options, results: &Results) -> String {
    let mut out = String::new();
    let raw = u64::from(options.size) * u64::from(options.size) * 4;

    let _ = writeln!(out, "## Settings\n");
    let _ = writeln!(out, "| | |\n|---|---|");
    let _ = writeln!(
        out,
        "| Image | {0} x {0} pixels, {1} as raw RGBA |",
        options.size,
        format_bytes(raw)
    );
    let _ = writeln!(
        out,
        "| RAM budget | {} ({:.1}% of the raw image) |",
        format_bytes(options.ram_bytes),
        options.ram_bytes as f64 * 100.0 / raw as f64
    );
    let _ = writeln!(out, "| Tile folder | {} |", where_it_was(&options.dir));
    let _ = writeln!(
        out,
        "| Disk limit of the test | {} |",
        format_bytes(options.disk_limit)
    );
    let _ = writeln!(
        out,
        "| Strokes | {} on master, then {} branches of {} strokes |",
        options.strokes, options.branches, options.branch_strokes
    );
    let _ = writeln!(out, "| Seed | {} |", options.seed);
    let _ = writeln!(
        out,
        "| Stroke | {} dabs of radius {} pixels |",
        options.dabs, options.radius
    );
    let _ = writeln!(
        out,
        "| Brush | {} |",
        match options.brush {
            Brush::Hard => "hard (solid round dabs)",
            Brush::Soft => "soft (soft edges and grain)",
        }
    );
    let _ = writeln!(
        out,
        "| Tile files flushed to disk (`sync_all`) | {} |",
        match options.tile_sync {
            TileSync::Off => "no",
            TileSync::EveryTile => "yes, every tile file as it is written",
            TileSync::AtSave => "yes, all together when saving",
        }
    );
    let _ = writeln!(
        out,
        "| Tile file pixels | {} |",
        match options.codec {
            Codec::Raw => "as they are",
            Codec::Rle => "run-length coded (a tile that does not shrink is stored as it is)",
        }
    );
    let _ = writeln!(
        out,
        "| Build | {} |",
        if cfg!(debug_assertions) {
            "**debug: slow, the times mean nothing. Use --release.**"
        } else {
            "release"
        }
    );
    let _ = writeln!(
        out,
        "| System | {} {}, {} logical CPUs, {} RAM |",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        total_memory().map_or("unknown".to_string(), format_bytes)
    );

    let columns: Vec<String> = results
        .runs
        .iter()
        .map(|r| format!("tile {}", r.tile_size))
        .collect();
    let header = format!("| | {} |", columns.join(" | "));
    let rule = format!("|---|{}", "---|".repeat(columns.len()));
    let row = |out: &mut String, label: &str, cells: Vec<String>| {
        let _ = writeln!(out, "| {label} | {} |", cells.join(" | "));
    };

    let _ = writeln!(out, "\n## Results\n");
    let _ = writeln!(out, "{header}\n{rule}");
    row(
        &mut out,
        "Size of one uncompressed tile file",
        results
            .runs
            .iter()
            .map(|r| format_bytes(r.tile_file_bytes))
            .collect(),
    );
    // One row per checkpoint number that any run reached.
    let mut points: Vec<u32> = results
        .runs
        .iter()
        .flat_map(|r| r.checkpoints.iter().map(|c| c.strokes))
        .collect();
    points.sort_unstable();
    points.dedup();
    for n in points {
        row(
            &mut out,
            &format!("After {n} strokes: disk"),
            results
                .runs
                .iter()
                .map(|r| {
                    r.checkpoints.iter().find(|c| c.strokes == n).map_or(
                        "not reached".to_string(),
                        |c| {
                            format!(
                                "{} ({} tiles, {:.1}x the raw image)",
                                format_bytes(c.disk_bytes),
                                c.tiles_written,
                                c.disk_bytes as f64 / raw as f64
                            )
                        },
                    )
                })
                .collect(),
        );
        row(
            &mut out,
            &format!("After {n} strokes: time"),
            results
                .runs
                .iter()
                .map(|r| {
                    r.checkpoints
                        .iter()
                        .find(|c| c.strokes == n)
                        .map_or("-".to_string(), |c| format_secs(c.secs))
                })
                .collect(),
        );
    }
    row(
        &mut out,
        "Painting on master: total time",
        results
            .runs
            .iter()
            .map(|r| format_secs(r.paint_secs))
            .collect(),
    );
    row(
        &mut out,
        "Highest RAM use of the tile cache",
        results
            .runs
            .iter()
            .map(|r| {
                format!(
                    "{} (budget {})",
                    format_bytes(r.store_ram_peak),
                    format_bytes(options.ram_bytes)
                )
            })
            .collect(),
    );
    row(
        &mut out,
        "Highest memory of the whole program so far",
        results
            .runs
            .iter()
            .map(|r| {
                r.process_peak
                    .map_or("not measured on this system".to_string(), format_bytes)
            })
            .collect(),
    );
    row(
        &mut out,
        "Branches: disk added",
        results
            .runs
            .iter()
            .map(|r| {
                if r.branches_made == 0 {
                    "no branches".to_string()
                } else {
                    format!(
                        "{} for {} strokes on {} branches ({} per stroke{})",
                        format_bytes(r.branch_bytes),
                        r.branch_strokes_done,
                        r.branches_made,
                        format_bytes(r.branch_bytes / u64::from(r.branch_strokes_done.max(1))),
                        if r.branch_partial {
                            ", stopped early by the disk limit"
                        } else {
                            ""
                        }
                    )
                }
            })
            .collect(),
    );
    row(
        &mut out,
        "Total on disk before purge",
        results
            .runs
            .iter()
            .map(|r| {
                format!(
                    "{} in {} files = {:.1}x the raw image",
                    format_bytes(r.scanned_bytes),
                    r.scanned_files,
                    r.scanned_bytes as f64 / raw as f64
                )
            })
            .collect(),
    );
    row(
        &mut out,
        "Save / reopen / first pixel",
        results
            .runs
            .iter()
            .map(|r| {
                format!(
                    "{} / {} / {}",
                    optional_secs(r.save_secs),
                    optional_secs(r.open_secs),
                    optional_secs(r.first_read_secs)
                )
            })
            .collect(),
    );
    row(
        &mut out,
        "Check of remembered pixels",
        results
            .runs
            .iter()
            .map(|r| {
                let v = &r.verification;
                let per_read = if v.checked > 0 {
                    format_secs(v.secs / f64::from(v.checked))
                } else {
                    "-".to_string()
                };
                format!("{} of {} wrong, {} per read", v.wrong, v.checked, per_read)
            })
            .collect(),
    );
    row(
        &mut out,
        "Delete branches and purge",
        results
            .runs
            .iter()
            .map(|r| {
                if r.branches_made == 0 {
                    "no branches".to_string()
                } else {
                    format!(
                        "{} files, {} freed, {}",
                        r.purged_files,
                        format_bytes(r.purged_bytes),
                        format_secs(r.purge_secs)
                    )
                }
            })
            .collect(),
    );
    row(
        &mut out,
        "Check after purge",
        results
            .runs
            .iter()
            .map(|r| format!("{} of {} wrong", r.after_purge.wrong, r.after_purge.checked))
            .collect(),
    );
    row(
        &mut out,
        "Stopped by the disk limit",
        results
            .runs
            .iter()
            .map(|r| {
                r.stopped_at
                    .map_or("no".to_string(), |n| format!("yes, at stroke {n}"))
            })
            .collect(),
    );

    for run in &results.runs {
        for (what, v) in [
            ("check", &run.verification),
            ("check after purge", &run.after_purge),
        ] {
            if let Some(problem) = &v.first_problem {
                let _ = writeln!(
                    out,
                    "\n**Problem in the {what} (tile {}):** {problem}",
                    run.tile_size
                );
            }
        }
    }
    let _ = writeln!(
        out,
        "\nThe check compares {} pixels per branch, taken from the ones that were painted, with what was written. \
         \"Per read\" is a random read that may come from disk.",
        options.verify
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn absolute_dir() -> String {
        std::env::temp_dir().to_string_lossy().into_owned()
    }

    fn parsed(list: &[&str]) -> Result<Options, String> {
        match parse_args(&args(list))? {
            Command::Run(options) => Ok(options),
            Command::Help => Err("help".to_string()),
        }
    }

    #[test]
    fn sizes_can_be_written_in_units() {
        assert_eq!(parse_size("64MiB"), Ok(64 * MIB));
        assert_eq!(parse_size("2 GiB"), Ok(2 * GIB));
        assert_eq!(parse_size("512kb"), Ok(512 * KIB));
        assert_eq!(parse_size("1048576"), Ok(MIB));
        assert!(parse_size("lots").is_err());
        assert!(parse_size("5 parsecs").is_err());
        assert!(parse_size("").is_err());
        assert!(parse_size("99999999999999GiB").is_err());
    }

    #[test]
    fn the_defaults_are_the_ones_the_user_asked_for() {
        let options = parsed(&[]).unwrap();
        assert_eq!(options.size, 16384);
        assert_eq!(options.ram_bytes, 64 * MIB);
        assert_eq!(options.tile_sizes, [256]);
        assert_eq!(options.disk_limit, 2 * GIB);
    }

    #[test]
    fn options_can_be_given_with_a_space_or_an_equals_sign() {
        let dir = absolute_dir();
        let options = parsed(&[
            "--size",
            "4096",
            "--ram=32MiB",
            "--dir",
            &dir,
            "--disk-limit",
            "512MiB",
            "--tile",
            "128,256,512",
            "--keep",
            "--skip-reload",
            "--seed=7",
        ])
        .unwrap();
        assert_eq!(options.size, 4096);
        assert_eq!(options.ram_bytes, 32 * MIB);
        assert_eq!(options.dir, PathBuf::from(&dir));
        assert_eq!(options.disk_limit, 512 * MIB);
        assert_eq!(options.tile_sizes, [128, 256, 512]);
        assert!(options.keep && options.skip_reload);
        assert_eq!(options.seed, 7);
    }

    #[test]
    fn flushing_is_off_unless_asked_for() {
        assert_eq!(parsed(&[]).unwrap().tile_sync, TileSync::Off);
        assert_eq!(
            parsed(&["--sync-tiles"]).unwrap().tile_sync,
            TileSync::EveryTile
        );
        assert_eq!(
            parsed(&["--sync-at-save"]).unwrap().tile_sync,
            TileSync::AtSave
        );
    }

    #[test]
    fn the_two_ways_of_flushing_cannot_be_mixed_and_flushing_at_save_needs_the_save() {
        let both = parsed(&["--sync-tiles", "--sync-at-save"]).unwrap_err();
        assert!(both.contains("only one"), "{both}");
        // The same two options written in other ways are caught as well.
        for list in [
            ["--sync-tiles=true", "--sync-at-save"],
            ["--sync-at-save", "--sync-tiles"],
            ["--sync-tiles", "--sync-tiles"],
        ] {
            assert!(parsed(&list).is_err(), "{list:?}");
        }
        for flag in ["--sync-tiles", "--sync-at-save", "--keep", "--skip-reload"] {
            let text = format!("{flag}=false");
            let message = parsed(&[&text]).unwrap_err();
            assert!(message.contains("takes no value"), "{text}: {message}");
        }
        let skipped = parsed(&["--sync-at-save", "--skip-reload"]).unwrap_err();
        assert!(skipped.contains("needs the save"), "{skipped}");
    }

    #[test]
    fn the_codec_can_be_chosen_and_is_raw_by_default() {
        assert_eq!(parsed(&[]).unwrap().codec, Codec::Raw);
        assert_eq!(parsed(&["--codec", "rle"]).unwrap().codec, Codec::Rle);
        assert_eq!(parsed(&["--codec=RAW"]).unwrap().codec, Codec::Raw);
        let error = parsed(&["--codec", "lz4"]).unwrap_err();
        assert!(error.contains("raw or rle"), "{error}");
    }

    #[test]
    fn the_brush_can_be_chosen_and_is_hard_by_default() {
        assert_eq!(parsed(&[]).unwrap().brush, Brush::Hard);
        assert_eq!(parsed(&["--brush", "soft"]).unwrap().brush, Brush::Soft);
        assert_eq!(parsed(&["--brush=HARD"]).unwrap().brush, Brush::Hard);
        let message = parsed(&["--brush", "airbrush"]).unwrap_err();
        assert!(message.contains("hard or soft"), "{message}");
    }

    #[test]
    fn soft_strokes_repeat_exactly_and_stay_inside_the_image() {
        let mut rng = Rng::new(5);
        let dabs = plan_stroke(&mut rng, 500, (250, 250), DEFAULT_DABS, DEFAULT_RADIUS);
        let first = soft_pixels(&dabs, [200, 30, 30, 255], 500, 1, DEFAULT_RADIUS);
        assert_eq!(
            first,
            soft_pixels(&dabs, [200, 30, 30, 255], 500, 1, DEFAULT_RADIUS)
        );
        assert_ne!(
            first,
            soft_pixels(&dabs, [200, 30, 30, 255], 500, 2, DEFAULT_RADIUS)
        );
        assert!(first.iter().all(|((x, y), _)| *x < 500 && *y < 500));
        // Written in a fixed order.
        assert!(first.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn a_soft_stroke_has_soft_edges_and_many_different_pixel_values() {
        let dabs = [(100, 100)];
        let pixels = soft_pixels(&dabs, [200, 30, 30, 255], 200, 1, DEFAULT_RADIUS);
        let alphas: std::collections::HashSet<u8> = pixels.iter().map(|(_, c)| c[3]).collect();
        let colors: std::collections::HashSet<[u8; 4]> = pixels.iter().map(|(_, c)| *c).collect();
        // A hard dab has one value; a soft one has an edge that fades and grain on top.
        assert!(alphas.len() > 60, "{} different opacities", alphas.len());
        assert!(colors.len() > 200, "{} different pixels", colors.len());
        assert!(pixels.iter().any(|(_, c)| c[3] < 40), "no faint edge");
        assert!(pixels.iter().any(|(_, c)| c[3] > 180), "no solid middle");
        // The colour stays close to the one asked for.
        assert!(pixels
            .iter()
            .all(|(_, c)| c[0].abs_diff(200) <= 8 && c[1].abs_diff(30) <= 8));
    }

    #[test]
    fn overlapping_soft_dabs_build_up() {
        let one = soft_pixels(&[(50, 50)], [10, 10, 10, 255], 100, 1, DEFAULT_RADIUS);
        let many = soft_pixels(
            &[(50, 50), (50, 50), (50, 50)],
            [10, 10, 10, 255],
            100,
            1,
            DEFAULT_RADIUS,
        );
        let total =
            |p: &[((u32, u32), [u8; 4])]| p.iter().map(|(_, c)| u64::from(c[3])).sum::<u64>();
        assert!(total(&many) > total(&one));
    }

    #[test]
    fn the_size_of_a_stroke_can_be_chosen_and_must_make_sense() {
        let options = parsed(&["--radius", "40", "--dabs=60"]).unwrap();
        assert_eq!((options.radius, options.dabs), (40, 60));
        assert_eq!(parsed(&[]).unwrap().radius, 10);
        assert_eq!(parsed(&[]).unwrap().dabs, 20);
        for list in [
            ["--radius", "1"],
            ["--radius", "201"],
            ["--dabs", "0"],
            ["--dabs", "2001"],
        ] {
            assert!(parsed(&list).is_err(), "{list:?}");
        }
        // A dab wider than the image.
        let message = parsed(&["--size", "128", "--tile", "64", "--radius", "70"]).unwrap_err();
        assert!(message.contains("too big"), "{message}");
    }

    #[test]
    fn bigger_and_longer_strokes_touch_more_tiles() {
        let tiles = |radius: u32, dabs: u32| {
            let options = Options {
                size: 1024,
                tile_sizes: vec![64],
                radius,
                dabs,
                strokes: 8,
                branches: 0,
                skip_reload: true,
                ram_bytes: 4 * MIB,
                ..small("measure-bigger")
            };
            let results = run(&options, &mut |_| {}).unwrap();
            let files = results.runs[0].scanned_files;
            let _ = std::fs::remove_dir_all(&options.dir);
            files
        };
        let small_strokes = tiles(10, 20);
        let big_strokes = tiles(30, 40);
        assert!(
            big_strokes > small_strokes,
            "{big_strokes} against {small_strokes}"
        );
    }

    #[test]
    fn help_is_not_an_error() {
        assert!(matches!(parse_args(&args(&["--help"])), Ok(Command::Help)));
    }

    #[test]
    fn mistakes_get_a_message_that_says_what_to_change() {
        let message = |list: &[&str]| parsed(list).unwrap_err();
        assert!(message(&["--nope"]).contains("Unknown option --nope"));
        assert!(message(&["--size"]).contains("needs a value"));
        assert!(message(&["--size", "big"]).contains("whole number"));
        assert!(message(&["--size", "10"]).contains("between 64 and 65536"));
        assert!(message(&["--ram", "9 parsecs"]).contains("not a size"));
        assert!(message(&["--ram", "1KiB"]).contains("at least 64KiB"));
        assert!(message(&["--disk-limit", "1KiB"]).contains("at least 1MiB"));
        assert!(message(&["--tile", "256,128,256"]).contains("listed twice"));
        assert!(message(&["--tile", "7"]).contains("16 to 1024"));
        assert!(message(&["--tile", "256,2048"]).contains("16 to 1024"));
        assert!(message(&["--size", "128", "--tile", "256"]).contains("bigger than the image"));
        assert!(message(&["--strokes", "0"]).contains("at least 1"));
    }

    #[test]
    fn numbers_too_big_for_32_bits_are_refused_not_cut_down() {
        // 2^32 + 256 would become 256 if the high bits were dropped.
        for flag in [
            "--size",
            "--strokes",
            "--branches",
            "--branch-strokes",
            "--verify",
        ] {
            let message = parsed(&[flag, "4294967552"]).unwrap_err();
            assert!(message.contains("too big"), "{flag}: {message}");
        }
        assert!(parsed(&["--tile", "256,4294967552"])
            .unwrap_err()
            .contains("too big"));
        // The seed may use all 64 bits.
        assert_eq!(
            parsed(&["--seed", "18446744073709551615"]).unwrap().seed,
            u64::MAX
        );
    }

    #[test]
    fn the_report_does_not_show_the_folder_path() {
        let options = small("measure-redact");
        let shown = where_it_was(&options.dir);
        assert!(shown.contains("path not shown"));
        assert!(!shown.contains(&*options.dir.to_string_lossy()));
    }

    #[test]
    fn the_folder_must_be_a_full_path() {
        // A relative path, and a drive letter alone, are refused on every system.
        for dir in ["bench", "E:", "..", "."] {
            let message = parsed(&["--dir", dir]).unwrap_err();
            assert!(message.contains("full path"), "{dir}: {message}");
        }
    }

    #[test]
    fn strokes_repeat_exactly_for_the_same_seed() {
        let plan = |seed| {
            let mut rng = Rng::new(seed);
            let mut previous = (100, 100);
            let mut all = Vec::new();
            for _ in 0..50 {
                let dabs = plan_stroke(&mut rng, 1000, previous, DEFAULT_DABS, DEFAULT_RADIUS);
                previous = dabs[0];
                all.push(dabs);
            }
            all
        };
        assert_eq!(plan(1), plan(1));
        assert_ne!(plan(1), plan(2));
    }

    #[test]
    fn strokes_stay_inside_the_image_and_mostly_near_the_last_one() {
        let mut rng = Rng::new(3);
        let mut previous = (500, 500);
        let mut near = 0;
        for _ in 0..200 {
            let dabs = plan_stroke(&mut rng, 1000, previous, DEFAULT_DABS, DEFAULT_RADIUS);
            assert_eq!(dabs.len(), DEFAULT_DABS as usize);
            for &(x, y) in &dabs {
                assert!((0..1000).contains(&x) && (0..1000).contains(&y));
            }
            if (dabs[0].0 - previous.0).abs() <= NEAR_DISTANCE as i32
                && (dabs[0].1 - previous.1).abs() <= NEAR_DISTANCE as i32
            {
                near += 1;
            }
            previous = dabs[0];
        }
        assert!(
            near > 100,
            "only {near} of 200 strokes started near the last one"
        );
    }

    #[test]
    fn the_remembered_pixels_are_a_small_stable_part_of_what_was_painted() {
        let mut model = Model::default();
        for x in 0..200 {
            for y in 0..200 {
                model.remember(x, y, [1, 2, 3, 4]);
            }
        }
        let kept = model.sampled.len();
        assert!(kept > 200 && kept < 1500, "kept {kept} of 40000");
        // Painting a pixel again replaces what was remembered for it.
        let (&(x, y), _) = model.sampled.iter().next().unwrap();
        model.remember(x, y, [9, 9, 9, 9]);
        assert_eq!(model.sampled[&(x, y)], [9, 9, 9, 9]);
        let picked = model.pick(50);
        assert_eq!(picked.len(), 50);
        assert_eq!(picked, model.pick(50));
    }

    #[test]
    fn checkpoints_are_round_numbers_and_the_end() {
        assert_eq!(checkpoint_strokes(1000), [10, 100, 1000]);
        assert_eq!(checkpoint_strokes(1200), [10, 100, 1000, 1200]);
        assert_eq!(checkpoint_strokes(7), [7]);
        assert_eq!(checkpoint_strokes(10), [10]);
    }

    #[test]
    fn bytes_are_written_in_plain_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2 * KIB), "2.0 KiB");
        assert_eq!(format_bytes(64 * MIB), "64.0 MiB");
        assert_eq!(format_bytes(3 * GIB), "3.00 GiB");
    }

    fn small(name: &str) -> Options {
        Options {
            size: 256,
            ram_bytes: 64 * KIB,
            dir: std::env::temp_dir().join(format!("tile-undo-{name}-{}", std::process::id())),
            tile_sizes: vec![32],
            strokes: 12,
            branches: 2,
            branch_strokes: 3,
            verify: 100,
            ..Options::default()
        }
    }

    #[test]
    fn a_small_run_without_a_reload_checks_out_and_cleans_up() {
        let options = Options {
            skip_reload: true,
            ..small("measure-skip")
        };
        let results = run(&options, &mut |_| {}).unwrap();

        let run = &results.runs[0];
        assert!(results.ok(), "{:?}", run.verification.first_problem);
        assert!(run.verification.checked > 0 && run.after_purge.checked > 0);
        assert_eq!(
            run.checkpoints
                .iter()
                .map(|c| c.strokes)
                .collect::<Vec<_>>(),
            [10, 12]
        );
        assert_eq!(run.branches_made, 2);
        assert!(run.scanned_files > 0 && run.scanned_bytes > 0);
        // The branches' own tiles were removed, and the report names them.
        assert!(run.purged_files > 0 && run.purged_bytes > 0);
        // Disk use only grows while painting.
        assert!(run.checkpoints[0].disk_bytes <= run.checkpoints[1].disk_bytes);
        // The test's folder is gone; only the folder it was given may remain.
        let leftovers = std::fs::read_dir(&options.dir).unwrap().count();
        assert_eq!(leftovers, 0);

        let text = render_markdown(&options, &results);
        assert!(text.contains("## Results") && text.contains("tile 32"));
        let _ = std::fs::remove_dir_all(&options.dir);
    }

    #[test]
    fn a_run_that_flushes_every_tile_checks_out_and_says_so() {
        let options = Options {
            skip_reload: true,
            tile_sync: TileSync::EveryTile,
            ..small("measure-sync")
        };
        let results = run(&options, &mut |_| {}).unwrap();
        assert!(
            results.ok(),
            "{:?}",
            results.runs[0].verification.first_problem
        );
        assert!(render_markdown(&options, &results).contains("every tile file as it is written"));
        let _ = std::fs::remove_dir_all(&options.dir);
    }

    #[test]
    fn a_soft_run_checks_out_and_touches_about_the_same_tiles_as_a_hard_run() {
        let hard = Options {
            skip_reload: true,
            ..small("measure-brush-hard")
        };
        let soft = Options {
            brush: Brush::Soft,
            skip_reload: true,
            ..small("measure-brush-soft")
        };
        let hard_results = run(&hard, &mut |_| {}).unwrap();
        let soft_results = run(&soft, &mut |_| {}).unwrap();
        assert!(
            soft_results.ok(),
            "{:?}",
            soft_results.runs[0].verification.first_problem
        );
        assert!(soft_results.runs[0].verification.checked > 0);
        // The same strokes, so nearly the same tiles are touched. The faint outer ring of a
        // soft dab has no opacity and is not written, so the counts can differ a little.
        let (hard_files, soft_files) = (
            hard_results.runs[0].scanned_files as i64,
            soft_results.runs[0].scanned_files as i64,
        );
        assert!(soft_files > 0 && (hard_files - soft_files).abs() * 100 <= hard_files * 15);
        assert!(render_markdown(&soft, &soft_results).contains("soft (soft edges and grain)"));
        let _ = std::fs::remove_dir_all(&hard.dir);
        let _ = std::fs::remove_dir_all(&soft.dir);
    }

    #[test]
    fn the_disk_limit_stops_painting_and_says_so() {
        // One tile of 512 x 512 is 1 MiB, which is the smallest allowed limit.
        let options = Options {
            size: 1024,
            ram_bytes: 4 * MIB,
            tile_sizes: vec![512],
            strokes: 50,
            disk_limit: MIB,
            skip_reload: true,
            ..small("measure-limit")
        };
        let results = run(&options, &mut |_| {}).unwrap();

        let run = &results.runs[0];
        assert_eq!(run.stopped_at, Some(1));
        assert_eq!(run.branches_made, 0, "no branches after the limit");
        assert!(results.ok());
        assert!(render_markdown(&options, &results).contains("yes, at stroke 1"));
        let _ = std::fs::remove_dir_all(&options.dir);
    }

    #[test]
    fn a_branch_stopped_by_the_limit_reports_the_strokes_it_really_painted() {
        let options = Options {
            size: 1024,
            ram_bytes: 4 * MIB,
            tile_sizes: vec![256],
            strokes: 1,
            branches: 2,
            branch_strokes: 100,
            disk_limit: MIB,
            skip_reload: true,
            ..small("measure-partial")
        };
        let results = run(&options, &mut |_| {}).unwrap();

        let run = &results.runs[0];
        assert!(run.stopped_at.is_some());
        assert!(run.branch_partial);
        assert!(run.branch_strokes_done >= 1 && run.branch_strokes_done < 100);
        assert!(render_markdown(&options, &results).contains("stopped early"));
        let _ = std::fs::remove_dir_all(&options.dir);
    }

    #[test]
    fn the_run_refuses_a_folder_it_cannot_use() {
        let blocker =
            std::env::temp_dir().join(format!("tile-undo-measure-file-{}", std::process::id()));
        std::fs::write(&blocker, b"x").unwrap();
        let options = Options {
            dir: blocker.clone(),
            skip_reload: true,
            ..small("measure-bad-dir")
        };
        let message = match run(&options, &mut |_| {}) {
            Err(message) => message,
            Ok(_) => panic!("a file cannot hold the test folder"),
        };
        assert!(message.contains("Choose another --dir"), "{message}");
        let _ = std::fs::remove_file(&blocker);
    }

    #[test]
    fn json_a_small_run_with_a_reload_checks_out() {
        let options = small("measure-reload");
        let results = run(&options, &mut |_| {}).unwrap();

        let run = &results.runs[0];
        assert!(results.ok(), "{:?}", run.verification.first_problem);
        assert!(
            run.save_secs.is_some() && run.open_secs.is_some() && run.first_read_secs.is_some()
        );
        let _ = std::fs::remove_dir_all(&options.dir);
    }
}
