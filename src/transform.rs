// The transform tier: rewrites a program's bytecode so it does exactly what it did, but no longer
// looks like what Luau's compiler writes. Decompilers that pattern-match the compiler's shapes
// break; ones that analyze control flow and data flow don't. Every rewrite is seeded by the
// bytecode itself, so every decompiler gets the same bytes, and the round trip runs the result
// before handing it over: a rewrite that changes what the program prints is Rosetta's bug, and
// the program counts for nobody.
//
// Levels (the x in a profile like O2g1+x2), each harder than the last:
// 1. registers past the parameters shifted up, so locals no longer start right after them;
//    no-op instructions and jumps to the next instruction; unreachable junk after the
//    instructions that never fall through. Nothing goes between a call whose results run to
//    the top of the stack and the instruction that takes them
// 2. and those can go there too, and basic blocks are laid out in a shuffled order, glued with
//    jumps. Debug ranges stop meaning anything once blocks move, so locals' names and types go
// 3. and branches that always go one way guard junk: a scratch register loaded with a boolean
//    and tested, or b <= a * a worked out at run time; functions are shuffled in the chunk, and
//    upvalue names go too
// 4. and debug info that lies: names for every register over ranges that mean nothing, picked
//    from keywords, non-identifiers, the globals the program uses and the names decompilers
//    make up, often two live registers under one name; parameters, upvalues and functions get
//    names too, and line info is scrambled
// 5. and control flow no compiler writes: short blocks copied in where something jumps to them
//    (loops rotated, branches that never meet again), returns merged into shared exits, method
//    calls without NAMECALL and comparisons with constants through a scratch register
// 6. and loops with two ways in: in front of a loop's first block, a test of some register
//    either goes on into the loop as before or runs a copy of that block and jumps past it,
//    into the middle of the loop. Both ways do the same thing, but the loop can now be entered
//    at two places, which no amount of if/while/repeat nesting can say (Luau has no goto)
// 7. and data flow no compiler writes: an instruction that only computes a value is split on a
//    test of some register's value, worked out ahead into a scratch register on one way only,
//    then taken from there or computed again on a second test of the same value. The scratch
//    register is defined on one path, read on another, holds values of every type over the
//    function, and is never a local
//
// ROSETTA_TRANSFORM_OFF=shift,insert,multret,junk,nop,jumpnext,blocks,branches,arith,protos,names,lies,
// copies,exits,entries,values
// turns pieces off, and ROSETTA_TRANSFORM_ONLY=a-b rewrites only those functions, to find what
// breaks a program or a decompiler

use std::collections::{BTreeMap, HashMap};

use crate::{
    chunk::{Chunk, Constant, Feedback, Proto},
    rng::Rng,
};

#[path = "spoof.rs"]
pub mod spoof;

pub const LEVELS: u8 = 7;
// Bump when a rewrite changes: the hard tier's fingerprint includes it
pub const VERSION: &str = "transform-8";

mod op {
    pub const NOP: u8 = 0;
    pub const LOADNIL: u8 = 2;
    pub const LOADB: u8 = 3;
    pub const LOADN: u8 = 4;
    pub const LOADK: u8 = 5;
    pub const MOVE: u8 = 6;
    pub const NAMECALL: u8 = 20;
    pub const CALL: u8 = 21;
    pub const RETURN: u8 = 22;
    pub const JUMP: u8 = 23;
    pub const JUMPBACK: u8 = 24;
    pub const JUMPIF: u8 = 25;
    pub const JUMPIFNOT: u8 = 26;
    pub const JUMPIFLE: u8 = 28;
    pub const ADD: u8 = 33;
    pub const SUB: u8 = 34;
    pub const MUL: u8 = 35;
    pub const CONCAT: u8 = 49;
    pub const NOT: u8 = 50;
    pub const SETLIST: u8 = 55;
    pub const FORNPREP: u8 = 56;
    pub const FORNLOOP: u8 = 57;
    pub const FORGLOOP: u8 = 58;
    pub const FORGPREP_INEXT: u8 = 59;
    pub const FASTCALL3: u8 = 60;
    pub const FORGPREP_NEXT: u8 = 61;
    pub const GETVARARGS: u8 = 63;
    pub const PREPVARARGS: u8 = 65;
    pub const JUMPX: u8 = 67;
    pub const FASTCALL: u8 = 68;
    pub const COVERAGE: u8 = 69;
    pub const CAPTURE: u8 = 70;
    pub const SUBRK: u8 = 71;
    pub const DIVRK: u8 = 72;
    pub const FASTCALL1: u8 = 73;
    pub const FASTCALL2: u8 = 74;
    pub const FASTCALL2K: u8 = 75;
    pub const FORGPREP: u8 = 76;
    pub const IDIV: u8 = 81;
    pub const IDIVK: u8 = 82;
    pub const CALLFB: u8 = 87;
    pub const FASTPCALL: u8 = 89;
}

// a call, with or without a feedback slot in its AUX word (from Luau 0.748, any call inside a
// function whose arguments and results are counted has one)
fn is_call(op: u8) -> bool {
    matches!(op, op::CALL | op::CALLFB)
}

// BytecodeUtils.h's getOpLength: these carry an AUX word
fn has_aux(op: u8) -> bool {
    matches!(op, 7 | 8 | 12 | 15 | 16 | 20 | 27..=32 | 53 | 55 | 58 | 60 | 66 | 74 | 75 | 77..=80 | 83..=88 | 90 | 91 | 93 | 94)
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    D,
    E,
    C,
}

// where an instruction keeps a jump, always relative to the word after its first
fn jump_field(op: u8) -> Option<Field> {
    match op {
        23..=32 | 56..=59 | 61 | 76 | 77..=80 => Some(Field::D),
        op::JUMPX => Some(Field::E),
        op::LOADB | op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 | op::FASTPCALL => Some(Field::C),
        _ => None,
    }
}

// (FASTPCALL is pcall's: A says whether the call's results start with the status)
fn is_fastcall(op: u8) -> bool {
    matches!(op, op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 | op::FASTPCALL)
}

// never falls through to the next instruction
fn ends_block(op: u8) -> bool {
    matches!(op, op::JUMP | op::JUMPBACK | op::JUMPX | op::RETURN)
}

// native calls, userdata fast paths and user-defined classes: Rosetta's compiler settings never
// emit them, so they aren't modelled
fn unsupported(op: u8) -> bool {
    op == 62 || (op >= 83 && !matches!(op, op::CALLFB | op::FASTPCALL))
}

#[derive(Clone)]
struct Ins {
    op: u8,
    word: u32,
    aux: Option<u32>,
    // the instruction this one jumps to, by index in the list it's in
    target: Option<usize>,
    // only in a block being inserted: a jump to the block's own instruction at this index, where
    // an index past the block means the instruction the block goes in front of
    local: Option<usize>,
    lines: (i32, i32),
    // the index this instruction had when decoded (None: added since)
    orig: Option<usize>,
}

impl Ins {
    fn new(op: u8, a: u8, b: u8, c: u8, line: i32) -> Ins {
        let word = op as u32 | (a as u32) << 8 | (b as u32) << 16 | (c as u32) << 24;
        Ins { op, word, aux: None, target: None, local: None, lines: (line, line), orig: None }
    }

    fn ad(op: u8, a: u8, d: i16, line: i32) -> Ins {
        let word = op as u32 | (a as u32) << 8 | ((d as u16 as u32) << 16);
        Ins { op, word, aux: None, target: None, local: None, lines: (line, line), orig: None }
    }

    fn jump(op: u8, a: u8, target: usize, line: i32) -> Ins {
        Ins { target: Some(target), ..Ins::new(op, a, 0, 0, line) }
    }

    fn local_jump(op: u8, a: u8, to: usize, line: i32) -> Ins {
        Ins { local: Some(to), ..Ins::new(op, a, 0, 0, line) }
    }

    fn a(&self) -> u8 {
        (self.word >> 8) as u8
    }

    fn b(&self) -> u8 {
        (self.word >> 16) as u8
    }

    fn c(&self) -> u8 {
        (self.word >> 24) as u8
    }

