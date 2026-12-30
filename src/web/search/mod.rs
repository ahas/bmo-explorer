//! The web search (docs/web-access.md, 「Search engines」): the engines of the asked category asked at once,
//! each through its own road, until the answers in hand are enough; the answers measured against the query,
//! listed the engines naming the query's language first and mixed one from each engine in turn, and the health
//! of every engine that answered or failed written down.

mod answer;
pub mod engine;
pub mod engines;
pub mod language;
pub mod roster;
pub mod settings;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::stream::FuturesUnordered;
use futures_util::{FutureExt, StreamExt};
use tokio::sync::Notify;

use crate::web::address::Check;
use crate::web::browser::{FetchOptions, InLine};
use crate::web::client::Transport;
use crate::web::error::{Failure, WebError, WebResult};
use crate::web::pacing::{EngineHealth, EngineState, Pacing, store_failure};
use engine::{
  Asked, Engine, EngineQuery, EngineRoads, Found, Outcome, Render, ask_engine, engine_key, rest_ms,
};
use language::{Declaration, Language};
use settings::EngineSettings;

pub use answer::{
  DEFAULT_SEARCH_COUNT, Hit, ImageResults, Licence, MAX_SEARCH_COUNT, Picture, SearchResults,
  render_search_results,
};
pub const SEARCH_ENGINE_INTERVAL_MS: u64 = 2_000;

/// Every engine, in the order the roster of the shared policy names them. Adding an engine is writing its
/// module and naming it here; nothing else anywhere is told about it.
pub const ENGINES: [&dyn Engine; 13] = [
  &engines::DuckDuckGo,
  &engines::ZapMeta,
  &engines::Yandex,
  &engines::NAVER,
  &engines::DAUM,
  &engines::BingNews,
  &engines::NAVER_NEWS,
  &engines::DAUM_NEWS,
  &engines::Openverse,
  &engines::WikimediaCommons,
  &engines::Unsplash,
  &engines::GitHub,
  &engines::StackOverflow,
];

/// The engines of one category, in roster order.
pub fn engines_for(category: &str) -> Vec<&'static dyn Engine> {
  ENGINES
    .iter()
    .copied()
    .filter(|one| engine::declared(one.name()).category == category)
    .collect()
}

/// The image engines this build asks, in roster order.
pub fn image_engine_names() -> Vec<&'static str> {
  ENGINES
    .iter()
    .filter(|engine| engine.image_source().is_some())
    .map(|engine| engine.name())
    .collect()
}

/// The image engines a search names, in roster order: an engine by its roster name, a category by every image
/// engine of it, and none for every image engine; or the name that is no image engine's and no category
/// holding one.
pub fn image_engines_named(asked: &[String]) -> Result<Vec<&'static str>, String> {
  let image = image_engine_names();

  if asked.is_empty() {
    return Ok(image);
  }

  let mut wanted: Vec<&'static str> = Vec::new();

  for name in asked.iter().map(|name| name.trim()) {
    let standing: Vec<&'static str> = image
      .iter()
      .copied()
      .filter(|engine| *engine == name || engine::declared(engine).category == name)
      .collect();

    if standing.is_empty() {
      return Err(format!(
        "No image engine or category is named {name:?}; the image engines are {}.",
        image.join(", ")
      ));
    }

    wanted.extend(standing);
  }

  Ok(image.into_iter().filter(|engine| wanted.contains(engine)).collect())
}

/// One search asked.
pub struct Search<'a> {
  pub query: &'a str,
  pub count: Option<usize>,
  pub language: Option<&'a str>,
  pub category: Option<&'a str>,
  pub engine_interval_ms: Option<u64>,
  /// The engines to ask by their roster names, in place of the category's; the category's where it is empty.
  pub engines: &'a [&'a str],
  /// The names the caller gave. An engine among them is asked whatever its languages.
  pub named: &'a [&'a str],
}

/// What a search is asked through.
pub struct SearchRoads<'a> {
  pub store: &'a dyn Pacing,
  pub check: &'a Check,
  pub transport: &'a dyn Transport,
  pub render: Option<Render>,
  pub settings: &'a EngineSettings,
}

fn cjk_or_hangul(c: char) -> bool {
  matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')
}

/// The terms of the query an answer would have to carry: the query cut at everything that is not a letter or
/// a digit, each term looked for as it stands — Latin runs of three characters and more, Korean, Japanese and
/// Chinese words of two and more.
pub fn search_terms(query: &str) -> Vec<String> {
  let mut seen = HashSet::new();

  query
    .to_lowercase()
    .split(|c: char| !c.is_alphanumeric())
    .filter(|term| !term.is_empty())
    .filter(|term| {
      if term.chars().any(cjk_or_hangul) {
        term.chars().count() >= 2
      } else {
        term.chars().count() >= 3
      }
    })
    .filter(|term| seen.insert(term.to_string()))
    .map(str::to_owned)
    .collect()
}

