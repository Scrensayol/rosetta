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
//    builtin's results land where that call's would have. A register that would leave without a
//    value and is read later gets one just before the fast call
// 4. every hint lies: GETIMPORT's AUX path and its constant name different functions (in a safe
//    environment the VM takes the constant, resolved when the chunk loads); FORGPREP_NEXT and
//    FORGPREP_INEXT trade places, and the loop's ipairs bit flips (the bit decides how the VM walks
//    the table, the opcode doesn't); captures by reference become captures by value; NEWCLOSURE
//    and DUPCLOSURE trade places (DUPCLOSURE hands back the same closure while its upvalues are
//    the same); and NEWTABLE's size hints change (they decide what # says of a table with holes,
//    and the order pairs walks it in)
//
// ROSETTA_SPOOF_OFF=builtins,args,skips,imports,loops,captures,closures,tables turns pieces off

use super::{Func, Ins, decode, insert, is_call, jump_field, op, relocate, spots};
use crate::{
    chunk::{Chunk, Constant, Proto},
    rng::Rng,
};

pub const LEVELS: u8 = 4;
// Bump when a rewrite changes: the spoof tier's fingerprint includes it
pub const VERSION: &str = "spoof-4";

// Builtins whose fast path turns its arguments down when the GC is due (luaC_needsGC in
// lbuiltins.cpp: string.char, string.sub, tostring, table.create). Whether their fallback runs
// depends on how much the program has allocated, which a decompile that's right still changes, so
// their fast calls are left alone
const GC_SENSITIVE: [u8; 4] = [42, 45, 63, 133];
// and an import of one stays what it is: it can be what one of those falls back to, straight away
// or through a local it was put in (`local char = string.char`)
const GC_SENSITIVE_PATHS: [&str; 4] = ["string.char", "string.sub", "tostring", "table.create"];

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
    // registers given a value so a skip leaves nothing undefined
    pub fills: usize,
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
        self.fills += o.fills;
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
            "{} builtins, {} argument swaps, {} skips ({} registers filled for them), {} imports, {} loops, {} captures, {} closures, {} tables",
            self.builtins, self.args, self.skips, self.fills, self.imports, self.loops, self.captures, self.closures, self.tables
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct RegSet([u64; 4]);

impl RegSet {
    const ALL: RegSet = RegSet([u64::MAX; 4]);

    fn set(&mut self, r: u8) {
        self.0[(r >> 6) as usize] |= 1u64 << (r & 63);
    }

    fn set_range(&mut self, start: u8, end_excl: usize) {
        for r in start as usize..end_excl.min(256) {
            self.set(r as u8);
        }
    }

    fn clear_above(&mut self, a: u8) {
        for r in (a as usize + 1)..256 {
            self.0[r >> 6] &= !(1u64 << (r & 63));
        }
    }

    fn union(self, other: RegSet) -> RegSet {
        RegSet([self.0[0] | other.0[0], self.0[1] | other.0[1], self.0[2] | other.0[2], self.0[3] | other.0[3]])
    }

    fn intersect(self, other: RegSet) -> RegSet {
        RegSet([self.0[0] & other.0[0], self.0[1] & other.0[1], self.0[2] & other.0[2], self.0[3] & other.0[3]])
    }

    fn minus(self, other: RegSet) -> RegSet {
        RegSet([self.0[0] & !other.0[0], self.0[1] & !other.0[1], self.0[2] & !other.0[2], self.0[3] & !other.0[3]])
    }

    fn has(self, r: u8) -> bool {
        self.0[(r >> 6) as usize] >> (r & 63) & 1 == 1
    }

    fn len(self) -> u32 {
        self.0.iter().map(|w| w.count_ones()).sum()
    }

    #[cfg(test)]
    fn is_subset_of(self, other: RegSet) -> bool {
        self.minus(other) == RegSet::default()
    }
}

fn call_results(i: &Ins) -> RegSet {
    let mut w = RegSet::default();
    if i.c() > 1 {
        w.set_range(i.a(), i.a() as usize + i.c() as usize - 1);
    }
    w
}

