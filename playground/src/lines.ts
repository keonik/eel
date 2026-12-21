// Lines of a diagram in its text: find the one the owner picked and write its new kind back, so the
// text stays the source of truth. Only the operator between two ids is ever rewritten.

export type Kind = "flowchart" | "class" | "state" | "er" | "other";

export function kindOf(src: string): Kind {
  for (const raw of src.split("\n")) {
    const l = raw.trim();
    if (!l || l.startsWith("%%") || l === "---") continue;
    if (/^(flowchart|graph)\b/.test(l)) return "flowchart";
    if (/^classDiagram\b/.test(l)) return "class";
    if (/^stateDiagram\b/.test(l)) return "state";
    if (/^erDiagram\b/.test(l)) return "er";
    // front matter: skip its lines until the closing ---
    if (/^[\w-]+\s*:/.test(l) && !/^(config|title)\b/.test(l)) return "other";
    if (/^[\w-]+\s*:/.test(l) || l.startsWith("title")) continue;
    return "other";
  }
  return "other";
}

/** a line as the text has it: the ids at its two ends and where its operator sits */
export interface TextEdge {
  from: string;
  to: string;
  /** offsets of the operator in the text */
  start: number;
  end: number;
  op: string;
  /** false for lines the text writes in a way this page does not rewrite */
  editable: boolean;
}

const ID = /^[\p{L}\p{N}_.$~]+/u;
const ID_END = /[\p{L}\p{N}_.$~]+$/u;

const FLOW_OP = /(?:<|x|o)?(?:-{2,}|={2,}|-\.+-)(?:>|x|o)?/y;
const CLASS_OP = /(?:<\|--|--\|>|<\|\.\.|\.\.\|>|\*--|--\*|\*\.\.|\.\.\*|o--|--o|o\.\.|\.\.o|<--|-->|<\.\.|\.\.>|--|\.\.)/y;
const ER_OP = /(?:\|\||\|o|\}\||\}o)(?:--|\.\.)(?:\|\||o\||\|\{|o\{)/y;

/** every line the text draws, in drawing order (same as the order eel names them in) */
export function textEdges(src: string, kind: Kind): TextEdge[] {
  const out: TextEdge[] = [];
  if (kind !== "flowchart" && kind !== "class" && kind !== "er") return out;
  const re = kind === "flowchart" ? FLOW_OP : kind === "class" ? CLASS_OP : ER_OP;
  let at = 0;
  for (const raw of src.split("\n")) {
    const lineStart = at;
    at += raw.length + 1;
    // a comment, or a statement the diagram has no edges in
    const text = raw.replace(/%%.*$/, "");
    const stmt = text.trim();
    if (!stmt || /^(flowchart|graph|classDiagram|erDiagram|subgraph|end|direction|class\s|style|classDef|linkStyle|click|title)\b/.test(stmt)) continue;
    if (kind === "er" && /\{\s*$/.test(stmt)) continue;
    if (kind === "class" && !/(<\||\|>|\*|--|\.\.|<|>)/.test(stmt)) continue;
    const several = /&/.test(stmt.replace(/\[[^\]]*\]|\([^)]*\)|\{[^}]*\}|"[^"]*"/g, ""));
    const hits: { start: number; end: number; op: string }[] = [];
    let depth = 0;
    let quote = "";
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quote) {
        if (c === quote) quote = "";
        continue;
      }
      if (c === '"') {
        quote = c;
        continue;
      }
      if (kind === "flowchart") {
        if ("[({".includes(c)) depth++;
        else if ("])}".includes(c)) depth = Math.max(0, depth - 1);
      }
      if (depth > 0) continue;
      if (kind === "flowchart" && c === "|") {
        // |label|: skip to the closing bar
        const j = text.indexOf("|", i + 1);
        if (j > 0) i = j;
        continue;
      }
      re.lastIndex = i;
      const m = re.exec(text);
      if (!m || m.index !== i) continue;
      const prev = i > 0 ? text[i - 1] : " ";
      // a leading x or o only belongs to the operator when it stands apart from an id
      if (/^[xo]/.test(m[0]) && kind !== "er" && /[\p{L}\p{N}_]/u.test(prev)) continue;
      if (kind === "class" && /^o/.test(m[0]) && /[\p{L}\p{N}_]/u.test(prev)) continue;
      hits.push({ start: lineStart + i, end: lineStart + i + m[0].length, op: m[0] });
      i += m[0].length - 1;
    }
    // ids: the one just before each operator and the one just after it
    hits.forEach((h, k) => {
      const rel = h.start - lineStart;
      const relEnd = h.end - lineStart;
      const before = text.slice(k === 0 ? 0 : hits[k - 1].end - lineStart, rel);
      const after = text.slice(relEnd, k + 1 < hits.length ? hits[k + 1].start - lineStart : undefined);
      let from = idBefore(before);
      let to = idAfter(after, kind);
      // `A & B --> C` writes several lines at once: not rewritten here
      from = from || "?";
      to = to || "?";
      out.push({ from, to, start: h.start, end: h.end, op: h.op, editable: !several });
    });
  }
  return out;
}

