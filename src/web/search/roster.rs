//! Every search engine the web layer asks, as one roster, and how long an engine rests after a refusal
//! (docs/web-access.md, 「Rosters」 and 「Resting an engine」), as `roster.toml` beside this module holds them.

use std::sync::LazyLock;

use serde::Deserialize;

use crate::web::search::language::Declaration;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
  pub name: String,
  pub category: String,
  pub languages: Vec<Declaration>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rests {
  pub failure_ms: i64,
  pub network_ms: i64,
  pub refusal_ms: i64,
}

/// One of the rests `Rests` holds, by the name a cooldown line gives it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Rest {
  Failure,
  Network,
  Refusal,
}

/// One line of the rest lengths as a reader is shown them, naming the rest it takes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cooldown {
  pub reason: String,
  pub rest: Rest,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roster {
  pub engine: Vec<Engine>,
  pub rests: Rests,
  pub cooldown: Vec<Cooldown>,
}

impl Rests {
  /// The length of a rest a cooldown line names.
  pub fn of(&self, rest: Rest) -> i64 {
    match rest {
      Rest::Failure => self.failure_ms,
      Rest::Network => self.network_ms,
      Rest::Refusal => self.refusal_ms,
    }
  }
}

/// The roster as it is built into this repository.
pub static ROSTER: LazyLock<Roster> =
  LazyLock::new(|| toml::from_str(include_str!("roster.toml")).expect("roster.toml reads as the roster"));
