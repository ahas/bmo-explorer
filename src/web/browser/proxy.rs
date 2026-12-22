//! The one road out for a browser the web layer starts (docs/web-access.md, 「The browser's network path」). The
//! browser is told to send everything through this proxy, so it never resolves a name and connects on its own: the
//! proxy asks the caller's check where the host may be reached and goes exactly there — to the address it passed
//! over the machine's own road, or handed to the outbound road standing for that request — and a name the check
//! refuses is never connected to at all.
//!
//! An https request passes as a tunnel, so TLS and the certificate check stay between the browser and the site.
//! A plain http request is sent on a connection of its own, and the connection ends with its answer, so one
//! connection never carries a second request to another name.
//!
//! Nothing here has a timeout: a connection is waited for until it opens or fails, and a request until the browser
//! has sent it whole or gone away.

use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use bytes::Bytes;
use http::{HeaderValue, Method, Request, Response, StatusCode, Uri};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tokio_socks::tcp::Socks5Stream;

use super::Passage;

/// One connection the proxy made: carried by the machine itself, or by an outbound road. Both stand at the same
/// address, the one the check passed.
pub enum Carried {
  Direct(TcpStream),
  Road(Socks5Stream<TcpStream>),
}

impl Carried {
  /// A connection the machine carried to the checked address itself.
  pub fn direct(stream: TcpStream) -> Self {
    Self::Direct(stream)
  }

  /// A connection an outbound road carried to the checked address.
  pub fn from_road(stream: Socks5Stream<TcpStream>) -> Self {
    Self::Road(stream)
  }
}

impl AsyncRead for Carried {
  fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
    match self.get_mut() {
      Carried::Direct(stream) => Pin::new(stream).poll_read(cx, buf),
      Carried::Road(stream) => Pin::new(stream).poll_read(cx, buf),
    }
  }
}

impl AsyncWrite for Carried {
  fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
    match self.get_mut() {
      Carried::Direct(stream) => Pin::new(stream).poll_write(cx, buf),
      Carried::Road(stream) => Pin::new(stream).poll_write(cx, buf),
    }
  }

  fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
    match self.get_mut() {
      Carried::Direct(stream) => Pin::new(stream).poll_flush(cx),
      Carried::Road(stream) => Pin::new(stream).poll_flush(cx),
    }
  }

  fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
    match self.get_mut() {
      Carried::Direct(stream) => Pin::new(stream).poll_shutdown(cx),
      Carried::Road(stream) => Pin::new(stream).poll_shutdown(cx),
    }
  }
}

/// Where one connection goes: the address and road the check answered with, or why it was refused.
pub type Resolver =
  Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Passage, String>> + Send>> + Send + Sync>;

/// The resolver a browser's guard gives the proxy: where the guard sends the connection, or its refusal's words.
pub fn resolver_of(guard: &super::UrlGuard) -> Resolver {
  let guard = guard.clone();

  Arc::new(move |url: String| {
    let guard = guard.clone();

    Box::pin(async move { guard(url).await.map_err(|error| error.message) })
  })
}

/// A proxy standing for one browser; it stops when dropped.
pub struct PinnedProxy {
  pub port: u16,
  serving: JoinHandle<()>,
}

impl PinnedProxy {
  pub fn stop(&self) {
    self.serving.abort();
  }
}

impl Drop for PinnedProxy {
  fn drop(&mut self) {
    self.serving.abort();
  }
}

type Body = BoxBody<Bytes, hyper::Error>;

fn refusal(status: StatusCode) -> Response<Body> {
  let mut answer = Response::new(Empty::<Bytes>::new().map_err(|never| match never {}).boxed());

  *answer.status_mut() = status;
  answer.headers_mut().insert(http::header::CONNECTION, HeaderValue::from_static("close"));
  answer
}

// Why a connection was not made, as the status the browser is answered with: this machine's own address policy
// refused the address, or a road that stands for it did not carry the connection.
enum Missed {
  Refused,
  Unmet,
}

// The connection to a host and port, once the check has answered. Never the name: what is handed on, by either
// road, is the address the check passed.
async fn open(resolve: &Resolver, url: String, host: &str, port: u16) -> Result<Carried, Missed> {
  let Passage { address, road } = resolve(url).await.map_err(|_| Missed::Refused)?;

  match (road, address) {
    (Some(road), Some(address)) => road.connect(address, port).await.map_err(|_| Missed::Unmet),
    // A trusted road that checked no address has no checked address to hand over, and goes out by the name as
    // it always did. A road is never asked where to go: it is handed an address that passed the check.
    (Some(_), None) | (None, None) => {
      TcpStream::connect((host, port)).await.map(Carried::direct).map_err(|_| Missed::Unmet)
    }
    (None, Some(address)) => TcpStream::connect((address, port))
      .await
      .map(Carried::direct)
      .map_err(|_| Missed::Unmet),
  }
}

