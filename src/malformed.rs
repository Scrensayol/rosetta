// The malformed tier: bytecode broken on purpose, to see what a decompiler does with input it
// can't make sense of. Nothing right can come back, so nothing is compared: a decompiler passes
// when it ends on its own, whether it refuses (a clean non-zero exit) or prints something, and
// fails when it crashes (a signal, a Rust panic's 101) or runs past the 30 second limit. A
// decompiler that reads bytecode from the internet (an executor's dump, a file someone sent) gets
// exactly this, and a crash there takes down whatever called it.
//
// Kinds (the b in a profile like O1g1+b3), each seeded by the bytecode itself:
// 1. cut short somewhere past the header
// 2. a few bits flipped anywhere past the version byte
// 3. opcodes replaced by others, some that don't exist
// 4. operands out of range: registers past the frame, constants, closures and imports that
//    aren't there
// 5. jumps out of the function, or into the middle of an instruction
// 6. tables that point nowhere: string indices past the string table, a main function that
//    doesn't exist, children that aren't functions of the chunk, upvalue and parameter counts
//    that don't match

use crate::{
    chunk::{Chunk, Constant},
    rng::Rng,
};

pub const KINDS: u8 = 6;
// Bump when a kind changes what it breaks: the malformed tier's fingerprint includes it
pub const VERSION: &str = "malformed-1";

