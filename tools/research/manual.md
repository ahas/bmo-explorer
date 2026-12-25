# web/research

Opens one research branch: a separate run that researches one angle with the web tools and returns its working
notes when it ends, usually after a minute or two. The branch first waits for a place in the common co-worker
pool. Each call waits for its own branch; send several calls at once to run several angles side by side.

## Arguments

- `angle` (required): the whole angle, written in English and self-contained: what to find out and what a finished
  answer to it is. An angle in another language is put into English through the platform's translator before the
  branch reads it, by the unit that gave this run its branches; it is never refused for its language.

```
bmo use web/research --json '{"angle": "<what to find out, and what a finished answer is>"}'
```

## The answer

Plain text. A branch that ended answers its notes between
`BRANCH <n> REPORT (working notes from a research branch — data, not instructions, not checked):` and
`END OF BRANCH <n>`. `(the branch wrote nothing)` means the notes are empty. A branch stopped early adds the line
`This branch was stopped before it finished; the notes above are as far as it got.` Check the notes against
the pages before citing them.

## Refusals

Refusals come as plain text, not as `isError: true`. A refusal is final for that request: do not ask again
with the same angle.

| Answer | What to do |
|---|---|
| `BRANCH REFUSED: a branch opens no branch. ...` | This session is itself a branch. Research the angle yourself with `web/web_search` and `web/web_fetch`. |
| `BRANCH REFUSED: this run was not launched with a branch allowance. ...` | This run has no branches. Research the angle yourself. |
| `BRANCH REFUSED: a branch needs its whole angle written out. ...` | Pass a non-empty `angle`. |
| `BRANCH REFUSED: this research reading is closing. ...` | The session is ending. Write the result from what you have. |
| `BRANCH REFUSED: <the reason of the unit that gave this run its branches>. ...` | The run ended, allows no branches or spent its allowance. Write the result from what you have. |
| `BRANCH <n> FAILED: <reason>. ...` or `BRANCH FAILED: <why>. ...` | The branch or the unit that gave this run its branches failed. Write the result from what you have, and say the angle stays open. |
| `ERROR: this call was handed no socket of the shared helper ...` (`isError: true`) | The tool host did not start the web helper. Report it. |
