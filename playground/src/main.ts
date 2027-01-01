import init, { render_svg, render_svg_with_layout, to_excalidraw_svg, to_excalidraw_svg_with_layout } from "../pkg/eel.js";
import wasmUrl from "../pkg/eel_bg.wasm?url";
import { SAMPLES } from "./samples";
import { classOp, classType, edgeKeys, erOp, erType, ER_LEFT, ER_RIGHT, flowOp, flowType, kindOf, replaceOp, textEdges, type End, type Kind, type Stroke, type TextEdge } from "./lines";
import { decode, encode, type Doc, type Pins, type Vias } from "./state";
import "./style.css";

const THEMES = ["paper", "midnight", "blueprint", "sage", "ember", "mono", "base", "default", "forest", "dark", "neutral"];
const LINES = ["straight", "curved", "orthogonal"];
const DRAGGABLE = "g.node[data-id], g.entity[data-id]";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const srcEl = $<HTMLTextAreaElement>("src");
const themeEl = $<HTMLSelectElement>("theme");
const linesEl = $<HTMLSelectElement>("lines");
const sampleEl = $<HTMLSelectElement>("sample");
const previewEl = $("preview");
const errorEl = $("error");
const hintEl = $("hint");
const resetEl = $<HTMLButtonElement>("reset");
const toastEl = $("toast");

const doc: Doc = { src: SAMPLES.flowchart, theme: "paper", lines: "", pins: {}, vias: {} };
let svg = "";
let draggable = false;
/** where eel put each box in the drawing now showing: the starting point of a drag */
let boxes = new Map<string, Pt>();

for (const t of THEMES) themeEl.add(new Option(t, t));
for (const l of LINES) linesEl.add(new Option(`${l} lines`, l));
for (const k of Object.keys(SAMPLES)) sampleEl.add(new Option(k, k));

function layoutJson(pins: Pins, vias: Vias = doc.vias): string {
  const list = Object.entries(pins).map(([id, [x, y]]) => ({ id, x, y }));
  const edges = Object.entries(vias).map(([id, via]) => ({ id, via }));
  // ER diagrams read `entities`, the rest read `nodes`
  return JSON.stringify({ nodes: list, entities: list, edges });
}

type Pt = [number, number];
/** a line as eel drew it: its route, and the bend points it honoured */
interface Line { id: string; from: string; to: string; route: Pt[]; via: Pt[]; ortho: boolean }
let lines = new Map<string, Line>();
let sizes = new Map<string, Pt>();
let selected: string | null = null;

function readLayout(svgText: string): { boxes: Map<string, Pt>; sizes: Map<string, Pt>; lines: Map<string, Line> } {
  const out = { boxes: new Map<string, Pt>(), sizes: new Map<string, Pt>(), lines: new Map<string, Line>() };
  const hit = /<metadata id="(?:eel|erd)-layout"><!\[CDATA\[([\s\S]*?)\]\]><\/metadata>/.exec(svgText);
  if (!hit) return out;
  try {
    const v = JSON.parse(hit[1]);
    for (const n of v.nodes ?? v.entities ?? []) {
      out.boxes.set(String(n.id), [n.x, n.y]);
      out.sizes.set(String(n.id), [n.w ?? 0, n.h ?? 0]);
    }
    for (const e of v.edges ?? []) {
      out.lines.set(String(e.id), { id: String(e.id), from: String(e.from), to: String(e.to), route: e.route ?? [], via: e.via ?? [], ortho: !!e.ortho });
    }
  } catch {}
  return out;
}

/** draw `doc`; keeps the last good drawing (dimmed) on a parse error and says what went wrong */
function draw(): void {
  let out: string | null = null;
  let err = "";
  try {
    out = render_svg_with_layout(doc.src, doc.theme, layoutJson(doc.pins), doc.lines);
    draggable = true;
  } catch {
    // not a type that takes a layout (or a layout that no longer fits): draw it plainly
    try {
      out = render_svg(doc.src, doc.theme, doc.lines);
      draggable = false;
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    }
  }
  errorEl.hidden = !err;
  errorEl.textContent = err;
  previewEl.classList.toggle("stale", !!err);
  if (out !== null) {
    svg = out;
    previewEl.innerHTML = out;
    ({ boxes, sizes, lines } = readLayout(out));
    if (draggable) forgetLostLines();
    paintLines();
  }
  previewEl.classList.toggle("drag", draggable);
  resetEl.disabled = Object.keys(doc.pins).length === 0 && Object.keys(doc.vias).length === 0;
  showLineBar();
  hintEl.textContent = err ? "Showing the last drawing that worked." : draggable ? "Drag a box to move it, or drag a line to reshape it; tap a line to change its kind. Your link keeps it all." : "This diagram type is drawn as laid out (boxes can't be moved).";
}

