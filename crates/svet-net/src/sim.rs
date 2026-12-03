//! A simulated network: an implementation of [`Channel`] whose links delay, drop, duplicate,
//! partition and clog messages by seeded draws, on a tick the caller advances.
//!
//! One [`SimNet`] holds every link, one seeded [`SplitMix64`] and the current tick; its
//! endpoints share it behind a mutex. [`SimNet::pair`] makes two endpoints and two links, one
//! per direction, each with its own [`Faults`] (none until [`SimNet::set_faults`]).
//!
//! A send draws four numbers from the net's generator, always in this order and always all
//! four, so one message's fate never shifts another's: a delay, a drop roll, a duplicate roll
//! and the duplicate's delay. Its fate, on the link's faults at the send:
//!
//! - the base tick is the send tick plus `clog`;
//! - inside a partition (from tick `every` on, the ticks whose remainder modulo `every` is below
//!   `hold`), an `ordered` link holds the message until the partition heals (the base moves to
//!   the first tick after it) and an unordered one drops it;
//! - a drop roll below `drop_ppm` (parts per million) drops it;
//! - otherwise it is delivered at the base plus a delay in `delay.0..=delay.1`, and, when the
//!   duplicate roll is below `dup_ppm`, a second copy at the base plus the second delay;
//! - on an `ordered` link no copy is delivered before the link's previous one.
//!
//! [`SimNet::advance`] moves the tick; [`Channel::try_recv`] pops the incoming link's next copy
//! due at or before it, by delivery tick, ties by send order. Every send's fate is kept
//! ([`SimNet::fates`]) with the link's counts ([`SimNet::stats`]). No clock, no thread, no
//! float: the same seed and the same sends give the same fates on every platform.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use svet_world::hash::SplitMix64;

use crate::channel::Channel;

/// One link's faults. All integers; probabilities in parts per million.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Faults {
    /// A copy's delay in ticks, drawn in `delay.0..=delay.1`.
    pub delay: (u32, u32),
    /// The chance a message is dropped.
    pub drop_ppm: u32,
    /// The chance a delivered message is delivered twice.
    pub dup_ppm: u32,
    /// `(every, hold)`: a partition starts every `every` ticks from tick `every` on and holds
    /// `hold` ticks.
    pub partition: Option<(u32, u32)>,
    /// Ticks every message of the link is held before its delay starts.
    pub clog: u32,
    /// No copy is delivered before the link's previous one, and a partition holds instead of
    /// dropping.
    pub ordered: bool,
}

impl Faults {
    /// No fault: every message delivered once, at its send tick, in send order.
    pub const NONE: Self = Self {
        delay: (0, 0),
        drop_ppm: 0,
        dup_ppm: 0,
        partition: None,
        clog: 0,
        ordered: true,
    };

    /// Whether every message sent is delivered at least once and in send order: no drop, and
    /// the link ordered.
    pub fn lossless(&self) -> bool {
        self.drop_ppm == 0 && self.ordered
    }

    /// The first tick after the partition `tick` lies in, when it lies in one.
    fn heal(&self, tick: u64) -> Option<u64> {
        let (every, hold) = self.partition?;
        let every = u64::from(every);
        if every == 0 || tick < every {
            return None;
        }
        let into = tick % every;
        (into < u64::from(hold)).then(|| tick - into + u64::from(hold))
    }
}

impl Default for Faults {
    fn default() -> Self {
        Self::NONE
    }
}

/// What became of one send.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fate {
    /// Never delivered.
    Dropped,
    /// Delivered once, at this tick.
    Delivered(u64),
    /// Delivered twice, at these ticks (the first copy's, then the second's).
    Duplicated(u64, u64),
}

/// One link's counts since the net was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LinkStats {
    /// Messages sent into the link.
    pub sent: u64,
    /// Messages dropped (by a roll or into a partition).
    pub dropped: u64,
    /// Messages delivered twice.
    pub duplicated: u64,
    /// Copies the receiving end popped.
    pub received: u64,
}

