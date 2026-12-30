//! The real browser a read falls back to (docs/web-access.md, 「Direct collection and the real browser」): Firefox
//! on a copy of the owner's own profile, and no other browser, where this machine has one, standard Chrome on a
//! fresh temporary profile everywhere else, each non-headless on a private display of its own, every request it
//! makes sent through a proxy that connects only to an address the caller's check has just passed, and every
//! request a page makes paused and checked the same way before the browser sends it. One navigation at a time,
//! each waited for until its page has loaded or the browser has gone; a browser no read has used for three
//! minutes ends and gives its machine place back.
//!
//! What the two browsers share — the queue, the idle end, the watch for a page's arrival and the snapshot of a
//! page that holds still — stands here; each product answers how it is started and how its page is driven.

pub mod challenge;
pub mod chrome;
pub mod copy;
pub mod ddddocr;
pub mod detached;
pub mod display;
pub mod firefox;
pub mod places;
pub mod profile;
pub mod proxy;
pub mod remote;
pub mod road;
pub mod track;

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::sync::OwnedMutexGuard;
use tokio::task::JoinHandle;

use crate::web::classify::{Fetched, classify};
use crate::web::clock::{self, Clock};
use crate::web::error::{Failure, WebError, WebResult};
use crate::web::page_language::PageLanguage;
use crate::web::vision::Vision;

pub use chrome::{launch_arguments, launch_environment};

/// A page as the browser rendered it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserDocument {
  pub url: String,
  pub status: u16,
  pub content_type: String,
  pub title: String,
  pub text: String,
  pub html: String,
  pub links: Vec<Link>,
  pub truncated: bool,
  /// What the read's reasoning loop at a met challenge came to (「When the browser meets a challenge」).
  pub challenge: ChallengeMark,
}

/// What a read that asks for the attempt (docs/web-access.md, 「When the browser meets a challenge」) did
/// about a challenge met in its page, carrying the loop's rounds and log wherever it goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChallengeMark {
  /// The read met no challenge, or did not ask for the attempt.
  #[default]
  NotAttempted,
  /// The loop ran and the retried read answered a page that is no longer a challenge.
  Cleared(challenge::Attempt),
  /// The loop ran and the retried read answered a challenge still standing.
  Remains(challenge::Attempt),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Link {
  pub text: String,
  pub url: String,
}

/// What a request the guard let through is met with: the address it passed at, and the road out its
/// connection is handed to. A refusal is answered with no `Passage` at all.
#[derive(Clone, Debug)]
pub struct Passage {
  /// The address that passed the check; none on a trusted road that checks nothing.
  pub address: Option<IpAddr>,
  /// The outbound road standing for this request, where the machine's operator set one; none where the
  /// connection goes out as the machine itself does.
  pub road: Option<Arc<road::Road>>,
}

impl Passage {
  /// A request that goes out the machine's own road.
  pub fn direct(address: Option<IpAddr>) -> Self {
    Self {
      address,
      road: None,
    }
  }
}

/// The check every request of the browser passes: where its host may be connected and by which road out, or a
/// refusal.
pub type UrlGuard =
  Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = WebResult<Passage>> + Send>> + Send + Sync>;

/// Whether the address a page stands at, with the document's title, is the page that was asked for, for a
/// site whose own browser check runs its script and moves on to the page by itself.
pub type Arrived = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// How one page is read, where its consumer knows more of its site than this layer does.
#[derive(Clone)]
pub struct FetchOptions {
  pub arrived: Option<Arrived>,
  /// Whether a challenge met in the page is worked as a bounded loop and the read retried
  /// (docs/web-access.md, 「When the browser meets a challenge」); false where the road does not ask.
  pub solve_challenge: bool,
  /// The host's turn in its pacing queue, taken before the retried read opens the address again — every
  /// top-level navigation waits, the retry included; none where the road holds no queue of its own.
  pub pace: Option<Pace>,
  /// Told as the read starts and stops standing in line for the browser; none where the caller does not ask.
  pub in_line: Option<InLine>,
  /// The clock the attempt's waits stand on; the machine's own where none is handed, a test's otherwise.
  pub clock: Arc<dyn Clock>,
  /// How many rounds and how many milliseconds one read's challenge loop may take; its default where none is
  /// named. A test names a small bound so it holds the loop to its word without waiting on the real clock.
  pub bounds: challenge::Bounds,
  /// The road that reads a stage off a screenshot when the loop needs a picture understood; none where the
  /// key file is not there, and the loop then acts only on what the page itself shows.
  pub vision: Option<Arc<dyn Vision>>,
}

