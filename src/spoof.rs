// The spoof tier: bytecode whose hints lie. Luau's bytecode says some things twice: a fast call
// names its builtin and is followed by the plain call it falls back to, GETIMPORT carries its path
// both in a constant and in its AUX word, a pairs or ipairs loop says which in its FORGPREP and
// again in its FORGLOOP. The compiler always says the same thing both times, so a decompiler can
// read either. Here they disagree, and only the one the VM goes by decides what happens.
//
// Unlike the transform tier, a spoof changes what the program does on purpose. The reference is
// what the spoofed bytecode does, run in a safe environment as Roblox runs scripts (builtins take
// their fast paths, imports resolve when the chunk loads), and the decompiler has to give back a
// program that does that. Every rewrite is valid bytecode that Luau's VM runs as it is.
//
// Levels (the s in a profile like O2g1+s3), each including the ones below:
// 1. the builtin isn't the call: at a fast call, the function the fallback CALL loads is swapped
//    for another (math.floor for math.ceil, bit32.band for bit32.bor). The fast path computes the
//    builtin the FASTCALL names; the CALL only runs when that builtin declines its arguments
// 2. the arguments aren't the call's: FASTCALL2 and FASTCALL3 read their arguments from registers
//    of their own, not the call's, so those are swapped around
// 3. the skip lies: a fast call's skip lands on a later CALL instead of its own, so when the
//    builtin takes the fast path, everything up to and including that call is skipped and the
//    builtin's results land where that call's would have
// 4. every hint lies: GETIMPORT's AUX path and its constant name different functions (in a safe
//    environment the VM takes the constant, resolved when the chunk loads); FORGPREP_NEXT and
//    FORGPREP_INEXT trade places, and the loop's ipairs bit flips (the bit decides how the VM walks
//    the table, the opcode doesn't); captures by reference become captures by value; NEWCLOSURE
//    and DUPCLOSURE trade places (DUPCLOSURE hands back the same closure while its upvalues are
//    the same); and NEWTABLE's size hints change (they decide what # says of a table with holes,
//    and the order pairs walks it in)
//
// ROSETTA_SPOOF_OFF=builtins,args,skips,imports,loops,captures,closures,tables turns pieces off

use super::{Func, Ins, decode, encode, is_call, jump_field, op};
use crate::{
    chunk::{Chunk, Constant, Proto},
    rng::Rng,
};

pub const LEVELS: u8 = 4;
// Bump when a rewrite changes: the spoof tier's fingerprint includes it
pub const VERSION: &str = "spoof-3";

// Builtins whose fast path turns its arguments down when the GC is due (luaC_needsGC in
// lbuiltins.cpp: string.char, string.sub, tostring, table.create). Whether their fallback runs
// depends on how much the program has allocated, which a decompile that's right still changes, so
// their fast calls are left alone
const GC_SENSITIVE: [u8; 4] = [42, 45, 63, 133];

const GETIMPORT: u8 = 12;
const CLOSEUPVALS: u8 = 11;
const NEWCLOSURE: u8 = 19;
const NEWTABLE: u8 = 53;
const DUPCLOSURE: u8 = 64;
const DUPTABLE: u8 = 54;
const NAMECALL: u8 = 20;
const SETUPVAL: u8 = 10;

