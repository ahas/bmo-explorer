# explorer/link_preview

Reads a page directly as a link previewer, checking the address and each redirect and reading at most 512 KiB,
paced per host under `pacing`, and answers what its head declares for a preview.

## Arguments

- `address` (required): the page's address.
- `pacing` (required): the name whose requests are paced together, one name for each run's reading.

```
bmo use explorer/link_preview --json '{"address": "<url>", "pacing": "<run name>"}'
```

## The answer

An object:

- `url`: the address the read ended at.
- `title`: the Open Graph or Twitter title, else the document's title.
- `description`: the Open Graph, Twitter or meta description.
- `siteName`: the Open Graph site name.
- `image`: the Open Graph or Twitter picture, else the `image_src` link, as an absolute address.

Each field but `url` is `null` where the page declares none, and all of them are `null` for a page that is not
markup. Texts are cut with an ellipsis at 300 characters, 600 for `description`.

## Refusals

An answer with `isError: true` is a refusal and its text says why.

| Refusal | What to do |
|---|---|
| `ERROR: HTTP <status> for <url>` | The site answered an error. Show the link without a preview. |
| `ERROR: Private web address is not allowed: ...`, `Invalid web URL: ...`, `Unsupported web URL protocol: ...` | The address is refused before any request. Do not retry it. |
| `ERROR: Web request failed for <url>: ...` or `Too many redirects for <url>` | The connection or the redirects failed. Show the link without a preview. |
| `ERROR: the session names no data root: BMO_DATA_DIR is not set` | The session is set up wrong. Report it. |
