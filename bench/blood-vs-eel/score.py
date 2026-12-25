import math, os, re, sys
import xml.etree.ElementTree as ET

EDGE_STROKES = {"blood": "#57606a", "eel": "#6b7589"}
STEPS = 16


def flatten(d):
    tokens = re.findall(r"[MLHVQCAZ]|-?\d+(?:\.\d+)?(?:e-?\d+)?", d)
    lines, line, pos, i, command = [], [], (0.0, 0.0), 0, None
    size = {"M": 2, "L": 2, "Q": 4, "C": 6, "A": 7}
    while i < len(tokens):
        if tokens[i].isalpha():
            command = tokens[i]
            i += 1
            if command == "Z":
                if line:
                    line.append(line[0])
                continue
        if command in "HV":
            value = float(tokens[i])
            i += 1
            pos = (value, pos[1]) if command == "H" else (pos[0], value)
            line.append(pos)
            continue
        values = [float(t) for t in tokens[i:i + size[command]]]
        i += size[command]
        end = (values[-2], values[-1])
        if command == "M":
            if len(line) > 1:
                lines.append(line)
            line = [end]
        elif command in "LA":
            line.append(end)
        else:
            controls = [pos] + [(values[k], values[k + 1]) for k in range(0, len(values), 2)]
            degree = len(controls) - 1
            for step in range(1, STEPS + 1):
                t = step / STEPS
                line.append(tuple(
                    sum(math.comb(degree, k) * (1 - t) ** (degree - k) * t ** k * p[axis] for k, p in enumerate(controls))
                    for axis in (0, 1)
                ))
        pos = end
    if len(line) > 1:
        lines.append(line)
    return lines


def crossing(a, b, c, d):
    den = (b[0] - a[0]) * (d[1] - c[1]) - (b[1] - a[1]) * (d[0] - c[0])
    if abs(den) < 1e-9:
        return None
    t = ((c[0] - a[0]) * (d[1] - c[1]) - (c[1] - a[1]) * (d[0] - c[0])) / den
    u = ((c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])) / den
    if 0.001 < t < 0.999 and 0.001 < u < 0.999:
        return (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]))
    return None


def node_boxes(root):
    boxes = []
    for el in root.iter():
        if el.get("fill") != "#f6f8fa" or el.get("fill-opacity"):
            continue
        if el.tag.endswith("rect"):
            x, y, w, h = (float(el.get(k)) for k in ("x", "y", "width", "height"))
            boxes.append((x, y, x + w, y + h))
        elif el.tag.endswith("path"):
            points = [p for line in flatten(el.get("d")) for p in line]
            boxes.append((min(p[0] for p in points), min(p[1] for p in points),
                          max(p[0] for p in points), max(p[1] for p in points)))
    return boxes


def lines_hidden_behind_boxes(segments, boxes, arrowheads):
    def unit(a, b):
        length = math.dist(a, b) or 1.0
        return ((b[0] - a[0]) / length, (b[1] - a[1]) / length)

    directed = [(a, b, unit(a, b)) for s in segments for a, b in (s, s[::-1])]
    hidden = set()
    for x0, y0, x1, y1 in boxes:
        def touches(p):
            return x0 - 8 <= p[0] <= x1 + 8 and y0 - 8 <= p[1] <= y1 + 8

        ends = [(b, u) for a, b, u in directed
                if touches(b) and all(math.dist(b, tip) > 6 for tip in arrowheads)]
        for i, (p, u) in enumerate(ends):
            for q, v in ends[i + 1:]:
                gap = math.dist(p, q)
                if gap < 4 or u[0] * v[0] + u[1] * v[1] > -0.999:
                    continue
                along = ((q[0] - p[0]) / gap, (q[1] - p[1]) / gap)
                middle = ((p[0] + q[0]) / 2, (p[1] + q[1]) / 2)
                if along[0] * u[0] + along[1] * u[1] > 0.999 and x0 < middle[0] < x1 and y0 < middle[1] < y1:
                    hidden.add((round(p[0]), round(p[1]), round(q[0]), round(q[1])))
    return len(hidden)


def arrowhead_points(root, side):
    return [p for el in root.iter()
            if el.tag.endswith("path") and el.get("fill") == EDGE_STROKES[side]
            for line in flatten(el.get("d")) for p in line]


def is_edge(el, side):
    return el.tag.endswith("path") and (
        el.get("stroke") == EDGE_STROKES[side] or (side == "eel" and el.get("class") == "e"))


def score(path, side):
    root = ET.parse(path).getroot()
    segments = []
    for el in root.iter():
        if is_edge(el, side):
            for line in flatten(el.get("d")):
                segments += list(zip(line, line[1:]))
    segments.sort(key=lambda s: min(s[0][0], s[1][0]))
    found = {}
    for i, (a, b) in enumerate(segments):
        right = max(a[0], b[0])
        for c, d in segments[i + 1:]:
            if min(c[0], d[0]) > right:
                break
            if max(a[1], b[1]) < min(c[1], d[1]) or max(c[1], d[1]) < min(a[1], b[1]):
                continue
            hit = crossing(a, b, c, d)
            if hit:
                found[(round(hit[0] / 2), round(hit[1] / 2))] = hit
    box = [float(v) for v in root.get("viewBox").split()]
    ink = sum(math.dist(a, b) for a, b in segments)
    hidden = {"hidden_behind_boxes": lines_hidden_behind_boxes(segments, node_boxes(root), arrowhead_points(root, side))} if side == "blood" else {}
    return {**hidden, "crossings": len(found), "edge_length": round(ink), "width": round(box[2]), "height": round(box[3])}


if __name__ == "__main__":
    import json
    work = os.path.abspath(sys.argv[1])
    scores = {}
    for file in sorted(os.listdir(f"{work}/inputs")):
        name = file.removesuffix(".mmd")
        if name.startswith("sequence"):
            continue
        scores[name] = {}
        for side in EDGE_STROKES:
            svg = f"{work}/results/{name}.{side}.svg"
            if os.path.exists(svg) and os.path.getsize(svg):
                scores[name][side] = score(svg, side)
        print(name, scores[name])
    json.dump(scores, open(f"{work}/results/score.json", "w"), indent=1)
