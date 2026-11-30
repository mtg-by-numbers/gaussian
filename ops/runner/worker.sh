#!/usr/bin/env bash
# Set a box up as a CI worker (one or more self-hosted runners), or take it down.
#
#   worker.sh check     TARGET                    # the box against what the gate needs; exit 1 if it cannot run it
#   worker.sh bootstrap TARGET [--runners N] [--prefix NAME]
#   worker.sh remove    TARGET [--runners N | --all] [--prefix NAME]
#   worker.sh remove    TARGET --gone --names NAME,NAME... [--prefix NAME]
#   worker.sh status    [TARGET]
#
# TARGET is `local` or an ssh destination (for example an ~/.ssh/config Host); box
# addresses come from the caller, never from this repo. ORG is --org, $GAUSSIAN_ORG, or
# the owner of this checkout's `origin`. `gh` runs on the caller's side only and needs
# admin:org. Tokens travel on stdin, never in argv. Each name bootstrap registers is kept, one
# per line, in ~/.config/gaussian/runners on the box: bootstrap refuses to shrink below it,
# and `remove --all` removes those names as well as the runner directories it finds.
# A box that is gone cannot say which runners were its own: `remove --gone` takes their names.
#
# Replaceable commands (tests): GH_CMD (gh), SSH_CMD (ssh -o BatchMode=yes; called as
# SSH_CMD TARGET CMD), RUN_CMD (a prefix for `local`), WORKER_INSTALLER (the on-box
# installer), WORKER_WAIT and WORKER_POLL (seconds to wait for a runner, and between looks).
# GAUSSIAN_SSH_KEY is offered alone, so ssh does not run out of attempts.
# The single-quoted snippets run on the box, so $ in them must not expand here.
# shellcheck disable=SC2016
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
INSTALLER=${WORKER_INSTALLER:-$HERE/install-runner.sh}
LABELS=${GAUSSIAN_RUNNER_LABELS:-gaussian,bazel}
GROUP=${GAUSSIAN_RUNNER_GROUP:-gaussian}
WAIT=${WORKER_WAIT:-120}
POLL=${WORKER_POLL:-3}

# What the gate needs. Python and Node are not among them: the gate fetches the versions in
# tools/toolchain.toml itself.
# Measured with `/usr/bin/time -v bash tools/gate.sh` plus a 5 s sample of `du -sk` over the
# new top-level /tmp entries, on a warm Bazel disk cache (the Bazel steps hit it): the run took
# 951 s of CPU (user + system) in 584 s of wall time on a loaded machine, the largest process
# held 1.66 GB (maximum resident set size), /tmp peaked at 0.10 GB (rounded up with the
# 1.5 factor: 1 GB), and the work directory held target/ 1.8 GB, Bazel's output base 0.31 GB,
# the tools cache 0.44 GB and .spike/ 0.20 GB, with the shared cargo registry 2.0 GB.
# Estimates, kept: the disk (a cold Bazel disk cache grows towards its 60 GB cap, so the warm
# run does not bound it), the cores (average use 1.6, the peak was not sampled) and the memory
# (one process's peak, not the sum of the concurrent ones; Bazel's JVM is capped at 4 GB).
MIN_WORK_GB=20
MIN_TMP_GB=1
MIN_CORES=4
MIN_MEM_GB=8

read -ra GHC <<<"${GH_CMD:-gh}"
read -ra SSHC <<<"${SSH_CMD:-ssh -o BatchMode=yes}"
read -ra RUN <<<"${RUN_CMD:-}"
if [ -n "${GAUSSIAN_SSH_KEY:-}" ] && [ -z "${SSH_CMD:-}" ]; then SSHC+=(-o IdentitiesOnly=yes -i "$GAUSSIAN_SSH_KEY"); fi

die() { echo "worker: $*" >&2; exit 1; }
say() { echo "worker: $*"; }
ghc() { "${GHC[@]}" "$@"; }

# box SCRIPT: run a shell snippet on the target (stdin passes through).
box() {
  local s="export XDG_RUNTIME_DIR=\${XDG_RUNTIME_DIR:-/run/user/\$(id -u)}; $1"
  if [ "$TARGET" = local ]; then
    "${RUN[@]}" bash -c "$s"
  else
    "${SSHC[@]}" "$TARGET" "bash -c $(printf '%q' "$s")"
  fi
}
boxq() { box "$1" </dev/null; }

