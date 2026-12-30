//! What the tests of this crate stand on: a web answered by host, a resolver that names every host public,
//! a browser that answers with a page it was handed, a clock that stands until moved, and a store in memory.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use hickory_proto::op::{Message, MessageType, OpCode, ResponseCode};
use hickory_proto::rr::{RData, Record, RecordType};
use http::{HeaderMap, HeaderValue};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use bmo_explorer::web::address::{Check, Lookup};
use bmo_explorer::web::browser::challenge::{Attempt, Outcome};
use bmo_explorer::web::browser::{BrowserDocument, BrowserFetcher, FetchOptions};

/// A loop's account as a stand-in browser's document carries it: a stopped attempt of the named rounds.
pub fn stopped(rounds: u32, at: &'static str) -> Attempt {
  Attempt {
    outcome: Outcome::Stopped { at },
    rounds,
    log: vec!["watched its check run".into(), "the challenge still stood".into()],
  }
}

/// A loop's account of the round that worked.
pub fn cleared(rounds: u32) -> Attempt {
  Attempt {
    outcome: Outcome::Cleared,
    rounds,
    log: vec!["clicked its box".into()],
  }
}
use bmo_explorer::web::client::{Incoming, Outgoing, Transport};
use bmo_explorer::web::clock::{Clock, Sleeping};
use bmo_explorer::web::error::WebResult;
use bmo_explorer::web::jar::StoredCookie;
use bmo_explorer::web::pacing::{Boxed, EngineHealth, Pacing, Recipe, turns_within};

/// One answer: its status, its headers and its body.
pub struct Answer {
  pub status: u16,
  pub headers: Vec<(&'static str, String)>,
  pub body: Vec<u8>,
}

pub fn html(body: &str) -> Answer {
  Answer {
    status: 200,
    headers: vec![("content-type", "text/html; charset=utf-8".into())],
    body: body.as_bytes().to_vec(),
  }
}

pub fn answer(status: u16, headers: &[(&'static str, &str)], body: &[u8]) -> Answer {
  Answer {
    status,
    headers: headers.iter().map(|(name, value)| (*name, (*value).to_owned())).collect(),
    body: body.to_vec(),
  }
}

/// What one request was: the host it named, its path, and its headers.
#[derive(Clone, Debug)]
pub struct Asked {
  pub host: String,
  pub path: String,
  pub query: String,
  pub accept_language: String,
  pub user_agent: String,
  pub cookie: Option<String>,
  /// When it was sent, on the runtime's clock.
  pub at: tokio::time::Instant,
}

pub type Route = Box<dyn Fn(&Asked) -> Answer + Send + Sync>;

/// The web as the hosts named answer it; a host not named answers 404.
#[derive(Default)]
pub struct Web {
  pub routes: HashMap<String, Route>,
  pub asked: Mutex<Vec<Asked>>,
  /// The hosts that take a request and never answer it.
  silent: HashSet<String>,
  /// How long, on the runtime's clock, every answer takes.
  latency: Duration,
}

impl Web {
  pub fn route(mut self, host: &str, route: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Self {
    self.routes.insert(host.to_owned(), Box::new(route));
    self
  }

  pub fn silent(mut self, host: &str) -> Self {
    self.silent.insert(host.to_owned());
    self
  }

  pub fn answering_after(mut self, latency: Duration) -> Self {
    self.latency = latency;
    self
  }

  pub fn asked(&self) -> Vec<Asked> {
    self.asked.lock().unwrap().clone()
  }

  pub fn forget(&self) {
    self.asked.lock().unwrap().clear();
  }
}

impl Transport for Web {
  fn send(&self, outgoing: Outgoing) -> bmo_explorer::web::pacing::Boxed<'_, Incoming> {
    let header = |headers: &HeaderMap, name: &str| {
      headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_owned)
    };
    let asked = Asked {
      host: outgoing.url.host_str().unwrap_or("").to_owned(),
      path: outgoing.url.path().to_owned(),
      query: outgoing.url.query().unwrap_or("").to_owned(),
      accept_language: header(&outgoing.headers, "accept-language").unwrap_or_default(),
      user_agent: header(&outgoing.headers, "user-agent").unwrap_or_default(),
      cookie: header(&outgoing.headers, "cookie"),
      at: tokio::time::Instant::now(),
    };

    self.asked.lock().unwrap().push(asked.clone());

    let found = match self.routes.get(&asked.host) {
      Some(route) => route(&asked),
      None => answer(404, &[("content-type", "text/html")], b"<p>no such host</p>"),
    };
    let mut headers = HeaderMap::new();

    for (name, value) in found.headers {
      headers.append(name, HeaderValue::from_str(&value).unwrap());
    }

    let (silent, latency) = (self.silent.contains(&asked.host), self.latency);

    Box::pin(async move {
      if silent {
        std::future::pending::<()>().await;
      }

      if !latency.is_zero() {
        tokio::time::sleep(latency).await;
      }

      Ok(Incoming {
        status: found.status,
        status_text: String::new(),
        headers,
        body: futures_util::stream::iter(vec![Ok(Bytes::from(found.body))]).boxed(),
      })
    })
  }
}

/// Every name resolves to one public address.
pub struct Public;

impl Lookup for Public {
  fn lookup<'a>(
    &'a self,
    _: &'a str,
  ) -> Pin<Box<dyn Future<Output = Result<Vec<IpAddr>, String>> + Send + 'a>> {
    Box::pin(async { Ok(vec!["93.184.216.34".parse().unwrap()]) })
  }
}

