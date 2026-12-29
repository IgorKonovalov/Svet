//! Every name the profiler shows, in one table (ADR-0099): the scopes of the engine and the
//! fly-through, the GPU lanes' spans and the counters. Each name reads without its parent
//! (`mirror sync: place lights`, not `light_place` under `sync`), belongs to one [`Group`] and
//! carries one line saying what it times or counts. A scope or counter missing from the table
//! fails a test; no two rows share a name. A scope timed at two sites (one stage reached from
//! two code paths) is one name and one row.
//!
//! wgpu's own scopes are not here: they light up with the collector, carry wgpu's names, and
//! fold into the engine scope that called them ([`super::Dump::engine_view`]).

/// What a row names, for the views that group them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// The frame loop on the main thread, and the fly-through's work around it.
    Frame,
    /// The mirror's sync: the world's chunks into the GPU's buffers.
    WorldSync,
    /// The live light queue's step: choosing, submitting and reading back the light bake.
    LightQueue,
    /// The bake thread's loop and the bake's GPU submits.
    Bake,
    /// Chunk streaming and generation.
    Stream,
    /// A GPU pass, placed on the `gpu` or `gpu bake` lane.
    Gpu,
}

impl Group {
    /// The group's name as the views write it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Frame => "frame",
            Self::WorldSync => "world sync",
            Self::LightQueue => "light queue",
            Self::Bake => "bake",
            Self::Stream => "stream",
            Self::Gpu => "gpu",
        }
    }
}

/// Whether a row is a timed scope or a counter ([`super::counters`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scope,
    Counter,
}

/// One name's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    pub name: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// One line: what the scope times or the counter counts.
    pub what: &'static str,
}

const fn scope(name: &'static str, group: Group, what: &'static str) -> Name {
    Name {
        name,
        group,
        kind: Kind::Scope,
        what,
    }
}

const fn counter(name: &'static str, group: Group, what: &'static str) -> Name {
    Name {
        name,
        group,
        kind: Kind::Counter,
        what,
    }
}

use Group::{Bake, Frame, Gpu, LightQueue, Stream, WorldSync};

