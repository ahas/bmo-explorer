use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use bmo_explorer::client::Explorer;
use bmo_explorer::tool::{DATA_ROOT_VARIABLE, Session};
use bmo_explorer::web::address::{Check, Lookup, web_url};
use bmo_explorer::web::browser::UrlGuard;
use bmo_explorer::web::browser::road::{FILE, PLACE_VARIABLE, Roads, guard};
use bmo_explorer::web::clock::StandingClock;
use bmo_explorer::web::error::Failure;
use bmo_explorer::web_helper::run::WebRun;

use crate::web::testing::{named, resolver};

const AT: u64 = 1_000_000;
const PROXY: &str = "127.0.0.1:1080";
const PUBLIC: &str = "93.184.216.34";
const REFUSED: &str = "127.0.0.1";

// The check a road is read through: names the test answers for it, on a clock the test holds still.
fn checking(lookup: Arc<dyn Lookup>) -> Check {
  Check {
    allow_private: false,
    lookup,
    clock: StandingClock::at(AT),
  }
}

// A road file stood up for one test, with the folder it stands in kept alive until the test is done.
fn file(words: &str) -> (tempfile::TempDir, Roads) {
  let folder = tempfile::tempdir().unwrap();
  let place = folder.path().join(FILE);

  std::fs::write(&place, words).unwrap();

  (folder, Roads::at(place))
}

// A road as its operator writes it: the proxy it stands on, the pair it is met with, the resolver names are
// asked at, and the moment it is over.
fn written(
  proxy: &str,
  credentials: Option<(&str, &str)>,
  resolver: Option<&str>,
  ends_at: Option<u64>,
) -> String {
  let mut words = format!("proxy = \"{proxy}\"\n");

  if let Some((user, password)) = credentials {
    words.push_str(&format!("user = \"{user}\"\npassword = \"{password}\"\n"));
  }

  if let Some(resolver) = resolver {
    words.push_str(&format!("resolver = \"{resolver}\"\n"));
  }

  if let Some(ends_at) = ends_at {
    words.push_str(&format!("ends_at = {ends_at}\n"));
  }

  words
}

// The number a stand-in resolver of this test stands at.
fn at(port: u16) -> String {
  format!("127.0.0.1:{port}")
}

// A resolver a road must never fall back to: it says so in its own answer where it was asked at all.
struct Never;

impl Lookup for Never {
  fn lookup<'a>(
    &'a self,
    _: &'a str,
  ) -> Pin<Box<dyn Future<Output = Result<Vec<IpAddr>, String>> + Send + 'a>> {
    Box::pin(async { Err("the check's own resolver was asked where a road named another".to_owned()) })
  }
}

// The check's own resolver, answering one number for every name.
struct Always(IpAddr);

impl Lookup for Always {
  fn lookup<'a>(
    &'a self,
    _: &'a str,
  ) -> Pin<Box<dyn Future<Output = Result<Vec<IpAddr>, String>> + Send + 'a>> {
    let found = self.0;

    Box::pin(async move { Ok(vec![found]) })
  }
}

// One name a stand-in resolver knows, and nothing else.
fn known(name: &str, answers: Vec<IpAddr>) -> HashMap<String, Vec<IpAddr>> {
  let mut known = HashMap::new();

  known.insert(name.to_owned(), answers);
  known
}

fn public() -> IpAddr {
  PUBLIC.parse().unwrap()
}

fn refused_address() -> IpAddr {
  REFUSED.parse().unwrap()
}

async fn refused(pass: &UrlGuard, url: &str) -> Failure {
  pass(url.to_owned()).await.unwrap_err().kind
}

#[test]
fn a_machine_no_one_has_set_a_road_on_has_no_road() {
  assert!(Roads::default().standing(AT).unwrap().is_none());
}

#[test]
fn a_file_that_is_not_there_is_no_road() {
  let folder = tempfile::tempdir().unwrap();

  assert!(Roads::at(folder.path().join(FILE)).standing(AT).unwrap().is_none());
}