/// The check every test reads through: public names on a standing clock.
pub fn check(clock: Arc<impl Clock + 'static>) -> Check {
  Check {
    allow_private: false,
    lookup: Arc::new(Public),
    clock,
  }
}

/// One fetch of the stand-in browser: the address it was sent, and what the read asked for.
#[derive(Clone, Debug)]
pub struct Called {
  pub url: String,
  pub arrived: bool,
  pub solve: bool,
}

/// A browser answering every page with the ones it was handed, in order — the last of them ever after —
/// counting its calls and whether it was closed.
pub struct FakeBrowser {
  pages: Mutex<std::collections::VecDeque<BrowserDocument>>,
  pub calls: Mutex<Vec<Called>>,
  pub closed: Mutex<bool>,
}

impl FakeBrowser {
  pub fn new(document: BrowserDocument) -> Arc<Self> {
    Self::answering([document])
  }

  pub fn answering(documents: impl IntoIterator<Item = BrowserDocument>) -> Arc<Self> {
    Arc::new(Self {
      pages: Mutex::new(documents.into_iter().collect()),
      calls: Mutex::new(Vec::new()),
      closed: Mutex::new(false),
    })
  }

  pub fn calls(&self) -> usize {
    self.calls.lock().unwrap().len()
  }

  pub fn asked(&self) -> Vec<Called> {
    self.calls.lock().unwrap().clone()
  }

  pub fn closed(&self) -> bool {
    *self.closed.lock().unwrap()
  }
}

impl BrowserFetcher for FakeBrowser {
  fn fetch(
    &self,
    url: String,
    options: FetchOptions,
  ) -> Pin<Box<dyn Future<Output = WebResult<BrowserDocument>> + Send + '_>> {
    self.calls.lock().unwrap().push(Called {
      url,
      arrived: options.arrived.is_some(),
      solve: options.solve_challenge,
    });
    let mut pages = self.pages.lock().unwrap();
    let second = if pages.len() > 1 { pages.pop_front() } else { pages.front().cloned() };

    Box::pin(async move { Ok(second.unwrap_or_default()) })
  }

  fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
    *self.closed.lock().unwrap() = true;
    Box::pin(async {})
  }
}