// The registers an open-ended result list may fill: from the first one to the top of the stack.
// Whatever reads it (a call, a return or a SETLIST with no count) reads only what this wrote and
// the fixed arguments in front of it, so nothing from before is read through it. That's worth
// nothing as a definition, since where the list ended isn't known
fn open_results(i: &Ins, max_stack: usize) -> RegSet {
    let mut w = RegSet::default();
    if (is_call(i.op) && i.c() == 0) || (i.op == op::GETVARARGS && i.b() == 0) {
        w.set_range(i.a(), max_stack);
    }
    w
}

// (registers read, registers definitely written) for one instruction
fn reg_effects(i: &Ins, max_stack: usize) -> (RegSet, RegSet) {
    let (mut r, mut w) = (RegSet::default(), RegSet::default());
    let (o, a, b, c) = (i.op, i.a(), i.b(), i.c());
    match o {
        op::NOP | 1 | op::JUMP | op::JUMPBACK | op::PREPVARARGS | op::JUMPX | op::COVERAGE | op::FASTCALL | op::FASTPCALL | CLOSEUPVALS => {}
        op::LOADNIL | op::LOADB | op::LOADN | op::LOADK | 7 | 9 | GETIMPORT | NEWCLOSURE | NEWTABLE | DUPTABLE | DUPCLOSURE | 66 => {
            w.set(a);
        }
        op::MOVE | 15 | 17 | 39..=44 | 47 | 48 | op::NOT | 51 | 52 | op::IDIVK => {
            r.set(b);
            w.set(a);
        }
        8 | SETUPVAL | op::JUMPIF | op::JUMPIFNOT | 77..=80 => {
            r.set(a);
        }
        13 | 33..=38 | 45 | 46 | op::IDIV => {
            r.set(b);
            r.set(c);
            w.set(a);
        }
        14 => {
            r.set(a);
            r.set(b);
            r.set(c);
        }
        16 | 18 => {
            r.set(a);
            r.set(b);
        }
        NAMECALL => {
            r.set(b);
            w.set_range(a, a as usize + 2);
        }
        op::CALL | op::CALLFB => {
            r.set(a);
            if b == 0 {
                r.set_range(a.saturating_add(1), max_stack);
            } else if b > 1 {
                r.set_range(a.saturating_add(1), a as usize + b as usize);
            }
            w = call_results(i);
        }
        op::RETURN => {
            if b == 0 {
                r.set_range(a, max_stack);
            } else if b > 1 {
                r.set_range(a, a as usize + b as usize - 1);
            }
        }
        27..=32 => {
            r.set(a);
            if let Some(aux) = i.aux {
                r.set(aux as u8);
            }
        }
        op::CONCAT => {
            r.set_range(b, c as usize + 1);
            w.set(a);
        }
        op::SETLIST => {
            r.set(a);
            if c == 0 {
                r.set_range(b, max_stack);
            } else if c > 1 {
                r.set_range(b, b as usize + c as usize - 1);
            }
        }
        op::FORNPREP | op::FORNLOOP => {
            r.set_range(a, a as usize + 3);
            w.set(a.saturating_add(2));
        }
        op::FORGLOOP => {
            r.set_range(a, a as usize + 3);
            let nvars = (i.aux.unwrap_or(1) & 0xff) as usize;
            w.set(a.saturating_add(2));
            w.set_range(a.saturating_add(3), a as usize + 3 + nvars);
        }
        op::FORGPREP | op::FORGPREP_INEXT | op::FORGPREP_NEXT => {
            r.set_range(a, a as usize + 3);
        }
        op::GETVARARGS => {
            if b > 1 {
                w.set_range(a, a as usize + b as usize - 1);
            }
        }
        op::CAPTURE => {
            if a <= 1 {
                r.set(b);
            }
        }
        op::SUBRK | op::DIVRK => {
            r.set(c);
            w.set(a);
        }
        op::FASTCALL1 | op::FASTCALL2K => {
            r.set(b);
        }
        op::FASTCALL2 => {
            r.set(b);
            if let Some(aux) = i.aux {
                r.set(aux as u8);
            }
        }
        op::FASTCALL3 => {
            r.set(b);
            if let Some(aux) = i.aux {
                r.set((aux & 0xff) as u8);
                r.set(((aux >> 8) & 0xff) as u8);
            }
        }
        _ => {
            r.set_range(0, max_stack);
        }
    }
    (r, w)
}

