# web/web_captcha

Reads one page in the real browser from the start, with no direct read first. A CAPTCHA or browser challenge
met in the page is attempted as a bounded loop of rounds, once, and the page is then opened again. No paid
solving service is used.

## Arguments

- `url` (required): the page's address.
- `offset`: the character to start at; default: 0.
- `max_chars`: how many characters, 1 to 100000; default: 20000.

```
bmo use web/web_captcha --json '{"url": "<url>"}'
```

## The answer

Plain text. The first line is one of:

- `CHALLENGE CLEARED`: the page showed a challenge, it was solved, and the page read after it came through.
- `CHALLENGE REMAINS`: the page came back with its challenge still in it.
- `NO CHALLENGE`: the browser met none.

After the first two, an `ATTEMPT:` line says how many rounds ran, what each did and how the loop ended. Then
the page follows exactly as `web/web_fetch` answers it: `URL:`, `FETCHED-WITH:`, `SOURCE-READ:`,
`HTTP-STATUS:`, `CONTENT-TYPE:`, `CHARS:` (with `(more: offset <n>)` where more follows), and the text
between `CONTENT (...)` and `END OF CONTENT`. Pass `offset` to read on; that takes no new page of the budget.

## Refusals

An answer with `isError: true` is a refusal and its text says why. The page budget comes as plain text.

| Answer | What to do |
|---|---|
| `BUDGET SPENT: ...` (text) | No further page is read in this session. Write the result from the pages already read. |
| `ERROR: The real browser still reached <block> at <url>; the challenge was ...` | The challenge was not passed; the text says what the loop did. Do not call again for this URL. Use another source and say the page could not be read. |
| `ERROR: ... is served only to a real browser, and this run reads the web directly only` | This session reads directly only. Use another source. |
| `ERROR: ...` followed by `This machine's own address policy refused it ...` | The address is private, malformed or not `http`/`https`. Do not retry it. |
| `ERROR: Browser-first fetch; the real browser failed: ...` | This machine's browser failed. Report it. |
| `ERROR: this call was handed no socket of the shared helper ...` | The tool host did not start the web helper. Report it. |
