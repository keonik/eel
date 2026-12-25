mod draw;
mod lex;
mod parse;

pub use draw::model;

pub fn parse(src: &str) -> Result<serde_json::Value, String> {
    parse::parse(src)
}

pub fn read(src: &str) -> Result<crate::parse::Model, String> {
    model(&parse(src)?)
}
