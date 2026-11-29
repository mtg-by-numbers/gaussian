# Final message

The worker's last message is what the orchestrator reads first; the handoff holds the detail. Keep it within the line limit the brief gives, plain text, no greeting.

```text
{NAME} ({AGENT_ID}): {one-line result}. Handoff: {HANDOFF_PATH}.
Done: {item ids built or fixed}. Not done: {item ids, one reason each}.
Proof: {test files}; ledger follows {before} -> {after}.
Bench: {row} {before} -> {after} ({delta}); {row} ...; none over tolerance | {row} over: {structural fix}.
Decisions: {the calls the brief did not settle}.
Departures: {where you did something other than the brief, and why}.
Doc conflicts / doc owed: {file:line ...} | none.
Protected paths: {path, additive or needs sign-off} | none.
Files: {count} touched, listed in the handoff.
Gate: {the gate's last line}
```

The last line is always the gate's last line, copied, never paraphrased. A read-only worker (review, audit, triage, brief writer) ends with its report's path and its counts instead.