# One line per runner: id, name, status, busy, labels.
org_runners() {
  ghc api --paginate "orgs/$ORG/actions/runners" --jq '.runners[] | [.id, .name, .status, .busy, ([.labels[].name] | join(","))] | @tsv' \
    || die "cannot list the runners of $ORG (gh needs admin:org)"
}

STATE='$HOME/.config/gaussian/runners'

# The names recorded on the target for PREFIX, in number order.
box_recorded() {
  boxq "cat \"$STATE\" 2>/dev/null | grep -E '^$PREFIX-[0-9]+\$' | sort -V || true"
}

# record NAME: remember a registered runner on the target (once).
record() {
  boxq "f=\"$STATE\"; mkdir -p \"\${f%/*}\"; grep -qxF '$1' \"\$f\" 2>/dev/null || echo '$1' >> \"\$f\""
}

# The target's runner directories for PREFIX, in number order.
box_runners() {
  boxq "cd \"\$HOME/gaussian-runner\" 2>/dev/null && ls -1 | grep -E '^$PREFIX-[0-9]+\$' | sort -V || true"
}

PROBE=$(
  cat <<'EOF'
v() { command -v "$1" >/dev/null 2>&1; }
ver() { { "$@" 2>&1 || true; } | head -1 | grep -Eo '[0-9]+(\.[0-9]+)+' | head -1 || true; }
if v python3; then echo "python3=$(python3 -c 'import sys; print("%d.%d" % sys.version_info[:2])' 2>/dev/null)"; fi
if v node; then echo "node=$(ver node --version)"; fi
if v git; then echo "git=$(ver git --version)"; fi
if v curl; then echo "curl=$(ver curl --version)"; fi
for c in cc gcc; do if v $c; then echo "cc=$(ver $c --version)"; break; fi; done
if v valgrind; then echo "valgrind=$(ver valgrind --version)"; fi
if v rustup; then
  echo "rustup=$(ver rustup --version)"
  if rustup toolchain list 2>/dev/null | grep -q "^$WANT_RUST"; then echo "toolchain=yes"; else echo "toolchain=no"; fi
fi
W=$HOME/gaussian-runner; [ -d "$W" ] || W=$HOME
echo "disk_work=$(df -Pk "$W" | awk 'NR==2 {printf "%d", $4 / 1048576}')"
echo "disk_tmp=$(df -Pk /tmp | awk 'NR==2 {printf "%d", $4 / 1048576}')"
echo "tmp_total=$(df -Pk /tmp | awk 'NR==2 {printf "%d", $2 / 1048576}')"
echo "tmp_fs=$(stat -f -c %T /tmp)"
echo "cores=$(nproc)"
echo "mem=$(awk '/^MemTotal/ {printf "%d", $2 / 1048576}' /proc/meminfo)"
echo "linger=$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null || echo no)"
if sudo -n true >/dev/null 2>&1; then echo "sudo=yes"; else echo "sudo=no"; fi
if v apt-get; then echo "apt=yes"; else echo "apt=no"; fi
EOF
)

declare -A P
MISSING=0 APT_PKGS="" NEED_RUSTUP=0 NEED_LINGER=0

req() { printf '%-12s %-22s %-22s %s\n' "$1" "$2" "$3" "$4"; }
bad() { MISSING=$((MISSING + 1)); }