function idBefore(s: string): string {
  // drop the shape text of the node: A[Start] -> A; skip a `"1"` cardinality and a trailing class marker
  let t = s.trim().replace(/"[^"]*"\s*$/, "").trim();
  t = t.replace(/:::[\w-]+$/, "");
  // a bracketed shape at the end: cut back to the id in front of it
  for (;;) {
    const m = /[\])}]$/.exec(t);
    if (!m) break;
    let depth = 0;
    let j = t.length - 1;
    for (; j >= 0; j--) {
      if ("])}".includes(t[j])) depth++;
      else if ("[({".includes(t[j]) && --depth === 0) break;
    }
    if (j < 0) break;
    t = t.slice(0, j).trim();
  }
  if (t.endsWith("&")) return "";
  const m = ID_END.exec(t);
  return m ? m[0] : "";
}

function idAfter(s: string, kind: Kind): string {
  let t = s.trim();
  if (kind === "flowchart") t = t.replace(/^\|[^|]*\|\s*/, "");
  t = t.replace(/^"[^"]*"\s*/, "");
  const m = ID.exec(t);
  return m ? m[0] : "";
}

/** the name eel gives a line: `A>B`, then `A>B#1`, … for more lines between the same two nodes */
export function edgeKeys(ends: { from: string; to: string }[]): string[] {
  const seen = new Map<string, number>();
  return ends.map(({ from, to }) => {
    const base = `${from}>${to}`;
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return n === 0 ? base : `${base}#${n}`;
  });
}

export type Stroke = "normal" | "dotted" | "thick";
export type End = "none" | "arrow" | "cross" | "circle";
export interface FlowType {
  stroke: Stroke;
  /** the end at the `to` node */
  head: End;
  /** the end at the `from` node */
  tail: End;
}

const END_CH: Record<End, string> = { none: "", arrow: ">", cross: "x", circle: "o" };
const TAIL_CH: Record<End, string> = { none: "", arrow: "<", cross: "x", circle: "o" };

export function flowType(op: string): FlowType {
  let o = op;
  let tail: End = "none";
  if (o[0] === "<") (tail = "arrow"), (o = o.slice(1));
  else if (o[0] === "x") (tail = "cross"), (o = o.slice(1));
  else if (o[0] === "o") (tail = "circle"), (o = o.slice(1));
  const stroke: Stroke = o.startsWith("==") ? "thick" : o.startsWith("-.") ? "dotted" : "normal";
  const last = o[o.length - 1];
  const head: End = last === ">" ? "arrow" : last === "x" ? "cross" : last === "o" ? "circle" : "none";
  return { stroke, head, tail };
}

export function flowOp(t: FlowType): string {
  if (t.stroke === "dotted") return TAIL_CH[t.tail] + "-.-" + END_CH[t.head];
  const [run, open] = t.stroke === "thick" ? ["==", "="] : ["--", "-"];
  return TAIL_CH[t.tail] + run + (t.head === "none" ? open : END_CH[t.head]);
}

export type Relation = "inheritance" | "composition" | "aggregation" | "association" | "link";
export interface ClassType {
  relation: Relation;
  dashed: boolean;
  /** which end carries the marker (the left id's or the right id's) */
  side: "left" | "right";
}

const LEFT_MARK: Record<string, Relation> = { "<|": "inheritance", "*": "composition", o: "aggregation", "<": "association" };
const RIGHT_MARK: Record<string, Relation> = { "|>": "inheritance", "*": "composition", o: "aggregation", ">": "association" };

export function classType(op: string): ClassType {
  const dashed = op.includes("..");
  const line = dashed ? ".." : "--";
  const [l, r] = op.split(line);
  if (l && LEFT_MARK[l]) return { relation: LEFT_MARK[l], dashed, side: "left" };
  if (r && RIGHT_MARK[r]) return { relation: RIGHT_MARK[r], dashed, side: "right" };
  return { relation: "link", dashed, side: "right" };
}

export function classOp(t: ClassType): string {
  const line = t.dashed ? ".." : "--";
  if (t.relation === "link") return line;
  const left: Record<string, string> = { inheritance: "<|", composition: "*", aggregation: "o", association: "<" };
  const right: Record<string, string> = { inheritance: "|>", composition: "*", aggregation: "o", association: ">" };
  return t.side === "left" ? left[t.relation] + line : line + right[t.relation];
}

export const ER_LEFT = [
  ["||", "exactly one"],
  ["|o", "zero or one"],
  ["}|", "one or more"],
  ["}o", "zero or more"],
] as const;
export const ER_RIGHT = [
  ["||", "exactly one"],
  ["o|", "zero or one"],
  ["|{", "one or more"],
  ["o{", "zero or more"],
] as const;

export interface ErType {
  left: string;
  right: string;
  identifying: boolean;
}

export function erType(op: string): ErType {
  const identifying = op.includes("--");
  const [left, right] = op.split(identifying ? "--" : "..");
  return { left, right, identifying };
}

export const erOp = (t: ErType) => t.left + (t.identifying ? "--" : "..") + t.right;

/** `src` with the operator of `edge` replaced by `op` */
export function replaceOp(src: string, edge: TextEdge, op: string): string {
  return src.slice(0, edge.start) + op + src.slice(edge.end);
}