impl Default for FetchOptions {
  fn default() -> Self {
    Self {
      arrived: None,
      solve_challenge: false,
      pace: None,
      in_line: None,
      clock: clock::system(),
      bounds: challenge::Bounds::default(),
      vision: None,
    }
  }
}

/// What reads a page in a real browser: the machine's browser, or a test's stand-in.
pub trait BrowserFetcher: Send + Sync {
  fn fetch(
    &self,
    url: String,
    options: FetchOptions,
  ) -> Pin<Box<dyn Future<Output = WebResult<BrowserDocument>> + Send + '_>>;
  fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

/// How long after its document's content has loaded a page is waited on for its load event before it is read
/// without it (docs/web-access.md, 「Lifetime and cleanup」).
pub const LOAD_AFTER_CONTENT_MS: u64 = 10_000;

/// Whether a navigation whose document's content loaded at `content_loaded_ms`, none where it has not yet, is
/// read without its load event at `now_ms`: once the content has stood loaded for `LOAD_AFTER_CONTENT_MS`. It says
/// when the page is read and never fails the read.
pub fn read_without_load(content_loaded_ms: Option<u64>, now_ms: u64) -> bool {
  content_loaded_ms.is_some_and(|loaded| now_ms.saturating_sub(loaded) >= LOAD_AFTER_CONTENT_MS)
}

/// Whether a dialog a page opened is accepted (docs/web-access.md, 「Lifetime and cleanup」), by the kind both
/// browsers' protocols name it with: a question before the page unloads is, so the read's navigation goes on;
/// an alert, a confirm and a prompt are dismissed, as a person closes one without agreeing to anything.
pub fn accepts_dialog(kind: &str) -> bool {
  kind == "beforeunload"
}

/// What a read waits for before a browser opens a page of a host: the host's turn in its pacing queue.
pub type Pace = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = WebResult<()>> + Send>> + Send + Sync>;

/// What a read says as it waits for what another may hold — the browser it reads in, or a machine place for
/// one: true as the wait begins, false once it is over.
pub type InLine = Arc<dyn Fn(bool) + Send + Sync>;

/// This machine's browser (docs/web-access.md, 「Which browser」): Firefox on a copy of the owner's profile, and
/// no other, where the machine has one; Chrome on a temporary profile otherwise. Each start asks pages in the
/// page language as it stands then.
pub fn on_this_machine(guard: UrlGuard, language: PageLanguage) -> Arc<dyn BrowserFetcher> {
  match firefox::Firefox::on_this_machine() {
    Some(firefox) => Arc::new(Browser::new(guard, Box::new(firefox.asking_in(language)))),
    None => Arc::new(Browser::new(guard, Box::new(chrome::Chrome::installed().asking_in(language)))),
  }
}

/// A future a product's browser answers with.
pub type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A browser product: how one browser of it is started under a guard.
pub trait Product: Send + Sync {
  /// The machine place one start is to hold, waited for however long every place stays taken; none where the
  /// product takes none.
  fn place(&self) -> Answer<'_, WebResult<Option<places::Place>>> {
    Box::pin(async { Ok(None) })
  }

  /// One browser started, holding `place` for as long as it lives.
  fn start<'a>(
    &'a self,
    guard: &'a UrlGuard,
    place: Option<places::Place>,
  ) -> Answer<'a, WebResult<Box<dyn Running>>>;
}

// The first free browser place of this machine, as a product that takes one answers it.
async fn machine_place() -> WebResult<places::Place> {
  let unavailable = |why: String| WebError::new(why, Failure::BrowserUnavailable);
  let paths = places::place_paths().map_err(unavailable)?;

  places::take_any(&paths)
    .await
    .map_err(|why| unavailable(format!("No browser place on this machine can be taken: {why}")))
}