#[test]
fn a_road_stands_until_its_own_end_goes_by() {
  let (_folder, roads) =
    file(&written(PROXY, Some(("tester", "opened")), Some("127.0.0.1:15353"), Some(AT + 60_000)));
  let standing = roads.standing(AT).unwrap().unwrap();

  assert_eq!(standing.proxy.to_string(), PROXY);
  assert_eq!(
    standing.credentials,
    Some(("tester".to_owned(), "opened".to_owned())),
    "the pair the file names"
  );
  assert_eq!(standing.resolver.map(|one| one.to_string()), Some("127.0.0.1:15353".to_owned()));

  // Its own end is its end: whoever set it is never asked to come back and take the file away first.
  assert!(roads.standing(AT + 60_000).unwrap().is_none());
  assert!(roads.standing(AT + 61_000).unwrap().is_none());
}

#[test]
fn a_road_without_an_end_stands_until_its_file_is_taken_away() {
  let (folder, roads) = file(&written(PROXY, None, None, None));

  assert!(roads.standing(AT).unwrap().is_some());
  assert!(roads.standing(AT + 10_000_000).unwrap().is_some());

  std::fs::remove_file(folder.path().join(FILE)).unwrap();

  assert!(roads.standing(AT).unwrap().is_none());
}

#[test]
fn a_file_that_is_there_and_is_not_a_road_fails_the_read() {
  for (words, why) in [
    ("proxy = ".to_owned(), "half a line"),
    (
      written(PROXY, None, None, None) + "resovler = \"127.0.0.1:53\"\n",
      "a key the road does not have",
    ),
    (written(PROXY, None, None, None) + "user = \"tester\"\n", "a name without its word"),
    (written(PROXY, None, None, None) + "password = \"opened\"\n", "a word without its name"),
    (written("nowhere", None, None, None), "a proxy that is not an address"),
    (
      written(PROXY, None, Some("fifteen thirty five"), None),
      "a resolver that is not an address",
    ),
    (written("1080", None, None, None), "a port with no address beside it"),
  ] {
    let (_folder, roads) = file(&words);

    assert_eq!(roads.standing(AT).unwrap_err().kind, Failure::Transport, "{why}");
  }
}

#[tokio::test]
async fn names_are_asked_of_the_road_s_own_resolver() {
  let (resolver, asked) = resolver(known("site.example", vec![public()])).await;
  let (_folder, roads) = file(&written(PROXY, None, Some(&at(resolver)), None));
  let pass = guard(&checking(Arc::new(Never)), roads);
  let passed = pass("https://site.example/".to_owned()).await.unwrap();

  assert_eq!(passed.address, Some(public()));
  assert!(passed.road.is_some(), "the connection is handed to the road");
  assert_eq!(named(&asked), ["site.example", "site.example"], "both shapes of number were asked");
}

#[tokio::test]
async fn a_road_without_a_resolver_of_its_own_is_asked_of_the_check_s_own() {
  let (_folder, roads) = file(&written(PROXY, None, None, None));
  let pass = guard(&checking(Arc::new(Always(public()))), roads);
  let passed = pass("https://site.example/".to_owned()).await.unwrap();

  assert_eq!(passed.address, Some(public()));
  assert!(passed.road.is_some(), "the connection is handed to the road all the same");
}

#[tokio::test]
async fn every_address_the_road_resolver_answers_is_still_checked() {
  for (answers, what) in [
    (vec![public(), refused_address()], "a public number beside a refused one"),
    (vec![refused_address()], "a refused number alone"),
    (vec![refused_address(), public()], "the same pair the other way round"),
  ] {
    let (resolver, _) = resolver(known("site.example", answers)).await;
    let (_folder, roads) = file(&written(PROXY, None, Some(&at(resolver)), None));
    let pass = guard(&checking(Arc::new(Never)), roads);

    assert_eq!(
      refused(&pass, "https://site.example/").await,
      Failure::UnsafeAddress,
      "{what} is refused over a road as it is without one"
    );
  }
}

#[tokio::test]
async fn a_name_the_road_resolver_has_nothing_for_fails_the_read() {
  let (resolver, _) = resolver(HashMap::new()).await;
  let (_folder, roads) = file(&written(PROXY, None, Some(&at(resolver)), None));
  let pass = guard(&checking(Arc::new(Never)), roads);

  assert_eq!(
    refused(&pass, "https://gone.example/").await,
    Failure::Transport,
    "a name with nowhere to go fails the read rather than standing for a page"
  );
}

