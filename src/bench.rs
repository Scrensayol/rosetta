// The all-in-one run: the hand-written cases, a fixed range of generated programs and a fixed set
// of mutants, every one at every profile, written as one JSON result per decompiler. Everything
// that decides which programs run is pinned under the suite name and fingerprinted, so two
// results with the same suite hash were graded on exactly the same programs. The website reads
// these files.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use rayon::prelude::*;
use serde::Serialize;

use crate::{
    decompiler::{Decompiler, External},
    gallery,
    generator::{self, Grammar},
    luau::{Extra, Library, Profile},
    mutate,
    quality::Summary,
    roundtrip::{self, Kind},
};

// Bump when anything below changes which programs run or how they're graded
pub const SUITE: &str = "rosetta-7";
pub const LUAU: &str = "0.747";
const MUTATION_SEED: u64 = 1;
const FUZZ_START: u64 = 1000;
// generated programs and mutants in the full tier
const FULL: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Tier {
    /// The cases, plus the 50 generated programs and the 50 mutants of the full tier whose bytecode
    /// does the most: about 750 round trips
    Quick,
    /// The cases, 1000 generated programs and 1000 mutants: about 12,000 round trips
    Full,
    /// Quick's programs with their bytecode rewritten before the decompiler sees it (see
    /// transform.rs), each profile at one of the five levels: robustness, scored on its own
    HardQuick,
    /// Full's programs, rewritten the same way: about 12,000 round trips
    HardFull,
    /// Quick's programs obfuscated as source first (see obfuscate.rs), each profile at one of
    /// four levels: scored on its own
    Obfuscated,
    /// Quick's programs run in an environment that logs every global and library field they
    /// touch: a decompile has to read and write the same globals in the same order
    Observed,
    /// Quick's programs obfuscated as source, then their bytecode rewritten at x6 or x7
    Nightmare,
    /// Quick's programs with their bytecode broken on purpose (see malformed.rs), one way per
    /// profile: a decompiler passes when it ends on its own, refusing or not, and fails when it
    /// crashes or hangs
    Malformed,
    /// The cases and libraries that have types, compiled with type information for every
    /// function: a pass has to bring every function's parameter and upvalue types back too
    Typed,
    /// Quick's programs compiled by older Luau releases (bytecode v3 to v6, see MATRIX in
    /// luau.rs), one per profile: what comes back is recompiled with today's compiler
    Matrix,
    /// Quick's programs, where a pass also has to read like the original: see quality::readable
    Readable,
    /// Quick's programs with their bytecode's hints made to lie (see spoof.rs): fast calls whose
    /// builtin isn't the call after them, imports whose two names differ, loops that say pairs and
    /// walk like ipairs. Run in a safe environment, as Roblox runs scripts, and what the spoofed
    /// bytecode does is what the decompile has to do
    Spoof,
}

impl Tier {
    fn from_name(name: &str) -> Option<Tier> {
        [Tier::Quick, Tier::Full, Tier::HardQuick, Tier::HardFull, Tier::Obfuscated, Tier::Observed, Tier::Nightmare, Tier::Malformed, Tier::Typed, Tier::Matrix, Tier::Readable, Tier::Spoof].into_iter().find(|t| t.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Tier::Quick => "quick",
            Tier::Full => "full",
            Tier::HardQuick => "hard-quick",
            Tier::HardFull => "hard-full",
            Tier::Obfuscated => "obfuscated",
            Tier::Observed => "observed",
            Tier::Nightmare => "nightmare",
            Tier::Malformed => "malformed",
            Tier::Typed => "typed",
            Tier::Matrix => "matrix",
            Tier::Readable => "readable",
            Tier::Spoof => "spoof",
        }
    }

    // whether every pass is decompiled a second time (see roundtrip::check_with): the tiers of
    // about 900 round trips, not the ones of 12,000
    fn twice(self) -> bool {
        matches!(self, Tier::Quick | Tier::HardQuick | Tier::Obfuscated | Tier::Observed | Tier::Nightmare | Tier::Typed | Tier::Matrix | Tier::Readable | Tier::Spoof)
    }

    // how many generated programs and mutants the tier keeps
    fn size(self) -> usize {
        match self {
            Tier::Quick | Tier::HardQuick | Tier::Obfuscated | Tier::Observed | Tier::Nightmare | Tier::Malformed | Tier::Typed | Tier::Matrix | Tier::Readable | Tier::Spoof => 50,
            Tier::Full | Tier::HardFull => 1000,
        }
    }
}

// the profiles a tier runs every program at. Hard pairs each with a transform level, so every
// optimization level meets two levels: x5 twice, the others once. O1g1 and O0g2 are stripped to
// O1g0 and O0g0 there, so each debug level runs twice. Obfuscated pairs each
// with an obfuscation level: every optimization level meets two, Prometheus's strong level and
// Hercules (3 and 4) twice, its weak and medium ones once
pub fn profiles(tier: Tier) -> Vec<Profile> {
    match tier {
        Tier::Quick | Tier::Full => Profile::ALL.to_vec(),
        // two of them stripped (debug level 0: no names, no line info at all), as some dumps are.
        // From rosetta-6 the levels run up to x7 (x6: loops with two ways in, x7: values worked
        // out on one path only), in x3's and x5's places: every level includes the ones below it
        Tier::HardQuick | Tier::HardFull => Profile::ALL
            .iter()
            .zip([(7, 1), (2, 0), (4, 1), (1, 0), (6, 2), (7, 2)])
            .map(|(p, (x, debug))| Profile { debug, extra: Extra { transform: x, ..p.extra }, ..*p })
            .collect(),
        Tier::Obfuscated => Profile::ALL
            .iter()
            .zip([1, 4, 3, 2, 3, 4])
            .map(|(p, o)| Profile { extra: Extra { obfuscate: o, ..p.extra }, ..*p })
            .collect(),
        // every global and library field logged (e2)
        Tier::Observed => Profile::ALL.iter().map(|p| Profile { extra: Extra { env: 2, ..p.extra }, ..*p }).collect(),
        // obfuscated, then rewritten: every obfuscation level and both top transform levels
        Tier::Nightmare => Profile::ALL
            .iter()
            .zip([(1, 7), (4, 6), (3, 7), (2, 6), (3, 6), (4, 7)])
            .map(|(p, (o, x))| Profile { extra: Extra { obfuscate: o, transform: x, ..p.extra }, ..*p })
            .collect(),
        // each release twice over the six, the oldest and the newest at -O2
        Tier::Matrix => [(1, 1, 545), (2, 1, 609), (2, 2, 624), (1, 2, 663), (2, 1, 701), (2, 2, 545)]
            .into_iter()
            .map(|(opt, debug, k)| Profile { opt, debug, extra: Extra { compiler: k, ..Extra::default() } })
            .collect(),
        Tier::Readable => Profile::ALL.iter().map(|p| Profile { extra: Extra { readable: 1, ..p.extra }, ..*p }).collect(),
        // -O0 has no fast calls, so it gets the top level, whose other lies it has; each fast call
        // level twice over -O1 and -O2
        Tier::Spoof => Profile::ALL.iter().zip([4, 1, 2, 4, 3, 4]).map(|(p, s)| Profile { extra: Extra { spoof: s, ..p.extra }, ..*p }).collect(),
        Tier::Typed => Profile::ALL.iter().map(|p| Profile { extra: Extra { type_info: 1, typed: 1, ..p.extra }, ..*p }).collect(),
        Tier::Malformed => Profile::ALL.iter().zip(1..).map(|(p, b)| Profile { extra: Extra { broken: b, ..p.extra }, ..*p }).collect(),
    }
}

