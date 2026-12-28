//! Maps and sets that come out in the same order every time, because the same creature has to
//! give the same mesh. Those of the standard library are shuffled anew by every program.

use std::hash::{BuildHasherDefault, DefaultHasher};

type Same = BuildHasherDefault<DefaultHasher>;
pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, Same>;
pub(crate) type HashSet<T> = std::collections::HashSet<T, Same>;