    fn len(&self) -> usize {
        1 + self.aux.is_some() as usize
    }
}

struct Func {
    ins: Vec<Ins>,
    // word pc -> instruction index, as decoded
    starts: HashMap<usize, usize>,
    size: usize,
}

fn decode(p: &Proto) -> Result<Func, String> {
    let code = &p.code;
    let line = |w: usize| p.lines.as_ref().map_or(0, |l| l[w]);
    let mut ins = Vec::new();
    let mut starts = HashMap::new();
    let mut at = Vec::new();
    let mut w = 0;
    while w < code.len() {
        let word = code[w];
        let op = word as u8;
        if unsupported(op) {
            return Err(format!("opcode {op} isn't supported"));
        }
        let aux = if has_aux(op) { Some(*code.get(w + 1).ok_or("an AUX word past the end")?) } else { None };
        starts.insert(w, ins.len());
        at.push(w);
        let lines = (line(w), if aux.is_some() { line(w + 1) } else { line(w) });
        ins.push(Ins { op, word, aux, target: None, local: None, lines, orig: Some(ins.len()) });
        w += 1 + aux.is_some() as usize;
    }
    for k in 0..ins.len() {
        if let Some(field) = jump_field(ins[k].op) {
            let off = match field {
                Field::D => (ins[k].word as i32) >> 16,
                Field::E => (ins[k].word as i32) >> 8,
                Field::C => ins[k].c() as i32,
            };
            let t = at[k] as i64 + 1 + off as i64;
            let t = usize::try_from(t).ok().and_then(|t| starts.get(&t)).ok_or_else(|| format!("the jump at {} lands inside an instruction", at[k]))?;
            ins[k].target = Some(*t);
        }
    }
    Ok(Func { ins, starts, size: code.len() })
}

// lays the instructions out: (words, each word's line, each instruction's pc)
fn encode(ins: &[Ins]) -> Result<(Vec<u32>, Vec<i32>, Vec<usize>), String> {
    let mut at = Vec::with_capacity(ins.len());
    let mut w = 0;
    for i in ins {
        at.push(w);
        w += i.len();
    }
    let mut code = Vec::with_capacity(w);
    let mut lines = Vec::with_capacity(w);
    for (k, i) in ins.iter().enumerate() {
        let mut word = i.word;
        if let Some(t) = i.target {
            let off = at[t] as i64 - (at[k] as i64 + 1);
            word = match jump_field(i.op).ok_or("a target on an instruction that doesn't jump")? {
                Field::D if (i16::MIN as i64..=i16::MAX as i64).contains(&off) => (word & 0xffff) | ((off as i16 as u16 as u32) << 16),
                Field::E if (-(1i64 << 23)..(1i64 << 23)).contains(&off) => (word & 0xff) | ((off as i32 as u32) << 8),
                Field::C if (0..=255).contains(&off) => (word & 0x00ff_ffff) | ((off as u32) << 24),
                _ => return Err(format!("a jump of {off} doesn't fit")),
            };
        }
        code.push(word);
        lines.push(i.lines.0);
        if let Some(aux) = i.aux {
            code.push(aux);
            lines.push(i.lines.1);
        }
    }
    Ok((code, lines, at))
}

// Where a rewrite may put instructions of its own, as "before instruction k". plain: anything
// that writes no register. writes: also a scratch register, which isn't safe while a call's or
// a vararg's results run to the top of the stack (they may reach past the frame's registers)
struct Spots {
    plain: Vec<bool>,
    writes: Vec<bool>,
}

fn spots(ins: &[Ins]) -> Spots {
    let n = ins.len();
    let mut plain = vec![true; n + 1];
    // (the function's first instruction may be PREPVARARGS, which has to stay first)
    plain[0] = false;
    let mut writes = vec![true; n + 1];
    let mut open = false;
    for k in 0..n {
        let i = &ins[k];
        // the captures that follow a closure, and the call that follows NAMECALL
        if i.op == op::CAPTURE || (k > 0 && ins[k - 1].op == op::NAMECALL) {
            plain[k] = false;
        }
        // from a fast call to its fallback call, inclusive
        if is_fastcall(i.op)
            && let Some(t) = i.target
        {
            for p in k + 1..=t.min(n) {
                plain[p] = false;
            }
        }
        if open {
            writes[k] = false;
        }
        let consumes = (is_call(i.op) && i.b() == 0) || matches!(i.op, op::RETURN if i.b() == 0) || matches!(i.op, op::SETLIST if i.c() == 0);
        let produces = (is_call(i.op) && i.c() == 0) || matches!(i.op, op::GETVARARGS if i.b() == 0);
        if consumes {
            open = false;
        }
        if produces {
            open = true;
        }
    }
    for k in 0..=n {
        writes[k] &= plain[k];
    }
    Spots { plain, writes }
}

// a few instructions that never run: they read and write real registers, jump into the real
// code and return, so they look like code
fn junk(rng: &mut Rng, regs: u8, consts: &[usize], targets: &[usize], line: i32) -> Vec<Ins> {
    let reg = |rng: &mut Rng| rng.below(regs.max(1) as usize) as u8;
    let mut out = Vec::new();
    for _ in 0..rng.range(1, 4) {
        let i = match rng.below(8) {
            0 => Ins::ad(op::LOADN, reg(rng), rng.range(-50, 50) as i16, line),
            1 if !consts.is_empty() => Ins::ad(op::LOADK, reg(rng), *rng.pick(consts) as i16, line),
            2 => Ins::new(op::MOVE, reg(rng), reg(rng), 0, line),
            3 => Ins::new(*rng.pick(&[op::ADD, op::SUB, op::MUL]), reg(rng), reg(rng), reg(rng), line),
            4 => Ins::new(op::NOT, reg(rng), reg(rng), 0, line),
            5 => Ins::new(op::LOADNIL, reg(rng), 0, 0, line),
            6 if !targets.is_empty() => Ins::jump(*rng.pick(&[op::JUMPIF, op::JUMPIFNOT]), reg(rng), *rng.pick(targets), line),
            // (C = 0: a LOADB that skips nothing)
            _ => Ins::new(op::LOADB, reg(rng), rng.below(2) as u8, 0, line),
        };
        out.push(i);
    }
    if !targets.is_empty() && rng.chance(50) {
        out.push(Ins::jump(op::JUMP, 0, *rng.pick(targets), line));
    } else {
        out.push(Ins::new(op::RETURN, 0, 1, 0, line));
    }
    out
}

// Inserts make(k) in front of every instruction k that want names. The original instructions'
// jumps keep their targets (the same instructions); an inserted one names an original by target
// or one of its own block's by local
fn insert(ins: Vec<Ins>, want: &[bool], mut make: impl FnMut(usize) -> Vec<Ins>) -> Vec<Ins> {
    enum Fix {
        Orig(usize),
        At(usize),
    }
    let n = ins.len();
    let mut out = Vec::with_capacity(n * 2);
    let mut fixes = Vec::new();
    let mut index = vec![0; n + 1];
    for (k, i) in ins.into_iter().enumerate() {
        if want[k] {
            let block = make(k);
            let (start, len) = (out.len(), block.len());
            for mut b in block {
                if let Some(l) = b.local.take() {
                    fixes.push((out.len(), if l >= len { Fix::Orig(k) } else { Fix::At(start + l) }));
                } else if let Some(t) = b.target {
                    fixes.push((out.len(), Fix::Orig(t)));
                }
                out.push(b);
            }
        }
        index[k] = out.len();
        if let Some(t) = i.target {
            fixes.push((out.len(), Fix::Orig(t)));
        }
        out.push(i);
    }
    index[n] = out.len();
    for (at, fix) in fixes {
        out[at].target = Some(match fix {
            Fix::Orig(t) => index[t],
            Fix::At(p) => p,
        });
    }
    out
}

