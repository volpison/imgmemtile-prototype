# Results of step 6

Question: can an image bigger than the RAM budget be edited, and can history branches be kept at a reasonable disk cost?

Short answer: yes, for this workload. A 1 GiB image was painted with a 64 MiB cache, every checked pixel was right after reopening and after purge, and 1,000 strokes plus five branches cost 0.6 times the raw image on disk with 256 pixel tiles. The workload is simple, so read the numbers as an early measurement, not a final one. The same run was repeated on a hard disk (twice) and on two SSDs; disk use and correctness were identical every time, and the speed differences between tile sizes are described below (see also "What these numbers do not tell").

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

## What the numbers say

- **The RAM budget holds.** The cache filled to 64 MiB and stayed there while a 1 GiB image was painted, and all pixels were right. The 64 MiB is the cache only; the whole program was not measured on Windows (see below).
- **Disk cost follows tile size, because a stroke copies every tile it touches.** One stroke wrote about 2.5 tiles at size 128, 1.7 at 256 and 1.3 at 512, so the bytes per stroke were about 160 KiB, 435 KiB and 1.3 MiB. Doubling the tile size roughly tripled the disk use.
- **Branches cost what their strokes cost.** A branch is only the tiles its own strokes changed, so a branch of 100 strokes added on average 16 MiB, 42 MiB or 131 MiB (the total of all five divided by five), not a copy of the image. Purge gave that space back.
- **Opening is quick** (under 70 ms) because tile files are read when a pixel needs them, not at open. Saving writes only the history file, which is flushed to disk; it took between 19 ms and 844 ms (see the noise note below).
- **Tile size 256 beat 128 in all four runs**, by 1.2 to 1.5 times (1.53, 1.36, 1.24 and 1.22 times, in the order of the table), even though 128 wrote 2.8 times less data. 128 makes the most files (3,780 against 2,586), which is the likely cost, but this was not profiled.
- **512 depends on the drive.** It was the slowest on the HDD (20 to 26 s) and the fastest on SSD 2 (8.4 s), and it writes about three times the data of 256. It is not a good default, and it would write the most data per stroke on any drive.
- **The drive made less difference than expected.** Between the HDD and SSD 2, 256 went from 11.4 s to 9.6 s. The tile files were written without `sync_all`, so the system's write cache hides much of the drive's speed, and painting may be limited by the processor. This was not profiled.
- **Run-to-run noise is large.** The two HDD runs differ by up to 30% (512: 25.9 s and 20.0 s), and saving the same image with 256 tiles took 145 ms in the first HDD run and 844 ms in the second. Saves ranged from 19 ms to 844 ms in all. Differences under about 30% are not conclusions.
- **Reading a pixel is about 3 to 6 times slower with 512 tiles** (710 to 750 µs against 115 to 210 µs for the other sizes; 3.4 to 5.3 times slower than 256 and 3.6 to 6.3 times slower than 128, depending on the drive). `read_pixel` copies the whole tile on every call, which is the likely cause; it is a known gap and was not profiled.

## Decision

Keep **256** as the default tile size. In four runs on three drives it was never the slowest, it beat 128 every time, and its disk cost is moderate (0.6 times the raw image with five branches). **128** stays a candidate because it uses 2.8 times less disk; whether the extra files and time are worth that depends on the cost of syncing each tile file to disk, which has not been measured. **512** is out for this workload: three times the disk of 256, slow reads, and slowest on the HDD. The decision holds for this simple workload and is to be checked again when `sync_all` is measured and with a more realistic brush.

## What these numbers do not tell

- **The workload is small.** Real brush strokes are larger, longer and often use soft edges, so they touch more tiles. Expect real disk use to be higher. Also only about 15% of the 128 pixel tiles in the image were ever touched.
- **One computer, a few runs.** Three drives on one computer, with large run-to-run noise. Times from a different processor or a different disk could rank the tile sizes differently.
- **Memory of the whole program is not measured on Windows.** It is shown on Linux only, so peak memory is still open.
- **`sync_all` for tile files is still undecided.** These runs wrote tile files without it. The cost of syncing each tile was not measured; it is the next measurement to take, and it matters most for the choice between 128 and 256 because 128 writes more files.
- **Compression was not tried.** It needs a crate (for example flate2 or zstd) and is a separate step.
- **The check is a sample.** About one painted pixel in 64 is remembered, and at most 2,000 of those are checked per branch, so most painted pixels are never compared.
- **No power-cut or full-disk tests.** The tool stops at its own disk limit, which was not reached.
