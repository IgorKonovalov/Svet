#!/bin/bash
# A runner seeded for rehearse-window.mjs's keys check: runs 1, 2 and 7 pass, 3 to 6 are loud.
set -u
here=$(cd "$(dirname "$0")" && pwd)
BIN=$here/flythrough
source "$here/lib.sh"

run "1. Named keys" "a) Fly to the arch.\n  keys: [W A S D] fly, [mouse] look, [Space] rise, [F7] lamp" "$BIN" --source cave
run "2. No keys" "a) Stand still and look.\n  keys: none" "$BIN" --source cave
run "3. No keys line" "a) Fly to the arch and dig." "$BIN" --source cave
run "4. An unbound key" "keys: [W A S D] fly, [Q] the lamp" "$BIN" --source cave
run "5. Walk without a level" "keys: [G] walk, [W A S D] move" "$BIN" --source cave
run "6. No brackets" "keys: fly around with the usual keys" "$BIN" --source cave
run "7. Walk in a level" "keys: [G] walk, [left click] dig, [3] the belt" "$BIN" --level 1
note "Run 7: what"
live_end