// The registers an instruction names (bit offsets in its word, and in its AUX word), and the run
// of registers it reaches from its first one: (first, how many; -1 for "to the top")
#[allow(clippy::type_complexity)]
fn reg_fields(i: &Ins) -> (Vec<u32>, Vec<u32>, Option<(u8, i32)>) {
    let (a, b, c) = (8, 16, 24);
    let o = i.op;
    let mut main = Vec::new();
    let mut aux = Vec::new();
    // A is a register except where it's an id, a flag or unused
    let a_is_reg = !matches!(
        o,
        op::NOP | 1 | op::JUMP | op::JUMPBACK | op::PREPVARARGS | op::JUMPX | op::COVERAGE | op::CAPTURE | op::FASTCALL | op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 | op::FASTPCALL
    );
    if a_is_reg {
        main.push(a);
    }
    match o {
        op::MOVE | 13..=18 | op::NAMECALL | 39..=44 | op::IDIVK | 47 | 48 | 50..=52 | op::SETLIST => main.push(b),
        33..=38 | op::IDIV | 45 | 46 | op::CONCAT => main.extend([b, c]),
        op::SUBRK | op::DIVRK => main.push(c),
        op::FASTCALL1 | op::FASTCALL2 | op::FASTCALL2K | op::FASTCALL3 => main.push(b),
        // a captured value or reference (not an upvalue)
        op::CAPTURE if i.a() <= 1 => main.push(b),
        _ => {}
    }
    // GETTABLE and SETTABLE (13, 14) also index with a register
    if matches!(o, 13 | 14) {
        main.push(c);
    }
    match o {
        27..=32 | op::FASTCALL2 => aux.push(0),
        op::FASTCALL3 => aux.extend([0, 8]),
        _ => {}
    }
    let range = match o {
        op::CALL | op::CALLFB => {
            let (b, c) = (i.b() as i32, i.c() as i32);
            if b == 0 || c == 0 { Some((i.a(), -1)) } else { Some((i.a(), (b - 1).max(c - 1) + 1)) }
        }
        op::RETURN | op::GETVARARGS => Some((i.a(), if i.b() == 0 { -1 } else { i.b() as i32 - 1 })),
        op::SETLIST => Some((i.b(), if i.c() == 0 { -1 } else { i.c() as i32 - 1 })),
        op::CONCAT => Some((i.b(), i.c() as i32 - i.b() as i32 + 1)),
        op::NAMECALL => Some((i.a(), 2)),
        op::FORNPREP | op::FORNLOOP => Some((i.a(), 3)),
        op::FORGLOOP => Some((i.a(), 3 + (i.aux.unwrap_or(1) & 0xff) as i32)),
        op::FORGPREP | op::FORGPREP_INEXT | op::FORGPREP_NEXT => Some((i.a(), 5)),
        _ => None,
    };
    (main, aux, range)
}

// whether every run of registers an instruction reaches stays clear of the parameters, which
// can't move: a run that starts among them and reaches past them can't come apart
fn runs_clear_params(ins: &[Ins], np: u8) -> bool {
    ins.iter().all(|i| match reg_fields(i) {
        (_, _, Some((start, count))) => start >= np || (count >= 0 && start as i32 + count <= np as i32),
        _ => true,
    })
}

// renames every register through map (parameters always map to themselves)
fn remap_registers(ins: &mut [Ins], p: &mut Proto, map: &[u8]) {
    for i in ins.iter_mut() {
        let (main, aux, _) = reg_fields(i);
        for s in main {
            let r = (i.word >> s) as u8;
            i.word = (i.word & !(0xff << s)) | (map[r as usize] as u32) << s;
        }
        if let Some(mut x) = i.aux {
            for s in aux {
                let r = (x >> s) as u8;
                x = (x & !(0xff << s)) | (map[r as usize] as u32) << s;
            }
            i.aux = Some(x);
        }
    }
    if let Some(d) = &mut p.debug {
        for l in &mut d.locals {
            l.reg = map[l.reg as usize];
        }
    }
    if let Some(t) = &mut p.types {
        for l in &mut t.locals {
            l.reg = map[l.reg as usize];
        }
    }
}

// moves every register past the parameters up by k
fn shift_registers(ins: &mut [Ins], p: &mut Proto, k: u8) -> bool {
    let np = p.num_params;
    if k == 0 || p.max_stack as u32 + k as u32 > 240 || !runs_clear_params(ins, np) {
        return false;
    }
    let map = (0..=255u32).map(|r| if (r as u8) < np { r as u8 } else { (r + k as u32).min(255) as u8 }).collect::<Vec<_>>();
    remap_registers(ins, p, &map);
    p.max_stack += k;
    true
}

// Renumbers the registers past the parameters in a shuffled order, so locals no longer sit in
// the order they were declared. What has to hold still does: a run of registers an instruction
// reaches (call arguments, results, loop state, a concatenation) moves as one; CLOSEUPVALS A
// closes everything from A up, and a call overwrites everything from its A up, so nothing
// crosses either; and from the first register a result list runs to the top from, nothing moves
fn permute_registers(ins: &mut [Ins], p: &mut Proto, rng: &mut Rng) -> bool {
    let np = p.num_params as usize;
    let top = p.max_stack as usize;
    if top <= np + 1 || !runs_clear_params(ins, np as u8) {
        return false;
    }
    let mut cuts = vec![np, top];
    let mut runs = Vec::new();
    let mut fixed_from = top;
    for i in ins.iter() {
        // CLOSEUPVALS closes from A up; a call's frame (and an iterator's, a concatenation's
        // metamethod's) overwrites everything above its first register: nothing live may cross
        // either
        if matches!(i.op, 11 | op::CALL | op::CALLFB | op::FORGLOOP | op::FORGPREP | op::FORGPREP_INEXT | op::FORGPREP_NEXT) {
            cuts.push(i.a() as usize);
        }
        if i.op == op::CONCAT {
            cuts.push(i.b() as usize);
        }
        if let (_, _, Some((start, count))) = reg_fields(i) {
            let start = start as usize;
            if count < 0 {
                fixed_from = fixed_from.min(start);
            } else if count > 1 {
                runs.push((start, (start + count as usize).min(top)));
            }
        }
    }
    cuts.push(fixed_from);
    cuts.retain(|&c| c >= np && c <= top);
    cuts.sort_unstable();
    cuts.dedup();
    // a run across a cut would have to come apart
    if runs.iter().any(|&(s, e)| cuts.iter().any(|&c| c > s && c < e)) {
        return false;
    }
    let mut map = (0..=255u8).collect::<Vec<_>>();
    for w in cuts.windows(2) {
        let (lo, hi) = (w[0], w[1]);
        if lo >= fixed_from || hi - lo < 2 {
            continue;
        }
        // units: runs merged where they overlap, and every other register on its own
        let mut spans = runs.iter().copied().filter(|&(s, _)| s >= lo && s < hi).collect::<Vec<_>>();
        spans.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (s, e) in spans {
            match merged.last_mut() {
                Some(last) if s < last.1 => last.1 = last.1.max(e),
                _ => merged.push((s, e)),
            }
        }
        let mut units: Vec<Vec<usize>> = Vec::new();
        let mut r = lo;
        let mut m = merged.iter().peekable();
        while r < hi {
            match m.peek() {
                Some(&&(s, e)) if s == r => {
                    units.push((s..e.min(hi)).collect());
                    r = e.min(hi);
                    m.next();
                }
                _ => {
                    units.push(vec![r]);
                    r += 1;
                }
            }
        }
        for k in (1..units.len()).rev() {
            units.swap(k, rng.below(k + 1));
        }
        let mut next = lo;
        for u in &units {
            for &r in u {
                map[r] = next as u8;
                next += 1;
            }
        }
    }
    if std::env::var_os("ROSETTA_TRACE_TRANSFORM").is_some() {
        eprintln!("permute np={np} top={top} cuts={cuts:?} runs={runs:?} map={:?}", &map[..top]);
    }
    // CLOSEUPVALS A closes every register from A up, so it names a boundary, not a register:
    // renumbered like one, it would close from wherever A's own value landed and leave captured
    // locals shuffled below that open. A is a cut, so the registers from A up still map onto
    // themselves, and A itself stays put
    let closes = ins.iter().map(|i| (i.op == 11).then(|| i.a())).collect::<Vec<_>>();
    remap_registers(ins, p, &map);
    for (i, a) in ins.iter_mut().zip(closes) {
        if let Some(a) = a {
            i.word = (i.word & !0xff00) | (a as u32) << 8;
        }
    }
    true
}