/// A link of a [`SimNet`], one direction of one pair, in creation order from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(pub u32);

#[derive(Debug, Default)]
struct Link {
    faults: Faults,
    /// Copies in flight by (delivery tick, send order).
    queue: BTreeMap<(u64, u64), Arc<[u8]>>,
    /// The latest delivery tick given on this link, which an ordered link never goes below.
    last: u64,
    stats: LinkStats,
    fates: Vec<Fate>,
}

#[derive(Debug)]
struct Net {
    tick: u64,
    rng: SplitMix64,
    /// Copies queued so far, across links: the tie-break of equal delivery ticks.
    order: u64,
    links: Vec<Link>,
}

impl Net {
    fn link(&mut self, id: LinkId) -> &mut Link {
        &mut self.links[id.0 as usize]
    }

    fn send(&mut self, id: LinkId, bytes: Arc<[u8]>) {
        let tick = self.tick;
        let f = self.link(id).faults;
        let (lo, hi) = (i64::from(f.delay.0), i64::from(f.delay.1.max(f.delay.0)));
        let d1 = self.rng.range(lo, hi) as u64;
        let drop_roll = self.rng.next_u64() % 1_000_000;
        let dup_roll = self.rng.next_u64() % 1_000_000;
        let d2 = self.rng.range(lo, hi) as u64;
        let mut base = tick + u64::from(f.clog);
        let mut dropped = drop_roll < u64::from(f.drop_ppm);
        if let Some(heal) = f.heal(tick) {
            if f.ordered {
                base = base.max(heal);
            } else {
                dropped = true;
            }
        }
        let order = self.order;
        let link = self.link(id);
        link.stats.sent += 1;
        if dropped {
            link.stats.dropped += 1;
            link.fates.push(Fate::Dropped);
            return;
        }
        let at = |delay: u64, link: &mut Link| {
            let t = base + delay;
            let t = if f.ordered { t.max(link.last) } else { t };
            link.last = link.last.max(t);
            t
        };
        let first = at(d1, link);
        link.queue.insert((first, order), Arc::clone(&bytes));
        let fate = if dup_roll < u64::from(f.dup_ppm) {
            let second = at(d2, link);
            link.queue.insert((second, order + 1), bytes);
            link.stats.duplicated += 1;
            Fate::Duplicated(first, second)
        } else {
            Fate::Delivered(first)
        };
        link.fates.push(fate);
        self.order += 2;
    }

    fn try_recv(&mut self, id: LinkId) -> Option<Arc<[u8]>> {
        let tick = self.tick;
        let link = self.link(id);
        let entry = link.queue.first_entry().filter(|e| e.key().0 <= tick)?;
        link.stats.received += 1;
        Some(entry.remove())
    }
}

/// The simulated network: its tick, its generator and its links. Cloning shares it.
#[derive(Clone, Debug)]
pub struct SimNet(Arc<Mutex<Net>>);

impl SimNet {
    /// A net at tick 0 with no links, its draws seeded by `seed`.
    pub fn new(seed: u64) -> Self {
        Self(Arc::new(Mutex::new(Net {
            tick: 0,
            rng: SplitMix64(seed),
            order: 0,
            links: Vec::new(),
        })))
    }

    fn net(&self) -> std::sync::MutexGuard<'_, Net> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Two connected endpoints on two new links without faults: what `a` sends travels
    /// `a.outgoing()`, which is `b.incoming()`.
    pub fn pair(&self) -> (SimEndpoint, SimEndpoint) {
        let mut net = self.net();
        let n = u32::try_from(net.links.len()).expect("link count fits u32");
        net.links.push(Link::default());
        net.links.push(Link::default());
        let (ab, ba) = (LinkId(n), LinkId(n + 1));
        let end = |out, inn| SimEndpoint {
            net: Arc::clone(&self.0),
            out,
            inn,
        };
        (end(ab, ba), end(ba, ab))
    }

    /// Sets `link`'s faults for the messages sent from now on.
    pub fn set_faults(&self, link: LinkId, faults: Faults) {
        self.net().link(link).faults = faults;
    }

