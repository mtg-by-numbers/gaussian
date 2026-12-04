#!/usr/bin/env bash
# See tools/repro/README.md.
exec python3 "$(dirname "$0")/repro.py" build "$@"
