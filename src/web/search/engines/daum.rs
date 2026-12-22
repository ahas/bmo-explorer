use super::with_query;
use crate::web::search::engine::{
  Engine, EngineHit, EngineQuery, attribute_of, collect_items, hits_of, text_of,
};

/// Daum's search: its integrated results and its news tab on search.daum.net.
pub struct Daum {
  news: bool,
}

pub const DAUM: Daum = Daum { news: false };
pub const DAUM_NEWS: Daum = Daum { news: true };

const DAUM_SEARCH: &str = "https://search.daum.net/search";

/// The integrated results are cards whose title element names its own address.
pub fn parse_daum_web(body: &str) -> Vec<EngineHit> {
  hits_of(
    &collect_items(
      body,
      "c-card",
      &[
        ("title", text_of("c-title")),
        ("url", attribute_of("c-title", "data-href")),
        ("snippet", text_of("c-contents-desc")),
      ],
    ),
    DAUM_SEARCH,
    false,
  )
}

/// The news tab is a plain list: the headline link, and the lead under it.
pub fn parse_daum_news(body: &str) -> Vec<EngineHit> {
  hits_of(
    &collect_items(
      body,
      "ul.c-list-basic > li",
      &[
        ("title", text_of(".item-title a")),
        ("url", attribute_of(".item-title a", "href")),
        ("snippet", text_of(".conts-desc")),
      ],
    ),
    DAUM_SEARCH,
    false,
  )
}

impl Engine for Daum {
  fn name(&self) -> &'static str {
    if self.news { "daum news" } else { "daum" }
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(DAUM_SEARCH, &[("w", if self.news { "news" } else { "tot" }), ("q", query.query)])
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    Ok(if self.news { parse_daum_news(body) } else { parse_daum_web(body) })
  }

  fn warm_up(&self) -> Option<&'static str> {
    Some("https://www.daum.net/")
  }
}
