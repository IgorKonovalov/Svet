#!/bin/bash
# The list mode of the harness's live-runner lib (its `LIVE_LIST` branch), which CI cannot read:
# `run` records its label, its command line and, with LIVE_HINTS set, its hint.
run() {
  local label="$1" hint="$2"; shift 2
  printf '%s\0%s\0' "$label" "$#" >>"$LIVE_LIST"; printf '%s\0' "$@" >>"$LIVE_LIST"
  [ -z "${LIVE_HINTS:-}" ] || printf '%s\0%s\0' "$label" "$hint" >>"$LIVE_HINTS"
}
note() { :; }
live_end() { exit 0; }
