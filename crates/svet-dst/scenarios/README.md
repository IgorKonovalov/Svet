# Committed scenarios

Minimal scenario files for findings against the engine: a seed that fails a check because the
engine is wrong, where the fix is not local to the lane that found it. Each file is the shrink's
output as the command wrote it (`target/dst/<seed>.dst`), committed here under a name that says
what it shows, with the `docs/backlog.md` entry that carries the fix naming the file and the
seed. The gate batch's seed range moves past the seed, and the test that runs the batch names
the entry, so nothing is hidden.

Rerun one with:

```sh
cargo run -p svet-dst -- --scenario crates/svet-dst/scenarios/<name>.dst
```

It prints a line per step and, while the finding stands, the failure and one JSON line, and
exits 1; once the engine is fixed it passes and exits 0, and the file can go.

The grammar (one step per line, the same text the command prints per step) is documented at
the top of `crates/svet-dst/src/scenario_text.rs`. A file names its world by the generator's
noise seed and may attach a planted fault to one step (`plant counts step 1`); a committed
finding carries no plant. A `net` line makes a net scenario (inputs, submissions, ticks and
walker moves driving a server and its clients), which `--scenario` runs the same way.

No finding is committed yet.
