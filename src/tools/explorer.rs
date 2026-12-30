//! The `explorer` entries (docs/api.md, 「The explorer entries」): what a caller of the tool host reads of the
//! web — a raster picture, a page's head, a link's preview and the search engines' states — through the web
//! layer's checks, so
//! every outward request keeps them. Each is for the system alone: never shown to a session, and reached by the
//! tool host's `POST /tool-calls`.

use base64::Engine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::{
  Explorer, ImageSearchInput, ImageSearchOutput, LinkPreview, WebSearchInput, WebSearchOutput,
  engine_standing, is_markup, link_preview, page_head, picture_search,
};
use crate::store;
use crate::tool::{Answer, Content, Served, Session, Tool};
use crate::web::address::Check;
use crate::web::client::{decode, network};
use crate::web::jar::StoredCookie;
use crate::web::pacing::{Boxed, EngineHealth, Pacing, Recipe, StorePacing};
use crate::web::page_language::PageLanguage;
use crate::web::picture::{fetch_raster, raster};
use crate::web::search::SearchRoads;
use crate::web::search::settings::EngineSettings;

/// Every entry the executable answers, as its manifest declares them.
pub const TOOLS: &[&dyn Served] =
  &[&FetchRaster, &FetchPage, &PreviewLink, &SearchEngines, &SearchImages, &SearchWeb];

/// The store's pacing with its keys under one name, so the requests of one run's reading are paced together and
/// apart from every other's, across the processes its calls run in.
pub struct Paced {
  under: String,
  store: StorePacing,
}

impl Paced {
  pub fn new(under: &str, store: StorePacing) -> Self {
    Self {
      under: under.to_owned(),
      store,
    }
  }

  fn key(&self, key: &str) -> String {
    format!("{}/{key}", self.under)
  }
}

impl Pacing for Paced {
  fn reserve(&self, key: &str, interval_ms: u64, now: u64) -> Boxed<'_, u64> {
    let key = self.key(key);

    Box::pin(async move { self.store.reserve(&key, interval_ms, now).await })
  }

  fn defer(&self, key: &str, until_ms: u64, now: u64) -> Boxed<'_, ()> {
    let key = self.key(key);

    Box::pin(async move { self.store.defer(&key, until_ms, now).await })
  }

  fn take_turns(&self, engines: &[(String, u64)], within_ms: u64, now: u64) -> Boxed<'_, Vec<Option<u64>>> {
    let engines: Vec<(String, u64)> =
      engines.iter().map(|(key, interval_ms)| (self.key(key), *interval_ms)).collect();

    Box::pin(async move { self.store.take_turns(&engines, within_ms, now).await })
  }

  fn ease_interval(&self, engine: &str, from_ms: u64, to_ms: u64) -> Boxed<'_, ()> {
    self.store.ease_interval(engine, from_ms, to_ms)
  }

  fn health(&self, engine: &str) -> Boxed<'_, Option<EngineHealth>> {
    self.store.health(engine)
  }

  fn set_health(&self, health: EngineHealth) -> Boxed<'_, ()> {
    self.store.set_health(health)
  }

  fn recipe(&self, engine: &str) -> Boxed<'_, Option<Recipe>> {
    self.store.recipe(engine)
  }

  fn set_recipe(&self, recipe: Recipe) -> Boxed<'_, ()> {
    self.store.set_recipe(recipe)
  }

  fn cookies(&self, engine: &str, now: u64) -> Boxed<'_, Vec<StoredCookie>> {
    self.store.cookies(engine, now)
  }

  fn set_cookies(&self, engine: &str, cookies: Vec<StoredCookie>, now: u64) -> Boxed<'_, ()> {
    self.store.set_cookies(engine, cookies, now)
  }
}

// The store under the record's data root, or the refusal a call answers where the record names none.
fn store_of(session: &Session) -> Result<StorePacing, Answer> {
  session
    .data_root()
    .map(|root| StorePacing::new(store::place(&root)))
    .map_err(|why| Answer::refusal(format!("ERROR: {why}")))
}

// The page language under the session's data root.
fn page_language(session: &Session) -> Result<PageLanguage, Answer> {
  session
    .data_root()
    .map(|root| PageLanguage::under(&root))
    .map_err(|why| Answer::refusal(format!("ERROR: {why}")))
}

fn paced(session: &Session, pacing: &str) -> Result<Paced, Answer> {
  store_of(session).map(|store| Paced::new(pacing, store))
}

// An answer's schema as the protocol wants it, the object's schema alone, as an input's is written: the draft it
// was written to and the Rust type's own name say nothing a caller reads.
fn schema<T: JsonSchema>() -> Value {
  let mut schema = serde_json::to_value(schemars::schema_for!(T)).expect("a schema is JSON");

  if let Value::Object(fields) = &mut schema {
    fields.remove("$schema");
    fields.remove("title");
  }

  schema
}

