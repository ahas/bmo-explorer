# explorer/fetch_page

Fetches a page directly, checking the address and each redirect, and reads at most 512 KiB of it, paced per
host under `pacing`.

## Arguments

- `address` (required): the page's address.
- `pacing` (required): the name whose requests are paced together, one name for each run's reading.

```
bmo use explorer/fetch_page --json '{"address": "<url>", "pacing": "<run name>"}'
```

## The answer

An object:

- `url`: the address after every redirect.
- `type`: the content type as the server sent it.
- `html`: the page decoded as its charset says, where it is markup; `null` otherwise.

## Refusals

An answer with `isError: true` is a refusal and its text says why.

| Refusal | What to do |
|---|---|
| `ERROR: HTTP <status> for <url>` | The site answered an error. Check the address, or use another page. |
| `ERROR: Private web address is not allowed: ...`, `Invalid web URL: ...`, `Unsupported web URL protocol: ...` | The address is refused before any request. Do not retry it. |
| `ERROR: Web request failed for <url>: ...` or `Too many redirects for <url>` | The connection or the redirects failed. Try once more, then use another page. |
| `ERROR: the session names no data root: BMO_DATA_DIR is not set` | The session is set up wrong. Report it. |
