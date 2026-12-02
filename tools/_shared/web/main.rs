//! The web helper's executable: started by the tool host for one record, handed its start on standard input,
//! and serving the record's web tools on the socket it names until it is asked to end (the tool host's
//! docs/mcp-host.md, 「Shared helpers」).

use std::process::ExitCode;

use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() -> ExitCode {
  let mut terminated = match signal(SignalKind::terminate()) {
    Ok(terminated) => terminated,
    Err(why) => {
      eprintln!("web helper: SIGTERM could not be awaited: {why}");
      return ExitCode::FAILURE;
    }
  };
  let ending = async move {
    terminated.recv().await;
  };

  match bmo_explorer::web_helper::serve::start(std::io::stdin().lock(), ending).await {
    Ok(()) => ExitCode::SUCCESS,
    Err(why) => {
      eprintln!("web helper: {why}");
      ExitCode::FAILURE
    }
  }
}
