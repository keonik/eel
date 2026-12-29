# First run: eel 0.8.0 (Rust) against the Blood port at `59379d7` (2026-12-28)

Superseded by [the current results](README.md). Kept for the before and after.

For what eel is sold on, memory and footprint, neither side wins overall: peak memory and binary size are within 20% on
ordinary diagrams. Rust uses much less memory for large PNGs. Blood builds 13x faster from clean and about 70x faster
after an edit. Rust is faster: 3.4x over the corpus with the port as it stands, level with the port's file write changed
to match eel's, and still ahead on PNG and large graphs.

A gap counts as a win only at about 20% or more. Full tables are in [`results.md`](results.md), raw runs in
[`results/`](results). MB is 1,048,576 bytes.

## What was compared

| | Rust | Blood |
|---|---|---|
| source | `v0.8.0` (`35a80e81`) | PR 38 at `59379d78`, the port |
| compiler | rustc 1.100.0 | Blood 0.0.25, the latest release on the day |
| flags | the release profile: `opt-level=3`, LTO, one codegen unit, `panic=abort`, stripped | `blood build` default (release), as `blood/build.sh` and CI build it |
| layout threads | up to 8 | 1 |

Both binaries gave the same result on all 17,327 scoreboard cases on this machine
([`results/scoreboard.md`](results/scoreboard.md)).

Blood's other flags, over 30 small and 1,000-node inputs ([`results/flags.json`](results/flags.json)): `--lto full` was
12% faster than the default and `--opt 3` level, both short of a win; `--opt s` gave a 21% smaller binary and was 41%
slower. None changed memory. The default was kept. PGO was used on neither side.

## Binary size

| build | Rust bytes | Blood bytes | Blood against Rust |
|---|--:|--:|--:|
| stripped, with PNG | 8,357,312 | 7,421,584 | 11% smaller |
| xz -9, with PNG | 2,951,188 | 2,549,572 | 14% smaller |
| stripped, without PNG | 6,387,376 | 7,288,936 | 14% larger |
| xz -9, without PNG | 2,264,436 | 2,502,696 | 11% larger |

**Neither.** Dropping PNG takes 2.0 MB off eel and 0.1 MB off the port. The port has no PNG switch, so its build without
PNG is a copy with `png_save` replaced by an error (`prepare.sh`).

## Peak memory

Over the corpus, one process per case:

| set | Rust MB | Blood MB | Blood against Rust |
|---|--:|--:|--:|
| 17,327 cases, median case | 2.9 | 3.3 | +13% |
| 17,327 cases, largest case | 76 | 84 | +11% |
| all 16,498 PNGs, median case | 6.6 | 5.6 | -15% |
| all 16,498 PNGs, largest case | 601 | 900 | +50% |

Blood used 20% or more memory than Rust in 4,471 of the 17,327 cases, and 20% or less in 22. Most of those are a few
hundred kilobytes on a 3 MB process.

Size sweep, SVG, MB as Rust / Blood (Blood against Rust):

