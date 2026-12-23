#!/usr/bin/env bash
# Opens both pages of an interface package in headless Chrome with the fake backend and checks that
# each one starts (reportReady in ui/js/uiupdate.js). Usage: smoke-ui.sh <ui-N.zip>
# CHROME: the browser to use (default: google-chrome).
set -euo pipefail
zip=$(realpath "$1")
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
python3 -m zipfile -e "$zip" "$work/ui"
# the fake backend is not part of the package
cp -r "$root/ui/dev" "$work/ui/dev"
port=$((20000 + RANDOM % 20000))
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$work/ui" > /dev/null 2>&1 &
server=$!
trap 'kill $server 2> /dev/null; rm -rf "$work"' EXIT
for _ in $(seq 50); do curl -fs -o /dev/null --noproxy '*' "http://127.0.0.1:$port/index.html" && break; sleep 0.1; done
failed=0
for page in index.html mobile.html; do
  dom=$("${CHROME:-google-chrome}" --headless --no-sandbox --disable-gpu --no-proxy-server --user-data-dir="$work/profile" \
    --virtual-time-budget=20000 --dump-dom "http://127.0.0.1:$port/$page?mock=40" 2> "$work/log" || true)
  if grep -q '<html[^>]* data-ready="1"' <<< "$dom"; then
    echo "$page starts"
  else
    echo "::error::$page did not start"; tail -n 20 "$work/log"; failed=1
  fi
done
exit $failed