// the index of constant c, added if it isn't there, for LOADK (which takes up to 32767)
fn constant(p: &mut Proto, c: Constant) -> Option<u16> {
    let k = match p.constants.iter().position(|x| *x == c) {
        Some(k) => k,
        None => {
            p.constants.push(c);
            p.constants.len() - 1
        }
    };
    (k < 32768).then_some(k as u16)
}

// Swaps instructions for others that do the same: JUMP for JUMPX, a conditional jump for its
// opposite over a JUMP, MOVE for AND or OR of a register with itself, LOADN, LOADNIL and LOADB
// for LOADK, arithmetic with a constant (but x ^ k) for LOADK into a scratch register and the
// register form, and GETIMPORT for GETGLOBAL and a GETTABLEKS per name. From level 5 (deep), a
// method call without NAMECALL (self moved, the method looked up from it: calling a missing
// method words its error differently, which luau.rs's normalize evens out), and a comparison with
// a constant as the constant loaded into a scratch register and compared with JUMPIFEQ or
// JUMPIFNOTEQ (no __eq can run: one side is never a table or userdata)
fn substitute(ins: Vec<Ins>, p: &mut Proto, rng: &mut Rng, scratch: Option<u8>, deep: bool) -> Vec<Ins> {
    let s = spots(&ins);
    let mut picks = Vec::with_capacity(ins.len());
    for k in 0..ins.len() {
        picks.push(s.plain[k] && rng.chance(35));
    }
    let mut r = Rng::new(rng.next());
    let num = |n: f64| Constant::Number(n.to_bits());
    replace(ins, |k, i| {
        if !picks[k] {
            return None;
        }
        let line = i.lines.0;
        let (a, b, c) = (i.a(), i.b(), i.c());
        match i.op {
            op::JUMP => Some(vec![Ins { target: i.target, ..Ins::new(op::JUMPX, 0, 0, 0, line) }]),
            op::JUMPIF | op::JUMPIFNOT => {
                let flip = if i.op == op::JUMPIF { op::JUMPIFNOT } else { op::JUMPIF };
                Some(vec![Ins::local_jump(flip, a, 2, line), Ins { target: i.target, ..Ins::new(op::JUMP, 0, 0, 0, line) }])
            }
            op::MOVE => Some(vec![Ins::new(if r.chance(50) { 45 } else { 46 }, a, b, b, line)]),
            op::LOADN => {
                let d = ((i.word as i32) >> 16) as f64;
                constant(p, num(d)).map(|k| vec![Ins::ad(op::LOADK, a, k as i16, line)])
            }
            op::LOADNIL => constant(p, Constant::Nil).map(|k| vec![Ins::ad(op::LOADK, a, k as i16, line)]),
            op::LOADB if c == 0 => constant(p, Constant::Boolean(b)).map(|k| vec![Ins::ad(op::LOADK, a, k as i16, line)]),
            // ADDK..MODK, IDIVK: R(A) = R(B) op K(C). Not POWK: with a constant 2 or 3 the VM
            // multiplies (x * x * x), where POW calls pow(), and the last digits differ
            39..=43 | op::IDIVK if s.writes[k] => {
                let sc = scratch?;
                let reg_op = if i.op == op::IDIVK { op::IDIV } else { i.op - 6 };
                Some(vec![Ins::ad(op::LOADK, sc, c as i16, line), Ins::new(reg_op, a, b, sc, line)])
            }
            // SUBRK, DIVRK: R(A) = K(B) op R(C)
            op::SUBRK | op::DIVRK if s.writes[k] => {
                let sc = scratch?;
                let reg_op = if i.op == op::SUBRK { op::SUB } else { 36 };
                Some(vec![Ins::ad(op::LOADK, sc, b as i16, line), Ins::new(reg_op, a, sc, c, line)])
            }
            // GETIMPORT A, D, aux: up to three names, each a string constant
            12 => {
                let id = i.aux?;
                let count = (id >> 30) as usize;
                let names = (0..count).map(|j| (id >> (20 - 10 * j)) & 1023).collect::<Vec<_>>();
                if names.iter().any(|&n| !matches!(p.constants.get(n as usize), Some(Constant::String(_)))) {
                    return None;
                }
                let mut out = vec![Ins { aux: Some(names[0]), ..Ins::new(7, a, 0, 0, line) }];
                for &n in &names[1..] {
                    out.push(Ins { aux: Some(n), ..Ins::new(15, a, a, 0, line) });
                }
                Some(out)
            }
            // NAMECALL A, B, K: R(A + 1) = R(B), R(A) = R(B)[K]
            op::NAMECALL if deep => {
                let move_self = Ins::new(op::MOVE, a + 1, b, 0, line);
                Some(vec![move_self, Ins { aux: i.aux, ..Ins::new(15, a, a + 1, 0, line) }])
            }
            // JUMPXEQKNIL, KB, KN, KS: jump if R(A) == the constant, or ~= with AUX's top bit
            77..=80 if deep && s.writes[k] => {
                let sc = scratch?;
                let x = i.aux?;
                let load = match i.op {
                    77 => Ins::new(op::LOADNIL, sc, 0, 0, line),
                    78 => Ins::new(op::LOADB, sc, (x & 1) as u8, 0, line),
                    _ => {
                        let kx = x & 0xff_ffff;
                        if kx >= 32768 {
                            return None;
                        }
                        Ins::ad(op::LOADK, sc, kx as i16, line)
                    }
                };
                let cmp = if x >> 31 == 1 { 30 } else { 27 };
                Some(vec![load, Ins { aux: Some(sc as u32), target: i.target, ..Ins::new(cmp, a, 0, 0, line) }])
            }
            _ => None,
        }
    })
}

// Replaces instruction k with make(k) where that returns Some. The replacement's first
// instruction takes k's place (jumps to k land on it, and it's k for the debug info); in it,
// local targets index the replacement, its length meaning the instruction after k
fn replace(ins: Vec<Ins>, mut make: impl FnMut(usize, &Ins) -> Option<Vec<Ins>>) -> Vec<Ins> {
    enum Fix {
        Orig(usize),
        At(usize),
    }
    let n = ins.len();
    let mut out = Vec::with_capacity(n + n / 4);
    let mut fixes = Vec::new();
    let mut index = vec![0; n + 1];
    for (k, i) in ins.into_iter().enumerate() {
        index[k] = out.len();
        match make(k, &i) {
            Some(block) if !block.is_empty() => {
                let (start, len) = (out.len(), block.len());
                for (j, mut b) in block.into_iter().enumerate() {
                    if j == 0 {
                        b.orig = i.orig;
                    }
                    if let Some(l) = b.local.take() {
                        fixes.push((out.len(), if l >= len { Fix::Orig(k + 1) } else { Fix::At(start + l) }));
                    } else if let Some(t) = b.target {
                        fixes.push((out.len(), Fix::Orig(t)));
                    }
                    out.push(b);
                }
            }
            _ => {
                if let Some(t) = i.target {
                    fixes.push((out.len(), Fix::Orig(t)));
                }
                out.push(i);
            }
        }
    }
    index[n] = out.len();
    for (at, fix) in fixes {
        out[at].target = Some(match fix {
            Fix::Orig(t) => index[t],
            Fix::At(p) => p,
        });
    }
    out
}

