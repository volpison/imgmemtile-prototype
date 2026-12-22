# Results of step 6

Question: can an image bigger than the RAM budget be edited, and can history branches be kept at a reasonable disk cost?

Short answer: yes, but the disk cost depends strongly on how big the strokes are. A 1 GiB image was painted with a 64 MiB cache, and every checked pixel was right after reopening and after purge. With small strokes (radius 10), 1,000 strokes plus five branches cost 0.6 times the raw image on disk with 256 pixel tiles. With stroke sizes closer to real painting (radius 40, soft brush) the history costs about 2.2 MiB per stroke, so 1,000 strokes would already be about twice the raw image, before any branches, unless it is compressed or pruned. Run-length coding of the tile files cut that cost about 3 times in one Windows run (see the section on it below), but on synthetic strokes on an empty image. The workload is still synthetic, so read the numbers as an early measurement, not a final one. The small-stroke tile-size comparison was repeated on a hard disk (twice) and on two SSDs; disk use and correctness were identical every time, and the speed differences between tile sizes are described below (see also "What these numbers do not tell").

## How it was run

| | |
|---|---|
| Tool | `measure.exe`, release build, started as `measure.exe --dir <folder on the HDD> --disk-limit 4GiB --tile 128,256,512` |
| Image | 16384 x 16384 pixels, 1.00 GiB as raw RGBA |
| RAM budget | 64 MiB (6.2% of the image) |
| Drives | Four runs: the hard disk (HDD, drive D:) twice, SSD 1 (drive C:) and SSD 2 (drive E:). Tile files were written without `sync_all`, so the system's write cache is in play (the history file is flushed to disk on every save) |
| Computer | Windows x86_64, 4 logical CPUs (an AMD Athlon 200GE with 8 GB RAM, as the owner described it; the tool could not read the RAM size on Windows) |
| Workload | 1,000 strokes on `master`, then 5 branches of 100 strokes each. A stroke is 20 round dabs of radius 10 pixels in a gently turning line; 70% of strokes start near the previous one. Seed 1 |
| Checks | While painting, about one painted pixel in 64 is remembered. Afterwards up to 2,000 of those remembered pixels per branch are compared with what is read back, after saving and reopening, and 2,000 on `master` after deleting the branches and purging |
| Runs | One run for each tile size on each drive. The tables below show the first HDD run in full and the other three runs for the numbers that changed. The program was built from the first commit of the measuring tool's pull request; later review fixes do not change the measured work |

## Numbers (first run, hard disk)

| | tile 128 | tile 256 | tile 512 |
|---|---|---|---|
| One tile file | 64 KiB | 256 KiB | 1 MiB |
| Disk after 100 strokes | 15.9 MiB (254 tiles) | 47.5 MiB (190 tiles) | 145 MiB (145 tiles) |
| Disk after 1,000 strokes | 157 MiB (2,517 tiles) | 435 MiB (1,741 tiles) | 1.30 GiB (1,336 tiles) |
| Time for 100 / 1,000 strokes | 1.1 s / 18.7 s | 1.4 s / 12.2 s | 1.2 s / 25.9 s |
| Disk added per branch (average of 5 branches of 100 strokes) | 15.8 MiB | 42.3 MiB | 131 MiB |
| Total on disk with 5 branches | 236 MiB in 3,780 files (0.2x raw) | 647 MiB in 2,586 files (0.6x raw) | 1.94 GiB in 1,991 files (1.9x raw) |
| Highest RAM use of the tile cache | 64 MiB | 64 MiB | 64 MiB |
| Save / reopen / first pixel | 99 ms / 28 ms / 130 µs | 145 ms / 63 ms / 105 µs | 383 ms / 42 ms / 33 µs |
| Random pixel read in the check | 184 µs | 287 µs | 1 ms |
| Delete 5 branches and purge | 683 ms, 79 MiB freed | 245 ms, 211 MiB freed | 284 ms, 655 MiB freed |
| Wrong pixels (reopened / after purge) | 0 of 12,000 / 0 of 2,000 | 0 of 12,000 / 0 of 2,000 | 0 of 12,000 / 0 of 2,000 |
| Stopped by the disk limit | no | no | no |

