//! Remembers what was worked out before, so that a movement only costs as much as what it
//! moves.
//!
//! Everything here goes by the exact numbers that went in. So it makes no difference to any
//! result whether it was remembered.

use std::{
    collections::HashMap,
    fmt::{self, Write},
    hash::{BuildHasherDefault, Hash, Hasher},
    sync::{LazyLock, Mutex, MutexGuard},
};

use glam::{Quat, Vec3};

/// Stands for everything that was put into it. Two that are different never come out the
/// same in practice: that takes about 2^64 of them.
#[derive(Clone)]
pub(crate) struct Digest(Mixer);

pub(crate) type Key = [u64; 2];

/// Mixes numbers into two others that depend on every bit of them and on their order. It is
/// several times as fast as the one of the standard library, which also withstands somebody
/// who looks for two that come out the same. Nobody does here.
#[derive(Clone)]
pub(crate) struct Mixer(Key);

impl Default for Mixer {
    fn default() -> Self {
        Self([MIX[2], MIX[3]])
    }
}

/// For maps with small keys that are asked often.
pub(crate) type BuildMixer = BuildHasherDefault<Mixer>;

/// Odd numbers without a pattern, from the digits of pi.
const MIX: [u64; 4] = [
    0x243f_6a88_85a3_08d3,
    0x1319_8a2e_0370_7345,
    0xa409_3822_299f_31d1,
    0x082e_fa98_ec4e_6c89,
];

/// The two halves of a product on top of each other.
fn folded(a: u64, b: u64) -> u64 {
    let product = u128::from(a) * u128::from(b);
    product as u64 ^ (product >> 64) as u64
}

impl Mixer {
    fn mix(&mut self, n: u64) {
        let [a, b] = self.0;
        // Added again, so that nothing is lost where a product is zero.
        self.0 = [
            folded(a ^ n, MIX[0]).wrapping_add(a.rotate_left(23)),
            folded(b ^ n, MIX[1]).wrapping_add(b.rotate_left(41)),
        ];
    }

    fn key(&self) -> Key {
        let [a, b] = self.0;
        [
            folded(a ^ MIX[2], b ^ MIX[3]) ^ a,
            folded(b ^ MIX[0], a ^ MIX[1]) ^ b,
        ]
    }
}

impl Hasher for Mixer {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.mix(u64::from_le_bytes(*word));
        }
        if !rest.is_empty() {
            let mut word = [0; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.mix(u64::from_le_bytes(word));
        }
        // Or a zero more or less at the end would make no difference.
        self.mix(bytes.len() as u64);
    }

    fn write_u8(&mut self, n: u8) {
        self.mix(n.into());
    }

    fn write_u32(&mut self, n: u32) {
        self.mix(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.mix(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.mix(n as u64);
    }

    fn finish(&self) -> u64 {
        self.key()[0]
    }
}

impl Digest {
    pub fn new() -> Self {
        Self(Mixer::default())
    }

    pub fn put(&mut self, what: impl Hash) -> &mut Self {
        what.hash(&mut self.0);
        self
    }

    pub fn number(&mut self, n: f32) -> &mut Self {
        self.put(n.to_bits())
    }

    pub fn numbers<const N: usize>(&mut self, n: [f32; N]) -> &mut Self {
        self.put(n.map(f32::to_bits))
    }

    pub fn point(&mut self, p: Vec3) -> &mut Self {
        self.numbers(p.to_array())
    }

    pub fn turn(&mut self, turn: Quat) -> &mut Self {
        self.numbers(turn.to_array())
    }

    /// Anything by how it is printed, which has every digit of its numbers. It takes longer
    /// than the others, so it is for what there are few of.
    pub fn printed(&mut self, what: &impl fmt::Debug) -> &mut Self {
        write!(self, "{what:?}").expect("a digest takes everything");
        self
    }

    pub fn key(&self) -> Key {
        self.0.key()
    }
}

impl fmt::Write for Digest {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.put(s);
        Ok(())
    }
}

/// Answers by the key of what they were worked out from. It keeps the last `MOST` at least,
/// and twice as many at most.
pub(crate) struct Memo<V, const MOST: usize>(LazyLock<Mutex<Known<V>>>);

struct Known<V> {
    recent: HashMap<Key, V>,
    /// Those that were not asked for since `recent` was empty. They go once it is full.
    old: HashMap<Key, V>,
}

impl<V: Clone, const MOST: usize> Memo<V, MOST> {
    pub const fn new() -> Self {
        Self(LazyLock::new(|| {
            Mutex::new(Known {
                recent: HashMap::new(),
                old: HashMap::new(),
            })
        }))
    }

    /// What `work` gives, which has to depend on nothing but what is in the key.
    pub fn get(&self, key: Key, work: impl FnOnce() -> V) -> V {
        if let Some(known) = self.known(&key) {
            return known;
        }
        // Others can go on meanwhile.
        let value = work();
        self.keep(key, value.clone());
        value
    }

    fn lock(&self) -> MutexGuard<'_, Known<V>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn known(&self, key: &Key) -> Option<V> {
        let mut known = self.lock();
        if let Some(value) = known.recent.get(key) {
            return Some(value.clone());
        }
        let value = known.old.remove(key)?;
        known.keep(*key, value.clone(), MOST);
        Some(value)
    }

    pub fn keep(&self, key: Key, value: V) {
        self.lock().keep(key, value, MOST);
    }
}

impl<V> Known<V> {
    fn keep(&mut self, key: Key, value: V, most: usize) {
        if self.recent.len() >= most {
            self.old = std::mem::take(&mut self.recent);
        }
        self.recent.insert(key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_each_thing_out_once() {
        static MEMO: Memo<u32, 8> = Memo::new();
        let key = |n: f32| Digest::new().number(n).key();
        assert_eq!(MEMO.get(key(1.0), || 1), 1);
        assert_eq!(MEMO.get(key(1.0), || panic!("it is known")), 1);
        assert_eq!(MEMO.get(key(1.0 + f32::EPSILON), || 2), 2);
    }

    #[test]
    fn tells_close_things_apart() {
        let mut known = std::collections::HashSet::new();
        for i in 0..40_000u32 {
            let n = f32::from_bits(0x3f80_0000 + i);
            // Alone, in either place of a pair, and with zeros around it.
            let one = Digest::new().number(n).key();
            let first = Digest::new().number(n).number(0.0).key();
            let second = Digest::new().number(0.0).number(n).key();
            let pair = Digest::new().numbers([n, 0.0]).key();
            for key in [one, first, second, pair] {
                // Each half has to do by itself.
                assert!(key.into_iter().all(|half| known.insert(half)), "{i}");
            }
        }
        let text = |s: &str| Digest::new().put(s).key();
        assert_ne!(text("arm"), text("arm\0"));
    }

    #[test]
    fn keeps_what_is_still_in_use() {
        const MOST: usize = 32;
        static MEMO: Memo<usize, MOST> = Memo::new();
        let key = |n: usize| Digest::new().put(n).key();
        for i in 0..4 * MOST {
            MEMO.get(key(i), || i);
            assert_eq!(MEMO.get(key(0), || usize::MAX), 0);
        }
        assert_eq!(MEMO.get(key(1), || usize::MAX), usize::MAX);
        let known = MEMO.lock();
        assert!(known.recent.len() + known.old.len() <= 2 * MOST);
    }
}
