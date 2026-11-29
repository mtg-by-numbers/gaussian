#!/usr/bin/env bash
# Install one self-hosted GitHub Actions runner for the org as a systemd *user*
# service on the box this runs on. No sudo: the user needs systemd linger
# (`loginctl show-user $USER -p Linger` says yes).
#
#   install-runner.sh ORG_URL NAME LABELS < token
#
# The registration token arrives on stdin, never in argv. Box-specific limits go
# in ~/.config/gaussian/runner.env on the box (not in git), for example
#   BAZEL_LOCAL_CPU=16
#   BAZEL_LOCAL_RAM_MB=32768
set -euo pipefail

ORG_URL=${1:?org url}
NAME=${2:?runner name}
LABELS=${3:?labels}
TOKEN=$(cat)
[ -n "$TOKEN" ] || { echo "no registration token on stdin" >&2; exit 2; }

VER=2.338.2
SHA=baebf204307bac6193480852732f0aba2ae97b6c5597c244f4d5558390147c40
DIR="$HOME/gaussian-runner/$NAME"
UNIT="gaussian-runner-$NAME.service"

[ "$(loginctl show-user "$USER" -p Linger --value)" = yes ] || { echo "linger is off for $USER: run 'loginctl enable-linger $USER' first" >&2; exit 3; }

mkdir -p "$DIR" "$HOME/.config/systemd/user" "$HOME/.config/gaussian"
cd "$DIR"
if [ ! -x ./config.sh ]; then
  TGZ="actions-runner-linux-x64-$VER.tar.gz"
  curl -fsSL -o "$TGZ" "https://github.com/actions/runner/releases/download/v$VER/$TGZ"
  echo "$SHA  $TGZ" | sha256sum -c -
  tar xzf "$TGZ" && rm "$TGZ"
fi

./config.sh --unattended --replace --url "$ORG_URL" --token "$TOKEN" \
  --name "$NAME" --labels "$LABELS" --work _work --runnergroup "${GAUSSIAN_RUNNER_GROUP:-gaussian}"

touch "$HOME/.config/gaussian/runner.env"
cat > "$HOME/.config/systemd/user/$UNIT" <<EOF
[Unit]
Description=gaussian CI runner $NAME
After=network-online.target

[Service]
WorkingDirectory=$DIR
EnvironmentFile=-%h/.config/gaussian/runner.env
ExecStart=$DIR/run.sh
Nice=10
CPUWeight=50
Restart=always
RestartSec=10

[Install]
WantedBy=default.target
EOF
systemctl --user daemon-reload
systemctl --user enable --now "$UNIT"
systemctl --user --no-pager --lines=0 status "$UNIT" | head -3
