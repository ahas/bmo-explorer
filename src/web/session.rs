//! One investigation's web reading (docs/web-access.md, 「One session, one investigation」): the direct
//! client's cookie jar, the pacing every request takes, and the real browser a page falls back to, kept for
//! the session and ended with it. A page is read whole, and the slice an agent asks for, with where the rest
//! starts, is cut from it last.

use std::sync::Arc;

use url::Url;

use crate::web::address::{Check, host_of, web_url};
use crate::web::browser::road::Roads;
use crate::web::browser::{BrowserDocument, BrowserFetcher, ChallengeMark, FetchOptions, Pace, UrlGuard};
use crate::web::classify::{Disposition, Fetched, classify};
use crate::web::client::{Direct, DirectBytes, Transport, decode};
use crate::web::clock::Clock;
use crate::web::error::{Failure, WebError, WebResult};
use crate::web::jar::Jar;
use crate::web::pacing::{Pacing, wait_for_host};
use crate::web::page_language::PageLanguage;
use crate::web::pdf::{is_pdf, pdf_text};
use crate::web::search::settings::EngineSettings;
use crate::web::slice::{DEFAULT_FETCH_CHARS, FetchSlice, slice_content};
use crate::web::text::tidy;

// How far a 429 that names no Retry-After pushes its host back (docs/web-access.md, 「Pacing」).
const UNNAMED_RETRY_AFTER_MS: u64 = 5_000;

/// A GitHub file page shows a rendered screen around the file; what an agent wants is the file.
pub fn raw_url_for(url: &str) -> String {
  let Ok(parsed) = Url::parse(url) else {
    return url.to_owned();
  };
  let segments: Vec<&str> = parsed.path().trim_start_matches('/').split('/').collect();

  match parsed.host_str() {
    Some("github.com")
      if segments.len() >= 5
        && segments[2] == "blob"
        && segments[4..].iter().all(|part| !part.is_empty()) =>
    {
      format!(
        "https://raw.githubusercontent.com/{}/{}/{}/{}",
        segments[0],
        segments[1],
        segments[3],
        segments[4..].join("/")
      )
    }
    Some("gist.github.com")
      if (segments.len() == 2 || (segments.len() == 3 && segments[2].is_empty()))
        && !segments[1].is_empty()
        && segments[1].chars().all(|c| c.is_ascii_hexdigit()) =>
    {
      format!("https://gist.githubusercontent.com/{}/{}/raw", segments[0], segments[1])
    }
    _ => url.to_owned(),
  }
}

// The page as the browser rendered it, with the links its text does not already name.
// A page host's turn in its pacing queue: every request to a host, and every top-level navigation of a browser,
// takes one.
async fn wait_for_page(
  store: &dyn Pacing,
  clock: &dyn Clock,
  interval_ms: u64,
  url: &str,
) -> WebResult<()> {
  let host = web_url(url).map(|url| host_of(&url)).unwrap_or_default();

  wait_for_host(store, &format!("page:{host}"), interval_ms, clock).await?;
  Ok(())
}

fn browser_text(document: &BrowserDocument) -> String {
  let text = tidy(&document.text.replace('\u{a0}', " "));
  let links: Vec<String> = document
    .links
    .iter()
    .filter_map(|link| {
      let label = link.text.split_whitespace().collect::<Vec<_>>().join(" ");

      (!label.is_empty() && !text.contains(&format!("({})", link.url)))
        .then(|| format!("{label} ({})", link.url))
    })
    .collect();

  if links.is_empty() { text } else { format!("{text}\n\nLINKS:\n{}", links.join("\n")) }
}

/// How a page is read.
#[derive(Clone, Debug, Default)]
pub struct FetchPage {
  pub offset: Option<usize>,
  pub max_chars: Option<usize>,
  pub raw: bool,
  /// Whether the real browser may read a page the direct client could not.
  pub browser_fallback: bool,
  /// Read the page in the real browser without a direct attempt first.
  pub browser_first: bool,
  /// Read a PDF in its layout rather than in reading order.
  pub pdf_layout: bool,
}

