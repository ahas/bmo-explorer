# The site contract

## What becomes a site tool

- **A site read again and again is a tool, not a search:** the same site, asked for the same kind of value a
  second and a third time, is read the same way every time by a tool that is kept, listed, tested and repaired
  as the site changes. A question asked once is a search.
- **Only what is asked for.** A tool is made where its maintainer orders one.
- **A value, not an opinion.** A tool reads a figure or a listing the site itself publishes to anyone. A value
  behind a login or behind a challenge is never a tool's.
- **A broken tool is repaired,** not replaced by searching for its value every time.

## Where a tool lives

- **One tool per site,** placed with the tool host by its own manifest: a repository of its own, or a folder of
  a service repository's `tools/`. It holds the reading and the tool together, its manifest, its input schemas
  and the bodies its tests read, under its own `fixtures/`.
- **It stands on the wire:** it speaks the tool host's call protocol and asks the record's web helper on its
  socket, in the shapes 「The web helper's socket」 states. Nothing of this repository is a dependency of it.
- **The reading is pure,** a parse and a render, so it is tested against bodies kept as the site sent them.
- **What it returns names its source page** and says what the value is not.
- **Its manifest declares what the host reads without running it:** its line in the `web` listing, its item in
  the `web` namespace's site catalogue and the hosts whose pages it claims (the tool host's `docs/mcp-host.md`,
  「What a namespace says of itself」). A test of the tool's own holds the manifest to what the tool answers.
- **The tool host serves every site tool** under the `web` namespace, each asking for `web.sites`, which only
  the searcher role gives.

## What a tool is given

- **It never opens a connection itself.** The record's web reading hands it its roads, so one
  place holds the pacing and the policy every outward request of this machine goes
  through (docs/web-access.md). A placed tool asks the record's web helper for each road on the
  helper's socket (「The web helper's socket」):
  - `page` — one public page or endpoint, fetched the way a browser would ask for it; a tool may
    post a body to it with headers of its own, for an endpoint the site's own page posts to, or ask
    for it with headers of its own and no body, for a site that answers a browser's request
    otherwise than another client's;
  - `rendered` — one page opened in the real browser and read after its script has run, for a site
    that serves the page only to a real browser; a tool may ask for it in a browser of its own,
    started for that page and ended after it, where its site checks the second page one browser
    opens, and may name when the page it came for has arrived, so the page is read only once the
    site's own browser check has moved on to it by itself (docs/web-access.md);
    - the arrival is named as data, since it crosses the helper's socket: the address paths the
      site's check stands under, the titles the check shows, and whether an untitled page has
      arrived only at an address carrying one of given query pairs;
  - `engine` — the search engines, asked in the language the query is written in, for a site that refuses
    this machine's readers outright;
  - `document` — one page read and sliced the way `web_fetch` reads it, its PDF reading and its
    browser fallback included, for a tool whose site wraps another site's page or serves its sheets
    as PDFs; a tool may ask for a PDF's layout reading, which keeps a table's rows apart
    (docs/web-access.md, 「A PDF」);
  - `head` — what a server answers about one address asked for without its body: its status, the
    address it ended at and its headers, whatever the status, for a site that serves files too
    large to read whose size, date and checksum stand in the headers.
- **Every road passes the reading's checks,** whatever shape its request takes: each hop's address is checked
  and connected to as it passed, each hop is paced per host, and a redirect is followed one checked hop at a time
  (docs/web-access.md, 「Address checks」 and 「Pacing」). A `page` and a `head` keep their own request: the
  browser's name, the page language and the tool's own headers, with no cookies kept between them.
- **The research guard stands round every call,** in the record's web reading:
  - a tool that reads through the engines is held to the same refusals the plain web search is,
    and its answer counts as a search;
  - a tool that reads no engine takes one page of the record's page budget, and is refused once the
    budget is spent;
  - a failure is answered as the reading answers a failed page.
- **A tool's failed road is its own to say in its answer;** nothing of it is written down.

## The web helper's socket

- **One request a connection:** one JSON object on one line, answered with one JSON object on one line,
  on the socket the tool host hands a call under `shared.web`. A line that does not read is answered as a
  failure: a tool result marked `isError`, its text opening `ERROR: the web helper was asked what it does
  not read`.
- **The asker holds its connection open until it is answered,** its writing side included. An asker that
  ends the connection first has let go of its request, and the helper drops the read under way for it with
  everything it set off (docs/web-access.md, 「A read its caller lets go of」).
- **Each request names its `kind`,** with the fields of its kind beside it:

