# eel playground

A static page: Mermaid text on one side, the eel drawing on the other, rendered live in the browser by the
WebAssembly build. Drag a box and the lines re-route (the pinned `--layout` support). Drag a line to reshape it (right-angled where
the diagram is), or tap it to change its kind (line style and arrowheads, class relations, ER cardinality); the kind is
written into the diagram text, the shape is kept like a moved box. The URL hash carries the
text, theme, line setting, moved positions and line shapes (JSON, deflate, base64url), so a link reproduces the drawing exactly. Exports to
SVG, PNG and `.excalidraw.svg`. No server, no analytics, no accounts; nothing is sent anywhere.

Plain TypeScript and Vite, no UI framework. The page itself is about 5 kB gzipped plus the wasm.

## Run it locally

Needs Rust with the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` (same version as `Cargo.lock`),
optionally `wasm-opt` (binaryen, makes the wasm smaller), and Node 20+.

```sh
cd playground
npm install
npm run wasm      # builds ../src to pkg/ (wasm-bindgen --target web)
npm run dev       # http://localhost:5173
```

`npm run build` writes `dist/`; `npm test` runs the Playwright smoke tests against `npm run preview`
(`npx playwright install chromium` once).

## Deploy

`.github/workflows/pages.yml` builds the wasm and the page and publishes `dist/` to GitHub Pages on every push
to `main`. Pages must be set to "GitHub Actions" as its source (Settings → Pages).

Only flowchart, class, state and ER diagrams take a layout, so only those have draggable boxes; the other
types are drawn as laid out.