#[tokio::test]
async fn a_road_whose_resolver_does_not_stand_fails_the_read() {
  let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
  let dead = listener.local_addr().unwrap().port();
  drop(listener);

  let (_folder, roads) = file(&written(PROXY, None, Some(&at(dead)), None));
  let pass = guard(&checking(Arc::new(Never)), roads);
  let why = pass("https://site.example/".to_owned()).await.unwrap_err();

  assert_eq!(why.kind, Failure::Transport);
  assert!(why.message.contains("did not answer"), "{}", why.message);
}

#[tokio::test]
async fn a_request_with_no_road_file_goes_out_as_the_machine_does() {
  let folder = tempfile::tempdir().unwrap();
  let pass = guard(&checking(Arc::new(Always(public()))), Roads::at(folder.path().join(FILE)));
  let passed = pass("https://site.example/".to_owned()).await.unwrap();

  assert_eq!(passed.address, Some(public()));
  assert!(passed.road.is_none(), "no road was set, so none is handed to");
}

#[tokio::test]
async fn a_road_put_or_taken_away_between_requests_takes_hold_without_a_restart() {
  let folder = tempfile::tempdir().unwrap();
  let place = folder.path().join(FILE);
  let pass = guard(&checking(Arc::new(Always(public()))), Roads::at(&place));

  assert!(pass("https://site.example/".to_owned()).await.unwrap().road.is_none());

  std::fs::write(&place, written(PROXY, None, None, None)).unwrap();

  assert!(pass("https://site.example/".to_owned()).await.unwrap().road.is_some());

  std::fs::remove_file(&place).unwrap();

  assert!(pass("https://site.example/".to_owned()).await.unwrap().road.is_none());

  // An end gone by is the same as the file taken away, and needs no one to come back for it.
  std::fs::write(&place, written(PROXY, None, None, Some(AT))).unwrap();

  assert!(pass("https://site.example/".to_owned()).await.unwrap().road.is_none());
}

#[tokio::test]
async fn the_road_meets_a_browser_s_check_and_no_other_read() {
  let (resolver, asked) = resolver(known("site.example", vec![public()])).await;
  let (_folder, roads) = file(&written(PROXY, None, Some(&at(resolver)), None));
  let check = checking(Arc::new(Always(public())));

  // The direct client's own read of that address, with the operator's file standing beside it: the read is
  // answered, and nothing of the road is asked on its way.
  let direct = check.resolve(&web_url("https://site.example/").unwrap()).await.unwrap();

  assert_eq!(direct.address, Some(public()));
  assert!(named(&asked).is_empty(), "a read that is not a browser's never asks the road");

  // The browser's check of the same address asks it, and is handed the road with the answer.
  let pass = guard(&check, roads);
  let passed = pass("https://site.example/".to_owned()).await.unwrap();

  assert!(passed.road.is_some(), "a browser's request is handed to the road");
  assert_eq!(named(&asked), ["site.example", "site.example"], "only now was the road asked");
}

// What a road is met with. However a file is refused, none of these words stand in the answer.
const SECRET: &str = "opensesame";
const NUMBER: &str = "12345";

#[test]
fn a_file_that_is_not_read_as_a_road_says_where_it_stopped_and_never_what_stands_there() {
  for (words, where_it_stopped) in [
    (
      format!(
        r#"proxy = "{PROXY}"
password = "{SECRET}
"#
      ),
      "line 2",
    ),
    (
      format!(
        r#"proxy = "{PROXY}"
resovler = "{SECRET}"
"#
      ),
      "`resovler` is not a key the road has",
    ),
    (
      format!(
        r#"[road]
proxy = "{PROXY}"
"#
      ),
      "`road` is not a key the road has",
    ),
    (
      format!(
        r#"password = "{SECRET}"
"#
      ),
      "`proxy` is missing",
    ),
    (
      format!(
        r#"proxy = "{PROXY}"
password = {NUMBER}
"#
      ),
      "`password` is not written as text",
    ),
    (
      format!(
        r#"proxy = "{PROXY}"
ends_at = "{SECRET}"
"#
      ),
      "`ends_at` is not written as a moment",
    ),
    (
      format!(
        r#"proxy = "{PROXY}"
ends_at = -1
"#
      ),
      "`ends_at` is not written as a moment",
    ),
  ] {
    let (_folder, roads) = file(&words);
    let why = roads.standing(AT).unwrap_err().message;

    assert!(why.contains(where_it_stopped), "{where_it_stopped} is said of the file: {why}");
    assert!(why.contains(FILE), "the file itself is named: {why}");

    for word in [SECRET, NUMBER] {
      assert!(!why.contains(word), "what stands in the file is said back in no refusal: {why}");
    }
  }
}

