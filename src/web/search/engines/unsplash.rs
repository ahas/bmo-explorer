use super::{joined, json, web_where, with_query};
use crate::web::search::engine::{
  Engine, EngineHit, EngineImage, EngineQuery, ReadImages, kept_hits, kept_images, pixels, string,
  string_where, text, text_where,
};

/// Unsplash's own public search, the one its site pages call, which needs no key.
pub struct Unsplash;

// A photo's title: its alternative text, else its description.
fn photo_title(result: &serde_json::Value) -> String {
  [&result["alt_description"], &result["description"]]
    .into_iter()
    .map(text)
    .find(|said| !said.is_empty())
    .unwrap_or_else(|| "untitled photo".to_owned())
}

pub fn parse_unsplash(body: &str) -> Result<Vec<EngineHit>, String> {
  json(body).map(|payload| unsplash_hits(&payload))
}

fn unsplash_hits(payload: &serde_json::Value) -> Vec<EngineHit> {
  let Some(results) = payload["results"].as_array() else {
    return Vec::new();
  };

  kept_hits(
    results
      .iter()
      .filter(|result| result.is_object())
      .map(|result| {
        let described = text(&result["description"]);

        EngineHit {
          title: photo_title(result),
          url: string(&result["links"]["html"]),
          snippet: joined(
            &[
              result["urls"]["regular"]
                .as_str()
                .map_or_else(String::new, |url| format!("image: {url}")),
              described,
            ],
            " — ",
          ),
        }
      })
      .collect(),
  )
}

pub fn parse_unsplash_images(body: &str) -> Result<Vec<EngineImage>, String> {
  json(body).map(|payload| unsplash_images(&payload))
}

fn unsplash_images(payload: &serde_json::Value) -> Vec<EngineImage> {
  let Some(results) = payload["results"].as_array() else {
    return Vec::new();
  };

  kept_images(
    results
      .iter()
      .filter(|result| result.is_object())
      .map(|result| {
        // The largest rendition the answer names, so the dimensions beside it describe the address given.
        let url = ["full", "regular", "small"]
          .iter()
          .find_map(|size| string_where(&result["urls"][size]))
          .unwrap_or_default();

        EngineImage {
          url,
          page_url: web_where(&result["links"]["html"]),
          title: photo_title(result),
          creator: text_where(&result["user"]["name"]).or_else(|| text_where(&result["user"]["username"])),
          publisher: Some("Unsplash".to_owned()),
          width: pixels(&result["width"]),
          height: pixels(&result["height"]),
          // The search answer states neither a media type nor a licence for one photo; none is guessed.
          media_type: None,
          licence: None,
        }
      })
      .collect(),
  )
}

impl Engine for Unsplash {
  fn name(&self) -> &'static str {
    "unsplash"
  }

  fn image_source(&self) -> Option<ReadImages> {
    Some(parse_unsplash_images)
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(
      "https://unsplash.com/napi/search/photos",
      &[("query", query.query), ("page", "1"), ("per_page", "20")],
    )
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    parse_unsplash(body)
  }
}
