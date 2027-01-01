//! The ER renderer's view of a theme: a [`Look`](crate::look::Look) plus the per-table tone.
//! Presets, theme files and diagram `themeVariables` are all resolved in [`crate::look`].

use crate::look::Look;

pub use crate::look::PRESETS as NAMES;

pub struct Tone {
    pub stroke: String,
    pub head: String,
    pub stripe: String,
    /// colour of the small PK / ? / UK marks, which must read on `body` and `stripe`
    pub mark: String,
    /// fill of the body rows (stripes still alternate against it unless a class sets `fill`)
    pub body: String,
    /// colour of the text
    pub ink: String,
    /// width of the outline
    pub width: String,
}

pub struct Theme {
    pub bg: String,
    /// relation labels
    pub ink: String,
    /// relation lines and their markers
    pub line: String,
    /// table body
    pub body: String,
    pub label_bg: String,
    pub font: String,
    pub lines: crate::lines::Lines,
    look: Look,
}

impl Theme {
    pub fn by_name(name: &str) -> Result<Theme, String> {
        Look::preset(name).map(Theme::from_look)
    }

    pub fn from_look(look: Look) -> Theme {
        Theme { bg: look.bg.clone(), ink: look.text.clone(), line: look.line.clone(), body: look.row_odd.clone(), label_bg: look.bg.clone(), font: look.font.clone(), lines: look.lines.unwrap_or_default(), look }
    }

    /// the tone of one entity: the theme's, with the `fill`, `stroke`, `stroke-width` and `color`
    /// its classes and `style` lines set
    pub fn tone_for(&self, index: usize, e: &crate::parse::Entity) -> Tone {
        let mut t = self.tone(index, &e.name);
        if let Some(f) = &e.style.fill {
            t.head = f.clone();
            t.body = f.clone();
            t.stripe = f.clone();
        }
        if let Some(c) = &e.style.stroke {
            t.stroke = c.clone();
        }
        if let Some(w) = &e.style.stroke_width {
            t.width = w.clone();
        }
        if let Some(c) = &e.style.color {
            t.ink = c.clone();
            t.mark = c.clone();
        }
        t
    }

    /// the tone of the `index`th table, named `entity`
    pub fn tone(&self, index: usize, entity: &str) -> Tone {
        let l = &self.look;
        let b = l.box_tone(&l.entity_accents, entity, index, &l.row_text);
        Tone { stroke: b.stroke, head: b.fill, stripe: b.stripe, mark: b.mark, body: l.row_odd.clone(), ink: l.row_text.clone(), width: "1.5".into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(hex: &str) -> [f32; 3] {
        let v = |i: usize| u8::from_str_radix(&hex[1 + i * 2..3 + i * 2], 16).expect("hex colour") as f32 / 255.0;
        [v(0), v(1), v(2)]
    }

    /// WCAG relative luminance
    fn lum(hex: &str) -> f32 {
        let c = rgb(hex).map(|c| if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    pub fn contrast(a: &str, b: &str) -> f32 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Text must read on every fill it can land on, whatever hue a table's name hashes to.
    #[test]
    fn text_is_legible_in_every_theme_and_hue() {
        for name in NAMES {
            let t = Theme::by_name(name).unwrap();
            for i in 0..2000 {
                let tone = t.tone(i, &format!("table_{i}"));
                for (what, fg, bg, min) in [
                    ("ink on body", tone.ink.as_str(), t.body.as_str(), 7.0),
                    ("ink on stripe", tone.ink.as_str(), tone.stripe.as_str(), 7.0),
                    ("ink on header", tone.ink.as_str(), tone.head.as_str(), 7.0),
                    ("mark on body", tone.mark.as_str(), t.body.as_str(), 4.5),
                    ("mark on stripe", tone.mark.as_str(), tone.stripe.as_str(), 4.5),
                    ("ink on label", t.ink.as_str(), t.label_bg.as_str(), 7.0),
                    ("line on background", t.line.as_str(), t.bg.as_str(), 4.5),
                    ("outline on background", tone.stroke.as_str(), t.bg.as_str(), 1.4),
                ] {
                    let c = contrast(fg, bg);
                    assert!(c >= min, "{name}/{i}: {what} is {c:.2}:1 ({fg} on {bg}), needs {min}");
                }
            }
        }
    }

    #[test]
    fn unknown_theme_lists_the_choices() {
        let e = Theme::by_name("solarized").err().unwrap();
        assert!(e.contains("forest") && e.contains("midnight"));
    }
}