struct Program {
    name: String,
    about: Option<String>,
    source: String,
    extra: Extra,
    // a library case's spec, which runs after the program and grades it
    library: Option<Library>,
}

struct Section {
    id: &'static str,
    title: &'static str,
    about: String,
    programs: Vec<Program>,
}

#[derive(Serialize, Clone, Copy, Default)]
struct Score {
    passed: usize,
    total: usize,
}

#[derive(Serialize)]
struct SuiteInfo {
    name: &'static str,
    tier: &'static str,
    hash: String,
}

#[derive(Serialize)]
struct DecompilerInfo {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    // the settings it ran with, as whoever ran it described them: not part of the suite
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<String>,
}

#[derive(Serialize)]
struct TestOut {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    about: Option<String>,
    // one letter per profile, in the order of `profiles`: see LETTERS
    results: String,
    // profile -> the first line of why it didn't pass
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    details: BTreeMap<String, String>,
    // one letter per profile beside results: for a pass, whether the output made the same calls
    // that change things (table.insert, setmetatable, coroutine.resume...: see luau.rs's TRACER) as
    // the original, in the same order ('s'), or other ones ('d'); '-' for anything else, and for
    // a program whose own calls differ from run to run
    calls: String,
    // profile -> where a pass's calls part ways with the original's
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    call_details: BTreeMap<String, String>,
    // in the tiers that decompile every pass twice: one letter per profile, 's' where the second
    // output was the same text, 'd' where it differed (and was still right), '-' otherwise
    #[serde(skip_serializing_if = "String::is_empty")]
    stable: String,
    // profile -> where the second output differs from the first
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    stable_details: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct SectionOut {
    id: &'static str,
    title: &'static str,
    about: String,
    score: Score,
    tests: Vec<TestOut>,
}

#[derive(Serialize)]
struct BenchResult {
    format: &'static str,
    schema: u32,
    rosetta: &'static str,
    luau: &'static str,
    suite: SuiteInfo,
    decompiler: DecompilerInfo,
    created: String,
    seconds: f64,
    threads: usize,
    profiles: Vec<String>,
    // letter -> verdict, so the file explains itself
    letters: BTreeMap<char, Kind>,
    score: Score,
    totals: BTreeMap<Kind, usize>,
    // of the passes, how many also made the same calls that change things, in the same order
    same_calls: Score,
    // in the tiers that decompile every pass twice, how many passes gave the same text again
    #[serde(skip_serializing_if = "Option::is_none")]
    same_output: Option<Score>,
    sections: Vec<SectionOut>,
    // readability over this decompiler's own passes (a run with several decompilers in the README
    // measures it over the passes they share instead)
    #[serde(skip_serializing_if = "Option::is_none")]
    quality: Option<Summary>,
    // the private section's score, apart from the public one: programs from a secret seed, and
    // the cases that take input run on secret inputs (see private_section). key names the secret
    #[serde(skip_serializing_if = "Option::is_none")]
    private: Option<PrivateOut>,
}

#[derive(Serialize)]
struct PrivateOut {
    score: Score,
    key: String,
    programs: usize,
}

// what bench --gallery and `rosetta gallery` write beside a result: see gallery.rs
#[derive(Serialize)]
struct GalleryFile<'a> {
    format: &'static str,
    schema: u32,
    suite: &'a SuiteInfo,
    decompiler: String,
    created: String,
    // whether failures were shrunk to smaller programs first
    reduced: bool,
    per_section: usize,
    entries: Vec<gallery::Entry>,
    // section -> failures past per_section that aren't in the file
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    omitted: BTreeMap<&'static str, usize>,
}

fn write_gallery(path: &Path, suite: &SuiteInfo, decompiler: &str, reduced: bool, entries: Vec<gallery::Entry>, omitted: BTreeMap<&'static str, usize>) -> usize {
    let count = entries.len();
    let file = GalleryFile {
        format: "rosetta-gallery",
        schema: 1,
        suite,
        decompiler: decompiler.to_string(),
        created: now_utc(),
        reduced,
        per_section: gallery::PER_SECTION,
        entries,
        omitted,
    };
    fs::write(path, serde_json::to_string(&file).unwrap() + "\n").expect("write gallery");
    count
}

fn gallery_path(result: &Path) -> PathBuf {
    let name = result.file_name().unwrap_or_default().to_string_lossy();
    result.with_file_name(format!("{}.gallery.json", name.strip_suffix(".json").unwrap_or(&name)))
}

const LETTERS: [(char, Kind); 6] = [
    ('p', Kind::Pass),
    ('w', Kind::Mismatch),
    ('c', Kind::RecompileFailed),
    ('f', Kind::DecompileFailed),
    ('r', Kind::Refused),
    ('u', Kind::Unusable),
];

fn letter(kind: Kind) -> char {
    LETTERS.iter().find(|(_, k)| *k == kind).unwrap().0
}

