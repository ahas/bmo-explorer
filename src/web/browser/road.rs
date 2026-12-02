//! The road out a browser's connections are handed to (docs/web-access.md, 「The browser's network path」).
//!
//! One file of this repository's folder of the data root names it, and the machine's operator is who puts that
//! file there and takes it away: nothing in this layer chooses a road, lifts one or asks for another. The file is
//! read afresh within every check, so a road put there or taken away takes hold from the next request of a
//! browser that never stopped running. Where no file stands, the browser goes out as the machine does; where one
//! stands and does not answer, the read fails where it stands, and a request is never sent out directly instead.
//!
//! Every check the guard makes holds over a road: the name is resolved, every address it answers with is refused
//! or passed exactly as it was without a road, and only the address that passed is handed on. The name itself
//! never reaches the road, so where a request went is decided here and not by the road. Where the file names a
//! resolver of its own, the names of these requests are asked there — which is the point of a road that reaches
//! places the machine's own resolver answers wrongly, or not at all, about.

use std::fmt;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use hickory_proto::op::{Message, MessageType, OpCode, Query, ResponseCode};
use hickory_proto::rr::{Name, RecordType};
use rand::Rng;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::web::address::{Check, Lookup, web_url};
use crate::web::browser::{Passage, UrlGuard};
use crate::web::error::{Failure, WebError, WebResult};

/// The road file's name in this repository's folder of the data root.
pub const FILE: &str = "browser-road.toml";

/// The variable naming the road file outright, over the one in this repository's folder.
pub const PLACE_VARIABLE: &str = "BMO_BROWSER_ROAD";

/// The variable naming the data root that folder stands in.
const DATA_ROOT_VARIABLE: &str = "BMO_DATA_DIR";

/// Where the operator's road file stands, which is nowhere on a machine no one has set a road on.
#[derive(Clone, Debug, Default)]
pub struct Roads {
  pub place: Option<PathBuf>,
}

impl Roads {
  /// The file as the machine has it set: `PLACE_VARIABLE` naming it, or `FILE` in this repository's folder of
  /// the data root `DATA_ROOT_VARIABLE` names, or no place at all where neither of them stands.
  pub fn on_this_machine() -> Self {
    if let Some(place) = std::env::var_os(PLACE_VARIABLE).filter(|place| !place.is_empty()) {
      return Self {
        place: Some(PathBuf::from(place)),
      };
    }

    Self {
      place: std::env::var_os(DATA_ROOT_VARIABLE)
        .filter(|root| !root.is_empty())
        .map(|root| Path::new(&root).join(crate::store::FOLDER).join(FILE)),
    }
  }

  /// The road file at a place of the caller's own.
  pub fn at(place: impl Into<PathBuf>) -> Self {
    Self {
      place: Some(place.into()),
    }
  }

  /// The road standing at `now_ms`: none where no file stands, or where the file's own end has gone by, and the
  /// road where it stands. A file that is there and cannot be read as a road is refused outright: the operator
  /// asked for a road, and a file that is half a road is never taken for no road asked for.
  pub fn standing(&self, now_ms: u64) -> WebResult<Option<Arc<Road>>> {
    let Some(place) = &self.place else {
      return Ok(None);
    };

    let written = match std::fs::read(place) {
      Ok(written) => written,
      Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(None),
      Err(why) => return Err(not_a_road(place, &why.to_string())),
    };

    let written: Written = toml::from_str(&String::from_utf8_lossy(&written))
      .map_err(|why| not_a_road(place, &why.to_string()))?;
    let road = Road::of(written).map_err(|why| not_a_road(place, &why))?;

    // A file whose end has gone by is no road asked for at all, whoever left it standing there.
    Ok(match road.ends_at {
      Some(ends) if ends <= now_ms => None,
      _ => Some(Arc::new(road)),
    })
  }
}

/// A file that is there and is not a road. The operator asked for one, so this fails the read where it stands
/// rather than letting the request go out directly as though none had been asked for.
fn not_a_road(place: &Path, why: &str) -> WebError {
  WebError::new(
    format!("Browser road at {} is not read as one: {why}", place.display()),
    Failure::Transport,
  )
}

