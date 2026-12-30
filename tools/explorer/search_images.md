# explorer/search_images

Asks the image engines directly and answers each picture as fields, each the source's own statement, paced
under `pacing`. A licence is never guessed.

## Arguments

- `q` (required): the query, not blank.
- `pacing` (required): the name whose requests are paced together, one name for each run's reading.
- `engines`: image engines to ask, each a roster name (`openverse`, `wikicommons.images`, `unsplash`) or a
  category; default: `[]`, every image engine.
- `limit`: how many pictures, 1 to 30; default: 10.
- `language`: the results' language as a BCP 47 tag, such as `de` or `pt-BR`; give it where known, else it is read from the query.

```
bmo use explorer/search_images --json '{"q": "<words>", "pacing": "<run name>", "limit": 10}'
```

## The answer

An object:

- `images`: mixed one from each engine in turn, each with `url` (the direct image address), `pageUrl`, `title`,
  `creator`, `publisher`, `width`, `height`, `mediaType`, `licence` (`id`, `url`, `attribution`) and `engine`.
  A field the source does not state is `null`.
- `unresponsive`: the engines that did not answer, each with why.
- `offTopic`: the engines whose answer did not carry the query's terms.

Fetch a picture's bytes with `explorer/fetch_raster`.

## Refusals

An answer with `isError: true` is a refusal and its text says why.

| Refusal | What to do |
|---|---|
| `ERROR: The query is empty.` | Pass a non-blank `q`. |
| `ERROR: The limit is <n>; it is 1 to 30.` | Pass a `limit` from 1 to 30. |
| `ERROR: No image engine or category is named "<name>"; the image engines are ...` | Pass engine names from that list, or `[]`. |
| `ERROR: the session names no data root: BMO_DATA_DIR is not set` | The session is set up wrong. Report it. |
| `ERROR: ...` (any other) | The search failed; the sentence says how. Try once more, or report it. |
