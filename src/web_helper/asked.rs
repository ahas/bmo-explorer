//! What a record's web tools ask its web helper (the tool host's docs/mcp-host.md, 「What a record's tools keep」):
//! one JSON object on one line of the helper's socket, answered on one line. The core tools' requests, a
//! research branch's among them, are answered with the tool result, a placed site tool's roads with what the
//! road gave or the failure it met, and the research guard round a site tool's call with its verdict. The tools
//! ask through this client, and the helper, `tools/_shared/web/`, answers out of the record's one web reading.

use std::collections::BTreeMap;

use crate::forms::WebResult;
use crate::tool::protocol::{Sockets, ask_line};
use crate::tool::{Answer, Session};
use serde::{Deserialize, Serialize};
use url::Url;

/// The name the tools' manifests give the helper among their shared helpers.
pub const HELPER: &str = "web";

/// One request of the record's web reading.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WebAsked {
  /// The search engines asked, for `count` hits held to the search's bounds.
  Search {
    query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    category: Option<String>,
  },
  /// One page read and sliced as `web_fetch` reads it.
  Fetch {
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offset: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_chars: Option<usize>,
    #[serde(default)]
    raw: bool,
  },
  /// One page read on the forcing road: the browser from the start, a challenge met worked as a bounded loop of
  /// rounds, the loop's account named in the answer (docs/web-access.md, 「When the browser meets a
  /// challenge」).
  Captcha {
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offset: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_chars: Option<usize>,
  },
  /// One picture by the address of its image file, answered as a picture.
  Picture { image: String },
  /// One research branch over the angle, answered once it has ended with its notes, or with the refusal.
  Branch { angle: String },
  /// A site tool's `page` road, answered with the road's result.
  Page {
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    request: Option<PageRequest>,
  },
  /// A site tool's `rendered` road, answered with the road's result.
  Rendered {
    url: String,
    #[serde(default)]
    fresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arrival: Option<Arrival>,
  },
  /// A site tool's `engine` road, answered with the road's result.
  Engine { query: String, count: usize },
  /// A site tool's `document` road, answered with the road's result.
  Document { url: String, slice: Slice },
  /// A site tool's `head` road, answered with the road's result.
  Head { url: String },
  /// Whether a site tool's call may read at all, answered with the refusal's text or null: for a tool reading
  /// through the engines, searching stopped; for any other, the page budget spent.
  Opening { engine: bool },
  /// How a site tool's call came out, answered with the tool result: an engine tool's answer counted as a
  /// search, and a failure answered as the reading answers a failed page.
  Ended {
    engine: bool,
    outcome: WebResult<String>,
  },
}

/// What the record's web helper answers to this, or why it could not be asked.
pub async fn ask(session: &Session, asked: &WebAsked) -> Answer {
  let sockets = Sockets::of(session);

  match sockets.helper(HELPER) {
    Ok(socket) => ask_line(socket, asked).await.unwrap_or_else(Answer::failure),
    Err(why) => Answer::failure(why),
  }
}

/// A page as the real browser rendered it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
  pub url: String,
  pub status: u16,
  pub html: String,
  pub text: String,
}

/// What a server answered about one address asked for without its body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageHead {
  pub url: String,
  pub status: u16,
  /// Its headers by their lower-cased names.
  pub headers: BTreeMap<String, String>,
}

/// A read of a page other than a plain one: a body the site's own page posts there, and headers laid over a
/// browser's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequest {
  pub body: Option<String>,
  pub headers: Vec<(String, String)>,
}

/// A slice of a page read the way `web_fetch` reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slice {
  pub offset: Option<usize>,
  pub max_chars: Option<usize>,
  /// A PDF read in its layout, keeping a table's rows apart.
  pub layout: bool,
}

/// When a page opened in the real browser has arrived, for a site whose own browser check moves on to the page by
/// itself: a page stands on the check while its address's path or its title begins as the check's does, and an
/// untitled page has not arrived where `titled` says so, unless its address carries one of `untitled_at`'s query
/// pairs. It is data rather than a test, since a placed tool hands it to the record's web helper on its socket.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrival {
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub check_paths: Vec<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub check_titles: Vec<String>,
  #[serde(default)]
  pub titled: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub untitled_at: Vec<(String, String)>,
}

impl Arrival {
  /// Whether the browser standing at `url` under `title` stands on the page rather than on the site's check.
  pub fn arrived(&self, url: &str, title: &str) -> bool {
    let address = Url::parse(url).ok();

    if address
      .as_ref()
      .is_some_and(|address| self.check_paths.iter().any(|path| address.path().starts_with(path.as_str())))
      || self.check_titles.iter().any(|check| title.starts_with(check.as_str()))
    {
      return false;
    }

    !self.titled
      || !title.is_empty()
      || address.is_some_and(|address| {
        address.query_pairs().any(|(key, value)| {
          self
            .untitled_at
            .iter()
            .any(|(named, valued)| key == named.as_str() && value == valued.as_str())
        })
      })
  }
}