/// A page as a road brought it back, whole: the slice an agent asks for is cut from it last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRead {
  /// The address the read ended at.
  pub url: String,
  pub content_type: String,
  pub status: u16,
  /// `direct` or `browser`.
  pub provenance: &'static str,
  /// Whether the road stopped short of the whole page at its own limit.
  pub source_truncated: bool,
  pub text: String,
}

impl PageRead {
  /// The part of the page `options` ask for, at the default length where they name none.
  pub fn slice(&self, options: &FetchPage) -> FetchSlice {
    slice_content(
      &self.url,
      &self.content_type,
      &self.text,
      options.offset.unwrap_or(0),
      options.max_chars.unwrap_or(DEFAULT_FETCH_CHARS),
    )
    .read_as(self.status, self.provenance, self.source_truncated)
  }
}

/// What a session reads with.
pub struct SessionParts {
  pub store: Arc<dyn Pacing>,
  pub transport: Arc<dyn Transport>,
  pub check: Check,
  /// Where the operator's road file stands for this reading: the data root the store and the vision gateway of
  /// the same reading stand under, with `BMO_BROWSER_ROAD` naming the file outright over it. Parts built by a
  /// test name no road unless the test gives one, so a run of tests never meets the machine's own file.
  pub roads: Roads,
  /// The operator's word on the search engines, under the same data root; nothing laid over the roster where a
  /// test names no file.
  pub engine_settings: EngineSettings,
  /// The language pages are asked for in, under the same data root; none where a test names no file.
  pub page_language: PageLanguage,
  /// The pacing between two requests to one host.
  pub host_interval_ms: u64,
  /// How the browser a session falls back to is made, under the session's guard; the machine's browser where
  /// none is named, a test's stand-in otherwise.
  pub browsers: Option<BrowserFactory>,
  /// The road a met challenge's stage is read off a screenshot by, when the loop needs a picture understood;
  /// none where no gateway key stands to be read, and the loop then acts on what the page itself shows.
  pub vision: Option<Arc<dyn crate::web::vision::Vision>>,
}

/// What makes a browser under a guard.
pub type BrowserFactory = Arc<dyn Fn(UrlGuard) -> Arc<dyn BrowserFetcher> + Send + Sync>;

/// The forcing read's answer: the page as `web_fetch` reads it, and what the read's loop at a met challenge
/// came to (docs/web-access.md, 「When the browser meets a challenge」).
pub struct CaptchaRead {
  pub slice: FetchSlice,
  pub challenge: ChallengeMark,
}

impl CaptchaRead {
  /// The lines the `web_captcha` tool heads its answer with: the outcome, then — where the loop ran — what
  /// it did and how it ended, so the reader sees the rounds behind a page that came through
  /// (docs/api.md, 「The captcha read」).
  pub fn lines(&self) -> String {
    let (head, tried) = match &self.challenge {
      ChallengeMark::Cleared(tried) => ("CHALLENGE CLEARED", Some(tried)),
      ChallengeMark::Remains(tried) => ("CHALLENGE REMAINS", Some(tried)),
      ChallengeMark::NotAttempted => ("NO CHALLENGE", None),
    };

    match tried {
      Some(tried) => format!("{head}\nATTEMPT: {}", tried.said()),
      None => head.to_owned(),
    }
  }
}

pub struct WebSession {
  parts: SessionParts,
  jar: tokio::sync::Mutex<Jar>,
  browser: tokio::sync::Mutex<Option<Arc<dyn BrowserFetcher>>>,
}

impl WebSession {
  pub fn new(parts: SessionParts) -> Self {
    Self {
      parts,
      jar: tokio::sync::Mutex::new(Jar::default()),
      browser: tokio::sync::Mutex::new(None),
    }
  }

  pub fn store(&self) -> &Arc<dyn Pacing> {
    &self.parts.store
  }

  pub fn check(&self) -> &Check {
    &self.parts.check
  }

  pub fn engine_settings(&self) -> &EngineSettings {
    &self.parts.engine_settings
  }

  pub fn page_language(&self) -> &PageLanguage {
    &self.parts.page_language
  }

