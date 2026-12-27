// The all-in-one run: the hand-written cases, a fixed set of generated programs and a fixed set of
// mutants, at every profile of a tier, written as one JSON result per decompiler. Everything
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
use serde::{Deserialize, Serialize};

use crate::{
    cache::{self, Journal},
    decompiler::{Decompiler, External},
    gallery,
    generator::{self, Grammar},
    luau::{Extra, Library, Profile},
    mutate,
    quality::Summary,
    roundtrip::{self, Kind},
};

// Bump when anything below changes which programs run or how they're graded
pub const SUITE: &str = "rosetta-8";
pub const LUAU: &str = "0.748";
const MUTATION_SEED: u64 = 1;
const FUZZ_START: u64 = 1000;
// generated programs and mutants made, and how many of each are kept: the ones whose bytecode does
// the most, picked without looking at any decompiler
const POOL: usize = 1000;
const KEPT: usize = 30;
// and how many of each the private section keeps
const PRIVATE_KEPT: usize = 40;
// what a wrong output costs in the ranking, in passes. A refusal or a crash costs nothing more than
// the pass it isn't: whoever reads the output knows. Wrong code that looks right is worse than none
const WRONG_COSTS: f64 = 0.5;
// one pass in this many is decompiled a second time, and every pass is once one of them differs.
// Until 2026-12-27 it was every pass: that was nearly half of all requests, and in rosetta-8's first
// ten results it changed no verdict (one decompiler's output differed, on two passes in five)
const AGAIN_ONE_IN: u64 = 10;
// how many round trips bench --quick runs
const QUICK: usize = 150;
const QUICK_HASH: &str = "quick-";

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Tier {
    /// What the compiler writes, today's and two older releases': the output has to do what the
    /// original did, down to the globals it touches and their order
    Correct,
    /// Bytecode no compiler wrote: rewritten to look different and do the same (see transform.rs),
    /// or with its hints made to lie (see spoof.rs)
    Hostile,
    /// What a decompiler gets back beyond behavior: source that reads like the original's, and the
    /// types of its functions
    Recovery,
    /// Bytecode broken on purpose (see malformed.rs), one way per profile: a decompiler passes when
    /// it ends on its own, refusing or not, and fails when it crashes or hangs. A pass or fail
    /// badge more than a score
    Malformed,
}

impl Tier {
    const ALL: [Tier; 4] = [Tier::Correct, Tier::Hostile, Tier::Recovery, Tier::Malformed];

    fn from_name(name: &str) -> Option<Tier> {
        Tier::ALL.into_iter().find(|t| t.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Tier::Correct => "correct",
            Tier::Hostile => "hostile",
            Tier::Recovery => "recovery",
            Tier::Malformed => "malformed",
        }
    }

    // whether passes are decompiled a second time (see AGAIN_ONE_IN and roundtrip::check_with)
    fn twice(self) -> bool {
        self != Tier::Malformed
    }
}

// The profiles a tier runs every program at. There are fewer than there could be on purpose: on
// rosetta-7's results the debug level changed 1% of verdicts at -O0 and -O1 and 4% at -O2, and
// -O0 told decompilers apart least, so no tier spends round trips on every combination
pub fn profiles(tier: Tier) -> Vec<Profile> {
    let at = |opt, debug, extra| Profile { opt, debug, extra };
    match tier {
        // three with every global and library field logged (e2), which turns the VM's fast paths
        // off, and one as Roblox runs it, where they're on and imports are looked up once: each
        // catches what the other can't see. Then two compiled by older releases, bytecode v3 and v6.
        // (v4 and v5 told nobody apart from v6 on rosetta-7)
        Tier::Correct => {
            let e = Extra { env: 2, ..Extra::NONE };
            let k = |compiler| Extra { compiler, ..Extra::NONE };
            vec![at(0, 1, e), at(1, 2, e), at(2, 1, e), at(2, 2, Extra::NONE), at(2, 1, k(590)), at(1, 2, k(663))]
        }
        // the rewrites, two of them stripped (debug level 0: no names, no line info at all) as some
        // dumps are, then the lies. Each level of either has the ones below it in it, and -O0 has no
        // fast calls to lie about
        Tier::Hostile => {
            let x = |transform| Extra { transform, ..Extra::NONE };
            let s = |spoof| Extra { spoof, ..Extra::NONE };
            vec![
                at(0, 0, x(1)),
                at(1, 0, x(2)),
                at(2, 1, x(4)),
                at(1, 2, x(6)),
                at(2, 2, x(7)),
                at(1, 1, s(1)),
                at(2, 2, s(3)),
                at(2, 1, s(4)),
            ]
        }
        // readable source from plain bytecode, then from bytecode full of junk and branches that
        // always go one way (x3), which has to be cleaned up to read like anything; then types
        Tier::Recovery => {
            let r = Extra { readable: 1, ..Extra::NONE };
            let y = Extra { type_info: 1, typed: 1, ..Extra::NONE };
            vec![at(2, 1, r), at(2, 2, r), at(2, 1, Extra { transform: 3, ..r }), at(1, 1, y), at(2, 2, y)]
        }
        Tier::Malformed => Profile::ALL.iter().zip(1..).map(|(p, broken)| at(p.opt, p.debug, Extra { broken, ..Extra::NONE })).collect(),
    }
}