# do_check: probe the target, print the requirement table, set MISSING and what bootstrap installs.
do_check() {
  local out k v want_rust want_py want_node groups
  want_rust=$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$ROOT/rust-toolchain.toml")
  want_py=$(sed -n '/^\[python\]$/,/^\[/s/^version = "\(.*\)"$/\1/p' "$ROOT/tools/toolchain.toml")
  want_node=$(sed -n '/^\[node\]$/,/^\[/s/^version = "\(.*\)"$/\1/p' "$ROOT/tools/toolchain.toml")
  out=$(boxq "WANT_RUST=$want_rust; $PROBE") || die "$TARGET does not answer"
  P=()
  while IFS='=' read -r k v; do P[$k]=$v; done <<<"$out"
  MISSING=0 APT_PKGS="" NEED_RUSTUP=0 NEED_LINGER=0
  local can_apt=0
  [ "${P[sudo]:-no}" = yes ] && [ "${P[apt]:-no}" = yes ] && can_apt=1

  req requirement found needed verdict
  req python3 "${P[python3]:-none}" "gate fetches $want_py" ok
  req node "${P[node]:-none}" "gate fetches $want_node" ok
  local t
  for t in git curl; do
    if [ -n "${P[$t]:-}" ]; then req "$t" "${P[$t]}" any ok; else req "$t" none any MISSING; bad; fi
  done
  if [ -n "${P[cc]:-}" ]; then req "C compiler" "${P[cc]}" any ok
  elif [ "$can_apt" = 1 ]; then req "C compiler" none any "will install"; APT_PKGS="build-essential"
  else req "C compiler" none any MISSING; bad; fi
  if [ -n "${P[valgrind]:-}" ]; then req valgrind "${P[valgrind]}" any ok
  elif [ "$can_apt" = 1 ]; then req valgrind none any "will install"; APT_PKGS="${APT_PKGS:+$APT_PKGS }valgrind"
  else req valgrind none any MISSING; bad; fi
  if [ -n "${P[rustup]:-}" ]; then req rustup "${P[rustup]}" any ok
  elif [ -n "${P[curl]:-}" ]; then req rustup none any "will install"; NEED_RUSTUP=1
  else req rustup none any MISSING; bad; fi
  req "rust $want_rust" "${P[toolchain]:-no}" "gate installs it" ok
  if [ "${P[disk_work]:-0}" -ge "$MIN_WORK_GB" ]; then v=ok; else v=MISSING; bad; fi
  req "disk work" "${P[disk_work]:-0}G free" ">=${MIN_WORK_GB}G" "$v"
  if [ "${P[disk_tmp]:-0}" -ge "$MIN_TMP_GB" ]; then v=ok; else v=MISSING; bad; fi
  local ram=""
  [ "${P[tmp_fs]:-}" = tmpfs ] && ram=", RAM disk ${P[tmp_total]}G"
  req "disk /tmp" "${P[disk_tmp]:-0}G free$ram" ">=${MIN_TMP_GB}G" "$v"
  if [ "${P[cores]:-0}" -ge "$MIN_CORES" ]; then v=ok; else v=MISSING; bad; fi
  req cores "${P[cores]:-0}" ">=$MIN_CORES" "$v"
  if [ "${P[mem]:-0}" -ge "$MIN_MEM_GB" ]; then v=ok; else v=MISSING; bad; fi
  req memory "${P[mem]:-0}G" ">=${MIN_MEM_GB}G" "$v"
  if [ "${P[linger]:-no}" = yes ]; then req linger yes yes ok; else req linger "${P[linger]:-no}" yes "will enable"; NEED_LINGER=1; fi
  req sudo "${P[sudo]:-no}" "only for apt installs" ok
  groups=$(ghc api "orgs/$ORG/actions/runner-groups" --jq '.runner_groups[].name' 2>/dev/null || true)
  if grep -qx "$GROUP" <<<"$groups"; then
    req "runner group" "$GROUP" "reachable via gh" ok
  else
    req "runner group" none "$GROUP via gh" MISSING
    bad
  fi
  if [ "$MISSING" -gt 0 ]; then say "$TARGET cannot run the gate: $MISSING requirement(s) MISSING"; fi
}

cmd_check() {
  do_check
  [ "$MISSING" -eq 0 ]
}

