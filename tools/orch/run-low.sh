#!/usr/bin/env bash
# run-low.sh: run a build or test command at low priority, so parallel workers never starve the box.
#
#   tools/orch/run-low.sh CMD [ARGS...]
#   ORCH_RUN=tools/orch/run-low.sh tools/orch/prep.sh NAME    # as the optional ORCH_RUN hook
#   tools/orch/run-low.sh --help
#
# CMD runs at nice 19 and, where ionice exists, idle IO priority. When ORCH_SLICE names a systemd
# user slice and systemd-run exists, CMD also runs in a transient scope in that slice, so the
# slice's CPU and memory limits hold for everything it starts (a build server included).
# Nothing here is required: without the hook, the scripts run commands directly.
# Exit status: CMD's; 2 with no CMD.
set -u
case "${1:-}" in
-h | --help) sed -n '2,/^[^#]/{/^#/s/^# \{0,1\}//p}' "$0"; exit 0 ;;
"") echo "usage: run-low.sh CMD [ARGS...]" >&2; exit 2 ;;
esac
low=(nice -n 19)
command -v ionice >/dev/null 2>&1 && low+=(ionice -c 3)
if [ -n "${ORCH_SLICE:-}" ] && command -v systemd-run >/dev/null 2>&1; then
	exec systemd-run --user --scope --quiet --collect --slice="$ORCH_SLICE" "${low[@]}" "$@"
fi
exec "${low[@]}" "$@"
