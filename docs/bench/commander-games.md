# Commander game profiles

One four-seat Commander table of the committed M1 id lists, stood in with cards every engine supports, measured phase by phase and symbol by symbol. Not measured yet: the pins bot runs `tools/bench/cmdr_profile.py` at publish time and fills this page, so until then nothing here is a number.

## How it is measured

`tools/bench/cmdr_profile.py` plays the table on the release build, differences two Callgrind seed counts for instructions per decision and the phase split, and reads `perf stat` when the PMU is readable. The exact command is on the generated page, with the commit and the machine class it was taken at.
