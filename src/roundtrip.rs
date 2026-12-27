use serde::Serialize;

use crate::{
    decompiler::Decompiler,
    luau::{self, Ending, Library, Observation, Profile},
    quality::{self, Quality},
    transform,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Pass,
    // the input itself didn't compile or ran out of steps, so it says nothing about the decompiler
    Unusable,
    // the decompiler declined, saying the input is unsupported: no output, but no wrong one
    Refused,
    DecompileFailed,
    RecompileFailed,
    Mismatch,
    // the output does what the original does, but what the profile also asks for didn't come back:
    // the types, or source that reads like the original's
    Missed,
    // the suite doesn't run this program at this profile (see bench::not_run)
    NotRun,
}

impl Kind {
    pub fn is_failure(self) -> bool {
        matches!(self, Kind::DecompileFailed | Kind::RecompileFailed | Kind::Mismatch | Kind::Missed)
    }

    // whether a round trip that ended this way counts at all
    pub fn counts(self) -> bool {
        !matches!(self, Kind::Unusable | Kind::NotRun)
    }
}

pub struct Verdict {
    pub kind: Kind,
    pub detail: String,
    pub output: Option<String>,
    pub want: Option<Observation>,
    pub got: Option<Observation>,
    // only on a pass
    pub quality: Option<Quality>,
    // only on a pass: whether the output also made the same calls that change things, in the same
    // order with the same arguments, and if not, where they part ways
    pub calls: Option<Result<(), String>>,
    // only on a pass decompiled twice: whether the second output was the same text, and if not,
    // where it differs (a second output that differs and is wrong makes the verdict a failure)
    pub stable: Option<Result<(), String>>,
}

impl Verdict {
    pub fn new(kind: Kind, detail: impl Into<String>) -> Verdict {
        Verdict { kind, detail: detail.into(), output: None, want: None, got: None, quality: None, calls: None, stable: None }
    }
}

// how the detail of a failure starts when only the second output was wrong
pub const AGAIN: &str = "decompiled again, other output";

// The reference is the original bytecode's behavior, never the source text: the output
// has to recompile, at the same profile, into something that prints the same thing. A library
// case's spec runs after the program both times
pub fn check(source: &str, library: Option<&Library>, profile: Profile, decompiler: &dyn Decompiler) -> Verdict {
    check_with(source, library, profile, decompiler, false)
}

// check, and with twice, a pass is decompiled a second time: a decompiler whose output changes
// from run to run has to be right every time, so a second output that's wrong makes it a failure.
// One that's right but different only shows in `stable`. A second decompile that fails or refuses
// isn't held against it (a web API's hiccup looks the same)
pub fn check_with(source: &str, library: Option<&Library>, profile: Profile, decompiler: &dyn Decompiler, twice: bool) -> Verdict {
    luau::with_side(source, || check_sided(source, library, profile, decompiler, twice))
}

fn check_sided(source: &str, library: Option<&Library>, profile: Profile, decompiler: &dyn Decompiler, twice: bool) -> Verdict {
    // a program that takes input runs with its public inputs, unless the caller gave others (the
    // private section's)
    if !luau::has_inputs() {
        let inputs = luau::input_directive(source);
        if !inputs.is_empty() {
            return luau::with_inputs(&inputs, || check_sided(source, library, profile, decompiler, twice));
        }
    }
    // a module graph: the main program goes the usual way, and each module is compiled,
    // rewritten, decompiled and recompiled on its own first. The originals sit behind require
    // for what the program has to do, the recompiled ones for what it did
    let (main, modules) = luau::split_modules(source);
    if modules.is_empty() || profile.extra.broken > 0 {
        return check_main(if modules.is_empty() { source } else { &main }, library, profile, decompiler, twice, [&[], &[], &[]]);
    }
    let mut originals = Vec::new();
    let mut rewritten = Vec::new();
    let mut recompiled = Vec::new();
    for (name, text) in &modules {
        let bytecode = match luau::compile(text, profile) {
            Ok(b) => b,
            Err(e) => return Verdict::new(Kind::Unusable, format!("module {name} doesn't compile: {e}")),
        };
        // (a module's transform is checked with the program's: see check_main)
        let given = match profile.extra.transform {
            0 if profile.extra.spoof > 0 => match transform::spoof::apply(&bytecode, profile.extra.spoof) {
                Ok(t) => t,
                Err(e) => return Verdict::new(Kind::Unusable, format!("the spoof can't read module {name}: {e}")),
            },
            0 => bytecode.clone(),
            level => match transform::apply(&bytecode, level) {
                Ok(t) => t,
                Err(e) => return Verdict::new(Kind::Unusable, format!("the transform can't read module {name}: {e}")),
            },
        };
        // a spoofed module does what its spoofed bytecode does
        originals.push((name.clone(), if profile.extra.spoof > 0 { given.clone() } else { bytecode }));
        rewritten.push((name.clone(), given.clone()));
        let output = match decompiler.decompile(&given).0 {
            Ok(o) => o,
            Err(e) => {
                let kind = if e.starts_with("unsupported") { Kind::Refused } else { Kind::DecompileFailed };
                return Verdict::new(kind, format!("module {name}: {e}"));
            }
        };
        match luau::compile(&output, Profile { extra: luau::Extra { compiler: 0, ..profile.extra }, ..profile }) {
            Ok(b) => recompiled.push((name.clone(), b)),
            Err(e) => return Verdict { output: Some(output), ..Verdict::new(Kind::RecompileFailed, format!("module {name}: {e}")) },
        }
    }
    check_main(&main, library, profile, decompiler, twice, [&originals, &rewritten, &recompiled])
}