/// Every name the profiler shows.
pub const NAMES: &[Name] = &[
    // The frame loop and the fly-through.
    scope(
        "frame",
        Frame,
        "one frame of the main loop, from input to the frame's submit",
    ),
    scope(
        "frame encode",
        Frame,
        "the renderer records the frame's passes into the encoder",
    ),
    scope(
        "far sun term",
        Frame,
        "the sun term's due tiles taken from the stale set, their pass recorded and stamped",
    ),
    scope(
        "far sun term: drain",
        Frame,
        "Run::place_far, at the pre-roll's end, runs the sun term's pass until no tile is due",
    ),
    scope(
        "frame submit",
        Frame,
        "the frame's command buffer handed to the GPU queue",
    ),
    scope(
        "frame readbacks",
        Frame,
        "post-submit exposure and pass-timer readbacks coalesced behind one device.poll",
    ),
    scope(
        "present encode",
        Frame,
        "the presenter pass that draws the frame onto the window's surface",
    ),
    scope(
        "thumb encode",
        Frame,
        "320x180 profiler timeline thumbnail downsample and staging copy (active only while capturing)",
    ),
    scope(
        "thumb drain",
        Frame,
        "non-blocking collection of mapped 320x180 profiler thumbnails into the RAM ring",
    ),
    scope(
        "fixed tick",
        Frame,
        "the fly-through's tick: the server's tick and the benches it completes",
    ),
    scope(
        "net: server tick",
        Frame,
        "the server's tick: the logic's ops applied to the world",
    ),
    scope(
        "audio feed",
        Frame,
        "the listener and the sources handed to the audio mixer",
    ),
    scope(
        "inspector serve",
        Frame,
        "the inspector's client lines answered and its watched streams sent (--inspect)",
    ),
    scope(
        "walkers: step",
        Frame,
        "the walking entities' brains choose this frame's moves",
    ),
    scope(
        "beacons: step",
        Frame,
        "the beacon veins' list lights: their peaks scanned again on a new chunk or a dug peak",
    ),
    scope(
        "walkers: move",
        Frame,
        "the walking entities' movers sweep them through the world",
    ),
    scope(
        "entities: feed",
        Frame,
        "the entities' poses and eye lights handed to the renderer",
    ),
    scope(
        "entity icons: render",
        Frame,
        "one entity's menu icon drawn on the icon thread",
    ),
    scope(
        "loading: build renderer",
        Frame,
        "the renderer's pipelines and buffers built while loading",
    ),
    // Streaming.
    scope(
        "stream: request chunks",
        Stream,
        "the streamer asks for the chunks around the camera",
    ),
    scope(
        "stream: take arrivals",
        Stream,
        "the streamer collects the chunks its workers finished",
    ),
    scope(
        "stream: generate chunks",
        Stream,
        "a start-up generation thread builds the world's chunks",
    ),
    scope(
        "stream: mesh clip chunk",
        Stream,
        "a stream worker meshes a generated clip chunk's faces for the far field",
    ),
    scope(
        "stream: prepare chunk",
        Stream,
        "a stream worker lists a loaded chunk's face masks and its held image",
    ),
    scope(
        "source: hills chunk",
        Stream,
        "the outdoor hills generate one full chunk: terrain, caverns and region ground",
    ),
    scope(
        "hills: column heights",
        Stream,
        "the outdoor hills read the surface height of a full chunk's 4 096 columns",
    ),
    scope(
        "hills: sky bricks",
        Stream,
        "the outdoor hills build the bricks of a chunk whose lowest voxel is over every column",
    ),
    scope(
        "hills: deep bricks",
        Stream,
        "the outdoor hills build the bricks of a chunk under every column's cave line",
    ),
    scope(
        "hills: surface bricks",
        Stream,
        "the outdoor hills build the bricks of a chunk the surface or the soil crosses",
    ),
    scope(
        "source: hills clip chunk",
        Stream,
        "the outdoor hills generate one clip chunk by their coarse path",
    ),
    scope(
        "source: planted chunk",
        Stream,
        "the forest generates one full chunk: the hills', then its plants stamped, draped and footed",
    ),
    scope(
        "source: planted clip chunk",
        Stream,
        "the forest generates one clip chunk: the hills' coarse path, then the far copies",
    ),
    // The mirror's sync.
    scope(
        "mirror sync",
        WorldSync,
        "the world's changed chunks uploaded into the GPU mirror",
    ),
    scope(
        "mirror sync: select chunks",
        WorldSync,
        "the chunks to upload this sync chosen, nearest the focus first",
    ),
    scope(
        "mirror sync: pull changes",
        WorldSync,
        "the world's change feed read through the mirror's cursor, and its sliced passes",
    ),
    scope(
        "mirror sync: pull",
        WorldSync,
        "the change feed's entries pulled through the mirror's cursor and queued or dropped",
    ),
    scope(
        "mirror sync: enter",
        WorldSync,
        "a slice of a window move's entering chunks looked up in the world",
    ),
    scope(
        "mirror sync: held check",
        WorldSync,
        "a slice of the held chunks checked against the world after lost removals",
    ),
    scope(
        "mirror sync: size chunks",
        WorldSync,
        "a chosen chunk's bricks counted, to reserve its slots",
    ),
    scope(
        "mirror sync: allocate slots",
        WorldSync,
        "slots in the brick pool reserved and the chunks' bricks staged",
    ),
    scope(
        "mirror sync: pack bands",
        WorldSync,
        "the field band's packed bricks rewritten around the camera",
    ),
    scope(
        "mirror sync: far field",
        WorldSync,
        "the far field's level windows moved, clip chunks uploaded and their quads written",
    ),
    scope(
        "mirror sync: far scroll",
        WorldSync,
        "the far field's level windows moved to the focus and the entering clip chunks queued",
    ),
    scope(
        "mirror sync: far free entries",
        WorldSync,
        "the clip chunks queued since the last sync placed: a uniform one that draws nothing \
         has its table entry written, outside the sync's budgets, the others are keyed",
    ),
    scope(
        "mirror sync: far upload",
        WorldSync,
        "the queued clip chunks uploaded, the coarsest level first, under the sync's byte and \
         time budgets",
    ),
    scope(
        "mirror sync: far upload: order",
        WorldSync,
        "the queued clip chunks keyed and ordered again after the focus chunk or the switch moved",
    ),
    scope(
        "mirror sync: far upload: writes",
        WorldSync,
        "one queued clip chunk uploaded: its entry, record, quads and column sheet",
    ),
    scope(
        "mirror sync: far flush",
        WorldSync,
        "the far field's changed level table entries and column tiles written",
    ),
    scope(
        "mirror sync: far table",
        WorldSync,
        "the far field's changed level table entries written, in runs",
    ),
    scope(
        "mirror sync: far columns",
        WorldSync,
        "the far field's changed column tiles merged and written with their sun terms, under the \
         sync's time budget",
    ),
    scope(
        "mirror sync: belt copies",
        WorldSync,
        "staged bricks, records and tables copied through the staging belt",
    ),
    scope(
        "mirror sync: place lights",
        WorldSync,
        "emitter samples placed into the light buffer, evicting the farthest",
    ),
    scope(
        "mirror sync: note lit bricks",
        WorldSync,
        "the bricks whose emitters a write changed noted for the light",
    ),
    scope(
        "mirror sync: wanted lights",
        WorldSync,
        "the chunks inside the light radius that want a range, collected and sorted by distance",
    ),
    scope(
        "mirror sync: write lights",
        WorldSync,
        "the wanted chunks' samples written into ranges, nearest first, to the sync's budget",
    ),
    scope(
        "mirror sync: release light range",
        WorldSync,
        "a written chunk's old range of the light buffer freed and zeroed",
    ),
    scope(
        "mirror sync: place light range",
        WorldSync,
        "a written chunk's first fit in the light buffer, the farther ranges it evicts zeroed",
    ),
    scope(
        "mirror sync: gather lights",
        WorldSync,
        "a placed chunk's samples collected, their power summed, thinned and staged",
    ),
    scope(
        "mirror sync: wait for chunk lock",
        WorldSync,
        "the sync waiting to take a chunk's lock that a worker or the bake may hold",
    ),
    scope(
        "mirror sync: write record",
        WorldSync,
        "one chunk's record written: its bricks' slots, entries, lights and table entry",
    ),
    scope(
        "mirror sync: take image",
        WorldSync,
        "a chunk's slot image from the stream's workers checked and taken for its upload",
    ),
    scope(
        "mirror sync: fit chunk",
        WorldSync,
        "the allocator's check that one chunk's slots fit before any of it is written",
    ),
    scope(
        "mirror sync: drop image",
        WorldSync,
        "a written chunk's slot image let go, its words freed",
    ),
    scope(
        "mirror sync: note columns",
        WorldSync,
        "a written chunk's opaque columns noted for the column map",
    ),
    scope(
        "mirror sync: upload set",
        WorldSync,
        "which of a record's bricks the upload writes: every one, or the dirty and their band",
    ),
    scope(
        "mirror sync: write bricks",
        WorldSync,
        "a record's brick loop: each written brick's slot taken, packed and staged",
    ),
    scope(
        "mirror sync: record entries",
        WorldSync,
        "a written record's bits, change note, staged entries and table entry",
    ),
    scope(
        "mirror sync: pack slot",
        WorldSync,
        "one brick's slot words packed on the render thread",
    ),
    scope(
        "mirror sync: stage slot",
        WorldSync,
        "one slot's words appended to its bin's staged run, the run written when it breaks",
    ),
    scope(
        "staging belt: write",
        WorldSync,
        "one copy written into the staging belt's mapped memory",
    ),
    scope(
        "staging belt: finish",
        WorldSync,
        "the belt's chunks closed for the frame's submit",
    ),
    // The live light queue's step.
    scope(
        "light queue: step",
        LightQueue,
        "the live light queue's step on the main thread, from message to apply",
    ),
    scope(
        "light queue: setup",
        LightQueue,
        "the frame's message, landed blocks and light notes taken in",
    ),
    scope(
        "light queue: hold lights",
        LightQueue,
        "the light buffer's held radius set from the window's reach",
    ),
    scope(
        "light queue: bake params",
        LightQueue,
        "the bake's parameters built for the frame",
    ),
    scope(
        "light queue: world bind",
        LightQueue,
        "the bake's world bind group, made again only when a buffer changed",
    ),
    scope(
        "light queue: light notes",
        LightQueue,
        "the mirror's chunk and light changes read into the bake's notes",
    ),
    scope(
        "light queue: light part",
        LightQueue,
        "the light change list's chunks read into the notes, or every chunk with lights",
    ),
    scope(
        "light queue: whole notes",
        LightQueue,
        "every mirrored or pending chunk and every window column read, the list untracked",
    ),
    scope(
        "light queue: chunk notes",
        LightQueue,
        "the change list's chunks read once each, with the window columns they touch",
    ),
    scope(
        "light queue: column notes",
        LightQueue,
        "the lowest top read over each touched column's footprint",
    ),
    scope(
        "light queue: frame message",
        LightQueue,
        "the sky, key, settings, arrivals and landed lists put in the frame's message",
    ),
    scope(
        "light queue: take steps",
        LightQueue,
        "the bake thread's finished steps taken (and an edit's wait for its step)",
    ),
    scope(
        "light queue: issue steps",
        LightQueue,
        "the taken steps' lists kept and their GPU calls replayed up to a submit",
    ),
    scope(
        "light queue: send message",
        LightQueue,
        "the read-backs mapped and the frame's message sent to the bake thread",
    ),
    scope(
        "light queue: frame so far",
        LightQueue,
        "the frame's commands so far finished and submitted ahead of the step",
    ),
    scope(
        "light queue: follow window",
        LightQueue,
        "the store's window moved with the eye and its tiers set",
    ),
    scope(
        "light queue: mirror changes",
        LightQueue,
        "the mirror's chunk changes since the last step read",
    ),
    scope(
        "light queue: forget unheld",
        LightQueue,
        "the light of chunks the mirror no longer holds forgotten",
    ),
    scope(
        "light queue: relist zeroed",
        LightQueue,
        "the blocks of chunks whose lights went to zero listed again",
    ),
    scope(
        "light queue: prune sealed",
        LightQueue,
        "the sealed verdicts of chunks no longer mirrored pruned, past the map's threshold",
    ),
    scope(
        "light queue: forget sets",
        LightQueue,
        "the queue's sets kept to the held chunks, by key or by entry",
    ),
    scope(
        "light queue: drop reach",
        LightQueue,
        "the reach of a forgotten chunk's neighbours dropped",
    ),
    scope(
        "light queue: catch up edits",
        LightQueue,
        "the blocks an edit or a landing touched queued again",
    ),
    scope(
        "light queue: edit boxes",
        LightQueue,
        "a dig's box of blocks re-baked as one list",
    ),
    scope(
        "light queue: withdraw passed",
        LightQueue,
        "jobs the camera has passed withdrawn for nearer ones",
    ),
    scope(
        "light queue: open digs",
        LightQueue,
        "the jobs of a dig's rings opened ahead of the rest",
    ),
    scope(
        "light queue: open jobs",
        LightQueue,
        "candidates checked and opened as jobs, up to two slices of samples",
    ),
    scope(
        "light queue: list faces",
        LightQueue,
        "a ready candidate's faces listed for the bake",
    ),
    scope(
        "light queue: score candidates",
        LightQueue,
        "the waiting chunks scored by distance, view and class",
    ),
    scope(
        "light queue: census",
        LightQueue,
        "the candidates counted by view and reach, when due",
    ),
    scope(
        "light queue: census pool",
        LightQueue,
        "the entered set kept to held chunks and each pool candidate scored",
    ),
    scope(
        "light queue: view census",
        LightQueue,
        "the view's waiting chunks counted over the candidates and jobs",
    ),
    scope(
        "light queue: view classify",
        LightQueue,
        "the census's candidates classed by the view, counted and their entries noted",
    ),
    scope(
        "light queue: reach bound",
        LightQueue,
        "the in-view candidates whose light reach crosses the full radius counted",
    ),
    scope(
        "light queue: need samples",
        LightQueue,
        "the samples each waiting candidate and job still needs",
    ),
    scope(
        "light queue: in view count",
        LightQueue,
        "the waiting chunks in view counted by band and class",
    ),
    scope(
        "light queue: view medians",
        LightQueue,
        "the in-view candidates' median distances",
    ),
    scope(
        "light queue: refresh waiting",
        LightQueue,
        "the drain's set read again over the pool",
    ),
    scope(
        "light queue: view reach census",
        LightQueue,
        "a sample of the view's candidates beyond the shell checked for reach",
    ),
    scope(
        "light queue: sort candidates",
        LightQueue,
        "the scored candidates sorted into the opening's order",
    ),
    scope(
        "light queue: refresh tables",
        LightQueue,
        "the open jobs' tables and the bake's parameters rewritten",
    ),
    scope(
        "light queue: poll submits",
        LightQueue,
        "the bake submits finished on the GPU found",
    ),
    scope(
        "light queue: collect samples",
        LightQueue,
        "a finished submit's samples read back from the GPU",
    ),
    scope(
        "light queue: place",
        LightQueue,
        "the samples read back placed into their blocks",
    ),
    scope(
        "light queue: submit",
        LightQueue,
        "the next bake submit planned and sent within the sample cap",
    ),
    scope(
        "light queue: close",
        LightQueue,
        "the step's counts and the landings released to the view",
    ),
    scope(
        "light queue: summaries",
        LightQueue,
        "the blocks' light summaries and their parents rewritten",
    ),
    scope(
        "light queue: apply lists",
        LightQueue,
        "the step's write lists applied to the GPU's light pool",
    ),
    // The bake thread.
    scope(
        "bake thread: step",
        Bake,
        "the light queue's step on the bake thread",
    ),
    scope(
        "bake thread: books",
        Bake,
        "the queue's books snapshotted for the main thread's views",
    ),
    scope(
        "bake thread: books busy",
        Bake,
        "the chunks in a job, dig, reach or due, and those only catching up, gathered",
    ),
    scope(
        "bake thread: books lesser",
        Bake,
        "the blocks below their tier's count found",
    ),
    scope(
        "bake thread: books blocks",
        Bake,
        "the store's blocks map copied whole",
    ),
    scope(
        "bake thread: books sets",
        Bake,
        "the faceless, sealed and blocked chunks copied",
    ),
    scope(
        "bake: GPU submit",
        Bake,
        "one bake dispatch handed to the GPU queue",
    ),
    scope(
        "bake: wait on GPU",
        Bake,
        "the bake waits for its oldest submit to finish on the GPU",
    ),
    // The GPU lanes ([`super::gpu`]): each the frame timer's pass, placed from the frame's submit.
    scope(
        "gpu:sky transmittance",
        Gpu,
        "the sky's transmittance table",
    ),
    scope(
        "gpu:sky multiscatter",
        Gpu,
        "the sky's multiple-scattering table",
    ),
    scope("gpu:sky view", Gpu, "the sky's view table toward the sun"),
    scope(
        "gpu:cloud sky",
        Gpu,
        "192x64 upper-hemisphere cloud and cirrus LUT for E_sky and water reflections",
    ),
    scope(
        "gpu:sky irradiance",
        Gpu,
        "the sky's irradiance on the ground",
    ),
    scope(
        "gpu:sky aerial",
        Gpu,
        "the aerial perspective's volume over the view",
    ),
    scope(
        "gpu:far skirt",
        Gpu,
        "Tier 2 toroidal 2.5D heightfield far skirt from far_limit to 20 km",
    ),
    scope(
        "gpu:froxel depth",
        Gpu,
        "froxel XY depth bounds from current and previous hit buffers",
    ),
    scope(
        "gpu:froxel scatter",
        Gpu,
        "3D froxel participating-media density and shadowed scattering",
    ),
    scope(
        "gpu:froxel integrate",
        Gpu,
        "3D froxel Beer-Lambert front-to-back slice integration",
    ),
    scope(
        "gpu:cloud bsm",
        Gpu,
        "512 x 512 world-snapped Beer Shadow Map for altitude-aware cloud shadows and shafts",
    ),
    scope(
        "gpu:cloud march",
        Gpu,
        "quarter-res 2x2 amortised volumetric cumulus shell raymarch",
    ),
    scope(
        "gpu:cloud reconstruct",
        Gpu,
        "quarter-res temporal reconstruction of amortised cumulus frames",
    ),
    scope(
        "gpu:far raster",
        Gpu,
        "the far field's clip levels rasterised for the hit pass",
    ),
    scope(
        "gpu:fall map",
        Gpu,
        "0.2 m dirty-tile weather FallMap slanted trace and 17x17 morphological closing",
    ),
    scope(
        "gpu:subvoxel fill",
        Gpu,
        "toroidal sub-voxel vegetation ring clear and lazy GPU fill (ADR-0129)",
    ),
    scope(
        "gpu:water wave",
        Gpu,
        "the toroidal 2D shallow-water heightfield and bathymetry cache stepped",
    ),
    scope(
        "gpu:hit",
        Gpu,
        "the primary rays marched through the world to their hits",
    ),
    scope("gpu:light", Gpu, "direct light and shadow rays at the hits"),
    scope("gpu:temporal", Gpu, "the light accumulated over frames"),
    scope("gpu:atrous", Gpu, "the a-trous denoise of the light"),
    scope("gpu:probes", Gpu, "the probes' light updated"),
    scope("gpu:gather", Gpu, "the probes' light gathered at the hits"),
    scope(
        "gpu:liquid",
        Gpu,
        "optical liquid Fresnel reflection, absorption and in-scatter",
    ),
    scope(
        "gpu:rubble step",
        Gpu,
        "Tier 3 GPU micro-rubble ballistic step, mirror bitmask bounce and sleep",
    ),
    scope(
        "gpu:composite",
        Gpu,
        "the frame's colour composed from albedo, light and sky",
    ),
    scope("gpu:fsr2 input", Gpu, "FSR 2: the inputs prepared"),
    scope("gpu:fsr2 spd", Gpu, "FSR 2: the luminance pyramid"),
    scope(
        "gpu:fsr2 reconstruct",
        Gpu,
        "FSR 2: the previous depth reconstructed and dilated",
    ),
    scope(
        "gpu:fsr2 depth clip",
        Gpu,
        "FSR 2: disocclusion found from depth",
    ),
    scope("gpu:fsr2 lock", Gpu, "FSR 2: thin features locked"),
    scope(
        "gpu:fsr2 accumulate",
        Gpu,
        "FSR 2: the upscaled frame accumulated",
    ),
    scope(
        "gpu:bloom threshold",
        Gpu,
        "bloom: the knee and the first halving",
    ),
    scope("gpu:bloom down", Gpu, "bloom: the further halvings"),
    scope("gpu:bloom up", Gpu, "bloom: the levels summed and added"),
    scope("gpu:fsr2 rcas", Gpu, "FSR 2: the sharpening"),
    scope("gpu:fsr2 tone", Gpu, "FSR 2: the output's tone"),
    scope(
        "gpu:rubble draw",
        Gpu,
        "post-FSR 2 depth-buffered instanced 3D micro-rubble boxes",
    ),
    scope(
        "gpu:thermal draw",
        Gpu,
        "post-FSR 2 depth-buffered instanced 5 cm voxel flames and rising ember cubes",
    ),
    scope(
        "gpu:lightning",
        Gpu,
        "post-FSR 2 depth-tested 3D forked lightning and vault arcs",
    ),
    scope(
        "gpu:precip",
        Gpu,
        "post-FSR 2 stateless rain streaks, drifting snow, ground splashes and LIQUID rings",
    ),
    scope("gpu:exposure", Gpu, "the exposure metered from the frame"),
    scope(
        "gpu:bake",
        Gpu,
        "the light bake's GPU time read back in this frame",
    ),
    // The counters ([`super::counters`]), one value a frame.
    counter(
        "stream: chunks in",
        Stream,
        "chunks the streamer delivered this frame",
    ),
    counter(
        "stream: chunks out",
        Stream,
        "chunks the streamer evicted this frame",
    ),
    counter(
        "mirror sync: chunks uploaded",
        WorldSync,
        "chunks whose record the sync wrote",
    ),
    counter(
        "mirror sync: bricks uploaded",
        WorldSync,
        "full bricks the sync wrote",
    ),
    counter(
        "mirror sync: bytes uploaded",
        WorldSync,
        "bytes the sync copied into the mirror",
    ),
    counter(
        "light queue: depth",
        LightQueue,
        "mirrored chunks waiting for their first light",
    ),
    counter("frame lights", Frame, "lights in the frame's light list"),
    counter("entities", Frame, "entities placed in the world"),
    counter(
        "allocations",
        Frame,
        "heap allocations this frame, every thread's",
    ),
    counter(
        "allocated bytes",
        Frame,
        "bytes those allocations asked for",
    ),
];