/// What the file holds, in its own words: every value written as text, so the road's address, its resolver and
/// its secret are read as the numbers and the pair they stand for rather than as a shape the file has to be
/// coaxed into. A key the road does not have is refused outright, so a mistyped one is met as a road that does
/// not stand rather than a road with a piece of it silently gone.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
  proxy: String,
  #[serde(default)]
  user: Option<String>,
  #[serde(default)]
  password: Option<String>,
  #[serde(default)]
  resolver: Option<String>,
  #[serde(default)]
  ends_at: Option<u64>,
}

/// An outbound proxy every connection of a browser is handed to, as the operator's file names it.
#[derive(Clone, PartialEq, Eq)]
pub struct Road {
  /// The proxy's own address, reached as the machine reaches the addresses it stands beside.
  pub proxy: SocketAddr,
  /// The name the proxy asks for, with the word asked with it (RFC 1929). Where the proxy asks for neither,
  /// neither is named.
  pub credentials: Option<(String, String)>,
  /// Where the names of these connections are asked; the resolver the check carries where none is named.
  pub resolver: Option<SocketAddr>,
  /// When the road stops standing, in epoch milliseconds. A file whose end has gone by is read as no file at
  /// all, so a road is over from that moment even where whatever set it never came back to take its file away.
  pub ends_at: Option<u64>,
}

impl Road {
  /// The road the file's words make, or why they do not make one.
  fn of(written: Written) -> Result<Self, String> {
    let Written {
      proxy,
      user,
      password,
      resolver,
      ends_at,
    } = written;

    Ok(Self {
      proxy: number("proxy", &proxy)?,
      resolver: match &resolver {
        Some(named) => Some(number("resolver", named)?),
        None => None,
      },
      credentials: match (user, password) {
        (None, None) => None,
        (Some(user), Some(password)) => Some((user, password)),
        // Half a pair is not a road: the proxy would be met with a name and no word, or with neither where it
        // asks for both, and the read would fail somewhere the file's own words could have said why.
        (Some(_), None) | (None, Some(_)) => {
          return Err("names one of its pair of name and word without the other".to_owned());
        }
      },
      ends_at,
    })
  }

  /// The connection to an address the guard passed, carried by this road.
  pub async fn connect(&self, address: IpAddr, port: u16) -> Result<super::proxy::Carried, String> {
    let carried = match &self.credentials {
      Some((user, password)) => {
        tokio_socks::tcp::Socks5Stream::connect_with_password(self.proxy, (address, port), user, password)
          .await
      }
      None => tokio_socks::tcp::Socks5Stream::connect(self.proxy, (address, port)).await,
    };

    carried.map(super::proxy::Carried::from_road).map_err(|why| why.to_string())
  }

  /// Where the names of this road's requests are asked: its own resolver where it names one, and the check's
  /// own where it names none.
  fn lookup(&self, check: &Check) -> Arc<dyn Lookup> {
    match self.resolver {
      Some(resolver) => Arc::new(RoadLookup { resolver }),
      None => check.lookup.clone(),
    }
  }
}

// Where a road stands and when it is over are said of it; the name and the word it is met with are not, since
// nothing this layer writes down carries them.
impl fmt::Debug for Road {
  fn fmt(&self, account: &mut fmt::Formatter<'_>) -> fmt::Result {
    account
      .debug_struct("Road")
      .field("proxy", &self.proxy)
      .field("met with a name and word", &self.credentials.is_some())
      .field("resolver", &self.resolver)
      .field("ends_at", &self.ends_at)
      .finish()
  }
}

/// An address as the file writes it.
fn number(key: &str, written: &str) -> Result<SocketAddr, String> {
  SocketAddr::from_str(written).map_err(|why| format!("{key} \"{written}\" is not an address: {why}"))
}