| nodes | flowchart dag | flowchart layers | flowchart clusters | class | state | ER |
|--:|--:|--:|--:|--:|--:|--:|
| 100 | 3.9 / 4.6 (+20%) | 3.9 / 4.6 (+19%) | 4.1 / 4.7 (+15%) | 4.9 / 5.7 (+15%) | 4.3 / 5.0 (+17%) | 5.0 / 5.4 (+9%) |
| 250 | 4.6 / 5.3 (+17%) | 4.5 / 5.3 (+18%) | 5.2 / 5.8 (+10%) | 7.0 / 8.6 (+23%) | 4.8 / 5.7 (+18%) | 6.8 / 9.5 (+38%) |
| 500 | 5.6 / 6.7 (+20%) | 5.3 / 6.5 (+23%) | 7.1 / 7.9 (+12%) | 13.4 / 16.5 (+23%) | 7.3 / 8.4 (+15%) | 10.9 / 16.3 (+50%) |
| 1,000 | 7.4 / 8.1 (+10%) | 6.8 / 8.3 (+22%) | 12.7 / 13.6 (+7%) | 25.5 / 43.3 (+70%) | 12.3 / 15.2 (+23%) | 32.2 / 38.8 (+21%) |
| 1,500 | 10.0 / 10.5 (+5%) | 8.7 / 10.7 (+23%) | 13.1 / 12.8 (-2%) | 31.6 / 32.6 (+3%) | 21.0 / 23.1 (+10%) | 43.1 / 71.5 (+66%) |
| 2,000 | 16.2 / 17.9 (+10%) | 10.0 / 13.1 (+31%) | 26.4 / 20.8 (-21%) | 48.7 / 52.9 (+9%) | 21.5 / 19.6 (-9%) | over 120 s |
| 4,000 | 56.1 / 48.3 (-14%) | 16.2 / 23.4 (+44%) | 85.7 / 64.8 (-24%) | 128 / 121 (-6%) | 38.9 / 33.4 (-14%) | |
| 8,000 | 185 / 164 (-11%) | 27.6 / 40.3 (+46%) | 331 / 231 (-30%) | 373 / 387 (+4%) | 169 / 123 (-27%) | |
| 16,000 | 512 / 517 (+1%) | 50.6 / 78.9 (+56%) | 1,025 / 825 (-19%) | 1,276 / 1,220 (-4%) | 357 / 350 (-2%) | |
| 32,000 | 1,958 / 2,041 (+4%) | 113 / 159 (+40%) | 4,028 / 3,066 (-24%) | 4,823 / 4,344 (-10%) | 1,852 / 1,566 (-15%) | |
| 64,000 | 7,659 / 8,070 (+5%) | 225 / 315 (+40%) | 15,425 / 11,786 (-24%) | 18,681 / 14,557 (-22%) | 6,540 / 5,467 (-16%) | |

PNG:

| nodes | flowchart dag | ER |
|--:|--:|--:|
| 100 | 278 / 331 (+19%) | 405 / 401 (-1%) |
| 250 | 399 / 544 (+36%) | 426 / 424 (0%) |
| 500 | 405 / 756 (+87%) | 464 / 476 (+3%) |
| 1,000 | 421 / 701 (+66%) | 522 / 597 (+14%) |
| 1,500 | 436 / 835 (+92%) | 593 / 623 (+5%) |
| 2,000 | 448 / 784 (+75%) | over 120 s |
| 4,000 | 528 / 1,124 (+113%) | |

Where the curves cross (SVG): on the dag flowcharts Blood drops below Rust between 2,000 and 4,000 nodes and is level
again from 16,000; on clustered flowcharts it drops below between 1,000 and 2,000 and stays 19-30% lower; on state
diagrams between 1,500 and 2,000; on class diagrams only clearly at 64,000. On layered flowcharts and ER it never does.

**Node ceiling:** none found. Both drew flowcharts, class and state diagrams of 64,000 nodes. ER stops both the same
way: 1,500 entities takes about 45 s, and 2,000 is over the 120 s limit used here.

**Neither overall; Rust for PNG.** What causes the differences was not established.

## Build time

Median of 5, seconds, with a fresh compiler cache for every clean build:

| | Rust | Blood | Rust without PNG |
|---|--:|--:|--:|
| clean | 86.6 | 6.51 | 70.6 |
| nothing changed | 0.04 | 0.09 | 0.03 |
| one message edited in the pie parser | 78.0 | 1.02 | 68.6 |
| one constant edited in the layout | 77.9 | 1.15 | 68.7 |

**Blood**: 13x faster from clean, 76x and 68x after an edit. These are release builds; Rust's profile redoes link-time
optimisation for any edit, and a development profile was not measured. The Blood times include `gen_font.py`.

## Speed

Total wall time of one run per corpus case, medians summed:

