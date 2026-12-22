//! What a tool is to its executable, and the one shape every tool is called through.

use std::future::Future;
use std::pin::Pin;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::tool::answer::{Answer, CallError};
use crate::tool::session::Session;

/// A tool, as its author writes it.
pub trait Tool: Send + Sync + 'static {
  /// The name the CLI calls it by within its namespace.
  const NAME: &'static str;
  /// The namespace it is shown under, as its manifest declares it.
  const NAMESPACE: &'static str;

  /// Its arguments, whose JSON schema is the tool's input schema.
  type Input: DeserializeOwned + JsonSchema + Send;

  /// The schema of the object it answers with beside its text, where it answers one.
  fn output_schema() -> Option<Value> {
    None
  }

  fn call(&self, session: &Session, input: Self::Input) -> impl Future<Output = Answer> + Send;
}

/// The future a served call is.
pub type Call<'a> = Pin<Box<dyn Future<Output = Result<Answer, CallError>> + Send + 'a>>;

/// A tool as it is served, whatever its input type: every [`Tool`] is one.
pub trait Served: Send + Sync {
  fn name(&self) -> &'static str;
  fn namespace(&self) -> &'static str;
  /// The JSON schema of its arguments.
  fn input_schema(&self) -> Value;
  fn output_schema(&self) -> Option<Value>;
  /// The call, with its arguments as the protocol handed them; absent arguments are an empty object.
  fn call<'a>(&'a self, session: &'a Session, arguments: Value) -> Call<'a>;
}

impl<T: Tool> Served for T {
  fn name(&self) -> &'static str {
    T::NAME
  }

  fn namespace(&self) -> &'static str {
    T::NAMESPACE
  }

  fn output_schema(&self) -> Option<Value> {
    T::output_schema()
  }

  fn input_schema(&self) -> Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(T::Input)).unwrap_or(Value::Null);

    // The protocol wants the object's schema alone; the draft it was written to and the Rust type's
    // own name say nothing a caller reads.
    if let Value::Object(fields) = &mut schema {
      fields.remove("$schema");
      fields.remove("title");
    }

    schema
  }

  fn call<'a>(&'a self, session: &'a Session, arguments: Value) -> Call<'a> {
    let arguments = if arguments.is_null() { Value::Object(Default::default()) } else { arguments };

    Box::pin(async move {
      let input = serde_json::from_value::<T::Input>(arguments)
        .map_err(|why| CallError::InvalidArguments(format!("{}: {why}", T::NAME)))?;

      Ok(Tool::call(self, session, input).await)
    })
  }
}
