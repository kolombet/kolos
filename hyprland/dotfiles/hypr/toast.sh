#!/usr/bin/env bash
# Usage: toast.sh brightness|volume percent
# Shows the macOS-style top-centre pill (kolos-osd, ~/kolos/osd). The first call
# starts its daemon, so detach it: callers (gamepad-shortcuts.py) wait for us.
setsid -f kolos-osd "${1,,}" "$2" >/dev/null 2>&1