// The function a spoofed fast call falls back to, for each builtin it names. Same arity and kind
// of result where there's a choice, so a fallback that runs doesn't just error
const DECOYS: &[(&str, &str)] = &[
    ("assert", "type"),
    ("math.abs", "math.sign"),
    ("math.acos", "math.asin"),
    ("math.asin", "math.acos"),
    ("math.atan", "math.tanh"),
    ("math.atan2", "math.fmod"),
    ("math.ceil", "math.floor"),
    ("math.clamp", "math.max"),
    ("math.cos", "math.sin"),
    ("math.cosh", "math.sinh"),
    ("math.deg", "math.rad"),
    ("math.exp", "math.sqrt"),
    ("math.floor", "math.ceil"),
    ("math.fmod", "math.max"),
    ("math.frexp", "math.modf"),
    ("math.ldexp", "math.pow"),
    ("math.log", "math.log10"),
    ("math.log10", "math.log"),
    ("math.max", "math.min"),
    ("math.min", "math.max"),
    ("math.modf", "math.frexp"),
    ("math.pow", "math.min"),
    ("math.rad", "math.deg"),
    ("math.round", "math.floor"),
    ("math.sign", "math.abs"),
    ("math.sin", "math.cos"),
    ("math.sinh", "math.cosh"),
    ("math.sqrt", "math.abs"),
    ("math.tan", "math.sin"),
    ("math.tanh", "math.atan"),
    ("bit32.arshift", "bit32.rshift"),
    ("bit32.band", "bit32.bor"),
    ("bit32.bnot", "bit32.byteswap"),
    ("bit32.bor", "bit32.bxor"),
    ("bit32.btest", "bit32.band"),
    ("bit32.bxor", "bit32.band"),
    ("bit32.byteswap", "bit32.bnot"),
    ("bit32.countlz", "bit32.countrz"),
    ("bit32.countrz", "bit32.countlz"),
    ("bit32.extract", "bit32.replace"),
    ("bit32.lrotate", "bit32.rrotate"),
    ("bit32.lshift", "bit32.rshift"),
    ("bit32.replace", "bit32.extract"),
    ("bit32.rrotate", "bit32.lrotate"),
    ("bit32.rshift", "bit32.lshift"),
    ("string.byte", "string.len"),
    ("string.char", "utf8.char"),
    ("string.len", "rawlen"),
    ("string.sub", "string.upper"),
    ("tonumber", "tostring"),
    ("tostring", "tonumber"),
    ("type", "typeof"),
    ("rawget", "rawequal"),
];

// Imports level 4 may lie about, besides the builtins above: globals every environment has, so the
// constant always resolves when the chunk loads
const IMPORT_DECOYS: &[(&str, &str)] = &[("print", "warn"), ("warn", "print"), ("pairs", "ipairs"), ("ipairs", "pairs"), ("typeof", "type")];

fn decoy(path: &str, imports: bool) -> Option<&'static str> {
    DECOYS.iter().chain(if imports { IMPORT_DECOYS } else { &[] }).find(|(a, _)| *a == path).map(|(_, b)| *b)
}

fn off(piece: &str) -> bool {
    std::env::var("ROSETTA_SPOOF_OFF").is_ok_and(|v| v.split(',').any(|p| p.trim() == piece))
}

// How many of each rewrite a chunk got
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub builtins: usize,
    pub args: usize,
    pub skips: usize,
    pub imports: usize,
    pub loops: usize,
    pub captures: usize,
    pub closures: usize,
    pub tables: usize,
}

impl Counts {
    pub fn add(&mut self, o: &Counts) {
        self.builtins += o.builtins;
        self.args += o.args;
        self.skips += o.skips;
        self.imports += o.imports;
        self.loops += o.loops;
        self.captures += o.captures;
        self.closures += o.closures;
        self.tables += o.tables;
    }
}

impl std::fmt::Display for Counts {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{} builtins, {} argument swaps, {} skips, {} imports, {} loops, {} captures, {} closures, {} tables",
            self.builtins, self.args, self.skips, self.imports, self.loops, self.captures, self.closures, self.tables
        )
    }
}

fn set_a(i: &mut Ins, v: u8) {
    i.word = (i.word & !0x0000_ff00) | (v as u32) << 8;
}

fn set_b(i: &mut Ins, v: u8) {
    i.word = (i.word & !0x00ff_0000) | (v as u32) << 16;
}

fn set_op(i: &mut Ins, v: u8) {
    i.word = (i.word & !0xff) | v as u32;
    i.op = v;
}

fn d(i: &Ins) -> u16 {
    (i.word >> 16) as u16
}

fn set_d(i: &mut Ins, v: u16) {
    i.word = (i.word & 0xffff) | (v as u32) << 16;
}

// an import id's constant indices, as BytecodeBuilder::getImportId packs them
fn import_parts(id: u32) -> Vec<usize> {
    let count = (id >> 30) as usize;
    [(id >> 20) & 1023, (id >> 10) & 1023, id & 1023].into_iter().take(count).map(|k| k as usize).collect()
}

