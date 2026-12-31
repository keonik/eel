//! The JavaScript surface of the WebAssembly build. Six string-in, string-out functions; a
//! failure is thrown as a JS `Error` carrying eel's message.

use crate::api::Options;
use wasm_bindgen::prelude::*;

fn js(e: String) -> JsError {
    JsError::new(&e)
}

/// the diagram as SVG; `theme` is a preset name ("" for the default)
#[wasm_bindgen(js_name = render_svg)]
pub fn render_svg(src: &str, theme: &str, lines: Option<String>) -> Result<String, JsError> {
    crate::api::render_svg_with_options(src, &Options { theme, lines: lines.as_deref().unwrap_or_default(), ..Default::default() }).map_err(js)
}

/// the diagram as the JSON of an Excalidraw scene
#[wasm_bindgen(js_name = to_excalidraw)]
pub fn to_excalidraw(src: &str, lines: Option<String>) -> Result<String, JsError> {
    crate::api::to_excalidraw_with_options(src, &Options { lines: lines.as_deref().unwrap_or_default(), ..Default::default() }).map_err(js)
}

/// the diagram as SVG with its Excalidraw scene embedded (`.excalidraw.svg`)
#[wasm_bindgen(js_name = to_excalidraw_svg)]
pub fn to_excalidraw_svg(src: &str, theme: &str, lines: Option<String>) -> Result<String, JsError> {
    crate::api::to_excalidraw_svg_with_options(src, &Options { theme, lines: lines.as_deref().unwrap_or_default(), ..Default::default() }).map_err(js)
}

/// [`render_svg`] with boxes kept where `layout` puts them and the lines routed around them again;
/// `layout` is eel layout JSON, an SVG eel wrote, or an Excalidraw scene with boxes moved ("" pins
/// nothing, and the SVG then carries its layout in `<metadata id="eel-layout">`)
#[wasm_bindgen(js_name = render_svg_with_layout)]
pub fn render_svg_with_layout(src: &str, theme: &str, layout: &str, lines: Option<String>) -> Result<String, JsError> {
    crate::api::render_svg_with_options(src, &Options { theme, lines: lines.as_deref().unwrap_or_default(), layout: Some(layout) }).map_err(js)
}

/// [`to_excalidraw`] with boxes kept where `layout` puts them
#[wasm_bindgen(js_name = to_excalidraw_with_layout)]
pub fn to_excalidraw_with_layout(src: &str, layout: &str, lines: Option<String>) -> Result<String, JsError> {
    crate::api::to_excalidraw_with_options(src, &Options { lines: lines.as_deref().unwrap_or_default(), layout: Some(layout), ..Default::default() }).map_err(js)
}

/// [`to_excalidraw_svg`] with boxes kept where `layout` puts them
#[wasm_bindgen(js_name = to_excalidraw_svg_with_layout)]
pub fn to_excalidraw_svg_with_layout(src: &str, theme: &str, layout: &str, lines: Option<String>) -> Result<String, JsError> {
    crate::api::to_excalidraw_svg_with_options(src, &Options { theme, lines: lines.as_deref().unwrap_or_default(), layout: Some(layout) }).map_err(js)
}
