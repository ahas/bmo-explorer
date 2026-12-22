use super::with_query;
use crate::web::search::engine::{
  Cause, Diagnosis, Engine, EngineAnswer, EngineHit, EngineQuery, kept_hits,
};
use crate::web::text::squeeze;
use url::Url;

/// DuckDuckGo's lite page. Its HTML page tells this machine that the browser is not supported; the lite page
/// answers, and it is a table: one row holds a result's link, the next its snippet.
pub struct DuckDuckGo;

const DUCKDUCKGO_LITE: &str = "https://lite.duckduckgo.com/lite/";

// A result link goes through DuckDuckGo's own redirect, which carries the address in `uddg`.
fn duckduckgo_target(href: &str) -> String {
  let Ok(url) = Url::parse(DUCKDUCKGO_LITE).and_then(|base| base.join(href)) else {
    return String::new();
  };

  url
    .query_pairs()
    .find(|(name, _)| name == "uddg")
    .map_or_else(|| url.to_string(), |(_, value)| value.into_owned())
}

pub fn parse_duckduckgo_lite(body: &str) -> Vec<EngineHit> {
  let page = scraper::Html::parse_document(body);
  let pieces = scraper::Selector::parse("a.result-link, td.result-snippet").expect("a fixed selector");
  let mut hits: Vec<EngineHit> = Vec::new();

  for piece in page.select(&pieces) {
    if piece.value().name() == "a" {
      hits.push(EngineHit {
        title: squeeze(&piece.text().collect::<String>()),
        url: duckduckgo_target(piece.value().attr("href").unwrap_or("")),
        snippet: String::new(),
      });
    } else if let Some(last) = hits.last_mut() {
      last.snippet = squeeze(&piece.text().collect::<String>());
    }
  }

  kept_hits(hits)
}

impl Engine for DuckDuckGo {
  fn name(&self) -> &'static str {
    "duckduckgo"
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(DUCKDUCKGO_LITE, &[("q", query.query)])
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    Ok(parse_duckduckgo_lite(body))
  }

  // DuckDuckGo's refusal of an automated-looking client: a page of no results that asks the reader to prove
  // they are not a robot.
  fn recognise(&self, answer: &EngineAnswer) -> Option<Diagnosis> {
    let lower = answer.body.to_lowercase();

    ["anomaly-modal", "if this error persists", "confirm this search was made by a human"]
      .iter()
      .any(|words| lower.contains(words))
      .then(|| Diagnosis {
        cause: Cause::ClientShape,
        evidence: format!("HTTP {}, DuckDuckGo's anomaly page", answer.status),
      })
  }
}
