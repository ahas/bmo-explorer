# explorer/search_engines

Lists every search engine a search may ask, in the roster's order, with its state as last seen, and how long an
engine rests after each kind of refusal.

## Arguments

None.

```
bmo use explorer/search_engines --json '{}'
```

## The answer

An object:

- `engines`: each with `name`, `category`, `languages` (the languages it answers, `*` for every one) and `state` (`healthy`, `degraded`, `suspended`, or
  `unknown` where it has not been read), and, where known, `reason`, `observed_at`, `suspended_until`,
  `elapsed_ms` and `result_count`. Times are Unix milliseconds.
- `cooldowns`: each a `reason` and the `ms` an engine rests after a refusal of that kind.

## Refusals

An answer with `isError: true` is a refusal and its text says why.

| Refusal | What to do |
|---|---|
| `ERROR: The engines' states could not be read: ...` | This machine's store failed. Report it. |
| `ERROR: the session names no data root: BMO_DATA_DIR is not set` | The session is set up wrong. Report it. |