| | Rust s | Blood s | Blood against Rust |
|---|--:|--:|--:|
| port as it stands, 17,327 cases, 5 rounds | 46.9 | 159.7 | 3.4x slower |
| port with a plain file write, 3 rounds | 26.5 | 27.5 | +4% |
| the same, without the 312 PNG cases | 25.1 | 24.5 | -2% |
| the same, the 312 PNG cases | 1.4 | 3.0 | 2.1x slower |
| all 16,498 PNGs, port as it stands, 1 round | 262 | 410 | +56% |

**Why the first row.** The port writes files with `std.sys.Fs.write`, which calls `fsync` on the file and on its folder;
eel calls `std::fs::write`, which does neither. That costs the port about 10 ms for every file it writes. It also slowed
the Rust runs taking turns with it: the same Rust binary took 46.9 s in that run and 26.5 s in the other. So read 3.4x
as what was measured, not as the difference in compute. `plain-write.py` is the change; it is not applied in `blood/`.

Per group, as the port stands, it is 3.0x to 4.7x slower for every one except c4beta (+78%), graphql (+55%) and stdin
(2.7x). With the plain write every Mermaid type is within 11% of Rust; the groups further behind are png, sql (3 cases),
migrations (6), outputs, flags and themes ([`results.md`](results.md), "corpus-plainwrite").

At larger sizes, with the plain write (SVG): layered flowcharts stay within 15% from 4,000 nodes; clustered, dag, class
and state diagrams take 50% to 115% longer from 4,000 nodes up; ER is level (within 6%) from 250 entities, and 2.5x
slower at 100. eel lays out on threads and the port does not, which may be why; that was not tested. In PNG the port
takes up to 2.8x as long, and is level on ER from 1,000 entities.

**Rust.**

## What differed besides speed

The scoreboard matches, but on generated graphs larger than anything in it, some PNGs are outside its tolerance:
flowcharts of 1,500, 2,000 and 4,000 nodes and ER of 1,500. At 1,500 and 4,000 flowchart nodes the mean channel
difference is 1.6 and 2.7 of 255 (the limit is 1), with under 0.5% of pixels far off. Hairlines in these very downscaled
pictures are drawn differently. The SVGs match.

## Method and run record

- A new process for every run, sides taking turns, warm file cache. Wall time from `posix_spawn` to exit; peak memory
  from `wait4`, the RSS the kernel records for the process.
- Sweep: 5 runs a side up to 4,000 nodes, 1 above. Inputs come from `scripts/gen_*.py` and `gen_er.py`.
- Apple M4 Max (16 cores, 128 GB), macOS 27.3.1, AC power.
- One measured run at a time under a shared lock, none starting with the 1-minute load over 6 or between :55 and :10.
  A run paused for load over 8, memory pressure, a CI job or a local model request; every pause, start and end time and
  load is in the `run` record of each file in `results/`.

| phase | start | end (EST) | load at start | pauses |
|---|---|---|--:|--:|
| flags | 12-28 03:20 | 03:32 | 1.6 | 2 |
| corpus | 12-28 03:32 | 04:13 | 2.0 | 8 |
| all PNGs | 12-28 04:13 | 04:25 | 2.5 | 3 |
| sweep | 12-28 04:26 | 05:22 | 2.4 | 14 |
| build | 12-28 05:22 | 06:17 | 2.4 | 6 |
| corpus, plain write | 12-28 12:37 | 12:40 | 5.2 | 1 |
| sweep, plain write | 12-28 12:40 | 13:53 | 4.8 | 15 |

The first hold ran from 03:20 to 06:21 on 28 December, the second from 12:32 to 13:53.

## Rerun

Needs Blood 0.0.25, Rust, Python 3 with Pillow, and macOS. `prepare.sh` builds the four binaries under `/tmp/eel-rvb`;
`run-all.sh` runs every phase through the shared lock:

```sh
sh bench/rust-or-blood/prepare.sh
bench/rust-or-blood/with-lock.sh my-queue-line "eel rust-or-blood" bench/rust-or-blood/run-all.sh
python3 -I bench/rust-or-blood/report.py
```