fn structured(object: &impl Serialize) -> Answer {
  match serde_json::to_value(object) {
    Ok(object) => Answer::structured(object),
    Err(why) => Answer::failure(format!("the answer could not be written: {why}")),
  }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PacedInput {
  /// The address.
  address: String,
  /// Whose requests are paced together: one name for each run's reading.
  pacing: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RasterInput {
  /// The address.
  address: String,
  /// Whose requests are paced together: one name for each run's reading.
  pacing: String,
  /// A card's square, in pixels on a side: the picture is cut to a square from its middle, brought to at most
  /// this, never enlarged, and answered as JPEG; the picture as served where absent.
  #[serde(default)]
  square: Option<u32>,
}

/// The quality a card's picture is written at, on the JPEG encoder's scale of 1 to 100.
const CARD_QUALITY: u8 = 85;

/// The raster picture behind an address.
pub struct FetchRaster;

impl Tool for FetchRaster {
  const NAME: &'static str = "fetch_raster";
  const NAMESPACE: &'static str = "explorer";

  type Input = RasterInput;

  async fn call(&self, session: &Session, input: RasterInput) -> Answer {
    if input.square == Some(0) {
      return Answer::refusal("ERROR: The square is 0; it is at least 1.");
    }

    let pacing = match paced(session, &input.pacing) {
      Ok(pacing) => pacing,
      Err(refused) => return refused,
    };
    let language = match page_language(session) {
      Ok(language) => language,
      Err(refused) => return refused,
    };
    let image = match fetch_raster(&input.address, &pacing, &Check::default(), &*network(), &language).await
    {
      Ok(image) => image,
      Err(why) => return Answer::refusal(format!("ERROR: {}", why.message)),
    };

    match input.square {
      None => image_answer(&image.bytes, image.kind),
      Some(edge) => match raster::card(&image.bytes, edge, CARD_QUALITY) {
        Ok(card) => image_answer(&card.jpeg, "image/jpeg"),
        Err(why) => {
          Answer::refusal(format!("ERROR: The picture at {} does not read: {why}", input.address))
        }
      },
    }
  }
}

fn image_answer(bytes: &[u8], kind: &str) -> Answer {
  Answer {
    content: vec![Content::Image {
      data: base64::engine::general_purpose::STANDARD.encode(bytes),
      mime_type: kind.to_owned(),
    }],
    is_error: false,
    structured: None,
  }
}

/// A page's head as it was fetched.
#[derive(Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageHeadOutput {
  /// The address after every redirect.
  pub url: String,
  /// The content type as the server sent it.
  #[serde(rename = "type")]
  pub kind: String,
  /// The page decoded as its charset says, where it is markup; null otherwise.
  pub html: Option<String>,
}

/// The head of a page, for the preview of a document that cites it.
pub struct FetchPage;

impl Tool for FetchPage {
  const NAME: &'static str = "fetch_page";
  const NAMESPACE: &'static str = "explorer";

  type Input = PacedInput;

  fn output_schema() -> Option<Value> {
    Some(schema::<PageHeadOutput>())
  }

  async fn call(&self, session: &Session, input: PacedInput) -> Answer {
    let pacing = match paced(session, &input.pacing) {
      Ok(pacing) => pacing,
      Err(refused) => return refused,
    };
    let language = match page_language(session) {
      Ok(language) => language,
      Err(refused) => return refused,
    };
    let read = match page_head(&input.address, &pacing, &Check::default(), &*network(), &language).await {
      Ok(read) => read,
      Err(why) => return Answer::refusal(format!("ERROR: {}", why.message)),
    };

    if !(200..300).contains(&read.status) {
      return Answer::refusal(format!("ERROR: HTTP {} for {}", read.status, input.address));
    }

    // A page that is not markup has no head to read, and that is an answer rather than a failure.
    structured(&PageHeadOutput {
      html: is_markup(&read).then(|| decode(&read.bytes, &read.raw_content_type)),
      url: read.url,
      kind: read.raw_content_type,
    })
  }
}

/// A link's preview, read as a link previewer, for a card that shows it.
pub struct PreviewLink;

impl Tool for PreviewLink {
  const NAME: &'static str = "link_preview";
  const NAMESPACE: &'static str = "explorer";

  type Input = PacedInput;

  fn output_schema() -> Option<Value> {
    Some(schema::<LinkPreview>())
  }

  async fn call(&self, session: &Session, input: PacedInput) -> Answer {
    let pacing = match paced(session, &input.pacing) {
      Ok(pacing) => pacing,
      Err(refused) => return refused,
    };
    let language = match page_language(session) {
      Ok(language) => language,
      Err(refused) => return refused,
    };

    match link_preview(&input.address, &pacing, &Check::default(), &*network(), &language).await {
      Ok(preview) => structured(&preview),
      Err(why) => Answer::refusal(format!("ERROR: {}", why.error)),
    }
  }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

/// The search engines a search may query, with their states, and the rest each refusal costs.
#[derive(Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EnginesOutput {
  pub engines: Vec<EngineOutput>,
  pub cooldowns: Vec<CooldownOutput>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EngineOutput {
  pub name: String,
  pub category: String,
  /// The languages it answers, `*` for every one.
  pub languages: Vec<String>,
  /// `healthy`, `degraded`, `suspended`, or `unknown` where it has not been read.
  pub state: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reason: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub observed_at: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub suspended_until: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub elapsed_ms: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub result_count: Option<u64>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CooldownOutput {
  pub reason: String,
  pub ms: i64,
}

/// The search engines' states, in the roster's order, as the store last saw them.
pub struct SearchEngines;

impl Tool for SearchEngines {
  const NAME: &'static str = "search_engines";
  const NAMESPACE: &'static str = "explorer";

  type Input = NoInput;

  fn output_schema() -> Option<Value> {
    Some(schema::<EnginesOutput>())
  }

  async fn call(&self, session: &Session, _input: NoInput) -> Answer {
    let store = match store_of(session) {
      Ok(store) => store,
      Err(refused) => return refused,
    };
    let data_root = match session.data_root() {
      Ok(data_root) => data_root,
      Err(why) => return Answer::refusal(format!("ERROR: {why}")),
    };
    let standing = match engine_standing(&store, &EngineSettings::under(&data_root)).await {
      Ok(standing) => standing,
      Err(why) => return Answer::refusal(format!("ERROR: {}", why.error)),
    };
    let engines = standing
      .engines
      .into_iter()
      .map(|engine| EngineOutput {
        name: engine.name,
        category: engine.category,
        languages: engine.languages,
        state: engine.state,
        reason: engine.reason,
        observed_at: engine.observed_at,
        suspended_until: engine.suspended_until,
        elapsed_ms: engine.elapsed_ms,
        result_count: engine.result_count,
      })
      .collect();
    let cooldowns = standing
      .cooldowns
      .into_iter()
      .map(|cooldown| CooldownOutput {
        reason: cooldown.reason,
        ms: cooldown.rest_ms,
      })
      .collect();

    structured(&EnginesOutput { engines, cooldowns })
  }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageSearchAsk {
  /// The query.
  q: String,
  /// Whose requests are paced together: one name for each run's reading.
  pacing: String,
  /// The image engines to ask: each an engine's roster name or a category standing for its image engines;
  /// none for every image engine.
  #[serde(default)]
  engines: Vec<String>,
  /// How many pictures to answer, 1 to 30; 10 where absent.
  #[serde(default)]
  limit: Option<u32>,
  /// The results' language as a BCP 47 tag ("de", "pt-BR"); give it where known, else it is read from the query.
  #[serde(default)]
  language: Option<String>,
}

/// A picture search over the image engines, each hit's fields its source's own statement.
pub struct SearchImages;

impl Tool for SearchImages {
  const NAME: &'static str = "search_images";
  const NAMESPACE: &'static str = "explorer";

  type Input = ImageSearchAsk;

  fn output_schema() -> Option<Value> {
    Some(schema::<ImageSearchOutput>())
  }

  async fn call(&self, session: &Session, input: ImageSearchAsk) -> Answer {
    let pacing = match paced(session, &input.pacing) {
      Ok(pacing) => pacing,
      Err(refused) => return refused,
    };
    let data_root = match session.data_root() {
      Ok(data_root) => data_root,
      Err(why) => return Answer::refusal(format!("ERROR: {why}")),
    };
    let asked = ImageSearchInput {
      q: input.q,
      engines: input.engines,
      limit: input.limit,
      language: input.language,
    };
    let roads = SearchRoads {
      store: &pacing,
      check: &Check::default(),
      transport: &*network(),
      render: None,
      settings: &EngineSettings::under(&data_root),
    };

    match picture_search(&asked, &roads).await {
      Ok(found) => structured(&found),
      Err(why) => Answer::refusal(format!("ERROR: {}", why.error)),
    }
  }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WebSearchAsk {
  /// The query.
  query: String,
  /// How many hits to answer, 1 to 30; 10 where absent.
  #[serde(default)]
  count: Option<u32>,
  /// The results' language as a BCP 47 tag ("de", "pt-BR"); give it where known, else it is read from the query.
  #[serde(default)]
  language: Option<String>,
}

/// A search of the general engines for a program to read: each hit as fields, with the engines that did not
/// answer.
pub struct SearchWeb;

impl Tool for SearchWeb {
  const NAME: &'static str = "search_web";
  const NAMESPACE: &'static str = "explorer";

  type Input = WebSearchAsk;

  fn output_schema() -> Option<Value> {
    Some(schema::<WebSearchOutput>())
  }

  async fn call(&self, session: &Session, input: WebSearchAsk) -> Answer {
    let data_root = match session.data_root() {
      Ok(data_root) => data_root,
      Err(why) => return Answer::refusal(format!("ERROR: {why}")),
    };
    let asked = WebSearchInput {
      q: input.query,
      engines: Vec::new(),
      limit: input.count,
      language: input.language,
    };
    let client = Explorer::open(&data_root);
    let found = client.web_search(&asked).await;

    client.close().await;

    match found {
      Ok(found) => structured(&found),
      Err(why) => Answer::refusal(format!("ERROR: {}", why.error)),
    }
  }
}
