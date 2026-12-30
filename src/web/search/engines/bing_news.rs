use super::with_query;
use crate::web::search::engine::{Engine, EngineHit, EngineQuery, kept_hits};
use crate::web::search::language::Language;
use crate::web::text::squeeze;
use url::Url;

/// Bing News as its RSS feed. Bing's web search answers this network with the query's leading term alone;
/// its news feed answers the query it was asked.
pub struct BingNews;

const BING_FEED: &str = "https://www.bing.com/news/search";

// A field of an item as text. A field may carry markup of its own, escaped or in a CDATA block, and what it
// says is the text of that markup, each piece the markup sets apart standing apart by a space.
fn feed_field(item: roxmltree::Node<'_, '_>, name: &str) -> String {
  let markup: String = item
    .children()
    .find(|child| child.is_element() && child.tag_name().name() == name)
    .map(|found| {
      found
        .descendants()
        .filter(|node| node.is_text())
        .filter_map(|node| node.text())
        .collect()
    })
    .unwrap_or_default();
  let fragment = scraper::Html::parse_fragment(&markup);

  squeeze(&fragment.root_element().text().collect::<Vec<_>>().join(" "))
}

// An item's link goes through Bing's click counter, which carries the article's address in `url`.
fn bing_article(link: &str) -> String {
  match Url::parse(link) {
    Ok(url) => url
      .query_pairs()
      .find(|(name, _)| name == "url")
      .map_or_else(|| link.to_owned(), |(_, value)| value.into_owned()),
    Err(_) => String::new(),
  }
}

pub fn parse_bing_news_rss(body: &str) -> Vec<EngineHit> {
  let Ok(feed) = roxmltree::Document::parse_with_options(
    body,
    roxmltree::ParsingOptions {
      allow_dtd: true,
      ..Default::default()
    },
  ) else {
    return Vec::new();
  };
  let hits = feed
    .descendants()
    .filter(|node| node.is_element() && node.tag_name().name() == "item")
    .map(|item| {
      let source = feed_field(item, "Source");
      let published = feed_field(item, "pubDate");
      let byline = [source, published]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
      let snippet = [feed_field(item, "description"), byline]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" — ");

      EngineHit {
        title: feed_field(item, "title"),
        url: bing_article(&feed_field(item, "link")),
        snippet,
      }
    })
    .collect();

  kept_hits(hits)
}

impl Engine for BingNews {
  fn name(&self) -> &'static str {
    "bing news"
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    let mut pairs = vec![("q", query.query), ("format", "rss")];

    // The language alone: a market (`mkt`, `cc`) narrows the feed in many languages and answers no feed for
    // some regions.
    if let Some(language) = query.language.map(Language::language) {
      pairs.push(("setlang", language));
    }

    with_query(BING_FEED, &pairs)
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    Ok(parse_bing_news_rss(body))
  }
}