/// Whether an answer carrying these lines is off the query, by the terms it carries. The words that decided
/// it, or nothing.
fn off_topic_terms(query: &str, haystacks: &[String]) -> Option<String> {
  let terms = search_terms(query);

  if terms.len() < 2 || haystacks.is_empty() {
    return None;
  }

  let haystacks: Vec<String> = haystacks.iter().map(|text| text.to_lowercase()).collect();
  let carried = terms
    .iter()
    .filter(|term| haystacks.iter().any(|text| text.contains(term.as_str())))
    .count();

  (carried * 2 < terms.len()).then(|| {
    format!(
      "answered {} results carrying {carried} of the query's {} terms",
      haystacks.len(),
      terms.len()
    )
  })
}

/// Where an engine stands for a search's language, the better one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
  /// It names the language.
  Named,
  /// It answers every language.
  Every,
  /// Neither.
  Other,
}

fn standing(declared: &[Declaration], language: Option<&Language>) -> Standing {
  if language.is_some_and(|language| declared.iter().any(|one| one.names(language))) {
    Standing::Named
  } else if declared.iter().any(Declaration::every) {
    Standing::Every
  } else {
    Standing::Other
  }
}

/// One hit from each answering engine in turn, so one engine's first page never pushes every other engine's
/// answer past the count.
pub fn interleave_hits(answered: &[Vec<Hit>], count: usize) -> Vec<Hit> {
  interleave(answered, count, |hit| hit.url.as_str())
}

/// The pictures of every answering engine, one from each in turn, deduplicated by their direct address.
pub fn interleave_images(answered: &[Vec<Picture>], count: usize) -> Vec<Picture> {
  interleave(answered, count, |image| image.url.as_str())
}

fn interleave<T: Clone>(answered: &[Vec<T>], count: usize, address: impl Fn(&T) -> &str) -> Vec<T> {
  let mut found = Vec::new();
  let mut seen = HashSet::new();
  let mut rank = 0;

  while found.len() < count && answered.iter().any(|list| rank < list.len()) {
    for list in answered {
      let Some(one) = list.get(rank) else {
        continue;
      };

      if !seen.insert(address(one).to_owned()) {
        continue;
      }

      found.push(one.clone());

      if found.len() == count {
        break;
      }
    }

    rank += 1;
  }

  found
}

async fn observed(store: &dyn Pacing, health: EngineHealth) -> WebResult<EngineHealth> {
  let health = EngineHealth {
    reason: health.reason.map(|reason| reason.chars().take(500).collect()),
    ..health
  };

  store.set_health(health.clone()).await.map_err(store_failure)?;
  Ok(health)
}

