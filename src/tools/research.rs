//! `research`, the web namespace's research branch (docs/api.md, 「The research branch」): one branch opened
//! by the record's web helper, which holds the run's allowance and its close and ends the branches still running
//! as the record ends.

use crate::tool::{Answer, NonEmpty, Served, Session, Tool};
use crate::web_helper::asked::{WebAsked, ask};
use schemars::JsonSchema;
use serde::Deserialize;

/// Every entry the executable answers, as its manifest declares them.
pub const TOOLS: &[&dyn Served] = &[&Research];

#[derive(Deserialize, JsonSchema)]
pub struct BranchInput {
  /// The whole angle this branch researches, written in English and self-contained: what to find out and what a
  /// finished answer to it is. An angle in another language is put into English through the platform's translator
  /// before the branch reads it.
  angle: NonEmpty,
}

pub struct Research;

impl Tool for Research {
  const NAME: &'static str = "research";
  const NAMESPACE: &'static str = "web";

  type Input = BranchInput;

  async fn call(&self, session: &Session, input: BranchInput) -> Answer {
    let asked = WebAsked::Branch {
      angle: input.angle.to_string(),
    };

    ask(session, &asked).await
  }
}