// the comment block a case starts with, as one line
fn about(source: &str) -> Option<String> {
    let text = source
        .lines()
        .skip_while(|l| l.starts_with("--!"))
        .map_while(|l| l.strip_prefix("--"))
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

// The gauntlet: generated programs, from far past the bench's own seeds, that a strong
// decompiler got wrong (wrong output, not a refusal) when they were searched for (2026-12-03,
// generator typed-v3: 4000 programs at every profile against sunberry and Tovek, then 2000 at
// O2g1 and O1g2 against Composite, luarust, luacid and AnnonyA). Who got each wrong is in the
// comment. A generator change makes these other programs: search again then
const GAUNTLET: [(Grammar, u64); 27] = [
    (Grammar::Full, 20281), // tovek
    (Grammar::Full, 21830), // tovek
    (Grammar::Nasty, 22362), // sunberry
    (Grammar::Nasty, 22366), // sunberry
    (Grammar::Nasty, 22744), // sunberry
    (Grammar::Nasty, 22817), // tovek
    (Grammar::Nasty, 23248), // sunberry
    (Grammar::Nasty, 23359), // tovek
    (Grammar::Nasty, 23851), // tovek
    (Grammar::Nasty, 23854), // tovek
    (Grammar::Full, 24713), // luarust
    (Grammar::Nasty, 25114), // annonya, luacid
    (Grammar::Nasty, 25115), // annonya
    (Grammar::Nasty, 25245), // annonya
    (Grammar::Nasty, 25320), // annonya
    (Grammar::Nasty, 25339), // annonya
    (Grammar::Nasty, 25398), // annonya
    (Grammar::Nasty, 25429), // annonya
    (Grammar::Nasty, 25433), // annonya
    (Grammar::Nasty, 25568), // composite-rust
    (Grammar::Nasty, 25628), // annonya
    (Grammar::Nasty, 25639), // annonya, luacid
    (Grammar::Nasty, 25674), // composite-luau
    (Grammar::Nasty, 25788), // annonya
    (Grammar::Nasty, 25860), // composite-luau
    (Grammar::Nasty, 25879), // luarust
    (Grammar::Nasty, 25940), // annonya
];

fn sections(tier: Tier) -> Vec<Section> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
    let mut files = Vec::new();
    crate::collect_luau(&dir, &mut files);
    files.sort();
    let cases = files
        .iter()
        .map(|p| {
            let source = fs::read_to_string(p).expect("read case");
            Program {
                name: p.file_stem().unwrap().to_string_lossy().into_owned(),
                about: about(&source),
                extra: crate::options_directive(&source).unwrap_or_default(),
                source,
                library: None,
            }
        })
        .collect::<Vec<_>>();

    // quick isn't the first 50 of each: it's the 50 of full's with the most bytecode features,
    // picked without looking at any decompiler, so it stays a subset of full and still separates
    // decompilers that pass all the easy programs
    let seeds = FUZZ_START..FUZZ_START + FULL as u64;
    let generated = seeds
        .clone()
        .into_par_iter()
        .map(|seed| {
            let (grammar, name) = generator::bench_program(seed);
            (grammar, name, seed)
        })
        .map(|(grammar, name, seed)| Program {
            name,
            about: None,
            source: generator::generate(seed, grammar).render(),
            extra: Extra::default(),
            library: None,
        })
        .collect::<Vec<_>>();

    let pool = cases.iter().map(|c| (c.name.clone(), c.source.clone())).collect::<Vec<_>>();
    let pool_hash = mutate::pool_hash(&pool);
    let (mutants, _) = mutate::evolve(pool, MUTATION_SEED, FULL, false);
    let mutants = mutants
        .into_iter()
        .map(|m| {
            let source = m.file_text();
            Program { name: m.name.clone(), about: Some(format!("{} of {}: {}", m.name, m.origin, m.ops.join(", "))), extra: m.extra, source, library: None }
        })
        .collect::<Vec<_>>();

    let mut library_dirs = fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("libraries"))
        .expect("read libraries")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("spec.luau").is_file())
        .collect::<Vec<_>>();
    library_dirs.sort();
    let libraries = library_dirs
        .iter()
        .map(|dir| {
            let case = crate::load_library(dir).expect("load library");
            Program {
                name: case.library.name.clone(),
                about: about(&case.library.spec),
                source: case.source,
                extra: Extra::default(),
                library: Some(case.library),
            }
        })
        .collect::<Vec<_>>();

    let gauntlet = GAUNTLET
        .iter()
        .map(|&(grammar, seed)| Program {
            name: if grammar == Grammar::Nasty { format!("nasty{seed}") } else { format!("seed{seed}") },
            about: None,
            source: generator::generate(seed, grammar).render(),
            extra: Extra::default(),
            library: None,
        })
        .collect::<Vec<_>>();

    let generated = hardest(generated, tier.size());
    let mutants = hardest(mutants, tier.size());
    let picked = if tier.size() == FULL { String::new() } else { format!(", the {} with the most bytecode features", tier.size()) };

    // the limits programs are hundreds of kilobytes of source: the obfuscators would make them
    // tens of megabytes, so the obfuscated tier leaves them out
    let limits = if matches!(tier, Tier::Obfuscated | Tier::Nightmare | Tier::Malformed) {
        Vec::new()
    } else {
        crate::limits::programs()
            .into_iter()
            .map(|l| Program { name: l.name.to_string(), about: Some(l.about.to_string()), source: l.source, extra: Extra::default(), library: None })
            .collect()
    };

    let mut sections = vec![
        Section {
            id: "cases",
            title: "hand-written cases",
            about: format!("the {} programs in cases/, each a shape that has tripped decompilers up", cases.len()),
            programs: cases,
        },
        Section {
            id: "libraries",
            title: "libraries",
            about: format!(
                "the {} open-source libraries in libraries/, each graded by its own test suite: only the library is decompiled, then its spec runs against the output",
                libraries.len()
            ),
            programs: libraries,
        },
        Section {
            id: "generated",
            title: "generated programs",
            about: format!("fuzz --seeds {}..{}{picked} (generator {})", seeds.start, seeds.end, generator::GENERATOR_VERSION),
            programs: generated,
        },
        Section {
            id: "gauntlet",
            title: "the gauntlet",
            about: format!("{} generated programs a strong decompiler got wrong when they were searched for: see GAUNTLET in bench.rs", gauntlet.len()),
            programs: gauntlet,
        },
        Section {
            id: "mutants",
            title: "mutants",
            about: format!(
                "mutate --count {FULL} --seed {MUTATION_SEED} over the cases{picked} (pool {pool_hash}, mutator {})",
                mutate::MUTATOR_VERSION
            ),
            programs: mutants,
        },
    ];
    // the matrix: a function's inferred name changed between releases (`local f = function` has
    // none before 588), so the case that prints names would fail whoever decompiled it
    if tier == Tier::Matrix {
        for s in &mut sections {
            s.programs.retain(|p| !p.name.starts_with("debug_observable"));
        }
    }
    // the typed tier: only the cases and libraries that have a type that isn't any
    if tier == Tier::Typed {
        sections.retain(|s| matches!(s.id, "cases" | "libraries"));
        for s in &mut sections {
            s.programs.retain(|p| {
                let profile = Profile { extra: Extra { type_info: 1, ..p.extra }, ..Profile::new(1, 1) };
                crate::luau::compile(&p.source, profile).is_ok_and(|b| crate::roundtrip::has_types(&b))
            });
            s.about = format!("{} (the {} with types)", s.about, s.programs.len());
        }
        return sections;
    }
    if !limits.is_empty() {
        sections.insert(
            1,
            Section {
                id: "limits",
                title: "limits",
                about: format!(
                    "{} programs at the sizes where the bytecode changes shape: LOADKX, JUMPX, 190 upvalues, deep nesting, huge constructors and strings ({})",
                    limits.len(),
                    crate::limits::LIMITS_VERSION
                ),
                programs: limits,
            },
        );
    }
    sections
}

