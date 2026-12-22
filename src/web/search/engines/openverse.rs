use super::{joined, json, web_where, with_query};
use crate::web::search::Licence;
use crate::web::search::engine::{
  Engine, EngineHit, EngineImage, EngineQuery, ReadImages, kept_hits, kept_images, pixels, string,
  string_where, text, text_where,
};

/// Openverse's image API: a result's address is the page the picture stands on, and the picture's own
/// address rides in its snippet.
pub struct Openverse;

pub fn parse_openverse(body: &str) -> Result<Vec<EngineHit>, String> {
  json(body).map(|payload| openverse_hits(&payload))
}

fn openverse_hits(payload: &serde_json::Value) -> Vec<EngineHit> {
  let Some(results) = payload["results"].as_array() else {
    return Vec::new();
  };

  kept_hits(
    results
      .iter()
      .filter(|result| result.is_object())
      .map(|result| {
        let creator = text(&result["creator"]);
        let licence = text(&result["license"]);

        EngineHit {
          title: text(&result["title"]),
          url: string(&result["foreign_landing_url"]),
          snippet: joined(
            &[
              result["url"].as_str().map_or_else(String::new, |url| format!("image: {url}")),
              if creator.is_empty() { String::new() } else { format!("by {creator}") },
              if licence.is_empty() {
                String::new()
              } else {
                format!("licence {licence} {}", text(&result["license_version"])).trim().to_owned()
              },
            ],
            " — ",
          ),
        }
      })
      .collect(),
  )
}

// The licence Openverse names: its slug and version, the address it gives for it and its attribution line.
fn openverse_licence(result: &serde_json::Value) -> Option<Licence> {
  let slug = string_where(&result["license"])?;
  let version = string(&result["license_version"]);

  Some(Licence {
    id: openverse_licence_id(&slug, &version),
    url: string_where(&result["license_url"]),
    attribution: text_where(&result["attribution"]),
  })
}

fn openverse_licence_id(slug: &str, version: &str) -> String {
  let family = match slug {
    "cc0" => "CC0".to_owned(),
    "pdm" => "PDM".to_owned(),
    other => format!("CC-{}", other.to_uppercase()),
  };

  if version.is_empty() { family } else { format!("{family}-{version}") }
}

// The media type Openverse names in its filetype; a filetype it does not state is none.
fn openverse_media_type(result: &serde_json::Value) -> Option<String> {
  let kind = string_where(&result["filetype"])?;
  let mime = match kind.to_lowercase().as_str() {
    "jpg" | "jpeg" => "image/jpeg",
    "png" => "image/png",
    "gif" => "image/gif",
    "webp" => "image/webp",
    "svg" => "image/svg+xml",
    "tif" | "tiff" => "image/tiff",
    "avif" => "image/avif",
    _ => return None,
  };

  Some(mime.to_owned())
}

pub fn parse_openverse_images(body: &str) -> Result<Vec<EngineImage>, String> {
  json(body).map(|payload| openverse_images(&payload))
}

fn openverse_images(payload: &serde_json::Value) -> Vec<EngineImage> {
  let Some(results) = payload["results"].as_array() else {
    return Vec::new();
  };

  kept_images(
    results
      .iter()
      .filter(|result| result.is_object())
      .map(|result| EngineImage {
        url: string(&result["url"]),
        page_url: web_where(&result["foreign_landing_url"]),
        title: text(&result["title"]),
        creator: text_where(&result["creator"]),
        publisher: text_where(&result["provider"]).or_else(|| text_where(&result["source"])),
        width: pixels(&result["width"]),
        height: pixels(&result["height"]),
        media_type: openverse_media_type(result),
        licence: openverse_licence(result),
      })
      .collect(),
  )
}

impl Engine for Openverse {
  fn name(&self) -> &'static str {
    "openverse"
  }

  fn image_source(&self) -> Option<ReadImages> {
    Some(parse_openverse_images)
  }

  // Without `format=json` the API answers a browser with its HTML console.
  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(
      "https://api.openverse.org/v1/images/",
      &[("page", "1"), ("page_size", "20"), ("format", "json"), ("q", query.query)],
    )
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    parse_openverse(body)
  }
}
