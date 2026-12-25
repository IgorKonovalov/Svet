//! The entity pool's recovery: what a game's entities need of an entity pool
//! ([`ModelPool`], the frame's [`MirrorPool`]), what the recovery needs of the game's own
//! entities ([`ModelSet`]), and the free, retry and reset path of a full or fragmented pool
//! ([`sync_models`], [`upload_or_free_stale`]).

use svet_entity::Model;
use svet_render::{EntityMirror, EntityUploadError, ModelHandle};
use svet_world::MaterialTable;

/// What the recovery needs of an entity pool: the frame's mirror ([`MirrorPool`]), or a game's
/// own pool.
pub trait ModelPool {
    /// Uploads `model`'s volumes with `table`'s rows.
    ///
    /// # Errors
    /// The pool's refusal, `EntityUploadError::PoolFull` when no hole holds the model.
    fn upload(
        &mut self,
        model: &Model,
        table: &MaterialTable,
    ) -> Result<ModelHandle, EntityUploadError>;
    /// Frees `handle`'s model; a handle the pool does not know is ignored.
    fn free(&mut self, handle: ModelHandle);
    /// Frees every model.
    fn clear(&mut self);
    /// The bytes in use.
    fn used_bytes(&self) -> u64;
    /// The pool's size in bytes.
    fn total_bytes(&self) -> u64;
}

/// The frame's entity mirror as a [`ModelPool`].
pub struct MirrorPool<'a> {
    /// The frame's entity mirror (`Frame::entity_mirror_mut`).
    pub mirror: &'a mut EntityMirror,
}

impl<'a> MirrorPool<'a> {
    /// Wraps `mirror` as a [`ModelPool`].
    pub fn new(mirror: &'a mut EntityMirror) -> Self {
        Self { mirror }
    }
}

impl ModelPool for MirrorPool<'_> {
    fn upload(
        &mut self,
        model: &Model,
        table: &MaterialTable,
    ) -> Result<ModelHandle, EntityUploadError> {
        self.mirror.upload_model(model, table)
    }

    fn free(&mut self, handle: ModelHandle) {
        let _ = self.mirror.free_model(handle);
    }

    fn clear(&mut self) {
        self.mirror.clear();
    }

    fn used_bytes(&self) -> u64 {
        self.mirror.pool_used_bytes()
    }

    fn total_bytes(&self) -> u64 {
        self.mirror.pool_total_bytes()
    }
}

/// What the recovery needs of a game's entities: the models they need uploaded, the replaced
/// models they still hold, and their handles forgotten when the pool is cleared.
pub trait ModelSet {
    /// Whose model a refusal was: the game's key for an entity kind.
    type Owner;

    /// Uploads every model the set needs and the pool does not hold (through
    /// [`upload_or_free_stale`] for the free-and-retry path), then frees each replaced model
    /// whose successor is in.
    ///
    /// # Errors
    /// The first refusal, with whose model it was.
    fn upload_needed(
        &mut self,
        pool: &mut impl ModelPool,
        table: &MaterialTable,
    ) -> Result<(), (Self::Owner, EntityUploadError)>;

    /// Frees one replaced model, when one is held: room a refused upload may retry into.
    /// Whether one was freed.
    fn free_a_stale(&mut self, pool: &mut impl ModelPool) -> bool;

    /// Forgets every handle, held and replaced: the pool was cleared.
    fn forget_handles(&mut self);
}

/// Whether `e` is a refusal a cleared pool may not repeat: the free bytes hold the model, no
/// hole does.
pub fn fragmented(e: &EntityUploadError) -> bool {
    matches!(*e, EntityUploadError::PoolFull { needed, free, largest }
        if largest < needed && needed <= free)
}

/// Uploads `model` into `pool`; on `PoolFull` frees one of `set`'s replaced models, when one is
/// held, and tries once more.
///
/// # Errors
/// The pool's refusal of the last try.
pub fn upload_or_free_stale<S: ModelSet>(
    set: &mut S,
    pool: &mut impl ModelPool,
    model: &Model,
    table: &MaterialTable,
) -> Result<ModelHandle, EntityUploadError> {
    match pool.upload(model, table) {
        Err(EntityUploadError::PoolFull { .. }) if set.free_a_stale(pool) => {
            pool.upload(model, table)
        }
        r => r,
    }
}

/// What [`sync_models`] did: whether it cleared the pool and uploaded again, the refusal that
/// stood after that, and the pool's bytes in use and size.
#[derive(Debug)]
pub struct Synced<O> {
    /// The pool was fragmented: cleared and every needed model uploaded again.
    pub reset: bool,
    /// The refusal that stood, with whose model it was; the game decides what that removes.
    pub refused: Option<(O, EntityUploadError)>,
    /// The pool's bytes in use after the sync.
    pub used_bytes: u64,
    /// The pool's size in bytes.
    pub total_bytes: u64,
}