let saveTimer = 0;
function scheduleSave(): void {
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(async () => history.replaceState(null, "", await encode(doc)), 250);
}

function toast(msg: string): void {
  toastEl.textContent = msg;
  toastEl.hidden = false;
  clearTimeout((toast as any).t);
  (toast as any).t = setTimeout(() => (toastEl.hidden = true), 1800);
}

$("copy").addEventListener("click", async () => {
  const hash = await encode(doc);
  history.replaceState(null, "", hash);
  try {
    await navigator.clipboard.writeText(location.href);
    toast("Link copied");
  } catch {
    prompt("Copy this link", location.href);
  }
});

function changed(): void {
  draw();
  scheduleSave();
}

srcEl.addEventListener("input", () => {
  doc.src = srcEl.value;
  changed();
});
themeEl.addEventListener("change", () => {
  doc.theme = themeEl.value;
  changed();
});
linesEl.addEventListener("change", () => {
  doc.lines = linesEl.value;
  changed();
});
sampleEl.addEventListener("change", () => {
  if (!sampleEl.value) return;
  doc.src = SAMPLES[sampleEl.value];
  doc.pins = {};
  doc.vias = {};
  selected = null;
  srcEl.value = doc.src;
  sampleEl.value = "";
  changed();
});
resetEl.addEventListener("click", () => {
  doc.pins = {};
  doc.vias = {};
  selected = null;
  changed();
});

interface BoxDrag { kind: "box"; id: string; from: Pt; x0: number; y0: number; scale: number }
/** a line being reshaped: the points it had when the grab began, and what moves */
interface LineDrag {
  kind: "line";
  id: string;
  /** "grab" has not moved far enough to be a drag yet */
  phase: "grab" | "via" | "seg";
  x0: number;
  y0: number;
  scale: number;
  /** where the pointer went down, in drawing units */
  at: Pt;
  base: Pt[];
  route: Pt[];
  /** the point (via) or segment (seg) being moved */
  index: number;
  /** the point the grab starts from (on the line) */
  anchor: Pt;
  inserted: boolean;
  moved: boolean;
}
let drag: BoxDrag | LineDrag | null = null;
let raf = 0;

const round = (v: number) => Math.round(v * 10) / 10;
const SLOP = 4;

function toUser(root: SVGSVGElement, cx: number, cy: number): Pt {
  const m = root.getScreenCTM();
  if (!m) return [cx, cy];
  const p = new DOMPoint(cx, cy).matrixTransform(m.inverse());
  return [p.x, p.y];
}

/** the box a drawing point is on: a line's grab area reaches over the edge of the boxes it meets */
function boxAt(p: Pt): string | null {
  for (const [id, [x, y]] of boxes) {
    const [w, h] = sizes.get(id) ?? [0, 0];
    if (p[0] >= x && p[0] <= x + w && p[1] >= y && p[1] <= y + h) return id;
  }
  return null;
}

/** pin every box where it is now, so only what is dragged moves (the rest would re-flow around it) */
function pinAll(): void {
  for (const [k, pos] of boxes) doc.pins[k] ??= pos;
}

