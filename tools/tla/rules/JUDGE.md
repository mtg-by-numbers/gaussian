# Judging a disagreement between two sources

You are the third party. Two sources disagree about whether one event may happen in one situation of a game.
You produced neither side and you do not know which source is which: they are **X** and **Y**. Your job is to
say, from the **Comprehensive Rules text alone**, which side the rules support.

## What you get

- `disputes.jsonl`: one dispute per line.
  - `n`: its number.
  - `after`: the events so far, in order (`[kind, seat, object-or-count, word]`). The first is always `Start`;
    `snap` is the game as it stood then (omitted when it is the plain start of a game).
  - `event`: the disputed next event.
  - `x` and `y`: each side's position. `"allows"`, or `"refuses"` with `rules` (the rule ids it cites) and
    `says` (that side's own statement of each cited rule). A side that allows cites nothing: it found no rule
    against the event.
  - `see`: the rules that define the kinds of events in this dispute (from the alphabet's table, the same for
    both sides). Read them too: the deciding rule is often one of these and not one a side cites.
- `ALPHABET.md`: what every event kind and field means. Read it first. An event is a fact a judge at the table
  could see; the alphabet is fixed and is not on trial.
- The rules text: `python3 tlc.py cr 117.3 117.4` prints rules (a number prints the rule and its subrules).
  Read every rule either side cites, in full, and the rules they refer to.

## How to decide

1. Reconstruct the situation from `after`. Use only what the events and the snapshot say. If something is not
   said (a position that starts mid-game), it is unknown, and a side that needs it to be one way is not
   supported by that alone.
2. Read the cited rules. Ask: does the rules text forbid `event` here? Does it require something else first?
3. Give one verdict:
   - `X` or `Y`: the rules support that side; the other source is wrong here.
   - `both`: the text really supports either reading; say what the text leaves open.
   - `neither`: both are wrong (for example the refusing side is right to refuse but for a rule that does not
     say that, and the allowing side is wrong to allow).
   - `alphabet`: the dispute cannot be settled because the events cannot express what the rule needs.
4. A side is not right because it is stricter, or because it cites more rules, or because software commonly
   behaves that way. Only the rules text counts. If you are not sure, say so in `confidence`.

Do not use anything but the files in your folder and the rules text. Do not look for the sources' files, for
engines, tests or bug notes. Copy no rules text into your output: cite rule ids and use your own words.

## What you write

`verdicts.jsonl`, one line per dispute, in order:

```json
{"n": 1, "verdict": "Y", "rule": "500.7", "why": "an extra turn is added after an existing turn, so none can be the first", "confidence": "high"}
```

`rule` is the rule id that decides it; `why` is at most 40 words, yours; `confidence` is `high`, `medium` or
`low`. Then, in your final message: the count of each verdict, and any dispute you want a second reader on.