fn check_main(
    source: &str,
    library: Option<&Library>,
    profile: Profile,
    decompiler: &dyn Decompiler,
    twice: bool,
    // a module graph's modules: as compiled, as the decompiler got them (rewritten at the
    // transform level), and as recompiled from what it gave back
    [originals, rewritten, recompiled_modules]: [&[(String, Vec<u8>)]; 3],
) -> Verdict {
    let want_run = |b: &[u8]| luau::with_modules(originals, || luau::run_env(b, library, profile.extra));
    let got_run = |b: &[u8]| luau::with_modules(recompiled_modules, || luau::run_env(b, library, profile.extra));
    let bytecode = match luau::compile(source, profile) {
        Ok(b) => b,
        Err(e) => return Verdict::new(Kind::Unusable, format!("input doesn't compile: {e}")),
    };
    // nothing right can come back from broken bytecode, so only how the decompiler ends is graded. Ending on its own passes (a refusal or any output), a crash or
    // a timeout doesn't
    if profile.extra.broken > 0 {
        // but a decompiler that refuses everything survives everything, so it has to take the program
        // as it was before it was broken
        if let Err(e) = decompiler.decompile(&bytecode).0 {
            let kind = if e.starts_with("unsupported") { Kind::Refused } else { Kind::DecompileFailed };
            return Verdict::new(kind, format!("the program before it was broken: {e}"));
        }
        let broken = crate::malformed::apply(&bytecode, profile.extra.broken);
        return match decompiler.decompile(&broken).0 {
            Ok(output) => Verdict { output: Some(output), ..Verdict::new(Kind::Pass, "ended with output") },
            Err(e) if e.starts_with("unsupported") => Verdict::new(Kind::Pass, format!("refused: {e}")),
            Err(e) => Verdict::new(Kind::DecompileFailed, e),
        };
    }
    let want = want_run(&bytecode);
    if want.ending == Ending::TimedOut {
        return Verdict::new(Kind::Unusable, "input exhausts the step budget");
    }
    // where an allocation finally fails depends on temporaries no decompiler has to preserve
    if want.ending == Ending::Errored(luau::OUT_OF_MEMORY.into()) {
        return Verdict::new(Kind::Unusable, "input exhausts the memory limit");
    }
    // (what the compiler wrote, before anything is rewritten)
    let built = if profile.extra.readable > 0 { transform::structure(&bytecode) } else { None };
    // the decompiler gets rewritten bytecode, which has to do exactly what the compiler's did. If it doesn't, that's Rosetta's bug, and the program counts for nobody
    let bytecode = match profile.extra.transform {
        0 => bytecode,
        level => match transform::apply(&bytecode, level) {
            Ok(t) => {
                let seen = luau::with_modules(rewritten, || luau::run_env(&t, library, profile.extra));
                if seen != want {
                    return Verdict::new(Kind::Unusable, format!("the transform changed what the program does: {}", first_difference(&want, &seen)));
                }
                t
            }
            Err(e) => return Verdict::new(Kind::Unusable, format!("the transform can't read the bytecode: {e}")),
        },
    };
    // spoofed bytecode: the hints lie on purpose, so what the program does is what the spoofed
    // bytecode does, in the safe environment the VM goes by them in
    let (bytecode, want) = match profile.extra.spoof {
        0 => (bytecode, want),
        level => match transform::spoof::apply(&bytecode, level) {
            Ok(s) => {
                let seen = want_run(&s);
                if seen.ending == Ending::TimedOut {
                    return Verdict::new(Kind::Unusable, "the spoofed program exhausts the step budget");
                }
                if seen.ending == Ending::Errored(luau::OUT_OF_MEMORY.into()) {
                    return Verdict::new(Kind::Unusable, "the spoofed program exhausts the memory limit");
                }
                (s, seen)
            }
            Err(e) => return Verdict::new(Kind::Unusable, format!("the spoof can't read the bytecode: {e}")),
        },
    };

    let (output, cpu) = decompiler.decompile(&bytecode);
    let output = match output {
        Ok(o) => o,
        Err(e) => {
            let kind = if e.starts_with("unsupported") { Kind::Refused } else { Kind::DecompileFailed };
            return Verdict { want: Some(want), ..Verdict::new(kind, e) };
        }
    };
    // (an older release's program comes back to today's compiler)
    let recompiled = match luau::compile(&output, Profile { extra: luau::Extra { compiler: 0, ..profile.extra }, ..profile }) {
        Ok(b) => b,
        Err(e) => {
            return Verdict { output: Some(output), want: Some(want), ..Verdict::new(Kind::RecompileFailed, e) };
        }
    };
    let got = got_run(&recompiled);
    let (mut kind, mut detail) = if got == want { (Kind::Pass, String::new()) } else { (Kind::Mismatch, first_difference(&want, &got)) };
    // where types are asked for, a pass has to bring them back too
    if kind == Kind::Pass
        && profile.extra.typed > 0
        && let Some(why) = type_difference(&bytecode, &recompiled)
    {
        (kind, detail) = (Kind::Missed, why);
    }
    let quality = (kind == Kind::Pass).then(|| {
        let given = if profile.debug >= 2 { transform::local_names(&bytecode) } else { None };
        let mut q = quality::measure(source, &output, given.as_ref(), cpu);
        q.structure = built.and_then(|b| {
            let written = crate::lex::structure(&crate::lex::tokenize(&output));
            Some((transform::structure(&recompiled)?.max(written), b))
        });
        q
    });
    // where readable source is asked for, a pass has to read like the original too
    if profile.extra.readable > 0
        && let Some(Err(why)) = quality.as_ref().map(quality::readable)
    {
        (kind, detail) = (Kind::Missed, why);
    }
    // calls that differ from run to run of the original itself (an order that comes from where
    // tables sit in memory) say nothing about the decompiler: those passes are left out of it
    let calls = (kind == Kind::Pass)
        .then(|| match want.calls.first_difference(&got.calls) {
            None => Some(Ok(())),
            Some(why) => (want_run(&bytecode).calls == want.calls).then_some(Err(why)),
        })
        .flatten();
    let stable = match (kind, twice) {
        (Kind::Pass, true) => match decompiler.decompile(&bytecode).0 {
            Ok(again) if again == output => Some(Ok(())),
            Ok(again) => match luau::compile(&again, Profile { extra: luau::Extra { compiler: 0, ..profile.extra }, ..profile }) {
                Ok(b) => {
                    let got_again = got_run(&b);
                    if got_again != want {
                        let detail = format!("{AGAIN}, and wrong: {}", first_difference(&want, &got_again));
                        return Verdict { output: Some(again), want: Some(want), got: Some(got_again), ..Verdict::new(Kind::Mismatch, detail) };
                    }
                    Some(Err(first_text_difference(&output, &again)))
                }
                Err(e) => {
                    let detail = format!("{AGAIN}, which doesn't recompile: {e}");
                    return Verdict { output: Some(again), want: Some(want), ..Verdict::new(Kind::RecompileFailed, detail) };
                }
            },
            Err(_) => None,
        },
        _ => None,
    };
    Verdict { kind, detail, output: Some(output), want: Some(want), got: Some(got), quality, calls, stable }
}