previewEl.addEventListener("pointerdown", (ev) => {
  if (!draggable || !ev.isPrimary || ev.button > 0) return;
  const target = ev.target as Element;
  const root = previewEl.querySelector("svg");
  const ctm = root?.getScreenCTM();
  if (!root || !ctm) return;
  const handle = target.closest<SVGElement>(".h");
  const hit = target.closest<SVGElement>(".line-hit");
  const under = hit && !handle ? boxAt(toUser(root, ev.clientX, ev.clientY)) : null;
  if (handle || (hit && !under)) {
    const id = (handle ?? hit)!.dataset.line!;
    const line = lines.get(id);
    if (!line) return;
    const at = toUser(root, ev.clientX, ev.clientY);
    const seg = handle?.dataset.seg !== undefined ? Number(handle.dataset.seg) : nearest(line.route, at).seg;
    const d: LineDrag = { kind: "line", id, phase: "grab", x0: ev.clientX, y0: ev.clientY, scale: ctm.a || 1, at, base: [], route: line.route, index: seg, anchor: at, inserted: false, moved: false };
    if (handle?.classList.contains("via")) {
      d.phase = "via";
      d.base = line.route.slice(1, -1);
      d.index = Number(handle.dataset.at);
      d.anchor = d.base[d.index];
    }
    if (selected !== id) {
      selected = id;
      paintLines();
      showLineBar();
    }
    drag = d;
    previewEl.setPointerCapture(ev.pointerId);
    ev.preventDefault();
    return;
  }
  const g = under ? root.querySelector(`g[data-id="${CSS.escape(under)}"]`) : target.closest(DRAGGABLE);
  if (!g) {
    if (selected) {
      selected = null;
      paintLines();
      showLineBar();
    }
    return;
  }
  const id = g.getAttribute("data-id")!;
  const from = boxes.get(id);
  if (!from) return;
  selected = null;
  pinAll();
  drag = { kind: "box", id, from, x0: ev.clientX, y0: ev.clientY, scale: ctm.a || 1 };
  previewEl.setPointerCapture(ev.pointerId);
  previewEl.classList.add("dragging");
  ev.preventDefault();
});

previewEl.addEventListener("pointermove", (ev) => {
  if (!drag) return;
  const d = drag;
  if (d.kind === "box") {
    doc.pins[d.id] = [round(d.from[0] + (ev.clientX - d.x0) / d.scale), round(d.from[1] + (ev.clientY - d.y0) / d.scale)];
  } else {
    const dx = (ev.clientX - d.x0) / d.scale;
    const dy = (ev.clientY - d.y0) / d.scale;
    if (d.phase === "grab") {
      if (Math.hypot(dx, dy) * d.scale < SLOP) return;
      beginReshape(d);
    }
    reshape(d, dx, dy);
    d.moved = true;
  }
  cancelAnimationFrame(raf);
  raf = requestAnimationFrame(() => {
    draw();
    previewEl.classList.add("dragging");
  });
});

function endDrag(): void {
  if (!drag) return;
  const d = drag;
  drag = null;
  cancelAnimationFrame(raf);
  const had = d.kind === "line" && d.moved ? d.id : null;
  draw();
  previewEl.classList.remove("dragging");
  if (had && !(had in doc.vias)) toast("No clean route through there, so the line went back");
  scheduleSave();
}
previewEl.addEventListener("pointerup", endDrag);
previewEl.addEventListener("pointercancel", endDrag);
addEventListener("keydown", (ev) => {
  if (ev.key === "Escape" && selected && document.activeElement?.tagName !== "TEXTAREA") {
    selected = null;
    paintLines();
    showLineBar();
  }
});

const NS = "http://www.w3.org/2000/svg";
function svgEl(name: string, attrs: Record<string, string | number>): SVGElement {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  return e;
}

const pathOf = (r: Pt[]) => "M" + r.map((p) => `${p[0]},${p[1]}`).join("L");