/// One event of the pointer, at a point of the page's view in CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
  Move { x: f64, y: f64 },
  Down { x: f64, y: f64 },
  Up { x: f64, y: f64 },
}

/// A view point in whole pixels, the shape every product's input events carry.
pub(crate) fn whole(x: f64, y: f64) -> (u32, u32) {
  (x.round().max(0.0) as u32, y.round().max(0.0) as u32)
}

/// One browser as it runs, with everything started for it, driven one navigation at a time.
pub trait Running: Send + Sync {
  /// Whether its connection still stands.
  fn is_open(&self) -> bool;
  /// The page sent to `url` and waited for until its load has fired, the guard has refused a request that
  /// fails the page, the navigation has failed, or the browser has gone.
  fn open<'a>(&'a self, url: &'a str) -> Answer<'a, WebResult<()>>;
  /// An expression's value in the page, as plain JSON.
  fn evaluate<'a>(&'a self, expression: &'a str) -> Answer<'a, WebResult<Value>>;
  /// One trusted event of the pointer, through the browser's own input path — the walk between the events
  /// is the caller's, and human-like: this is what a widget of a challenge page accepts as a person's hand.
  fn gesture<'a>(&'a self, at: &'a Gesture) -> Answer<'a, WebResult<()>>;
  /// Words typed and, when asked, Enter pressed — through the browser's own key path, for a stage that
  /// answers through a field.
  fn keys<'a>(&'a self, text: &'a str, enter: bool) -> Answer<'a, WebResult<()>>;
  /// The page's view as one PNG, through the browser's own picture path.
  fn screenshot<'a>(&'a self) -> Answer<'a, WebResult<Vec<u8>>>;
  /// What the page's events have shown of the navigation under way.
  fn watch(&self) -> &PageWatch;
  /// Whether the page has come to rest (docs/web-access.md, 「Lifetime and cleanup」).
  fn rested(&self) -> bool;
  /// The browser ended with everything started for it, and its place given back.
  fn shut_down(self: Box<Self>) -> Answer<'static, ()>;
}

const SNAPSHOT_CHARS: usize = 4_000_000;
const LINK_CAP: usize = 1_000;
const LINK_FIELD_CAP: usize = 2_000;
// How often the watch for a page's arrival looks again.
const ARRIVAL_POLL_MS: u64 = 250;
// After the load, how far apart two snapshots are taken to see whether the page holds still, and when the
// snapshot of a page that never does is taken. It says when to read; it never fails the read.
const SETTLE_POLL_MS: u64 = 150;
const SETTLE_MS: u64 = 2_000;

// How long a browser stands unused before it ends where `BMO_CHROME_IDLE_SECONDS` names no other length
// (docs/web-access.md, 「Lifetime and cleanup」).
const IDLE_MS: u64 = 180_000;

// The idle length a browser started now is held to, or why the length `BMO_CHROME_IDLE_SECONDS` names does not
// read.
fn idle_ms() -> WebResult<u64> {
  let unreadable = |why: String| WebError::new(why, Failure::BrowserUnavailable);

  match std::env::var("BMO_CHROME_IDLE_SECONDS") {
    Err(std::env::VarError::NotPresent) => Ok(IDLE_MS),
    Err(std::env::VarError::NotUnicode(_)) => {
      Err(unreadable("BMO_CHROME_IDLE_SECONDS is not text".to_owned()))
    }
    Ok(named) => named
      .parse::<f64>()
      .ok()
      .filter(|seconds| *seconds > 0.0)
      .map(|seconds| (seconds * 1_000.0) as u64)
      .ok_or_else(|| {
        unreadable(format!("BMO_CHROME_IDLE_SECONDS is {named}, not a number of seconds above 0"))
      }),
  }
}

/// What a navigation that came back with an error text actually was: the guard's refusal wherever one was
/// recorded — the browser's answer to a refused request can reach the caller before the refusal is raised — and
/// a transport failure only where none was.
pub fn navigation_failure(url: &str, error_text: &str, refusal: Option<WebError>) -> WebError {
  refusal.unwrap_or_else(|| {
    WebError::new(format!("Browser navigation failed for {url}: {error_text}"), Failure::Transport)
      .with_url(url)
  })
}