// whether a program has any type that isn't any, once compiled with type information for every
// function: only those are run where types are asked for
pub fn has_types(bytecode: &[u8]) -> bool {
    transform::signatures(bytecode).is_some_and(|s| s.iter().any(|(params, upvalues)| params.iter().chain(upvalues).any(|t| t & 0x7f != 15)))
}

const TYPE_NAMES: [&str; 10] = ["nil", "boolean", "number", "string", "table", "function", "thread", "userdata", "vector", "buffer"];

fn type_text(types: &[u8]) -> String {
    types
        .iter()
        .map(|t| {
            let base = match t & 0x7f {
                15 => "any".to_string(),
                b if (b as usize) < TYPE_NAMES.len() => TYPE_NAMES[b as usize].to_string(),
                b if b >= 64 => format!("userdata#{}", b - 64),
                b => format!("#{b}"),
            };
            if t & 0x80 != 0 { format!("{base}?") } else { base }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// Whether nine in ten of the original's functions that have any type have it back. Functions are
// matched by their types and not by their place, since the compiler copies a function out of a
// loop it unrolls and into a caller it inlines, and a copy too many isn't a type too few
fn type_difference(original: &[u8], recompiled: &[u8]) -> Option<String> {
    let (Some(want), Some(got)) = (transform::signatures(original), transform::signatures(recompiled)) else {
        return Some("types: the recompiled chunk can't be read".into());
    };
    let any = |t: &u8| t & 0x7f == 15;
    let sorted = |(params, mut upvalues): (Vec<u8>, Vec<u8>)| {
        upvalues.sort_unstable();
        (params, upvalues)
    };
    let want = want.into_iter().filter(|(p, u)| !p.iter().chain(u).all(any)).map(sorted).collect::<Vec<_>>();
    let mut got = got.into_iter().map(sorted).collect::<Vec<_>>();
    let mut lost = Vec::new();
    for w in &want {
        match got.iter().position(|g| g == w) {
            Some(k) => {
                got.swap_remove(k);
            }
            None => lost.push(w),
        }
    }
    if (want.len() - lost.len()) * 10 >= want.len() * 9 {
        return None;
    }
    let (params, upvalues) = lost[0];
    let with = if upvalues.iter().all(any) { String::new() } else { format!(" with upvalues ({})", type_text(upvalues)) };
    Some(format!("types: {} of {} typed functions have theirs back, not the one taking ({}){with}", want.len() - lost.len(), want.len(), type_text(params)))
}

fn first_text_difference(first: &str, second: &str) -> String {
    let clip = |s: &str| if s.len() > 120 { format!("{}...", &s[..s.floor_char_boundary(120)]) } else { s.to_string() };
    let (a, b) = (first.lines().collect::<Vec<_>>(), second.lines().collect::<Vec<_>>());
    match a.iter().zip(&b).position(|(x, y)| x != y) {
        Some(i) => format!("line {}: `{}` the first time, `{}` the second", i + 1, clip(a[i]), clip(b[i])),
        None => format!("{} lines the first time, {} the second", a.len(), b.len()),
    }
}

pub fn first_difference(want: &Observation, got: &Observation) -> String {
    for (i, (w, g)) in want.log.iter().zip(&got.log).enumerate() {
        if w != g {
            return format!("line {}: want `{w}` got `{g}`", i + 1);
        }
    }
    if want.log.len() != got.log.len() {
        return format!("printed {} lines, want {}", got.log.len(), want.log.len());
    }
    if want.ending != got.ending {
        return format!("ended {:?}, want {:?}", got.ending, want.ending);
    }
    // printed the same and ended the same, but left something else behind
    let clip = |s: &str| if s.len() > 160 { format!("{}...", &s[..s.floor_char_boundary(160)]) } else { s.to_string() };
    match want.state.iter().zip(&got.state).find(|(w, g)| w != g) {
        Some((w, g)) => format!("left behind `{}`, want `{}`", clip(g), clip(w)),
        None if want.state.len() > got.state.len() => format!("didn't leave behind `{}`", clip(&want.state[got.state.len()])),
        None => format!("also left behind `{}`", clip(got.state.get(want.state.len()).map_or("", |s| s))),
    }
}