// The private section: programs nobody outside sees, so a decompiler can't be tuned to them.
// Seeded from a secret in ~/.config/rosetta/private-seed (or the file ROSETTA_PRIVATE_SEED names),
// which never goes in the repo. Without it there's no private section. Its score is reported on
// its own, beside the public one, and none of it goes into the fingerprint, the public score or
// the gallery
fn private_seed() -> Option<u64> {
    let path = std::env::var_os("ROSETTA_PRIVATE_SEED").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/rosetta/private-seed"));
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim();
    u64::from_str_radix(text.trim_start_matches("0x"), 16).ok().or_else(|| text.parse().ok())
}

// which secret a private score is from, without giving it away
fn private_key(secret: u64) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in b"rosetta private key\0".iter().chain(&secret.to_le_bytes()) {
        h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    format!("{:012x}", h >> 16)
}

fn private_section(tier: Tier, public: &[Section]) -> Option<Section> {
    let secret = private_seed()?;
    let mut rng = crate::rng::Rng::new(secret);
    let has = |id: &str| public.iter().any(|s| s.id == id);
    let n = (tier.size() / 5).max(10);
    let mut programs = Vec::new();
    if has("generated") {
        let seeds = (0..n * 4).map(|_| (1u64 << 33) + rng.below(1 << 31) as u64).collect::<Vec<_>>();
        let generated = seeds
            .into_par_iter()
            .map(|seed| {
                let (grammar, _) = generator::bench_program(seed);
                Program { name: String::new(), about: None, source: generator::generate(seed, grammar).render(), extra: Extra::default(), library: None }
            })
            .collect::<Vec<_>>();
        programs.extend(hardest(generated, n).into_iter().enumerate().map(|(i, p)| Program { name: format!("private-g{}", i + 1), ..p }));
    }
    let cases = public.iter().find(|s| s.id == "cases").map(|s| &s.programs[..]).unwrap_or_default();
    if has("mutants") {
        let pool = cases.iter().map(|c| (c.name.clone(), c.source.clone())).collect::<Vec<_>>();
        let (mutants, _) = mutate::evolve(pool, rng.next(), n * 4, false);
        let mutants = mutants.into_iter().map(|m| Program { name: String::new(), about: None, extra: m.extra, source: m.file_text(), library: None }).collect::<Vec<_>>();
        programs.extend(hardest(mutants, n).into_iter().enumerate().map(|(i, p)| Program { name: format!("private-m{}", i + 1), ..p }));
    }
    // the cases that take input, with inputs of their own: their directive line swapped for one
    // with private numbers (a comment, so the bytecode is the same)
    for case in cases.iter().filter(|c| !crate::luau::input_directive(&c.source).is_empty()) {
        let inputs = (0..3).map(|_| (1 + rng.below(999_999)).to_string()).collect::<Vec<_>>().join(" ");
        let source = case
            .source
            .lines()
            .map(|l| if l.starts_with("--!rosetta-input ") { format!("--!rosetta-input {inputs}") } else { l.to_string() })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        programs.push(Program { name: format!("private-{}", case.name), about: None, source, extra: case.extra, library: None });
    }
    Some(Section { id: "private", title: "private", about: format!("{} programs from a secret seed (key {})", programs.len(), private_key(secret)), programs })
}

// the n programs with the most bytecode features, kept in their original order
fn hardest(programs: Vec<Program>, n: usize) -> Vec<Program> {
    if programs.len() <= n {
        return programs;
    }
    let counts = programs.par_iter().map(|p| mutate::feature_count(&p.source, p.extra)).collect::<Vec<_>>();
    let mut order = (0..programs.len()).collect::<Vec<_>>();
    order.sort_by(|&a, &b| counts[b].cmp(&counts[a]).then(a.cmp(&b)));
    let mut keep = vec![false; programs.len()];
    for &i in &order[..n] {
        keep[i] = true;
    }
    programs.into_iter().zip(keep).filter_map(|(p, k)| k.then_some(p)).collect()
}

