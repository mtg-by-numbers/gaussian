# shellcheck shell=bash
# jobs.sh: the job budget every build script honours. Sourced, never run.
#
# gx_jobs prints the number of parallel build jobs: GX_JOBS first (the runner's core budget, as
# tools/gate.sh reads it), then CARGO_BUILD_JOBS, then GX_JOBS_DEFAULT. This file is the one place
# that default is written; no script states its own.

GX_JOBS_DEFAULT=4

gx_jobs() {
	printf '%s\n' "${GX_JOBS:-${CARGO_BUILD_JOBS:-$GX_JOBS_DEFAULT}}"
}
