//! A browser that is still alive and a change of its road (docs/web-access.md, 「The browser's network path」):
//! what the browser keeps of the road it started under, and that a read begun under another road is answered
//! by a fresh browser instead.
//!
//! The browser here is a stand-in that keeps the two things a real browser keeps across a change of its road:
//! the pages it already read, held in memory and served again with no request at all, and the connection it
//! opened through this layer's proxy, held open and carried by whichever road stood when it was made. What is
//! under test is everything the read goes through besides them: the operator's road file read by `Roads`, this
//! layer's own pinned proxy, the SOCKS5 road a connection is handed to, and the browser pool that decides
//! which browser a read is given.

use crate::web::testing::StandingClock;
use bytes::Bytes;
use http::{Method, Request, Response};
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::client::conn::http1::SendRequest;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use bmo_explorer::web::address::web_url;
use bmo_explorer::web::browser::DocumentResponse;
use bmo_explorer::web::browser::places::Place;
use bmo_explorer::web::browser::proxy::{PinnedProxy, resolver_of, start as pinned};
use bmo_explorer::web::browser::road::{FILE, Roads};
use bmo_explorer::web::browser::{
  Answer, Browser, BrowserDocument, FetchOptions, Gesture, PageWatch, Passage, Product, Running, UrlGuard,
};
use bmo_explorer::web::clock::Clock;
use bmo_explorer::web::error::{Failure, WebError, WebResult};

use crate::web::testing::{asked, outbound_proxy};

const AT: u64 = 1_000_000;

/// Where one read of the stand-in browser got its page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answered {
  /// The page it already held in memory: no request went out at all.
  Memory,
  /// A connection it already holds open to the host, carried by whichever road stood when it was made.
  HeldConnection,
  /// A connection made for this read, placed by the road standing now.
  NewConnection,
}

/// A gate a test holds one read inside the browser on, so a second read can be made to queue behind it while
/// the operator's file changes: the next read to reach it stands there with its page in hand until the test lets
/// it go, and every read after that passes through.
#[derive(Default)]
struct Gate {
  /// Whether a read still owes the test a stop in the browser.
  owed: AtomicBool,
  stood: tokio::sync::Notify,
  let_go: tokio::sync::Notify,
}

impl Gate {
  /// The test's word that the next read to reach the gate is the one it holds there.
  fn arm(&self) {
    self.owed.store(true, Ordering::SeqCst);
  }

  /// The stop a read makes here, if the test armed one for it.
  async fn stand(&self) {
    if !self.owed.swap(false, Ordering::SeqCst) {
      return;
    }

    self.stood.notify_one();
    self.let_go.notified().await;
  }

  /// Where the test waits until a read stands in the browser.
  async fn stood(&self) {
    self.stood.notified().await;
  }

  /// The test's word that the read standing there may finish.
  fn let_go(&self) {
    self.let_go.notify_one();
  }
}

/// One browser the stand-in started, as the test reads it after the read: what each of its reads was answered
/// from, in the order they came.
struct Log {
  answered: std::sync::Mutex<Vec<Answered>>,
}

fn answered(browsers: &Arc<std::sync::Mutex<Vec<Arc<Log>>>>) -> Vec<Vec<Answered>> {
  browsers
    .lock()
    .unwrap()
    .iter()
    .map(|browser| browser.answered.lock().unwrap().clone())
    .collect()
}

fn started(browsers: &Arc<std::sync::Mutex<Vec<Arc<Log>>>>) -> usize {
  browsers.lock().unwrap().len()
}

fn local() -> IpAddr {
  "127.0.0.1".parse().unwrap()
}

fn on_loopback(port: u16) -> SocketAddr {
  (local(), port).into()
}

// The page a road's own origin answers with, and the machine's own road reaching an origin beside them all:
// three sites to tell three roads apart with, each named for the road that stands in front of it.
const DIRECT: &str = "MACHINE";
const FIRST_ROAD: &str = "BY_FIRST_ROAD";
const SECOND_ROAD: &str = "BY_SECOND_ROAD";

