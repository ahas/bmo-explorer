use super::{joined, json, with_query};
use crate::web::search::engine::{Engine, EngineHit, EngineQuery, kept_hits, string, text};

/// Stack Overflow through the Stack Exchange API, ranked by relevance.
pub struct StackOverflow;

pub fn parse_stack_exchange(body: &str) -> Result<Vec<EngineHit>, String> {
  json(body).map(|payload| stack_exchange_hits(&payload))
}

fn stack_exchange_hits(payload: &serde_json::Value) -> Vec<EngineHit> {
  let Some(items) = payload["items"].as_array() else {
    return Vec::new();
  };

  kept_hits(
    items
      .iter()
      .filter(|item| item.is_object())
      .map(|item| EngineHit {
        title: text(&item["title"]),
        url: string(&item["link"]),
        snippet: joined(
          &[
            item["tags"].as_array().map_or_else(String::new, |tags| {
              format!(
                "[{}]",
                tags.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>().join(", ")
              )
            }),
            if item["is_answered"].as_bool() == Some(true) {
              "answered".into()
            } else {
              "unanswered".into()
            },
            item["score"].as_i64().map_or_else(String::new, |score| format!("score {score}")),
            item["answer_count"]
              .as_i64()
              .map_or_else(String::new, |count| format!("{count} answers")),
          ],
          " · ",
        ),
      })
      .collect(),
  )
}

impl Engine for StackOverflow {
  fn name(&self) -> &'static str {
    "stackoverflow"
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    let size = query.count.min(30).to_string();

    with_query(
      "https://api.stackexchange.com/2.3/search/advanced",
      &[
        ("order", "desc"),
        ("sort", "relevance"),
        ("q", query.query),
        ("site", "stackoverflow"),
        ("pagesize", &size),
      ],
    )
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    parse_stack_exchange(body)
  }
}