/// A fixture file of this crate's, as text.
pub fn fixture(path: &str) -> String {
  std::fs::read_to_string(format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// A small PDF: one page per string, each line set in Helvetica, and an empty string a page with no text
/// layer, as a scan's page is.
pub fn pdf_of(pages: &[&str]) -> Vec<u8> {
  let mut objects: Vec<String> = vec![
    "<< /Type /Catalog /Pages 2 0 R >>".into(),
    String::new(),
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
  ];
  let mut kids = Vec::new();

  for page in pages {
    let content = if page.is_empty() {
      String::new()
    } else {
      let lines: Vec<String> = page
        .split('\n')
        .map(|line| format!("({}) '", line.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")))
        .collect();

      format!("BT /F1 12 Tf 72 720 Td 14 TL {} ET", lines.join(" "))
    };

    objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));

    let content_ref = objects.len();

    objects.push(format!(
      "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_ref} 0 R >>"
    ));
    kids.push(objects.len());
  }

  objects[1] = format!(
    "<< /Type /Pages /Kids [{}] /Count {} >>",
    kids.iter().map(|kid| format!("{kid} 0 R")).collect::<Vec<_>>().join(" "),
    kids.len()
  );

  let mut body = "%PDF-1.4\n".to_owned();
  let mut offsets = Vec::new();

  for (index, object) in objects.iter().enumerate() {
    offsets.push(body.len());
    body.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
  }

  let xref = body.len();

  body.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
  for offset in offsets {
    body.push_str(&format!("{offset:010} 00000 n \n"));
  }
  body.push_str(&format!(
    "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
    objects.len() + 1
  ));
  body.into_bytes()
}

/// What a stand-in outbound proxy or resolver keeps of the connections it was met on.
#[derive(Debug, Default)]
pub struct Account {
  /// The methods each client offered, one entry per connection.
  pub offered: Vec<Vec<u8>>,
  /// The name and word each client was met with, where it was met with any.
  pub credentials: Vec<Option<(String, String)>>,
  /// Where each connection was told to go: an address number, or a name spelled out where a client handed the
  /// road a name to choose an address from itself.
  pub asked_for: Vec<String>,
  /// Every name it was asked to resolve, in the order it was asked.
  pub named: Vec<String>,
}

type Kept = Arc<Mutex<Account>>;

/// Where a stand-in was told to send each connection.
pub fn asked(kept: &Kept) -> Vec<String> {
  held(kept).asked_for.clone()
}

/// Which names a stand-in was asked about.
pub fn named(kept: &Kept) -> Vec<String> {
  held(kept).named.clone()
}

/// Which name and word each connection was met with.
pub fn met_with(kept: &Kept) -> Vec<Option<(String, String)>> {
  held(kept).credentials.clone()
}

fn held(kept: &Kept) -> std::sync::MutexGuard<'_, Account> {
  kept.lock().unwrap_or_else(|left| left.into_inner())
}

fn noted(kept: &Kept, one: impl FnOnce(&mut Account)) {
  one(&mut held(kept));
}

fn lossy(written: &[u8]) -> String {
  String::from_utf8_lossy(written).into_owned()
}

/// An outbound proxy on a loopback port of its own: it answers a SOCKS5 handshake the way the two RFCs that
/// define it say, carries the bytes it is given on to `carries_to`, and keeps an account of what every client
/// asked it for. Where `asks` names a pair it asks for them (RFC 1929) and lets only that pair through.
///
/// Nothing in this tree serves SOCKS5, since the road out uses only the client half of it, so the server half a
/// test stands a road on is written here. What it reads is the fixed handshake and nothing looser: the version,
/// how many methods are offered and which, then the name and the word where they are asked for, then the four or
/// sixteen bytes of an address and the two of its port. A client that hands the road a name where an address
/// belongs is seen handing it one, which is itself among what these tests hold.
pub async fn outbound_proxy(carries_to: SocketAddr, asks: Option<(String, String)>) -> (u16, Kept) {
  let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
  let port = listener.local_addr().unwrap().port();
  let kept = Arc::new(Mutex::new(Account::default()));
  let watched = kept.clone();

  tokio::spawn(async move {
    loop {
      let Ok((client, _)) = listener.accept().await else {
        continue;
      };
      let (kept, asks) = (watched.clone(), asks.clone());

      tokio::spawn(async move {
        met(client, carries_to, asks, kept).await;
      });
    }
  });

  (port, kept)
}

// One connection: the handshake it was met with, the place it was told to reach, and the bytes carried there.
// A handshake that never finished leaves its account behind all the same, which is what a failing test reads.
async fn met(
  mut client: TcpStream,
  to: SocketAddr,
  asks: Option<(String, String)>,
  kept: Arc<Mutex<Account>>,
) {
  // The greeting: the version, how many methods are offered, and which ones.
  let mut head = [0; 2];

  if client.read_exact(&mut head).await.is_err() || head[0] != 5 {
    return;
  }

  let mut offered = vec![0; usize::from(head[1])];

  if client.read_exact(&mut offered).await.is_err() {
    return;
  }

  // The method chosen: the name and the word where this proxy has a pair to be met with, nothing where it asks
  // for none.
  let chosen: u8 = if asks.is_some() { 2 } else { 0 };

  if client.write_all(&[5, chosen]).await.is_err() {
    return;
  }

  let mut met = None;

  if let Some((wanted_user, wanted_word)) = asks {
    // The subnegotiation (RFC 1929): its own version, the name behind its length, the word behind its length.
    let mut opened = [0; 2];

    if client.read_exact(&mut opened).await.is_err() || opened[0] != 1 {
      return;
    }

    let mut name = vec![0; usize::from(opened[1])];

    if client.read_exact(&mut name).await.is_err() {
      return;
    }

    let mut length = [0; 1];

    if client.read_exact(&mut length).await.is_err() {
      return;
    }

    let mut word = vec![0; usize::from(length[0])];

    if client.read_exact(&mut word).await.is_err() {
      return;
    }

    let (name, word) = (lossy(&name), lossy(&word));

    met = Some((name.clone(), word.clone()));

    let agreed = name == wanted_user && word == wanted_word;
    let answer: u8 = if agreed { 0 } else { 0xff };

    let _ = client.write_all(&[1, answer]).await;

    if !agreed {
      noted(&kept, |kept| kept.credentials.push(met));
      return;
    }
  }

  // Where it is told to go: the command, the byte held for later, and what kind of place follows them.
  let mut request = [0; 4];

  if client.read_exact(&mut request).await.is_err() {
    return;
  }

  let asked_for = match request[3] {
    // An address of four bytes, or of sixteen.
    1 => number(&mut client, 4).await,
    4 => number(&mut client, 16).await,
    // A name: the road was handed a name to choose an address from, which is what no road is handed here.
    3 => {
      let mut length = [0; 1];

      if client.read_exact(&mut length).await.is_err() {
        return;
      }

      let mut written = vec![0; usize::from(length[0])];

      if client.read_exact(&mut written).await.is_err() {
        return;
      }

      format!("name:{}", lossy(&written))
    }
    _ => return,
  };

  let mut behind = [0; 2];

  if client.read_exact(&mut behind).await.is_err() {
    return;
  }

  let behind = u16::from_be_bytes(behind);

  noted(&kept, |kept| {
    kept.offered.push(offered);
    kept.credentials.push(met);
    kept.asked_for.push(format!("{asked_for}:{behind}"));
  });

  // The answer that it stands where it was told to, bound to nothing the client is told about.
  if client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.is_err() {
    return;
  }

  let Ok(mut onward) = TcpStream::connect(to).await else {
    let _ = client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
    return;
  };

  let _ = tokio::io::copy_bidirectional(&mut client, &mut onward).await;
}

// An address of the number of bytes its kind says it stands at.
async fn number(client: &mut TcpStream, of: usize) -> String {
  let mut written = vec![0; of];

  if client.read_exact(&mut written).await.is_err() {
    return String::new();
  }

  match of {
    4 => IpAddr::from(<[u8; 4]>::try_from(written.as_slice()).unwrap_or([0; 4])),
    _ => IpAddr::from(<[u8; 16]>::try_from(written.as_slice()).unwrap_or([0; 16])),
  }
  .to_string()
}

/// A resolver on a loopback port that answers only the names written for it, and remembers every name it was
/// asked. Its questions and answers are read and built by the same DNS library the road stands on: a test that
/// stands a road's resolver up has no other way to answer a name, and no reason to want one.
pub async fn resolver(answers: HashMap<String, Vec<IpAddr>>) -> (u16, Kept) {
  let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
  let port = listener.local_addr().unwrap().port();
  let kept = Arc::new(Mutex::new(Account::default()));
  let watched = kept.clone();

  tokio::spawn(async move {
    loop {
      let Ok((connection, _)) = listener.accept().await else {
        continue;
      };
      let (answers, kept) = (answers.clone(), watched.clone());

      tokio::spawn(async move {
        let (mut reader, mut writer) = connection.into_split();

        loop {
          let Ok(length) = reader.read_u16().await else {
            return;
          };

          let mut written = vec![0; usize::from(length)];

          if reader.read_exact(&mut written).await.is_err() {
            return;
          }

          let Ok(asked) = Message::from_vec(&written) else {
            return;
          };

          let Some(question) = asked.queries.first() else {
            return;
          };

          let name = question.name().to_string();
          let bare = name.trim_end_matches('.').to_owned();
          let four = question.query_type() == RecordType::A;
          let known = answers.get(&bare);
          let mut answer = Message::new(asked.metadata.id, MessageType::Response, OpCode::Query);

          answer.metadata.recursion_desired = asked.metadata.recursion_desired;
          answer.metadata.recursion_available = true;
          answer.metadata.response_code =
            if known.is_some() { ResponseCode::NoError } else { ResponseCode::NXDomain };
          answer.queries = asked.queries.clone();
          answer.answers = known
            .map(|found| {
              found
                .iter()
                .filter(|address| address.is_ipv4() == four)
                .map(|address| {
                  let data = match address {
                    IpAddr::V4(v4) => RData::from(*v4),
                    IpAddr::V6(v6) => RData::from(*v6),
                  };

                  Record::from_rdata(question.name().clone(), 60, data)
                })
                .collect()
            })
            .unwrap_or_default();

          noted(&kept, |kept| kept.named.push(bare));

          let Ok(body) = answer.to_vec() else {
            return;
          };

          let mut framed = (body.len() as u16).to_be_bytes().to_vec();

          framed.extend_from_slice(&body);

          if writer.write_all(&framed).await.is_err() {
            return;
          }
        }
      });
    }
  });

  (port, kept)
}

/// A clock a test moves: a wait moves it on by the wait's length and returns at once.
#[derive(Default)]
pub struct StandingClock {
  at: AtomicU64,
}

impl StandingClock {
  pub fn at(ms: u64) -> Arc<Self> {
    Arc::new(Self {
      at: AtomicU64::new(ms),
    })
  }

  pub fn advance(&self, ms: u64) {
    self.at.fetch_add(ms, Ordering::SeqCst);
  }
}

impl Clock for StandingClock {
  fn now(&self) -> u64 {
    self.at.load(Ordering::SeqCst)
  }

  fn sleep(&self, ms: u64) -> Sleeping {
    self.advance(ms);
    Box::pin(std::future::ready(()))
  }
}

/// A clock that goes with the runtime's, so waits under way at once pass together where the test's time is
/// paused.
pub struct RuntimeClock {
  begun: tokio::time::Instant,
  at: u64,
}

impl RuntimeClock {
  pub fn at(ms: u64) -> Arc<Self> {
    Arc::new(Self {
      begun: tokio::time::Instant::now(),
      at: ms,
    })
  }
}

impl Clock for RuntimeClock {
  fn now(&self) -> u64 {
    self.at + self.begun.elapsed().as_millis() as u64
  }

  fn sleep(&self, ms: u64) -> Sleeping {
    Box::pin(tokio::time::sleep(Duration::from_millis(ms)))
  }
}

/// The store in memory, its cookie jars held as they were handed in.
#[derive(Default)]
pub struct MemoryPacing {
  next: Mutex<HashMap<String, u64>>,
  health: Mutex<HashMap<String, EngineHealth>>,
  recipes: Mutex<HashMap<String, Recipe>>,
  jars: Mutex<HashMap<String, Vec<StoredCookie>>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn done<T: Send + 'static>(value: T) -> Boxed<'static, T> {
  Box::pin(std::future::ready(Ok(value)))
}

impl Pacing for MemoryPacing {
  fn reserve(&self, key: &str, interval_ms: u64, now: u64) -> Boxed<'_, u64> {
    let mut next = locked(&self.next);
    let at = next.get(key).copied().unwrap_or(now).max(now);

    next.insert(key.to_owned(), at + interval_ms);
    done(at)
  }

  fn defer(&self, key: &str, until_ms: u64, now: u64) -> Boxed<'_, ()> {
    let mut next = locked(&self.next);
    let at = next.get(key).copied().unwrap_or(now).max(until_ms);

    next.insert(key.to_owned(), at);
    done(())
  }

  fn take_turns(&self, engines: &[(String, u64)], within_ms: u64, now: u64) -> Boxed<'_, Vec<Option<u64>>> {
    let mut next = locked(&self.next);
    let next_at: Vec<u64> = engines.iter().map(|(key, _)| next.get(key).copied().unwrap_or(0)).collect();
    let turns = turns_within(&next_at, within_ms, now);

    for ((key, interval_ms), turn) in engines.iter().zip(&turns) {
      if let Some(turn) = turn {
        next.insert(key.clone(), turn + interval_ms);
      }
    }

    done(turns)
  }

  fn ease_interval(&self, engine: &str, from_ms: u64, to_ms: u64) -> Boxed<'_, ()> {
    if let Some(recipe) = locked(&self.recipes).get_mut(engine)
      && recipe.interval_ms == from_ms
    {
      recipe.interval_ms = to_ms;
    }

    done(())
  }

  fn health(&self, engine: &str) -> Boxed<'_, Option<EngineHealth>> {
    done(locked(&self.health).get(engine).cloned())
  }

  fn set_health(&self, health: EngineHealth) -> Boxed<'_, ()> {
    locked(&self.health).insert(health.engine.clone(), health);
    done(())
  }

  fn recipe(&self, engine: &str) -> Boxed<'_, Option<Recipe>> {
    done(locked(&self.recipes).get(engine).cloned())
  }

  fn set_recipe(&self, recipe: Recipe) -> Boxed<'_, ()> {
    locked(&self.recipes).insert(recipe.engine.clone(), recipe);
    done(())
  }

  fn cookies(&self, engine: &str, now: u64) -> Boxed<'_, Vec<StoredCookie>> {
    let alive = locked(&self.jars)
      .get(engine)
      .map(|jar| jar.iter().filter(|one| one.expires_at.is_none_or(|at| at > now)).cloned().collect())
      .unwrap_or_default();

    done(alive)
  }

  fn set_cookies(&self, engine: &str, cookies: Vec<StoredCookie>, _now: u64) -> Boxed<'_, ()> {
    locked(&self.jars).insert(engine.to_owned(), cookies);
    done(())
  }
}
