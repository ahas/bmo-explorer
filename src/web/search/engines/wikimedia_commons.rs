use super::{joined, json, web_where, with_query};
use crate::web::search::Licence;
use crate::web::search::engine::{
  Engine, EngineHit, EngineImage, EngineQuery, ReadImages, kept_hits, kept_images, pixels, string,
  string_where, text, text_where,
};

/// Wikimedia Commons through the MediaWiki query API, searching file pages for pictures and drawings.
pub struct WikimediaCommons;

// The pages of an answer in the order the search ranked them: the API hands them back keyed by id, `index`
// holding the rank.
fn ranked_pages(payload: &serde_json::Value) -> Vec<&serde_json::Value> {
  let Some(pages) = payload["query"]["pages"].as_object() else {
    return Vec::new();
  };
  let mut ranked: Vec<&serde_json::Value> = pages.values().filter(|page| page.is_object()).collect();

  ranked.sort_by(|a, b| a["index"].as_f64().unwrap_or(0.0).total_cmp(&b["index"].as_f64().unwrap_or(0.0)));
  ranked
}

pub fn parse_wikimedia_commons(body: &str) -> Result<Vec<EngineHit>, String> {
  json(body).map(|payload| wikimedia_commons_hits(&payload))
}

fn wikimedia_commons_hits(payload: &serde_json::Value) -> Vec<EngineHit> {
  kept_hits(
    ranked_pages(payload)
      .into_iter()
      .map(|page| {
        let info = &page["imageinfo"][0];
        let size = match (info["width"].as_u64(), info["height"].as_u64()) {
          (Some(width), Some(height)) => format!("{width}×{height}"),
          _ => String::new(),
        };
        let title = text(&page["title"]);

        EngineHit {
          title: title.strip_prefix("File:").unwrap_or(&title).to_owned(),
          url: string(&info["descriptionurl"]),
          snippet: joined(
            &[
              info["url"]
                .as_str()
                .map_or_else(String::new, |url| format!("image: {}", url.split('?').next().unwrap_or(""))),
              string(&info["mime"]),
              size,
            ],
            " — ",
          ),
        }
      })
      .collect(),
  )
}

// The licence Commons states in a file's metadata: its short name, the address it gives and the artist it
// names; a file whose metadata states none carries no licence.
fn commons_licence(metadata: &serde_json::Value, creator: Option<&str>) -> Option<Licence> {
  let short = text(&metadata["LicenseShortName"]["value"]);
  let template = text(&metadata["License"]["value"]);
  let id = commons_licence_id(&short, &template);

  if id.is_empty() {
    return None;
  }

  let named = if short.is_empty() { template } else { short };
  let parts: Vec<&str> = [creator.unwrap_or(""), named.as_str()]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect();

  Some(Licence {
    id,
    url: string_where(&metadata["LicenseUrl"]["value"]),
    attribution: (!parts.is_empty()).then(|| parts.join(" — ")),
  })
}

fn commons_licence_id(short: &str, template: &str) -> String {
  let named = if short.trim().is_empty() { template.trim() } else { short.trim() };
  let upper = named.to_uppercase();

  if upper.starts_with("CC") {
    upper.split_whitespace().collect::<Vec<_>>().join("-")
  } else {
    named.to_owned()
  }
}

pub fn parse_wikimedia_commons_images(body: &str) -> Result<Vec<EngineImage>, String> {
  json(body).map(|payload| wikimedia_commons_images(&payload))
}

fn wikimedia_commons_images(payload: &serde_json::Value) -> Vec<EngineImage> {
  kept_images(
    ranked_pages(payload)
      .into_iter()
      .map(|page| {
        let info = &page["imageinfo"][0];
        let metadata = &info["extmetadata"];
        let title = text(&page["title"]);
        let creator =
          text_where(&metadata["Artist"]["value"]).or_else(|| text_where(&metadata["Credit"]["value"]));

        EngineImage {
          url: string(&info["url"]).split('?').next().unwrap_or("").to_owned(),
          page_url: web_where(&info["descriptionurl"]),
          title: title.strip_prefix("File:").unwrap_or(&title).to_owned(),
          creator: creator.clone(),
          publisher: Some("Wikimedia Commons".to_owned()),
          width: pixels(&info["width"]),
          height: pixels(&info["height"]),
          media_type: string_where(&info["mime"]),
          licence: commons_licence(metadata, creator.as_deref()),
        }
      })
      .collect(),
  )
}

impl Engine for WikimediaCommons {
  fn name(&self) -> &'static str {
    "wikicommons.images"
  }

  fn image_source(&self) -> Option<ReadImages> {
    Some(parse_wikimedia_commons_images)
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    let search = format!("filetype:bitmap|drawing {}", query.query);
    let mut pairs = vec![("format", "json")];

    // A query in no known language is answered in the API's own default language.
    if let Some(language) = query
      .language
      .and_then(|language| language.split('-').next())
      .filter(|language| !language.is_empty())
    {
      pairs.push(("uselang", language));
    }
    pairs.extend([
      ("action", "query"),
      ("prop", "info|imageinfo"),
      ("generator", "search"),
      ("gsrnamespace", "6"),
      ("gsrprop", "snippet"),
      ("gsrlimit", "10"),
      ("gsrsearch", &search),
      ("iiprop", "url|size|mime|extmetadata"),
    ]);

    with_query("https://commons.wikimedia.org/w/api.php", &pairs)
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    parse_wikimedia_commons(body)
  }
}
