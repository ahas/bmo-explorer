use super::with_query;
use crate::web::search::engine::{
  Engine, EngineHit, EngineQuery, attribute_of, collect_items, hits_of, text_of,
};

/// ZapMeta's result page: a list of articles, each a headline link and a description.
pub struct ZapMeta;

const ZAPMETA_SEARCH: &str = "https://www.zapmeta.com/search";

pub fn parse_zapmeta(body: &str) -> Vec<EngineHit> {
  hits_of(
    &collect_items(
      body,
      "article.organic-results-item",
      &[
        ("title", text_of("h2")),
        ("url", attribute_of("h2 a", "href")),
        ("snippet", text_of("p")),
      ],
    ),
    ZAPMETA_SEARCH,
    false,
  )
}

impl Engine for ZapMeta {
  fn name(&self) -> &'static str {
    "zapmeta"
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(ZAPMETA_SEARCH, &[("q", query.query)])
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    Ok(parse_zapmeta(body))
  }
}