fn succs(ins: &[Ins], i: usize) -> [Option<usize>; 2] {
    let n = ins.len();
    let next = (i + 1 < n).then_some(i + 1);
    let o = ins[i].op;
    match o {
        op::RETURN => [None, None],
        op::JUMP | op::JUMPBACK | op::JUMPX | op::FORGPREP | op::FORGPREP_INEXT | op::FORGPREP_NEXT => [ins[i].target, None],
        op::LOADB => [if ins[i].c() != 0 { ins[i].target } else { next }, None],
        op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 | op::FASTPCALL => {
            let skip = ins[i].target.and_then(|t| (t + 1 < n).then_some(t + 1));
            [next, skip]
        }
        _ if jump_field(o).is_some() => [next, ins[i].target],
        _ => [next, None],
    }
}

// Registers that may be read before being redefined along some path starting at each instruction.
// fills are the registers given a value just before an instruction (see spoof_proto)
fn compute_live_in(ins: &[Ins], fills: &[RegSet], max_stack: usize) -> Vec<RegSet> {
    let n = ins.len();
    let effects: Vec<(RegSet, RegSet)> = ins.iter().map(|i| reg_effects(i, max_stack)).collect();
    let mut live_in = vec![RegSet::default(); n];
    let mut changed = true;
    while changed {
        changed = false;
        for i in (0..n).rev() {
            let mut out = RegSet::default();
            if matches!(ins[i].op, op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 | op::FASTPCALL) {
                if i + 1 < n {
                    out = out.union(live_in[i + 1]);
                }
                if let Some(t) = ins[i].target
                    && t + 1 < n
                {
                    // Taking the fast path writes the target CALL's result registers before resuming at t + 1
                    out = out.union(live_in[t + 1].minus(call_results(&ins[t])).minus(open_results(&ins[t], max_stack)));
                }
            } else {
                for s in succs(ins, i).into_iter().flatten() {
                    out = out.union(live_in[s]);
                }
            }
            let (r, w) = effects[i];
            let next_in = r.union(out.minus(w).minus(open_results(&ins[i], max_stack))).minus(fills[i]);
            if next_in != live_in[i] {
                live_in[i] = next_in;
                changed = true;
            }
        }
    }
    live_in
}