/// Whether a request the guard would not let through ends the whole read: an address refused fails the page
/// wherever it stands, while a name with no address fails only its own request unless it is the main frame's
/// own document.
pub fn fails_the_page(
  refusal: &WebError,
  resource_type: Option<&str>,
  frame: Option<&str>,
  main_frame: Option<&str>,
) -> bool {
  refusal.kind != Failure::Transport
    || (resource_type == Some("Document") && frame.is_some() && frame == main_frame)
}

/// Watches what a page stands at until `arrived` takes it or `rested` says the page has come to rest; whether
/// it arrived. A page that has come to rest is read once more after it did, so a check that moved on just
/// before resting is taken. A read that fails — the page between two documents — is read again on the next
/// turn.
pub async fn await_arrival<Read, Fut>(
  mut read: Read,
  arrived: &Arrived,
  rested: impl Fn() -> bool,
  clock: &dyn crate::web::clock::Clock,
) -> bool
where
  Read: FnMut() -> Fut,
  Fut: Future<Output = Result<(String, String), WebError>>,
{
  loop {
    let at_rest = rested();

    if let Ok((url, title)) = read().await
      && arrived(&url, &title)
    {
      return true;
    }

    if at_rest {
      return false;
    }

    clock.sleep(ARRIVAL_POLL_MS).await;
  }
}

/// The answer the main frame's document came with.
#[derive(Clone, Debug)]
pub struct DocumentResponse {
  pub status: u16,
  pub mime_type: String,
}

/// What a page's events have shown of the navigation under way, whichever browser shows it: its document's
/// answer, a refusal of the guard's and the words its last dialog said.
#[derive(Default)]
pub struct PageWatch {
  pub response: Mutex<Option<DocumentResponse>>,
  pub blocked: Mutex<Option<WebError>>,
  pub blocked_now: tokio::sync::Notify,
  pub dialog: Mutex<Option<String>>,
}

impl PageWatch {
  /// A dialog the page opened, its words kept for the read.
  pub fn dialog_opened(&self, message: Option<&str>) {
    *locked(&self.dialog) = message.map(str::to_owned).filter(|said| !said.trim().is_empty());
  }

  /// The guard's refusal recorded for the navigation under way.
  pub fn blocked(&self) -> Option<WebError> {
    locked(&self.blocked).clone()
  }

  /// What a navigation's wait ends with once a refusal was told: the refusal recorded.
  pub fn refusal(&self, url: &str) -> WebError {
    self.blocked().unwrap_or_else(|| {
      WebError::new(format!("Browser navigation to {url} was refused"), Failure::Blocked).with_url(url)
    })
  }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a read says of a page that left its tab for `landed`, no web page at all, after it was asked for at
/// `url`: that it did, and the words its last dialog said where it opened one.
pub fn left_the_web(url: &str, landed: &str, dialog: Option<&str>) -> WebError {
  let said = dialog.map(|said| format!("; its dialog said: {said}")).unwrap_or_default();

  WebError::new(
    format!("The page at {url} left its tab for {landed} before it could be read{said}"),
    Failure::Http,
  )
  .with_url(url)
}

/// Whether a request's address is a web address the guard checks; every other scheme passes as the page's own.
fn is_web(url: &str) -> bool {
  let lower = url.get(..6).unwrap_or(url).to_ascii_lowercase();

  lower.starts_with("http:") || lower.starts_with("https:")
}

// Whether a browser's page reads, by the same classification every page read passes, as a challenge standing
// in place of its site's page (docs/web-access.md, 「How a fetched page is classified」).
fn stands_a_challenge(document: &BrowserDocument, requested_url: &str) -> bool {
  classify(&Fetched {
    status: document.status,
    content_type: &document.content_type,
    body: &document.html,
    title: Some(&document.title),
    visible_text: Some(&document.text),
    requested_url: Some(requested_url),
    final_url: Some(&document.url),
  })
  .is_challenge()
}

fn snapshot_expression() -> String {
  format!(
    "(() => ({{
      url: location.href,
      title: document.title || \"\",
      contentType: document.contentType,
      text: (document.body ? document.body.innerText : \"\").slice(0, {SNAPSHOT_CHARS}),
      html: (document.documentElement ? document.documentElement.outerHTML : \"\").slice(0, {SNAPSHOT_CHARS}),
      links: Array.from(document.links).slice(0, {LINK_CAP}).flatMap(link => {{
        const text = (link.innerText || link.textContent || \"\").trim().slice(0, {LINK_FIELD_CAP});
        const url = (link.href || \"\").slice(0, {LINK_FIELD_CAP});
        return text && url && !url.startsWith(\"javascript:\") ? [{{ text, url }}] : [];
      }}),
      truncated: (document.body ? document.body.innerText.length : 0) > {SNAPSHOT_CHARS} ||
        (document.documentElement ? document.documentElement.outerHTML.length : 0) > {SNAPSHOT_CHARS} ||
        document.links.length > {LINK_CAP}
    }}))()"
  )
}

// What the page stands at once its document is complete, or null while it is still loading.
const WHERE: &str =
  "document.readyState === \"complete\" ? { url: location.href, title: document.title } : null";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
  url: String,
  #[serde(default)]
  title: String,
  #[serde(default)]
  content_type: String,
  text: String,
  html: String,
  #[serde(default)]
  links: Vec<Link>,
  #[serde(default)]
  truncated: bool,
}

// A read counted as using the browser for as long as it stands, however it ends: its caller may let go of it
// part way, and the browser then becomes idle all the same.
struct Using<'a> {
  browser: &'a Browser,
}

