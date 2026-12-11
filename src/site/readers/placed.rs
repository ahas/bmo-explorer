//! A page's text as a document viewer lays it out: pieces of text, each placed where it stands on the page, with
//! no order or line of their own. Scribd's text layer and ManualsLib's pages both serve a PDF page this way, and
//! the lines a reader sees are rebuilt from where the pieces stand.

use std::sync::LazyLock;

use regex::Regex;

static PIXELS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?[\d.]+px$").expect("a fixed pattern"));
static SPACE_SEPARATORS: LazyLock<Regex> =
  LazyLock::new(|| Regex::new(r"\p{Zs}").expect("a fixed pattern"));
static PRIVATE_USE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Co}").expect("a fixed pattern"));

/// The replacement character, which stands in for a glyph the text does not spell out.
pub const UNSPELLED: char = '\u{fffd}';

/// A length in pixels an element's style attribute sets, or none where it sets none. The declarations are read
/// by a CSS reader, the last one of a name standing.
pub fn pixels(style: Option<&str>, property: &str) -> Option<f64> {
  let value = simplecss::DeclarationTokenizer::from(style.unwrap_or(""))
    .filter(|declaration| declaration.name.eq_ignore_ascii_case(property))
    .last()?
    .value
    .trim();

  if !PIXELS.is_match(value) {
    return None;
  }

  leading_float(value.trim_end_matches("px"))
}

// The number a text opens with, as far as it reads as one: "1.5.2" is 1.5.
fn leading_float(text: &str) -> Option<f64> {
  (1..=text.len())
    .rev()
    .filter(|end| text.is_char_boundary(*end))
    .find_map(|end| text[..end].parse::<f64>().ok())
}

/// A piece's text with every kind of space a space, and a private-use code point — a glyph the page's font draws
/// that the text does not spell out — the replacement character.
pub fn readable(text: &str) -> String {
  let spaced = SPACE_SEPARATORS.replace_all(text, " ");

  PRIVATE_USE.replace_all(&spaced, UNSPELLED.to_string()).into_owned()
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedPiece {
  pub left: f64,
  pub top: f64,
  /// The font size the piece is drawn at, which says how tall its line is.
  pub size: f64,
  pub text: String,
}

impl PlacedPiece {}
