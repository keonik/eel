# Rerun on Blood 0.0.28 (2026-12-31)

The same comparison with the port at `f1ab76f`, unchanged, built with Blood 0.0.28 (`anomalyco/blood` release 0.0.28,
`#43475fb3`, store vintage `#b6a0044a`) instead of 0.0.25, and rustc 1.100.0 as before. The port needed no source
change. Both binaries match on all 17,327 cases ([`scoreboard.md`](results-blood-0.0.28/scoreboard.md)). Tables are in
[`results-blood-0.0.28.md`](results-blood-0.0.28.md), old against new in
[`compare-blood-0.0.28.md`](compare-blood-0.0.28.md), raw runs in [`results-blood-0.0.28/`](results-blood-0.0.28).

| measure, Rust / Blood | Blood 0.0.25 | Blood 0.0.28 |
|---|---|---|
| median case, ms | 1.45 / 1.46 | 1.52 / 1.51 |
| corpus time | 26.7 / 28.6 s (1.07x) | 28.2 / 29.5 s (1.05x) |
| the 312 PNG cases | 1.45 / 3.09 s (2.14x) | 1.53 / 3.05 s (1.99x) |
| class diagram of 64,000 nodes, SVG | 30.1 / 60.8 s (2.02x) | 34.7 / 60.7 s (1.75x) |
| median case peak memory | 2.9 / 3.5 MB | 2.9 / 3.5 MB |
| stripped binary | 8.36 / 7.64 MB | 8.36 / 7.44 MB |
| stripped, without PNG | 6.39 / 7.52 MB | 6.39 / 7.31 MB |
| clean build | 86.7 / 6.66 s | 85.9 / 6.00 s |
| rebuild, parser edit | 78.0 / 1.06 s | 77.3 / 0.79 s |
| rebuild, layout edit | 78.0 / 1.53 s | 77.4 / 1.15 s |

The Rust binaries are the same files in both runs, yet many Rust times read higher in the second, so compare the ratios
and not the times across runs. Peak memory is essentially unchanged. The verdicts below do not change.

Another job (a draft render) ran beside the sweep between 19:36:50 and 19:56:00 EST on 31 December. The 70 of 74 sweep
rows with a sample in that window were run again and replaced in `sweep.json`; `sweep-run1.json` is the disturbed run and
`sweep-repeat.json` the repeat. The corpus and PNG passes were run twice; `*-run1.*` are the first passes and the tables
use the second. [`run-blood-0.0.28.sh`](run-blood-0.0.28.sh) runs each phase.

# eel 0.8.0 (Rust) against the Blood port at `f1ab76f`, Blood 0.0.25 (2026-12-29)

It replaces [the first run](first-run.md), taken before the port wrote files as eel does and
laid out on threads.

**Speed is now level for everyday SVG and Rust is still ahead on PNG and large graphs.** Peak memory favours Rust,
narrowly: the median corpus case is 21% higher in the port, though that is 0.6 MB, and large PNGs take up to twice as
much. Binary size is level. Blood builds 13x faster from clean and 51-73x faster after an edit.

A gap counts as a win only at about 20% or more. Full tables are in [`results-f1ab76f.md`](results-f1ab76f.md), raw runs
in [`results-f1ab76f/`](results-f1ab76f). MB is 1,048,576 bytes.

## Before and after

Rust is the same `v0.8.0` binary in both runs. "Blood vs Rust" is (Blood - Rust) / Rust.