  pub fn transport(&self) -> &Arc<dyn Transport> {
    &self.parts.transport
  }

  /// The check a browser request passes, answering with the address it passed at and the road out standing for
  /// it. The road is the machine's operator's to set, and this reads his file within every request, at the place
  /// the reading's own data root or his variable names it: the root its store stands under, so a command or a
  /// record that points the reading somewhere sets the road there too and the browser is never left to go out
  /// beside it (docs/web-access.md, 「The browser's network path」). No other read of the web layer is on it.
  pub fn guard(&self) -> UrlGuard {
    crate::web::browser::road::guard(&self.parts.check, self.parts.roads.clone())
  }

  async fn browser(&self) -> Arc<dyn BrowserFetcher> {
    let mut held = self.browser.lock().await;

    held.get_or_insert_with(|| self.own_browser()).clone()
  }

  /// A fresh browser of its own, under the same guard.
  fn own_browser(&self) -> Arc<dyn BrowserFetcher> {
    match &self.parts.browsers {
      Some(make) => make(self.guard()),
      None => crate::web::browser::on_this_machine(self.guard(), self.parts.page_language.clone()),
    }
  }

  // A page host's turn in its pacing queue, as a browser's second read of a page waits for it.
  fn page_pace(&self) -> Pace {
    let (store, clock, interval_ms) =
      (self.parts.store.clone(), self.parts.check.clock.clone(), self.parts.host_interval_ms);

    Arc::new(move |url: String| {
      let (store, clock) = (store.clone(), clock.clone());

      Box::pin(async move { wait_for_page(&*store, &*clock, interval_ms, &url).await })
    })
  }

  async fn wait_for_page_host(&self, url: &str) -> WebResult<()> {
    wait_for_page(&*self.parts.store, &*self.parts.check.clock, self.parts.host_interval_ms, url).await
  }

  fn direct<'a>(&'a self, accept_language: &'a str) -> Direct<'a> {
    let mut direct = Direct::new(
      &*self.parts.store,
      &self.jar,
      &self.parts.check,
      &*self.parts.transport,
      accept_language,
    );

    direct.interval_ms = self.parts.host_interval_ms;
    direct
  }

  /// One page as the fetch tool reads it, sliced as `options` ask (docs/web-access.md, 「What the browser
  /// returns」).
  pub async fn fetch_page(&self, url: &str, options: &FetchPage) -> WebResult<FetchSlice> {
    self.read_page(url, options).await.map(|read| read.slice(options))
  }