pub fn apply(bytecode: &[u8], kind: u8) -> Vec<u8> {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15 ^ kind as u64;
    for &b in bytecode {
        seed = (seed ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    let mut rng = Rng::new(seed);
    match kind {
        1 => truncate(bytecode, &mut rng),
        2 => flip(bytecode, &mut rng),
        _ => match Chunk::parse(bytecode) {
            Ok(mut chunk) => {
                match kind {
                    3 => opcodes(&mut chunk, &mut rng),
                    4 => operands(&mut chunk, &mut rng),
                    5 => jumps(&mut chunk, &mut rng),
                    _ => tables(&mut chunk, &mut rng),
                }
                chunk.write()
            }
            // (not something Rosetta's compiler writes)
            Err(_) => flip(bytecode, &mut rng),
        },
    }
}

fn truncate(bytecode: &[u8], rng: &mut Rng) -> Vec<u8> {
    let n = bytecode.len();
    if n < 4 {
        return bytecode[..n.min(1)].to_vec();
    }
    bytecode[..rng.range(2, n as i64 - 1) as usize].to_vec()
}

fn flip(bytecode: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut out = bytecode.to_vec();
    if out.len() < 2 {
        return out;
    }
    for _ in 0..rng.range(1, 6) {
        let at = rng.range(1, out.len() as i64 - 1) as usize;
        out[at] ^= 1 << rng.below(8);
    }
    out
}

// (proto, word) of a few instruction words picked at random, AUX words included
fn words(chunk: &Chunk, rng: &mut Rng, count: usize) -> Vec<(usize, usize)> {
    let with_code = (0..chunk.protos.len()).filter(|&p| !chunk.protos[p].code.is_empty()).collect::<Vec<_>>();
    if with_code.is_empty() {
        return Vec::new();
    }
    (0..count)
        .map(|_| {
            let p = *rng.pick(&with_code);
            (p, rng.below(chunk.protos[p].code.len()))
        })
        .collect()
}

fn opcodes(chunk: &mut Chunk, rng: &mut Rng) {
    let count = rng.range(1, 3) as usize;
    for (p, w) in words(chunk, rng, count) {
        let word = &mut chunk.protos[p].code[w];
        // past the last opcode about a third of the time
        let op = if rng.chance(35) { rng.range(95, 255) as u32 } else { rng.below(95) as u32 };
        *word = (*word & !0xff) | op;
    }
}

fn operands(chunk: &mut Chunk, rng: &mut Rng) {
    let count = rng.range(1, 3) as usize;
    for (p, w) in words(chunk, rng, count) {
        let proto = &mut chunk.protos[p];
        let word = proto.code[w];
        proto.code[w] = match rng.below(4) {
            // a register past the frame
            0 => (word & !0xff00) | ((rng.range(proto.max_stack as i64, 255) as u32) << 8),
            // B and C too
            1 => (word & 0xffff) | ((rng.range(proto.max_stack as i64, 255) as u32) << 16) | ((rng.range(proto.max_stack as i64, 255) as u32) << 24),
            // D: a constant, closure or import index that isn't there
            2 => (word & 0xffff) | ((rng.range(proto.constants.len().max(proto.children.len()) as i64, 0xffff) as u32) << 16),
            // the whole word, as AUX words often are
            _ => rng.next() as u32,
        };
    }
}

// Luau's jump instructions: D holds the offset (E for JUMPX)
fn is_jump(op: u8) -> bool {
    matches!(op, 23..=32 | 56..=59 | 61 | 67 | 76..=80)
}

fn jumps(chunk: &mut Chunk, rng: &mut Rng) {
    let mut found = Vec::new();
    for (p, proto) in chunk.protos.iter().enumerate() {
        for (w, word) in proto.code.iter().enumerate() {
            if is_jump(*word as u8) {
                found.push((p, w));
            }
        }
    }
    if found.is_empty() {
        operands(chunk, rng);
        return;
    }
    for _ in 0..rng.range(1, 3) {
        let (p, w) = *rng.pick(&found);
        let proto = &mut chunk.protos[p];
        let word = proto.code[w];
        let len = proto.code.len() as i64;
        let offset = match rng.below(3) {
            // past the end
            0 => len - w as i64 + rng.range(0, 40),
            // before the start
            1 => -(w as i64) - rng.range(2, 40),
            // anywhere, AUX words and all
            _ => rng.range(-(w as i64) - 1, len - w as i64 - 1),
        };
        proto.code[w] = if word as u8 == 67 {
            (word & 0xff) | (((offset as i32) as u32) << 8)
        } else {
            (word & 0xffff) | (((offset.clamp(i16::MIN as i64, i16::MAX as i64) as i16) as u16 as u32) << 16)
        };
    }
}

fn tables(chunk: &mut Chunk, rng: &mut Rng) {
    let strings = chunk.strings.len() as u32;
    let protos = chunk.protos.len() as u32;
    for _ in 0..rng.range(1, 3) {
        let p = rng.below(chunk.protos.len().max(1)).min(chunk.protos.len().saturating_sub(1));
        match rng.below(6) {
            0 => chunk.main = protos + rng.range(0, 10) as u32,
            1 => {
                if let Some(proto) = chunk.protos.get_mut(p) {
                    proto.debug_name = strings + 1 + rng.range(0, 100) as u32;
                }
            }
            2 => {
                if let Some(proto) = chunk.protos.get_mut(p) {
                    proto.children.push(protos + rng.range(0, 10) as u32);
                    if let Some(c) = proto.children.first_mut() {
                        *c = protos + 1;
                    }
                }
            }
            3 => {
                if let Some(proto) = chunk.protos.get_mut(p) {
                    proto.num_upvalues = proto.num_upvalues.wrapping_add(rng.range(1, 200) as u8);
                }
            }
            4 => {
                if let Some(proto) = chunk.protos.get_mut(p) {
                    proto.num_params = proto.max_stack.wrapping_add(rng.range(1, 50) as u8);
                }
            }
            _ => {
                if let Some(proto) = chunk.protos.get_mut(p) {
                    for c in &mut proto.constants {
                        if let Constant::String(s) | Constant::Import(s) = c
                            && rng.chance(50)
                        {
                            *s = strings + 1 + rng.range(0, 1000) as u32;
                        }
                    }
                    if !proto.constants.iter().any(|c| matches!(c, Constant::String(_))) {
                        proto.constants.push(Constant::String(strings + 7));
                    }
                }
            }
        }
    }
}