/// The row named `name`, if the table has one.
pub fn lookup(name: &str) -> Option<&'static Name> {
    NAMES.iter().find(|n| n.name == name)
}

#[cfg(test)]
mod tests {
    use super::{Kind, NAMES, lookup};
    use crate::profiler::{budget, gpu};

    #[test]
    fn no_two_rows_share_a_name_and_every_row_says_what_it_does() {
        for (i, a) in NAMES.iter().enumerate() {
            assert!(!a.what.is_empty(), "{}", a.name);
            for b in &NAMES[i + 1..] {
                assert_ne!(a.name, b.name, "two rows");
            }
        }
    }

    /// The `.rs` files under `dir`, recursively.
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// The string literal each `token` in `text` opens with (after whitespace), skipping the
    /// sites whose first argument is not a literal (a macro's `$name`, a constant).
    fn literals_after<'a>(text: &'a str, token: &str) -> Vec<&'a str> {
        let mut out = Vec::new();
        for (at, _) in text.match_indices(token) {
            let rest = text[at + token.len()..].trim_start();
            if let Some(body) = rest.strip_prefix('"') {
                out.push(&body[..body.find('"').unwrap()]);
            }
        }
        out
    }

    /// A source scan, so the gate checks the table without a GPU run: every scope literal in
    /// the fly-through's and `svet-render`'s `src/` (`profiling::scope!("..")`,
    /// `scoped!("..")`) has a scope row; every `budget_scope!(Budget::X` site names a budget
    /// whose scope has a scope row; every counter, [`crate::profiler::counters::ALL`] and each
    /// `counter("..")` literal, has a counter row.
    #[test]
    fn every_scope_budget_scope_and_counter_the_source_declares_has_a_row() {
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        sources(&app.join("src"), &mut files);
        sources(&app.join("../../crates/svet-render/src"), &mut files);
        sources(&app.join("../../crates/svet-runtime/src"), &mut files);
        let (mut scopes, mut budgets, mut counters) = (0, 0, 0);
        // This file's own table and scan name the tokens in strings.
        files.retain(|f| !f.ends_with("profiler/names.rs"));
        for f in &files {
            // Comment lines dropped: a doc comment shows the macros with placeholder names.
            let text: String = std::fs::read_to_string(f)
                .unwrap()
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .flat_map(|l| [l, "\n"])
                .collect();
            for token in ["profiling::scope!(", "scoped!("] {
                for name in literals_after(&text, token) {
                    let row = lookup(name).map(|r| r.kind);
                    assert_eq!(row, Some(Kind::Scope), "{name} ({})", f.display());
                    scopes += 1;
                }
            }
            for (at, _) in text.match_indices("budget_scope!(Budget::") {
                let rest = &text[at + "budget_scope!(Budget::".len()..];
                let variant: String = rest
                    .chars()
                    .take_while(char::is_ascii_alphanumeric)
                    .collect();
                let line = budget::LINES
                    .iter()
                    .find(|l| format!("{:?}", l.budget) == variant)
                    .unwrap_or_else(|| panic!("Budget::{variant} ({})", f.display()));
                assert_eq!(lookup(line.scope).map(|r| r.kind), Some(Kind::Scope));
                budgets += 1;
            }
            for name in literals_after(&text, "counter(") {
                assert_eq!(lookup(name).map(|r| r.kind), Some(Kind::Counter), "{name}");
                counters += 1;
            }
        }
        for name in crate::profiler::counters::ALL {
            assert_eq!(lookup(name).map(|r| r.kind), Some(Kind::Counter), "{name}");
            counters += 1;
        }
        // The scan reads the sites it means to: the engine's and the app's scope literals,
        // the frame's and the step's budget scopes, the counters' constants.
        assert!(scopes >= 60, "{scopes} scope literals");
        assert!(budgets >= 2, "{budgets} budget scopes");
        assert!(counters >= 10, "{counters} counters");
    }

    /// The names built outside a scope literal: the GPU lanes' spans and the budget scopes'.
    #[test]
    fn the_gpu_lanes_and_the_budget_scopes_have_rows() {
        for p in svet_render::FRAME_PASSES {
            let n = format!("gpu:{p}");
            assert_eq!(lookup(&n).map(|r| r.kind), Some(Kind::Scope), "{n}");
        }
        assert!(lookup(gpu::BAKE_SPAN).is_some());
        assert!(lookup(gpu::SUBMIT).is_some());
        for b in [
            budget::Budget::Frame,
            budget::Budget::Sync,
            budget::Budget::Step,
        ] {
            assert!(lookup(b.scope()).is_some(), "{}", b.scope());
        }
    }
}