## The same run on other drives

Disk use, tile counts and file counts were exactly the same in all four runs (the strokes are repeatable), and no run had a wrong pixel. Only the times differ:

| | | tile 128 | tile 256 | tile 512 |
|---|---|---|---|---|
| Time for 1,000 strokes | HDD, run 1 | 18.7 s | 12.2 s | 25.9 s |
| | HDD, run 2 | 15.5 s | 11.4 s | 20.0 s |
| | SSD 1 (C:) | 15.5 s | 12.5 s | 12.4 s |
| | SSD 2 (E:) | 11.7 s | 9.6 s | 8.4 s |
| Save / reopen | HDD, run 2 | 122 ms / 18 ms | 844 ms / 69 ms | 479 ms / 15 ms |
| | SSD 1 | 21 ms / 29 ms | 51 ms / 23 ms | 254 ms / 15 ms |
| | SSD 2 | 22 ms / 67 ms | 19 ms / 54 ms | 241 ms / 13 ms |
| Random pixel read | HDD, run 2 | 114 µs | 152 µs | 715 µs |
| | SSD 1 | 147 µs | 142 µs | 747 µs |
| | SSD 2 | 200 µs | 212 µs | 713 µs |
| Purge after deleting branches | HDD, run 2 | 512 ms | 626 ms | 529 ms |
| | SSD 1 | 355 ms | 295 ms | 292 ms |
| | SSD 2 | 257 ms | 244 ms | 274 ms |

## The same test on Linux, with and without flushing tile files

The same computer, started with Linux Mint, release build, tile sizes 128 and 256 (and `--sync-tiles` for the flushed runs). Drives: the HDD and SSD 2 with their NTFS partitions (the driver was not recorded), and SSD 1 with a btrfs partition (the same physical SSD as the Windows system drive). Disk use and correctness were again identical, with 0 wrong pixels in every run. Each cell shows the runs in order; the SSD 1 run without flushing was made earlier on the same folder.

| Time for 1,000 strokes | | tile 128 | tile 256 |
|---|---|---|---|
| HDD (NTFS) | no flushing | 13.9 s, 9.6 s | 13.0 s, 13.3 s |
| | `--sync-tiles` | 311 s (one run) | 211 s (one run) |
| SSD 1 (btrfs) | no flushing | 2.0 s, 2.0 s | 2.4 s, 2.4 s |
| | `--sync-tiles` | 8.8 s, 8.7 s | 7.2 s, 7.2 s |
| SSD 2 (NTFS) | no flushing | 9.0 s, 8.0 s | 13.9 s, 12.8 s |
| | `--sync-tiles` | 15.2 s, 15.1 s | 19.3 s, 19.0 s |

| Save (history file) | | tile 128 | tile 256 |
|---|---|---|---|
| HDD (NTFS) | no flushing | 5.9 s, 10.2 s | 11.0 s, 10.3 s |
| | `--sync-tiles` | 221 ms | 181 ms |
| SSD 1 (btrfs) | no flushing | 60 ms, 73 ms | 50 ms, 50 ms |
| | `--sync-tiles` | 15 ms, 22 ms | 18 ms, 15 ms |
| SSD 2 (NTFS) | no flushing | 295 ms, 154 ms | 757 ms, 708 ms |
| | `--sync-tiles` | 73 ms, 88 ms | 74 ms, 51 ms |

Whole-program memory, which only Linux reports, peaked at 75 to 78.5 MiB in every run with a 64 MiB tile cache, so about 11 to 14 MiB above the cache.

## What flushing costs