| measure | first run, `59379d7` | now, `f1ab76f` |
|---|---|---|
| corpus time, 17,327 cases | 46.9 / 159.7 s (3.4x) | 26.7 / 28.6 s (+7%) |
| the same without PNG cases | 45.4 / 154.8 s (3.4x) | 25.3 / 25.5 s (+1%) |
| the 312 PNG cases | 1.5 / 4.9 s (3.2x) | 1.4 / 3.1 s (2.1x) |
| all 16,498 PNGs, time | 262 / 410 s (+56%) | 260 / 306 s (+18%) |
| corpus peak memory, median case | 2.9 / 3.3 MB (+13%) | 2.9 / 3.5 MB (+21%) |
| corpus peak memory, largest case | 76 / 84 MB (+11%) | 76 / 85 MB (+12%) |
| all PNGs peak memory, median | 6.6 / 5.6 MB (-15%) | 6.6 / 5.8 MB (-12%) |
| all PNGs peak memory, largest | 601 / 900 MB (+50%) | 601 / 902 MB (+50%) |
| cases where Blood uses 20% or more memory than Rust | 4,471 | 12,049 |
| stripped binary | 8.36 / 7.42 MB (-11%) | 8.36 / 7.64 MB (-9%) |
| xz -9 | 2.95 / 2.55 MB (-14%) | 2.95 / 2.63 MB (-11%) |
| stripped, without PNG | 6.39 / 7.29 MB (+14%) | 6.39 / 7.52 MB (+18%) |
| xz -9, without PNG | 2.26 / 2.50 MB (+11%) | 2.26 / 2.59 MB (+14%) |
| clean build | 86.6 / 6.5 s | 86.7 / 6.7 s |
| rebuild, parser edit | 78.0 / 1.02 s | 78.0 / 1.07 s |
| rebuild, layout edit | 77.9 / 1.15 s | 78.0 / 1.53 s |

Binary sizes are in millions of bytes. The first run's Rust times were slowed by the port's `fsync` calls
running between them, which is why the same Rust binary reads 46.9 s there and 26.7 s now.

## Threads

eel has no thread setting. The port's pool is as wide as the machine (16 here); `BLOOD_THREADS` was unset. Peak threads
of one process, main thread included, sampled every 0.5 ms, best of 3 ([`threads.json`](results-f1ab76f/threads.json)):

| input | Rust | Blood |
|---|--:|--:|
| flowchart of 32,000 or 64,000 nodes, class diagram of 64,000 | 9 | 9 |
| two separate 4,000-node components | 19 | 17 |
| ER of 500 or 1,000 entities | 2 | 1 |

## Size sweep

SVG peak memory, MB as Rust / Blood (Blood vs Rust):

| nodes | flowchart dag | flowchart layers | flowchart clusters | class | state | ER |
|--:|--:|--:|--:|--:|--:|--:|
| 100 | 3.9 / 4.8 (+22%) | 3.9 / 4.8 (+22%) | 4.1 / 5.0 (+21%) | 4.9 / 5.7 (+16%) | 4.3 / 5.4 (+23%) | 5.0 / 6.3 (+27%) |
| 250 | 4.6 / 5.3 (+17%) | 4.5 / 5.3 (+18%) | 5.2 / 5.9 (+12%) | 7.1 / 8.1 (+15%) | 4.8 / 5.8 (+22%) | 6.9 / 9.3 (+35%) |
| 500 | 5.6 / 6.6 (+17%) | 5.3 / 6.3 (+19%) | 7.1 / 7.8 (+9%) | 13.5 / 14.5 (+7%) | 7.3 / 8.1 (+11%) | 12.6 / 17.3 (+38%) |
| 1,000 | 7.3 / 7.6 (+3%) | 6.9 / 7.8 (+14%) | 13.2 / 13.5 (+2%) | 25.6 / 38.3 (+50%) | 12.3 / 14.1 (+14%) | 32.1 / 35.6 (+11%) |
| 1,500 | 10.0 / 9.8 (-2%) | 8.7 / 9.8 (+13%) | 13.2 / 16.3 (+24%) | 31.4 / 38.6 (+23%) | 21.0 / 21.8 (+4%) | 42.9 / 64.1 (+49%) |
| 2,000 | 16.2 / 21.1 (+30%) | 10.0 / 11.9 (+19%) | 26.7 / 28.4 (+6%) | 49.4 / 62.6 (+27%) | 21.5 / 24.8 (+16%) | over 120 s |
| 4,000 | 56.7 / 62.9 (+11%) | 16.7 / 20.9 (+25%) | 85.8 / 86.5 (+1%) | 130 / 155 (+19%) | 38.9 / 40.3 (+4%) |  |
| 8,000 | 182 / 238 (+31%) | 28.3 / 35.4 (+25%) | 328 / 346 (+6%) | 372 / 477 (+28%) | 169 / 169 (-0%) |  |
| 16,000 | 512 / 640 (+25%) | 50.9 / 73.1 (+44%) | 1,024 / 947 (-8%) | 1,277 / 1,251 (-2%) | 357 / 432 (+21%) |  |
| 32,000 | 1,960 / 2,222 (+13%) | 116 / 151 (+30%) | 4,028 / 3,426 (-15%) | 4,823 / 4,634 (-4%) | 1,852 / 1,743 (-6%) |  |
| 64,000 | 7,659 / 8,469 (+11%) | 228 / 295 (+29%) | 15,426 / 12,842 (-17%) | 18,682 / 17,140 (-8%) | 6,542 / 5,914 (-10%) |  |

