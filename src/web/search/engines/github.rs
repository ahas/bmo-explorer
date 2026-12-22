use super::{joined, json, with_query};
use crate::web::search::engine::{Engine, EngineHit, EngineQuery, kept_hits, string, text};

/// GitHub's repository search API, ranked by stars.
pub struct GitHub;

pub fn parse_github_repositories(body: &str) -> Result<Vec<EngineHit>, String> {
  json(body).map(|payload| github_repository_hits(&payload))
}

fn github_repository_hits(payload: &serde_json::Value) -> Vec<EngineHit> {
  let Some(items) = payload["items"].as_array() else {
    return Vec::new();
  };

  kept_hits(
    items
      .iter()
      .filter(|item| item.is_object())
      .map(|item| EngineHit {
        title: text(&item["full_name"]),
        url: string(&item["html_url"]),
        snippet: joined(
          &[
            text(&item["description"]),
            item["stargazers_count"].as_u64().map_or_else(String::new, |stars| format!("★ {stars}")),
            text(&item["language"]),
            item["updated_at"].as_str().map_or_else(String::new, |at| {
              format!("updated {}", at.chars().take(10).collect::<String>())
            }),
          ],
          " · ",
        ),
      })
      .collect(),
  )
}

impl Engine for GitHub {
  fn name(&self) -> &'static str {
    "github"
  }

  fn request(&self, query: &EngineQuery<'_>) -> String {
    with_query(
      "https://api.github.com/search/repositories",
      &[("sort", "stars"), ("order", "desc"), ("q", query.query)],
    )
  }

  fn parse(&self, body: &str) -> Result<Vec<EngineHit>, String> {
    parse_github_repositories(body)
  }
}
