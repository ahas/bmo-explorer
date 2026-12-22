//! Every search engine the web layer asks, each its own module answering for itself (docs/web-access.md, 「Rosters」):
//! how it is asked, how its answer is read, and its own block pages where it has them.

mod bing_news;
mod daum;
mod duckduckgo;
mod github;
mod naver;
mod openverse;
mod stack_overflow;
mod unsplash;
mod wikimedia_commons;
mod yandex;
mod zapmeta;

pub use bing_news::*;
pub use daum::*;
pub use duckduckgo::*;
pub use github::*;
pub use naver::*;
pub use openverse::*;
pub use stack_overflow::*;
pub use unsplash::*;
pub use wikimedia_commons::*;
pub use yandex::*;
pub use zapmeta::*;

use url::Url;

use super::engine::string_where;

fn with_query(base: &str, pairs: &[(&str, &str)]) -> String {
  let mut url = Url::parse(base).expect("a fixed address");

  url.query_pairs_mut().extend_pairs(pairs);
  url.to_string()
}

// An API's answer as JSON, or why it is none: such an answer is a failure, never an empty list.
fn json(body: &str) -> Result<serde_json::Value, String> {
  serde_json::from_str(body).map_err(|why| format!("the answer does not read as JSON: {why}"))
}

fn joined(parts: &[String], by: &str) -> String {
  parts.iter().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(by)
}

// A JSON value's address, where it is an http or https one.
fn web_where(value: &serde_json::Value) -> Option<String> {
  string_where(value).filter(|address| address.starts_with("http://") || address.starts_with("https://"))
}