// FNV-1a over everything that decides what runs. A fingerprint, not a signature
fn fingerprint(tier: Tier, sections: &[Section]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |s: &str| {
        for b in s.bytes().chain([0]) {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    feed(SUITE);
    feed(tier.name());
    feed(LUAU);
    // the environment programs run in is part of what they do
    feed(crate::luau::ROBLOX);
    if matches!(tier, Tier::HardQuick | Tier::HardFull | Tier::Nightmare) {
        feed(crate::transform::VERSION);
    }
    if matches!(tier, Tier::Obfuscated | Tier::Nightmare) {
        feed(crate::obfuscate::VERSION);
    }
    if tier == Tier::Malformed {
        feed(crate::malformed::VERSION);
    }
    if tier == Tier::Matrix {
        feed(crate::luau::MATRIX_VERSION);
    }
    if tier == Tier::Readable {
        feed(crate::quality::READABLE_VERSION);
    }
    if tier == Tier::Observed {
        feed(crate::luau::OBSERVED_VERSION);
    }
    if tier == Tier::Spoof {
        feed(crate::transform::spoof::VERSION);
    }
    if tier.twice() {
        feed("every pass decompiled twice");
    }
    for p in profiles(tier) {
        feed(&p.to_string());
    }
    for s in sections {
        feed(s.id);
        for p in &s.programs {
            feed(&p.name);
            feed(&p.source);
            feed(&p.extra.to_string());
            if let Some(library) = &p.library {
                feed(&library.spec);
            }
        }
    }
    format!("{h:016x}")
}

// Checks the spoof tier without a decompiler: that spoofing is deterministic, that what it gives
// back still reads as bytecode, that it runs, and how often the lies change what a program does
pub fn spoof_check(show: usize, only: Option<&str>, level: Option<u8>) -> ExitCode {
    use crate::transform::spoof;
    let started = Instant::now();
    let sections = sections(Tier::Spoof);
    let programs = sections.iter().flat_map(|s| &s.programs).filter(|p| only.is_none_or(|o| p.name == o)).collect::<Vec<_>>();
    let levels = level.map_or((1..=spoof::LEVELS).collect::<Vec<_>>(), |l| vec![l]);
    let mut jobs = Vec::new();
    for &p in &programs {
        for base in Profile::ALL {
            for &l in &levels {
                jobs.push((p, base, l));
            }
        }
    }
    #[derive(Default)]
    struct Tally {
        runs: usize,
        unusable: usize,
        broken: Vec<String>,
        changed: usize,
        counts: spoof::Counts,
    }
    let tallies = jobs
        .par_iter()
        .map(|&(program, base, level)| {
            let mut t = Tally::default();
            let watch = Extra { spoof: level, ..Extra::default() };
            let profile = Profile { extra: program.extra, ..base };
            let Ok(bytecode) = crate::luau::compile(&program.source, profile) else {
                t.unusable += 1;
                return t;
            };
            let name = format!("{} {profile}+s{level}", program.name);
            if std::env::var_os("ROSETTA_TRACE_SPOOF").is_some() {
                eprintln!("run {name}");
            }
            match (spoof::apply_counted(&bytecode, level), spoof::apply(&bytecode, level)) {
                (Ok((a, c)), Ok(b)) => {
                    if a != b {
                        t.broken.push(format!("{name}: not the same bytes twice"));
                    }
                    if let Err(e) = crate::transform::verify(&a) {
                        t.broken.push(format!("{name}: {e}"));
                    }
                    t.counts = c;
                    t.runs += 1;
                    let want = crate::luau::run_env(&bytecode, program.library.as_ref(), watch);
                    let seen = crate::luau::run_env(&a, program.library.as_ref(), watch);
                    if seen.ending == crate::luau::Ending::TimedOut || want.ending == crate::luau::Ending::TimedOut {
                        t.unusable += 1;
                    } else if seen != want {
                        t.changed += 1;
                    }
                    // the same run twice: the reference has to be one thing
                    let again = crate::luau::run_env(&a, program.library.as_ref(), watch);
                    // (a run that hits the wall-clock limit under load isn't the spoof's doing)
                    if again != seen && again.ending != crate::luau::Ending::TimedOut && seen.ending != crate::luau::Ending::TimedOut {
                        t.broken.push(format!("{name}: runs differently twice"));
                    }
                }
                (Err(e), _) | (_, Err(e)) => t.broken.push(format!("{name}: {e}")),
            }
            t
        })
        .reduce(Tally::default, |mut a, b| {
            a.runs += b.runs;
            a.unusable += b.unusable;
            a.broken.extend(b.broken);
            a.changed += b.changed;
            a.counts.add(&b.counts);
            a
        });
    println!(
        "{} programs, {} spoofs in {:.1}s: {} broken, {} that do something else spoofed ({} unusable)\n{}",
        programs.len(),
        tallies.runs,
        started.elapsed().as_secs_f64(),
        tallies.broken.len(),
        tallies.changed,
        tallies.unusable,
        tallies.counts
    );
    for b in tallies.broken.iter().take(show) {
        println!("  {b}");
    }
    if tallies.broken.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

// Checks the transform tier against a tier's programs without any decompiler: that reading and
// writing every program's bytecode gives back the same bytes, and that the bytecode rewritten at
// every level prints exactly what the compiler's did, at every profile
pub fn transform_check(tier: Tier, show: usize, only: Option<&str>) -> ExitCode {
    let started = Instant::now();
    let sections = sections(tier);
    let programs = sections.iter().flat_map(|s| &s.programs).filter(|p| only.is_none_or(|o| p.name == o)).collect::<Vec<_>>();
    let jobs = programs.iter().flat_map(|p| Profile::ALL.into_iter().map(move |base| (*p, base))).collect::<Vec<_>>();
    #[derive(Default)]
    struct Tally {
        runs: usize,
        unusable: usize,
        identity: Vec<String>,
        changed: Vec<String>,
        unreadable: Vec<String>,
        functions: usize,
        rewritten: usize,
    }
    let tallies = jobs
        .par_iter()
        .map(|&(program, base)| {
            let mut t = Tally::default();
            let profile = Profile { extra: program.extra, ..base };
            let Ok(bytecode) = crate::luau::compile(&program.source, profile) else {
                t.unusable += 1;
                return t;
            };
            match crate::chunk::Chunk::parse(&bytecode) {
                Ok(c) if c.write() == bytecode => {}
                Ok(_) => t.identity.push(format!("{} {profile}: written back differently", program.name)),
                Err(e) => t.identity.push(format!("{} {profile}: {e}", program.name)),
            }
            let want = crate::luau::run_with(&bytecode, program.library.as_ref());
            if want.ending == crate::luau::Ending::TimedOut {
                t.unusable += 1;
                return t;
            }
            for level in 1..=crate::transform::LEVELS {
                t.runs += 1;
                if std::env::var_os("ROSETTA_TRACE_TRANSFORM").is_some() {
                    eprintln!("run {} {profile}+x{level}", program.name);
                }
                match crate::transform::apply_counted(&bytecode, level) {
                    Ok((rewritten, done, total)) => {
                        t.functions += total;
                        t.rewritten += done;
                        if let Err(e) = crate::transform::verify(&rewritten) {
                            t.unreadable.push(format!("{} {profile}+x{level}: rewritten badly: {e}", program.name));
                            continue;
                        }
                        let seen = crate::luau::run_with(&rewritten, program.library.as_ref());
                        if seen != want {
                            t.changed.push(format!(
                                "{} {profile}+x{level}: {} lines, {:?} vs {} lines, {:?}{}",
                                program.name,
                                seen.log.len(),
                                seen.ending,
                                want.log.len(),
                                want.ending,
                                // where they part: the first line that differs, or what was left behind
                                seen.log.iter().zip(&want.log).find(|(a, b)| a != b).map(|(a, b)| format!(": `{a}` where it printed `{b}`")).unwrap_or_else(|| (seen.state != want.state).then(|| " (left something else behind)".to_string()).unwrap_or_default())
                            ));
                        }
                    }
                    Err(e) => t.unreadable.push(format!("{} {profile}+x{level}: {e}", program.name)),
                }
            }
            t
        })
        .reduce(Tally::default, |mut a, b| {
            a.runs += b.runs;
            a.unusable += b.unusable;
            a.identity.extend(b.identity);
            a.changed.extend(b.changed);
            a.unreadable.extend(b.unreadable);
            a.functions += b.functions;
            a.rewritten += b.rewritten;
            a
        });
    println!(
        "{} programs, {} rewrites in {:.1}s: {} not written back byte for byte, {} the transform couldn't read, {} that changed behavior ({} inputs unusable); {} of {} functions rewritten",
        programs.len(),
        tallies.runs,
        started.elapsed().as_secs_f64(),
        tallies.identity.len(),
        tallies.unreadable.len(),
        tallies.changed.len(),
        tallies.unusable,
        tallies.rewritten,
        tallies.functions
    );
    for line in tallies.identity.iter().chain(&tallies.unreadable).chain(&tallies.changed).take(show) {
        println!("  {line}");
    }
    if tallies.identity.is_empty() && tallies.unreadable.is_empty() && tallies.changed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

// Checks the obfuscated tier without any decompiler: at every level, how many programs the
// obfuscator takes and how many of those still print exactly what they printed. The ones that
// don't are unusable in the tier, so this is what decides its size, not a pass/fail
pub fn obfuscate_check(show: usize, only: Option<&str>, only_level: Option<u8>) -> ExitCode {
    let started = Instant::now();
    let sections = sections(Tier::Obfuscated);
    let programs = sections.iter().flat_map(|s| &s.programs).filter(|p| only.is_none_or(|o| p.name == o)).collect::<Vec<_>>();
    let levels = (1..=crate::obfuscate::LEVELS).filter(|l| only_level.is_none_or(|o| o == *l)).collect::<Vec<_>>();
    let jobs = programs.iter().flat_map(|p| levels.iter().map(move |&level| (*p, level))).collect::<Vec<_>>();
    let results = jobs
        .par_iter()
        .map(|&(program, level)| {
            let profile = Profile { extra: Extra { obfuscate: level, ..program.extra }, ..Profile::new(1, 1) };
            let problem = (|| {
                let original = crate::luau::compile(&program.source, profile).map_err(|e| format!("doesn't compile: {e}"))?;
                let want = crate::luau::run_with(&original, program.library.as_ref());
                let text = crate::obfuscate::apply(&program.source, level).map_err(|e| format!("the obfuscator can't take it: {e}"))?;
                let bytecode = crate::luau::compile(&text, profile).map_err(|e| format!("obfuscated, it doesn't compile: {e}"))?;
                let seen = crate::luau::run_with(&bytecode, program.library.as_ref());
                if seen != want {
                    return Err(format!("changed what it does: {} lines, {:?} vs {} lines, {:?}", seen.log.len(), seen.ending, want.log.len(), want.ending));
                }
                Ok(text.len())
            })();
            (program.name.as_str(), level, problem)
        })
        .collect::<Vec<_>>();
    for &level in &levels {
        let at = results.iter().filter(|r| r.1 == level).collect::<Vec<_>>();
        let kept = at.iter().filter_map(|r| r.2.as_ref().ok()).collect::<Vec<_>>();
        println!(
            "level {level}: {} of {} programs kept, {:.0} KB of source on average",
            kept.len(),
            at.len(),
            kept.iter().map(|&&n| n as f64).sum::<f64>() / kept.len().max(1) as f64 / 1024.0
        );
    }
    for (name, level, problem) in results.iter().filter(|r| r.2.is_err()).take(show) {
        println!("  {name} o{level}: {}", problem.as_ref().unwrap_err());
    }
    println!("{} programs at {} levels in {:.1}s", programs.len(), crate::obfuscate::LEVELS, started.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

// UTC, to the second, without pulling in a date crate
fn now_utc() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn first_line(detail: &str) -> String {
    let line = detail.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    if line.len() > 240 { format!("{}...", &line[..line.floor_char_boundary(240)]) } else { line.to_string() }
}

pub fn run(specs: &[String], tier: Tier, versions: &[String], options: &[String], out: &Path, upload: bool, sign_results: bool, gallery: bool, reduce: bool) -> ExitCode {
    if specs.is_empty() {
        eprintln!("give at least one --decompiler name=command");
        return ExitCode::from(2);
    }
    let decompilers = match specs.iter().map(|s| External::parse(s)).collect::<Result<Vec<_>, _>>() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("--decompiler: {e}");
            return ExitCode::from(2);
        }
    };
    let mut version_of = BTreeMap::new();
    for v in versions {
        let Some((name, version)) = v.split_once('=') else {
            eprintln!("--version takes name=version");
            return ExitCode::from(2);
        };
        version_of.insert(name.to_string(), version.to_string());
    }
    let mut options_of = BTreeMap::new();
    for o in options {
        let Some((name, text)) = o.split_once('=') else {
            eprintln!("--options takes name=options");
            return ExitCode::from(2);
        };
        options_of.insert(name.to_string(), text.to_string());
    }
    if let Err(e) = fs::create_dir_all(out) {
        eprintln!("can't create {}: {e}", out.display());
        return ExitCode::from(2);
    }

    let started = Instant::now();
    let mut sections = sections(tier);
    let hash = fingerprint(tier, &sections);
    // (after the fingerprint: the private section is nobody else's to match)
    let private_key = private_seed().map(private_key);
    if let Some(private) = private_section(tier, &sections) {
        sections.push(private);
    }
    let tier_profiles = profiles(tier);
    let per_program = tier_profiles.len();
    let twice = tier.twice();
    let programs = sections.iter().map(|s| s.programs.len()).sum::<usize>();
    println!(
        "suite {SUITE} {} ({hash}): {programs} programs at {} profiles, ready in {:.1}s",
        tier.name(),
        per_program,
        started.elapsed().as_secs_f64()
    );

    let jobs = sections
        .iter()
        .enumerate()
        .flat_map(|(s, section)| (0..section.programs.len()).flat_map(move |p| (0..per_program).map(move |q| (s, p, q))))
        .collect::<Vec<_>>();
    for decompiler in &decompilers {
        let started = Instant::now();
        let outcomes = jobs
            .par_iter()
            .map(|&(s, p, q)| {
                let program = &sections[s].programs[p];
                // (a program's own compiler options, and the tier's transform level)
                let base = tier_profiles[q];
                let profile = Profile { extra: Extra { transform: base.extra.transform, obfuscate: base.extra.obfuscate, env: base.extra.env, broken: base.extra.broken, typed: base.extra.typed, compiler: base.extra.compiler, readable: base.extra.readable, spoof: base.extra.spoof, type_info: base.extra.type_info.max(program.extra.type_info), ..program.extra }, ..base };
                let mut verdict = roundtrip::check_with(&program.source, program.library.as_ref(), profile, decompiler, twice);
                let (kind, detail, quality, calls, stable) = (verdict.kind, std::mem::take(&mut verdict.detail), verdict.quality.take(), verdict.calls.take(), verdict.stable.take());
                // without --reduce the verdict in hand is the entry; with it, only the failures that
                // make the gallery are reduced, after the run
                let entry = (gallery && kind.is_failure()).then(|| {
                    verdict.detail = detail.clone();
                    let section = &sections[s];
                    let e = (!reduce).then(|| gallery::entry(section.id, &program.name, &program.source, program.library.as_ref(), profile, decompiler, verdict, false));
                    (section.id, (s, p, q, e))
                });
                (kind, detail, quality, entry, calls, stable)
            })
            .collect::<Vec<_>>();
        let seconds = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;

        let mut next = outcomes.iter();
        let mut totals = BTreeMap::<Kind, usize>::new();
        let mut overall = Score::default();
        let mut same_calls = Score::default();
        let mut same_output = Score::default();
        let mut passes = Vec::new();
        let mut out_sections = Vec::new();
        let mut private = None;
        for section in &sections {
            // the private section counts only toward its own score
            let public = section.id != "private";
            let mut score = Score::default();
            let tests = section
                .programs
                .iter()
                .map(|program| {
                    let mut results = String::new();
                    let mut details = BTreeMap::new();
                    let mut calls = String::new();
                    let mut call_details = BTreeMap::new();
                    let mut stable = String::new();
                    let mut stable_details = BTreeMap::new();
                    for base in &tier_profiles {
                        let (kind, detail, quality, _, same, again) = next.next().unwrap();
                        if twice && public {
                            match again {
                                Some(Ok(())) => {
                                    stable.push('s');
                                    same_output.passed += 1;
                                    same_output.total += 1;
                                }
                                Some(Err(why)) => {
                                    stable.push('d');
                                    same_output.total += 1;
                                    stable_details.insert(base.to_string(), first_line(why));
                                }
                                None => stable.push('-'),
                            }
                        }
                        match same.as_ref().filter(|_| public) {
                            Some(Ok(())) => {
                                calls.push('s');
                                same_calls.passed += 1;
                                same_calls.total += 1;
                            }
                            Some(Err(why)) => {
                                calls.push('d');
                                same_calls.total += 1;
                                call_details.insert(base.to_string(), first_line(why));
                            }
                            None => calls.push('-'),
                        }
                        results.push(letter(*kind));
                        if public {
                            *totals.entry(*kind).or_default() += 1;
                        }
                        if *kind != Kind::Unusable {
                            score.total += 1;
                        }
                        if *kind == Kind::Pass {
                            score.passed += 1;
                        } else {
                            details.insert(base.to_string(), first_line(detail));
                        }
                        if public {
                            passes.extend(quality.as_ref());
                        }
                    }
                    TestOut { name: program.name.clone(), about: program.about.clone(), results, details, calls, call_details, stable, stable_details }
                })
                .collect();
            if !public {
                private = Some(PrivateOut { score, key: private_key.clone().unwrap_or_default(), programs: section.programs.len() });
                continue;
            }
            overall.passed += score.passed;
            overall.total += score.total;
            out_sections.push(SectionOut { id: section.id, title: section.title, about: section.about.clone(), score, tests });
        }

        let name = decompiler.name().to_string();
        let result = BenchResult {
            format: "rosetta-result",
            schema: 1,
            rosetta: env!("CARGO_PKG_VERSION"),
            luau: LUAU,
            suite: SuiteInfo { name: SUITE, tier: tier.name(), hash: hash.clone() },
            decompiler: DecompilerInfo { version: version_of.get(&name).cloned(), options: options_of.get(&name).cloned(), name: name.clone() },
            created: now_utc(),
            seconds,
            threads: rayon::current_num_threads(),
            profiles: tier_profiles.iter().map(Profile::to_string).collect(),
            letters: LETTERS.into_iter().collect(),
            score: overall,
            totals,
            same_calls,
            same_output: twice.then_some(same_output),
            sections: out_sections,
            quality: (!passes.is_empty()).then(|| Summary::of(&passes)),
            private,
        };
        let file_name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let path: PathBuf = out.join(format!("{file_name}-{}.json", tier.name()));
        fs::write(&path, serde_json::to_string(&result).unwrap() + "\n").expect("write result");
        if gallery {
            let (kept, omitted) = gallery::cap(outcomes.into_iter().filter_map(|o| o.3).filter(|(id, _)| *id != "private").collect());
            let entries = kept
                .into_par_iter()
                .map(|(s, p, q, e)| {
                    e.unwrap_or_else(|| {
                        let program = &sections[s].programs[p];
                        let base = tier_profiles[q];
                        let profile = Profile { extra: Extra { transform: base.extra.transform, obfuscate: base.extra.obfuscate, env: base.extra.env, broken: base.extra.broken, typed: base.extra.typed, compiler: base.extra.compiler, readable: base.extra.readable, spoof: base.extra.spoof, type_info: base.extra.type_info.max(program.extra.type_info), ..program.extra }, ..base };
                        let verdict = roundtrip::check(&program.source, program.library.as_ref(), profile, decompiler);
                        let shrink = verdict.kind.is_failure();
                        gallery::entry(sections[s].id, &program.name, &program.source, program.library.as_ref(), profile, decompiler, verdict, shrink)
                    })
                })
                .collect::<Vec<_>>();
            let count = write_gallery(&gallery_path(&path), &result.suite, &name, reduce, entries, omitted);
            println!("  gallery: {count} failures -> {}", gallery_path(&path).display());
        }
        let parts = result.sections.iter().map(|s| format!("{} {}/{}", s.id, s.score.passed, s.score.total)).collect::<Vec<_>>();
        println!(
            "{name}: {}/{} ({:.1}%) | {} | same calls on {}/{} passes{} | {seconds:.1}s -> {}",
            overall.passed,
            overall.total,
            overall.passed as f64 * 100.0 / overall.total.max(1) as f64,
            parts.join(", "),
            same_calls.passed,
            same_calls.total,
            if twice { format!(", same output again on {}/{}", same_output.passed, same_output.total) } else { String::new() },
            path.display()
        );
        if let Some(p) = &result.private {
            println!("  private: {}/{} ({:.1}%, key {})", p.score.passed, p.score.total, p.score.passed as f64 * 100.0 / p.score.total.max(1) as f64, p.key);
        }
        if sign_results && let Err(e) = sign(&path) {
            eprintln!("  couldn't sign {}: {e}", path.display());
        }
        if upload {
            match share(&path, &format!("rosetta {} {name} {}", SUITE, tier.name())) {
                Ok(link) => println!("  shared: {link}"),
                Err(e) => eprintln!("  couldn't upload {}: {e}", path.display()),
            }
        }
    }
    ExitCode::SUCCESS
}

const SITE: &str = "https://rosetta.wtf/";

// The private half of the key the website checks signed results with. It never goes in the repo:
// ROSETTA_SIGNING_KEY names it, or it's ~/.config/rosetta/signing-key.pem
fn signing_key() -> PathBuf {
    std::env::var_os("ROSETTA_SIGNING_KEY").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/rosetta/signing-key.pem")
    })
}

// Signs a result file in place: an ECDSA P-256 signature (SHA-256, r and s as 64 raw bytes, the
// form the browser's WebCrypto checks) over the file exactly as bench wrote it, added as a last
// "signature" field. The viewer takes that field back off and checks the rest. Needs openssl
pub fn sign(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes.clone()).map_err(|_| "not UTF-8")?;
    if text.contains("\"signature\":") {
        return Err("already signed".into());
    }
    let Some(body) = text.strip_suffix("}\n") else { return Err("doesn't end the way bench writes a result".into()) };
    let key = signing_key();
    if !key.exists() {
        return Err(format!("no signing key at {}", key.display()));
    }
    let mut child = std::process::Command::new("openssl")
        .args(["dgst", "-sha256", "-binary", "-sign"])
        .arg(&key)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("openssl: {e}"))?;
    use std::io::Write;
    child.stdin.take().unwrap().write_all(&bytes).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let raw = der_to_raw(&out.stdout).ok_or("openssl's signature isn't the DER openssl writes")?;
    fs::write(path, format!("{body},\"signature\":\"{}\"}}\n", base64(&raw))).map_err(|e| e.to_string())
}