- **Flushing adds a fixed cost to every tile file, whatever its size.** Dividing the extra painting time by the tile files written while painting `master` (2,517 for 128, 1,741 for 256) gives about 2.7 ms per file on SSD 1, 2.6 to 3.3 ms on SSD 2 and 115 to 120 ms on the HDD. The cost per file is about the same for 128 and 256 on each drive, although a 256 file is four times bigger. On the HDD, the 256 run took 0.68 times as long as the 128 run, and it wrote 0.69 times as many files.
- **That makes the painting 1.4 to 26 times slower**, depending on drive and tile size: 1.8 and 1.4 times on SSD 2, 4.4 and 3.0 times on SSD 1, and 26 and 16 times on the HDD (tile 128 and 256 each).
- **Why the HDD run took so long.** With flushing, each tile file waits until the disk reports it is safely written before the next one starts. A hard disk has to move its head for each of those waits, so about 120 ms per file times several thousand files (3,780 files for 128, 2,586 for 256, counting the branches) is several minutes; the painting of `master` alone took 311 s and 211 s. This explanation fits the numbers (the cost follows the file count, not the bytes), but it was not profiled, and the NTFS driver on Linux may add to it.
- **Without flushing, the cost is not gone: it moves to the save.** On the HDD the save took 5.9 to 11 s without flushing and about 0.2 s with it, and on SSD 2 with 256 tiles 0.7 s against 0.05 to 0.07 s. A save flushes the history file, and on Linux that appears to also wait for the data written earlier (probably the cached tile files). On the HDD, painting and saving together took about 20 s without flushing and 311 s with it, about 16 times longer.
- **On Windows, without flushing, the save stayed short** (19 to 844 ms), so the earlier Windows runs did not show this cost. They are not comparable with the Linux runs on this point.
- **The file system matters.** The same workload took 2.0 to 2.4 s on btrfs and 8 to 14 s on NTFS (on Linux), and 8 to 12 s on NTFS on Windows, so roughly four to six times longer on NTFS in both cases.
- **Tile size 128 against 256 gave no consistent winner on Linux.** Without flushing, 128 was faster on SSD 1 (1.2 times) and SSD 2 (1.6 times) and mixed on the HDD. With flushing, 256 was faster on the HDD (1.5 times) and on SSD 1 (1.2 times) and 128 on SSD 2 (1.3 times). On Windows 256 won all four runs. The ranking depends on the operating system and the file system.

## Flushing at save time