// Why a tier's profile isn't run for a program, when it would say nothing or nothing fair
fn not_run(program: &Program, profile: Profile) -> Option<&'static str> {
    // a function's inferred name changed between releases (`local f = function` has none before
    // 588), so the case that prints names would fail whoever decompiled it
    if profile.extra.compiler > 0 && program.name.starts_with("debug_observable") {
        return Some("older releases name functions differently");
    }
    // and x4 and up make up every function's name
    if profile.extra.transform >= 4 && program.name.starts_with("debug_observable") {
        return Some("it prints its functions' names, which are made up here");
    }
    if profile.extra.readable > 0 && program.name == "dead_code" {
        return Some("most of its source never made it into the bytecode");
    }
    if profile.extra.readable > 0 && program.name == "if_local" {
        return Some("its loops only read like this in experimental syntax");
    }
    if profile.extra.transform >= 2 && program.name == "vector_imports" {
        return Some("the rewrites take imports apart, which this program can tell");
    }
    if profile.extra.typed > 0 && !crate::luau::compile(&program.source, profile).is_ok_and(|b| roundtrip::has_types(&b)) {
        return Some("no types to bring back");
    }
    None
}

#[derive(Serialize, Deserialize)]
struct Program {
    name: String,
    about: Option<String>,
    source: String,
    extra: Extra,
    // a library case's spec, which runs after the program and grades it
    #[serde(skip)]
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

// What the leaderboard ranks by: the passes, less WRONG_COSTS for every output that ran and did
// something else, over the round trips that count. Public and private programs together, so doing
// well only on the programs anyone can look at isn't enough
#[derive(Serialize)]
struct Ranking {
    passed: usize,
    wrong: usize,
    total: usize,
    wrong_costs: f64,
    // 0..100
    percent: f64,
}

impl Ranking {
    fn new(score: Score, wrong: usize) -> Ranking {
        let points = (score.passed as f64 - WRONG_COSTS * wrong as f64).max(0.0);
        let percent = points * 100.0 / score.total.max(1) as f64;
        Ranking { passed: score.passed, wrong, total: score.total, wrong_costs: WRONG_COSTS, percent: (percent * 100.0).round() / 100.0 }
    }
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
    // in the tiers that decompile passes twice: one letter per profile, 's' where the second
    // output was the same text, 'd' where it differed (and was still right), '-' for one that wasn't, or isn't a pass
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
    // the public programs' score, which anyone can rerun
    score: Score,
    ranking: Ranking,
    totals: BTreeMap<Kind, usize>,
    // of the passes, how many also made the same calls that change things, in the same order
    same_calls: Score,
    // in the tiers that decompile passes twice, how many of those that were gave the same text again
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
    // how many of the outputs were wrong, for the ranking
    wrong: usize,
    // the secret's SHA-256, published before it's used: when the suite retires the secret is too,
    // and anyone can check it was the one all along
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

const LETTERS: [(char, Kind); 8] = [
    ('p', Kind::Pass),
    ('w', Kind::Mismatch),
    ('c', Kind::RecompileFailed),
    ('f', Kind::DecompileFailed),
    ('r', Kind::Refused),
    ('u', Kind::Unusable),
    // did the right thing, but didn't bring back the types or the readable source the profile asks for
    ('m', Kind::Missed),
    ('n', Kind::NotRun),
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
// comment. The last 12 are from a second search on Luau 0.748 (2026-12-24), where nine decompilers got
// the same 900 programs (nasty 30000..30600, full 40000..40300, at O2g1 and O1g2) and stopped once
// four had come back wrong; the first four of each are here. Sunberry, Tovek, luacid, luarust and
// Oracle got none wrong. A generator change makes these other programs: search again then
const GAUNTLET: [(Grammar, u64); 38] = [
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
    (Grammar::Nasty, 30028), // fission
    (Grammar::Nasty, 30063), // fission
    (Grammar::Nasty, 30111), // luaudec
    (Grammar::Nasty, 30155), // fission
    (Grammar::Nasty, 30162), // fission
    (Grammar::Nasty, 30225), // annonya
    (Grammar::Nasty, 30297), // composite
    (Grammar::Nasty, 30300), // luaudec
    (Grammar::Nasty, 30381), // luaudec
    (Grammar::Nasty, 30465), // annonya
    (Grammar::Nasty, 30494), // annonya
    (Grammar::Nasty, 30557), // annonya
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

    if tier == Tier::Malformed {
        // breaking a program says as much about a small one as about a big one: the cases are enough
        let about = format!("the {} programs in cases/, their bytecode broken", cases.len());
        return vec![Section { id: "cases", title: "hand-written cases", about, programs: cases }];
    }

    let seeds = FUZZ_START..FUZZ_START + POOL as u64;

    let pool = cases.iter().map(|c| (c.name.clone(), c.source.clone())).collect::<Vec<_>>();
    let pool_hash = mutate::pool_hash(&pool);
    // picking 60 programs out of 2,000 is most of what a run does before its first decompile
    let (generated, mutants) = cache::picked("public", &pool_parts(&cases), || {
        let generated = seeds
            .clone()
            .into_par_iter()
            .map(|seed| {
                let (grammar, name) = generator::bench_program(seed);
                Program { name, about: None, source: generator::generate(seed, grammar).render(), extra: Extra::default(), library: None }
            })
            .collect::<Vec<_>>();
        let (mutants, _) = mutate::evolve(pool, MUTATION_SEED, POOL, false);
        let mutants = spread(mutants, KEPT, |m| {
            let source = m.file_text();
            Program { name: m.name.clone(), about: Some(format!("{} of {}: {}", m.name, m.origin, m.ops.join(", "))), extra: m.extra, source, library: None }
        });
        (hardest(generated, KEPT), mutants)
    });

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

    let picked = format!(", the {KEPT} with the most bytecode features");
    let limits = crate::limits::programs()
        .into_iter()
        .map(|l| Program { name: l.name.to_string(), about: Some(l.about.to_string()), source: l.source, extra: Extra::NONE, library: None })
        .collect::<Vec<_>>();

    vec![
        Section {
            id: "cases",
            title: "hand-written cases",
            about: format!("the {} programs in cases/, each a shape that has tripped decompilers up", cases.len()),
            programs: cases,
        },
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
                "mutate --count {POOL} --seed {MUTATION_SEED} over the cases{picked}, one of a case before a second of any (pool {pool_hash}, mutator {})",
                mutate::MUTATOR_VERSION
            ),
            programs: mutants,
        },
    ]
}

// The private section: programs nobody outside sees, so a decompiler can't be tuned to them. They
// come from a secret in ~/.config/rosetta/private-seed-<suite> (or the file ROSETTA_PRIVATE_SEED
// names), which never goes in the repo. Without it there's no private section. It counts toward
// the ranking, and stays out of the fingerprint, the public score and the gallery
fn private_secret() -> Result<Option<String>, String> {
    let path = std::env::var_os("ROSETTA_PRIVATE_SEED")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(format!(".config/rosetta/private-seed-{SUITE}")));
    let Ok(text) = fs::read_to_string(&path) else { return Ok(None) };
    let text = text.trim();
    // its hash is public, so it has to be too long to guess
    if text.len() < 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{}: a private seed is 64 hex digits, as `openssl rand -hex 32` writes them", path.display()));
    }
    Ok(Some(text.to_string()))
}