// An instant written as ISO 8601 in UTC, to the millisecond, as a resting engine's end is named.
fn iso(ms: u64) -> String {
  chrono::DateTime::from_timestamp_millis(i64::try_from(ms).unwrap_or(i64::MAX))
    .map_or_else(String::new, |at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// One search: the engines of the category asked, and what came of each.
pub async fn search_web(search: &Search<'_>, roads: &SearchRoads<'_>) -> WebResult<SearchResults> {
  let count = search.count.unwrap_or(DEFAULT_SEARCH_COUNT).clamp(1, MAX_SEARCH_COUNT);
  let category = search
    .category
    .map(str::trim)
    .filter(|category| !category.is_empty())
    .unwrap_or("general");
  let roster = roster_for(search, category);

  if roster.is_empty() {
    return Err(WebError::new(format!("Unsupported search category: {category}"), Failure::Transport));
  }

  let all = ask_all(roster, search, roads, Asked::Text).await?;

  Ok(SearchResults {
    hits: interleave_hits(&all.text, count),
    unresponsive: all.unresponsive,
    off_topic: all.off_topic,
    health: all.health,
  })
}

/// One picture search: the image engines asked, each picture answered as the fields its source states.
pub async fn search_images(search: &Search<'_>, roads: &SearchRoads<'_>) -> WebResult<ImageResults> {
  let count = search.count.unwrap_or(DEFAULT_SEARCH_COUNT).clamp(1, MAX_SEARCH_COUNT);
  let category = search
    .category
    .map(str::trim)
    .filter(|category| !category.is_empty())
    .unwrap_or("images");
  let roster: Vec<&'static dyn Engine> = roster_for(search, category)
    .into_iter()
    .filter(|engine| engine.image_source().is_some())
    .collect();

  if roster.is_empty() {
    return Err(WebError::new(
      format!("Unsupported image search: {category} names no image engine"),
      Failure::Transport,
    ));
  }

  let all = ask_all(roster, search, roads, Asked::Images).await?;

  Ok(ImageResults {
    images: interleave_images(&all.images, count),
    unresponsive: all.unresponsive,
    off_topic: all.off_topic,
    health: all.health,
  })
}

/// The engines a search asks, in roster order: the category's, or the ones it names.
fn roster_for(search: &Search<'_>, category: &str) -> Vec<&'static dyn Engine> {
  if search.engines.is_empty() {
    engines_for(category)
  } else {
    ENGINES.iter().copied().filter(|one| search.engines.contains(&one.name())).collect()
  }
}

#[derive(Default)]
struct AskAll {
  text: Vec<Vec<Hit>>,
  images: Vec<Vec<Picture>>,
  unresponsive: Vec<String>,
  off_topic: Vec<String>,
  health: Vec<EngineHealth>,
}

/// What a search has of one engine of its roster.
struct Seen {
  health: EngineHealth,
  unresponsive: Option<String>,
  off_topic: Option<String>,
  text: Vec<Hit>,
  images: Vec<Picture>,
}

impl Seen {
  // An engine that gave this search nothing to list and nothing against it.
  fn nothing(health: EngineHealth) -> Self {
    Self {
      health,
      unresponsive: None,
      off_topic: None,
      text: Vec::new(),
      images: Vec::new(),
    }
  }

  fn unanswered(health: EngineHealth, why: String) -> Self {
    Self {
      unresponsive: Some(why),
      ..Self::nothing(health)
    }
  }

  fn found(&self) -> bool {
    !self.text.is_empty() || !self.images.is_empty()
  }
}

async fn health_now(store: &dyn Pacing, name: &str) -> WebResult<EngineHealth> {
  Ok(
    store
      .health(name)
      .await
      .map_err(store_failure)?
      .unwrap_or_else(|| EngineHealth::unknown(name)),
  )
}

// Why an engine is not asked while it rests; none where it does not.
fn resting(health: &EngineHealth, now: u64) -> Option<String> {
  let until = health.suspended_until.filter(|until| *until > now)?;

  (health.state == EngineState::Suspended).then(|| {
    format!(
      "{} (resting until {} after {})",
      health.engine,
      iso(until),
      health.reason.as_deref().unwrap_or("a failure")
    )
  })
}

// What an engine's answer, or its want of one, means to the search that asked `query`.
fn judge(name: &str, query: &str, outcome: Outcome, now: u64) -> Seen {
  let health = |state, reason, elapsed_ms, result_count, suspended_until| EngineHealth {
    engine: name.to_owned(),
    state,
    reason,
    observed_at: Some(now),
    suspended_until,
    elapsed_ms: Some(elapsed_ms),
    result_count,
  };

  match outcome {
    Outcome::Failed { reason, elapsed_ms } => {
      let why = format!("{name} ({reason})");
      // A failure of the ordinary kind rests the engine briefly.
      let until = now + rest_ms(None, false);

      Seen::unanswered(health(EngineState::Suspended, Some(reason), elapsed_ms, None, Some(until)), why)
    }
    Outcome::Refused {
      diagnosis,
      tried,
      after_browser,
      retry_after_ms,
      elapsed_ms,
    } => {
      let reason = format!(
        "{}: {}; tried {}",
        diagnosis.cause.name(),
        diagnosis.evidence,
        tried.map_or("nothing — no remedy on this road", |remedy| remedy.name())
      );
      let why = format!("{name} ({reason})");
      let until = now + rest_ms(Some(diagnosis.cause), after_browser).max(retry_after_ms.unwrap_or(0));

      Seen::unanswered(health(EngineState::Suspended, Some(reason), elapsed_ms, Some(0), Some(until)), why)
    }
    Outcome::Answered {
      found,
      elapsed_ms,
      remedy,
      diagnosis,
    } => {
      let (carried, text, images) = match found {
        Found::Text(hits) => {
          let found: Vec<Hit> = hits
            .into_iter()
            .map(|hit| Hit {
              title: hit.title,
              url: hit.url,
              snippet: hit.snippet,
              engine: name.to_owned(),
            })
            .collect();
          let carried: Vec<String> =
            found.iter().map(|hit| format!("{} {} {}", hit.title, hit.url, hit.snippet)).collect();

          (carried, found, Vec::new())
        }
        Found::Images(images) => {
          let found: Vec<Picture> = images
            .into_iter()
            .map(|image| Picture {
              url: image.url,
              page_url: image.page_url,
              title: image.title,
              creator: image.creator,
              publisher: image.publisher,
              width: image.width,
              height: image.height,
              media_type: image.media_type,
              licence: image.licence,
              engine: name.to_owned(),
            })
            .collect();
          let carried: Vec<String> = found
            .iter()
            .map(|image| {
              format!(
                "{} {} {} {}",
                image.title,
                image.url,
                image.page_url.as_deref().unwrap_or(""),
                image.creator.as_deref().unwrap_or("")
              )
            })
            .collect();

          (carried, Vec::new(), found)
        }
      };
      let count = Some(carried.len() as u64);

      // An engine answering something other than what it was asked is kept out of the merged list: its pages
      // are not partial results, they are another query's.
      if let Some(wandered) = off_topic_terms(query, &carried) {
        return Seen {
          off_topic: Some(format!("{name} ({wandered})")),
          ..Seen::nothing(health(EngineState::Degraded, Some(wandered), elapsed_ms, count, None))
        };
      }

      let cleared = match (remedy, diagnosis) {
        (Some(remedy), Some(diagnosis)) => {
          Some(format!("answered after {} for {}", remedy.name(), diagnosis.cause.name()))
        }
        _ => None,
      };

      Seen {
        text,
        images,
        ..Seen::nothing(health(EngineState::Healthy, cleared, elapsed_ms, count, None))
      }
    }
  }
}

/// What every engine of one search is asked with.
struct Asking<'a> {
  query: EngineQuery<'a>,
  roads: EngineRoads<'a>,
  asked: Asked,
}

// The engine asked when its turn comes, and what came of it written down.
async fn ask_in_turn(
  at: usize,
  engine: &dyn Engine,
  turn: u64,
  asking: &Asking<'_>,
  in_line: InLine,
) -> WebResult<(usize, Seen)> {
  let store = asking.roads.store;
  let clock = &*asking.roads.check.clock;
  let name = engine.name();
  let wait = turn.saturating_sub(clock.now());

  if wait > 0 {
    clock.sleep(wait).await;

    // Another search may have put the engine to rest while this one waited for its turn.
    let health = health_now(store, name).await?;

    if let Some(why) = resting(&health, clock.now()) {
      return Ok((at, Seen::unanswered(health, why)));
    }
  }

  let outcome = ask_engine(engine, &asking.query, &asking.roads, asking.asked, in_line).await?;
  let mut seen = judge(name, asking.query.query, outcome, clock.now());

  seen.health = observed(store, seen.health).await?;
  Ok((at, seen))
}

// The turns handed to those of `unasked` whose queues are free soonest, which leave it, as the resting ones do
// with what is seen of them; each one's health as it stood is kept in `prior`.
async fn take_turns(
  engines: &[&dyn Engine],
  unasked: &mut Vec<usize>,
  prior: &mut [EngineHealth],
  seen: &mut [Option<Seen>],
  roads: &EngineRoads<'_>,
) -> WebResult<Vec<(usize, u64)>> {
  let now = roads.check.clock.now();
  let mut free = Vec::new();
  let mut queues = Vec::new();

  for at in std::mem::take(unasked) {
    let engine = engines[at];

    prior[at] = health_now(roads.store, engine.name()).await?;

    if let Some(why) = resting(&prior[at], now) {
      seen[at] = Some(Seen::unanswered(prior[at].clone(), why));
      continue;
    }

    let recipe = roads.store.recipe(engine.name()).await.map_err(store_failure)?;
    let interval_ms = roads.interval_ms.max(recipe.map_or(0, |recipe| recipe.interval_ms));

    free.push(at);
    queues.push((engine_key(engine), interval_ms));
  }

  let turns = roads.store.take_turns(&queues, roads.interval_ms, now).await.map_err(store_failure)?;
  let mut taken = Vec::new();

  for (at, turn) in free.into_iter().zip(turns) {
    match turn {
      Some(turn) => taken.push((at, turn)),
      None => unasked.push(at),
    }
  }

  Ok(taken)
}

/// The engines of the roster asked at once for what the search wants, and what came of each, in the order they
/// are listed. An engine that answers neither the query's language nor every language is held back, unless the
/// caller named it, and asked only once the others have found nothing. The search waits for another engine's
/// answer only while what it holds is not enough, and never by the time (docs/web-access.md, 「Order and
/// mixing」).
async fn ask_all(
  roster: Vec<&'static dyn Engine>,
  search: &Search<'_>,
  roads: &SearchRoads<'_>,
  asked: Asked,
) -> WebResult<AskAll> {
  let language = Language::of_search(search.query, search.language);
  let settled = roads.settings.read()?;
  let standing_of = |engine: &dyn Engine| standing(settled.languages(engine.name()), language.as_ref());
  let mut engines = roster;

  // Stable, so engines of one standing keep the roster's order.
  engines.sort_by_key(|engine| standing_of(*engine));
  let asking = Asking {
    query: EngineQuery {
      query: search.query,
      language: language.as_ref(),
      count: MAX_SEARCH_COUNT,
    },
    roads: EngineRoads {
      store: roads.store,
      interval_ms: search.engine_interval_ms.unwrap_or(SEARCH_ENGINE_INTERVAL_MS),
      check: roads.check,
      transport: roads.transport,
      render: roads.render.clone(),
    },
    asked,
  };
  let mut seen: Vec<Option<Seen>> = engines.iter().map(|_| None).collect();
  let mut prior: Vec<EngineHealth> =
    engines.iter().map(|engine| EngineHealth::unknown(engine.name())).collect();
  // With no known language no engine is out of place, and none is held back.
  let (mut held, mut unasked): (Vec<usize>, Vec<usize>) = (0..engines.len()).partition(|&at| {
    language.is_some()
      && standing_of(engines[at]) == Standing::Other
      && !search.named.contains(&engines[at].name())
  });
  let in_line: Vec<Arc<AtomicBool>> = engines.iter().map(|_| Arc::default()).collect();
  let changed = Arc::new(Notify::new());
  let mut running = FuturesUnordered::new();
  let mut take = true;

  loop {
    if take {
      for (at, turn) in take_turns(&engines, &mut unasked, &mut prior, &mut seen, &asking.roads).await? {
        let told = told_in_line(in_line[at].clone(), changed.clone());

        running.push(ask_in_turn(at, engines[at], turn, &asking, told));
      }

      take = false;
    }

    // Every answer already there is taken in before the search looks at what it holds.
    while let Some(Some(answered)) = running.next().now_or_never() {
      let (at, one) = answered?;

      seen[at] = Some(one);
    }

    let found = seen.iter().flatten().filter(|one| one.found()).count();
    let at_work = (0..engines.len())
      .filter(|at| {
        seen[*at].is_none()
          && !unasked.contains(at)
          && !held.contains(at)
          && !in_line[*at].load(Ordering::SeqCst)
      })
      .count();

    if (found >= 1 && at_work == 0) || (found >= 2 && at_work == 1) {
      break;
    }

    if at_work == 0 && !unasked.is_empty() {
      take = true;
      continue;
    }

    if found == 0 && at_work == 0 && !held.is_empty() {
      unasked = std::mem::take(&mut held);
      take = true;
      continue;
    }

    if running.is_empty() {
      break;
    }

    tokio::select! {
      Some(answered) = running.next() => {
        let (at, one) = answered?;

        seen[at] = Some(one);
      }
      () = changed.notified() => {}
    }
  }

  let mut all = AskAll::default();

  for (at, (one, health)) in seen.into_iter().zip(prior).enumerate() {
    // An engine never asked has nothing to say for or against it.
    if held.contains(&at) {
      continue;
    }

    let one = one.unwrap_or_else(|| {
      let why = if unasked.contains(&at) {
        "its next turn was too far off"
      } else {
        "the other engines had answered"
      };

      Seen::unanswered(health, format!("{} (not waited for: {why})", engines[at].name()))
    });

    all.health.push(one.health);
    all.unresponsive.extend(one.unresponsive);
    all.off_topic.extend(one.off_topic);
    all.text.push(one.text);
    all.images.push(one.images);
  }

  Ok(all)
}

// What an engine's waits behind others are told to: the flag the search reads, and the search woken to read it.
fn told_in_line(flag: Arc<AtomicBool>, changed: Arc<Notify>) -> InLine {
  Arc::new(move |waiting| {
    flag.store(waiting, Ordering::SeqCst);
    changed.notify_one();
  })
}

/// The render road a search lends its engines, out of a session.
pub fn render_through(session: Arc<crate::web::session::WebSession>) -> Render {
  Arc::new(move |url: String, in_line: InLine| {
    let session = session.clone();
    let options = FetchOptions {
      in_line: Some(in_line),
      ..FetchOptions::default()
    };

    Box::pin(async move { session.render(&url, false, options).await })
  })
}