/// A session record reading under one data root, with any variable of the operator's laid over it.
fn record(root: &Path, named: &[(&str, &str)]) -> Session {
  let mut variables = BTreeMap::new();

  variables.insert(DATA_ROOT_VARIABLE.to_owned(), root.display().to_string());

  for (key, value) in named {
    variables.insert((*key).to_owned(), (*value).to_owned());
  }

  Session {
    holder_name: "worker".into(),
    variables,
    ..Session::default()
  }
}

/// A data root with the operator's file standing in this repository's folder of it.
fn rooted(words: &str) -> tempfile::TempDir {
  let root = tempfile::tempdir().unwrap();
  let folder = root.path().join("explorer");

  std::fs::create_dir_all(&folder).unwrap();
  std::fs::write(folder.join(FILE), words).unwrap();

  root
}

/// A browser's request to an address that needs no name asked: the reading stands on the real resolver, and the
/// check answers an address written in the URL itself without asking anyone.
const ADDRESSED: &str = "http://93.184.216.34/";

#[test]
fn a_data_root_s_road_file_stands_in_its_folder_under_the_variable_s_place() {
  let root = tempfile::tempdir().unwrap();
  let in_the_folder = root.path().join("explorer").join(FILE);

  assert_eq!(Roads::under(root.path(), None::<String>).place, Some(in_the_folder.clone()));

  // A variable that names nothing leaves the file of the root, as a machine with it unset has it.
  assert_eq!(Roads::under(root.path(), Some(String::new())).place, Some(in_the_folder));
  assert_eq!(
    Roads::under(root.path(), Some("/operator/own/place.toml")).place,
    Some(PathBuf::from("/operator/own/place.toml")),
    "the variable is over the root"
  );
}

#[tokio::test]
async fn a_record_that_names_its_own_data_root_finds_the_road_set_there() {
  let root = rooted(&written(PROXY, None, None, None));
  let run = WebRun::open(&record(root.path(), &[])).unwrap();
  let passed = run.session.guard()(ADDRESSED.to_owned()).await.unwrap();

  assert!(
    passed.road.is_some(),
    "the road read is the one under the root the record names, wherever the process's own root stands"
  );
}

#[tokio::test]
async fn a_record_s_variable_naming_the_road_file_is_read_over_its_root() {
  let root = rooted("proxy = \"no address at all\"\n");
  let elsewhere = tempfile::tempdir().unwrap();
  let place = elsewhere.path().join(FILE);

  std::fs::write(&place, written(PROXY, None, None, None)).unwrap();

  let named = place.display().to_string();
  let run = WebRun::open(&record(root.path(), &[(PLACE_VARIABLE, named.as_str())])).unwrap();
  let passed = run.session.guard()(ADDRESSED.to_owned()).await.unwrap();

  assert!(
    passed.road.is_some(),
    "the file the variable names is read, and not the root's un-readable one"
  );
}

#[tokio::test]
async fn a_command_that_names_its_own_data_root_finds_the_road_set_there() {
  let root = rooted(&written(PROXY, None, None, None));
  // The variable naming the file outright is the process's own, and this test's root is not where it stands.
  let client = Explorer::open(root.path());
  let passed = client.session().guard()(ADDRESSED.to_owned()).await.unwrap();

  assert!(
    passed.road.is_some(),
    "a reading a command stands up on a root reads its road under that root"
  );
}

#[tokio::test]
async fn a_root_with_no_road_file_leaves_the_browser_to_go_out_as_the_machine_does() {
  let root = tempfile::tempdir().unwrap();
  let run = WebRun::open(&record(root.path(), &[])).unwrap();
  let passed = run.session.guard()(ADDRESSED.to_owned()).await.unwrap();

  assert!(passed.road.is_none(), "no file stands under the root, so no road is asked for");
}
