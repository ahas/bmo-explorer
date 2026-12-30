//! `web_search`, the web namespace's search (docs/web-access.md): the search engines asked directly, through
//! the record's web helper, which holds the refusals the run has met.

use crate::tool::{Answer, NonEmpty, Served, Session, Tool};
use crate::web_helper::asked::{WebAsked, ask};
use schemars::JsonSchema;
use serde::Deserialize;

/// Every entry the executable answers, as its manifest declares them.
pub const TOOLS: &[&dyn Served] = &[&WebSearch];

/// Which engines a search asks.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Category {
  General,
  News,
  Images,
  It,
}

impl Category {
  fn name(self) -> &'static str {
    match self {
      Self::General => "general",
      Self::News => "news",
      Self::Images => "images",
      Self::It => "it",
    }
  }
}

#[derive(Deserialize, JsonSchema)]
pub struct SearchInput {
  /// The search query.
  query: NonEmpty,
  /// How many hits to return (default 10).
  #[schemars(range(min = 1, max = 30))]
  count: Option<u32>,
  /// The results' language as a BCP 47 tag ("de", "pt-BR"); give it where known, else it is read from the query.
  language: Option<String>,
  /// Which engines to ask: general web, news, images or IT; omit for "general".
  category: Option<Category>,
}

pub struct WebSearch;

impl Tool for WebSearch {
  const NAME: &'static str = "web_search";
  const NAMESPACE: &'static str = "web";

  type Input = SearchInput;

  async fn call(&self, session: &Session, input: SearchInput) -> Answer {
    let asked = WebAsked::Search {
      query: input.query.to_string(),
      count: input.count.map(|count| count as usize),
      language: input.language,
      category: input.category.map(|category| category.name().to_owned()),
    };

    ask(session, &asked).await
  }
}