fn sha256(text: &str) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes()).into()
}

// Names the secret without giving it away: what `printf %s "$seed" | sha256sum` prints
fn commitment(secret: &str) -> String {
    sha256(secret).iter().map(|b| format!("{b:02x}")).collect()
}

// `rosetta private-key`: the commitment to publish before a suite's first result
pub fn print_commitment() -> ExitCode {
    match private_secret() {
        Ok(Some(secret)) => {
            println!("{SUITE} {}", commitment(&secret));
            ExitCode::SUCCESS
        }
        Ok(None) => {
            eprintln!("no private seed for {SUITE}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn pool_parts(cases: &[Program]) -> Vec<&[u8]> {
    cases.iter().flat_map(|c| [c.name.as_bytes(), c.source.as_bytes()]).collect()
}

fn private_section(tier: Tier, secret: &str, public: &[Section]) -> Option<Section> {
    if tier == Tier::Malformed {
        return None;
    }
    let cases = public.iter().find(|s| s.id == "cases").map(|s| &s.programs[..]).unwrap_or_default();
    let mut parts = pool_parts(cases);
    parts.push(secret.as_bytes());
    let programs = cache::picked("private", &parts, || private_programs(secret, cases));
    Some(Section { id: "private", title: "private", about: format!("{} programs from a secret seed", programs.len()), programs })
}

fn private_programs(secret: &str, cases: &[Program]) -> Vec<Program> {
    // a stream of its own for each kind of program
    let stream = |what: &str| crate::rng::Rng::new(u64::from_le_bytes(sha256(&format!("{SUITE} {what} {secret}"))[..8].try_into().unwrap()));
    let mut programs = Vec::new();
    let mut rng = stream("generated");
    let seeds = (0..PRIVATE_KEPT * 4).map(|_| rng.next()).collect::<Vec<_>>();
    let generated = seeds
        .into_par_iter()
        .map(|seed| {
            let (grammar, _) = generator::bench_program(seed);
            Program { name: String::new(), about: None, source: generator::generate(seed, grammar).render(), extra: Extra::NONE, library: None }
        })
        .collect::<Vec<_>>();
    programs.extend(hardest(generated, PRIVATE_KEPT).into_iter().enumerate().map(|(i, p)| Program { name: format!("private-g{}", i + 1), ..p }));
    let pool = cases.iter().map(|c| (c.name.clone(), c.source.clone())).collect::<Vec<_>>();
    let (mutants, _) = mutate::evolve(pool, stream("mutants").next(), PRIVATE_KEPT * 4, false);
    let mutants = spread(mutants, PRIVATE_KEPT, |m| Program { name: String::new(), about: None, extra: m.extra, source: m.file_text(), library: None });
    programs.extend(mutants.into_iter().enumerate().map(|(i, p)| Program { name: format!("private-m{}", i + 1), ..p }));
    // the cases that take input, with inputs of their own: their directive line swapped for one
    // with private numbers (a comment, so the bytecode is the same)
    let mut rng = stream("inputs");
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
    programs
}

// the n mutants with the most bytecode features, in their original order, with one of every case
// before a second of any: left to the features alone, 13 of 30 came from the same case, and one bug
// that case finds counted 13 times
fn spread(mutants: Vec<mutate::Mutant>, n: usize, program: impl Fn(mutate::Mutant) -> Program) -> Vec<Program> {
    let origins = mutants.iter().map(|m| m.origin.clone()).collect::<Vec<_>>();
    let programs = mutants.into_iter().map(program).collect::<Vec<_>>();
    let by_features = by_features(&programs);
    let mut turns = vec![0; programs.len()];
    let mut taken = BTreeMap::<&str, usize>::new();
    for &i in &by_features {
        let turn = taken.entry(&origins[i]).or_default();
        turns[i] = *turn;
        *turn += 1;
    }
    let mut order = by_features;
    // (a stable sort: the features still decide within a turn)
    order.sort_by_key(|&i| turns[i]);
    keep(programs, &order, n)
}

// the n programs with the most bytecode features, kept in their original order
fn hardest(programs: Vec<Program>, n: usize) -> Vec<Program> {
    let order = by_features(&programs);
    keep(programs, &order, n)
}

// programs' indices, the one with the most bytecode features first
fn by_features(programs: &[Program]) -> Vec<usize> {
    let counts = programs.par_iter().map(|p| mutate::feature_count(&p.source, p.extra)).collect::<Vec<_>>();
    let mut order = (0..programs.len()).collect::<Vec<_>>();
    order.sort_by(|&a, &b| counts[b].cmp(&counts[a]).then(a.cmp(&b)));
    order
}

fn keep(programs: Vec<Program>, order: &[usize], n: usize) -> Vec<Program> {
    let mut keep = vec![false; programs.len()];
    for &i in order.iter().take(n) {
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
    match tier {
        Tier::Correct => {
            feed(crate::luau::OBSERVED_VERSION);
            feed(crate::luau::MATRIX_VERSION);
        }
        Tier::Hostile => {
            feed(crate::transform::VERSION);
            feed(crate::transform::spoof::VERSION);
        }
        Tier::Recovery => {
            feed(crate::quality::READABLE_VERSION);
            feed(crate::transform::VERSION);
        }
        Tier::Malformed => feed(crate::malformed::VERSION),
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

// what a program's bytecode does when it's run the way the program asks to be
fn observe(program: &Program, bytecode: &[u8], watch: Extra) -> crate::luau::Observation {
    crate::luau::with_side(&program.source, || crate::luau::run_env(bytecode, program.library.as_ref(), watch))
}

// Checks the spoofs without a decompiler: that spoofing is deterministic, that what it gives
// back still reads as bytecode, that it runs, and how often the lies change what a program does
pub fn spoof_check(show: usize, only: Option<&str>, level: Option<u8>) -> ExitCode {
    use crate::transform::spoof;
    let started = Instant::now();
    let sections = sections(Tier::Hostile);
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
                    let want = observe(program, &bytecode, watch);
                    let seen = observe(program, &a, watch);
                    if seen.ending == crate::luau::Ending::TimedOut || want.ending == crate::luau::Ending::TimedOut {
                        t.unusable += 1;
                    } else if seen != want {
                        t.changed += 1;
                    }
                    // and it can't come from what the harness leaves behind on the stack or the heap, which
                    // no source could say (checked where the compiler's own bytecode doesn't care either)
                    let bare = |b: &[u8]| crate::luau::untraced(|| observe(program, b, watch));
                    if seen.ending != crate::luau::Ending::TimedOut
                        && let without = bare(&a)
                        && without != seen
                        && bare(&bytecode) == want
                    {
                        t.broken.push(format!("{name}: does something else without the tracer: {}", roundtrip::first_difference(&seen, &without)));
                    }
                    // the same run twice: the reference has to be one thing
                    let again = observe(program, &a, watch);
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

// Checks the transform against a tier's programs without any decompiler: that reading and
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
                Ok(c) => {
                    let again = c.write();
                    let at = again.iter().zip(&bytecode).position(|(a, b)| a != b).unwrap_or(again.len().min(bytecode.len()));
                    t.identity.push(format!("{} {profile}: written back differently at byte {at} ({} bytes for {})", program.name, again.len(), bytecode.len()));
                }
                Err(e) => t.identity.push(format!("{} {profile}: {e}", program.name)),
            }
            let want = observe(program, &bytecode, Extra::NONE);
            if want.ending == crate::luau::Ending::TimedOut {
                t.unusable += 1;
                return t;
            }
            for level in 1..=crate::transform::LEVELS {
                // (a program that can tell a rewrite happened isn't run at that level)
                if not_run(program, Profile { extra: Extra { transform: level, ..Extra::NONE }, ..base }).is_some() {
                    continue;
                }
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
                        let seen = observe(program, &rewritten, Extra::NONE);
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

// A decompiler that hands back the program's own source: it knows each one by its bytecode
struct Perfect(std::collections::HashMap<Vec<u8>, String>);

impl Decompiler for Perfect {
    fn name(&self) -> &str {
        "perfect"
    }

    fn decompile(&self, bytecode: &[u8]) -> (Result<String, String>, std::time::Duration) {
        let source = self.0.get(bytecode).cloned().ok_or_else(|| "unsupported: bytecode it wasn't told about".to_string());
        (source, std::time::Duration::ZERO)
    }
}

// Checks a tier's grading without a decompiler: getting every program's own source back has to pass
// everywhere, or a decompiler would be failed for being right. Two things it can't check: a spoofed
// program's source is the wrong answer by design, and older compilers made something else of a few
// programs (some constants fold to other digits, for one), which the bytecode shows and the source
// doesn't
pub fn perfect_check(tier: Tier, show: usize, only: Option<&str>) -> ExitCode {
    let started = Instant::now();
    let sections = sections(tier);
    let programs = sections.iter().flat_map(|s| &s.programs).filter(|p| only.is_none_or(|o| p.name == o)).collect::<Vec<_>>();
    let tier_profiles = profiles(tier).into_iter().filter(|p| p.extra.spoof == 0 && p.extra.broken == 0 && p.extra.compiler == 0).collect::<Vec<_>>();
    let jobs = programs.iter().flat_map(|p| tier_profiles.iter().map(move |q| (*p, *q))).collect::<Vec<_>>();
    let results = jobs
        .par_iter()
        .map(|&(program, base)| {
            if not_run(program, base).is_some() {
                return (Kind::NotRun, String::new());
            }
            let profile = base.with_program(program.extra);
            let (main, modules) = crate::luau::split_modules(&program.source);
            let texts = if modules.is_empty() { vec![program.source.clone()] } else { modules.into_iter().map(|(_, t)| t).chain([main]).collect() };
            let mut answers = std::collections::HashMap::new();
            for text in texts {
                if let Ok(b) = crate::luau::compile(&text, profile) {
                    let given = if profile.extra.transform > 0 { crate::transform::apply(&b, profile.extra.transform).unwrap_or(b) } else { b };
                    answers.insert(given, text);
                }
            }
            let verdict = roundtrip::check(&program.source, program.library.as_ref(), profile, &Perfect(answers));
            (verdict.kind, format!("{} {profile}: {}", program.name, first_line(&verdict.detail)))
        })
        .collect::<Vec<_>>();
    let count = |k| results.iter().filter(|r| r.0 == k).count();
    let failed = results.iter().filter(|r| r.0.counts() && r.0 != Kind::Pass).collect::<Vec<_>>();
    println!(
        "{}: {} programs, {} round trips in {:.1}s: {} pass, {} don't, {} unusable, {} not run",
        tier.name(),
        programs.len(),
        jobs.len(),
        started.elapsed().as_secs_f64(),
        count(Kind::Pass),
        failed.len(),
        count(Kind::Unusable),
        count(Kind::NotRun)
    );
    for (kind, detail) in failed.iter().copied().chain(results.iter().filter(|r| r.0 == Kind::Unusable)).take(show) {
        println!("  {kind:?} {detail}");
    }
    if failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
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

// bench's switches: see main.rs
pub struct Asked {
    pub upload: bool,
    pub sign: bool,
    pub gallery: bool,
    pub reduce: bool,
    pub quick: bool,
    pub resume: bool,
}

// A number for a round trip that says nothing about it and never changes, to pick some of them by
fn lot(what: &str, section: &Section, program: &Program, profile: Profile) -> u64 {
    u64::from_le_bytes(sha256(&format!("{what} {} {} {profile}", section.id, program.name))[..8].try_into().unwrap())
}

// The round trips bench --quick runs: of every profile its share, by lot
fn quick_jobs(jobs: &[(usize, usize, usize)], sections: &[Section], profiles: &[Profile]) -> Vec<bool> {
    let program = |s: usize, p: usize| &sections[s].programs[p];
    let runs = jobs.par_iter().map(|&(s, p, q)| not_run(program(s, p), profiles[q]).is_none()).collect::<Vec<_>>();
    let total = runs.iter().filter(|r| **r).count();
    let mut keep = vec![false; jobs.len()];
    for (q, &profile) in profiles.iter().enumerate() {
        let mut mine = (0..jobs.len()).filter(|&i| runs[i] && jobs[i].2 == q).collect::<Vec<_>>();
        let share = (mine.len() * QUICK + total / 2) / total.max(1);
        mine.sort_by_key(|&i| lot("quick", &sections[jobs[i].0], program(jobs[i].0, jobs[i].1), profile));
        mine.into_iter().take(share).for_each(|i| keep[i] = true);
    }
    keep
}

// How far a quick ranking can be from the whole tier's, 19 times in 20: two standard errors of a
// sample of n round trips out of all, and never less than what 0 failures in n still leaves open
fn quick_error(ranking: &Ranking, all: usize) -> f64 {
    let n = ranking.total.max(1) as f64;
    let (p, w) = (ranking.passed as f64 / n, ranking.wrong as f64 / n);
    let mean = p - WRONG_COSTS * w;
    let spread = p + WRONG_COSTS * WRONG_COSTS * w - mean * mean;
    let left = (1.0 - n / all.max(1) as f64).max(0.0);
    100.0 * (2.0 * (spread.max(0.0) / n * left).sqrt()).max(3.0 / n * left)
}

pub fn run(specs: &[String], tier: Tier, versions: &[String], options: &[String], out: &Path, asked: Asked) -> ExitCode {
    let Asked { upload, sign: sign_results, gallery, reduce, quick, resume } = asked;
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
    let secret = match private_secret() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };

    let started = Instant::now();
    let mut sections = sections(tier);
    // a quick run isn't the suite, so its results don't carry the suite's hash
    let hash = if quick { QUICK_HASH.to_string() } else { String::new() } + &fingerprint(tier, &sections);
    // (after the fingerprint: the private section is nobody else's to match)
    let private_key = secret.as_deref().filter(|_| !quick).map(commitment);
    if let Some(private) = secret.as_deref().filter(|_| !quick).and_then(|s| private_section(tier, s, &sections)) {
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
    let kept = if quick { quick_jobs(&jobs, &sections, &tier_profiles) } else { vec![true; jobs.len()] };
    let runnable = jobs.len() - if quick { jobs.par_iter().filter(|&&(s, p, q)| not_run(&sections[s].programs[p], tier_profiles[q]).is_some()).count() } else { 0 };
    if quick {
        println!("  quick: {} of its {runnable} round trips", kept.iter().filter(|k| **k).count());
    }
    let command_line = std::env::current_dir().unwrap_or_default();
    for external in &decompilers {
        let name = external.name().to_string();
        let file_name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let path: PathBuf = out.join(format!("{file_name}-{}{}.json", tier.name(), if quick { "-quick" } else { "" }));
        let place = fs::canonicalize(out).unwrap_or_else(|_| command_line.join(out)).join(path.file_name().unwrap_or_default());
        let about_it = [version_of.get(&name), options_of.get(&name)].map(|t| t.cloned().unwrap_or_default());
        let run = [hash.as_bytes(), private_key.as_deref().unwrap_or_default().as_bytes(), about_it[0].as_bytes(), about_it[1].as_bytes()];
        let journal = match Journal::open(external, &[place.to_string_lossy().as_bytes()], &run, resume) {
            Ok(j) => j,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        };
        let decompiler = &journal;
        if resume {
            println!("  {name}: {} answers left from the run before", decompiler.known());
        }
        let started = Instant::now();
        let judge = |i: usize, twice: bool| {
            let (s, p, q) = jobs[i];
            let program = &sections[s].programs[p];
            let profile = tier_profiles[q].with_program(program.extra);
            let mut verdict = match (kept[i], not_run(program, tier_profiles[q])) {
                (false, _) => roundtrip::Verdict::new(Kind::NotRun, "not one of the quick run's"),
                (_, Some(why)) => roundtrip::Verdict::new(Kind::NotRun, why),
                _ => roundtrip::check_with(&program.source, program.library.as_ref(), profile, decompiler, twice),
            };
            let (kind, detail, quality, calls, stable) = (verdict.kind, std::mem::take(&mut verdict.detail), verdict.quality.take(), verdict.calls.take(), verdict.stable.take());
            // without --reduce the verdict in hand is the entry; with it, only the failures that
            // make the gallery are reduced, after the run
            let entry = (gallery && kind.is_failure()).then(|| {
                verdict.detail = detail.clone();
                let section = &sections[s];
                let e = (!reduce).then(|| gallery::entry(section.id, &program.name, &program.source, program.library.as_ref(), profile, decompiler, verdict, false));
                (section.id, (s, p, q, e))
            });
            (i, (kind, detail, quality, entry, calls, stable))
        };
        // the ones picked for a second look go first, since they decide whether the rest get one
        let (first, rest): (Vec<usize>, Vec<usize>) = (0..jobs.len()).partition(|&i| {
            let (s, p, q) = jobs[i];
            twice && lot("again", &sections[s], &sections[s].programs[p], tier_profiles[q]) % AGAIN_ONE_IN == 0
        });
        let mut outcomes = first.into_par_iter().map(|i| judge(i, true)).collect::<Vec<_>>();
        let changes = outcomes.iter().any(|(_, o)| matches!(o.5, Some(Err(_))) || o.1.starts_with(roundtrip::AGAIN));
        if changes {
            println!("  {name}: its output isn't the same every time, so every pass is decompiled twice");
        }
        outcomes.par_extend(rest.into_par_iter().map(|i| judge(i, changes)));
        outcomes.sort_by_key(|(i, _)| *i);
        let outcomes = outcomes.into_iter().map(|(_, o)| o).collect::<Vec<_>>();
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
            let mut wrong = 0;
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
                        if kind.counts() {
                            score.total += 1;
                        }
                        wrong += (*kind == Kind::Mismatch) as usize;
                        if *kind == Kind::Pass {
                            score.passed += 1;
                        } else if *kind != Kind::NotRun {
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
                private = Some(PrivateOut { score, wrong, key: private_key.clone().unwrap_or_default(), programs: section.programs.len() });
                continue;
            }
            overall.passed += score.passed;
            overall.total += score.total;
            out_sections.push(SectionOut { id: section.id, title: section.title, about: section.about.clone(), score, tests });
        }

        let hidden = private.as_ref().map_or((Score::default(), 0), |p| (p.score, p.wrong));
        let ranking = Ranking::new(
            Score { passed: overall.passed + hidden.0.passed, total: overall.total + hidden.0.total },
            totals.get(&Kind::Mismatch).copied().unwrap_or(0) + hidden.1,
        );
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
            ranking,
            totals,
            same_calls,
            same_output: twice.then_some(same_output),
            sections: out_sections,
            quality: (!passes.is_empty()).then(|| Summary::of(&passes)),
            private,
        };
        fs::write(&path, serde_json::to_string(&result).unwrap() + "\n").expect("write result");
        if gallery {
            let (kept, omitted) = gallery::cap(outcomes.into_iter().filter_map(|o| o.3).filter(|(id, _)| *id != "private").collect());
            let entries = kept
                .into_par_iter()
                .map(|(s, p, q, e)| {
                    e.unwrap_or_else(|| {
                        let program = &sections[s].programs[p];
                        let profile = tier_profiles[q].with_program(program.extra);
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
            println!("  private: {}/{} ({:.1}%), {} wrong", p.score.passed, p.score.total, p.score.passed as f64 * 100.0 / p.score.total.max(1) as f64, p.wrong);
        }
        if quick {
            println!("  ranking: about {:.0}, give or take {:.0} (a quick run: {} passed, {} wrong at -{WRONG_COSTS} each, of {})", result.ranking.percent, quick_error(&result.ranking, runnable).ceil(), result.ranking.passed, result.ranking.wrong, result.ranking.total);
        } else {
            println!("  ranking: {:.2} ({} passed, {} wrong at -{WRONG_COSTS} each, of {})", result.ranking.percent, result.ranking.passed, result.ranking.wrong, result.ranking.total);
        }
        if resume {
            println!("  {} answers came from the run before", decompiler.reused());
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
        journal.finish();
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

struct Recorded {
    data: serde_json::Value,
    tier: Tier,
    sections: Vec<Section>,
    // the round trips that ended in a way the caller asked for: section, program, profile, verdict
    jobs: Vec<(&'static str, (usize, usize, usize, Kind))>,
}

// A result file's round trips that ended in one of the ways asked for. The programs come from this
// build, so the suite hash has to match
fn recorded(result: &Path, wanted: impl Fn(Kind) -> bool) -> Result<Recorded, String> {
    let data: serde_json::Value = serde_json::from_str(&fs::read_to_string(result).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let field = |path: &[&str]| path.iter().try_fold(&data, |v, k| v.get(k)).and_then(|v| v.as_str()).unwrap_or_default();
    if field(&["format"]) != "rosetta-result" {
        return Err("not a rosetta result".into());
    }
    if field(&["suite", "name"]) != SUITE {
        return Err(format!("suite {}, but this build runs {SUITE}", field(&["suite", "name"])));
    }
    let tier = Tier::from_name(field(&["suite", "tier"])).ok_or("unknown tier")?;
    let sections = sections(tier);
    let hash = fingerprint(tier, &sections);
    let given = field(&["suite", "hash"]);
    if given.strip_prefix(QUICK_HASH).unwrap_or(given) != hash {
        return Err(format!("suite hash {given}, but this build's {} is {hash}", tier.name()));
    }
    let count = profiles(tier).len();
    let mut jobs = Vec::new();
    for section in data["sections"].as_array().into_iter().flatten() {
        let Some(s) = sections.iter().position(|x| Some(x.id) == section["id"].as_str()) else { continue };
        for test in section["tests"].as_array().into_iter().flatten() {
            let Some(p) = sections[s].programs.iter().position(|x| Some(x.name.as_str()) == test["name"].as_str()) else { continue };
            for (q, l) in test["results"].as_str().unwrap_or_default().chars().enumerate().take(count) {
                if let Some(&(_, kind)) = LETTERS.iter().find(|(c, _)| *c == l)
                    && wanted(kind)
                {
                    jobs.push((sections[s].id, (s, p, q, kind)));
                }
            }
        }
    }
    Ok(Recorded { data, tier, sections, jobs })
}

// `rosetta retry`: only what a result says didn't pass, refusals included, with the decompiler as it
// is now. For whoever is fixing one: what passed before isn't looked at again
pub fn retry(result: &Path, spec: &str) -> ExitCode {
    let (Recorded { tier, sections, jobs, .. }, decompiler) =
        match recorded(result, |k| k.is_failure() || k == Kind::Refused).and_then(|r| Ok((r, External::parse(spec).map_err(|e| format!("--decompiler: {e}"))?))) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}: {e}", result.display());
                return ExitCode::from(2);
            }
        };
    let tier_profiles = profiles(tier);
    let started = Instant::now();
    let verdicts = jobs
        .par_iter()
        .map(|&(_, (s, p, q, _))| {
            let program = &sections[s].programs[p];
            let verdict = roundtrip::check_with(&program.source, program.library.as_ref(), tier_profiles[q].with_program(program.extra), &decompiler, tier.twice());
            (verdict.kind, first_line(&verdict.detail))
        })
        .collect::<Vec<_>>();
    let word = |k: Kind| serde_json::to_value(k).unwrap().as_str().unwrap_or_default().replace('_', " ");
    let mut fixed = 0;
    for (&(id, (s, p, q, before)), (now, detail)) in jobs.iter().zip(&verdicts) {
        let test = format!("{id}/{} {}", sections[s].programs[p].name, tier_profiles[q]);
        if *now == Kind::Pass {
            fixed += 1;
            println!("  passes now   {test} (was {})", word(before));
        } else if *now == before {
            println!("  still        {test} {}: {detail}", word(before));
        } else {
            println!("  other        {test} was {}, now {}: {detail}", word(before), word(*now));
        }
    }
    println!("{fixed} of {} pass now, in {:.1}s. What passed before wasn't rerun", jobs.len(), started.elapsed().as_secs_f64());
    if fixed == jobs.len() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

// `rosetta gallery`: the gallery for a result that already exists, from rerunning only the round
// trips it says failed
pub fn backfill(result: &Path, spec: &str, reduce: bool) -> ExitCode {
    let fail = |e: String| {
        eprintln!("{}: {e}", result.display());
        ExitCode::from(2)
    };
    let Recorded { data, tier, sections, jobs } = match recorded(result, Kind::is_failure) {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let field = |a: &str, b: &str| data[a][b].as_str().unwrap_or_default().to_string();
    let decompiler = match External::parse(spec) {
        Ok(d) => d,
        Err(e) => return fail(format!("--decompiler: {e}")),
    };
    let tier_profiles = profiles(tier);
    let (jobs, omitted) = gallery::cap(jobs);
    let started = Instant::now();
    println!("rerunning {} failed round trips of {} ({} past the per-section cap left out)", jobs.len(), result.display(), omitted.values().sum::<usize>());
    let entries = jobs
        .par_iter()
        .map(|&(s, p, q, recorded)| {
            let program = &sections[s].programs[p];
            let profile = tier_profiles[q].with_program(program.extra);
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
    let suite = SuiteInfo { name: SUITE, tier: tier.name(), hash: field("suite", "hash") };
    let path = gallery_path(result);
    let count = write_gallery(&path, &suite, &field("decompiler", "name"), reduce, entries, omitted);
    println!("{count} failures -> {} ({changed} ended differently this time) in {:.1}s", path.display(), started.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}
