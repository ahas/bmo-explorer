use super::with_query;
use crate::web::search::engine::{
  Cause, Diagnosis, Engine, EngineAnswer, EngineHit, EngineQuery, attribute_of, collect_items, hits_of,
  text_of,
};

/// Naver's own search: its web documents and its news tab, read off the result markup Naver writes into the
/// page.
pub struct Naver {
  news: bool,
}

pub const NAVER: Naver = Naver { news: false };
pub const NAVER_NEWS: Naver = Naver { news: true };

const NAVER_SEARCH: &str = "https://search.naver.com/search.naver";

// Naver's own check for automated searching, which it answers with a page of no results.
const NAVER_CHECK: [&str; 4] =
  ["보안 확인을 완료해 주세요", "자동입력 방지", "비정상적인 검색", "비정상적인 접근"];

/// A web document is a card of its own; its title is the headline text, its address the first link out of
/// Naver that is not Naver's own save-for-later.
pub fn parse_naver_web(body: &str) -> Vec<EngineHit> {
  hits_of(
    &collect_items(
      body,
      "div.fds-web-normal-doc-root",
      &[
        ("title", text_of(".sds-comps-text-type-headline1")),
        ("url", attribute_of("a[href^=\"http\"]:not([href*=\"keep.naver.com\"])", "href")),
        ("snippet", text_of(".sds-comps-text-type-body1")),
      ],
    ),
    NAVER_SEARCH,
    false,
  )
}

/// A news article's card carries the paper's own link first; the article is the link that holds the headline.
pub fn parse_naver_news(body: &str) -> Vec<EngineHit> {
  hits_of(
    &collect_items(
      body,
      "div.sds-comps-base-layout.sds-comps-full-layout",
      &[
        ("title", text_of(".sds-comps-text-type-headline1")),
        ("url", attribute_of("a[nocr=\"1\"][href]:not([data-heatmap-target=\".prof\"])", "href")),
        ("snippet", text_of(".sds-comps-text-type-body1")),
      ],
    ),
    NAVER_SEARCH,
    true,
  )
}

impl Engine for Naver {
  fn name(&self) -> &'static str {
    if self.news { "naver news" } else { "naver" }
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(
      NAVER_SEARCH,
      &[("where", if self.news { "news" } else { "web" }), ("query", query.query)],
    )
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    Ok(if self.news { parse_naver_news(body) } else { parse_naver_web(body) })
  }

  // Naver's 접속 제한 page lists every cause it might have, whichever one it met. Measured from this machine
  // it answers every direct client at any pace and from every address of this network, which rules out the
  // rate, and Naver's book pages are then served to a real browser; so it is read as the client's shape.
  fn recognise(&self, answer: &EngineAnswer) -> Option<Diagnosis> {
    if answer.body.contains("접속이 일시적으로 제한") {
      return Some(Diagnosis {
        cause: Cause::ClientShape,
        evidence: format!("HTTP {}, Naver's \"접속이 일시적으로 제한\" page", answer.status),
      });
    }

    let check = NAVER_CHECK.iter().find(|words| answer.body.contains(*words))?;

    if answer.status >= 300 || self.parse(&answer.body).is_ok_and(|hits| !hits.is_empty()) {
      return None;
    }

    Some(Diagnosis {
      cause: Cause::ClientShape,
      evidence: format!("HTTP {}, Naver's automated-search check \"{check}\"", answer.status),
    })
  }

  fn warm_up(&self) -> Option<&'static str> {
    Some("https://www.naver.com/")
  }
}