PNG peak memory:

| nodes | flowchart dag | ER |
|--:|--:|--:|
| 100 | 278 / 329 (+18%) | 405 / 399 (-1%) |
| 250 | 399 / 545 (+36%) | 425 / 419 (-1%) |
| 500 | 405 / 756 (+87%) | 464 / 468 (+1%) |
| 1,000 | 421 / 703 (+67%) | 525 / 596 (+14%) |
| 1,500 | 436 / 837 (+92%) | 594 / 623 (+5%) |
| 2,000 | 449 / 789 (+76%) | over 120 s |
| 4,000 | 526 / 1,142 (+117%) |  |

SVG wall time, ms:

| nodes | flowchart dag | flowchart layers | flowchart clusters | class | state | ER |
|--:|--:|--:|--:|--:|--:|--:|
| 100 | 2.6 / 2.6 (-2%) | 2.5 / 2.6 (+2%) | 3.1 / 3.7 (+18%) | 4.2 / 4.5 (+7%) | 3.1 / 3.6 (+13%) | 79.4 / 78.9 (-1%) |
| 250 | 3.3 / 3.7 (+12%) | 3.2 / 3.3 (+1%) | 5.3 / 6.3 (+18%) | 11.9 / 13.7 (+15%) | 3.5 / 4.2 (+19%) | 406 / 380 (-6%) |
| 500 | 5.2 / 6.0 (+16%) | 4.1 / 4.3 (+5%) | 8.4 / 9.5 (+13%) | 30.9 / 36.5 (+18%) | 7.5 / 9.9 (+32%) | 1,965 / 1,855 (-6%) |
| 1,000 | 8.3 / 9.9 (+19%) | 7.7 / 8.3 (+9%) | 22.1 / 26.5 (+20%) | 59.5 / 67.7 (+14%) | 19.9 / 31.6 (+59%) | 11,244 / 10,966 (-2%) |
| 1,500 | 12.1 / 14.5 (+20%) | 10.0 / 10.4 (+4%) | 15.0 / 19.0 (+27%) | 43.1 / 68.5 (+59%) | 26.3 / 39.3 (+49%) | 43,962 / 42,018 (-4%) |
| 2,000 | 16.0 / 22.0 (+38%) | 15.0 / 16.2 (+8%) | 22.1 / 30.6 (+38%) | 60.8 / 101 (+66%) | 19.6 / 29.8 (+52%) | over 120 s |
| 4,000 | 34.6 / 53.7 (+55%) | 26.9 / 28.1 (+4%) | 56.2 / 92.2 (+64%) | 162 / 275 (+69%) | 37.4 / 56.2 (+50%) |  |
| 8,000 | 98.2 / 169 (+72%) | 51.3 / 44.1 (-14%) | 222 / 366 (+65%) | 511 / 897 (+75%) | 137 / 238 (+74%) |  |
| 16,000 | 208 / 322 (+55%) | 76.0 / 76.3 (+0%) | 797 / 1,209 (+52%) | 1,846 / 3,446 (+87%) | 361 / 545 (+51%) |  |
| 32,000 | 748 / 1,292 (+73%) | 155 / 156 (+1%) | 3,347 / 5,759 (+72%) | 7,671 / 14,050 (+83%) | 1,983 / 3,115 (+57%) |  |
| 64,000 | 3,391 / 5,826 (+72%) | 298 / 299 (+0%) | 15,500 / 23,054 (+49%) | 30,128 / 60,804 (+102%) | 8,248 / 13,063 (+58%) |  |

