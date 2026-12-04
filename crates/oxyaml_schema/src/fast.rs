//! Hash containers for the validator's hot paths: `SipHash` was 17% of a warm big-file open. foldhash is randomly seeded,
//! so hostile keys cannot force collisions.

use std::collections::{HashMap, HashSet};

pub(crate) use foldhash::fast::RandomState as State;

pub(crate) type Map<K, V> = HashMap<K, V, State>;
pub(crate) type Set<K> = HashSet<K, State>;