impl Drop for Using<'_> {
  fn drop(&mut self) {
    let inner = &self.browser.inner;

    if inner.busy.fetch_sub(1, Ordering::SeqCst) == 1 && !inner.closing.load(Ordering::SeqCst) {
      self.browser.arm_idle();
    }
  }
}

/// One browser that runs, and the road its connections were placed on when it started. A browser belongs to
/// that road alone: what a page read in it leaves behind — the page standing in its memory, the connection it
/// opened through this layer's proxy — is never asked of the road again.
struct Started {
  running: Box<dyn Running>,
  road: Option<Arc<road::Road>>,
}

struct Inner {
  guard: UrlGuard,
  product: Box<dyn Product>,
  // The one browser this reading keeps, held while one piece of work drives it, so one navigation runs at a
  // time.
  running: Arc<tokio::sync::Mutex<Option<Started>>>,
  busy: AtomicUsize,
  idle: Mutex<Option<JoinHandle<()>>>,
  // The idle length the browser last started was held to.
  idle_ms: AtomicU64,
  closing: AtomicBool,
}

/// A real browser of one product, started when first asked, ended when closed or idle, and ended when the road
/// its reads go by changes.
#[derive(Clone)]
pub struct Browser {
  inner: Arc<Inner>,
}

impl Browser {
  pub fn new(guard: UrlGuard, product: Box<dyn Product>) -> Self {
    Self {
      inner: Arc::new(Inner {
        guard,
        product,
        running: Arc::default(),
        busy: AtomicUsize::new(0),
        idle: Mutex::new(None),
        idle_ms: AtomicU64::new(IDLE_MS),
        closing: AtomicBool::new(false),
      }),
    }
  }

  // The browser this read drives, this read holding it: the one already running where it started under the road
  // this read is placed on, and a fresh one where none runs, where the running one is gone, or where the road has
  // changed — a browser of one road answers no read under another (docs/web-access.md, 「The browser's network
  // path」). A start that holds its place runs to its end even where its read is let go of, and hands the browser
  // back held, for the next read.
  async fn ensure(
    &self,
    mut kept: OwnedMutexGuard<Option<Started>>,
    road: Option<Arc<road::Road>>,
    in_line: &(dyn Fn(bool) + Send + Sync),
  ) -> WebResult<OwnedMutexGuard<Option<Started>>> {
    if self.inner.closing.load(Ordering::SeqCst) {
      return Err(WebError::new("The browser session is closing", Failure::BrowserUnavailable));
    }

    let gives_way = kept.as_ref().is_some_and(|started| started.road != road || !started.running.is_open());

    if gives_way && let Some(gone) = kept.take() {
      gone.running.shut_down().await;
    }

    if kept.is_some() {
      return Ok(kept);
    }

    self.inner.idle_ms.store(idle_ms()?, Ordering::SeqCst);

    in_line(true);
    let place = self.inner.product.place().await;
    in_line(false);

    let place = place?;
    let inner = self.inner.clone();

    tokio::spawn(async move {
      let running = inner.product.start(&inner.guard, place).await?;

      *kept = Some(Started { running, road });
      Ok(kept)
    })
    .await
    .map_err(|why| {
      WebError::new(format!("The browser's start did not finish: {why}"), Failure::BrowserUnavailable)
    })?
  }

