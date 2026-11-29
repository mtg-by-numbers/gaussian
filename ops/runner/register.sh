#!/usr/bin/env bash
# Register gaussian runners on the boxes named on the command line.
#
#   register.sh ORG local NAME [user@host NAME ...]
#
# "local" installs on this box. Box addresses come from the caller (for example
# the fleet's local config), never from this repo. Needs `gh` with admin:org.
set -euo pipefail
ORG=${1:?org}; shift
LABELS=${GAUSSIAN_RUNNER_LABELS:-gaussian,bazel}
HERE=$(cd "$(dirname "$0")" && pwd)

while [ $# -ge 2 ]; do
  target=$1 name=$2; shift 2
  token=$(gh api -X POST "orgs/$ORG/actions/runners/registration-token" --jq .token)
  if [ "$target" = local ]; then
    printf '%s' "$token" | bash "$HERE/install-runner.sh" "https://github.com/$ORG" "$name" "$LABELS"
  else
    ssh -o BatchMode=yes "$target" 'cat > /tmp/gaussian-install-runner.sh' < "$HERE/install-runner.sh"
    printf '%s' "$token" | ssh -o BatchMode=yes "$target" \
      "bash /tmp/gaussian-install-runner.sh https://github.com/$ORG $name $LABELS; rm -f /tmp/gaussian-install-runner.sh"
  fi
done
gh api "orgs/$ORG/actions/runners" --jq '.runners[] | [.name, .status, ([.labels[].name] | join(","))] | @tsv'
