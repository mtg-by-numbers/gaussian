#!/usr/bin/env bash
# A fixture for tools/static/fixtures.sh: shellcheck must reject it (SC2086, SC2164).
cd $1
rm -rf $2/*
