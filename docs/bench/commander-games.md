# Commander game profiles

One four-seat Commander table of the committed M1 id lists, stood in with cards every engine supports, measured phase by phase and symbol by symbol. Not measured yet: no workflow runs `tools/bench/cmdr_profile.py`, so nothing here is a number. The instruction counts of whole Commander games are on the [speed page](README.md#what-we-measure), re-measured by the pins bot.

## How it is measured

`tools/bench/cmdr_profile.py` plays the table on the release build, differences two Callgrind seed counts for instructions per decision and the phase split, and reads `perf stat` when the PMU is readable. Its decisions per second are wall time: to measure on a quiet box, with the command in the script's docstring, which writes this page with the commit and the machine class it was taken at.
