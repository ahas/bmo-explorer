//! Input shapes more than one tool asks for.

use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;

/// A string with something in it. An empty one is refused as malformed before the tool runs, and
/// the schema says so.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct NonEmpty(String);

impl TryFrom<String> for NonEmpty {
  type Error = &'static str;

  fn try_from(value: String) -> Result<Self, Self::Error> {
    if value.is_empty() { Err("must not be empty") } else { Ok(Self(value)) }
  }
}

impl Deref for NonEmpty {
  type Target = str;

  fn deref(&self) -> &str {
    &self.0
  }
}

impl fmt::Display for NonEmpty {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(&self.0)
  }
}

impl JsonSchema for NonEmpty {
  fn inline_schema() -> bool {
    true
  }

  fn schema_name() -> Cow<'static, str> {
    "NonEmpty".into()
  }

  fn json_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": "string", "minLength": 1 })
  }
}