/// An origin of the test's own, answering every request with the words of the road it stands behind and the
/// path it was asked for, and keeping the connection open as a site's does — which is what lets a browser hold
/// one across a change of its road.
async fn origin(words: &'static str) -> u16 {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let port = listener.local_addr().unwrap().port();

  tokio::spawn(async move {
    loop {
      let Ok((socket, _)) = listener.accept().await else {
        return;
      };

      tokio::spawn(async move {
        let served = service_fn(move |asked: Request<Incoming>| {
          let body = format!("{words} {}", asked.uri().path());

          async move {
            Ok::<_, std::convert::Infallible>(
              Response::builder()
                .status(200)
                .header(http::header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(Full::new(Bytes::from(body)))
                .expect("a page of words"),
            )
          }
        });

        let _ = hyper::server::conn::http1::Builder::new()
          .serve_connection(TokioIo::new(socket), served)
          .await;
      });
    }
  });

  port
}

/// A road file naming one outbound proxy, as its operator writes it.
fn road(proxy: u16) -> String {
  format!("proxy = \"127.0.0.1:{proxy}\"\n")
}

/// A road file naming one outbound proxy and the moment the road is over.
fn road_until(proxy: u16, ends_at: u64) -> String {
  format!("proxy = \"127.0.0.1:{proxy}\"\nends_at = {ends_at}\n")
}

fn failed(why: &str) -> WebError {
  WebError::new(format!("the stand-in browser could not read its page: {why}"), Failure::Transport)
}

/// The check a read of this test passes: the road the operator's file answers for this very moment, handed to
/// the connection with the address the test's own origins stand at. The file is read within every check, as
/// `road::guard` reads it; only the address is the test's own, since no test sends a request to a public
/// address, and where no road stands that address is where the machine's own road reaches.
fn placed(roads: Roads, clock: Arc<StandingClock>) -> UrlGuard {
  Arc::new(move |url: String| {
    let (roads, clock) = (roads.clone(), clock.clone());

    Box::pin(async move {
      web_url(&url)?;

      Ok(Passage {
        address: Some(local()),
        road: roads.standing(clock.now())?,
      })
    })
  })
}

/// A browser of the stand-in's: its own proxy of this layer's, the pages it holds in memory, the connections
/// it holds open through that proxy, and the page standing in it now.
struct Kept {
  proxy: PinnedProxy,
  memory: std::sync::Mutex<HashMap<String, String>>,
  open: tokio::sync::Mutex<HashMap<String, SendRequest<Empty<Bytes>>>>,
  page: std::sync::Mutex<Page>,
  log: Arc<Log>,
  gate: Arc<Gate>,
  watch: PageWatch,
}

/// The page standing in the browser: its address and the words its document holds.
#[derive(Clone, Default)]
struct Page {
  url: String,
  body: String,
}

impl Kept {
  fn new(proxy: PinnedProxy, log: Arc<Log>, gate: Arc<Gate>) -> Self {
    Self {
      proxy,
      memory: std::sync::Mutex::new(HashMap::new()),
      open: tokio::sync::Mutex::new(HashMap::new()),
      page: std::sync::Mutex::new(Page::default()),
      log,
      gate,
      watch: PageWatch::default(),
    }
  }

  // The page this read comes to, and where it came from: what the browser holds, a connection it holds, or a
  // connection made now.
  async fn read_page(&self, url: &str) -> WebResult<Answered> {
    let asked = web_url(url)?;
    let host = asked.host_str().unwrap_or("").to_owned();
    let port = asked.port_or_known_default().unwrap_or(443);
    let path = asked.path().to_owned();
    let at = format!("{host}:{port}");

    if let Some(held) = self.memory.lock().unwrap().get(url).cloned() {
      *self.page.lock().unwrap() = Page {
        url: url.to_owned(),
        body: held,
      };

      return Ok(Answered::Memory);
    }

    let mut open = self.open.lock().await;

    let (from, status, body) = match open.get_mut(&at) {
      Some(already) => {
        let (status, body) = carried(already, &at, &path).await?;

        (Answered::HeldConnection, status, body)
      }
      None => {
        let mut made = self.tunnel(&at).await?;
        let (status, body) = carried(&mut made, &at, &path).await?;
        open.insert(at, made);

        (Answered::NewConnection, status, body)
      }
    };

    drop(open);

    self.memory.lock().unwrap().insert(url.to_owned(), body.clone());
    *self.page.lock().unwrap() = Page {
      url: url.to_owned(),
      body,
    };
    *self.watch.response.lock().unwrap() = Some(DocumentResponse {
      status,
      mime_type: "text/html".to_owned(),
    });

    Ok(from)
  }

  // A connection to the host, carried by whatever road the proxy is told to hand it to now, and kept open. What
  // the tunnel carries here is the page's own words rather than a TLS session: which road a connection goes by
  // is settled by the tunnel itself, before a byte of the page moves, and that is all this reads.
  async fn tunnel(&self, at: &str) -> WebResult<SendRequest<Empty<Bytes>>> {
    let mut socket = TcpStream::connect(("127.0.0.1", self.proxy.port))
      .await
      .map_err(|why| failed(&why.to_string()))?;

    socket
      .write_all(format!("CONNECT {at} HTTP/1.1\r\nhost: {at}\r\n\r\n").as_bytes())
      .await
      .map_err(|why| failed(&why.to_string()))?;

    // Only the answer to the tunnel is read here, and only whether it stands: the page that comes over it is
    // read by the HTTP library, as a browser's page is.
    let head = established(&mut socket).await?;

    if !head.starts_with("HTTP/1.1 200") {
      return Err(failed("the proxy refused the tunnel"));
    }

    let Ok((sender, connection)) = hyper::client::conn::http1::handshake(TokioIo::new(socket)).await else {
      return Err(failed("the tunnel did not carry a page"));
    };

    tokio::spawn(connection);

    Ok(sender)
  }
}

// The head of an answer, up to its blank line, read one byte at a time so nothing of the page that follows it
// is taken with it.
async fn established(socket: &mut TcpStream) -> WebResult<String> {
  let mut head = Vec::new();
  let mut byte = [0; 1];

  while !head.ends_with(b"\r\n\r\n") {
    if socket.read(&mut byte).await.map_err(|why| failed(&why.to_string()))? == 0 {
      break;
    }

    head.push(byte[0]);
  }

  Ok(String::from_utf8_lossy(&head).into_owned())
}

// One request on a connection already standing, answered with its status and its page.
async fn carried(sender: &mut SendRequest<Empty<Bytes>>, at: &str, path: &str) -> WebResult<(u16, String)> {
  let asked = Request::builder()
    .method(Method::GET)
    .uri(path)
    .header(http::header::HOST, at)
    .body(Empty::new())
    .map_err(|why| failed(&why.to_string()))?;

  let answer = sender.send_request(asked).await.map_err(|why| failed(&why.to_string()))?;
  let status = answer.status().as_u16();
  let written = answer.into_body().collect().await.map_err(|why| failed(&why.to_string()))?.to_bytes();

  Ok((status, String::from_utf8_lossy(&written).into_owned()))
}

impl Running for Kept {
  fn is_open(&self) -> bool {
    true
  }

  fn open<'a>(&'a self, url: &'a str) -> Answer<'a, WebResult<()>> {
    Box::pin(async move {
      let from = self.read_page(url).await?;

      self.log.answered.lock().unwrap().push(from);
      self.gate.stand().await;

      Ok(())
    })
  }

  fn evaluate<'a>(&'a self, expression: &'a str) -> Answer<'a, WebResult<Value>> {
    Box::pin(async move {
      if !expression.contains("document.links") {
        return Err(WebError::new(
          "the stand-in browser was asked to read something it does not hold",
          Failure::Transport,
        ));
      }

      let page = self.page.lock().unwrap().clone();

      Ok(serde_json::json!({
        "url": page.url,
        "title": "The page",
        "contentType": "text/html",
        "text": page.body,
        "html": format!("<html><body>{}</body></html>", page.body),
        "links": [],
        "truncated": false,
      }))
    })
  }

  fn gesture<'a>(&'a self, _: &'a Gesture) -> Answer<'a, WebResult<()>> {
    Box::pin(async { Err(unsupported()) })
  }

  fn keys<'a>(&'a self, _: &'a str, _: bool) -> Answer<'a, WebResult<()>> {
    Box::pin(async { Err(unsupported()) })
  }

  fn screenshot<'a>(&'a self) -> Answer<'a, WebResult<Vec<u8>>> {
    Box::pin(async { Err(unsupported()) })
  }

  fn watch(&self) -> &PageWatch {
    &self.watch
  }

  fn rested(&self) -> bool {
    true
  }

  fn shut_down(self: Box<Self>) -> Answer<'static, ()> {
    Box::pin(async move {
      // The browser and everything started for it go here: its proxy with its connections, and with them
      // every connection still carried by the road this browser started under.
      let gone = self;

      drop(gone);
    })
  }
}