  /// One page read whole: the direct client first, the real browser after a block where that is allowed, a
  /// PDF as its text. `options` say how it is read; their offset and length are the slice's alone.
  pub async fn read_page(&self, url: &str, options: &FetchPage) -> WebResult<PageRead> {
    let target = raw_url_for(url);
    let clock = &self.parts.check.clock;

    if options.browser_first && options.browser_fallback {
      self.parts.check.resolve(&web_url(&target)?).await?;
      self.wait_for_page_host(&target).await?;

      return Box::pin(self.rendered(&target, options, None)).await.map(|(read, _)| read);
    }

    let accept = self.parts.page_language.accept_language()?;
    let fetched = self.direct(&accept).bytes(&target).await?;

    // A PDF is answered with its text, never with its bytes decoded as if they were text.
    if (200..300).contains(&fetched.status)
      && !fetched.bytes.is_empty()
      && is_pdf(&fetched.content_type, &fetched.bytes)
    {
      return self.pdf_read(&fetched, options).await;
    }

    let body = decode(&fetched.bytes, &fetched.raw_content_type);
    let classified = classify(&Fetched {
      status: fetched.status,
      content_type: &fetched.content_type,
      body: &body,
      requested_url: Some(&target),
      final_url: Some(&fetched.url),
      ..Default::default()
    });
    let content_type = |fallback: &str| {
      if fetched.content_type.is_empty() {
        fallback.to_owned()
      } else {
        fetched.content_type.clone()
      }
    };

    match classified.disposition {
      Disposition::NoContent => {
        let said = format!(
          "NO CONTENT: the page answered {} with no content.",
          classified.reason.unwrap_or_default()
        );

        return Ok(PageRead {
          url: fetched.url,
          content_type: content_type("text/plain"),
          status: fetched.status,
          provenance: "direct",
          source_truncated: false,
          text: said,
        });
      }
      Disposition::Content => {
        let content_type = content_type(if classified.is_html { "text/html" } else { "text/plain" });
        let text = if classified.is_html && !options.raw { classified.text } else { body };

        return Ok(PageRead {
          url: fetched.url,
          content_type,
          status: fetched.status,
          provenance: "direct",
          source_truncated: fetched.truncated,
          text,
        });
      }
      Disposition::HttpError => {
        let message = format!("{} {}", classified.reason.unwrap_or_default(), fetched.status_text)
          .trim()
          .to_owned();

        return Err(
          WebError::new(format!("{message} for {}", fetched.url), Failure::Http)
            .at(Some(fetched.status), Some(&fetched.url)),
        );
      }
      Disposition::Blocked | Disposition::EmptyShell => {}
    }

    let reason = classified.reason.unwrap_or_else(|| "Blocked page".into());

    if !options.browser_fallback {
      return Err(
        WebError::new(format!("{reason} for {}", fetched.url), Failure::Blocked)
          .at(Some(fetched.status), Some(&fetched.url)),
      );
    }

    let page_key = format!("page:{}", web_url(&fetched.url).map(|url| host_of(&url)).unwrap_or_default());

    if fetched.status == 429 {
      let now = clock.now();

      self
        .parts
        .store
        .defer(&page_key, now + fetched.retry_after_ms.unwrap_or(UNNAMED_RETRY_AFTER_MS), now)
        .await
        .map_err(crate::web::pacing::store_failure)?;
    }

    // A site's own Retry-After is waited out, however long it is, before the browser asks again.
    wait_for_host(&*self.parts.store, &page_key, self.parts.host_interval_ms, &**clock).await?;

    // The browser opens the address that was asked for and follows its redirects itself: a page that sent the
    // direct client to its login page may serve a browser the page itself. What it fails with says that
    // both roads were tried.
    Box::pin(self.rendered(&target, options, Some((reason, fetched.status))))
      .await
      .map(|(read, _)| read)
      .map_err(WebError::after_chrome)
  }

  /// A page opened in the real browser and handed back as it rendered, unclassified: the road a search
  /// engine's recipe may send it by. `fresh` opens it in a browser of its own, ended once the page is read.
  pub async fn render(&self, url: &str, fresh: bool, options: FetchOptions) -> WebResult<BrowserDocument> {
    self.parts.check.resolve(&web_url(url)?).await?;
    self.wait_for_page_host(url).await?;

    if !fresh {
      return self.browser().await.fetch(url.to_owned(), options).await;
    }

    let browser = self.own_browser();
    let read = browser.fetch(url.to_owned(), options).await;

    browser.close().await;
    read
  }

  /// The forcing read of `web_captcha`: the browser road from the start, no direct attempt first, a challenge
  /// met in the page worked as a bounded loop of rounds (docs/web-access.md, 「When the browser meets a
  /// challenge」), and the loop's account carried back beside the page.
  pub async fn captcha(&self, url: &str, options: &FetchPage) -> WebResult<CaptchaRead> {
    let target = raw_url_for(url);

    self.parts.check.resolve(&web_url(&target)?).await?;
    self.wait_for_page_host(&target).await?;

    let (read, challenge) = Box::pin(self.rendered(&target, options, None)).await?;

    Ok(CaptchaRead {
      slice: read.slice(options),
      challenge,
    })
  }

