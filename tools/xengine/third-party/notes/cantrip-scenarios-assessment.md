# Assessment: using the third-party engine's scenario corpus

Status: notes for the owner; nothing here is built or landed.

## The corpus

- About 29,865 scenario files; about 21,785 of them cite a Comprehensive Rules number.
- Distinct rule ids cited: 1,465 by one count, 1,422 by another (the two counts differ in how
  sub-numbers and titles are normalised). 41 to 43 of those ids do not exist in our pinned edition.

## The sample result

A sample of 50 scenarios, judged for conversion to our scenario format:

- 26% rewritable now.
- 66% need a mechanic our engine lacks.
- 8% are specific to one card's text.

## The adversarial correction

An independent review (`landing-hit-rate-review.md`, same folder) found:

- The mean is 5.25 distinct non-basic cards per scenario, not one; 96.5% use two or more. Stand-in
  authoring cost is about five times what the first estimate implied.
- The extrapolation of "200 to 250 new rule ids" multiplies a per-scenario sample rate by a count of
  rule ids; the corpus is heavily skewed to a few frequent rules, so the yield is unsupported.
- Of the five prototype conversions, the net ledger gain was 0 rule ids: one fails on our engine
  today, two assert nothing (identical filler cards), two cover ids already covered.

## Verdict

Conversion is not what limits first-pass landing (rebases, bench drift and lane checks do). Use the
corpus in two ways only: as a ranked list of DSL and engine gaps (which mechanics the 66% need, by
frequency), and as a read-only lookup of edge cases when working on one rule.

## Licence note

The repository's top-level licence is the Unlicense (public domain dedication). Ideas and test cases
are free to use. Copy no code. Refer to scenarios by opaque ids in our own files, not by their text
or names.

## What not to take

- Their documented rule exceptions: they are a different engine's decisions, not rules.
- Rule citations from another edition of the rules: re-cite against our pin before trusting any id.