/// A name asked of a road's own resolver, over one connection to it.
///
/// The question goes over TCP and not UDP on purpose. A road's resolver is asked because the answer the machine
/// would get on its own is the one that is not trusted, so nothing is asked of the network the road stands there
/// to leave; and a resolver that does not stand is met as a refused connection on the spot, where a question
/// sent in a datagram would wait for an answer that never comes. The message is built and read by the DNS
/// library: all that is written and cut here is the length that stands in front of every DNS message carried by
/// TCP.
struct RoadLookup {
  resolver: SocketAddr,
}

impl RoadLookup {
  /// Both the number of four bytes and the number of sixteen bytes a name stands at, asked on one connection.
  async fn asked(&self, host: &str) -> Result<Vec<IpAddr>, String> {
    let name = Name::from_str(&format!("{host}."))
      .map_err(|why| format!("{host} is not a name a resolver is asked: {why}"))?;
    let mut connection = TcpStream::connect(self.resolver)
      .await
      .map_err(|why| format!("road resolver at {} did not answer: {why}", self.resolver))?;
    let mut found = Vec::new();

    for kind in [RecordType::A, RecordType::AAAA] {
      found.extend(self.one(&mut connection, &name, kind).await?);
    }

    if found.is_empty() {
      return Err(format!("road resolver has no address for {host}"));
    }

    Ok(found)
  }

  /// One question on the connection already open, answered with the addresses its answer carried. A name with
  /// no record of that kind answers empty and is no failure: a site with no number of sixteen bytes is the
  /// ordinary case, and it is the two answers together being empty that leaves a name nowhere to go.
  async fn one(
    &self,
    connection: &mut TcpStream,
    name: &Name,
    kind: RecordType,
  ) -> Result<Vec<IpAddr>, String> {
    let mut request = Message::new(rand::rng().random(), MessageType::Query, OpCode::Query);

    request.add_query(Query::query(name.clone(), kind));
    request.metadata.recursion_desired = true;

    let body = request.to_vec().map_err(|why| why.to_string())?;
    let mut framed = Vec::with_capacity(body.len() + 2);

    framed.extend_from_slice(&(body.len() as u16).to_be_bytes());
    framed.extend_from_slice(&body);
    connection.write_all(&framed).await.map_err(|why| why.to_string())?;

    let length = usize::from(connection.read_u16().await.map_err(|why| why.to_string())?);
    let mut written = vec![0; length];

    connection.read_exact(&mut written).await.map_err(|why| why.to_string())?;

    let answer = Message::from_vec(&written).map_err(|why| why.to_string())?;

    if answer.metadata.response_code != ResponseCode::NoError {
      return Err(format!("road resolver answered {:?} for {name}", answer.metadata.response_code));
    }

    Ok(
      answer
        .answers
        .iter()
        .filter(|record| record.record_type() == kind)
        .filter_map(|record| record.data.ip_addr())
        .collect(),
    )
  }
}

impl Lookup for RoadLookup {
  fn lookup<'a>(
    &'a self,
    host: &'a str,
  ) -> Pin<Box<dyn Future<Output = Result<Vec<IpAddr>, String>> + Send + 'a>> {
    Box::pin(self.asked(host))
  }
}

/// The check every request of a browser passes: the address check of `check`, on the resolver the road standing
/// at that moment names, answering with the address that passed and the road its connection is handed to.
///
/// The file is read within every check, so a road put there or taken away takes hold from the next request of a
/// browser that was never restarted.
pub fn guard(check: &Check, roads: Roads) -> UrlGuard {
  let (check, roads) = (check.clone(), Arc::new(roads));

  Arc::new(move |url: String| {
    let (check, roads) = (check.clone(), roads.clone());

    Box::pin(async move {
      let url = web_url(&url)?;
      let Some(road) = roads.standing(check.clock.now())? else {
        return Ok(Passage::direct(check.resolve(&url).await?.address));
      };

      let target = check.resolved_with(&road.lookup(&check), &url).await?;

      // A trusted road that checked no address has no checked address to hand over, and goes out as it always
      // did. A road is never asked where to go: it is handed the address that passed the check.
      Ok(match target.address {
        Some(address) => Passage {
          address: Some(address),
          road: Some(road),
        },
        None => Passage::direct(None),
      })
    })
  })
}