  // The page as the real browser renders it: after a classified direct block, or first of all under the
  // browser-first strategy, where there is no direct attempt to name. The fetch road's browser reads ask for
  // the loop at a met challenge (docs/web-access.md, 「When the browser meets a challenge」) and carry its mark
  // back.
  async fn rendered(
    &self,
    url: &str,
    options: &FetchPage,
    direct: Option<(String, u16)>,
  ) -> WebResult<(PageRead, ChallengeMark)> {
    let asking = FetchOptions {
      solve_challenge: true,
      pace: Some(self.page_pace()),
      vision: self.parts.vision.clone(),
      ..FetchOptions::default()
    };
    let rendered = match self.browser().await.fetch(url.to_owned(), asking).await {
      Ok(rendered) => rendered,
      Err(error) if matches!(error.kind, Failure::Blocked | Failure::UnsafeAddress) => {
        return Err(error);
      }
      Err(error) => {
        let (first, status) = match &direct {
          Some((reason, status)) => (format!("{reason}; real browser fallback failed"), Some(*status)),
          None => ("Browser-first fetch; the real browser failed".to_owned(), None),
        };

        return Err(
          WebError::new(format!("{first}: {}", error.message), Failure::BrowserUnavailable)
            .at(status, Some(url)),
        );
      }
    };

    // A browser shows a PDF in its viewer, whose page holds no text: the file is the direct client's to read,
    // unless the direct client was what the site refused.
    if is_pdf(&rendered.content_type, b"") {
      if let Some((reason, status)) = direct {
        return Err(
          WebError::new(
            format!("{reason}; the real browser was served a PDF, whose viewer holds no text"),
            Failure::Blocked,
          )
          .at(Some(status), Some(url)),
        );
      }

      let again = FetchPage {
        browser_first: false,
        browser_fallback: false,
        ..options.clone()
      };

      return Box::pin(self.read_page(url, &again))
        .await
        .map(|read| (read, ChallengeMark::NotAttempted));
    }

    let classified = classify(&Fetched {
      status: rendered.status,
      content_type: &rendered.content_type,
      body: &rendered.html,
      title: Some(&rendered.title),
      visible_text: Some(&rendered.text),
      requested_url: Some(url),
      final_url: Some(&rendered.url),
    });

    if classified.disposition != Disposition::Content {
      let what = classified
        .reason
        .unwrap_or_else(|| format!("{:?}", classified.disposition).to_lowercase());
      // What was done about it, said as it was done: a fetch road read that met a challenge ran the loop,
      // and the refusal names the rounds it went through and where it stopped — never a solve it did not
      // see. A read that met no challenge says so plainly, as it did before the loop stood.
      let said = match &rendered.challenge {
        ChallengeMark::Remains(tried) | ChallengeMark::Cleared(tried) => format!(
          "The real browser still reached {what} at {}; the challenge was {said}",
          rendered.url,
          said = tried.said()
        ),
        ChallengeMark::NotAttempted => format!(
          "The real browser still reached {what} at {}; no CAPTCHA or challenge was attempted",
          rendered.url
        ),
      };

      return Err(WebError::new(said, Failure::Blocked).at(Some(rendered.status), Some(&rendered.url)));
    }

    let text = if options.raw { rendered.html.clone() } else { browser_text(&rendered) };
    let content_type = if rendered.content_type.is_empty() {
      "text/html".to_owned()
    } else {
      rendered.content_type.clone()
    };

    Ok((
      PageRead {
        url: rendered.url,
        content_type,
        status: rendered.status,
        provenance: "browser",
        source_truncated: rendered.truncated,
        text,
      },
      rendered.challenge,
    ))
  }

  async fn pdf_read(&self, fetched: &DirectBytes, options: &FetchPage) -> WebResult<PageRead> {
    let text = pdf_text(&fetched.bytes, &fetched.url, fetched.truncated, options.pdf_layout).await?;
    let content_type = if fetched.content_type.is_empty() {
      "application/pdf"
    } else {
      fetched.content_type.as_str()
    };

    Ok(PageRead {
      url: fetched.url.clone(),
      content_type: content_type.to_owned(),
      status: fetched.status,
      provenance: "direct",
      source_truncated: fetched.truncated,
      text,
    })
  }

  /// The session's cookies dropped and the browser it made ended.
  pub async fn close(&self) {
    self.jar.lock().await.clear();

    let browser = self.browser.lock().await.take();

    if let Some(browser) = browser {
      browser.close().await;
    }
  }
}
