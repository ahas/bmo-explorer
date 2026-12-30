# explorer/search_web

Asks the general search engines directly and answers each hit as fields.

## Arguments

- `query` (required): the query, not blank.
- `count`: how many hits, 1 to 30; default: 10.
- `language`: the results' language as a BCP 47 tag, such as `de` or `pt-BR`; give it where known, else it is read from the query.

```
bmo use explorer/search_web --json '{"query": "<words>", "count": 10}'
```

## The answer

An object:

- `hits`: mixed one from each engine in turn, each with `title`, `url`, `snippet` and `engine`.
- `unresponsive`: the engines that did not answer, each with why.
- `offTopic`: the engines whose answer did not carry the query's terms.

## Refusals

An answer with `isError: true` is a refusal and its text says why.

| Refusal | What to do |
|---|---|
| `ERROR: The query is empty.` | Pass a non-blank `query`. |
| `ERROR: The limit is <n>; it is 1 to 30.` | Pass a `count` from 1 to 30. |
| `ERROR: the session names no data root: BMO_DATA_DIR is not set` | The session is set up wrong. Report it. |
| `ERROR: ...` (any other) | The search failed; the sentence says how. Try once more, or report it. |