fn unsupported() -> WebError {
  WebError::new("the stand-in browser reads pages and does nothing else", Failure::Transport)
}

/// A product of the stand-in's, starting one browser at a time — each with a proxy of this layer's of its
/// own, an empty memory and no connection open — and keeping what every start left behind for the test.
struct Standing {
  browsers: Arc<std::sync::Mutex<Vec<Arc<Log>>>>,
  gate: Arc<Gate>,
  /// Holds a start part way.
  starting: Arc<Gate>,
}

impl Product for Standing {
  fn start<'a>(&'a self, guard: &'a UrlGuard, _: Option<Place>) -> Answer<'a, WebResult<Box<dyn Running>>> {
    let (browsers, gate, starting) = (self.browsers.clone(), self.gate.clone(), self.starting.clone());

    Box::pin(async move {
      let proxy = pinned(resolver_of(guard)).await.map_err(|why| {
        WebError::new(format!("the proxy did not start: {why}"), Failure::BrowserUnavailable)
      })?;
      let log = Arc::new(Log {
        answered: std::sync::Mutex::new(Vec::new()),
      });

      browsers.lock().unwrap().push(log.clone());
      starting.stand().await;

      Ok(Box::new(Kept::new(proxy, log, gate)) as Box<dyn Running>)
    })
  }
}

