//! What the host and a placed tool say to each other (the tool host's docs/mcp-host.md, 「A call」): what a
//! call's process is handed on standard input, and what is asked and answered on a call-back socket. A Rust
//! tool's `main` answers its call with [`answer_standard_io`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::tool::answer::{Answer, CallError};
use crate::tool::served::Served;
use crate::tool::session::Session;

/// The protocol version this side speaks, as each manifest declares it.
pub const PROTOCOL: u32 = 1;

/// What a placed executable is asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Asked {
  /// One entry called with its arguments, answered with the protocol's tool result.
  Call { entry: String, arguments: Value },
  /// A shared helper started for a record, which listens on the socket it is handed.
  Helper { socket: PathBuf },
}

/// Everything a placed executable is handed: what it is asked, under which record, and the sockets it
/// reaches the host and its shared helpers by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Handed {
  pub protocol: u32,
  #[serde(flatten)]
  pub asked: Asked,
  pub session: Session,
  /// The call's own socket back into the host; none for a helper.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub callback: Option<PathBuf>,
  /// Each shared helper's socket, by the helper's name.
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub shared: BTreeMap<String, PathBuf>,
}

/// What a tool asks on its call-back socket, one JSON object on one line, answered the same way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallBack {
  /// An entry called under the same record, by its full name; answered with its tool result.
  Call {
    entry: String,
    #[serde(default)]
    arguments: Value,
  },
  /// Which entry the record holds claims this address, answered `{"entry": …, "arguments": …}` or
  /// `{"entry": null}`.
  Claim { address: String },
}

/// The sockets a call was handed: its call-back socket into the host and each shared helper's, carried with
/// the call's record so the tool it calls reaches them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sockets {
  pub callback: Option<PathBuf>,
  pub shared: BTreeMap<String, PathBuf>,
}

impl Sockets {
  /// One thing asked on the call's call-back socket, answered as the host answers it.
  pub async fn call_back(&self, asked: &CallBack) -> Result<Value, String> {
    let socket = self.callback.as_deref().ok_or("this call was handed no call-back socket")?;

    ask_line(socket, asked).await
  }

  /// The socket of the shared helper of this name.
  pub fn helper(&self, name: &str) -> Result<&Path, String> {
    self
      .shared
      .get(name)
      .map(PathBuf::as_path)
      .ok_or_else(|| format!("this call was handed no socket of the shared helper `{name}`"))
  }
}

/// One JSON object asked on one line of a socket, and the one line it is answered with read as `R`: how a call
/// asks its call-back socket and its shared helpers.
pub async fn ask_line<R: DeserializeOwned>(socket: &Path, asked: &impl Serialize) -> Result<R, String> {
  let at = socket.display();
  let stream = UnixStream::connect(socket)
    .await
    .map_err(|why| format!("{at} could not be reached: {why}"))?;
  let (reading, mut writing) = stream.into_split();
  let mut line =
    serde_json::to_string(asked).map_err(|why| format!("what was asked could not be written: {why}"))?;

  line.push('\n');
  writing
    .write_all(line.as_bytes())
    .await
    .map_err(|why| format!("{at} could not be asked: {why}"))?;

  let mut answer = String::new();

  BufReader::new(reading)
    .read_line(&mut answer)
    .await
    .map_err(|why| format!("{at} could not be read: {why}"))?;

  if answer.trim().is_empty() {
    return Err(format!("{at} answered nothing"));
  }

  serde_json::from_str(&answer).map_err(|why| format!("the answer of {at} does not read: {why}"))
}

/// One call answered by the Rust tools of an executable: what `handed` asks, called on the tool of that
/// full name under its record with the sockets it was handed, and the answer the executable writes on
/// standard output.
pub async fn answer_call(tools: &[&dyn Served], handed: Handed) -> Result<Answer, CallError> {
  let Handed {
    asked,
    mut session,
    callback,
    shared,
    ..
  } = handed;
  let Asked::Call { entry, arguments } = asked else {
    return Ok(Answer::failure("this executable answers calls alone"));
  };
  let Some(tool) = tools.iter().find(|tool| format!("{}/{}", tool.namespace(), tool.name()) == entry)
  else {
    return Ok(Answer::failure(format!("this executable holds no entry {entry}")));
  };

  session.sockets = Sockets { callback, shared };
  tool.call(&session, arguments).await
}

/// One call read from `input` and answered on `output` by the Rust tools of an executable: arguments that do
/// not fit their tool are answered as a failed call, and a call that does not read is refused with why.
pub async fn answer_read(
  tools: &[&dyn Served],
  input: impl std::io::Read,
  output: impl std::io::Write,
) -> Result<(), String> {
  let handed: Handed =
    serde_json::from_reader(input).map_err(|why| format!("the call does not read: {why}"))?;
  let said = answer_call(tools, handed).await.unwrap_or_else(Answer::failure);

  serde_json::to_writer(output, &said).map_err(|why| format!("the answer could not be written: {why}"))
}

/// A placed Rust tool's whole `main`: its call read off standard input and answered on standard output, a
/// call that does not read said on standard error and ended unclean, which the host takes as a failed call.
pub async fn answer_standard_io(tools: &[&dyn Served]) -> std::process::ExitCode {
  match answer_read(tools, std::io::stdin().lock(), std::io::stdout().lock()).await {
    Ok(()) => std::process::ExitCode::SUCCESS,
    Err(why) => {
      eprintln!("{why}");
      std::process::ExitCode::FAILURE
    }
  }
}