  async fn snapshot(running: &dyn Running) -> WebResult<BrowserDocument> {
    let raw = running.evaluate(&snapshot_expression()).await?;
    let snapshot: Snapshot = serde_json::from_value(raw).map_err(|_| {
      WebError::new("The browser returned an invalid document snapshot", Failure::Transport)
    })?;
    let response = locked(&running.watch().response).clone();

    Ok(BrowserDocument {
      url: snapshot.url,
      status: response.as_ref().map_or(0, |response| response.status),
      content_type: response
        .as_ref()
        .map(|response| response.mime_type.clone())
        .filter(|mime| !mime.is_empty())
        .unwrap_or(snapshot.content_type),
      title: snapshot.title,
      text: snapshot.text,
      html: snapshot.html,
      links: snapshot.links,
      truncated: snapshot.truncated,
      challenge: ChallengeMark::NotAttempted,
    })
  }

  // The page opened, watched to its arrival if one was named, and read once it holds still.
  async fn read_opened(
    &self,
    running: &dyn Running,
    url: &str,
    options: &FetchOptions,
  ) -> WebResult<BrowserDocument> {
    let watch = running.watch();

    *locked(&watch.response) = None;
    *locked(&watch.blocked) = None;
    *locked(&watch.dialog) = None;

    running.open(url).await?;

    if let Some(refusal) = watch.blocked() {
      return Err(refusal);
    }

    if let Some(arrived) = &options.arrived {
      let read = || async {
        let page = running.evaluate(WHERE).await?;

        match (page["url"].as_str(), page["title"].as_str()) {
          (Some(url), Some(title)) => Ok((url.to_owned(), title.to_owned())),
          _ => Err(WebError::new("the page is still loading", Failure::Transport)),
        }
      };

      // A browser gone ends the watch too; the snapshot below then fails as the connection's end.
      await_arrival(read, arrived, || running.rested() || !running.is_open(), &*options.clock).await;

      if let Some(refusal) = watch.blocked() {
        return Err(refusal);
      }
    }

    // Dynamic pages often fill their root just after load. Read as soon as two snapshots agree, and take the
    // snapshot standing at the settle's end of a page whose own text never stops changing; never a
    // network-idle wait that advertisements can hold open.
    let mut prior = String::new();
    let mut document = Self::snapshot(running).await?;
    let settle_until = options.clock.now() + SETTLE_MS;

    while options.clock.now() + SETTLE_POLL_MS < settle_until {
      options.clock.sleep(SETTLE_POLL_MS).await;

      let next = Self::snapshot(running).await?;
      let marker = format!("{}\0{}\0{}", next.url, next.title, next.text);

      document = next;

      if marker == prior {
        break;
      }

      prior = marker;
    }

    if let Some(refusal) = watch.blocked() {
      return Err(refusal);
    }

    Ok(document)
  }

  // Where the read asked for at `url` came to: a page that left its tab for no web page fails the read saying
  // so, and a web page is checked by the guard as every address is.
  async fn check_landing(
    &self,
    running: &dyn Running,
    url: &str,
    document: &BrowserDocument,
  ) -> WebResult<()> {
    if !is_web(&document.url) {
      return Err(left_the_web(url, &document.url, locked(&running.watch().dialog).as_deref()));
    }

    (self.inner.guard)(document.url.clone()).await.map(|_| ())
  }

