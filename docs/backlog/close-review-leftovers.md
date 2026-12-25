# Backlog: Close-review leftovers, by plan

Live, non-blocking technical follow-ups from closed plans that are not yet claimed by open plans (`0084`, `0085`, `0189`, `0190`, `0191`, `0192`). Obsolete pre-audit loaded-reading notes live in [`../backlog-archive.md`](../backlog-archive.md#pre-audit-loaded-reading-close-leftovers-00440126-novdec-2026).

## Plan 0142 (2026-12-15)

- **`far_copies_hold` third `FAR_RULE` downsample check:** Add a third comparison arm in `apps/flythrough/tests/cpu/far_field_source.rs` checking `PlantedSource` coarse cells directly against world-downsampled `FAR_RULE` cells within 1 cell so an anchor/rotation bug cannot cancel out across shared helpers. **Pick up:** next edit to `svet-world` plant far copies or [Plan 0188](../plans/0188-whorled-conifer-grammar-and-trunk-collars.md).

## Plan 0136 (2026-12-13)

- **Uncapped Floor `while in view waits` baseline & `gpu_far_field::filter::*` test times:** Record one quiet, uncapped `wall p50 while in view waits` baseline per scene on `main` (replacing 3.30 GHz capped indicative cells) and time the four `apps/flythrough/tests/gpu_far_field/filter.rs` tests uncapped on lavapipe (`< 10 s` or soak-mark).