/// One reading of this test: a browser pool of the code under test, the operator's road file the test writes,
/// and the stand-in browser behind it.
struct Reading {
  folder: tempfile::TempDir,
  place: std::path::PathBuf,
  browser: Browser,
  browsers: Arc<std::sync::Mutex<Vec<Arc<Log>>>>,
  clock: Arc<StandingClock>,
  gate: Arc<Gate>,
  starting: Arc<Gate>,
}

impl Reading {
  fn begun() -> Self {
    let folder = tempfile::tempdir().unwrap();
    let place = folder.path().join(FILE);
    let clock = StandingClock::at(AT);
    let browsers = Arc::new(std::sync::Mutex::new(Vec::new()));
    let gate = Arc::new(Gate::default());
    let starting = Arc::new(Gate::default());
    let browser = Browser::new(
      placed(Roads::at(place.clone()), clock.clone()),
      Box::new(Standing {
        browsers: browsers.clone(),
        gate: gate.clone(),
        starting: starting.clone(),
      }),
    );

    Self {
      folder,
      place,
      browser,
      browsers,
      clock,
      gate,
      starting,
    }
  }

  async fn read(&self, url: &str) -> WebResult<BrowserDocument> {
    self.browser.read(url, standing_options()).await
  }

  /// The road the operator turns on: his file standing there, naming the outbound proxy.
  fn turned_on(&self, proxy: u16) {
    std::fs::write(&self.place, road(proxy)).unwrap();
  }

  /// The road the operator turns off: its file taken away, the browser of the road still alive.
  fn turned_off(&self) {
    std::fs::remove_file(&self.place).unwrap();
  }

  async fn closed(self) {
    self.browser.shut().await;
    self.folder.close().unwrap();
  }
}