/// The models `set` needs, in `pool`: [`ModelSet::upload_needed`]; a refusal that stands with
/// the free bytes enough and no hole large enough ([`fragmented`]) clears the pool, forgets the
/// set's handles and uploads every needed model again.
pub fn sync_models<S: ModelSet>(
    set: &mut S,
    pool: &mut impl ModelPool,
    table: &MaterialTable,
) -> Synced<S::Owner> {
    let mut reset = false;
    let mut r = set.upload_needed(pool, table);
    if let Err((_, e)) = &r
        && fragmented(e)
    {
        pool.clear();
        set.forget_handles();
        reset = true;
        r = set.upload_needed(pool, table);
    }
    Synced {
        reset,
        refused: r.err(),
        used_bytes: pool.used_bytes(),
        total_bytes: pool.total_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAGMENTED: EntityUploadError = EntityUploadError::PoolFull {
        needed: 100,
        free: 300,
        largest: 50,
    };
    const FULL: EntityUploadError = EntityUploadError::PoolFull {
        needed: 100,
        free: 60,
        largest: 50,
    };

    /// A pool that refuses every upload with `refusal`, counting its calls.
    struct Refusing {
        refusal: EntityUploadError,
        uploads: u32,
        cleared: u32,
    }

    impl ModelPool for Refusing {
        fn upload(
            &mut self,
            _: &Model,
            _: &MaterialTable,
        ) -> Result<ModelHandle, EntityUploadError> {
            self.uploads += 1;
            Err(self.refusal)
        }
        fn free(&mut self, _: ModelHandle) {}
        fn clear(&mut self) {
            self.cleared += 1;
        }
        fn used_bytes(&self) -> u64 {
            7
        }
        fn total_bytes(&self) -> u64 {
            9
        }
    }

    /// A set whose passes answer from `script` in turn, with `stale` replaced models to free.
    struct Scripted {
        script: Vec<Result<(), EntityUploadError>>,
        passes: usize,
        stale: u32,
        forgotten: u32,
    }

    impl ModelSet for Scripted {
        type Owner = &'static str;
        fn upload_needed(
            &mut self,
            _: &mut impl ModelPool,
            _: &MaterialTable,
        ) -> Result<(), (&'static str, EntityUploadError)> {
            self.passes += 1;
            self.script[self.passes - 1].map_err(|e| ("spider", e))
        }
        fn free_a_stale(&mut self, _: &mut impl ModelPool) -> bool {
            let held = self.stale > 0;
            self.stale = self.stale.saturating_sub(1);
            held
        }
        fn forget_handles(&mut self) {
            self.forgotten += 1;
        }
    }

    fn pool(refusal: EntityUploadError) -> Refusing {
        Refusing {
            refusal,
            uploads: 0,
            cleared: 0,
        }
    }

    fn set(script: Vec<Result<(), EntityUploadError>>, stale: u32) -> Scripted {
        Scripted {
            script,
            passes: 0,
            stale,
            forgotten: 0,
        }
    }

    /// Only a fragmented pool (free bytes enough, no hole) is cleared and refilled.
    #[test]
    fn a_fragmented_refusal_is_one_a_reset_answers() {
        assert!(fragmented(&FRAGMENTED));
        assert!(!fragmented(&FULL));
        assert!(!fragmented(&EntityUploadError::PoolFull {
            needed: 100,
            free: 300,
            largest: 100
        }));
    }

    /// A pass with no refusal clears nothing; a fragmented refusal clears the pool, forgets the
    /// handles and passes again, whose result stands; a refusal of a full pool stands with no
    /// reset.
    #[test]
    fn a_fragmented_pool_is_cleared_and_filled_again() {
        let table = MaterialTable::new();
        let (mut p, mut s) = (pool(FULL), set(vec![Ok(())], 0));
        let r = sync_models(&mut s, &mut p, &table);
        assert!(!r.reset && r.refused.is_none());
        assert_eq!((r.used_bytes, r.total_bytes), (7, 9));
        assert_eq!((p.cleared, s.passes, s.forgotten), (0, 1, 0));

        let (mut p, mut s) = (pool(FULL), set(vec![Err(FRAGMENTED), Ok(())], 0));
        let r = sync_models(&mut s, &mut p, &table);
        assert!(r.reset && r.refused.is_none());
        assert_eq!((p.cleared, s.passes, s.forgotten), (1, 2, 1));

        let (mut p, mut s) = (pool(FULL), set(vec![Err(FRAGMENTED), Err(FRAGMENTED)], 0));
        let r = sync_models(&mut s, &mut p, &table);
        assert!(r.reset);
        assert_eq!(r.refused, Some(("spider", FRAGMENTED)));
        assert_eq!((p.cleared, s.passes), (1, 2), "one reset a sync");

        let (mut p, mut s) = (pool(FULL), set(vec![Err(FULL)], 0));
        let r = sync_models(&mut s, &mut p, &table);
        assert!(!r.reset);
        assert_eq!(r.refused, Some(("spider", FULL)));
        assert_eq!(p.cleared, 0);
    }

    /// A refused upload frees one replaced model and tries once more; with none held it tries
    /// once; another refusal than `PoolFull` frees nothing.
    #[test]
    fn a_refused_upload_frees_a_stale_model_and_retries_once() {
        let table = MaterialTable::new();
        let cube = std::sync::Arc::new(svet_world::Prefab::new([2; 3], vec![1; 8], None));
        let part = svet_entity::Part {
            volume: cube,
            parent: None,
            pivot: [256; 3],
            detail: 1,
            coarse: 1,
        };
        let model = Model::new(vec![part]).expect("a valid model");
        let (mut p, mut s) = (pool(FULL), set(Vec::new(), 2));
        assert_eq!(
            upload_or_free_stale(&mut s, &mut p, &model, &table),
            Err(FULL)
        );
        assert_eq!((p.uploads, s.stale), (2, 1));
        let (mut p, mut s) = (pool(FULL), set(Vec::new(), 0));
        assert_eq!(
            upload_or_free_stale(&mut s, &mut p, &model, &table),
            Err(FULL)
        );
        assert_eq!(p.uploads, 1);
    }
}
