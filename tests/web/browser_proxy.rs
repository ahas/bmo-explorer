use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::net::TcpStream;

use bmo_explorer::web::browser::Passage;
use bmo_explorer::web::browser::proxy::*;
use bmo_explorer::web::browser::road::Road;

use crate::web::testing::{asked, met_with, outbound_proxy};

// An origin on loopback answering every request with what it was asked.
async fn origin() -> u16 {
  let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
  let port = listener.local_addr().unwrap().port();

  tokio::spawn(async move {
    loop {
      let (mut socket, _) = listener.accept().await.unwrap();

      tokio::spawn(async move {
        let mut asked = vec![0; 4_096];
        let read = socket.read(&mut asked).await.unwrap_or(0);
        let head = String::from_utf8_lossy(&asked[..read]).into_owned();
        let line = head.lines().next().unwrap_or("").to_owned();
        let answer =
          format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{line}", line.len());

        let _ = socket.write_all(answer.as_bytes()).await;
      });
    }
  });

  port
}

fn trusting() -> Resolver {
  Arc::new(|_| Box::pin(async { Ok(Passage::direct(Some("127.0.0.1".parse().unwrap()))) }))
}

fn refusing() -> Resolver {
  Arc::new(|_| Box::pin(async { Err("refused".to_owned()) }))
}

// The check every request answers with: the address that passed, and the road standing for it where one does.
fn passed(address: IpAddr, out: Option<Arc<Road>>) -> Resolver {
  Arc::new(move |_| {
    let road = out.clone();

    Box::pin(async move {
      Ok(Passage {
        address: Some(address),
        road,
      })
    })
  })
}

// A road out standing at a port, named and worded as an operator's file would name it.
fn road_at(proxy: u16, credentials: Option<(&str, &str)>) -> Arc<Road> {
  Arc::new(Road {
    proxy: on_loopback(proxy),
    credentials: credentials.map(|(user, word)| (user.to_owned(), word.to_owned())),
    resolver: None,
    ends_at: None,
  })
}

fn on_loopback(port: u16) -> SocketAddr {
  format!("127.0.0.1:{port}").parse().unwrap()
}

fn local() -> IpAddr {
  "127.0.0.1".parse().unwrap()
}

async fn ask(proxy: u16, head: &str) -> String {
  let mut socket = TcpStream::connect(("127.0.0.1", proxy)).await.unwrap();

  socket.write_all(head.as_bytes()).await.unwrap();

  let mut answer = Vec::new();
  let _ = tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut answer)).await;

  String::from_utf8_lossy(&answer).into_owned()
}

// A port nothing stands on, which is how a road that was set and does not answer is met.
async fn dead_port() -> u16 {
  let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();

  listener.local_addr().unwrap().port()
}

// Carried from packages/web/pinned-proxy.test.ts: sends a plain request as the origin sees it, on a connection that ends with the answer
#[tokio::test]
async fn a_plain_request_reaches_the_checked_address_with_its_path_alone() {
  let origin = origin().await;
  let proxy = start(trusting()).await.unwrap();
  let answer = ask(proxy.port, &format!("GET http://site.example:{origin}/a?b=1 HTTP/1.1\r\nhost: site.example\r\nproxy-connection: keep-alive\r\n\r\n")).await;

  assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
  assert!(answer.ends_with("GET /a?b=1 HTTP/1.1"), "{answer}");
}

// Carried from packages/web/pinned-proxy.test.ts: refuses what the check refuses, before connecting anywhere
#[tokio::test]
async fn a_name_the_check_refuses_is_never_connected_to() {
  let origin = origin().await;
  let proxy = start(refusing()).await.unwrap();

  assert!(
    ask(
      proxy.port,
      &format!("GET http://site.example:{origin}/ HTTP/1.1\r\nhost: site.example\r\n\r\n")
    )
    .await
    .starts_with("HTTP/1.1 403")
  );
  assert!(
    ask(
      proxy.port,
      &format!("CONNECT site.example:{origin} HTTP/1.1\r\nhost: site.example\r\n\r\n")
    )
    .await
    .starts_with("HTTP/1.1 403")
  );
}

// Carried from packages/web/pinned-proxy.test.ts: tunnels to the address the check answered, not to the name
#[tokio::test]
async fn a_tunnel_carries_bytes_both_ways_to_the_checked_address() {
  let origin = origin().await;
  let proxy = start(trusting()).await.unwrap();
  let mut socket = TcpStream::connect(("127.0.0.1", proxy.port)).await.unwrap();

  socket
    .write_all(
      format!("CONNECT site.example:{origin} HTTP/1.1\r\nhost: site.example:{origin}\r\n\r\n").as_bytes(),
    )
    .await
    .unwrap();

  let mut established = vec![0; 1_024];
  let read = socket.read(&mut established).await.unwrap();

  assert!(String::from_utf8_lossy(&established[..read]).starts_with("HTTP/1.1 200"));

  socket.write_all(b"GET /tunnelled HTTP/1.1\r\n\r\n").await.unwrap();

  let mut answer = Vec::new();
  let _ = tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut answer)).await;

  assert!(String::from_utf8_lossy(&answer).ends_with("GET /tunnelled HTTP/1.1"));
}