// A read whose waits cost no real time, on a clock apart from the one the road's end is measured by.
fn standing_options() -> FetchOptions {
  FetchOptions {
    clock: StandingClock::at(AT),
    ..FetchOptions::default()
  }
}

/// One page read, owned whole by the task that asks for it: the reading's browser and the address, so a test
/// can hold a read under way while it asks for another.
fn read_of(
  reading: &Reading,
  url: &str,
) -> impl Future<Output = WebResult<BrowserDocument>> + Send + 'static {
  let (browser, asked) = (reading.browser.clone(), url.to_owned());

  async move { browser.read(&asked, standing_options()).await }
}

// The owner's case: one address read again within three minutes of the road out being
// turned on and taken off, each time answered by the road standing at that moment — never by the page the
// browser before it left in memory.
#[tokio::test]
async fn one_address_read_around_a_road_being_turned_on_and_off_is_read_by_the_road_of_each_moment() {
  let reading = Reading::begun();
  let behind = origin(FIRST_ROAD).await;
  let (proxy, met) = outbound_proxy(on_loopback(behind), None).await;
  let beside = origin(SECOND_ROAD).await;
  let (other, met_other) = outbound_proxy(on_loopback(beside), None).await;
  let direct = origin(DIRECT).await;
  let address = format!("https://site.example:{direct}/area");

  // No road stands: the page is read as the machine itself reaches it.
  let first = reading.read(&address).await.unwrap();
  assert_eq!(first.text, format!("{DIRECT} /area"));

  // The road is turned on. The address has not changed and the browser that read it still runs, so this is
  // the page that browser holds — and a page held from no road answers nothing under the road.
  reading.turned_on(proxy);

  let second = reading.read(&address).await.unwrap();
  assert_eq!(
    second.text,
    format!("{FIRST_ROAD} /area"),
    "a browser started under no road holds nothing up against a read under one: {}",
    answered(&reading.browsers)
      .iter()
      .map(|one| format!("{one:?}"))
      .collect::<Vec<_>>()
      .join(" / ")
  );
  assert_eq!(asked(&met), [format!("127.0.0.1:{direct}")], "one connection, on the road");

  // Taken off again, inside the three minutes that keep a browser alive.
  reading.turned_off();

  let third = reading.read(&address).await.unwrap();
  assert_eq!(
    third.text,
    format!("{DIRECT} /area"),
    "the page the road brought back is held against no read either"
  );

  // And turned on again, on another road.
  reading.turned_on(other);

  let fourth = reading.read(&address).await.unwrap();
  assert_eq!(fourth.text, format!("{SECOND_ROAD} /area"));

  // Each moment was read by a browser that held nothing of another: one read each, each on a connection made
  // for it, and no road met twice.
  assert_eq!(
    answered(&reading.browsers),
    vec![
      vec![Answered::NewConnection],
      vec![Answered::NewConnection],
      vec![Answered::NewConnection],
      vec![Answered::NewConnection]
    ],
  );
  assert_eq!(asked(&met).len(), 1, "the first road carried the one connection it was met on");
  assert_eq!(asked(&met_other).len(), 1, "the second road carries the one it is met on now");

  reading.closed().await;
}

// The other thing a living browser keeps is the connection it opened: an address it has never read misses its
// memory and would otherwise be carried by a connection made on the road before this one.
#[tokio::test]
async fn a_connection_a_browser_holds_open_carries_no_read_under_another_road() {
  let reading = Reading::begun();
  let behind = origin(FIRST_ROAD).await;
  let (proxy, met) = outbound_proxy(on_loopback(behind), None).await;
  let direct = origin(DIRECT).await;

  let first = reading.read(&format!("https://site.example:{direct}/first")).await.unwrap();
  assert_eq!(first.text, format!("{DIRECT} /first"));

  reading.turned_on(proxy);

  // A page of the same host the browser never read, so its memory answers nothing and only the connection it
  // holds stands between this read and the road.
  let second = reading.read(&format!("https://site.example:{direct}/second")).await.unwrap();
  assert_eq!(
    second.text,
    format!("{FIRST_ROAD} /second"),
    "the connection opened on no road carries no read under one: {}",
    answered(&reading.browsers)
      .iter()
      .map(|one| format!("{one:?}"))
      .collect::<Vec<_>>()
      .join(" / ")
  );
  assert_eq!(asked(&met), [format!("127.0.0.1:{direct}")]);

  reading.turned_off();

  let third = reading.read(&format!("https://site.example:{direct}/third")).await.unwrap();
  assert_eq!(third.text, format!("{DIRECT} /third"));

  reading.closed().await;
}