// Registers guaranteed to hold a value written inside this function (and not clobbered by a later
// CALL's frame above CALL.A) on every path reaching each instruction.
fn compute_defined_before(ins: &[Ins], fills: &[RegSet], num_params: u8, max_stack: usize) -> Vec<RegSet> {
    let n = ins.len();
    if n == 0 {
        return Vec::new();
    }
    let effects: Vec<(RegSet, RegSet)> = ins.iter().map(|i| reg_effects(i, max_stack)).collect();
    let mut def_in = vec![RegSet::ALL; n];
    let mut reached = vec![false; n];
    let mut entry = RegSet::default();
    entry.set_range(0, num_params as usize);
    def_in[0] = entry;
    reached[0] = true;

    let mut changed = true;
    while changed {
        changed = false;
        for i in 0..n {
            if !reached[i] {
                continue;
            }
            let cur = def_in[i].union(fills[i]);
            let o = ins[i].op;
            let mut fall = cur;
            if is_call(o) {
                // LOP_CALL runs the callee frame on caller_base[A+1..] and never zeroes it on return
                fall.clear_above(ins[i].a());
            } else if o == op::FORGLOOP {
                // LOP_FORGLOOP invokes the iterator at caller_base[A+3..]
                fall.clear_above(ins[i].a().saturating_add(2));
            }
            fall = fall.union(effects[i].1);

            let mut feed = |dst: usize, val: RegSet| {
                if !reached[dst] {
                    reached[dst] = true;
                    def_in[dst] = val;
                    changed = true;
                } else {
                    let merged = def_in[dst].intersect(val);
                    if merged != def_in[dst] {
                        def_in[dst] = merged;
                        changed = true;
                    }
                }
            };

            if matches!(o, op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 | op::FASTPCALL) {
                if i + 1 < n {
                    feed(i + 1, fall);
                }
                if let Some(t) = ins[i].target
                    && t + 1 < n
                {
                    let skip_val = cur.union(call_results(&ins[t]));
                    feed(t + 1, skip_val);
                }
            } else {
                for s in succs(ins, i).into_iter().flatten() {
                    feed(s, fall);
                }
            }
        }
    }
    for i in 0..n {
        if !reached[i] {
            def_in[i] = RegSet::default();
        }
    }
    def_in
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
    let Func { mut ins, starts, size } = decode(p)?;
    let n = ins.len();
    let mut targeted = vec![false; n];
    for i in &ins {
        if let Some(t) = i.target {
            targeted[t] = true;
        }
    }
    let mut touched = vec![false; n];
    let max_stack = p.max_stack as usize;
    // what a skip leaves undefined gets a value first: an instruction put in front of the fast call
    let mut fills = vec![RegSet::default(); n];
    let mut fill_with = vec![Vec::new(); n];
    let skips = level >= 3 && !off("skips");
    let mut live_in = if skips { compute_live_in(&ins, &fills, max_stack) } else { Vec::new() };
    let mut def_before = if skips { compute_defined_before(&ins, &fills, p.num_params, max_stack) } else { Vec::new() };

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
        if skips && o != op::FASTCALL && rng.chance(75) {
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
            // A skip can leave a register that's read later without a value, or with one a call since
            // has written its frame over: what's there then is whatever another function left on the
            // stack, which no source could say. It gets a value in front of the fast call, where
            // nothing needs what the register holds, or the skip isn't taken
            let missing = |to: usize| live_in.get(to + 1).copied().unwrap_or_default().minus(def_before[k].union(call_results(&ins[to])));
            let fillable = !found.is_empty() && !targeted[k] && spots(&ins).writes[k];
            found.retain(|&to| {
                let m = missing(to);
                m == RegSet::default() || (fillable && m.len() <= 3 && m.intersect(live_in[k + 1]) == RegSet::default())
            });
            if !found.is_empty() {
                let to = *rng.pick(&found);
                if std::env::var_os("ROSETTA_TRACE_SPOOF").is_some() {
                    eprintln!("skip {k} {o}: {call} -> {to}: {:?}", (k..=to).map(|j| ins[j].op).collect::<Vec<_>>());
                }
                let m = missing(to);
                for r in (0..=255u8).filter(|&r| m.has(r)) {
                    let line = ins[k].lines.0;
                    // (more often a number: a program that errors on nil tests nothing after it)
                    fill_with[k].push(if rng.chance(70) { Ins::ad(op::LOADN, r, rng.range(-9, 99) as i16, line) } else { Ins::new(op::LOADNIL, r, 0, 0, line) });
                    counts.fills += 1;
                }
                fills[k] = fills[k].union(m);
                ins[k].target = Some(to);
                counts.skips += 1;
                live_in = compute_live_in(&ins, &fills, max_stack);
                def_before = compute_defined_before(&ins, &fills, p.num_params, max_stack);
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
                        } else if !GC_SENSITIVE_PATHS.contains(&&*path)
                            && let Some((kk, _)) = import_constant(strings, p, other)
                        {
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

    let want = fill_with.iter().map(|f| !f.is_empty()).collect::<Vec<_>>();
    let ins = insert(ins, &want, |k| std::mem::take(&mut fill_with[k]));
    relocate(p, &ins, &starts, size)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::luau::{self, Profile};

    #[test]
    fn skips_never_expose_uninitialized_or_call_clobbered_registers() {
        let src = r#"
local function f(x)
    local a = math.abs(x)
    local b = math.floor(a + 1.5)
    local c = tostring(b)
    print(a, b, c)
    local d = math.sqrt(x * x + 1)
    local e = math.ceil(d)
    return d, e, c
end
print(f(-3.5))
"#;
        for profile in Profile::ALL {
            let bc = luau::compile(src, profile).unwrap();
            let (spoofed, _) = apply_counted(&bc, 4).unwrap();
            let chunk = Chunk::parse(&spoofed).unwrap();
            for p in &chunk.protos {
                let Ok(Func { ins, .. }) = decode(p) else { continue };
                let none = vec![RegSet::default(); ins.len()];
                let live = compute_live_in(&ins, &none, p.max_stack as usize);
                let defs = compute_defined_before(&ins, &none, p.num_params, p.max_stack as usize);
                for (k, i) in ins.iter().enumerate() {
                    if matches!(i.op, op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3)
                        && let Some(to) = i.target
                        && to + 1 < ins.len()
                    {
                        let have = defs[k].union(call_results(&ins[to]));
                        assert!(
                            live[to + 1].is_subset_of(have),
                            "{profile}: skip {k} -> {to} exposes undefined register(s)",
                        );
                    }
                }
            }
        }
    }
}
