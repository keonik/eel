import csv
import gzip
import json
import os
import pathlib
import statistics

RESULTS = pathlib.Path(__file__).resolve().parent / os.environ.get('RVB_RESULTS', 'results')


def rows(label):
    return rows_in(RESULTS, label)


def rows_in(directory, label):
    with gzip.open(directory / f'{label}.csv.gz', 'rt') as source:
        for row in csv.DictReader(source):
            for name in ['rust', 'blood']:
                row[f'{name}_ms'] = statistics.median(float(v) for v in row[f'{name}_ms'].split())
                row[f'{name}_peak_rss_bytes'] = int(row[f'{name}_peak_rss_bytes'])
            yield row


def gap(blood, rust):
    percent = (blood - rust) / rust * 100
    times = f', {blood / rust:.1f}x' if blood >= 2 * rust else (f', Rust {rust / blood:.1f}x' if rust >= 2 * blood else '')
    return f'{percent:+.0f}%{times}'


def mb(value):
    return value / 1048576


def corpus_table(label):
    groups = {}
    for row in rows(label):
        groups.setdefault(row['group'], []).append(row)
    everything = [r for g in groups.values() for r in g]
    print(f'\n### {label}: time\n\n| group | cases | Rust total ms | Blood total ms | Blood vs Rust | median case Rust ms | median case Blood ms |\n|---|--:|--:|--:|--:|--:|--:|')
    for name, group in [*sorted(groups.items()), ('**all**', everything)]:
        rust, blood = (sum(r[f'{n}_ms'] for r in group) for n in ['rust', 'blood'])
        each = [statistics.median(r[f'{n}_ms'] for r in group) for n in ['rust', 'blood']]
        print(f'| {name} | {len(group)} | {rust:.0f} | {blood:.0f} | {gap(blood, rust)} | {each[0]:.2f} | {each[1]:.2f} |')
    print(f'\n### {label}: peak RSS, MB\n\n| group | cases | median Rust | median Blood | Blood vs Rust | largest Rust | largest Blood | Blood vs Rust |\n|---|--:|--:|--:|--:|--:|--:|--:|')
    for name, group in [*sorted(groups.items()), ('**all**', everything)]:
        middle = [statistics.median(r[f'{n}_peak_rss_bytes'] for r in group) for n in ['rust', 'blood']]
        top = [max(r[f'{n}_peak_rss_bytes'] for r in group) for n in ['rust', 'blood']]
        print(f'| {name} | {len(group)} | {mb(middle[0]):.1f} | {mb(middle[1]):.1f} | {gap(middle[1], middle[0])} | {mb(top[0]):.1f} | {mb(top[1]):.1f} | {gap(top[1], top[0])} |')
    higher = sum(r['blood_peak_rss_bytes'] >= 1.2 * r['rust_peak_rss_bytes'] for r in everything)
    lower = sum(r['blood_peak_rss_bytes'] <= 0.8 * r['rust_peak_rss_bytes'] for r in everything)
    print(f'\nPeak RSS by case: Blood 20% or more above Rust in {higher} of {len(everything)}, 20% or more below in {lower}.')
    slower = sum(r['blood_ms'] >= 1.2 * r['rust_ms'] for r in everything)
    faster = sum(r['blood_ms'] <= 0.8 * r['rust_ms'] for r in everything)
    print(f'Time by case: Blood 20% or more slower in {slower}, 20% or more faster in {faster}.')
    for name in ['rust', 'blood']:
        worst = max(everything, key=lambda r: r[f'{name}_peak_rss_bytes'])
        print(f'Largest {name}: {mb(worst[f"{name}_peak_rss_bytes"]):.0f} MB on {worst["case"]}')


def sweep_table(label):
    data = json.loads((RESULTS / f'{label}.json').read_text())['rows']
    print(f'\n### {label}')
    print('\n| input | output | nodes | Rust MB | Blood MB | Blood vs Rust | Rust ms | Blood ms | Blood vs Rust | same drawing |\n|---|---|--:|--:|--:|--:|--:|--:|--:|---|')
    for row in data:
        cells = []
        for name in ['rust', 'blood']:
            entry = row.get(name)
            ok = entry and entry['exit'] == 0
            cells.append((mb(entry['median_rss_bytes']), entry['median_ms']) if ok else None)
        failed = [f'{n}: exit {row[n]["exit"]}' for n in ['rust', 'blood'] if n in row and row[n]['exit'] != 0]
        rust, blood = cells
        show = lambda c, i, f: '-' if c is None else format(c[i], f)
        both = rust and blood
        print(f'| {row["kind"]} | {row["output"]} | {row["nodes"]} | {show(rust, 0, ".1f")} | {show(blood, 0, ".1f")} | {gap(blood[0], rust[0]) if both else "-"} | {show(rust, 1, ".0f")} | {show(blood, 1, ".0f")} | {gap(blood[1], rust[1]) if both else "-"} | {"; ".join(failed) or {True: "yes", False: "no", None: "-"}[row.get("outputs_match")]} |')


def small_tables():
    sizes = json.loads((RESULTS / 'sizes.json').read_text())['bytes']
    print('\n| build | Rust bytes | Blood bytes | Blood vs Rust |\n|---|--:|--:|--:|')
    for label, key, suffix in [('stripped, with PNG', 'stripped', ''), ('xz -9, with PNG', 'xz9', ''), ('stripped, without PNG', 'stripped', '-nopng'), ('xz -9, without PNG', 'xz9', '-nopng')]:
        rust, blood = sizes[f'rust{suffix}'][key], sizes[f'blood{suffix}'][key]
        print(f'| {label} | {rust:,} | {blood:,} | {gap(blood, rust)} |')
    path = RESULTS / 'build.json'
    if path.exists():
        times = json.loads(path.read_text())['seconds']
        print('\n| build | Rust s (min-max) | Blood s (min-max) | Blood vs Rust | Rust without PNG s | runs |\n|---|--:|--:|--:|--:|--:|')
        for key in ['clean', 'noop', 'leaf', 'core']:
            values = {n: times[n][key] for n in times}
            cell = lambda n: f'{statistics.median(values[n]):.2f} ({min(values[n]):.2f}-{max(values[n]):.2f})'
            print(f'| {key} | {cell("rust")} | {cell("blood")} | {gap(statistics.median(values["blood"]), statistics.median(values["rust"]))} | {cell("rust-nopng")} | {len(values["rust"])} |')


if __name__ == '__main__':
    small_tables()
    for label in ['corpus', 'png-all', 'corpus-plainwrite']:
        if (RESULTS / f'{label}.csv.gz').exists():
            corpus_table(label)
    for label in ['sweep', 'sweep-plainwrite']:
        if (RESULTS / f'{label}.json').exists():
            sweep_table(label)