fn bare(host: &str) -> &str {
  host.trim_start_matches('[').trim_end_matches(']')
}

async fn serve(request: Request<Incoming>, resolve: Resolver) -> Result<Response<Body>, Infallible> {
  if request.method() == Method::CONNECT {
    let Some(authority) = request.uri().authority().cloned() else {
      return Ok(refusal(StatusCode::BAD_REQUEST));
    };
    let host = bare(authority.host()).to_owned();
    let port = authority.port_u16().unwrap_or(443);
    let upstream = match open(&resolve, format!("https://{authority}/"), &host, port).await {
      Ok(upstream) => upstream,
      Err(Missed::Refused) => return Ok(refusal(StatusCode::FORBIDDEN)),
      Err(Missed::Unmet) => return Ok(refusal(StatusCode::BAD_GATEWAY)),
    };

    tokio::spawn(async move {
      if let Ok(upgraded) = hyper::upgrade::on(request).await {
        let mut client = TokioIo::new(upgraded);
        let mut upstream = upstream;
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
      }
    });

    return Ok(Response::new(Empty::<Bytes>::new().map_err(|never| match never {}).boxed()));
  }

  let uri = request.uri().clone();

  if uri.scheme_str() != Some("http") {
    return Ok(refusal(StatusCode::BAD_REQUEST));
  }

  let Some(authority) = uri.authority().cloned() else {
    return Ok(refusal(StatusCode::BAD_REQUEST));
  };
  let host = bare(authority.host()).to_owned();
  let port = authority.port_u16().unwrap_or(80);
  let upstream = match open(&resolve, uri.to_string(), &host, port).await {
    Ok(upstream) => upstream,
    Err(Missed::Refused) => return Ok(refusal(StatusCode::FORBIDDEN)),
    Err(Missed::Unmet) => return Ok(refusal(StatusCode::BAD_GATEWAY)),
  };
  let Ok((mut sender, connection)) = hyper::client::conn::http1::handshake(TokioIo::new(upstream)).await
  else {
    return Ok(refusal(StatusCode::BAD_GATEWAY));
  };

  tokio::spawn(connection);

  // The request as the origin server should see it: the path alone, no proxy headers, and the connection
  // closed after the answer.
  let (mut parts, body) = request.into_parts();
  // An empty path is sent as "/", as RFC 9112 (§3.2.1) has a client send it.
  let path = uri.path_and_query().map_or("/", |path| path.as_str()).to_owned();
  let Ok(origin_form) = Uri::try_from(path) else {
    return Ok(refusal(StatusCode::BAD_REQUEST));
  };

  parts.uri = origin_form;
  for name in ["proxy-connection", "proxy-authorization", "connection", "keep-alive"] {
    parts.headers.remove(name);
  }
  parts.headers.insert(http::header::CONNECTION, HeaderValue::from_static("close"));

  match sender.send_request(Request::from_parts(parts, body)).await {
    Ok(answer) => Ok(answer.map(BodyExt::boxed)),
    Err(_) => Ok(refusal(StatusCode::BAD_GATEWAY)),
  }
}

/// A proxy on a free loopback port, every connection it makes placed by `resolve`.
pub async fn start(resolve: Resolver) -> std::io::Result<PinnedProxy> {
  let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
  let port = listener.local_addr()?.port();
  let serving = tokio::spawn(async move {
    // Every connection is held here, so stopping the proxy ends every one of them with it.
    let mut connections = JoinSet::new();

    loop {
      let Ok((client, _)) = listener.accept().await else {
        continue;
      };
      let resolve = resolve.clone();

      connections.spawn(async move {
        let service = service_fn(move |request| serve(request, resolve.clone()));
        let mut builder = hyper::server::conn::http1::Builder::new();

        // hyper's own default would end a connection whose request head is slow to come.
        builder.header_read_timeout(None);

        let _ = builder.serve_connection(TokioIo::new(client), service).with_upgrades().await;
      });

      while connections.try_join_next().is_some() {}
    }
  });

  Ok(PinnedProxy { port, serving })
}

/// What Chrome is told so that this proxy is its only road: every scheme through it, loopback included, and
/// no WebRTC UDP that would go around it.
pub(super) fn chrome_arguments(port: u16) -> Vec<String> {
  vec![
    format!("--proxy-server=http://127.0.0.1:{port}"),
    "--proxy-bypass-list=<-loopback>".into(),
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
  ]
}
