**English** | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md)

# explorer

`bmo-explorer`: web reading as an upstream. It holds the client of its seven operations — a search of the
engines, a page read as words, a link's preview, a page's markup, the picture at an address, the engines'
standing and a picture search whose hits carry their licence fields — the MCP server a harness starts as
`bmo-explorer mcp` with its `bmo-explorer` skill, the web tools a tool host places, the shared web helper that
keeps one investigation's reading, and the site contract site tools stand on. It serves no HTTP of its own, and
the one service it calls is the unit that gave a research run its branches, at the address its record names.

## Layout

| Folder | Holds |
|---|---|
| `docs/` | the canonical documents: the boundary every other unit matches (`api.md`), the web reading (`web-access.md`), the site contract (`site-contract.md`), the store (`store.md`) and the personal data the repository keeps out (`PERSONAL-DATA.md`); the contract itself, `openapi.json` |
| `plugin/` | the harness plugin's skill, `skills/bmo-explorer/` |
| `src/` | the repository's one crate, `bmo-explorer`, split into its modules: the client, the MCP server and the contract document, the web layer, the tool host's call protocol, the web helper's reading and the store |
| `tests/` | every test, and under `tests/site-placed/` the placed site tools held against an installed tool host |
| `tools/` | the executables the tool host places, each with its manifest and schemas: `web_search`, `web_fetch`, `web_captcha`, `research`, `explorer`, and the shared web helper under `tools/_shared/web` |
| `deploy/` | the line this service stands in every agent's brain, declared as it deploys |

## Build and test

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
(cd tests/site-placed && bun install && BMO_LIVE_TOOL_HOST=<the installed mcp-host> bun test)
```

The placed-site test runs only where `BMO_LIVE_TOOL_HOST` names an installed `mcp-host`, with `bmo-pocket` beside
it; it builds the web helper, `web_search` and `web_fetch`, places them with two site tools of its own and holds the
host's claims and calls to them.

## Version

The version is the set's, in semver, read off the git tag when a build is made; the Cargo manifest's version is a
placeholder that never moves. It moves only at a release the owner declares, and a commit or a deploy moves none
(docs/api.md, 「Versioning」).

## Licence

MIT (`LICENSE`), except the language identification model `src/web/search/lid.176.ftz`, which is Meta's
under CC BY-SA 3.0 (`src/web/search/lid.176.NOTICE.md`).