/** the point of `route` nearest `p`, and the segment it is on */
function nearest(route: Pt[], p: Pt): { seg: number; at: Pt; dist: number } {
  let best = { seg: 0, at: route[0], dist: Infinity };
  for (let i = 0; i + 1 < route.length; i++) {
    const [a, b] = [route[i], route[i + 1]];
    const l2 = (b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2;
    const t = l2 ? Math.max(0, Math.min(1, ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / l2)) : 0;
    const at: Pt = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    const dist = Math.hypot(p[0] - at[0], p[1] - at[1]);
    if (dist < best.dist) best = { seg: i, at, dist };
  }
  return best;
}

/** hit areas under the boxes, and for the picked line its outline and handles on top */
function paintLines(): void {
  const root = previewEl.querySelector("svg");
  if (!root) return;
  root.querySelector("#eel-hits")?.remove();
  root.querySelector("#eel-handles")?.remove();
  if (!draggable) return;
  const k = 1 / (root.getScreenCTM()?.a || 1);
  const hits = svgEl("g", { id: "eel-hits" });
  for (const l of lines.values()) {
    if (l.from === l.to || l.route.length < 2) continue;
    hits.append(svgEl("path", { class: "line-hit", "data-line": l.id, d: pathOf(l.route), fill: "none", stroke: "transparent", "stroke-width": 20 * k, "stroke-linejoin": "round" }));
  }
  root.append(hits);
  const l = selected ? lines.get(selected) : undefined;
  if (!l || l.route.length < 2) return;
  const top = svgEl("g", { id: "eel-handles" });
  top.append(svgEl("path", { class: "line-pick", d: pathOf(l.route), fill: "none", "stroke-width": 5 * k }));
  const r = 7 * k;
  if (l.ortho) {
    l.route.slice(0, -1).forEach((a, i) => {
      const b = l.route[i + 1];
      if (Math.hypot(b[0] - a[0], b[1] - a[1]) < 26 * k) return;
      const horizontal = Math.abs(a[1] - b[1]) < 0.5;
      const [mx, my] = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
      const [w, h] = horizontal ? [r * 1.6, r * 0.8] : [r * 0.8, r * 1.6];
      top.append(svgEl("rect", { class: "h seg", "data-line": l.id, "data-seg": i, x: mx - w, y: my - h, width: 2 * w, height: 2 * h, rx: r * 0.4 }));
    });
  } else {
    l.route.slice(0, -1).forEach((a, i) => {
      const b = l.route[i + 1];
      if (Math.hypot(b[0] - a[0], b[1] - a[1]) < 24 * k) return;
      top.append(svgEl("circle", { class: "h mid", "data-line": l.id, "data-seg": i, cx: (a[0] + b[0]) / 2, cy: (a[1] + b[1]) / 2, r: r * 0.75 }));
    });
    l.route.slice(1, -1).forEach((p, i) => top.append(svgEl("circle", { class: "h via", "data-line": l.id, "data-at": i, cx: p[0], cy: p[1], r })));
  }
  root.append(top);
}

/** the grab has become a drag: decide what it moves, from the line as drawn now */
function beginReshape(d: LineDrag): void {
  pinAll();
  const line = lines.get(d.id)!;
  const route = line.route;
  const hit = nearest(route, d.at);
  d.anchor = hit.at;
  if (line.ortho) {
    d.phase = "seg";
    d.base = route.slice(1, -1);
    d.index = hit.seg;
    // a drag started on a handle keeps the segment of the handle
    return;
  }
  d.phase = "via";
  d.base = route.slice(1, -1).map((p) => [p[0], p[1]] as Pt);
  d.base.splice(hit.seg, 0, hit.at);
  d.index = hit.seg;
  d.inserted = true;
}

const clamp0 = (v: number) => Math.max(0, round(v));

/** the bend points after moving the grabbed point or segment by (dx, dy) */
function reshape(d: LineDrag, dx: number, dy: number): void {
  let pts: Pt[];
  if (d.phase === "via") {
    pts = d.base.map((p) => [p[0], p[1]] as Pt);
    pts[d.index] = [clamp0(d.anchor[0] + dx), clamp0(d.anchor[1] + dy)];
  } else {
    pts = moveSegment(d, dx, dy);
  }
  if (pts.length) doc.vias[d.id] = pts;
  else delete doc.vias[d.id];
}

/** right-angled lines: slide one leg sideways, taking its two corners along */
function moveSegment(d: LineDrag, dx: number, dy: number): Pt[] {
  const route = d.route;
  const n = route.length;
  const i = d.index;
  const [a, b] = [route[i], route[i + 1]];
  const horizontal = Math.abs(a[1] - b[1]) < 0.5;
  const vertical = Math.abs(a[0] - b[0]) < 0.5;
  if (!horizontal && !vertical) return d.base;
  const line = lines.get(d.id)!;
  if (n === 2) {
    // a straight line: it becomes an S that sits `off` to the side, ends where they were
    const off = vertical ? dx : dy;
    if (Math.abs(off) < 1) return [];
    const at = (t: number): Pt => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    const [p, q] = [at(0.25), at(0.75)];
    return vertical
      ? [[p[0], p[1]], [clamp0(p[0] + off), p[1]], [clamp0(q[0] + off), q[1]], [q[0], q[1]]]
      : [[p[0], p[1]], [p[0], clamp0(p[1] + off)], [q[0], clamp0(q[1] + off)], [q[0], q[1]]];
  }
  let off = vertical ? dx : dy;
  // a leg that leaves a box has to stay on that box's side
  for (const [leg, id] of [[0, line.from], [n - 2, line.to]] as const) {
    if (i !== leg) continue;
    const box = boxes.get(id);
    const size = sizes.get(id);
    if (!box || !size) continue;
    const [lo, hi] = vertical ? [box[0] + 6, box[0] + size[0] - 6] : [box[1] + 6, box[1] + size[1] - 6];
    const cur = vertical ? a[0] : a[1];
    off = Math.max(lo - cur, Math.min(hi - cur, off));
  }
  const pts = d.base.map((p) => [p[0], p[1]] as Pt);
  for (const p of [i, i + 1]) {
    if (p < 1 || p > n - 2) continue;
    if (vertical) pts[p - 1][0] = clamp0(pts[p - 1][0] + off);
    else pts[p - 1][1] = clamp0(pts[p - 1][1] + off);
  }
  return pts;
}

/** after a drawing: keep only the bend points eel honoured; say so when some were given up */
function forgetLostLines(): void {
  let lost = 0;
  for (const id of Object.keys(doc.vias)) {
    const l = lines.get(id);
    if (!l) delete doc.vias[id];
    else if (l.via.length === 0) {
      delete doc.vias[id];
      lost++;
    } else doc.vias[id] = l.via;
  }
  if (lost && !drag) toast(lost === 1 ? "A line had no clean route and was straightened" : `${lost} lines had no clean route and were straightened`);
}

// ---- the line's kind: a small bar over the hint -----------------------------------------------

const barEl = $("linebar");
const barBody = $("linebody");
let barKey = "";

function option(sel: HTMLSelectElement, items: readonly (readonly [string, string])[], value: string): void {
  for (const [v, label] of items) sel.add(new Option(label, v));
  sel.value = value;
}

function field(label: string, items: readonly (readonly [string, string])[], value: string, on: (v: string) => void): HTMLElement {
  const wrap = document.createElement("label");
  wrap.textContent = label;
  const sel = document.createElement("select");
  sel.setAttribute("aria-label", label);
  option(sel, items, value);
  sel.addEventListener("change", () => on(sel.value));
  wrap.append(sel);
  return wrap;
}

/** the text of the picked line, if the page can rewrite it */
function textEdgeOf(id: string, kind: Kind): TextEdge | undefined {
  const edges = textEdges(doc.src, kind);
  const keys = edgeKeys(edges);
  const at = keys.indexOf(id);
  return at >= 0 && edges[at].editable ? edges[at] : undefined;
}

function setOp(edge: TextEdge, op: string): void {
  doc.src = replaceOp(doc.src, edge, op);
  srcEl.value = doc.src;
  changed();
}

function showLineBar(): void {
  const l = selected ? lines.get(selected) : undefined;
  if (!l || !draggable) {
    barEl.hidden = true;
    barKey = "";
    return;
  }
  barEl.hidden = false;
  const kind = kindOf(doc.src);
  const key = `${l.id}\n${doc.src}`;
  $("linename").textContent = `${l.from} → ${l.to}`;
  const reset = $<HTMLButtonElement>("linereset");
  reset.disabled = !(l.id in doc.vias);
  if (key === barKey) return;
  barKey = key;
  barBody.replaceChildren();
  const edge = textEdgeOf(l.id, kind);
  if (!edge) {
    if (kind === "flowchart" || kind === "class" || kind === "er") barBody.append(Object.assign(document.createElement("span"), { className: "note", textContent: "This line is written in a form the page does not rewrite; edit its text." }));
    return;
  }
  if (kind === "flowchart") {
    const t = flowType(edge.op);
    const set = (patch: Partial<typeof t>) => setOp(edge, flowOp({ ...t, ...patch }));
    const ends: [string, string][] = [["none", "none"], ["arrow", "arrow"], ["cross", "cross"], ["circle", "circle"]];
    barBody.append(
      field("Line", [["normal", "solid"], ["dotted", "dotted"], ["thick", "thick"]], t.stroke, (v) => set({ stroke: v as Stroke })),
      field("Start", ends, t.tail, (v) => set({ tail: v as End })),
      field("End", ends, t.head, (v) => set({ head: v as End })),
    );
  } else if (kind === "class") {
    const t = classType(edge.op);
    const set = (patch: Partial<typeof t>) => setOp(edge, classOp({ ...t, ...patch }));
    barBody.append(
      field("Relation", [["inheritance", "inheritance"], ["composition", "composition"], ["aggregation", "aggregation"], ["association", "association"], ["link", "plain link"]], t.relation, (v) => set({ relation: v as typeof t.relation, side: t.relation === "link" ? (v === "association" ? "right" : "left") : t.side })),
      field("Line", [["solid", "solid"], ["dashed", "dashed"]], t.dashed ? "dashed" : "solid", (v) => set({ dashed: v === "dashed" })),
    );
  } else if (kind === "er") {
    const t = erType(edge.op);
    const set = (patch: Partial<typeof t>) => setOp(edge, erOp({ ...t, ...patch }));
    barBody.append(
      field("From", ER_LEFT, t.left, (v) => set({ left: v })),
      field("Line", [["id", "identifying"], ["non", "non-identifying"]], t.identifying ? "id" : "non", (v) => set({ identifying: v === "id" })),
      field("To", ER_RIGHT, t.right, (v) => set({ right: v })),
    );
  }
}

$("linereset").addEventListener("click", () => {
  if (!selected) return;
  delete doc.vias[selected];
  changed();
});
$("lineclose").addEventListener("click", () => {
  selected = null;
  paintLines();
  showLineBar();
});

function download(name: string, blob: Blob): void {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 5000);
}