// Splits the code into basic blocks and lays them out in a shuffled order, glued with jumps
// where a block used to fall into the next. What has to stay together (a fast call and its
// fallback call, a LOADB and what it skips to, a closure and its captures, NAMECALL and its
// call) moves as one, and the first block stays first: that's where the function starts
fn shuffle_blocks(ins: Vec<Ins>, rng: &mut Rng) -> Vec<Ins> {
    let n = ins.len();
    let mut leader = vec![false; n + 1];
    let mut glued = vec![false; n + 1];
    for (k, i) in ins.iter().enumerate() {
        if let Some(t) = i.target {
            if is_fastcall(i.op) || i.op == op::LOADB {
                for p in k + 1..=t.min(n) {
                    glued[p] = true;
                }
            } else {
                leader[t] = true;
                leader[k + 1] = true;
            }
        }
        if ends_block(i.op) {
            leader[k + 1] = true;
        }
        if i.op == op::CAPTURE || (k > 0 && ins[k - 1].op == op::NAMECALL) {
            glued[k] = true;
        }
    }
    let mut groups = Vec::new();
    let mut start = 0;
    for k in 1..=n {
        if k == n || (leader[k] && !glued[k]) {
            groups.push((start, k));
            start = k;
        }
    }
    if groups.len() < 3 {
        return ins;
    }
    let mut order = (1..groups.len()).collect::<Vec<_>>();
    for k in (1..order.len()).rev() {
        order.swap(k, rng.below(k + 1));
    }
    order.insert(0, 0);
    let mut out = Vec::with_capacity(n + groups.len());
    let mut index = vec![0; n + 1];
    for (pos, &g) in order.iter().enumerate() {
        let (s, e) = groups[g];
        for (k, i) in ins.iter().enumerate().take(e).skip(s) {
            index[k] = out.len();
            out.push(i.clone());
        }
        // falling off the end has to reach what came next before
        let last = &ins[e - 1];
        if e < n && !ends_block(last.op) && order.get(pos + 1) != Some(&(g + 1)) {
            out.push(Ins::jump(op::JUMP, 0, e, last.lines.1));
        }
    }
    index[n] = out.len();
    for i in &mut out {
        if let Some(t) = i.target {
            i.target = Some(index[t]);
        }
    }
    out
}

// Level 5: a jump to a short block becomes a copy of that block, which then goes on wherever the
// block would have. A jump back to a loop's head becomes a copy of the head's test, so the loop is
// rotated and has two tests; a jump to the code after an if/else becomes that code, so the branches
// never meet again. Loop instructions, and anything that must stay at one place (a fast call's
// fallback, a closure's captures), aren't copied
fn duplicate_blocks(ins: Vec<Ins>, rng: &mut Rng) -> Vec<Ins> {
    let n = ins.len();
    let mut leader = vec![false; n + 1];
    let mut glued = vec![false; n + 1];
    leader[0] = true;
    for (k, i) in ins.iter().enumerate() {
        if let Some(t) = i.target {
            if is_fastcall(i.op) || i.op == op::LOADB {
                for p in k + 1..=t.min(n) {
                    glued[p] = true;
                }
            } else {
                leader[t] = true;
                leader[k + 1] = true;
            }
        }
        if ends_block(i.op) {
            leader[k + 1] = true;
        }
        if i.op == op::CAPTURE || (k > 0 && ins[k - 1].op == op::NAMECALL) {
            glued[k] = true;
        }
    }
    // where the block starting at t ends (the next instruction that starts one)
    let end_of = |t: usize| (t + 1..=n).find(|&p| p == n || (leader[p] && !glued[p])).unwrap_or(n);
    let copyable = |i: &Ins| !matches!(i.op, op::FORNPREP | op::FORNLOOP | op::FORGLOOP | op::FORGPREP_INEXT | op::FORGPREP_NEXT | op::FORGPREP | op::PREPVARARGS);
    let picks = (0..n).map(|_| rng.chance(55)).collect::<Vec<_>>();
    replace(ins.clone(), |k, i| {
        if !picks[k] || glued[k] || !matches!(i.op, op::JUMP | op::JUMPBACK | op::JUMPX) {
            return None;
        }
        let t = i.target?;
        if glued[t] {
            return None;
        }
        let e = end_of(t);
        if e - t > 6 || (t..e).contains(&k) || !ins[t..e].iter().all(copyable) {
            return None;
        }
        let mut block = Vec::with_capacity(e - t + 1);
        for b in &ins[t..e] {
            let mut c = Ins { orig: None, local: None, ..b.clone() };
            // jumps inside the block go to the copy's own instructions; the rest keep their
            // targets (a jump to the block's start goes to the original)
            if let Some(to) = b.target
                && to > t
                && to < e
            {
                c.target = None;
                c.local = Some(to - t);
            }
            block.push(c);
        }
        let last = &ins[e - 1];
        if !ends_block(last.op) {
            if e >= n {
                return None;
            }
            block.push(Ins::jump(op::JUMP, 0, e, last.lines.1));
        }
        Some(block)
    })
}

// Level 6: loops with a second way in. For a loop whose first block (from the target of a jump
// back to the next block start) is short, copyable and falls in from the code before it, a block
// goes in front of it: a test of a register picked at random (any value: both ways do the same
// thing, so what it holds doesn't matter, but nothing can work it out ahead of time) that either
// skips to the loop as before or runs a copy of the loop's first block and then jumps to where
// that block went on, inside the loop. The loop is then entered at its head and in its middle,
// an irreducible control flow graph: no structured code has that shape without copying code or
// adding state
fn two_entries(ins: Vec<Ins>, rng: &mut Rng, regs: u8) -> Vec<Ins> {
    let n = ins.len();
    if regs == 0 {
        return ins;
    }
    let mut leader = vec![false; n + 1];
    let mut glued = vec![false; n + 1];
    leader[0] = true;
    for (k, i) in ins.iter().enumerate() {
        if let Some(t) = i.target {
            if is_fastcall(i.op) || i.op == op::LOADB {
                for p in k + 1..=t.min(n) {
                    glued[p] = true;
                }
            } else {
                leader[t] = true;
                leader[k + 1] = true;
            }
        }
        if ends_block(i.op) {
            leader[k + 1] = true;
        }
        if i.op == op::CAPTURE || (k > 0 && ins[k - 1].op == op::NAMECALL) {
            glued[k] = true;
        }
    }
    let end_of = |t: usize| (t + 1..=n).find(|&p| p == n || (leader[p] && !glued[p])).unwrap_or(n);
    let copyable = |i: &Ins| !matches!(i.op, op::FORNPREP | op::FORNLOOP | op::FORGLOOP | op::FORGPREP_INEXT | op::FORGPREP_NEXT | op::FORGPREP | op::PREPVARARGS);
    let s = spots(&ins);
    // each loop head, and the furthest jump back to it
    let mut back: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, i) in ins.iter().enumerate() {
        if let Some(t) = i.target
            && t <= k
            && !is_fastcall(i.op)
            && i.op != op::LOADB
        {
            let b = back.entry(t).or_insert(k);
            *b = (*b).max(k);
        }
    }
    let mut want = vec![false; n];
    let mut ends = vec![0; n];
    for (&h, &b) in &back {
        let e = end_of(h);
        let before = h.checked_sub(1).map(|p| &ins[p]);
        let falls_in = before.is_some_and(|p| !ends_block(p.op) && !matches!(p.op, op::FORGPREP | op::FORGPREP_INEXT | op::FORGPREP_NEXT));
        if falls_in && !glued[h] && !glued[e] && s.writes[h] && e > h && e <= b && e - h <= 8 && ins[h..e].iter().all(copyable) && rng.chance(80) {
            want[h] = true;
            ends[h] = e;
        }
    }
    let mut r = Rng::new(rng.next());
    insert(ins.clone(), &want.iter().copied().chain([false]).collect::<Vec<_>>(), |h| {
        let e = ends[h];
        let line = ins[h].lines.0;
        let reg = r.below(regs as usize) as u8;
        // the usual way in: on to the loop's head (an index past the block)
        let mut block = vec![Ins::local_jump(if r.chance(50) { op::JUMPIFNOT } else { op::JUMPIF }, reg, usize::MAX, line)];
        let start = block.len();
        for c in &ins[h..e] {
            let mut copy = Ins { orig: None, local: None, ..c.clone() };
            if let Some(to) = c.target
                && to > h
                && to < e
            {
                copy.target = None;
                copy.local = Some(start + to - h);
            }
            block.push(copy);
        }
        if !ends_block(ins[e - 1].op) {
            block.push(Ins::jump(op::JUMP, 0, e, ins[e - 1].lines.1));
        }
        block
    })
}

