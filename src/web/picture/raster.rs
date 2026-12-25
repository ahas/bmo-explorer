//! A raster picture read and redrawn to be looked at: the type its own first bytes say it is, and the picture
//! upright, laid on white and fitted inside an edge, or cut to a card's square, as JPEG. The reading is the
//! base's picture crate, without its SVG drawing: an SVG is not read here.

use bmo_app_picture::{decode, inside, jpeg, on_white};
use image::imageops::FilterType;

pub use bmo_app_picture::{NotAPicture, raster_type};

/// A picture redrawn to be looked at: its JPEG bytes, the size it is shown at and the size it came in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fitted {
  pub jpeg: Vec<u8>,
  pub width: u32,
  pub height: u32,
  pub source_width: u32,
  pub source_height: u32,
}

/// The picture upright, fitted inside a square of `edge` pixels and never enlarged, laid on white and written
/// as JPEG at a quality on the encoder's scale of 1 to 100.
pub fn fitted(bytes: &[u8], edge: u32, quality: u8) -> Result<Fitted, NotAPicture> {
  redrawn(bytes, quality, |width, height| {
    Framing::whole(width, height, inside(width, height, edge))
  })
}

/// The size a picture is brought to `limit` pixels wide at, its sides in proportion, never larger than it stands.
pub fn narrowed(width: u32, height: u32, limit: u32) -> (u32, u32) {
  if width <= limit {
    return (width, height);
  }

  let scaled = ((f64::from(height) * f64::from(limit) / f64::from(width)).round() as u32).max(1);

  (limit, scaled)
}

/// The picture upright, brought to at most `width` pixels wide and never enlarged, laid on white and written as
/// JPEG at a quality on the encoder's scale of 1 to 100.
pub fn fitted_to_width(bytes: &[u8], width: u32, quality: u8) -> Result<Fitted, NotAPicture> {
  redrawn(bytes, quality, |source_width, source_height| {
    Framing::whole(source_width, source_height, narrowed(source_width, source_height, width))
  })
}

/// The part of a picture a redrawing keeps and the size it is brought to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framing {
  /// The kept part's left and top edges and its width and height, in the picture's own pixels.
  pub cut: (u32, u32, u32, u32),
  /// The width and height the kept part is brought to.
  pub size: (u32, u32),
}

impl Framing {
  fn whole(width: u32, height: u32, size: (u32, u32)) -> Self {
    Self {
      cut: (0, 0, width, height),
      size,
    }
  }
}

/// The square cut from a picture's middle on its short side, brought to at most `limit` pixels on a side and
/// never larger than it stands.
pub fn squared(width: u32, height: u32, limit: u32) -> Framing {
  let side = width.min(height);
  let brought = side.min(limit);

  Framing {
    cut: ((width - side) / 2, (height - side) / 2, side, side),
    size: (brought, brought),
  }
}

/// The picture upright, laid on white, cut to a square from its middle and brought to at most `edge` pixels on a
/// side, never enlarged, written as JPEG at a quality on the encoder's scale of 1 to 100: a card's picture.
pub fn card(bytes: &[u8], edge: u32, quality: u8) -> Result<Fitted, NotAPicture> {
  redrawn(bytes, quality, |width, height| squared(width, height, edge))
}

fn redrawn(
  bytes: &[u8],
  quality: u8,
  framing: impl Fn(u32, u32) -> Framing,
) -> Result<Fitted, NotAPicture> {
  let picture = decode(bytes, true)?;
  let (source_width, source_height) = (picture.width(), picture.height());
  let laid = on_white(&picture);
  let Framing {
    cut: (left, top, cut_width, cut_height),
    size: (width, height),
  } = framing(source_width, source_height);
  let kept = if (left, top, cut_width, cut_height) == (0, 0, source_width, source_height) {
    laid
  } else {
    image::imageops::crop_imm(&laid, left, top, cut_width, cut_height).to_image()
  };
  let brought = if (width, height) == kept.dimensions() {
    kept
  } else {
    image::imageops::resize(&kept, width, height, FilterType::Lanczos3)
  };

  Ok(Fitted {
    jpeg: jpeg(&brought, quality)?,
    width,
    height,
    source_width,
    source_height,
  })
}