    /// Sets every link's faults, as [`SimNet::set_faults`].
    pub fn set_all_faults(&self, faults: Faults) {
        for l in &mut self.net().links {
            l.faults = faults;
        }
    }

    /// Moves the tick to `tick` (never back): copies due at or before it can be received.
    pub fn advance(&self, tick: u64) {
        let mut net = self.net();
        net.tick = net.tick.max(tick);
    }

    /// The current tick.
    pub fn tick(&self) -> u64 {
        self.net().tick
    }

    /// `link`'s counts.
    pub fn stats(&self, link: LinkId) -> LinkStats {
        self.net().link(link).stats
    }

    /// The fate of every message sent into `link`, in send order.
    pub fn fates(&self, link: LinkId) -> Vec<Fate> {
        self.net().link(link).fates.clone()
    }

    /// Copies in flight on every link.
    pub fn in_flight(&self) -> usize {
        self.net().links.iter().map(|l| l.queue.len()).sum()
    }
}

/// One end of a [`SimNet`] pair.
#[derive(Debug)]
pub struct SimEndpoint {
    net: Arc<Mutex<Net>>,
    out: LinkId,
    inn: LinkId,
}

impl SimEndpoint {
    /// The link this end sends into.
    pub fn outgoing(&self) -> LinkId {
        self.out
    }

    /// The link this end receives from.
    pub fn incoming(&self) -> LinkId {
        self.inn
    }

    fn net(&self) -> std::sync::MutexGuard<'_, Net> {
        self.net.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Channel for SimEndpoint {
    fn send(&self, bytes: Arc<[u8]>) {
        self.net().send(self.out, bytes);
    }

    fn try_recv(&self) -> Option<Arc<[u8]>> {
        self.net().try_recv(self.inn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(b: u8) -> Arc<[u8]> {
        Arc::from([b])
    }

    #[test]
    fn without_faults_a_pair_is_a_mem_channel_at_the_send_tick() {
        let net = SimNet::new(1);
        let (a, b) = net.pair();
        a.send(m(1));
        a.send(m(2));
        b.send(m(9));
        assert_eq!(b.try_recv(), Some(m(1)));
        assert_eq!(b.try_recv(), Some(m(2)));
        assert_eq!(b.try_recv(), None);
        assert_eq!(a.try_recv(), Some(m(9)));
        assert_eq!(net.stats(a.outgoing()).received, 2);
    }

    #[test]
    fn a_delayed_copy_waits_for_its_tick() {
        let net = SimNet::new(1);
        let (a, b) = net.pair();
        net.set_faults(
            a.outgoing(),
            Faults {
                delay: (3, 3),
                ..Faults::NONE
            },
        );
        a.send(m(1));
        net.advance(2);
        assert_eq!(b.try_recv(), None);
        net.advance(3);
        assert_eq!(b.try_recv(), Some(m(1)));
        assert_eq!(net.fates(a.outgoing()), [Fate::Delivered(3)]);
    }

    #[test]
    fn an_ordered_partition_holds_and_an_unordered_one_drops() {
        let faults = Faults {
            partition: Some((16, 4)),
            ..Faults::NONE
        };
        let net = SimNet::new(1);
        let (a, _b) = net.pair();
        let (c, _d) = net.pair();
        net.set_faults(a.outgoing(), faults);
        net.set_faults(
            c.outgoing(),
            Faults {
                ordered: false,
                ..faults
            },
        );
        for t in [15, 16, 19, 20, 32] {
            net.advance(t);
            a.send(m(0));
            c.send(m(0));
        }
        use Fate::*;
        assert_eq!(
            net.fates(a.outgoing()),
            [
                Delivered(15),
                Delivered(20),
                Delivered(20),
                Delivered(20),
                Delivered(36)
            ]
        );
        assert_eq!(
            net.fates(c.outgoing()),
            [Delivered(15), Dropped, Dropped, Delivered(20), Dropped]
        );
    }
}