// Level 7: what only computes a value into its A register, and nothing else (no jump, no call,
// nothing glued to it), from the loads to the arithmetic. LOADB only when it doesn't skip
fn pure_dest(i: &Ins) -> bool {
    matches!(i.op, 2 | 4 | 5 | 6 | 7 | 9 | 12 | 13 | 15 | 17 | 33..=52 | op::SUBRK | op::DIVRK | op::IDIV | op::IDIVK) || (i.op == op::LOADB && i.c() == 0)
}

// Level 7: each picked instruction I (A = something) becomes
//     MOVE c R; JUMPIFNOT c +1; I with A = s; JUMPIFNOT c +2; MOVE A s; JUMP +1; I
// so I runs once either way, but on one way its value was worked out early into s, which only
// that way defines. c is a snapshot of a register picked at random (nothing can know which way
// it goes), s is one scratch register shared by every split in the function
fn split_values(ins: Vec<Ins>, rng: &mut Rng, regs: u8, c: u8, scratch: u8) -> Vec<Ins> {
    let n = ins.len();
    let s = spots(&ins);
    let picks = (0..n).map(|k| s.writes[k] && s.writes[k + 1] && pure_dest(&ins[k]) && rng.chance(18)).collect::<Vec<_>>();
    let mut r = Rng::new(rng.next());
    replace(ins, |k, i| {
        if !picks[k] {
            return None;
        }
        let line = i.lines.0;
        // (a LOADB that doesn't skip still decodes with the next instruction as its target: the
        // early copy goes on to the second test instead)
        let early = Ins { orig: None, target: None, word: (i.word & !0xff00) | ((scratch as u32) << 8), ..i.clone() };
        let late = Ins { orig: None, ..i.clone() };
        let from = r.below(regs.max(1) as usize) as u8;
        Some(vec![
            Ins::new(op::MOVE, c, from, 0, line),
            Ins::local_jump(op::JUMPIFNOT, c, 3, line),
            early,
            Ins::local_jump(op::JUMPIFNOT, c, 6, line),
            Ins::new(op::MOVE, i.a(), scratch, 0, line),
            Ins::local_jump(op::JUMP, 0, 7, line),
            late,
        ])
    })
}

// Level 5: returns that are word for word the same become jumps to one of them, so a function
// has one shared exit instead of a return where each return statement was
fn merge_returns(ins: Vec<Ins>, rng: &mut Rng) -> Vec<Ins> {
    // ordered so the rng draws happen in the same order on every run
    let mut first: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, i) in ins.iter().enumerate() {
        if i.op == op::RETURN {
            first.entry(i.word).or_default().push(k);
        }
    }
    let mut to = vec![None; ins.len()];
    for ks in first.values().filter(|ks| ks.len() > 1) {
        let keep = *rng.pick(ks);
        for &k in ks {
            if k != keep && rng.chance(70) {
                to[k] = Some(keep);
            }
        }
    }
    replace(ins, |k, i| to[k].map(|t| vec![Ins { target: Some(t), ..Ins::new(op::JUMP, 0, 0, 0, i.lines.0) }]))
}

fn off(piece: &str) -> bool {
    std::env::var("ROSETTA_TRANSFORM_OFF").is_ok_and(|v| v.split(',').any(|p| p == piece))
}

fn transform_proto(p: &mut Proto, rng: &mut Rng, level: u8) -> Result<(), String> {
    let Func { mut ins, starts, size } = decode(p)?;
    // constants LOADK may load: nil, booleans, numbers, strings and vectors (worked out after
    // substitution, which may add some)
    let consts_of = |p: &Proto| p.constants.iter().enumerate().filter(|(k, c)| *k < 32768 && matches!(c, Constant::Nil | Constant::Boolean(_) | Constant::Number(_) | Constant::String(_) | Constant::Vector(_))).map(|(k, _)| k).collect::<Vec<_>>();

    // registers: shuffled from level 2, then shifted up past the parameters
    let shift = rng.range(1, 6) as u8;
    let mut r = Rng::new(rng.next());
    if level >= 2 && !off("permute") {
        permute_registers(&mut ins, p, &mut r);
    }
    if !off("shift") {
        shift_registers(&mut ins, p, shift);
    }
    // scratch registers past every other: one for substitutions, two for the always-one-way
    // branches, apart so a branch inserted between a substitution's two instructions can't
    // overwrite the value it passes
    let scratch = (level >= 2 && p.max_stack <= 249).then(|| {
        p.max_stack += 3;
        p.max_stack - 3
    });
    // instructions swapped for others that do the same, from level 2
    if level >= 2 && !off("subst") {
        let mut r = Rng::new(rng.next());
        ins = substitute(ins, p, &mut r, scratch, level >= 5);
    }
    let consts = consts_of(p);

    // level 1: no-ops, jumps to the next instruction, and junk after the instructions that never
    // fall through (inside an open result list from level 2)
    let regs = p.max_stack;
    let s = spots(&ins);
    let originals = (0..ins.len()).filter(|&k| s.plain[k]).collect::<Vec<_>>();
    let lines = ins.iter().map(|i| i.lines.0).collect::<Vec<_>>();
    let after_end = (0..ins.len()).map(|k| k > 0 && ends_block(ins[k - 1].op)).collect::<Vec<_>>();
    let want = (0..ins.len()).map(|k| s.plain[k] && rng.chance(if after_end[k] { 60 } else { 25 }) && !off("insert") && (s.writes[k] || (level >= 2 && !off("multret")))).collect::<Vec<_>>();
    let mut r = Rng::new(rng.next());
    ins = insert(ins, &want, |k| {
        let line = lines[k];
        let pick = r.chance(50);
        if after_end[k] {
            if off("junk") { Vec::new() } else { junk(&mut r, regs, &consts, &originals, line) }
        } else if pick {
            if off("nop") { Vec::new() } else { vec![Ins::new(op::NOP, 0, 0, 0, line)] }
        } else if off("jumpnext") {
            Vec::new()
        } else {
            vec![Ins::local_jump(op::JUMP, 0, 1, line)]
        }
    });

    // level 6: loops with a second way in, worked out on the compiler's layout (loop heads are
    // where jumps go back to) before blocks move
    if level >= 6 && !off("entries") {
        let mut r = Rng::new(rng.next());
        let real = scratch.map_or(p.max_stack, |s| s);
        ins = two_entries(ins, &mut r, real);
    }

    // level 7: values worked out early on one way only, in two scratch registers of its own past
    // the others
    if level >= 7 && !off("values") && p.max_stack <= 251 {
        let real = scratch.map_or(p.max_stack, |s| s);
        let at = p.max_stack;
        p.max_stack += 2;
        let mut r = Rng::new(rng.next());
        ins = split_values(ins, &mut r, real, at, at + 1);
    }

    // level 3: branches that always go one way guarding junk, testing scratch registers past
    // every other (blocks move at level 2, below)
    if level >= 3 {
        if let Some(scratch) = scratch.map(|s| s + 1)
            && !off("branches")
        {
            let s = spots(&ins);
            let originals = (0..ins.len()).filter(|&k| s.plain[k]).collect::<Vec<_>>();
            let lines = ins.iter().map(|i| i.lines.0).collect::<Vec<_>>();
            let want = (0..ins.len()).map(|k| s.writes[k] && rng.chance(20)).collect::<Vec<_>>();
            let mut r = Rng::new(rng.next());
            ins = insert(ins, &want, |k| {
                let line = lines[k];
                let mut block = Vec::new();
                if r.chance(60) && !off("arith") {
                    // b <= a * a, always
                    let a = r.range(2, 40);
                    let b = r.range(-60, a * a);
                    block.push(Ins::ad(op::LOADN, scratch, a as i16, line));
                    block.push(Ins::new(op::MUL, scratch, scratch, scratch, line));
                    block.push(Ins::ad(op::LOADN, scratch + 1, b as i16, line));
                    let mut test = Ins::local_jump(op::JUMPIFLE, scratch + 1, usize::MAX, line);
                    test.aux = Some(scratch as u32);
                    block.push(test);
                } else {
                    let truthy = r.chance(50);
                    block.push(Ins::new(op::LOADB, scratch, truthy as u8, 0, line));
                    block.push(Ins::local_jump(if truthy { op::JUMPIF } else { op::JUMPIFNOT }, scratch, usize::MAX, line));
                }
                block.extend(junk(&mut r, scratch, &consts, &originals, line));
                block
            });
        }
    }

    // blocks move last: where a scratch register may be written is worked out in execution
    // order, which is layout order only until they move
    if level >= 2 && !off("blocks") {
        ins = shuffle_blocks(ins, rng);
    }
    // level 5: short blocks copied where something jumps to them, then shared exits (blocks
    // having moved, the copies take the jumps that glue them as well)
    if level >= 5 {
        if !off("copies") {
            let mut r = Rng::new(rng.next());
            ins = duplicate_blocks(ins, &mut r);
        }
        if !off("exits") {
            let mut r = Rng::new(rng.next());
            ins = merge_returns(ins, &mut r);
        }
    }

    // past level 1 the ranges of locals say nothing true any more
    if level >= 2 {
        if let Some(d) = &mut p.debug {
            d.locals.clear();
        }
        if let Some(t) = &mut p.types {
            t.locals.clear();
        }
    }
    relocate(p, &ins, &starts, size)
}

