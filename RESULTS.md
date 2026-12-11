# Results of step 6

Question: can an image bigger than the RAM budget be edited, and can history branches be kept at a reasonable disk cost?

Short answer: yes, for this workload. A 1 GiB image was painted with a 64 MiB cache, every checked pixel was right after reopening and after purge, and 1,000 strokes plus five branches cost 0.6 times the raw image on disk with 256 pixel tiles. The workload is simple and was run once per tile size on one hard disk, so read the numbers as a first measurement, not a final one (see "What these numbers do not tell").

## How it was run

| | |
|---|---|
| Tool | `measure.exe`, release build, started as `measure.exe --dir <folder on the HDD> --disk-limit 4GiB --tile 128,256,512` |
| Image | 16384 x 16384 pixels, 1.00 GiB as raw RGBA |
| RAM budget | 64 MiB (6.2% of the image) |
| Disk | A hard disk (HDD), not an SSD. Written without `sync_all`, so the system's write cache is in play |
| Computer | Windows x86_64, 4 logical CPUs (an AMD Athlon 200GE with 8 GB RAM, as the owner described it; the tool could not read the RAM size on Windows) |
| Workload | 1,000 strokes on `master`, then 5 branches of 100 strokes each. A stroke is 20 round dabs of radius 10 pixels in a gently turning line; 70% of strokes start near the previous one. Seed 1 |
| Checks | While painting, about one painted pixel in 64 is remembered. Afterwards up to 2,000 of those remembered pixels per branch are compared with what is read back, after saving and reopening, and 2,000 on `master` after deleting the branches and purging |
| Runs | One run for each tile size. Not repeated |

## Numbers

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

## What the numbers say

- **The RAM budget holds.** The cache filled to 64 MiB and stayed there while a 1 GiB image was painted, and all pixels were right. The 64 MiB is the cache only; the whole program was not measured on Windows (see below).
- **Disk cost follows tile size, because a stroke copies every tile it touches.** One stroke wrote about 2.5 tiles at size 128, 1.7 at 256 and 1.3 at 512, so the bytes per stroke were about 160 KiB, 435 KiB and 1.3 MiB. Doubling the tile size roughly tripled the disk use.
- **Branches cost what their strokes cost.** A branch is only the tiles its own strokes changed, so a branch of 100 strokes added on average 16 MiB, 42 MiB or 131 MiB (the total of all five divided by five), not a copy of the image. Purge gave that space back.
- **Opening is quick** (under 70 ms) because tile files are read when a pixel needs them, not at open. Saving only writes the history file, so it was also quick.
- **Tile size 256 was the fastest on this disk** and 512 the slowest; 128 wrote the least data but made the most files (3,780). With one run per size on a hard disk, the time differences could be noise or file-creation cost, and they need a repeat and an SSD run.

## Decision

Keep **256** as the default tile size for now. It was the fastest here and its disk cost is moderate (0.6 times the raw image with five branches). **128** is the candidate to revisit: it used 2.8 times less disk than 256. **512** was worse on disk and slower, so it is not a candidate with this workload. This decision is provisional until the runs below are done.

## What these numbers do not tell

- **The workload is small.** Real brush strokes are larger, longer and often use soft edges, so they touch more tiles. Expect real disk use to be higher. Also only about 15% of the 128 pixel tiles in the image were ever touched.
- **One run per size, one disk, one computer.** Not repeated, and no SSD. Please repeat on an SSD (`--dir` on the SSD) before trusting the time differences.
- **Memory of the whole program is not measured on Windows.** It is shown on Linux only, so peak memory is still open.
- **`sync_all` for tile files is still undecided.** These runs wrote tile files without it. The cost of syncing each tile was not measured; it is the next measurement to take before deciding.
- **Compression was not tried.** It needs a crate (for example flate2 or zstd) and is a separate step.
- **The check is a sample.** About one painted pixel in 64 is remembered, and at most 2,000 of those are checked per branch, so most painted pixels are never compared.
- **No power-cut or full-disk tests.** The tool stops at its own disk limit, which was not reached.
