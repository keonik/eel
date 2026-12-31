// The shareable state of a drawing and its URL form: JSON, deflate-raw, base64url, in the hash.
// Nothing leaves the page; the link is the whole document.

export type Pins = Record<string, [number, number]>;
/** the bend points the owner gave a line, by line key (`A>B`, `A>B#1`), in order along the line */
export type Vias = Record<string, [number, number][]>;
export interface Doc {
  src: string;
  theme: string;
  lines: string;
  pins: Pins;
  vias: Vias;
}

const PREFIX = "#v1=";

async function pipe(bytes: Uint8Array, stream: CompressionStream | DecompressionStream): Promise<Uint8Array> {
  const w = stream.writable.getWriter();
  void w.write(bytes as BufferSource).catch(() => {});
  void w.close().catch(() => {});
  return new Uint8Array(await new Response(stream.readable).arrayBuffer());
}

function toB64Url(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromB64Url(t: string): Uint8Array {
  const s = atob(t.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(s, (c) => c.charCodeAt(0));
}

export async function encode(doc: Doc): Promise<string> {
  // `v` is left out when no line was shaped, so a link without lines is the one the page always wrote
  const v = Object.keys(doc.vias).length ? { v: doc.vias } : {};
  const l = doc.lines ? { l: doc.lines } : {};
  const json = JSON.stringify({ s: doc.src, t: doc.theme, p: doc.pins, ...v, ...l });
  return PREFIX + toB64Url(await pipe(new TextEncoder().encode(json), new CompressionStream("deflate-raw")));
}

/** the document in `hash`, or null when it carries none (or is damaged) */
export async function decode(hash: string): Promise<Doc | null> {
  if (!hash.startsWith(PREFIX)) return null;
  try {
    const raw = await pipe(fromB64Url(hash.slice(PREFIX.length)), new DecompressionStream("deflate-raw"));
    const v = JSON.parse(new TextDecoder().decode(raw));
    if (typeof v.s !== "string") return null;
    const pins: Pins = {};
    for (const [id, p] of Object.entries(v.p ?? {})) {
      if (Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1])) pins[id] = [p[0], p[1]];
    }
    const vias: Vias = {};
    for (const [id, list] of Object.entries(v.v ?? {})) {
      if (!Array.isArray(list)) continue;
      const pts = list.filter((p): p is [number, number] => Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1])).map((p): [number, number] => [p[0], p[1]]);
      if (pts.length) vias[id] = pts;
    }
    return { src: v.s, theme: typeof v.t === "string" ? v.t : "", lines: typeof v.l === "string" ? v.l : "", pins, vias };
  } catch {
    return null;
  }
}
