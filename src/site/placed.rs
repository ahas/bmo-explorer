//! A site tool served as a placed entry (docs/site-contract.md, 「Where a tool lives」): its calls reach the site
//! through the record's web helper, under the research guard the helper keeps, and its claims are answered from
//! the trait. What the host reads of it without running it — its listing line, its catalogue item and the hosts
//! it claims — stands in its manifest, held to the trait here.

use crate::tool::manifest::Manifest;
use crate::tool::{Answer, Hints, Served, Session, Tool};
use serde_json::Value;
use url::Url;

use crate::site::contract::SiteTool;
use crate::site::helper::HelperReach;

/// Every site tool changes nothing on this machine and says so: Claude Code sends the calls of an MCP tool side
/// by side only when the tool is marked read-only, and one at a time otherwise, which would run a turn's
/// readings of its sites in series.
pub const REACHING: Hints = Hints {
  read_only: true,
  destructive: false,
  idempotent: None,
  open_world: true,
};

/// A site tool as its placed executable serves it.
pub struct Placed<T>(pub T);

impl<T: SiteTool> Tool for Placed<T> {
  const NAME: &'static str = T::NAME;
  const NAMESPACE: &'static str = "web";
  const TITLE: Option<&'static str> = Some(T::TITLE);
  const DESCRIPTION: &'static str = T::DESCRIPTION;
  const HINTS: Hints = REACHING;
  // The site tools are the searcher's alone (the tool host's docs/toolbook.md, 「Each line's toolbook」).
  const CAPABILITIES: &'static [&'static str] = &["web.sites"];

  type Input = T::Input;

  fn claim(address: &str) -> Option<Value> {
    T::claim(&Url::parse(address).ok()?)
  }

  async fn call(&self, session: &Session, input: T::Input) -> Answer {
    let reach = HelperReach::of(session);

    match reach.opening(T::ENGINE).await {
      Ok(None) => {}
      Ok(Some(refused)) => return Answer::text(refused),
      Err(why) => return Answer::failure(why),
    }

    match self.0.run(input, &reach).await {
      Ok(text) if !T::ENGINE => Answer::text(text),
      outcome => reach.ended(T::ENGINE, outcome).await,
    }
  }
}

/// The sites a tool reads: the hosts its site line and its claimed forms name.
pub fn sites_read(site: &str, forms: Option<&str>) -> Vec<String> {
  crate::site::sites::sites_named_in(&format!("{site} {}", forms.unwrap_or("")))
}

/// The entry of a tool's own test crate that claims an address, with the arguments it reads the page with, asked
/// as the host asks: the entries its manifest says claim the address's host, in turn, the first that claims it
/// answering. The manifest is the one in the folder whose test runs, which Cargo names in `CARGO_MANIFEST_DIR`.
pub fn claiming(tools: &'static [&'static dyn Served], url: &Url) -> Option<(&'static dyn Served, Value)> {
  let dir =
    std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("a test run names its folder"));
  let folder = dir.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_owned();
  let manifest = Manifest::read(&dir, &folder).unwrap_or_else(|why| panic!("{}: {why}", dir.display()));

  manifest.entries.iter().filter(|entry| entry.claims(url.as_str())).find_map(|entry| {
    let tool = tools
      .iter()
      .find(|tool| format!("{}/{}", tool.namespace(), tool.name()) == entry.full_name())?;

    tool.claim(url.as_str()).map(|arguments| (*tool, arguments))
  })
}

/// Whether a site tool reads a site, for the list of pages no road read: it claims the address itself, or its
/// site line or claimed forms name the site.
pub fn reads<T: SiteTool>(site: &str, url: Option<&str>) -> bool {
  url.and_then(|url| Url::parse(url).ok()).is_some_and(|url| T::claim(&url).is_some())
    || sites_read(T::SITE, T::FORMS).iter().any(|named| named == site)
}
