# ADR-0105: The render objects hold the device and queue they were built with

> **Status:** accepted (Plan 0125's close, 2026-12-03), with an Outcome
> **Date:** 2026-12-03
> **Related plan(s):** [Plan 0125](../plans/done/0125-the-api-surface-a-consumer-root-per-crate-the-scale-from-the-mirror.md)
> (its last phase). Refines ADR-0057; does not supersede it.

## Context

ADR-0057 fixed the render API as three objects, `GpuWorld`, `Frame` and `Presenter`, "fed by
the consumer's own `wgpu::Device` and `wgpu::Queue`". It did not say how they are fed, and the
code grew both ways at once. `Frame` keeps a `wgpu::Device` from `Frame::new`
(`crates/svet-render/src/frame/mod.rs`), and `GpuWorld` keeps a device from `GpuWorld::new` and
the queue of its last `sync` (`gpu_world/mod.rs`). Yet about 111 `device: &wgpu::Device`
parameters run through `frame/`, `gpu_world/` and `bake/` (a grep on `ff2aafff`), and the
compiled example passes `(device, queue)` to `apply_settings`, `bake_until`, `encode` and
`read_rgba8`, while `set_sky` takes neither (`docs/reviews/2026-12-03-api-surface-review.md`,
R6).

A caller can therefore pass a different device to an object than the one its buffers were made
on. `wgpu` 30 catches that at validation, as a panic deep in a pass, not at the call. The
parameter carries no information the object lacks: `wgpu::Device` and `wgpu::Queue` are
reference-counted handles, so holding a clone costs a pointer.

Explicit passing is `wgpu`'s own idiom, and it is what a renderer that is handed a device per
call (a plugin inside another engine's frame) would want. No consumer has asked for that; the
first consumer owns one device for the process.

## Decision

`GpuWorld`, `Frame` and `Presenter` take the device and, where they write to the GPU, the queue
at construction, keep clones, and no method of theirs takes either again:
`GpuWorld::new(device, queue, extent)`, `Frame::new(device, queue, width, height)`,
`Presenter::new(device, format)`. The other objects `svet-render` hands a consumer to keep
(`HudOverlay`, the loading screen, `EntityMirror`, the light store's handles) follow the same
rule. `encode` methods keep their `&mut wgpu::CommandEncoder`, because the caller batches
passes and owns the submit (ADR-0057's reason against a facade). Free functions that act on
any texture or adapter (`headless_device`, `debug::read_rgba8`, `limits_for`) keep explicit
arguments, since they hold nothing.

## Consequences

### Positive
- The example and the guide lose a `(device, queue)` pair on most calls, and an object can no
  longer be handed a device it was not built on.
- `GpuWorld`'s `Option<wgpu::Queue>` (set by the last `sync`) goes; the field pass's writes
  read the queue it was built with.
- The rule is one sentence a consumer can apply to any type in the crate.

### Negative
- Every call site in `crates/svet-render`, its tests and examples, `svet-app`'s example and
  `apps/` changes, so Plan 0125 puts it last and the signatures break once.
- An object is bound to one device for life. A consumer that recreates its device (a lost
  device, an adapter switch) rebuilds the objects; today it would have to do so anyway, since
  their buffers die with the device.
- A renderer embedded in a host that hands out a device per frame would have to wrap ours.
  No consumer does.

## Alternatives considered

### Alternative A: explicit passing everywhere (wgpu's idiom)
Drop the held device from `Frame` and `GpuWorld` and pass both to every call. Consistent and
familiar to `wgpu` users, but it re-adds a parameter to calls that cannot use any device but
one, and keeps the mismatch a runtime panic. Rejected: the objects already own buffers bound
to one device, so the parameter is redundancy, not flexibility.

### Alternative B: leave the mix as it is, documented
Cheapest. Rejected: the mix is what R6 found, and a rule a consumer must look up per method is
the drift ADR-0057 meant to stop.

### Alternative C: a context object (`Gpu { device, queue }`) passed to every call
One argument instead of two. Rejected: it shortens the redundancy without removing it, and adds
a type the consumer must build beside the `wgpu` pair it already has.

## Outcome

Plan 0125's close, 2026-12-03 (readings in `docs/plans/logs/0125.md`, Phase 11). The decision
holds as written for the types it names. `GpuWorld`, `Frame`, `Presenter`, `HudOverlay`, the
loading screen, `EntityMirror` and the light store's handles keep the device and queue they were
built with; 44 public methods and 8 `test_support` trait methods dropped the pair, and
`GpuWorld`'s `Option<wgpu::Queue>` is gone. `crates/svet-render/tests/surface.rs` holds it: no
`pub fn` with a receiver on those eight types names `wgpu::Device` or `wgpu::Queue`. Every
golden and pinned hash held.

What the close found beside it:

- The compiled example still names the pair where it creates an encoder and submits, as the
  decision intends: the caller owns both.
- `PassTimer`, a root type built with the pair, still takes a device in its reads; so do two
  readings beside a holder (`debug::encoded_voxel_size`, `test_support::sync_now`). They follow
  the rule when their area is next open (the backlog's "Plan 0125's leftovers"); the rule
  is unchanged.