// Where the road stands unchanged the browser is kept on, as it is today: its memory answers the address it
// read and its one connection carries the next page of the same host, and a file written again with the same
// road is no change at all.
#[tokio::test]
async fn a_read_under_a_road_that_has_not_changed_goes_on_in_the_browser_already_running() {
  let reading = Reading::begun();
  let behind = origin(FIRST_ROAD).await;
  let (proxy, met) = outbound_proxy(on_loopback(behind), None).await;
  let direct = origin(DIRECT).await;

  reading.turned_on(proxy);

  let first = reading.read(&format!("https://site.example:{direct}/one")).await.unwrap();
  assert_eq!(first.text, format!("{FIRST_ROAD} /one"));

  let second = reading.read(&format!("https://site.example:{direct}/two")).await.unwrap();
  assert_eq!(second.text, format!("{FIRST_ROAD} /two"));

  // The file written again, with the same road in it: the road has not changed, so neither has the browser.
  reading.turned_on(proxy);

  let third = reading.read(&format!("https://site.example:{direct}/one")).await.unwrap();
  assert_eq!(third.text, format!("{FIRST_ROAD} /one"));

  assert_eq!(
    started(&reading.browsers),
    1,
    "one browser read all three pages under a road that never changed"
  );
  assert_eq!(
    answered(&reading.browsers),
    vec![vec![Answered::NewConnection, Answered::HeldConnection, Answered::Memory,]]
  );
  assert_eq!(asked(&met).len(), 1, "the one connection it opened carried them all");

  reading.closed().await;
}

// A road that ends on its own is a change of road at that moment, whoever left the file standing: the next
// read is answered by the machine's own road, within the three minutes the browser of the road is still alive.
#[tokio::test]
async fn a_road_that_ends_on_its_own_is_answered_by_the_next_read() {
  let reading = Reading::begun();
  let behind = origin(FIRST_ROAD).await;
  let (proxy, met) = outbound_proxy(on_loopback(behind), None).await;
  let direct = origin(DIRECT).await;
  let address = format!("https://site.example:{direct}/area");

  std::fs::write(&reading.place, road_until(proxy, AT + 60_000)).unwrap();

  let on = reading.read(&address).await.unwrap();
  assert_eq!(on.text, format!("{FIRST_ROAD} /area"));

  // The moment the road was over, and the file is still standing there.
  reading.clock.advance(60_000);

  let off = reading.read(&address).await.unwrap();
  assert_eq!(
    off.text,
    format!("{DIRECT} /area"),
    "a road that ended answers no read, though nobody took its file away"
  );
  assert_eq!(asked(&met).len(), 1, "the road it ended on carried nothing after it was over");

  reading.closed().await;
}