// DER's SEQUENCE { INTEGER r, INTEGER s } as r and s, 32 bytes each
fn der_to_raw(der: &[u8]) -> Option<[u8; 64]> {
    let mut at = 2;
    if der.first() != Some(&0x30) {
        return None;
    }
    let mut out = [0u8; 64];
    for half in 0..2 {
        if der.get(at) != Some(&0x02) {
            return None;
        }
        let len = *der.get(at + 1)? as usize;
        let int = der.get(at + 2..at + 2 + len)?;
        let int = &int[int.iter().position(|&b| b != 0).unwrap_or(int.len())..];
        if int.len() > 32 {
            return None;
        }
        out[half * 32 + 32 - int.len()..half * 32 + 32].copy_from_slice(int);
        at += 2 + len;
    }
    Some(out)
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= chunk.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

// Uploads a result to Rubiš (https://rubis.app), a paste service with an open API, as a public
// scrap, and returns a link that opens it in the website's viewer. Sharing, not verification:
// the viewer still checks it against the official results
fn share(path: &Path, title: &str) -> Result<String, String> {
    let encoded = title.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let url = format!("https://api.rubis.app/v2/scrap?public=true&title={encoded}");
    let output = std::process::Command::new("curl")
        .args(["-sS", "-m", "60", "-X", "POST", "-H", "Content-Type: text/plain", "--data-binary"])
        .arg(format!("@{}", path.display()))
        .arg(&url)
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| format!("unexpected reply: {}", String::from_utf8_lossy(&output.stdout).chars().take(200).collect::<String>()))?;
    let id = reply["scrapID"].as_str().filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).ok_or_else(|| format!("no scrap id in the reply: {reply}"))?;
    Ok(format!("{SITE}result?rubis={id}"))
}