| `kind` | Its fields | Answered with |
|---|---|---|
| `search` | `query`, `count?`, `language?`, `category?` | the tool result of a web search |
| `fetch` | `url`, `offset?`, `max_chars?`, `raw` (false where absent) | the tool result of a page read |
| `captcha` | `url`, `offset?`, `max_chars?` | the tool result of the forcing read: the page read in the real browser with a challenge met on the way worked as a bounded loop of rounds, headed `CHALLENGE CLEARED`, `CHALLENGE REMAINS` or `NO CHALLENGE` with the loop's account on the line after it, or the refusal of one that stands (docs/web-access.md, 「When the browser meets a challenge」) |
| `picture` | `image`, the address of an image file | the tool result holding the picture |
| `branch` | `angle`, the whole angle a research branch researches | the tool result of the branch: its framed notes once it has ended, or the refusal (docs/api.md, 「The research branch」) |
| `page` | `url`, `request?`: `body?` and `headers`, a list of name and value pairs | the road's result: the body |
| `rendered` | `url`, `fresh` (a browser of its own; false where absent), `arrival?` | the road's result: `url`, `status`, `html` and `text` |
| `engine` | `query`, `count` | the road's result: the search's `hits`, `unresponsive`, `off_topic` and `health` |
| `document` | `url`, `slice`: `offset?`, `max_chars?`, `layout` | the road's result: the sliced text |
| `head` | `url` | the road's result: `url`, `status` and `headers`, by their lower-cased names |
| `opening` | `engine`, whether the tool reads through the engines | the refusal's text, or null where the call may read |
| `ended` | `engine`, and `outcome`, the tool's own result | the tool result the call answers with |

- **An arrival** is `check_paths` and `check_titles`, each a list that may be absent, `titled`, and
  `untitled_at`, a list of query name and value pairs that may be absent.
- **A road's result** is `{"Ok": …}` with what the road gave, or `{"Err": …}` with the failure it met:
  `message`, the sentence; `kind`, one of `blocked`, `unsafe_address`, `too_large`,
  `transport`, `http` and `browser_unavailable`; `status?`; `url?`; and `chrome_fallback`, true where the
  real browser, Chrome or Firefox alike, opened after the direct read failed, failed the page too. A helper
  out of reach fails the road as `browser_unavailable`, a program this machine needs that could not be had.
- **A tool result** is the tool host's: `content`, `isError` and `structuredContent` where there is one.

## A page a tool claims

- **A tool names the addresses it answers for.** A descriptor may carry a claim: which page
  addresses the tool reads better than a plain fetch does, and their forms in one line.
- **`web_fetch` asks the tool host first.** Its call-back socket answers which entry the record
  holds claims the address, and with which arguments (the tool host's `docs/mcp-host.md`, 「A call」);
  a holder of the session's token asks the same of the control socket's `POST /claims` (the tool host's
  `docs/api.md`, 「Claims」).
  An address a tool claims is answered by that tool's reading, called through the same socket and
  headed with the tool's name, so a caller that opened the page learns that the tool exists and gets
  the tool's answer in the same call.
  - Only the entries the record holds are asked, so a session without `web.sites` reads every page
    by the plain fetch.
  - A placed tool's manifest names the hosts whose pages it claims; the host asks its executable
    only of an address on one of them or under it, and the executable answers from the tool's
    claim, with no web helper started for the asking.
  - Those hosts are the ones its forms name, and those the tool adds where a form names no host
    whole: a pattern of subdomains written as `<account>.example.com`, or a second host abbreviated
    beside the first. The tool owns that list, so a claim the forms cannot spell still reaches it.
  - A tool's own tests ask its entries for an address the same way, only those whose manifest
    claims the address's host, so a claim the tool makes on a host the manifest leaves out fails
    there rather than going unasked in the host.
  - An address asked for raw is never claimed: the markup asked for is the page's own.
- **Reading on goes with it.** `web_fetch`'s `offset` and `max_chars`, where they were given, are
  added to the claimed arguments, so the offset a claimed answer names reads on through `web_fetch`
  as it does through the tool.
  - A tool that takes no arguments of those names leaves them unread, so a site tool's input admits
    fields it does not name.
- **The catalogue line shows the claimed forms,** so the searcher reads, before it searches, which
  addresses go to which tool.

## Sites with no road

- **xcancel.com:** every address answers 451, its operator's notice of suspension. The post an address names is
  the X post at the same path on x.com, which the X site tool reads.
- **blog.csdn.net:** a plain request gets a 521 script check and the real Chrome a 403; CSDN's search API lists
  titles and digests but no article text, and no other site serves it.
- **bulgari.com:** Akamai refuses this network on every path, the real Chrome included; search engines carry no
  price and archived pages only an old one. The web layer does not route around its own network.
