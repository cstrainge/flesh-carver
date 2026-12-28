//! Remembers what was worked out before, so that a movement only costs as much as what it
//! moves.
//!
//! Everything here goes by the exact numbers that went in. So it makes no difference to any
//! result whether it was remembered.

use std::{
    collections::HashMap,
    fmt::{self, Write},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{LazyLock, Mutex, MutexGuard},
};

use glam::{Quat, Vec3};

/// Stands for everything that was put into it. Two that are different never come out the
/// same in practice: that takes about 2^64 of them.
#[derive(Clone)]
pub(crate) struct Digest([DefaultHasher; 2]);

pub(crate) type Key = [u64; 2];

impl Digest {
    pub fn new() -> Self {
        let mut both = [DefaultHasher::new(), DefaultHasher::new()];
        both[1].write_u8(1);
        Self(both)
    }

    pub fn put(&mut self, what: impl Hash) -> &mut Self {
        for hasher in &mut self.0 {
            what.hash(hasher);
        }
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
        self.0.each_ref().map(DefaultHasher::finish)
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
