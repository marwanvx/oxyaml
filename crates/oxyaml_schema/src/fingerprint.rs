//! A cheap structural fingerprint of a resolved schema, compared with the oracle's by `tools/corpus/dump-schema-resolution.mjs`.

use std::collections::HashSet;
use std::fmt;

use crate::arena::Val;
use crate::schema::Schema;

const MAX_DEPTH: usize = 6;
const MAX_PATHS: u64 = 300_000;

/// Order-independent: the number of paths and two sums of 32-bit FNV-1a hashes over the path lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fingerprint {
    pub count: u64,
    pub h1: u32,
    pub h2: u32,
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{:08x}:{:08x}", self.count, self.h1, self.h2)
    }
}

fn fnv(seed: u32, bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(seed, |h, b| (h ^ u32::from(*b)).wrapping_mul(16_777_619))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Obj(crate::arena::SchemaRef),
    Arr(crate::arena::ArrRef),
}

enum Frame {
    Enter(Val, String, usize),
    Exit(Key),
}

/// One line per path reachable from the root to depth 6 (`<json pointer>\t<tag>`, tags `o` `a` `z` `b:<v>` `n` `s:<v>`),
/// not descending into a container already on the current path. The JS twin is in the dump script.
#[must_use]
pub fn fingerprint(schema: &Schema) -> Fingerprint {
    let a = schema.arena();
    let mut fp = Fingerprint {
        count: 0,
        h1: 0,
        h2: 0,
    };
    let mut on_path: HashSet<Key> = HashSet::new();
    let mut stack = vec![Frame::Enter(schema.root().clone(), String::new(), 0)];
    while let Some(frame) = stack.pop() {
        let (v, path, depth) = match frame {
            Frame::Exit(k) => {
                on_path.remove(&k);
                continue;
            }
            Frame::Enter(v, p, d) => (v, p, d),
        };
        if fp.count >= MAX_PATHS {
            continue;
        }
        let tag = match &v {
            Val::Null => "z".to_owned(),
            Val::Bool(b) => format!("b:{b}"),
            Val::Num(_) => "n".to_owned(),
            Val::Str(s) => format!("s:{s}"),
            Val::Obj(_) => "o".to_owned(),
            Val::Arr(_) => "a".to_owned(),
        };
        let line = format!("{path}\t{tag}");
        fp.count += 1;
        fp.h1 = fp.h1.wrapping_add(fnv(0x811c_9dc5, line.as_bytes()));
        fp.h2 = fp.h2.wrapping_add(fnv(0x9747_b28c, line.as_bytes()));
        if depth >= MAX_DEPTH {
            continue;
        }
        let (key, children): (Key, Vec<(String, Val)>) = match &v {
            Val::Obj(o) => (
                Key::Obj(*o),
                a.js_keys(*o)
                    .iter()
                    .filter_map(|k| a.obj(*o).get(k).map(|x| (k.to_string(), x.clone())))
                    .collect(),
            ),
            Val::Arr(r) => (
                Key::Arr(*r),
                a.arr(*r)
                    .iter()
                    .enumerate()
                    .map(|(i, x)| (i.to_string(), x.clone()))
                    .collect(),
            ),
            _ => continue,
        };
        if !on_path.insert(key) {
            continue;
        }
        stack.push(Frame::Exit(key));
        for (k, x) in children.into_iter().rev() {
            stack.push(Frame::Enter(x, format!("{path}/{k}"), depth + 1));
        }
    }
    fp
}
