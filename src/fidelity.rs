// Recompile fidelity: for real scripts (an executor's dump of a game) there's nothing to run, so
// nothing to compare an observation with. What's left is the shape: each script is decompiled,
// the output recompiled, and the recompiled chunk set beside the original. A score, not a
// verdict: two faithful decompiles can compile differently, so nothing here is a pass or a fail.
//
// Per script:
// - decompiled: the decompiler gave something back
// - recompiles: it compiles
// - same functions: the same functions, as a multiset of (parameters, variadic, upvalues)
// - same constants: the same string constants, chunk-wide (names, keys, messages)
// - opcodes: how close the two opcode histograms are, 1 - their L1 distance over both totals
//
// An empty output (the decompiler `true`) is the floor to read them against: about 55% of a
// game's scripts are a lone main function, so they have the same functions as nothing at all
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
};

use rayon::prelude::*;

use crate::{
    bytecode::has_aux,
    decompiler::Decompiler,
    luau::{self, Profile},
};

// Roblox encodes each opcode as op * 227 (mod 256); 203 is its inverse
const DECODE: u8 = 203;

struct Shape {
    functions: BTreeMap<(u8, u8, u8), usize>,
    strings: HashSet<Vec<u8>>,
    opcodes: BTreeMap<u8, usize>,
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.at)?;
        self.at += 1;
        Some(v)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.at = self.at.checked_add(n).filter(|&e| e <= self.b.len())?;
        Some(())
    }
    fn varint(&mut self) -> Option<usize> {
        let mut value = 0usize;
        for shift in (0..35).step_by(7) {
            let byte = self.u8()?;
            value |= ((byte & 0x7f) as usize) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
}

// Reads a chunk of any bytecode version from 3 to 14 (Rosetta's own Chunk takes only the one its
// compiler writes), undoing an opcode encoding by key (1 for none) in a copy of the bytes. The
// copy and the chunk's shape, or None when it isn't a chunk this can read
fn scan(bytes: &[u8], key: u8) -> Option<(Vec<u8>, Shape)> {
    let mut out = bytes.to_vec();
    let mut r = Reader { b: bytes, at: 0 };
    let version = r.u8()?;
    if !(3..=14).contains(&version) {
        return None;
    }
    let types_version = if version >= 4 { r.u8()? } else { 0 };
    let mut strings = Vec::new();
    for _ in 0..r.varint()? {
        let n = r.varint()?;
        let at = r.at;
        r.skip(n)?;
        strings.push(bytes[at..at + n].to_vec());
    }
    if types_version == 3 {
        while r.u8()? != 0 {
            r.varint()?;
        }
    }
    let mut s = Shape { functions: BTreeMap::new(), strings: HashSet::new(), opcodes: BTreeMap::new() };
    for _ in 0..r.varint()? {
        let size = if version >= 12 { Some(r.varint()?) } else { None };
        let start = r.at;
        let _max_stack = r.u8()?;
        let (params, upvalues, vararg) = (r.u8()?, r.u8()?, r.u8()?);
        *s.functions.entry((params, vararg, upvalues)).or_default() += 1;
        if version >= 4 {
            let _flags = r.u8()?;
            if types_version > 0 {
                let n = r.varint()?;
                r.skip(n)?;
            }
        }
        let count = r.varint()?;
        let code = r.at;
        r.skip(count.checked_mul(4)?)?;
        let mut pc = 0;
        while pc < count {
            let at = code + pc * 4;
            let op = bytes[at].wrapping_mul(key);
            out[at] = op;
            *s.opcodes.entry(op).or_default() += 1;
            pc += if has_aux(op) { 2 } else { 1 };
        }
        match size {
            // everything after the code: the size says where the function ends
            Some(size) => {
                // (the string constants first)
                let mut c = Reader { b: bytes, at: r.at };
                constants(&mut c, &strings, &mut s.strings);
                r.at = start.checked_add(size).filter(|&e| e <= bytes.len())?;
            }
            None => {
                constants(&mut r, &strings, &mut s.strings)?;
                for _ in 0..r.varint()? {
                    r.varint()?;
                }
                r.varint()?;
                r.varint()?;
                if r.u8()? != 0 {
                    let gap = r.u8()?;
                    if gap > 31 {
                        return None;
                    }
                    r.skip(count)?;
                    let intervals = if count == 0 { 0 } else { ((count - 1) >> gap) + 1 };
                    r.skip(intervals * 4)?;
                }
                if r.u8()? != 0 {
                    for _ in 0..r.varint()? {
                        r.varint()?;
                        r.varint()?;
                        r.varint()?;
                        r.u8()?;
                    }
                    for _ in 0..r.varint()? {
                        r.varint()?;
                    }
                }
                if version >= 11 {
                    for _ in 0..r.varint()? {
                        r.u8()?;
                        r.varint()?;
                    }
                }
            }
        }
    }
    r.varint()?;
    Some((out, s))
}

// a function's constants, keeping the strings
fn constants(r: &mut Reader, strings: &[Vec<u8>], out: &mut HashSet<Vec<u8>>) -> Option<()> {
    for _ in 0..r.varint()? {
        match r.u8()? {
            0 => {}
            1 => r.skip(1)?,
            2 => r.skip(8)?,
            3 => {
                if let Some(text) = r.varint()?.checked_sub(1).and_then(|i| strings.get(i)) {
                    out.insert(text.clone());
                }
            }
            4 => r.skip(4)?,
            5 => {
                for _ in 0..r.varint()? {
                    r.varint()?;
                }
            }
            6 => {
                r.varint()?;
            }
            7 => r.skip(16)?,
            8 => {
                for _ in 0..r.varint()? {
                    r.varint()?;
                    r.skip(4)?;
                }
            }
            9 => {
                r.skip(1)?;
                r.varint()?;
            }
            10 => {
                r.varint()?;
                let members = r.varint()? + r.varint()?;
                for _ in 0..members {
                    r.varint()?;
                }
            }
            11 => r.skip(32)?,
            _ => return None,
        }
    }
    Some(())
}

fn shape(bytes: &[u8]) -> Option<Shape> {
    scan(bytes, 1).map(|(_, s)| s)
}

fn opcode_similarity(a: &BTreeMap<u8, usize>, b: &BTreeMap<u8, usize>) -> f64 {
    let ops = a.keys().chain(b.keys()).collect::<HashSet<_>>();
    let distance: usize = ops.iter().map(|op| a.get(op).copied().unwrap_or(0).abs_diff(b.get(op).copied().unwrap_or(0))).sum();
    let total: usize = a.values().sum::<usize>() + b.values().sum::<usize>();
    if total == 0 { 1.0 } else { 1.0 - distance as f64 / total as f64 }
}

#[derive(Default, Clone, Copy)]
struct Tally {
    scripts: usize,
    decompiled: usize,
    recompiles: usize,
    same_functions: usize,
    same_constants: usize,
    opcodes: f64,
}

pub fn run(files: Vec<PathBuf>, decompilers: &[Box<dyn Decompiler>], profile: Profile) {
    // each distinct script once, decoded
    let mut seen = HashSet::new();
    let scripts = files
        .iter()
        .filter_map(|f| std::fs::read(f).ok())
        .filter(|b| seen.insert(b.clone()))
        .filter_map(|b| scan(&b, DECODE).map(|(decoded, _)| decoded))
        .collect::<Vec<_>>();
    eprintln!("{} distinct scripts this can read, of {} files", scripts.len(), files.len());
    for d in decompilers {
        let t = scripts
            .par_iter()
            .map(|original| {
                let mut t = Tally { scripts: 1, ..Tally::default() };
                let Ok(output) = d.decompile(original).0 else { return t };
                t.decompiled = 1;
                let Ok(recompiled) = luau::compile(&output, profile) else { return t };
                t.recompiles = 1;
                if let (Some(a), Some(b)) = (shape(original), shape(&recompiled)) {
                    t.same_functions = (a.functions == b.functions) as usize;
                    t.same_constants = (a.strings == b.strings) as usize;
                    t.opcodes = opcode_similarity(&a.opcodes, &b.opcodes);
                }
                t
            })
            .reduce(Tally::default, |a, b| Tally {
                scripts: a.scripts + b.scripts,
                decompiled: a.decompiled + b.decompiled,
                recompiles: a.recompiles + b.recompiles,
                same_functions: a.same_functions + b.same_functions,
                same_constants: a.same_constants + b.same_constants,
                opcodes: a.opcodes + b.opcodes,
            });
        let pct = |n: usize| 100.0 * n as f64 / t.scripts.max(1) as f64;
        println!(
            "{}: {} scripts | decompiled {:.1}% | recompiles {:.1}% | same functions {:.1}% | same constants {:.1}% | opcodes {:.1}% alike",
            d.name(),
            t.scripts,
            pct(t.decompiled),
            pct(t.recompiles),
            pct(t.same_functions),
            pct(t.same_constants),
            100.0 * t.opcodes / t.scripts.max(1) as f64
        );
    }
}