// Lays instructions out as a function's code, and carries along everything of its that names a pc.
// starts and size are the ones it was decoded with
fn relocate(p: &mut Proto, ins: &[Ins], starts: &HashMap<usize, usize>, size: usize) -> Result<(), String> {
    let (code, lines, at) = encode(ins)?;
    let mut moved = HashMap::new();
    for (j, i) in ins.iter().enumerate() {
        if let Some(o) = i.orig {
            moved.insert(o, at[j]);
        }
    }
    let new_pc = |old: usize| -> Result<u32, String> {
        if old == size {
            return Ok(code.len() as u32);
        }
        starts.get(&old).and_then(|k| moved.get(k)).map(|&pc| pc as u32).ok_or_else(|| format!("pc {old} isn't an instruction"))
    };
    if let Some(d) = &mut p.debug {
        for l in &mut d.locals {
            l.start = new_pc(l.start as usize)?;
            l.end = new_pc(l.end as usize)?;
        }
    }
    if let Some(t) = &mut p.types {
        for l in &mut t.locals {
            let start = new_pc(l.start as usize)?;
            let end = new_pc((l.start + l.len) as usize)?;
            l.start = start;
            l.len = end.saturating_sub(start);
        }
    }
    for fb in &mut p.feedback {
        if let Feedback::CallTarget(pc) = fb {
            *pc = new_pc(*pc as usize)?;
        }
    }
    if p.lines.is_some() {
        p.lines = Some(lines);
    }
    p.code = code;
    Ok(())
}

// The code of a chunk that can run: each function reached from the main one's start, along every
// jump and into every function that's created there, with which of its instructions are. The
// compiler leaves functions nothing creates and code nothing reaches in the chunk, and a
// decompiler owes nobody those
fn reachable(chunk: &Chunk) -> Option<Vec<(usize, Func, Vec<bool>)>> {
    let mut seen = vec![false; chunk.protos.len()];
    let mut todo = vec![chunk.main as usize];
    let mut out = Vec::new();
    while let Some(id) = todo.pop() {
        if std::mem::replace(seen.get_mut(id)?, true) {
            continue;
        }
        let p = &chunk.protos[id];
        let f = decode(p).ok()?;
        let mut reached = vec![false; f.ins.len()];
        let mut at = vec![0];
        while let Some(k) = at.pop() {
            if k >= f.ins.len() || std::mem::replace(&mut reached[k], true) {
                continue;
            }
            let i = &f.ins[k];
            at.extend(i.target);
            if !ends_block(i.op) {
                at.push(k + 1);
            }
            let d = (i.word >> 16) as usize;
            match i.op {
                // NEWCLOSURE names a child of the function, DUPCLOSURE a constant
                19 => todo.push(*p.children.get(d)? as usize),
                64 => {
                    let Constant::Closure(f) = p.constants.get(d)? else { return None };
                    todo.push(*f as usize);
                }
                _ => {}
            }
        }
        out.push((id, f, reached));
    }
    Some(out)
}

// What a program is built out of, over the code that can run
pub fn structure(bytecode: &[u8]) -> Option<crate::bytecode::Structure> {
    let chunk = Chunk::parse(bytecode).ok()?;
    let mut s = crate::bytecode::Structure::default();
    for (_, f, reached) in reachable(&chunk)? {
        for (i, _) in f.ins.iter().zip(&reached).filter(|(_, r)| **r) {
            match i.op {
                op::FORNPREP => s.numeric += 1,
                op::FORGPREP | op::FORGPREP_INEXT | op::FORGPREP_NEXT => s.generic += 1,
                op::NAMECALL => s.methods += 1,
                19 | 64 => s.functions += 1,
                _ => {}
            }
        }
    }
    Some(s)
}

// Each function's type information, in chunk order, of the ones that can run: (parameter types,
// upvalue types), as the bytecode encodes them (Luau's LuauBytecodeType: 15 is any, 128 marks an
// optional)
pub fn signatures(bytecode: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let chunk = Chunk::parse(bytecode).ok()?;
    let mut ids = reachable(&chunk)?.into_iter().map(|(id, ..)| id).collect::<Vec<_>>();
    ids.sort_unstable();
    let types = |id: usize| chunk.protos[id].types.as_ref();
    Some(ids.into_iter().map(|id| types(id).map_or((Vec::new(), Vec::new()), |t| (t.function.get(2..).unwrap_or_default().to_vec(), t.upvalues.clone()))).collect())
}

// The names of the locals and upvalues in a chunk's debug info, of the ones code that can run is
// in the range of (None: a version this can't read)
pub fn local_names(bytecode: &[u8]) -> Option<std::collections::BTreeSet<String>> {
    let chunk = Chunk::parse(bytecode).ok()?;
    let mut names = std::collections::BTreeSet::new();
    for (id, f, reached) in reachable(&chunk)? {
        let Some(d) = &chunk.protos[id].debug else { continue };
        let runs = |l: &&crate::chunk::LocalVar| f.starts.iter().any(|(&pc, &k)| reached[k] && (l.start as usize..l.end as usize).contains(&pc));
        for id in d.locals.iter().filter(runs).map(|l| l.name).chain(d.upvalues.iter().copied()) {
            // (string ids count from 1; 0 is no name)
            if let Some(name) = (id as usize).checked_sub(1).and_then(|k| chunk.strings.get(k)) {
                names.insert(String::from_utf8_lossy(name).into_owned());
            }
        }
    }
    Some(names)
}

// Rewrites a chunk at a level from 1 to LEVELS. A function the rewrite can't handle stays as
// it was
pub fn apply(bytecode: &[u8], level: u8) -> Result<Vec<u8>, String> {
    apply_counted(bytecode, level).map(|(b, _, _)| b)
}

// Reads rewritten bytecode back and checks what the VM would trust blindly: every opcode is
// one Luau has, every jump lands on an instruction, and every function's code is followed to
// its end without falling off it
pub fn verify(bytecode: &[u8]) -> Result<(), String> {
    let chunk = Chunk::parse(bytecode)?;
    for (id, p) in chunk.protos.iter().enumerate() {
        let f = decode(p).map_err(|e| format!("function {id}: {e}"))?;
        for (k, i) in f.ins.iter().enumerate() {
            if i.op > 94 {
                return Err(format!("function {id}: opcode {} at instruction {k}", i.op));
            }
            if is_fastcall(i.op) && i.target.is_some_and(|t| f.ins[t].op != op::CALL) {
                return Err(format!("function {id}: the fast call at instruction {k} doesn't skip to a CALL"));
            }
            if i.op == op::NAMECALL && f.ins.get(k + 1).is_none_or(|c| !is_call(c.op)) {
                return Err(format!("function {id}: NAMECALL at {k} isn't followed by CALL"));
            }
        }
        if f.ins.last().is_some_and(|i| !ends_block(i.op)) {
            return Err(format!("function {id}: the last instruction falls off the end"));
        }
    }
    Ok(())
}