// `rosetta gallery`: the gallery for a result that already exists, from rerunning only the round
// trips it says failed. The programs come from this build, so the suite hash has to match
pub fn backfill(result: &Path, spec: &str, reduce: bool) -> ExitCode {
    let fail = |e: String| {
        eprintln!("{}: {e}", result.display());
        ExitCode::from(2)
    };
    let data: serde_json::Value = match fs::read_to_string(result).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    let field = |path: &[&str]| path.iter().try_fold(&data, |v, k| v.get(k)).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    if field(&["format"]) != "rosetta-result" {
        return fail("not a rosetta result".into());
    }
    if field(&["suite", "name"]) != SUITE {
        return fail(format!("suite {}, but this build runs {SUITE}", field(&["suite", "name"])));
    }
    let Some(tier) = Tier::from_name(&field(&["suite", "tier"])) else { return fail("unknown tier".into()) };
    let sections = sections(tier);
    let hash = fingerprint(tier, &sections);
    if field(&["suite", "hash"]) != hash {
        return fail(format!("suite hash {}, but this build's {} is {hash}", field(&["suite", "hash"]), tier.name()));
    }
    let decompiler = match External::parse(spec) {
        Ok(d) => d,
        Err(e) => return fail(format!("--decompiler: {e}")),
    };
    let tier_profiles = profiles(tier);
    let mut jobs = Vec::new();
    for section in data["sections"].as_array().into_iter().flatten() {
        let Some(s) = sections.iter().position(|x| Some(x.id) == section["id"].as_str()) else { continue };
        for test in section["tests"].as_array().into_iter().flatten() {
            let Some(p) = sections[s].programs.iter().position(|x| Some(x.name.as_str()) == test["name"].as_str()) else { continue };
            for (q, l) in test["results"].as_str().unwrap_or_default().chars().enumerate() {
                if let Some(&(_, kind)) = LETTERS.iter().find(|(c, _)| *c == l)
                    && kind.is_failure()
                    && q < tier_profiles.len()
                {
                    jobs.push((sections[s].id, (s, p, q, kind)));
                }
            }
        }
    }
    let (jobs, omitted) = gallery::cap(jobs);
    let started = Instant::now();
    println!("rerunning {} failed round trips of {} ({} past the per-section cap left out)", jobs.len(), result.display(), omitted.values().sum::<usize>());
    let entries = jobs
        .par_iter()
        .map(|&(s, p, q, recorded)| {
            let program = &sections[s].programs[p];
            let base = tier_profiles[q];
            let profile = Profile { extra: Extra { transform: base.extra.transform, obfuscate: base.extra.obfuscate, env: base.extra.env, broken: base.extra.broken, typed: base.extra.typed, compiler: base.extra.compiler, readable: base.extra.readable, spoof: base.extra.spoof, type_info: base.extra.type_info.max(program.extra.type_info), ..program.extra }, ..base };
            let verdict = roundtrip::check(&program.source, program.library.as_ref(), profile, &decompiler);
            let differs = verdict.kind != recorded;
            let shrink = reduce && verdict.kind.is_failure();
            let mut e = gallery::entry(sections[s].id, &program.name, &program.source, program.library.as_ref(), profile, &decompiler, verdict, shrink);
            if differs {
                e.recorded = Some(recorded);
            }
            e
        })
        .collect::<Vec<_>>();
    let changed = entries.iter().filter(|e| e.recorded.is_some()).count();
    let suite = SuiteInfo { name: SUITE, tier: tier.name(), hash };
    let path = gallery_path(result);
    let count = write_gallery(&path, &suite, &field(&["decompiler", "name"]), reduce, entries, omitted);
    println!("{count} failures -> {} ({changed} ended differently this time) in {:.1}s", path.display(), started.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}