cmd_bootstrap() {
  do_check
  [ "$MISSING" -eq 0 ] || die "nothing changed"
  local recorded
  mapfile -t recorded < <(box_recorded)
  if [ "$RUNNERS" -lt "${#recorded[@]}" ]; then
    die "$TARGET has ${#recorded[@]} recorded runner(s) named $PREFIX-N, more than --runners $RUNNERS; bootstrap does not shrink. Run: $0 remove $TARGET --runners $((${#recorded[@]} - RUNNERS))${PREFIX_ARG}"
  fi
  if [ -n "$APT_PKGS" ]; then
    say "installing $APT_PKGS"
    boxq "sudo -n apt-get update -q && sudo -n apt-get install -y -q $APT_PKGS"
  fi
  if [ "$NEED_RUSTUP" = 1 ]; then
    say "installing rustup"
    boxq 'curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none'
  fi
  if [ "$NEED_LINGER" = 1 ]; then
    say "enabling linger"
    boxq 'loginctl enable-linger "$(id -un)"'
  fi
  boxq 'f=$HOME/.config/gaussian/runner.env; [ -e "$f" ] || { mkdir -p "${f%/*}"; printf "# Limits for the runners on this box, e.g.\n#BAZEL_LOCAL_CPU=%s\n" "$(nproc)" > "$f"; echo "worker: wrote $f"; }'

  local have want next i name token
  mapfile -t have < <(box_runners)
  for name in "${have[@]}"; do record "$name"; done
  want=$((RUNNERS - ${#have[@]}))
  if [ "$want" -le 0 ]; then
    say "$TARGET already has ${#have[@]} runner(s) named $PREFIX-N"
    return 0
  fi
  next=$({ org_runners | awk -F'\t' '{print $2}'; printf '%s\n' "${have[@]}"; } | sed -n "s/^$PREFIX-\([0-9][0-9]*\)\$/\1/p" | sort -n | tail -1)
  next=${next:-0}
  box 'mkdir -p "$HOME/.cache/gaussian" && cat > "$HOME/.cache/gaussian/install-runner.sh"' <"$INSTALLER"
  for ((i = 1; i <= want; i++)); do
    name=$PREFIX-$((next + i))
    say "installing runner $name"
    token=$(ghc api -X POST "orgs/$ORG/actions/runners/registration-token" --jq .token) || die "no registration token"
    printf '%s' "$token" | box "GAUSSIAN_RUNNER_GROUP=$GROUP bash \"\$HOME/.cache/gaussian/install-runner.sh\" https://github.com/$ORG $name $LABELS"
    wait_online "$name"
    record "$name"
  done
}

wait_online() {
  local deadline=$((SECONDS + WAIT))
  while ! org_runners | awk -F'\t' -v n="$1" '$2 == n && $3 == "online" {f = 1} END {exit !f}'; do
    [ "$SECONDS" -lt "$deadline" ] || die "runner $1 is not online after ${WAIT}s (see: worker.sh status $TARGET)"
    sleep "$POLL"
  done
  say "runner $1 is online"
}

cmd_remove() {
  local up=1 names=() all rec n id busy line token left=0 skip=" "
  if [ "$GONE" = 1 ]; then
    up=0
    [ -z "$RUNNERS" ] || die "remove --gone does not take --runners (it cannot tell which are the box's): give --names $PREFIX-1,$PREFIX-2"
    [ "$ALL" = 0 ] || die "remove --gone does not take --all: give --names NAME,NAME..."
    [ "${#NAMES[@]}" -gt 0 ] || die "remove --gone needs --names NAME,NAME... (the box's registrations, each starting $PREFIX-)"
    names=("${NAMES[@]}")
  else
    [ "${#NAMES[@]}" -eq 0 ] || die "--names goes with --gone"
    boxq true 2>/dev/null || die "$TARGET does not answer; if it is gone, add --gone --names NAME,NAME..."
    [ "$ALL" = 1 ] || [ -n "$RUNNERS" ] || die "remove needs --runners N or --all"
    mapfile -t all < <(box_runners)
    if [ "$ALL" = 1 ]; then
      mapfile -t rec < <(box_recorded)
      mapfile -t names < <(printf '%s\n' "${all[@]}" "${rec[@]}" | grep . | sort -uV)
    elif [ "${#all[@]}" -gt 0 ]; then
      mapfile -t names < <(printf '%s\n' "${all[@]}" | tail -n "$RUNNERS")
    fi
  fi
  # Deregister first, so no job is routed to a runner being torn down.
  for n in "${names[@]}"; do
    line=$(org_runners | awk -F'\t' -v n="$n" '$2 == n') || true
    [ -n "$line" ] || continue
    id=${line%%$'\t'*}
    busy=$(awk -F'\t' '{print $4}' <<<"$line")
    if [ "$busy" = true ] && [ "$GONE" = 0 ]; then
      say "$n is busy: left in place (retry when idle, or --gone if the box is gone)"
      skip="$skip$n "
      left=1
      continue
    fi
    say "deregistering $n"
    ghc api -X DELETE "orgs/$ORG/actions/runners/$id" >/dev/null
  done
  if [ "$up" = 1 ]; then
    for n in "${names[@]}"; do
      case "$skip" in *" $n "*) continue ;; esac
      say "removing $n from $TARGET"
      token=$(ghc api -X POST "orgs/$ORG/actions/runners/remove-token" --jq .token) || token=""
      printf '%s' "$token" | box "d=\"\$HOME/gaussian-runner/$n\"; u=gaussian-runner-$n.service
        systemctl --user disable --now \"\$u\" 2>/dev/null || true
        t=\$(cat); if [ -x \"\$d/config.sh\" ]; then (cd \"\$d\" && ./config.sh remove --token \"\$t\") >/dev/null 2>&1 || true; fi
        rm -rf \"\$d\" \"\$HOME/.config/systemd/user/\$u\"; systemctl --user daemon-reload
        f=\"$STATE\"; if [ -e \"\$f\" ]; then grep -vxF '$n' \"\$f\" > \"\$f.new\" || true; mv \"\$f.new\" \"\$f\"; fi"
    done
  fi
  # Nothing of the named runners may be left.
  for n in "${names[@]}"; do
    case "$skip" in *" $n "*) continue ;; esac
    if org_runners | awk -F'\t' -v n="$n" '$2 == n {f = 1} END {exit !f}'; then say "$n is still registered"; left=1; fi
    if [ "$up" = 1 ] && boxq "[ -e \"\$HOME/gaussian-runner/$n\" ]"; then say "$n is still on $TARGET"; left=1; fi
  done
  [ "$up" = 0 ] || say "the toolchain (rustup, valgrind, packages) is left in place"
  [ "$left" = 0 ]
}

cmd_status() {
  printf '%-22s %-9s %-6s %s\n' name status busy labels
  org_runners | awk -F'\t' '{printf "%-22s %-9s %-6s %s\n", $2, $3, $4, $5}'
  [ -n "$TARGET" ] || return 0
  local n
  echo "$TARGET:"
  while IFS= read -r n; do
    [ -n "$n" ] || continue
    printf '  %-22s %s\n' "$n" "$(boxq "systemctl --user is-active gaussian-runner-$n.service" || true)"
  done < <(box_runners)
  boxq 'echo "  load $(cut -d" " -f1-3 /proc/loadavg); free disk $(df -h --output=avail "$HOME" | tail -1 | tr -d " ")"'
}

VERB=${1:-}
[ -n "$VERB" ] || { sed -n '2,9p' "$0"; exit 2; }
shift
TARGET="" ORG=${GAUSSIAN_ORG:-} RUNNERS="" PREFIX=gaussian-runner ALL=0 GONE=0 NAMES=() PREFIX_ARG=""
while [ $# -gt 0 ]; do
  case $1 in
  --org) ORG=${2:?--org needs a value}; shift ;;
  --runners) RUNNERS=${2:?--runners needs a value}; shift ;;
  --prefix) PREFIX=${2:?--prefix needs a value}; shift ;;
  --names) IFS=, read -ra NAMES <<<"${2:?--names needs a value}"; shift ;;
  --all) ALL=1 ;;
  --gone) GONE=1 ;;
  -*) die "unknown option $1" ;;
  *) [ -z "$TARGET" ] || die "one TARGET only"; TARGET=$1 ;;
  esac
  shift
