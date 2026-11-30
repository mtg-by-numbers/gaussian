# CI workers

The gate (`.github/workflows/gate.yml`) runs on self-hosted runners labelled `gaussian`.
`ops/runner/worker.sh` sets a box up as a worker, or takes it down. Run it from any machine
with `gh` (admin:org) and ssh access; `gh` never runs on the box.

```mermaid
flowchart LR
  C["check: probe the box"] --> M{"anything MISSING?"}
  M -- yes --> S["stop, nothing changed"]
  M -- no --> I["install what is missing: apt (valgrind, build-essential), rustup, linger"]
  I --> E["runner.env if absent"]
  E --> R["N runners: token on stdin, install-runner.sh, wait for online"]
```

```sh
ops/runner/worker.sh check     BOX                     # what the box has against what the gate needs
ops/runner/worker.sh bootstrap BOX --runners 2         # set up, then make it two runners (re-run: no change; fewer: refused)
ops/runner/worker.sh status    [BOX]                   # the org's runners; for BOX, units, load, disk
ops/runner/worker.sh remove    BOX --runners 1         # the highest-numbered runner on the box
ops/runner/worker.sh remove    BOX --all               # deregister, stop, delete; the toolchain stays
ops/runner/worker.sh remove    BOX --gone --names ci-3,ci-4  # the box no longer answers: deregister those names only
```

BOX is `local` or an ssh destination (an `~/.ssh/config` Host); addresses never go in the repo.
The org is `--org`, `$GAUSSIAN_ORG`, or the owner of `origin`. Runners are named
`gaussian-runner-N` (`--prefix` changes it); public logs show the name, so keep it neutral.
Every name `bootstrap` registers is kept in `~/.config/gaussian/runners` on the box, so a
smaller `--runners` is refused (the message prints the `remove` that shrinks it) and `remove --all`
also removes a registration whose directory is gone. `--gone --names` takes exactly the
registrations named, each starting with the prefix. A busy runner is left alone unless `--gone`. Tests: `python3 -m unittest ops/runner/test_worker.py`.

`check` prints one line per requirement and exits 1 if the box cannot run the gate:

| requirement | needed |
|---|---|
| python3, node | not needed: the gate fetches `tools/toolchain.toml`'s versions itself ([CI and the gate](../../AGENTS.md#ci-and-the-gate)); the row shows what the box has |
| git, curl | any |
| C compiler, valgrind | any; `bootstrap` installs them with `sudo -n apt-get` |
| rustup | `bootstrap` installs it; the gate installs the pinned toolchain itself |
| disk, cores, memory | 20 GB free in the work directory (an estimate), 1 GB in /tmp (measured; a RAM disk is reported), 4 cores, 8 GB |
| linger | on; `bootstrap` runs `loginctl enable-linger` |
| runner group | `gaussian`, reachable with `gh` |
