#!/bin/sh
# Tests following the system appearance on Linux against a mock desktop portal:
#   scripts/portal-test.sh
# Needs dbus (dbus-run-session), python3-dbus and python3-gi.
set -eu
cd "$(dirname "$0")/.."
dbus-run-session -- sh -c '
    python3 scripts/mock_portal.py &
    portal=$!
    sleep 1
    cargo test -p cpui --lib platform::linux::appearance -- --include-ignored
    status=$?
    kill $portal
    exit $status
'
