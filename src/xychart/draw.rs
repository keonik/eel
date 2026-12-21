//! XY charts as SVG, laid out as Mermaid 13 does (`packages/diagram-xychart/src/layout`): a
//! 700 x 500 canvas, the title on top, the plot area taking what the axes and the legend leave,
//! band or linear axes with ticks every `d3.ticks(10)`, bars and lines at their category or
//! value, the legend to the right of the plot. `chartOrientation: horizontal` swaps the axes.

use crate::clock::Instant;

use super::{Document, Plot, XAxis, parse_with};
use crate::chartkit::svg::{self, Rendered, Tm, esc, num, plain};
use crate::chartkit::text::js_num;
use crate::chartkit::{cfg_bool, cfg_str, merged_config};
use crate::look::Look;

const LH: f32 = 1.149;
const BAR_PADDING: f32 = 0.05;
const MAX_OUTER_PADDING: f32 = 0.2;
const BAR_TO_TICK: f32 = 0.7;
const TICK_COUNT: usize = 10;
const LEGEND_MARKER: f32 = 0.75;
const LEGEND_ITEM_SPACING: f32 = 0.5;
const LEGEND_MARKER_SPACING: f32 = 0.35;
const POINT_LABEL_FONT: f32 = 12.0;
const POINT_LABEL_OFFSET: f32 = 10.0;
const LINE_WIDTH: f32 = 2.0;
const VALUE_LIMIT: f64 = 1e300;

#[derive(Clone)]
struct AxisOpts {
    show_label: bool,
    label_font: f32,
    label_pad: f32,
    show_title: bool,
    title_font: f32,
    title_pad: f32,
    show_tick: bool,
    tick_len: f32,
    tick_width: f32,
    show_line: bool,
    line_width: f32,
    rotation: f32,
}

struct Opts {
    w: f32,
    h: f32,
    title_font: f32,
    title_pad: f32,
    show_data_label: bool,
    data_label_outside: bool,
    show_title: bool,
    show_legend: bool,
    legend_font: f32,
    legend_pad: f32,
    horizontal: bool,
    reserved: f32,
    x: AxisOpts,
    y: AxisOpts,
}

fn read_opts(cfg: &serde_json::Map<String, serde_json::Value>, doc: &Document, notes: &mut Vec<String>) -> Opts {
    let sec = cfg.get("xyChart");
    let num_of = |s: Option<&serde_json::Value>, k: &str, d: f32, notes: &mut Vec<String>| -> f32 {
        match s.and_then(|s| s.get(k)) {
            None => d,
            Some(v) => match v.as_f64().or_else(|| v.as_str().and_then(|t| t.trim().parse().ok())) {
                Some(x) if x.is_finite() && (0.0..=1e5).contains(&x) => x as f32,
                _ => {
                    notes.push(format!("xyChart.{k} is not a size; using {d}"));
                    d
                }
            },
        }
    };
    let bool_of = |s: Option<&serde_json::Value>, k: &str, d: bool| -> bool { s.and_then(|s| s.get(k)).and_then(|v| v.as_bool()).unwrap_or(d) };
    let axis = |name: &str, notes: &mut Vec<String>| -> AxisOpts {
        let s = sec.and_then(|s| s.get(name));
        let rot = s.and_then(|s| s.get("labelRotation")).and_then(|v| v.as_f64()).filter(|r| (-90.0..=90.0).contains(r)).unwrap_or(0.0) as f32;
        AxisOpts {
            show_label: bool_of(s, "showLabel", true),
            label_font: num_of(s, "labelFontSize", 14.0, notes),
            label_pad: num_of(s, "labelPadding", 5.0, notes),
            show_title: bool_of(s, "showTitle", true),
            title_font: num_of(s, "titleFontSize", 16.0, notes),
            title_pad: num_of(s, "titlePadding", 5.0, notes),
            show_tick: bool_of(s, "showTick", true),
            tick_len: num_of(s, "tickLength", 5.0, notes),
            tick_width: num_of(s, "tickWidth", 2.0, notes),
            show_line: bool_of(s, "showAxisLine", true),
            line_width: num_of(s, "axisLineWidth", 2.0, notes),
            rotation: rot,
        }
    };
    let orientation = doc.orientation.or_else(|| cfg_str(cfg, "xyChart", "chartOrientation").filter(|o| *o == "horizontal").map(|_| "horizontal"));
    Opts {
        w: num_of(sec, "width", 700.0, notes),
        h: num_of(sec, "height", 500.0, notes),
        title_font: num_of(sec, "titleFontSize", 20.0, notes),
        title_pad: num_of(sec, "titlePadding", 10.0, notes),
        show_data_label: cfg_bool(cfg, "xyChart", "showDataLabel").unwrap_or(false),
        data_label_outside: cfg_bool(cfg, "xyChart", "showDataLabelOutsideBar").unwrap_or(false),
        show_title: cfg_bool(cfg, "xyChart", "showTitle").unwrap_or(true),
        show_legend: cfg_bool(cfg, "xyChart", "showLegend").unwrap_or(true),
        legend_font: num_of(sec, "legendFontSize", 14.0, notes),
        legend_pad: num_of(sec, "legendPadding", 10.0, notes),
        horizontal: orientation == Some("horizontal"),
        reserved: num_of(sec, "plotReservedSpacePercent", 50.0, notes).min(100.0),
        x: axis("xAxis", notes),
        y: axis("yAxis", notes),
    }
}