// the dotted path an import constant names
fn import_path(strings: &[Vec<u8>], p: &Proto, k: usize) -> Option<String> {
    let Some(Constant::Import(id)) = p.constants.get(k) else { return None };
    let names = import_parts(*id)
        .into_iter()
        .map(|c| match p.constants.get(c) {
            Some(Constant::String(s)) if *s > 0 => strings.get(*s as usize - 1).map(|b| String::from_utf8_lossy(b).into_owned()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!names.is_empty()).then(|| names.join("."))
}

// the index of constant c in p, added if it isn't there, below limit
fn constant_below(p: &mut Proto, c: Constant, limit: usize) -> Option<usize> {
    let k = match p.constants.iter().position(|x| *x == c) {
        Some(k) => k,
        None => {
            p.constants.push(c);
            p.constants.len() - 1
        }
    };
    (k < limit).then_some(k)
}

// the import id for a dotted path, adding the strings and string constants it needs
fn import_id(strings: &mut Vec<Vec<u8>>, p: &mut Proto, path: &str) -> Option<u32> {
    let parts = path.split('.').collect::<Vec<_>>();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut ids = Vec::new();
    for name in parts.iter() {
        let s = match strings.iter().position(|b| b == name.as_bytes()) {
            Some(s) => s + 1,
            None => {
                strings.push(name.as_bytes().to_vec());
                strings.len()
            }
        };
        ids.push(constant_below(p, Constant::String(s as u32), 1024)? as u32);
    }
    Some(match ids.len() {
        1 => (1 << 30) | ids[0] << 20,
        2 => (2 << 30) | ids[0] << 20 | ids[1] << 10,
        _ => (3 << 30) | ids[0] << 20 | ids[1] << 10 | ids[2],
    })
}

// the import constant for a dotted path: (its index, its id)
fn import_constant(strings: &mut Vec<Vec<u8>>, p: &mut Proto, path: &str) -> Option<(u16, u32)> {
    let id = import_id(strings, p, path)?;
    let k = constant_below(p, Constant::Import(id), 32768)?;
    Some((k as u16, id))
}

// straight-line code a skip may jump over: nothing that jumps, loops, makes a closure, closes
// upvalues, returns, or is a fast call of its own
//, or makes a table: SETLIST takes its register to hold one without checking
fn straight(o: u8) -> bool {
    jump_field(o).is_none() && !matches!(o, op::RETURN | NEWCLOSURE | DUPCLOSURE | op::CAPTURE | CLOSEUPVALS | op::FORGLOOP | op::FORNLOOP | op::PREPVARARGS | NEWTABLE | DUPTABLE)
}

// whether an instruction writes its A register as a plain destination (what loads a call's function)
fn loads_a(o: u8) -> bool {
    matches!(o, op::MOVE | 7 | 9 | GETIMPORT | 13 | 15 | 17 | op::LOADK | 66)
}

// for each function, the upvalues it writes or hands on to a closure of its own. A capture by
// value can't be written: SETUPVAL takes the upvalue to be a reference without checking
fn written_upvalues(protos: &[Proto]) -> Vec<Vec<bool>> {
    protos
        .iter()
        .map(|p| {
            let mut w = vec![false; p.num_upvalues as usize];
            if let Ok(Func { ins, .. }) = decode(p) {
                for i in &ins {
                    let u = match i.op {
                        SETUPVAL => i.b() as usize,
                        op::CAPTURE if i.a() == 2 => i.b() as usize,
                        _ => continue,
                    };
                    if let Some(x) = w.get_mut(u) {
                        *x = true;
                    }
                }
            } else {
                w.iter_mut().for_each(|x| *x = true);
            }
            w
        })
        .collect()
}

fn spoof_proto(strings: &mut Vec<Vec<u8>>, p: &mut Proto, written: &[Vec<bool>], rng: &mut Rng, level: u8, counts: &mut Counts) -> Result<(), String> {
    let Func { mut ins, .. } = decode(p)?;
    let n = ins.len();
    let mut targeted = vec![false; n];
    for i in &ins {
        if let Some(t) = i.target {
            targeted[t] = true;
        }
    }
    let mut touched = vec![false; n];

    // levels 1 to 3: the fast calls
    for k in 0..n {
        let o = ins[k].op;
        if !matches!(o, op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3) {
            continue;
        }
        let Some(call) = ins[k].target else { continue };
        if ins[call].op != op::CALL || GC_SENSITIVE.contains(&ins[k].a()) {
            continue;
        }
        // 1: the function the fallback calls, loaded between the fast call and its CALL
        if !off("builtins")
            && let Some(j) = (k + 1..call).rev().find(|&j| loads_a(ins[j].op) && ins[j].a() == ins[call].a())
            && ins[j].op == GETIMPORT
            && let Some(path) = import_path(strings, p, d(&ins[j]) as usize)
            && let Some(other) = decoy(&path, false)
            && let Some((kk, id)) = import_constant(strings, p, other)
        {
            set_d(&mut ins[j], kk);
            ins[j].aux = Some(id);
            touched[j] = true;
            counts.builtins += 1;
        }
        // 2: the fast call's own argument registers, swapped
        if level >= 2 && !off("args") {
            match o {
                op::FASTCALL2 => {
                    let (b, x) = (ins[k].b(), ins[k].aux.unwrap_or(0));
                    if x < 256 && b as u32 != x {
                        set_b(&mut ins[k], x as u8);
                        ins[k].aux = Some(b as u32);
                        counts.args += 1;
                    }
                }
                op::FASTCALL3 => {
                    let (b, x) = (ins[k].b(), ins[k].aux.unwrap_or(0));
                    let (x1, x2) = (x & 0xff, (x >> 8) & 0xff);
                    // the first and the last trade places
                    if b as u32 != x2 {
                        set_b(&mut ins[k], x2 as u8);
                        ins[k].aux = Some((x & !0xff00) | x1 | (b as u32) << 8);
                        counts.args += 1;
                    }
                }
                _ => {}
            }
        }
        // 3: the skip goes on to a later CALL, over straight-line code nothing jumps into
        if level >= 3 && !off("skips") && o != op::FASTCALL && rng.chance(75) {
            let mut found = Vec::new();
            let mut x = call + 1;
            while x < n && x <= call + 16 {
                if targeted[x] {
                    break;
                }
                let xo = ins[x].op;
                if xo == op::CALL {
                    // a CALL whose results run to the top would leave the top where the skipped code had it
                    if ins[x].c() != 0 && ins[x].b() != 0 {
                        found.push(x);
                    }
                } else if !straight(xo) || xo == NAMECALL && ins.get(x + 1).is_none_or(|c| !is_call(c.op)) {
                    break;
                }
                x += 1;
            }
            if !found.is_empty() {
                let to = *rng.pick(&found);
                if std::env::var_os("ROSETTA_TRACE_SPOOF").is_some() {
                    eprintln!("skip {k} {o}: {call} -> {to}: {:?}", (k..=to).map(|j| ins[j].op).collect::<Vec<_>>());
                }
                ins[k].target = Some(to);
                counts.skips += 1;
            }
        }
    }

    // level 4: every other hint
    if level >= 4 {
        let mut k = 0;
        while k < n {
            let o = ins[k].op;
            match o {
                GETIMPORT if !touched[k] && !off("imports") && rng.chance(60) => {
                    if let Some(path) = import_path(strings, p, d(&ins[k]) as usize)
                        && let Some(other) = decoy(&path, true)
                    {
                        if rng.chance(50) {
                            // the AUX path lies; the constant, which the VM takes, stays
                            if let Some(id) = import_id(strings, p, other) {
                                ins[k].aux = Some(id);
                                counts.imports += 1;
                            }
                        } else if let Some((kk, _)) = import_constant(strings, p, other) {
                            // the constant changes, and the AUX path keeps the old name
                            set_d(&mut ins[k], kk);
                            counts.imports += 1;
                        }
                    }
                }
                op::FORGPREP_NEXT | op::FORGPREP_INEXT if !off("loops") => {
                    if let Some(lp) = ins[k].target
                        && ins[lp].op == op::FORGLOOP
                        && let Some(aux) = ins[lp].aux
                    {
                        let mut did = false;
                        if aux & 0xff <= 2 && rng.chance(60) {
                            ins[lp].aux = Some(aux ^ 0x8000_0000);
                            did = true;
                        }
                        if rng.chance(60) {
                            set_op(&mut ins[k], if o == op::FORGPREP_NEXT { op::FORGPREP_INEXT } else { op::FORGPREP_NEXT });
                            did = true;
                        }
                        counts.loops += did as usize;
                    }
                }
                NEWCLOSURE | DUPCLOSURE => {
                    let caps = (k + 1..n).take_while(|&j| ins[j].op == op::CAPTURE).collect::<Vec<_>>();
                    if o == NEWCLOSURE && !off("captures") {
                        let child = p.children.get(d(&ins[k]) as usize).and_then(|&c| written.get(c as usize));
                        for (u, &j) in caps.iter().enumerate() {
                            if ins[j].a() == 1 && child.is_some_and(|w| !w.get(u).copied().unwrap_or(true)) && rng.chance(50) {
                                set_a(&mut ins[j], 0);
                                counts.captures += 1;
                            }
                        }
                    }
                    if !off("closures") && rng.chance(50) {
                        if o == NEWCLOSURE {
                            // DUPCLOSURE takes captures by value or of an upvalue only
                            if caps.iter().all(|&j| ins[j].a() != 1)
                                && let Some(&fid) = p.children.get(d(&ins[k]) as usize)
                                && let Some(kk) = constant_below(p, Constant::Closure(fid), 32768)
                            {
                                set_op(&mut ins[k], DUPCLOSURE);
                                set_d(&mut ins[k], kk as u16);
                                counts.closures += 1;
                            }
                        } else if let Some(Constant::Closure(fid)) = p.constants.get(d(&ins[k]) as usize).cloned()
                            && let Some(child) = p.children.iter().position(|&c| c == fid)
                        {
                            set_op(&mut ins[k], NEWCLOSURE);
                            set_d(&mut ins[k], child as u16);
                            counts.closures += 1;
                        }
                    }
                    k += caps.len();
                }
                NEWTABLE if !off("tables") && rng.chance(50) => {
                    let array = *rng.pick(&[0u32, 1, 2, 3, 4, 7, 8, 16]);
                    let hash = *rng.pick(&[0u8, 1, 2, 3, 4, 5]);
                    if ins[k].aux != Some(array) || ins[k].b() != hash {
                        ins[k].aux = Some(array);
                        set_b(&mut ins[k], hash);
                        counts.tables += 1;
                    }
                }
                _ => {}
            }
            k += 1;
        }
    }

    // the layout doesn't change: only words do, and a skip's distance
    let (code, _, _) = encode(&ins)?;
    if code.len() != p.code.len() {
        return Err("the code changed length".into());
    }
    p.code = code;
    Ok(())
}

// Spoofs a chunk at a level from 1 to LEVELS. A function the rewrite can't handle stays as it was
pub fn apply(bytecode: &[u8], level: u8) -> Result<Vec<u8>, String> {
    apply_counted(bytecode, level).map(|(b, _)| b)
}

pub fn apply_counted(bytecode: &[u8], level: u8) -> Result<(Vec<u8>, Counts), String> {
    let mut chunk = Chunk::parse(bytecode)?;
    // seeded by the program itself: the same bytes for every decompiler, every run
    let mut seed: u64 = 0x5bd1_e995_c2b2_ae35 ^ level as u64;
    for &b in bytecode {
        seed = (seed ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    let mut rng = Rng::new(seed);
    let mut counts = Counts::default();
    let Chunk { strings, protos, .. } = &mut chunk;
    let written = written_upvalues(protos);
    for p in protos.iter_mut() {
        let mut copy = p.clone();
        let mut strings_copy = strings.clone();
        let mut c = Counts::default();
        let mut r = Rng::new(rng.next());
        if spoof_proto(&mut strings_copy, &mut copy, &written, &mut r, level, &mut c).is_ok() {
            *p = copy;
            *strings = strings_copy;
            counts.add(&c);
        }
    }
    Ok((chunk.write(), counts))
}