// Carried from packages/web/pinned-proxy.test.ts: answers a request it cannot read with a refusal
#[tokio::test]
async fn a_request_it_cannot_read_is_answered_with_a_refusal() {
  let proxy = start(trusting()).await.unwrap();

  assert!(
    ask(proxy.port, "GET /relative HTTP/1.1\r\nhost: x\r\n\r\n")
      .await
      .starts_with("HTTP/1.1 400")
  );
  assert!(ask(proxy.port, "NOT A REQUEST\r\n\r\n").await.starts_with("HTTP/1.1 400"));
}

// Carried from packages/web/pinned-proxy.test.ts: tells Chrome to send everything through it, loopback included
#[test]
fn chrome_is_told_the_proxy_is_its_only_road() {
  assert_eq!(
    chrome_arguments(9),
    [
      "--proxy-server=http://127.0.0.1:9",
      "--proxy-bypass-list=<-loopback>",
      "--force-webrtc-ip-handling-policy=disable_non_proxied_udp"
    ]
  );
}

#[tokio::test]
async fn a_plain_request_is_carried_by_the_road_out() {
  let origin = origin().await;
  let (proxy, stood) = outbound_proxy(on_loopback(origin), None).await;
  let carried = start(passed(local(), Some(road_at(proxy, None)))).await.unwrap();
  let answer = ask(
    carried.port,
    &format!("GET http://site.example:{origin}/a HTTP/1.1\r\nhost: site.example\r\n\r\n"),
  )
  .await;

  // The page came back, and it came back by the road: the place the road was told to reach is the address the
  // check passed, and it is the road that was met at all.
  assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
  assert!(answer.ends_with("GET /a HTTP/1.1"), "{answer}");
  assert_eq!(asked(&stood), vec![format!("127.0.0.1:{origin}")]);
}

#[tokio::test]
async fn a_tunnel_is_carried_by_the_road_out() {
  let origin = origin().await;
  let (proxy, stood) = outbound_proxy(on_loopback(origin), None).await;
  let carried = start(passed(local(), Some(road_at(proxy, None)))).await.unwrap();
  let mut socket = TcpStream::connect(("127.0.0.1", carried.port)).await.unwrap();

  socket
    .write_all(
      format!("CONNECT site.example:{origin} HTTP/1.1\r\nhost: site.example:{origin}\r\n\r\n").as_bytes(),
    )
    .await
    .unwrap();

  let mut established = vec![0; 1_024];
  let read = socket.read(&mut established).await.unwrap();

  assert!(String::from_utf8_lossy(&established[..read]).starts_with("HTTP/1.1 200"));

  socket.write_all(b"GET /by_road HTTP/1.1\r\n\r\n").await.unwrap();

  let mut answer = Vec::new();
  let _ = tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut answer)).await;

  assert!(String::from_utf8_lossy(&answer).ends_with("GET /by_road HTTP/1.1"));
  assert_eq!(asked(&stood), vec![format!("127.0.0.1:{origin}")]);
}

#[tokio::test]
async fn the_road_is_met_with_the_name_and_word_its_file_names() {
  let origin = origin().await;
  let (proxy, stood) =
    outbound_proxy(on_loopback(origin), Some(("tester".to_owned(), "opened".to_owned()))).await;
  let carried = start(passed(local(), Some(road_at(proxy, Some(("tester", "opened")))))).await.unwrap();

  assert!(
    ask(
      carried.port,
      &format!("GET http://site.example:{origin}/ HTTP/1.1\r\nhost: site.example\r\n\r\n")
    )
    .await
    .starts_with("HTTP/1.1 200")
  );
  assert_eq!(met_with(&stood), vec![Some(("tester".to_owned(), "opened".to_owned()))]);
}

#[tokio::test]
async fn a_road_met_with_a_pair_it_did_not_ask_for_fails_the_read() {
  let origin = origin().await;
  let (proxy, stood) =
    outbound_proxy(on_loopback(origin), Some(("tester".to_owned(), "opened".to_owned()))).await;
  let carried = start(passed(local(), Some(road_at(proxy, Some(("tester", "other")))))).await.unwrap();

  assert!(
    ask(
      carried.port,
      &format!("GET http://site.example:{origin}/ HTTP/1.1\r\nhost: site.example\r\n\r\n")
    )
    .await
    .starts_with("HTTP/1.1 502")
  );
  // It was met with the pair the file names, and none other was made up on the way.
  assert_eq!(met_with(&stood), vec![Some(("tester".to_owned(), "other".to_owned()))]);
}

#[tokio::test]
async fn a_road_that_does_not_stand_fails_the_read_rather_than_going_out_directly() {
  let origin = origin().await;
  let dead = dead_port().await;
  let carried = start(passed(local(), Some(road_at(dead, None)))).await.unwrap();

  // The road was set and does not answer. Sent out the machine's own road instead, both of these would have
  // been answered with a page by the origin standing at that same port.
  assert!(
    ask(
      carried.port,
      &format!("GET http://site.example:{origin}/ HTTP/1.1\r\nhost: site.example\r\n\r\n")
    )
    .await
    .starts_with("HTTP/1.1 502")
  );
  assert!(
    ask(
      carried.port,
      &format!("CONNECT site.example:{origin} HTTP/1.1\r\nhost: site.example\r\n\r\n")
    )
    .await
    .starts_with("HTTP/1.1 502")
  );
}
