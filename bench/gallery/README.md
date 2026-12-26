# Gallery: images, timings and crossings

Everything in `docs/images/gallery/` comes from the public projects in `cases.json`, each at the commit given there, plus
the Mermaid examples in `tests/corpus/`. Results: [`results.md`](results.md) (from `results.json`),
[`crossings.json`](crossings.json), and `drawn.json` (what eel reported for each input).

## Rerun

Needs git, Node 24, npm, conda (for Graphviz 14.1.2), Python 3 with Pillow, and `cargo build --release`. macOS, for
`/usr/bin/time -l`. Downloads go to `$GALLERY_DIR`, by default `/tmp/eel-gallery`.

```sh
sh bench/gallery/fetch.sh
python3 -I bench/gallery/prepare.py
python3 -I bench/gallery/images.py
python3 -I bench/gallery/measure.py
python3 -I bench/gallery/crossings.py
python3 -I bench/gallery/report.py
```

## Method

- A new process for every run, warm file cache, SVG output, one unmeasured warm-up, then the median of 5.
- eel and `dot` are single processes: peak memory is from `/usr/bin/time -l`. For the Node tools it is the RSS of the
  process tree summed every 20 ms, which counts shared pages more than once and can miss short-lived processes.
- `mmdc` is mermaid-cli 11.17.1 with its own bundled Mermaid and Chromium, with the size limits in `mmdc.json` lifted.
  It is what people run today, but it is not Mermaid 13. The reference pictures are Mermaid 13.0.0 in Chromium (`shoot.mjs`).
- Mermaid 13 in Node is `mermaid-node.mjs`: SVG only, no browser, so its text measurement is approximate.
- The measurement waits up to `QUIET_WAIT` seconds for the 5-minute load to drop to 6, then runs anyway. The load is
  recorded with every result; treat timings taken under load as upper bounds.
- `documenso-er` and `calcom-er` are the Mermaid text prisma-erd-generator 3.4.0 writes for those schemas, with enums off
  and `view` blocks removed (`bench/announce_v070/prep.py`).
- Crossings are counted by `bench/metrics.py` on eel's layout and on the Mermaid 13 SVG, the same way for both.

SQL dumps, migration folders, GraphQL and graph JSON have no other-tool timing here. For migration folders, the closest
measured comparison is [`../announce-v070.md`](../announce-v070.md).