// A read that had to wait for the browser is placed on the road standing when the browser became its own, not
// on the one standing at the moment it queued: the operator changes the road while the read before it still
// stands in the browser.
#[tokio::test]
async fn a_read_that_waited_for_the_browser_is_placed_on_the_road_it_was_given_the_browser_on() {
  let reading = Reading::begun();
  let behind = origin(FIRST_ROAD).await;
  let (first_road, met_first) = outbound_proxy(on_loopback(behind), None).await;
  let beside = origin(SECOND_ROAD).await;
  let (other_road, met_other) = outbound_proxy(on_loopback(beside), None).await;
  let direct = origin(DIRECT).await;
  let address = format!("https://site.example:{direct}/area");

  reading.turned_on(first_road);

  // One read stands in the browser with its page in hand, so the next has nowhere to go but behind it.
  reading.gate.arm();
  let under_way = tokio::spawn(read_of(&reading, &address));
  reading.gate.stood().await;

  let queued = tokio::spawn(read_of(&reading, &address));

  // This runtime runs one task at a time, so a turn given to the scheduler is the queue forming: the queued
  // read is waiting for the browser, and no time is waited on.
  for _ in 0..3 {
    tokio::task::yield_now().await;
  }

  reading.turned_on(other_road);
  reading.gate.let_go();

  let stood = under_way.await.unwrap().unwrap();
  let waited = queued.await.unwrap().unwrap();

  assert_eq!(
    stood.text,
    format!("{FIRST_ROAD} /area"),
    "the read under way keeps its own road to its end"
  );
  assert_eq!(
    waited.text,
    format!("{SECOND_ROAD} /area"),
    "a queued read is answered by the road it was given the browser on, not the one it queued behind: {}",
    answered(&reading.browsers)
      .iter()
      .map(|one| format!("{one:?}"))
      .collect::<Vec<_>>()
      .join(" / "),
  );
  assert_eq!(started(&reading.browsers), 2);
  assert_eq!(asked(&met_first).len(), 1, "the first road carried the read under way and nothing else");
  assert_eq!(asked(&met_other).len(), 1, "the road standing now carried the read that queued");

  reading.closed().await;
}

#[tokio::test]
async fn a_read_behind_another_says_it_is_in_line_until_the_browser_is_its_own() {
  let reading = Reading::begun();
  let direct = origin(DIRECT).await;
  let address = format!("https://site.example:{direct}/area");

  reading.gate.arm();
  let under_way = tokio::spawn(read_of(&reading, &address));
  reading.gate.stood().await;

  let said = Arc::new(std::sync::Mutex::new(Vec::new()));
  let told = said.clone();
  let options = FetchOptions {
    in_line: Some(Arc::new(move |waiting| told.lock().unwrap().push(waiting))),
    ..standing_options()
  };
  let (browser, asked) = (reading.browser.clone(), address.clone());
  let queued = tokio::spawn(async move { browser.read(&asked, options).await });

  for _ in 0..3 {
    tokio::task::yield_now().await;
  }

  assert_eq!(*said.lock().unwrap(), [true]);

  reading.gate.let_go();
  under_way.await.unwrap().unwrap();
  queued.await.unwrap().unwrap();
  assert_eq!(*said.lock().unwrap(), [true, false]);

  reading.closed().await;
}

#[tokio::test]
async fn a_start_its_read_let_go_of_goes_on_and_serves_the_next_read() {
  let reading = Reading::begun();
  let direct = origin(DIRECT).await;
  let address = format!("https://site.example:{direct}/area");

  reading.starting.arm();
  let let_go_of = tokio::spawn(read_of(&reading, &address));
  reading.starting.stood().await;
  let_go_of.abort();
  assert!(let_go_of.await.unwrap_err().is_cancelled());

  let next = tokio::spawn(read_of(&reading, &address));

  reading.starting.let_go();

  assert_eq!(next.await.unwrap().unwrap().text, format!("{DIRECT} /area"));
  assert_eq!(started(&reading.browsers), 1);

  reading.closed().await;
}

// A read whose address the check refuses never took a browser: the address is checked before one is started,
// which is also where the road the read goes by is read.
#[tokio::test]
async fn an_address_the_check_refuses_starts_no_browser() {
  let browsers = Arc::new(std::sync::Mutex::new(Vec::new()));
  let refusal: UrlGuard = Arc::new(|_| {
    Box::pin(async {
      Err(WebError::new(
        "Private or non-routable web address is not allowed: site.example",
        Failure::UnsafeAddress,
      ))
    })
  });
  let browser = Browser::new(
    refusal,
    Box::new(Standing {
      browsers: browsers.clone(),
      gate: Arc::new(Gate::default()),
      starting: Arc::default(),
    }),
  );

  let why = browser.read("https://site.example/", FetchOptions::default()).await.unwrap_err();

  assert_eq!(why.kind, Failure::UnsafeAddress);
  assert_eq!(started(&browsers), 0, "no browser was started to be refused");

  browser.shut().await;
}
