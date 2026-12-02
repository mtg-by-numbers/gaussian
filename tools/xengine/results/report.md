> **Note:** Numbers collected on a loaded machine are not valid benchmark results.

- CPU: AMD EPYC 9R14 (32 physical cores), kernel 7.0.0-1014-aws, pinned core 31
- load1 before 1.46, after 7.64; instructions: perf stat failed: r perf_event_mlock_kb without CAP_IPC_LOCK
>= 0: Disallow raw and ftrace function tracepoint access
>= 1: Disallow CPU event access
>= 2: Disallow kernel profiling
To make the adjusted perf_event_paranoid setting permanent preserve it
in /etc/sysctl.conf (e.g. kernel.perf_event_paranoid = <setting>)
- seats 2, rounds 6, decks deck-1.txt, deck-2.txt; G per engine {'gorge': 230, 'dirac': 6070, 'gaussian': 4286, 'third-party': 312}

| Engine | us/game | ns/decision | M instr/game | instr/decision | turns/game | decisions/game | self-timed us/game | peak RSS MB | floor RSS MB | det. | quiet |
|---|---|---|---|---|---|---|---|---|---|---|---|
| gorge | 1.14e+04 (cv 0.3%, 1.14e+04-1.14e+04) | 3.68e+04 (cv 0.3%, 3.67e+04-3.7e+04) | - | - | 12.8 (cv 0.0%, 12.8-12.8) | 309 (cv 0.0%, 309-309) | 1.15e+04 (cv 0.2%, 1.15e+04-1.16e+04) | 110 | 54 | yes | yes |
| dirac | 457 (cv 0.5%, 453-459) | 4.26e+03 (cv 0.5%, 4.23e+03-4.29e+03) | - | - | 12.9 (cv 0.0%, 12.9-12.9) | 107 (cv 0.0%, 107-107) | 457 (cv 0.2%, 455-458) | 132 | 125 | yes | yes |
| gaussian | 702 (cv 1.5%, 686-714) | 2.14e+03 (cv 1.5%, 2.09e+03-2.17e+03) | - | - | 12.9 (cv 0.0%, 12.9-12.9) | 329 (cv 0.0%, 329-329) | 701 (cv 0.9%, 692-707) | 372 | 372 | yes | yes |
| third-party | 9.78e+03 (cv 0.3%, 9.73e+03-9.81e+03) | 2.9e+04 (cv 0.3%, 2.89e+04-2.91e+04) | - | - | 12.9 (cv 0.0%, 12.9-12.9) | 337 (cv 0.0%, 337-337) | 9.91e+03 (cv 0.2%, 9.88e+03-9.93e+03) | 79 | 71 | yes | yes |

| Engine | cores | aggregate games/s | per core games/s | det. |
|---|---|---|---|---|
| gorge | 1 | 81.8 | 81.8 | yes |
| gorge | 8 | 650.9 | 81.4 | yes |
| gorge | 32 | 2548.0 | 79.6 | yes |
| dirac | 1 | 2067.1 | 2067.1 | yes |
| dirac | 8 | 16443.4 | 2055.4 | yes |
| dirac | 32 | 64463.0 | 2014.5 | yes |
| gaussian | 1 | 550.6 | 550.6 | yes |
| gaussian | 8 | 4377.4 | 547.2 | yes |
| gaussian | 32 | 16921.9 | 528.8 | yes |
| third-party | 1 | 96.2 | 96.2 | yes |
| third-party | 8 | 763.3 | 95.4 | yes |
| third-party | 32 | 3003.1 | 93.8 | yes |

## Digest agreement

Same seeds on every engine; an engine that shuffles its own way plays other games, so
agreement is expected only between engines that share a shuffle.

- **All-engine identical games:** 0/690 (0.0%)

| Pair | Identical | First divergence |
|---|---:|---|
| gorge vs dirac | 600/690 | game 5 (seed 6) |
| gorge vs gaussian | 0/690 | game 0 (seed 1) |
| gorge vs third-party | 0/690 | game 0 (seed 1) |
| dirac vs gaussian | 0/12858 | game 0 (seed 1) |
| dirac vs third-party | 0/936 | game 0 (seed 1) |
| gaussian vs third-party | 0/936 | game 0 (seed 1) |
