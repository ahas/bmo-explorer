//! `bmo-explorer`, the unit command (docs/api.md, 「The unit command」): `mcp` serves the MCP server on standard
//! input and output, `openapi` prints the contract document and `relations` declares the rights the unit asks. It prints what it did on standard output and
//! why it refused on standard error, and ends 0 where it did what was asked, 1 where it refused, and 2 where its
//! words do not read.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use bmo_app_declare::answer_relations;
use bmo_explorer::client::Explorer;
use bmo_explorer::mcp::ExplorerServer;
use bmo_explorer::openapi::openapi_json;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
  name = "bmo-explorer",
  version = bmo_explorer::VERSION,
  about = "Web reading: the MCP server, the contract document and the rights the unit asks"
)]
struct Cli {
  #[command(subcommand)]
  verb: Verb,
}

#[derive(Subcommand)]
enum Verb {
  /// Serve the MCP server on standard input and output until the harness closes it.
  Mcp {
    /// The data root the store stands under; `BMO_DATA_DIR` where none is named.
    #[arg(long, env = "BMO_DATA_DIR")]
    data_root: PathBuf,
  },
  /// Print the OpenAPI document, as docs/openapi.json holds it.
  Openapi,
  /// Declare the rights of `relations.toml`, in the working directory, under explorer's key.
  Relations,
}

fn main() -> ExitCode {
  let cli = match Cli::try_parse() {
    Ok(cli) => cli,
    Err(why) => {
      let _ = why.print();

      return ExitCode::from(if why.use_stderr() { 2 } else { 0 });
    }
  };
  let done = match cli.verb {
    Verb::Mcp { data_root } => mcp(data_root),
    Verb::Openapi => {
      print!("{}", openapi_json());
      Ok(())
    }
    Verb::Relations => return answer_relations("explorer", Path::new("relations.toml")),
  };

  match done {
    Ok(()) => ExitCode::SUCCESS,
    Err(why) => {
      eprintln!("bmo-explorer: {why}");
      ExitCode::from(1)
    }
  }
}

/// The MCP server, run until its harness closes standard input, its web reading ended after it.
fn mcp(data_root: PathBuf) -> Result<(), String> {
  let runtime = tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .build()
    .map_err(|why| format!("the runtime did not start: {why}"))?;

  runtime.block_on(async move {
    let client = Arc::new(Explorer::open(&data_root));
    let running = rmcp::ServiceExt::serve(ExplorerServer::new(client.clone()), rmcp::transport::stdio())
      .await
      .map_err(|why| format!("the MCP session did not start: {why}"))?;
    let ended = running.waiting().await;

    // A browser the reading started ends with the session rather than outliving it.
    client.close().await;
    ended.map(|_| ()).map_err(|why| format!("the MCP session ended in a failure: {why}"))
  })
}