PNG wall time, ms:

| nodes | flowchart dag | ER |
|--:|--:|--:|
| 100 | 258 / 617 (+140%) | 519 / 1,012 (+95%) |
| 250 | 408 / 959 (+135%) | 1,016 / 1,442 (+42%) |
| 500 | 461 / 1,277 (+177%) | 2,957 / 3,368 (+14%) |
| 1,000 | 967 / 1,622 (+68%) | 13,188 / 13,286 (+1%) |
| 1,500 | 1,417 / 2,066 (+46%) | 48,093 / 47,076 (-2%) |
| 2,000 | 1,666 / 2,417 (+45%) | over 120 s |
| 4,000 | 2,630 / 3,666 (+39%) |  |

The port no longer goes 20% or more below Rust in memory at any size; in the first run it did on clustered flowcharts and
state diagrams of 4,000 to 8,000 nodes. On the large graphs that lay out on threads it now uses more (dag flowcharts of
8,000 nodes went from -11% to +31%, class diagrams of 8,000 from +4% to +28%). Relabelling and edge routing join
per-thread pieces in the port, which is a likely cause; it was not isolated.

**Node ceiling:** unchanged. None for flowcharts, class or state up to 64,000 nodes; both pass 120 s on 2,000 ER entities.

## Who wins

| point | wins | why |
|---|---|---|
| binary size | neither | within 18% in every build |
| peak memory | Rust, narrowly | median corpus case +21% (0.6 MB), large PNGs up to 2.2x; never 20% in Blood's favour on the sweep |
| build time | Blood | 13x from clean, 73x and 51x after an edit, release builds |
| speed | Rust on PNG and large graphs, level otherwise | SVG corpus +1%; 2.1x on the corpus PNG cases; large flowcharts, class and state diagrams up to 2x; ER SVG level at every size |

## Run record

Same machine, method, inputs and compilers as the [first run](first-run.md): Apple M4 Max (16 cores, 128 GB), macOS
27.3.1, Blood 0.0.25, rustc 1.100.0, AC power. 5 rounds for the corpus, the sweep up to 4,000 nodes and the builds; 1
for all PNGs and the larger sweep sizes. Both binaries matched on all 17,327 cases here
([`scoreboard.md`](results-f1ab76f/scoreboard.md)). The PNG outputs beyond tolerance are the same kind as before
(flowcharts of 1,500 nodes and more, ER of 1,500).

| phase | start (EST) | end | load at start | pauses |
|---|---|---|--:|--:|
| corpus | 12-28 23:14 | 23:19 | 4.3 | 0 |
| all PNGs | 12-28 23:19 | 23:31 | 4.7 | 5 |
| threads | 12-28 22:52 | 23:14 | 5.7 | 2 |
| sweep | 12-29 03:17 | 04:26 | 5.7 | 22 |
| build | 12-29 06:43 | 07:38 | 4.0 | 4 |

Pauses and their reasons are in the `run` record of each file.

## Rerun

```sh
RVB_REUSE_RUST=1 BLOOD_REF=f1ab76f sh bench/rust-or-blood/prepare.sh   # leave RVB_REUSE_RUST unset the first time
for phase in corpus sweep build; do
  bench/rust-or-blood/with-lock.sh my-queue-line "$phase" bench/rust-or-blood/run-f1ab76f.sh $phase
done
BLOOD_REF=f1ab76f RVB_RESULTS=results-f1ab76f python3 -I bench/rust-or-blood/measure.py sizes
```
