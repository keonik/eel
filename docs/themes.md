# Themes

Six presets, plus Mermaid 13's four (`default`, `forest`, `dark`, `neutral`) so existing diagrams keep their look:

| | | |
|---|---|---|
| **paper** (default): white cards, slate ink, a colour per table | **midnight**: deep navy, raised cards, bright accents | **blueprint**: drafting blue, white linework |
| ![paper](images/themes/er-paper.png) | ![midnight](images/themes/er-midnight.png) | ![blueprint](images/themes/er-blueprint.png) |
| **sage**: warm paper, botanical greens and clays | **ember**: cream, tangerine outlines, sunset accents | **mono**: black on white, for print and diffs |
| ![sage](images/themes/er-sage.png) | ![ember](images/themes/er-ember.png) | ![mono](images/themes/er-mono.png) |

Every diagram type uses the same theme, so an ERD, a flowchart and a state machine in one doc match.

## Your company's theme

A theme file is a Mermaid config: `theme` plus `themeVariables`, under the names Mermaid uses (`primaryColor`, `primaryTextColor`, `primaryBorderColor`, `lineColor`, `background`, `textColor`, `edgeLabelBackground`, `clusterBkg`, `clusterBorder`, `noteBkgColor`, `attributeBackgroundColorOdd`/`Even`, `fontFamily`, …). A `config.json` you already hand to `mmdc -c` works as is. Two additions:

- `tokens`: CSS files (`--brand-600: #…`) or design-token JSON (W3C / Style Dictionary, `{"color": {"brand": {"$value": "#…"}}}`) to read. Any variable can then be `var(--brand-600)`, `var(--x, #fallback)` or `{color.brand}`, so diagrams follow the design system instead of copying hex codes out of it.
- `accents`: a list of colours dealt out to ER tables and class boxes in diagram order (`"none"` for one colour throughout).

[`examples/themes/brand/`](../examples/themes/brand) is a full example for a fictional company, Halyard: its `tokens.css` is the stylesheet the web app would import, and `eel-theme.json` maps it onto diagrams:

```json
{
  "theme": "base",
  "tokens": "tokens.css",
  "themeVariables": {
    "fontFamily": "Inter",
    "background": "var(--surface-page)",
    "textColor": "var(--text-primary)",
    "primaryColor": "var(--brand-primary)",
    "primaryTextColor": "var(--halyard-white)",
    "lineColor": "var(--text-muted)",
    "clusterBkg": "var(--surface-sunken)",
    "accents": ["var(--halyard-navy-700)", "var(--halyard-coral-500)", "var(--halyard-teal-500)"]
  }
}
```

```sh
eel flow.mmd -o flow.svg --theme examples/themes/brand/eel-theme.json
```

![Halyard flowchart](images/themes/halyard-flow.png)

| | |
|---|---|
| ![Halyard ERD](images/themes/halyard-er.png) | ![Halyard class diagram](images/themes/halyard-class.png) |

What a theme leaves out is derived from what it sets: `{"theme": "base", "themeVariables": {"primaryColor": "#0057ff"}}` alone gives bold blue nodes with white text, matching borders, tinted tables and clusters, and slate lines. Derived colours are checked against WCAG contrast (7:1 for text in tables, 4.5:1 elsewhere) and darkened or lightened until they pass; colours you set are used exactly. `fontFamily` goes into the SVG with Arimo as the fallback; text is measured with Arimo, so a much wider font can crowd its box.

A theme file can also set the [shape of the lines](lines.md) with `flowchart.curve`.

A diagram can still choose for itself, as in Mermaid: its front matter `config` or a `%%{init: {"theme": "midnight", "themeVariables": {...}}}%%` directive applies on top of `--theme`.