function pngOf(svgText: string): Promise<Blob> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => {
      const k = 2;
      const c = document.createElement("canvas");
      c.width = img.naturalWidth * k;
      c.height = img.naturalHeight * k;
      const cx = c.getContext("2d")!;
      cx.scale(k, k);
      cx.drawImage(img, 0, 0);
      c.toBlob((b) => (b ? resolve(b) : reject(new Error("PNG export failed"))), "image/png");
    };
    img.onerror = () => reject(new Error("PNG export failed"));
    img.src = URL.createObjectURL(new Blob([svgText], { type: "image/svg+xml" }));
  });
}

function exportAs(kind: "svg" | "png" | "exc"): Promise<void> | void {
  $<HTMLDetailsElement>("export").open = false;
  try {
    if (kind === "svg") return download("diagram.svg", new Blob([svg], { type: "image/svg+xml" }));
    if (kind === "png") return pngOf(svg).then((b) => download("diagram.png", b)).catch((e) => toast(e.message));
    const text = draggable && (Object.keys(doc.pins).length || Object.keys(doc.vias).length) ? to_excalidraw_svg_with_layout(doc.src, doc.theme, layoutJson(doc.pins), doc.lines) : to_excalidraw_svg(doc.src, doc.theme, doc.lines);
    download("diagram.excalidraw.svg", new Blob([text], { type: "image/svg+xml" }));
  } catch (e) {
    toast(e instanceof Error ? e.message : String(e));
  }
}
$("x-svg").addEventListener("click", () => exportAs("svg"));
$("x-png").addEventListener("click", () => exportAs("png"));
$("x-exc").addEventListener("click", () => exportAs("exc"));

// ---- small screens: one pane at a time -------------------------------------------------------

const main = document.querySelector("main")!;
document.querySelectorAll<HTMLButtonElement>("#tabs button").forEach((b) =>
  b.addEventListener("click", () => {
    main.dataset.view = b.dataset.view;
    document.querySelectorAll("#tabs button").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
  }),
);

async function load(): Promise<void> {
  const fromLink = await decode(location.hash);
  if (fromLink) Object.assign(doc, fromLink);
  if (!THEMES.includes(doc.theme)) doc.theme = "paper";
  srcEl.value = doc.src;
  themeEl.value = doc.theme;
  if (!LINES.includes(doc.lines)) doc.lines = "";
  linesEl.value = doc.lines;
  draw();
}

await init({ module_or_path: wasmUrl });
await load();
addEventListener("hashchange", async () => {
  const d = await decode(location.hash);
  if (d && JSON.stringify(d) !== JSON.stringify(doc)) {
    Object.assign(doc, d);
    srcEl.value = doc.src;
    themeEl.value = THEMES.includes(doc.theme) ? doc.theme : "paper";
    linesEl.value = LINES.includes(doc.lines) ? doc.lines : "";
    draw();
  }
});
document.documentElement.dataset.ready = "1";