`--sync-at-save` flushes the tile files written since the last save, all together, just before the history file is written. Here the whole test saves once, so the save has to flush all 2,586 tile files. Tile size 256, same workload, runs in order. "Total" is the time for 1,000 strokes plus the save, as an approximation of the whole cost (the branches' painting is not in these numbers). Per-file cost is the extra time divided by the 2,586 files.

| Tile 256 | | no flushing | every tile (`--sync-tiles`) | at save (`--sync-at-save`) |
|---|---|---|---|---|
| Linux HDD (NTFS) | 1,000 strokes | 13.0 s, 13.3 s | 211 s | 12.8 s, 13.1 s |
| | save | 11.0 s, 10.3 s | 181 ms | 11.8 s, 10.6 s |
| Linux SSD 1 (btrfs) | 1,000 strokes | 2.4 s | 7.2 s | 2.4 s, 2.4 s |
| | save | 50 ms | 15 to 18 ms | 5.6 s, 5.6 s |
| Linux SSD 2 (NTFS) | 1,000 strokes | 13.9 s, 12.8 s | 19.3 s, 19.0 s | 12.5 s, 12.2 s |
| | save | 757 ms, 708 ms | 74 ms, 51 ms | 1.8 s, 795 ms |
| Windows HDD (D:) | 1,000 strokes | 12.2 s, 11.4 s | not measured | 10.0 s, 8.6 s, 9.4 s |
| | save | 145 ms, 844 ms | not measured | 41.4 s, 41.5 s, 39.9 s |
| Windows SSD 1 (C:) | 1,000 strokes | 12.5 s | not measured | 9.6 s, 8.9 s |
| | save | 51 ms | not measured | 4.0 s, 4.6 s |
| Windows SSD 2 (E:) | 1,000 strokes | 9.6 s | 11.4 s, 11.7 s | 9.0 s, 8.1 s |
| | save | 19 ms | 10 ms, 11 ms | 7.5 s, 7.1 s |

Every run had 0 wrong pixels, and `cargo test` passed on Linux with the new tests (CI also passed it on Windows).

- **Painting with `--sync-at-save` is as fast as with no flushing everywhere.** The cost is all in the save.
- **On Linux with NTFS, flushing at save is nearly free.** The total was 24.6 s and 23.7 s on the HDD against 24.0 s and 23.6 s with no flushing, and 14.3 s and 13.0 s on SSD 2 against 14.7 s and 13.5 s. Without flushing, the save there was already slow (10 to 11 s on the HDD), so the save seems to have waited for the earlier writes anyway. Flushing every tile instead made the HDD run about nine times longer and SSD 2 about 1.4 times.
- **On Linux with btrfs, flushing at save only moves the cost.** The save took 5.6 s (about 2.2 ms for each of the 2,586 files), and the total was 8.0 s against 7.2 s for every tile and 2.5 s for no flushing.
- **On Windows, flushing at save was not the cheaper way.** The save without flushing is short (19 to 844 ms), and flushing at save added 4 to 4.6 s on SSD 1, 7.1 to 7.5 s on SSD 2 and about 40 s on the HDD, which is about 1.6, 2.8 and 15.5 ms per file. On SSD 2, flushing every tile added only about 2 s to the painting of `master` (the branches' tiles are not counted), less than the 7 s of the save. I did not profile why. Flushing every tile on the Windows HDD and SSD 1 was not measured. The run that was named "HDD" for `--sync-tiles` was made on drive E:, which is SSD 2.
- **What this means in use.** In the test, one save flushes every tile of 1,500 strokes (1,000 on `master` and five branches of 100). A real save only flushes the tiles written since the previous save: about 170 files for 100 strokes of this size, which is about 0.5 s on the SSDs and about 2.7 s on the Windows HDD at the per-file costs above. That is a short pause for a save of this size. Today the pause blocks painting: `save` holds the store's lock while it flushes, and painting needs the same lock. Running the save on another thread would not remove the pause by itself; that needs a change in how the store is locked (see the decision below).

## Bigger, softer strokes

The tool can now paint bigger strokes (`--radius 40 --dabs 60`, against 10 and 20 before) with a soft brush with grain. Same image and 64 MiB cache, tile 256, no flushing, 300 strokes on `master` and then 3 branches of 50 strokes, on the same three drives with both operating systems. Disk use and correctness were identical in all six runs:

- 100 strokes: 224 MiB (896 tiles); 300 strokes: 660 MiB (2,638 tiles, 0.6 times the raw image), about **2.2 MiB per stroke**, five times the 0.4 MiB per stroke of the small strokes.
- Each branch stroke added 2.1 MiB (315 MiB for 150 strokes). The total before purge was 975 MiB in 3,900 files, 1.0 times the raw image. Purge freed the 1,262 files (315 MiB) of the branches.
- A first attempt with 1,000 strokes stopped at the 2 GiB limit of the test after 960 strokes (8,202 files). So 1,000 strokes of this size make about twice the raw image on disk.
- 0 wrong pixels in every run (8,000 checked before purge and 2,000 after).

| | Linux | Windows |
|---|---|---|
| HDD (NTFS) | 38.3 s, save 2.8 s, read 2 ms | 43.7 s, save 386 ms, read 213 µs |
| SSD 1 (btrfs on Linux, NTFS on Windows) | 18.9 s, save 36 ms, read 97 µs | 35.0 s, save 17 ms, read 306 µs |
| SSD 2 (NTFS) | 30.2 s, save 666 ms, read 411 µs | 32.8 s, save 16 ms, read 204 µs |

(Each cell shows the time for 300 strokes, the save and a random pixel read.)

- **Painting may be limited by the processor here (a hypothesis, not profiled).** A stroke took about 60 to 145 ms. The same 100 strokes took 4.8 s on a fast disk in the sandbox, against 6.4 s on the btrfs SSD, 10 to 13 s on the other SSDs and 12 to 13 s on the HDDs. Each pixel is written with its own call; this is a known weak spot, not measured on its own.
- **Whole-program memory on Linux was 149 MiB** with the 64 MiB cache. The number includes the test's own bookkeeping, which keeps a sample of every painted pixel for the check (and a copy of it for each branch), so it is an upper bound for the store and not what the store uses. With the small strokes it was 75 to 78.5 MiB.
- **What it means.** With realistic stroke sizes, uncompressed history costs real disk, roughly 2 MiB for every stroke, because a stroke rewrites about 8 or 9 tiles of 256 x 256 pixels while painting far fewer pixels. Compression and smaller tiles both attack this. Tile sizes 64 and 128 were measured with these strokes in the next section.

### Tile sizes 64, 128 and 256 with the bigger strokes

One run on Windows with SSD 2, same strokes (radius 40, 60 dabs, soft), 300 strokes on `master` and 3 branches of 50. No flushing. 0 wrong pixels in every case; the disk limit was not reached.

| | 64 | 128 | 256 |
|---|---|---|---|
| Tile file size | 16 KiB | 64 KiB | 256 KiB |
| Disk after 100 strokes | 92.2 MiB (5,888 tiles) | 133.7 MiB (2,139) | 224.0 MiB (896) |
| Disk after 300 strokes | 272.7 MiB (17,425 tiles) | 397.1 MiB (6,351) | 659.6 MiB (2,638) |
| Time for 300 strokes | 84.4 s | 44.3 s | 30.8 s |
| Disk added by branches | 132.8 MiB (about 0.9 MiB per stroke) | 190.4 MiB (1.3 MiB) | 315.5 MiB (2.1 MiB) |
| Total before purge | 405.6 MiB in 25,911 files (0.4 times raw) | 587.5 MiB in 9,396 files (0.6) | 975.1 MiB in 3,900 files (1.0) |
| Purge | 8,486 files, 1.7 s | 3,045 files, 586 ms | 1,262 files, 388 ms |

- **Disk use follows tile size**: 256 used 1.66 times the disk of 128, and 128 used 1.46 times that of 64 (256 against 64: 2.4 times). Disk use is deterministic, so it is the same on other drives and systems.
- **Time goes the other way**: 64 took 2.7 times as long as 256 and 128 took 1.44 times as long. Each extra tile file cost about 3.6 ms in this run, which fits a fixed cost per file (creating it and renaming it) on NTFS. This is one run, with noise of up to about 30% seen before, and it was not profiled, so the figures show direction, not exact cost.
- **Saving, opening and reading did not depend on tile size** in a clear way (reads 224 to 262 µs).
- **What it means.** There is a trade-off: smaller tiles save disk but cost time through the number of files (25,911 files at size 64). Packing many tiles into a few larger files would keep the small-tile disk saving without the per-file cost; this is an idea for the real editor and is not built or measured.

## Run-length coding of tile files

The same big-stroke test as above (radius 40, 60 dabs, soft brush, 300 strokes plus 3 branches of 50, tile 256, no flushing), on Windows with SSD 2, with `--codec rle`. It was run twice there, and once more for each setting on Linux (see below); the disk numbers were identical, as expected, and the times differ by the usual noise. The "as they are" column is the earlier run of the same test without compression. 0 wrong pixels in every run, and the disk limit was not reached.

| | As they are | Run-length coded |
|---|---|---|
| Disk after 100 strokes | 224.0 MiB | 69.8 MiB |
| Disk after 300 strokes | 659.6 MiB | 222.9 MiB (3.0 times less) |
| Time for 300 strokes | 30.8 s | 33.2 s and 30.8 s |
| Branches: disk added | 315.5 MiB (2.1 MiB per stroke) | 127.7 MiB (872 KiB per stroke) |
| Total before purge | 975.1 MiB (1.0 times raw) | 350.6 MiB (0.3 times raw) |
| Read per pixel | 232 us | 236 us and 228 us |

- **Run-length coding cut the disk use about 2.8 to 3 times** in this test, with no visible cost in time on this drive. The tile files are the same files in the same number (3,900); only their size changed.
- **A stroke still costs about 0.7 MiB on disk for the first 300 strokes, and about 0.9 MiB on the branches.** A thousand strokes would be about 740 MiB on the same estimate, which is below the raw image size; it was about 2.2 GiB without compression. That is an extrapolation, not a measurement.
- **Why it helps this much, and why it may not in real painting.** A stroke touches 8 or 9 tiles but changes only a part of each, and the rest of the tile is flat or empty, which is exactly what run-length coding is good at. The soft brush here adds grain only inside the stroke. Real brushes, textures, photographs and filters give noisier tiles, and a tile that does not shrink is stored as it is, so the real saving can be much smaller. The test image starts empty, which also flatters the result.
- **Linux gave the same sizes.** One run of each on Linux (the drive was not noted here), same settings: 659.6 MiB raw and 222.9 MiB run-length coded after 300 strokes, 975.2 and 350.6 MiB in 3,900 files before purge, 0 wrong pixels. Times for 300 strokes were 18.8 s raw and 18.3 s coded; the whole program used 148.9 and 151.0 MiB of memory at its highest. So on this machine the coding showed no cost in time or memory either (one run each, noise is about 30%).
- **Not measured:** the time spent coding and decoding on its own (it did not show up in these runs, which are limited by writing files), other drives, and tiles of other sizes.
- **Next:** a stronger method (LZ4, which needs a new crate) could be compared against these numbers, but with this workload the simple method already removes most of the cost, so the better question may be whether real painted images (not synthetic strokes) compress like this.

## What the numbers say

- **The RAM budget holds.** The cache filled to 64 MiB and stayed there while a 1 GiB image was painted, and all pixels were right. The 64 MiB is the cache only. The whole program peaked at 75 to 78.5 MiB on Linux (not measured on Windows).
- **Disk cost follows tile size, because a stroke copies every tile it touches.** One stroke wrote about 2.5 tiles at size 128, 1.7 at 256 and 1.3 at 512, so the bytes per stroke were about 160 KiB, 435 KiB and 1.3 MiB. Doubling the tile size roughly tripled the disk use.
- **Branches cost what their strokes cost.** A branch is only the tiles its own strokes changed, so a branch of 100 strokes added on average 16 MiB, 42 MiB or 131 MiB (the total of all five divided by five), not a copy of the image. Purge gave that space back.
- **Opening is quick** (under 70 ms) because tile files are read when a pixel needs them, not at open. Saving writes only the history file, which is flushed to disk; it took between 19 ms and 844 ms (see the noise note below).
- **Tile size 256 beat 128 in all four Windows runs**, by 1.2 to 1.5 times (1.53, 1.36, 1.24 and 1.22 times, in the order of the table), even though 128 wrote 2.8 times less data. 128 makes the most files (3,780 against 2,586), which is the likely cost, but this was not profiled.
- **512 depends on the drive.** It was the slowest on the HDD (20 to 26 s) and the fastest on SSD 2 (8.4 s), and it writes about three times the data of 256. It is not a good default, and it would write the most data per stroke on any drive.
- **The drive made less difference than expected.** Between the HDD and SSD 2, 256 went from 11.4 s to 9.6 s. The tile files were written without `sync_all`, so the system's write cache hides much of the drive's speed, and painting may be limited by the processor. This was not profiled.
- **Run-to-run noise is large.** The two HDD runs differ by up to 30% (512: 25.9 s and 20.0 s), and saving the same image with 256 tiles took 145 ms in the first HDD run and 844 ms in the second. Saves ranged from 19 ms to 844 ms in all. Differences under about 30% are not conclusions.
- **Reading a pixel is about 3 to 6 times slower with 512 tiles** (710 to 750 µs against 115 to 210 µs for the other sizes; 3.4 to 5.3 times slower than 256 and 3.6 to 6.3 times slower than 128, depending on the drive). `read_pixel` copies the whole tile on every call, which is the likely cause; it is a known gap and was not profiled.

## Decision

Keep **256** as the prototype's default tile size, but treat the choice as open. With the bigger strokes, 128 used 1.66 times less disk than 256 and 64 used 2.4 times less, while painting took 1.44 and 2.7 times longer on one Windows drive (one run); the cost is the number of files. The real editor should consider 128 together with packing tiles into larger files. With the small strokes, 256 beat 128 in all four Windows runs and its disk cost was moderate (0.6 times the raw image with five branches); on Linux there was no consistent winner (see above), and 128 used 2.8 times less disk. That 2.8 times ratio belongs to the small strokes; with the big strokes it was 1.66 times. With flushing on, the cost follows the number of files, which favours 256 (fewer files) on the drives where it mattered most. **512** is out for the small-stroke workload it was measured with: three times the disk of 256, slow reads, and slowest on the HDD. It was not measured with the big strokes.

**Flushing stays off by default.** Flushing every tile file costs about 3 ms per file on an SSD and about 120 ms on the Linux HDD, so it is too slow to do on every commit. Flushing at save time (`TileSync::AtSave`) is now built and measured. It is free on Linux with NTFS, only moves the cost to the save on btrfs, and is not cheaper than flushing every tile on the one Windows drive where both were measured. So it is an option and not a clear default. The cost is a pause at each save of about 3 ms per file written since the previous save (about 15 ms on the Windows HDD). In the store as it is, `save` holds the lock that painting needs, so that pause blocks painting even if `save` is called from another thread. To flush without blocking painting, the store would first have to be changed so that the flush happens outside the lock: take the list of tile files under the lock, flush them without it, then take the lock again to write the history file. That change is not made yet. The history file then never names a tile that is not on disk, and a crash opens the last saved history. A power cut can still lose the work since the last save, and the folder is not synced.

## What these numbers do not tell

- **The workload is synthetic.** The first sections used small strokes; the section "Bigger, softer strokes" uses strokes five times costlier per stroke, which is closer to real painting but still invented: no pressure, no blending with the pixels below, and strokes wander around the whole image. Real use may touch fewer tiles (people paint in one area) or more. Tile size 256 was measured with the big strokes in six runs (three drives, two systems); 64 and 128 were measured with them in one run only, on Windows with SSD 2.
- **One computer, a few runs.** Three drives and two operating systems on one computer, with large run-to-run noise. The HDD with flushing was run once, because it took several minutes. Times from a different processor or a different disk could rank the tile sizes differently.
- **Memory of the whole program is not measured on Windows.** It was measured on Linux only (75 to 78.5 MiB with small strokes and 149 MiB with big ones, both including the test's own bookkeeping).
- **Flushing was not measured everywhere.** Flushing every tile on Windows was measured only on SSD 2, and flushing at save only for one save of all files at the end. Flushing outside the lock, in a background thread, or in several threads at once was not tried.
- **Compression was tried only in its simplest form (run-length coding), on synthetic strokes on an empty image.** See the section on run-length coding above. A stronger method needs a crate and is a separate step.
- **The check is a sample.** About one painted pixel in 64 is remembered, and at most 2,000 of those are checked per branch, so most painted pixels are never compared.
- **No power-cut or full-disk tests.** The tool stops at its own 2 GiB disk limit. The completed runs stayed below it; the first 1,000-stroke attempt with big strokes reached it.