const E10: f64 = 7.071067811865476; // sqrt(50)
const E5: f64 = 3.1622776601683795; // sqrt(10)
const E2: f64 = 1.4142135623730951; // sqrt(2)

fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= E10 { 10.0 } else if error >= E5 { 5.0 } else if error >= E2 { 2.0 } else { 1.0 };
    let (mut i1, mut i2, inc);
    if power < 0.0 {
        let mut inc_ = 10f64.powf(-power) / factor;
        i1 = (start * inc_).round();
        i2 = (stop * inc_).round();
        if i1 / inc_ < start {
            i1 += 1.0;
        }
        if i2 / inc_ > stop {
            i2 -= 1.0;
        }
        inc_ = -inc_;
        inc = inc_;
    } else {
        let inc_ = 10f64.powf(power) * factor;
        i1 = (start / inc_).round();
        i2 = (stop / inc_).round();
        if i1 * inc_ < start {
            i1 += 1.0;
        }
        if i2 * inc_ > stop {
            i2 -= 1.0;
        }
        inc = inc_;
    }
    if i2 < i1 && (0.5..2.0).contains(&count) {
        return tick_spec(start, stop, count * 2.0);
    }
    (i1, i2, inc)
}

/// d3's `ticks(start, stop, count)`
fn ticks(start: f64, stop: f64, count: usize) -> Vec<f64> {
    if count == 0 || !start.is_finite() || !stop.is_finite() {
        return vec![];
    }
    if start == stop {
        return vec![start];
    }
    let reverse = stop < start;
    let (i1, i2, inc) = if reverse { tick_spec(stop, start, count as f64) } else { tick_spec(start, stop, count as f64) };
    if !(i2 >= i1) || !i1.is_finite() || !i2.is_finite() || i2 - i1 > 100_000.0 {
        return vec![];
    }
    let n = (i2 - i1) as usize + 1;
    (0..n)
        .map(|i| {
            let k = if reverse { i2 - i as f64 } else { i1 + i as f64 };
            if inc < 0.0 { k / -inc } else { k * inc }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Pos {
    Left,
    Bottom,
    Top,
}

struct Axis<'a> {
    band: Option<&'a [String]>,
    domain: (f64, f64),
    title: String,
    o: AxisOpts,
    pos: Pos,
    range: (f32, f32),
    bx: f32,
    by: f32,
    bw: f32,
    bh: f32,
    show_title: bool,
    show_label: bool,
    show_tick: bool,
    show_line: bool,
    padding: f32,
    title_h: f32,
    values: Vec<String>,
    nums: Vec<f64>,
    label_max: (f32, f32),
    title_w: f32,
    /// each distinct category's position among them, and how many there are
    uniq: std::collections::HashMap<&'a str, usize>,
}

impl<'a> Axis<'a> {
    fn new(band: Option<&'a [String]>, domain: (f64, f64), title: &str, o: &AxisOpts, metrics: &crate::text::Metrics) -> Self {
        let lt = Tm::new(metrics, o.label_font);
        let (values, nums): (Vec<String>, Vec<f64>) = match band {
            Some(c) => (c.iter().map(|s| one_line(s)).collect(), vec![]),
            None => {
                let t = ticks(domain.0, domain.1, TICK_COUNT);
                (t.iter().map(|v| js_num(*v)).collect(), t)
            }
        };
        let w = values.iter().map(|v| lt.w(v)).fold(0.0, f32::max);
        let tt = Tm::new(metrics, o.title_font);
        let title = one_line(title);
        let title_w = tt.w(&title);
        Axis {
            band,
            domain,
            title,
            o: o.clone(),
            pos: Pos::Left,
            range: (0.0, 10.0),
            bx: 0.0,
            by: 0.0,
            bw: 0.0,
            bh: 0.0,
            show_title: false,
            show_label: false,
            show_tick: false,
            show_line: false,
            padding: 0.0,
            title_h: o.title_font * LH,
            values,
            nums,
            label_max: (w, o.label_font * LH),
            title_w,
            uniq: {
                let mut m = std::collections::HashMap::new();
                for c in band.unwrap_or(&[]) {
                    let n = m.len();
                    m.entry(c.as_str()).or_insert(n);
                }
                m
            },
        }
    }

    fn set_position(&mut self, p: Pos) {
        self.pos = p;
        self.set_range(self.range);
    }

    fn set_range(&mut self, r: (f32, f32)) {
        self.range = r;
        if self.pos == Pos::Left { self.bh = r.1 - r.0 } else { self.bw = r.1 - r.0 }
    }

    fn padded(&self) -> (f32, f32) {
        (self.range.0 + self.padding, self.range.1 - self.padding)
    }

    fn tick_values_len(&self) -> usize {
        if self.band.is_some() { self.values.len() } else { self.nums.len() }
    }

    fn tick_distance(&self) -> f32 {
        let (a, b) = self.padded();
        (a - b).abs() / self.tick_values_len().max(1) as f32
    }

    fn pad_for_bars(&mut self) {
        if BAR_TO_TICK * self.tick_distance() > self.padding * 2.0 {
            self.padding = (BAR_TO_TICK * self.tick_distance() / 2.0).floor();
        }
    }

    fn label_depth(&self) -> f32 {
        let (w, h) = self.label_max;
        match self.pos {
            Pos::Left => w,
            _ if self.pos != Pos::Bottom || self.o.rotation == 0.0 => h,
            _ => {
                let r = self.o.rotation.to_radians();
                h.max((r.sin() * w).abs() + (r.cos() * h).abs())
            }
        }
    }

    /// the space this axis takes from `(w, h)`: its (width, height)
    fn calculate_space(&mut self, avail: (f32, f32)) -> (f32, f32) {
        let left = self.pos == Pos::Left;
        let (across, along) = if left { (avail.0, avail.1) } else { (avail.1, avail.0) };
        let mut room = across;
        if self.o.show_line && room > self.o.line_width {
            room -= self.o.line_width;
            self.show_line = true;
        }
        if self.o.show_label {
            let size_along = if left { self.label_max.1 } else { self.label_max.0 };
            self.padding = (size_along / 2.0).min(MAX_OUTER_PADDING * along);
            let need = self.label_depth() + self.o.label_pad * 2.0;
            if need <= room {
                room -= need;
                self.show_label = true;
            }
        }
        if self.o.show_tick && room >= self.o.tick_len {
            self.show_tick = true;
            room -= self.o.tick_len;
        }
        if self.o.show_title && !self.title.is_empty() {
            let need = self.title_h + self.o.title_pad * 2.0;
            if need <= room {
                room -= need;
                self.show_title = true;
            }
        }
        if left {
            self.bw = across - room;
            self.bh = along;
        } else {
            self.bh = across - room;
            self.bw = along;
        }
        (self.bw, self.bh)
    }

    fn scale_band(&self, v: &str) -> f32 {
        let n = self.uniq.len();
        let (r0, r1) = self.padded();
        let reverse = r1 < r0;
        let (mut start, stop) = if reverse { (r1, r0) } else { (r0, r1) };
        let step = (stop - start) / (n.saturating_sub(1)).max(1) as f32;
        start += (stop - start - step * (n.saturating_sub(1)) as f32) * 0.5;
        let i = self.uniq.get(v).copied().unwrap_or(0);
        let i = if reverse { n - 1 - i } else { i };
        start + step * i as f32
    }

    fn scale_linear(&self, x: f64) -> f32 {
        let (r0, r1) = self.padded();
        let (mut d0, mut d1) = if self.pos == Pos::Left { (self.domain.1, self.domain.0) } else { self.domain };
        let (mut a, mut b) = (r0 as f64, r1 as f64);
        if d1 < d0 {
            std::mem::swap(&mut d0, &mut d1);
            std::mem::swap(&mut a, &mut b);
        }
        let span = d1 - d0;
        let t = if span != 0.0 { (x - d0) / span } else { 0.5 };
        (a * (1.0 - t) + b * t) as f32
    }

    fn scale(&self, v: &str) -> f32 {
        if self.band.is_some() {
            self.scale_band(v)
        } else {
            match v.parse::<f64>() {
                Ok(n) if n.is_finite() => self.scale_linear(n),
                _ => self.padded().0,
            }
        }
    }

    fn scale_num(&self, x: f64) -> f32 {
        self.scale_linear(x)
    }
}

fn one_line(s: &str) -> String {
    let p = plain(s);
    if p.contains('\n') { p.replace('\n', " ") } else { p.into_owned() }
}

fn clamp(v: f64) -> f64 {
    v.clamp(-VALUE_LIMIT, VALUE_LIMIT)
}

struct Bounds {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Bounds {
    fn put(&mut self, x: f32, y: f32) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.put(x, y);
        self.put(x + w, y + h);
    }
}

/// text with its anchor, baseline and turn, and its extent for the view box
#[allow(clippy::too_many_arguments)]
fn put_text(o: &mut String, b: &mut Bounds, tm: &Tm, x: f32, y: f32, anchor: &str, top: bool, rot: f32, fill: &str, s: &str) {
    let size = tm.size();
    let w = tm.w(s);
    let h = size * LH;
    let dy = if top { size * 0.8 } else { size * 0.35 };
    o.push_str("<text x=\"0\" y=\"");
    num(o, dy);
    o.push_str("\" fill=\"");
    o.push_str(fill);
    o.push_str("\" font-size=\"");
    num(o, size);
    o.push('"');
    if anchor != "start" {
        o.push_str(" text-anchor=\"");
        o.push_str(anchor);
        o.push('"');
    }
    o.push_str(" transform=\"translate(");
    num(o, x);
    o.push(',');
    num(o, y);
    o.push(')');
    if rot != 0.0 {
        o.push_str(" rotate(");
        num(o, rot);
        o.push(')');
    }
    o.push_str("\">");
    esc(s, o);
    o.push_str("</text>");
    // the box in the text's own frame, then turned and moved
    let x0 = match anchor {
        "middle" => -w / 2.0,
        "end" => -w,
        _ => 0.0,
    };
    let y0 = if top { -size * 0.12 } else { -h / 2.0 };
    let (c, sn) = (rot.to_radians().cos(), rot.to_radians().sin());
    for (px, py) in [(x0, y0), (x0 + w, y0), (x0, y0 + h), (x0 + w, y0 + h)] {
        b.put(x + px * c - py * sn, y + px * sn + py * c);
    }
}

pub fn render(src: &str, theme: &str, _fast: bool) -> Result<Rendered, String> {
    let t0 = Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, usize::MAX)?;
    let cfg = merged_config(src);
    let t1 = Instant::now();
    let mut notes = Vec::new();
    let svg = draw(&doc, &look, &cfg, &mut notes);
    let t2 = Instant::now();
    let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes, phases: (ms(t0, t1), 0.0, ms(t1, t2)) })
}