  // The page the read asked for, read in the browser the read holds. Its address was checked, and the road it
  // goes by read from the operator's file, by the read that came here.
  async fn navigate(
    &self,
    running: &dyn Running,
    url: &str,
    options: &FetchOptions,
  ) -> WebResult<BrowserDocument> {
    let mut document = self.read_opened(running, url, options).await?;

    self.check_landing(running, url, &document).await?;

    // The reasoning loop at a challenge met in the page — rounds until the stage ends, the site ends it, or
    // the bounds are spent — then the address opened once more: the read's one retry, after the host's turn
    // in its queue as every top-level navigation takes (docs/web-access.md, 「When the browser meets a
    // challenge」). What the loop did travels with the mark either way; a refusal whose page holds no
    // challenge is answered as it stands, and a challenge that stands after this is the caller's to refuse.
    if options.solve_challenge && stands_a_challenge(&document, url) {
      let tried =
        challenge::attempt(running, &*options.clock, &options.bounds, options.vision.as_ref()).await;

      if let Some(pace) = &options.pace {
        pace(url.to_owned()).await?;
      }

      document = self.read_opened(running, url, options).await?;
      self.check_landing(running, url, &document).await?;
      document.challenge = if stands_a_challenge(&document, url) {
        ChallengeMark::Remains(tried)
      } else {
        ChallengeMark::Cleared(tried)
      };
    }

    Ok(document)
  }

  fn arm_idle(&self) {
    let inner = Arc::downgrade(&self.inner);
    let idle_ms = self.inner.idle_ms.load(Ordering::SeqCst);
    let idle = tokio::spawn(async move {
      tokio::time::sleep(Duration::from_millis(idle_ms)).await;

      let Some(inner) = inner.upgrade() else {
        return;
      };

      if inner.busy.load(Ordering::SeqCst) > 0 || inner.closing.load(Ordering::SeqCst) {
        return;
      }

      let mut running = inner.running.lock().await;

      if inner.busy.load(Ordering::SeqCst) == 0
        && let Some(gone) = running.take()
      {
        gone.running.shut_down().await;
      }
    });

    *locked(&self.inner.idle) = Some(idle);
  }

  /// One page read as the browser renders it, behind whatever this browser is already doing, counted so the
  /// browser ends once it has stood unused for the idle length.
  ///
  /// A read that comes while another holds the browser waits for it, and the address is checked once the browser
  /// stands this read's own: that check both refuses a read before any browser is started for it — and ends
  /// none — and answers the road this read goes by, which is the road the browser was started under or the one
  /// it gives way to (docs/web-access.md, 「The browser's network path」).
  ///
  /// A read its caller lets go of stops where it stands, except that a browser start holding its place goes on.
  pub async fn read(&self, url: &str, options: FetchOptions) -> WebResult<BrowserDocument> {
    self.inner.busy.fetch_add(1, Ordering::SeqCst);

    let _using = Using { browser: self };

    if let Some(idle) = locked(&self.inner.idle).take() {
      idle.abort();
    }

    let in_line = |waiting| {
      if let Some(told) = &options.in_line {
        told(waiting);
      }
    };

    in_line(true);
    let kept = self.inner.running.clone().lock_owned().await;
    in_line(false);

    let road = (self.inner.guard)(url.to_owned()).await?.road;
    let kept = self.ensure(kept, road, &in_line).await?;
    let started = kept.as_ref().expect("a browser stands ready");

    self.navigate(&*started.running, url, &options).await
  }

  /// The browser ended for good, with everything started for it.
  pub async fn shut(&self) {
    self.inner.closing.store(true, Ordering::SeqCst);

    if let Some(idle) = locked(&self.inner.idle).take() {
      idle.abort();
    }

    if let Some(gone) = self.inner.running.lock().await.take() {
      gone.running.shut_down().await;
    }
  }
}

impl BrowserFetcher for Browser {
  fn fetch(
    &self,
    url: String,
    options: FetchOptions,
  ) -> Pin<Box<dyn Future<Output = WebResult<BrowserDocument>> + Send + '_>> {
    Box::pin(async move { self.read(&url, options).await })
  }

  fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
    Box::pin(self.shut())
  }
}
