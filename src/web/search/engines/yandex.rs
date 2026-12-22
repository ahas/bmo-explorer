use super::with_query;
use crate::web::search::engine::{
  Cause, Diagnosis, Engine, EngineAnswer, EngineHit, EngineQuery, attribute_of, collect_items, hits_of,
  text_of,
};

/// Yandex's site-search page. Its ordinary search page sends this machine to a CAPTCHA; the site-search page
/// answers the whole web with plain markup.
pub struct Yandex;

const YANDEX_SITE: &str = "https://yandex.com/search/site/";

pub fn parse_yandex_site(body: &str) -> Vec<EngineHit> {
  hits_of(
    &collect_items(
      body,
      "li.b-serp-item",
      &[
        ("title", text_of("h3.b-serp-item__title")),
        ("url", attribute_of("a.b-serp-item__title-link", "href")),
        ("snippet", text_of(".b-serp-item__text")),
      ],
    ),
    YANDEX_SITE,
    false,
  )
}

impl Engine for Yandex {
  fn name(&self) -> &'static str {
    "yandex"
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    let language = query
      .language
      .and_then(|language| language.split('-').next())
      .unwrap_or("")
      .to_lowercase();
    let mut pairs = vec![
      ("tmpl_version", "releases"),
      ("text", query.query),
      ("web", "1"),
      ("frame", "1"),
      ("searchid", "3131712"),
    ];

    if language.len() == 2 && language.chars().all(|c| c.is_ascii_lowercase()) {
      pairs.push(("lang", language.as_str()));
      return with_query(YANDEX_SITE, &pairs);
    }

    with_query(YANDEX_SITE, &pairs)
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    Ok(parse_yandex_site(body))
  }

  // Yandex's CAPTCHA is a page of its own that the request is sent to.
  fn recognise(&self, answer: &EngineAnswer) -> Option<Diagnosis> {
    let lower = answer.url.to_lowercase();

    (lower.contains("showcaptcha") || lower.contains("checkcaptcha")).then(|| Diagnosis {
      cause: Cause::ClientShape,
      evidence: format!(
        "HTTP {}, sent to Yandex's CAPTCHA at {}",
        answer.status,
        answer.url.split('?').next().unwrap_or("")
      ),
    })
  }
}