fn draw(doc: &Document, look: &Look, cfgm: &serde_json::Map<String, serde_json::Value>, notes: &mut Vec<String>) -> String {
    let op = read_opts(cfgm, doc, notes);
    let metrics = svg::metrics();
    let horizontal = op.horizontal;

    let (xband, xdom): (Option<&[String]>, (f64, f64)) = match &doc.x_axis {
        XAxis::Band { categories, .. } => (Some(categories.as_slice()), (0.0, 0.0)),
        XAxis::Linear { min, max, .. } => (None, (clamp(*min), clamp(*max))),
    };
    let mut xa = Axis::new(xband, xdom, doc.x_axis.title(), &op.x, &metrics);
    let mut ya = Axis::new(None, (clamp(doc.y_axis.min), clamp(doc.y_axis.max)), &doc.y_axis.title, &op.y, &metrics);
    if (xband.is_none() && xdom.0 == xdom.1) || doc.y_axis.min == doc.y_axis.max {
        notes.push("an axis range is empty (min = max): its values are drawn at the axis middle".into());
    }

    // title
    let ttm = Tm::new(&metrics, op.title_font);
    let title = doc.title.as_deref().filter(|t| !t.is_empty()).map(one_line);
    let title_w = title.as_deref().map_or(0.0, |t| ttm.w(t));
    let title_h_full = op.title_font * LH + 2.0 * op.title_pad;

    // legend
    let lfont = op.legend_font;
    let ltm = Tm::new(&metrics, lfont);
    let named: Vec<&Plot> = if op.show_legend { doc.plots.iter().filter(|p| !p.name.is_empty()).collect() } else { vec![] };
    let marker = lfont * LEGEND_MARKER;
    let marker_spacing = lfont * LEGEND_MARKER_SPACING;
    let item_spacing = lfont * LEGEND_ITEM_SPACING;
    let legend_text_w = named.iter().map(|p| ltm.w(&one_line(&p.name))).fold(0.0, f32::max);

    // allot the space
    let mut width = op.w;
    let mut height = op.h;
    let mut plot_w = (width * op.reserved / 100.0).floor();
    let mut plot_h = (height * op.reserved / 100.0).floor();
    width -= plot_w;
    height -= plot_h;
    let mut title_h = 0.0;
    let mut title_shown = false;
    if title.is_some() && title_h_full <= height && op.show_title {
        title_h = title_h_full;
        title_shown = true;
    }
    height -= title_h;
    let (plot_x, plot_y);
    if horizontal {
        xa.set_position(Pos::Left);
        let px = xa.calculate_space((width, height)).0;
        width -= px;
        ya.set_position(Pos::Top);
        let yh = ya.calculate_space((width, height)).1;
        height -= yh;
        plot_x = px;
        plot_y = title_h + yh;
    } else {
        plot_y = title_h;
        xa.set_position(Pos::Bottom);
        height -= xa.calculate_space((width, height)).1;
        ya.set_position(Pos::Left);
        let px = ya.calculate_space((width, height)).0;
        width -= px;
        plot_x = px;
    }
    // the legend, when it fits beside the plot
    let (mut legend_w, mut legend_h) = (0.0, 0.0);
    let mut legend_on = false;
    if !named.is_empty() {
        let extra = 0.0;
        let w = op.legend_pad * 2.0 + marker + marker_spacing + legend_text_w;
        let h = op.legend_pad * 2.0 + named.len() as f32 * lfont + extra + (named.len() as f32 - 1.0) * item_spacing;
        if w <= width && h <= plot_h {
            legend_w = w;
            legend_h = h;
            legend_on = true;
        }
    }
    width -= legend_w;
    if width > 0.0 {
        plot_w += width;
    }
    if height > 0.0 {
        plot_h += height;
    }
    let title_center = {
        let half = title_w.min(op.w) / 2.0;
        ((plot_x + plot_x + plot_w) / 2.0).max(half).min(op.w - half)
    };
    let (lx, ly) = (plot_x + plot_w, plot_y + ((plot_h - legend_h) / 2.0).max(0.0));
    if horizontal {
        ya.set_range((plot_x, plot_x + plot_w));
        ya.bx = plot_x;
        ya.by = title_h;
        xa.set_range((plot_y, plot_y + plot_h));
        xa.bx = 0.0;
        xa.by = plot_y;
    } else {
        xa.set_range((plot_x, plot_x + plot_w));
        xa.bx = plot_x;
        xa.by = plot_y + plot_h;
        ya.set_range((plot_y, plot_y + plot_h));
        ya.bx = 0.0;
        ya.by = plot_y;
    }
    if doc.plots.iter().any(|p| p.kind == "bar") {
        xa.pad_for_bars();
    }
    let (right, bottom) = (plot_x + plot_w, plot_y + plot_h);

    // paint
    let mut b = Bounds { x0: 0.0, y0: 0.0, x1: op.w, y1: op.h };
    let mut body = String::with_capacity(4096 + doc.plots.iter().map(|p| p.data.len() * 90).sum::<usize>());
    let text = &look.text;
    let axis_col = &look.line;

    // axes
    let lab = |a: &Axis| Tm::new(&metrics, a.o.label_font);
    let tit = |a: &Axis| Tm::new(&metrics, a.o.title_font);
    for a in [&xa, &ya] {
        let (lt, tt) = (lab(a), tit(a));
        let line_in = if a.show_line { a.o.line_width } else { 0.0 };
        let (bx, by, bw, bh) = (a.bx, a.by, a.bw, a.bh);
        if a.show_line {
            let lw = a.o.line_width;
            let (x1, y1, x2, y2) = match a.pos {
                Pos::Left => (bx + bw - lw / 2.0, by, bx + bw - lw / 2.0, by + bh),
                Pos::Bottom => (bx, by + lw / 2.0, bx + bw, by + lw / 2.0),
                Pos::Top => (bx, by + bh - lw / 2.0, bx + bw, by + bh - lw / 2.0),
            };
            seg(&mut body, &mut b, x1, y1, x2, y2, lw, axis_col);
        }
        let n = a.tick_values_len();
        for i in 0..n {
            // linear left axes list their ticks top first
            let (label, at) = if a.band.is_some() {
                (a.values[i].as_str(), a.scale(&a.values[i]).max(f32::MIN))
            } else {
                let k = if a.pos == Pos::Left { n - 1 - i } else { i };
                (a.values[k].as_str(), a.scale_num(a.nums[k]))
            };
            let at = if a.band.is_some() { band_at(a, i) } else { at };
            if a.show_tick {
                let t = a.o.tick_len;
                let (x1, y1, x2, y2) = match a.pos {
                    Pos::Left => (bx + bw - line_in, at, bx + bw - line_in - t, at),
                    Pos::Bottom => (at, by + line_in, at, by + line_in + t),
                    Pos::Top => (at, by + bh - line_in, at, by + bh - line_in - t),
                };
                seg(&mut body, &mut b, x1, y1, x2, y2, a.o.tick_width, axis_col);
            }
            if a.show_label {
                let tick = if a.show_tick { a.o.tick_len } else { 0.0 };
                let rot = a.o.rotation;
                let rot_off = |of_w: bool| -> f32 {
                    if rot == 0.0 { 0.0 } else { rot.to_radians().sin() * if of_w { a.label_max.0 } else { a.label_max.1 } / 2.0 }
                };
                match a.pos {
                    Pos::Left => put_text(&mut body, &mut b, &lt, bx + bw - a.o.label_pad - tick - line_in, at, "end", false, 0.0, text, label),
                    Pos::Bottom => {
                        let y = by + a.o.label_pad + tick + line_in + rot_off(true).abs();
                        let x = at + rot_off(false);
                        put_text(&mut body, &mut b, &lt, x, y, if rot == 0.0 { "middle" } else { "middle" }, true, rot, text, label)
                    }
                    Pos::Top => {
                        let y = by + if a.show_title { a.title_h + a.o.title_pad * 2.0 } else { 0.0 } + a.o.label_pad;
                        put_text(&mut body, &mut b, &lt, at, y, "middle", true, 0.0, text, label)
                    }
                }
            }
        }
        if a.show_title {
            match a.pos {
                Pos::Left => put_text(&mut body, &mut b, &tt, bx + a.o.title_pad + a.title_h, by + bh / 2.0, "middle", true, 270.0, text, &a.title),
                Pos::Bottom => put_text(&mut body, &mut b, &tt, a.range.0 + (a.range.1 - a.range.0) / 2.0, by + bh - a.o.title_pad - a.title_h, "middle", true, 0.0, text, &a.title),
                Pos::Top => put_text(&mut body, &mut b, &tt, bx + bw / 2.0, by + a.o.title_pad, "middle", true, 0.0, text, &a.title),
            }
        }
        let _ = a.title_w;
    }

    // plots
    let from_zero = doc.y_axis.min.min(doc.y_axis.max) <= 0.0 && doc.y_axis.min.max(doc.y_axis.max) >= 0.0;
    let bar_size = (xa.padding * 2.0).min(xa.tick_distance()) * (1.0 - BAR_PADDING);
    let pt = Tm::new(&metrics, POINT_LABEL_FONT);
    let mut labels_out = String::new();
    let base = if from_zero {
        let z = ya.scale_num(0.0);
        if horizontal { z.clamp(plot_x, right) } else { z.clamp(plot_y, bottom) }
    } else if horizontal {
        plot_x
    } else {
        bottom
    };
    let mut missing = false;
    for p in &doc.plots {
        let col = look.series(p.index);
        if p.kind == "bar" {
            for d in &p.data {
                let Some(y) = d.y else {
                    missing = true;
                    continue;
                };
                let value = clamp(y);
                let lo = xa.scale(&d.x) - bar_size / 2.0;
                let (x, yy, w, h) = if horizontal {
                    let end = ya.scale_num(value).clamp(plot_x, right);
                    let (y0, hh) = within(lo, bar_size, plot_y, bottom);
                    (base.min(end), y0, (end - base).abs(), hh)
                } else {
                    let end = ya.scale_num(value).clamp(plot_y, bottom);
                    let (x0, ww) = within(lo, bar_size, plot_x, right);
                    (x0, base.min(end), ww, (base - end).abs())
                };
                body.push_str("<rect x=\"");
                num(&mut body, x);
                body.push_str("\" y=\"");
                num(&mut body, yy);
                body.push_str("\" width=\"");
                num(&mut body, w);
                body.push_str("\" height=\"");
                num(&mut body, h);
                body.push_str("\" fill=\"");
                body.push_str(&col);
                body.push_str("\"/>");
                b.rect(x, yy, w, h);
                if op.show_data_label && w > 0.0 && h > 0.0 {
                    let s = js_num(value);
                    let n = s.chars().count() as f32;
                    let size = if horizontal { (h * 0.7).min((w - 10.0) / (n * 0.7)) } else { (w / (n * 0.7)).min(h - 10.0) }.min(op.y.label_font).floor();
                    if size >= 8.0 {
                        let ft = Tm::new(&metrics, size);
                        let ink = look.on(&col);
                        if horizontal {
                            put_text(&mut labels_out, &mut b, &ft, if op.data_label_outside { x + w + 4.0 } else { x + w - 5.0 }, yy + h / 2.0, if op.data_label_outside { "start" } else { "end" }, false, 0.0, if op.data_label_outside { text } else { &ink }, &s);
                        } else if op.data_label_outside {
                            put_text(&mut labels_out, &mut b, &ft, x + w / 2.0, yy - 4.0 - size, "middle", true, 0.0, text, &s);
                        } else {
                            put_text(&mut labels_out, &mut b, &ft, x + w / 2.0, yy + 5.0, "middle", true, 0.0, &ink, &s);
                        }
                    }
                }
            }
        } else {
            let pts: Vec<Option<(f32, f32)>> = p
                .data
                .iter()
                .map(|d| {
                    d.y.map(|y| {
                        let along = xa.scale(&d.x);
                        let across = ya.scale_num(clamp(y));
                        if horizontal { (across, along) } else { (along, across) }
                    })
                })
                .collect();
            if pts.iter().any(|q| q.is_none()) {
                missing = true;
            }
            let mut path = String::new();
            let mut run = 0;
            let mut first = (0.0, 0.0);
            let end = |path: &mut String, run: &mut i32| {
                if *run == 1 {
                    path.push('Z');
                }
                *run = 0;
            };
            for q in &pts {
                match q {
                    None => end(&mut path, &mut run),
                    Some((x, y)) => {
                        path.push(if run == 0 { 'M' } else { 'L' });
                        num(&mut path, *x);
                        path.push(',');
                        num(&mut path, *y);
                        if run == 0 {
                            first = (*x, *y);
                        }
                        run += 1;
                        b.rect(*x - LINE_WIDTH, *y - LINE_WIDTH, LINE_WIDTH * 2.0, LINE_WIDTH * 2.0);
                    }
                }
            }
            end(&mut path, &mut run);
            let _ = first;
            body.push_str("<path d=\"");
            body.push_str(&path);
            body.push_str("\" fill=\"none\" stroke=\"");
            body.push_str(&col);
            body.push_str("\" stroke-width=\"2\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>");
            // a lone point has no line: mark it
            if let Some(labels) = &p.point_labels {
                for (i, q) in pts.iter().enumerate() {
                    let (Some((x, y)), Some(l)) = (q, labels.get(i)) else { continue };
                    if l.is_empty() {
                        continue;
                    }
                    let s = one_line(l);
                    if horizontal {
                        put_text(&mut labels_out, &mut b, &pt, *x + POINT_LABEL_OFFSET, *y, "start", false, 0.0, text, &s);
                    } else {
                        put_text(&mut labels_out, &mut b, &pt, *x, *y - POINT_LABEL_OFFSET - POINT_LABEL_FONT, "middle", true, 0.0, text, &s);
                    }
                }
            }
        }
    }
    if missing {
        notes.push("a plot has fewer values than categories: those points are not drawn".into());
    }
    body.push_str(&labels_out);

    // legend
    if legend_on {
        let (x, mut y) = (lx + op.legend_pad, ly + op.legend_pad);
        for p in &named {
            let col = look.series(p.index);
            let mid = y + marker / 2.0;
            if p.kind == "bar" {
                body.push_str("<rect x=\"");
                num(&mut body, x);
                body.push_str("\" y=\"");
                num(&mut body, y);
                body.push_str("\" width=\"");
                num(&mut body, marker);
                body.push_str("\" height=\"");
                num(&mut body, marker);
                body.push_str("\" fill=\"");
                body.push_str(&col);
                body.push_str("\"/>");
            } else {
                seg(&mut body, &mut b, x, mid, x + marker, mid, LINE_WIDTH, &col);
            }
            b.rect(x, y, marker, marker);
            put_text(&mut body, &mut b, &ltm, x + marker + marker_spacing, mid, "start", false, 0.0, text, &one_line(&p.name));
            y += lfont + item_spacing;
        }
    }
    if title_shown {
        if let Some(t) = &title {
            put_text(&mut body, &mut b, &ttm, title_center, title_h_full / 2.0 - 0.0, "middle", false, 0.0, text, t);
        }
    }
    let _ = (legend_w, plot_w);

    let (vx, vy) = (b.x0.floor(), b.y0.floor());
    let (vw, vh) = ((b.x1.ceil() - vx).max(1.0), (b.y1.ceil() - vy).max(1.0));
    let mut o = String::with_capacity(body.len() + 512);
    svg::open(&mut o, vx, vy, vw, vh, &look.font, 14.0, &look.bg, &doc.acc_title, &doc.acc_descr, "xychart");
    o.push_str(&body);
    o.push_str("</svg>");
    o
}

/// the position of the `i`th category on a band axis
fn band_at(a: &Axis, i: usize) -> f32 {
    a.scale_band(&a.values[i])
}

fn within(start: f32, size: f32, lo: f32, hi: f32) -> (f32, f32) {
    if start >= lo && start + size <= hi {
        return (start, size);
    }
    let a = start.clamp(lo.min(hi), hi.max(lo));
    ((a), (start + size).clamp(lo.min(hi), hi.max(lo)) - a)
}

#[allow(clippy::too_many_arguments)]
fn seg(o: &mut String, b: &mut Bounds, x1: f32, y1: f32, x2: f32, y2: f32, w: f32, col: &str) {
    o.push_str("<line x1=\"");
    num(o, x1);
    o.push_str("\" y1=\"");
    num(o, y1);
    o.push_str("\" x2=\"");
    num(o, x2);
    o.push_str("\" y2=\"");
    num(o, y2);
    o.push_str("\" stroke=\"");
    o.push_str(col);
    o.push_str("\" stroke-width=\"");
    num(o, w);
    o.push_str("\"/>");
    b.rect(x1.min(x2) - w / 2.0, y1.min(y2) - w / 2.0, (x1 - x2).abs() + w, (y1 - y2).abs() + w);
}