done
case "$PREFIX" in *[!A-Za-z0-9_-]* | "") die "--prefix: letters, digits, - and _ only" ;; esac
[ "$PREFIX" = gaussian-runner ] || PREFIX_ARG=" --prefix $PREFIX"
for n in "${NAMES[@]}"; do
  case "$n" in "$PREFIX"-?*) ;; *) die "--names: $n does not start with $PREFIX-" ;; esac
  case "$n" in *[!A-Za-z0-9_-]*) die "--names: letters, digits, - and _ only" ;; esac
done
case "$RUNNERS" in *[!0-9]*) die "--runners takes a number" ;; esac
[ -n "$ORG" ] || ORG=$(git -C "$ROOT" remote get-url origin 2>/dev/null | sed -n 's#.*[:/]\([^/]*\)/[^/]*$#\1#p')
[ -n "$ORG" ] || die "no org: give --org or set GAUSSIAN_ORG"
case $VERB in
check | bootstrap | remove) [ -n "$TARGET" ] || die "$VERB needs a TARGET (local or an ssh destination)" ;;
status) ;;
*) die "unknown verb $VERB (check, bootstrap, remove, status)" ;;
esac
[ "$VERB" != bootstrap ] || RUNNERS=${RUNNERS:-1}
"cmd_$VERB"