// apply, and how many of the chunk's functions it rewrote out of how many
pub fn apply_counted(bytecode: &[u8], level: u8) -> Result<(Vec<u8>, usize, usize), String> {
    let mut chunk = Chunk::parse(bytecode)?;
    let mut done = 0;
    // seeded by the program itself: the same bytes for every decompiler, every run
    let mut seed: u64 = 0xcbf2_9ce4_8422_2325 ^ level as u64;
    for &b in bytecode {
        seed = (seed ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    let mut rng = Rng::new(seed);
    // ROSETTA_TRANSFORM_ONLY=a-b rewrites only those functions (to find which one breaks)
    let only = std::env::var("ROSETTA_TRANSFORM_ONLY").ok().and_then(|v| {
        let (a, b) = v.split_once('-').unwrap_or((&v, &v));
        Some(a.parse::<usize>().ok()?..=b.parse::<usize>().ok()?)
    });
    for (id, p) in chunk.protos.iter_mut().enumerate() {
        let mut copy = p.clone();
        let mut r = Rng::new(rng.next());
        if only.as_ref().is_some_and(|o| !o.contains(&id)) {
            continue;
        }
        match transform_proto(&mut copy, &mut r, level) {
            Ok(()) => {
                *p = copy;
                done += 1;
            }
            Err(e) => {
                if std::env::var_os("ROSETTA_TRACE_TRANSFORM").is_some() {
                    eprintln!("transform: a function stays as it was: {e}");
                }
            }
        }
    }
    if level >= 3 {
        if !off("protos") {
            shuffle_protos(&mut chunk, &mut rng);
        }
        for p in chunk.protos.iter_mut().filter(|_| !off("names")) {
            if let Some(d) = &mut p.debug {
                d.upvalues.clear();
                if d.locals.is_empty() {
                    p.debug = None;
                }
            }
        }
    }
    if level >= 4 && !off("lies") {
        lie(&mut chunk, &mut rng);
    }
    Ok((chunk.write(), done, chunk.protos.len()))
}

// names a decompiler can't take at face value: keywords, ones that aren't identifiers at all,
// the globals and libraries a program reaches for, and the names decompilers make up for
// locals they can't name
const LIES: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    "", "1st", "two words", "a-b", "a.b", "a:b", "x[1]", "--", "\"", "café", "_G.x", "...",
    "print", "error", "pcall", "type", "typeof", "tostring", "tonumber", "select", "next", "pairs", "ipairs", "setmetatable", "getmetatable", "rawget", "rawset", "getfenv", "unpack", "assert",
    "table", "string", "math", "coroutine", "buffer", "bit32", "utf8", "vector", "_G", "_ENV", "_VERSION", "self",
    "v0", "v1", "v2", "v3", "l_1", "l_2", "var0", "var1", "arg0", "arg1", "upval0", "upvalue0", "a", "b", "i", "k", "v", "_", "f", "t", "x",
];

// level 4: debug info that lies, on top of level 3 having thrown the real names away. Every
// register gets local entries with names from LIES or from the chunk's own strings, over ranges
// that have nothing to do with where it really holds a value, two registers often share a name
// while both are live, parameters and upvalues get names too, named functions get new ones, and
// line info is scrambled. None of it changes what the program does (only debug.info and
// tracebacks read any of it, and the round trip checks the rewrite still does the same thing),
// so a decompiler that trusts it blindly gives back code that doesn't compile or means
// something else
fn lie(chunk: &mut Chunk, rng: &mut Rng) {
    // the chunk's identifier-like strings: globals, fields, method names
    let mut pool = chunk
        .strings
        .iter()
        .filter_map(|s| std::str::from_utf8(s).ok())
        .filter(|s| !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()) && !s.as_bytes()[0].is_ascii_digit())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    pool.sort();
    pool.dedup();
    pool.extend(LIES.iter().map(|s| s.to_string()));
    let mut index = chunk.strings.iter().enumerate().map(|(k, s)| (s.clone(), k as u32 + 1)).collect::<HashMap<_, _>>();
    let mut intern = |chunk: &mut Chunk, name: &str| -> u32 {
        *index.entry(name.as_bytes().to_vec()).or_insert_with(|| {
            chunk.strings.push(name.as_bytes().to_vec());
            chunk.strings.len() as u32
        })
    };
    for id in 0..chunk.protos.len() {
        let mut r = Rng::new(rng.next());
        let p = &chunk.protos[id];
        // where instructions start, so no range starts or ends inside one's AUX word
        let mut starts = Vec::new();
        let mut pc = 0;
        while pc < p.code.len() {
            starts.push(pc as u32);
            pc += if has_aux(p.code[pc] as u8) { 2 } else { 1 };
        }
        let n = p.code.len() as u32;
        if starts.is_empty() {
            continue;
        }
        let (params, regs, ups) = (p.num_params, p.max_stack, p.num_upvalues);
        let mut locals = Vec::new();
        for reg in 0..regs {
            if reg < params {
                // a parameter is live from the first instruction to the last
                locals.push((0, n, reg, r.pick(&pool).clone()));
                continue;
            }
            for _ in 0..r.range(0, 3) {
                let s = r.below(starts.len());
                let start = starts[s];
                let end = starts.get(s + 1 + r.below(starts.len() - s)).copied().unwrap_or(n);
                let name = r.pick(&pool).clone();
                // and now and then another register goes by the same name at the same time
                if regs > 1 && r.chance(30) {
                    let other = (reg + 1 + r.below(regs as usize - 1) as u8) % regs;
                    locals.push((start, end, other, name.clone()));
                }
                locals.push((start, end, reg, name));
            }
        }
        // in the order the compiler writes them
        locals.sort_by_key(|l| (l.0, l.2));
        let locals = locals.into_iter().map(|(start, end, reg, name)| crate::chunk::LocalVar { name: intern(chunk, &name), start, end, reg }).collect::<Vec<_>>();
        let upvalues = (0..ups).map(|_| r.pick(&pool).clone()).collect::<Vec<_>>();
        let upvalues = upvalues.iter().map(|name| intern(chunk, name)).collect::<Vec<_>>();
        let rename = (chunk.protos[id].debug_name != 0 || r.chance(30)) && id as u32 != chunk.main;
        let debug_name = rename.then(|| r.pick(&pool).clone()).map(|name| intern(chunk, &name));
        let p = &mut chunk.protos[id];
        p.debug = Some(crate::chunk::Debug { locals, upvalues });
        if let Some(name) = debug_name {
            p.debug_name = name;
        }
        if let Some(lines) = &mut p.lines {
            for line in lines.iter_mut() {
                *line = r.range(1, 40000) as i32;
            }
            p.line_defined = r.range(1, 40000) as u32;
        }
    }
}

// a new order for the functions in the chunk, each still after the ones it makes closures of
fn shuffle_protos(chunk: &mut Chunk, rng: &mut Rng) {
    let n = chunk.protos.len();
    let mut parents = vec![Vec::new(); n];
    let mut pending = vec![0usize; n];
    for (i, p) in chunk.protos.iter().enumerate() {
        let mut kids = p.children.clone();
        for c in &p.constants {
            if let Constant::Closure(id) = c {
                kids.push(*id);
            }
        }
        kids.sort_unstable();
        kids.dedup();
        for &c in &kids {
            parents[c as usize].push(i);
        }
        pending[i] = kids.len();
    }
    let mut ready = (0..n).filter(|&i| pending[i] == 0).collect::<Vec<_>>();
    let mut order = Vec::with_capacity(n);
    while !ready.is_empty() {
        let i = ready.swap_remove(rng.below(ready.len()));
        order.push(i);
        for &p in &parents[i] {
            pending[p] -= 1;
            if pending[p] == 0 {
                ready.push(p);
            }
        }
    }
    if order.len() != n {
        return;
    }
    let mut new_id = vec![0u32; n];
    for (pos, &old) in order.iter().enumerate() {
        new_id[old] = pos as u32;
    }
    let mut protos = order.iter().map(|&i| chunk.protos[i].clone()).collect::<Vec<_>>();
    for p in &mut protos {
        for c in &mut p.children {
            *c = new_id[*c as usize];
        }
        for k in &mut p.constants {
            if let Constant::Closure(id) = k {
                *id = new_id[*id as usize];
            }
        }
    }
    chunk.protos = protos;
    chunk.main = new_id[chunk.main as usize];
}
