use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, c_char, c_int},
    fmt,
    rc::Rc,
    time::{Duration, Instant},
};

use mlua::{
    Lua, MultiValue, VmState,
    chunk::{ChunkMode, Compiler},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Profile {
    pub opt: u8,
    pub debug: u8,
    pub extra: Extra,
}

// Compiler options past -O and -g, which only the mutation fuzzer's --compile-options turns on.
// Real scripts are compiled without them, so they're kept out of the default runs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Extra {
    // COVERAGE instructions: 1 per statement, 2 per expression too
    pub coverage: u8,
    // type information for every function, not just native ones
    pub type_info: u8,
    // a mask over MUTABLE_GLOBALS: no GETIMPORT for fields reached through these
    pub mutable: u8,
    // a mask over DISABLED_BUILTINS: these compile to plain calls instead of FASTCALL
    pub disabled: u16,
    // not a compiler option: the bytecode is rewritten at this level after compiling (see
    // transform.rs)
    pub transform: u8,
    // not a compiler option: the program runs in an environment that logs every global it reads
    // or writes (1), and every field of a standard library table it reads or writes too (2). The
    // log goes in with what it printed, in order, so it has to match (see ENV_PROXY)
    pub env: u8,
    // not a compiler option: the bytecode is broken on purpose at this kind before the decompiler
    // sees it (see malformed.rs), and only whether the decompiler ends on its own is graded
    pub broken: u8,
    // not a compiler option: on a pass, the recompiled output's type information has to match
    // the original's, function by function: parameter and upvalue types (used with type_info, so
    // every function has some)
    pub typed: u8,
    // the compiler matrix: the program is compiled by this older Luau release (one of MATRIX,
    // built by compilers/build.sh) instead of Rosetta's own. Only the original: what comes back
    // is recompiled with Rosetta's compiler, since the old bytecode runs on today's VM all the same
    pub compiler: u16,
    // not a compiler option: a pass also has to read like the original (see quality::readable)
    pub readable: u8,
    // not a compiler option: the bytecode's hints are made to lie at this level after compiling
    // (see spoof.rs), and the program runs in a safe environment, as Roblox runs scripts, so the
    // VM goes by the hints it goes by
    pub spoof: u8,
}

pub const MUTABLE_GLOBALS: [&str; 8] = ["math", "string", "table", "bit32", "buffer", "utf8", "os", "coroutine"];
pub const DISABLED_BUILTINS: [&str; 16] = [
    "assert", "type", "typeof", "rawequal", "rawget", "select", "tostring", "tonumber", "math.floor", "math.abs", "math.max", "math.min",
    "string.sub", "string.byte", "string.len", "table.insert",
];

impl Extra {
    pub const NONE: Extra = Extra { coverage: 0, type_info: 0, mutable: 0, disabled: 0, transform: 0, env: 0, broken: 0, typed: 0, compiler: 0, readable: 0, spoof: 0 };

    pub fn is_default(&self) -> bool {
        *self == Extra::default()
    }

    // "+c2+t1+m5+d300+x2", the inverse of Display
    pub fn parse(mut text: &str) -> Option<Extra> {
        let mut extra = Extra::default();
        while let Some(rest) = text.strip_prefix('+') {
            let end = rest[1..].find('+').map_or(rest.len(), |i| i + 1);
            let (flag, value) = rest.get(..1).zip(rest.get(1..end))?;
            match flag {
                "c" => extra.coverage = value.parse().ok().filter(|v| *v <= 2)?,
                "t" => extra.type_info = value.parse().ok().filter(|v| *v <= 1)?,
                "m" => extra.mutable = value.parse().ok()?,
                "d" => extra.disabled = value.parse().ok()?,
                "x" => extra.transform = value.parse().ok().filter(|v| (1..=crate::transform::LEVELS).contains(v))?,
                "e" => extra.env = value.parse().ok().filter(|v| (1..=ENV_LEVELS).contains(v))?,
                "k" => extra.compiler = value.parse().ok().filter(|v| MATRIX.contains(v))?,
                "r" => extra.readable = value.parse().ok().filter(|v| *v == 1)?,
                "y" => extra.typed = value.parse().ok().filter(|v| *v == 1)?,
                "s" => extra.spoof = value.parse().ok().filter(|v| (1..=crate::transform::spoof::LEVELS).contains(v))?,
                "b" => extra.broken = value.parse().ok().filter(|v| (1..=crate::malformed::KINDS).contains(v))?,
                _ => return None,
            }
            text = &rest[end..];
        }
        text.is_empty().then_some(extra)
    }
}

impl fmt::Display for Extra {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (flag, value) in [("c", self.coverage as u32), ("t", self.type_info as u32), ("m", self.mutable as u32), ("d", self.disabled as u32), ("x", self.transform as u32), ("e", self.env as u32), ("b", self.broken as u32), ("y", self.typed as u32), ("k", self.compiler as u32), ("r", self.readable as u32), ("s", self.spoof as u32)] {
            if value != 0 {
                write!(f, "+{flag}{value}")?;
            }
        }
        Ok(())
    }
}

impl Profile {
    pub const ALL: [Profile; 6] = [
        Profile { opt: 0, debug: 1, extra: Extra::NONE },
        Profile { opt: 1, debug: 1, extra: Extra::NONE },
        Profile { opt: 2, debug: 1, extra: Extra::NONE },
        Profile { opt: 0, debug: 2, extra: Extra::NONE },
        Profile { opt: 1, debug: 2, extra: Extra::NONE },
        Profile { opt: 2, debug: 2, extra: Extra::NONE },
    ];

    pub fn new(opt: u8, debug: u8) -> Profile {
        Profile { opt, debug, extra: Extra::default() }
    }

    // This profile for a program that has compiler options of its own (coverage, disabled builtins
    // and the like): those are the program's, and everything about how it's tested is the profile's
    pub fn with_program(self, program: Extra) -> Profile {
        let Extra { coverage, mutable, disabled, .. } = program;
        Profile { extra: Extra { coverage, mutable, disabled, type_info: self.extra.type_info.max(program.type_info), ..self.extra }, ..self }
    }

    pub fn parse(text: &str) -> Option<Profile> {
        let rest = text.strip_prefix('O')?;
        let (opt, rest) = rest.split_once('g')?;
        let digits = rest.find('+').unwrap_or(rest.len());
        let profile = Profile { opt: opt.parse().ok()?, debug: rest[..digits].parse().ok()?, extra: Extra::parse(&rest[digits..])? };
        (profile.opt <= 2 && profile.debug <= 2).then_some(profile)
    }
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "O{}g{}{}", self.opt, self.debug, self.extra)
    }
}

// Every function the compiler knows as a builtin (Compiler/src/Builtins.cpp). The observed
// environment (+e) compiles with all of them turned off: at -O2 the compiler folds a builtin call
// whose arguments it can work out, which takes the global read away, and whether it can work them
// out depends on how the source is written (a temporary the decompiler turned into a local is a
// constant the compiler can see through). That's the compiler assuming nobody watches the
// environment, which this tier does, so a decompiler isn't scored on what the compiler folded
const ALL_BUILTINS: &[&str] = &[
    "assert", "type", "typeof", "rawset", "rawget", "rawequal", "rawlen", "unpack", "select", "getmetatable", "setmetatable", "tonumber",
    "tostring", "math.abs", "math.acos", "math.asin", "math.atan2", "math.atan", "math.ceil", "math.cosh", "math.cos", "math.deg",
    "math.exp", "math.floor", "math.fmod", "math.frexp", "math.ldexp", "math.log10", "math.log", "math.max", "math.min", "math.modf",
    "math.pow", "math.rad", "math.sinh", "math.sin", "math.sqrt", "math.tanh", "math.tan", "math.clamp", "math.sign", "math.round",
    "math.lerp", "math.isnan", "math.isinf", "math.isfinite", "bit32.arshift", "bit32.band", "bit32.bnot", "bit32.bor", "bit32.bxor",
    "bit32.btest", "bit32.extract", "bit32.lrotate", "bit32.lshift", "bit32.replace", "bit32.rrotate", "bit32.rshift", "bit32.countlz",
    "bit32.countrz", "bit32.byteswap", "string.byte", "string.char", "string.len", "string.sub", "table.insert", "table.unpack",
    "table.create", "table.clear", "buffer.readi8", "buffer.readu8", "buffer.writei8", "buffer.writeu8", "buffer.readi16",
    "buffer.readu16", "buffer.writei16", "buffer.writeu16", "buffer.readi32", "buffer.readu32", "buffer.writei32", "buffer.writeu32",
    "buffer.readf32", "buffer.writef32", "buffer.readf64", "buffer.writef64", "buffer.readvectorf32x2", "buffer.readvectorf32x3",
    "buffer.readvectorf32x4", "buffer.writevectorf32x2", "buffer.writevectorf32x3", "buffer.writevectorf32x4", "vector.create",
    "vector.magnitude", "vector.normalize", "vector.cross", "vector.dot", "vector.floor", "vector.ceil", "vector.abs", "vector.sign",
    "vector.clamp", "vector.min", "vector.max", "vector.lerp", "Vector3.new",
];

// Older Luau releases some profiles compile with, by version: bytecode v3 (590, the last of it) and
// v6 (663). Today's is LUAU in bench.rs
pub const MATRIX: [u16; 2] = [590, 663];
// Bump when the releases change: the fingerprint of the tier that uses them includes it
pub const MATRIX_VERSION: &str = "matrix-3: 590 (// as %) 663";

// A program as an older release is given it. Luau had no `//` before 0.600, and most generated
// programs use one, so there it's a `%`: the same operands in the same place, whole numbers from
// whole numbers. What the program does is what its bytecode does, so any program will do
pub fn for_release(version: u16, source: &str) -> std::borrow::Cow<'_, str> {
    if version == 0 || version >= 600 {
        return source.into();
    }
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for t in crate::lex::tokenize(source).iter().filter(|t| t.op("//") || t.op("//=")) {
        out.push_str(&source[at..t.start]);
        out.push_str(if t.op("//") { "%" } else { "%=" });
        at = t.end;
    }
    out.push_str(&source[at..]);
    out.into()
}

// compiles with an older release, run as compilers/bin/luauc-<version> (or ROSETTA_COMPILERS/...)
fn compile_with(version: u16, source: &str, profile: Profile) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let dir = std::env::var_os("ROSETTA_COMPILERS").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("compilers/bin"));
    let path = dir.join(format!("luauc-{version}"));
    let mut child = std::process::Command::new(&path)
        .arg(format!("-O{}", profile.opt))
        .arg(format!("-g{}", profile.debug))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Luau {version}'s compiler ({}): {e}; build it with compilers/build.sh", path.display()))?;
    child.stdin.take().unwrap().write_all(for_release(version, source).as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("Luau {version}'s compiler failed ({})", out.status));
    }
    match out.stdout.split_first() {
        Some((0, message)) => Err(format!("Luau {version}: {}", String::from_utf8_lossy(message))),
        Some(_) => Ok(out.stdout),
        None => Err(format!("Luau {version}'s compiler wrote nothing")),
    }
}

pub fn compile(source: &str, profile: Profile) -> Result<Vec<u8>, String> {
    if profile.extra.compiler != 0 {
        return compile_with(profile.extra.compiler, source, profile);
    }
    let pick = |names: &[&'static str], mask: u32| names.iter().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, n)| *n).collect::<Vec<_>>();
    // Vector3.new is the vector constructor, as Roblox compiles it: constant vectors fold
    let mut compiler = Compiler::new()
        .set_optimization_level(profile.opt)
        .set_debug_level(profile.debug)
        .set_vector_ctor("Vector3.new")
        .set_vector_type("Vector3");
    let extra = profile.extra;
    if !extra.is_default() {
        compiler = compiler
            .set_coverage_level(extra.coverage)
            .set_type_info_level(extra.type_info)
            .set_mutable_globals(pick(&MUTABLE_GLOBALS, extra.mutable as u32))
            .set_disabled_builtins(pick(&DISABLED_BUILTINS, extra.disabled as u32));
        if extra.env > 0 {
            compiler = compiler.set_disabled_builtins(ALL_BUILTINS.iter().copied());
        }
    }
    let bytecode = compiler.compile(source).map_err(|e| e.to_string())?;
    // luau_compile reports a syntax error as a chunk whose first byte is 0
    match bytecode.split_first() {
        Some((0, message)) => Err(String::from_utf8_lossy(message).into_owned()),
        _ => Ok(bytecode),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Ending {
    Returned,
    Errored(String),
    TimedOut,
}

// What a run did: what it printed and how it ended, and what it left behind in the global
// environment and returned. A decompiler's output has to match all of it to pass. The calls it
// made to standard library functions that change things (see TRACER) are recorded too, and scored
// on their own: whether a pass also changed the same things in the same order
#[derive(Clone, Debug, Serialize)]
pub struct Observation {
    pub log: Vec<String>,
    pub ending: Ending,
    // "name = value" for every global the run created, changed or removed, and "lib.key = value"
    // for every field it changed in a table that was already there, sorted; then "return: value"
    // for what the main chunk returned
    pub state: Vec<String>,
    #[serde(skip)]
    pub calls: Calls,
}

impl PartialEq for Observation {
    fn eq(&self, other: &Observation) -> bool {
        self.log == other.log && self.ending == other.ending && self.state == other.state
    }
}

// Every traced call, in order: `table.insert({...}, 3)`. Only the first
// CALLS_KEPT are kept as text, the rest go into the count and the hash
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Calls {
    pub count: u64,
    pub hash: u64,
    pub first: Vec<String>,
}

const CALLS_KEPT: usize = 2000;

impl Calls {
    fn push(&mut self, call: String) {
        self.count += 1;
        if self.hash == 0 {
            self.hash = 0xcbf2_9ce4_8422_2325;
        }
        for b in call.bytes().chain([0]) {
            self.hash = (self.hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        if self.first.len() < CALLS_KEPT {
            self.first.push(call);
        }
    }

    // where two runs' calls part ways, for a gallery or a log
    pub fn first_difference(&self, other: &Calls) -> Option<String> {
        if self == other {
            return None;
        }
        for (i, (a, b)) in self.first.iter().zip(&other.first).enumerate() {
            if a != b {
                return Some(format!("call {}: want `{a}` got `{b}`", i + 1));
            }
        }
        Some(format!("made {} calls, want {}", other.count, self.count))
    }
}

impl Observation {
    pub fn render(&self) -> String {
        let mut text = self.log.join("\n");
        text.push_str(&format!("\n== {:?}\n", self.ending));
        text
    }
}

// What a run records, for the tracer's Lua wrappers (TRACER's record) and the native ones around
// the fast paths (native/fastcalls.cpp) alike: the calls in order, and the run's own numbering of
// addresses (an error message passed along carries a line number, a table's tostring an address)
struct Trace {
    calls: Rc<RefCell<Calls>>,
    addresses: HashMap<String, usize>,
}

// A run is on one thread from start to end, so the thread's trace is the run's. None: nothing on
// this thread records, and the native wrappers only pass the call on
thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

// Records on this thread until dropped
struct Tracing;

impl Tracing {
    fn start(calls: Rc<RefCell<Calls>>) -> Tracing {
        TRACE.with(|t| *t.borrow_mut() = Some(Trace { calls, addresses: HashMap::new() }));
        Tracing
    }
}

impl Drop for Tracing {
    fn drop(&mut self) {
        TRACE.with(|t| *t.borrow_mut() = None);
    }
}

fn trace(name: &str, args: impl Iterator<Item = String>) {
    TRACE.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            // line numbers and addresses normalized before anything is cut short
            let args = args.map(|a| clip(&normalize(&a, &mut t.addresses))).collect::<Vec<_>>();
            t.calls.borrow_mut().push(format!("{name}({})", args.join(", ")));
        }
    });
}

// An argument a fast path got, as native/fastcalls.cpp's RosettaArg has it
#[repr(C)]
struct FastArg {
    tag: c_int,
    boolean: c_int,
    number: f64,
    vector: [f32; 3],
    bytes: *const u8,
    length: usize,
}

// the argument as shallow_full writes the same value
fn fast_arg_text(a: &FastArg) -> String {
    use mlua::{Value, ffi};
    match a.tag {
        ffi::LUA_TSTRING => {
            // SAFETY: the string's bytes, alive for the call being recorded
            let bytes = if a.length == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(a.bytes, a.length) } };
            format!("{:?}", String::from_utf8_lossy(bytes))
        }
        ffi::LUA_TNIL => shallow(&Value::Nil),
        ffi::LUA_TBOOLEAN => shallow(&Value::Boolean(a.boolean != 0)),
        ffi::LUA_TNUMBER => shallow(&Value::Number(a.number)),
        ffi::LUA_TVECTOR => shallow(&Value::Vector(mlua::Vector::new(a.vector[0], a.vector[1], a.vector[2]))),
        ffi::LUA_TLIGHTUSERDATA => "lightuserdata".into(),
        ffi::LUA_TTABLE => "table".into(),
        ffi::LUA_TFUNCTION => "function".into(),
        ffi::LUA_TUSERDATA => "userdata".into(),
        ffi::LUA_TTHREAD => "thread".into(),
        ffi::LUA_TBUFFER => "buffer".into(),
        _ => "other".into(),
    }
}

// native/fastcalls.cpp's side of the trace
#[unsafe(no_mangle)]
extern "C" fn rosetta_tracing() -> bool {
    TRACE.with(|t| t.borrow().is_some())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rosetta_trace(label: *const c_char, args: *const FastArg, count: c_int) {
    // SAFETY: a label the wrapper keeps for the process, and count arguments it described
    let label = unsafe { CStr::from_ptr(label) }.to_string_lossy();
    let args = if count <= 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(args, count as usize) } };
    trace(&label, args.iter().map(fast_arg_text));
}

unsafe extern "C" {
    fn rosetta_wrap_fastcalls() -> c_int;
}

// Wraps the traced builtins' fast paths, once per process, and checks that the wrappers read
// values the way this Luau lays them out: a few fast calls on a bare VM (no Lua wrappers, so only
// the fast paths record) have to come back exactly as the tracer writes them
fn wrap_fastcalls() {
    static WRAPPED: std::sync::Once = std::sync::Once::new();
    WRAPPED.call_once(|| {
        // SAFETY: swaps luauF_table's entries once; nothing reads them until a program runs
        assert_eq!(unsafe { rosetta_wrap_fastcalls() }, 0, "the fast path table can't be made writable");
        const CHECK: &str = r#"
local t = {}
table.insert(t, 1)
setmetatable(t, {})
rawset(t, "k", true)
local b = buffer.create(16)
buffer.writei8(b, 0, -1)
buffer.writef64(b, 8, 0.5)
"#;
        let expected = ["table.insert(table, 1)", "setmetatable(table, table)", "rawset(table, \"k\", true)", "buffer.writeu8(buffer, 0, -1)", "buffer.writef64(buffer, 8, 0.5)"];
        let lua = Lua::new();
        set_fast_paths(&lua);
        let calls = Rc::new(RefCell::new(Calls::default()));
        let tracing = Tracing::start(calls.clone());
        lua.load(&compile(CHECK, Profile::new(1, 1)).expect("the fast path check compiles")[..]).set_mode(ChunkMode::Binary).exec().expect("the fast path check runs");
        drop(tracing);
        assert_eq!(calls.borrow().first, expected, "the fast path wrappers (native/fastcalls.cpp) don't read this Luau's values right");
    });
}

// Programs run with the VM's fast paths on (FASTCALL builtins, imports resolved when a chunk
// loads), as on Roblox. They're on while the globals are flagged safe, which only getfenv and
// setfenv undo: a program that calls either turns them off for itself, as it would on Roblox, and
// so does the observed environment, which replaces the program's globals with a proxy (ENV_PROXY)
fn set_fast_paths(lua: &Lua) {
    // SAFETY: lua_setsafeenv only flags the globals of the state exec_raw hands over
    unsafe { lua.exec_raw::<()>((), |state| mlua::ffi::lua_setsafeenv(state, mlua::ffi::LUA_GLOBALSINDEX, 1)) }.expect("turn the fast paths on");
}

// Roblox's objects (Instances, signals, CFrames and the rest) as userdata whose metatable names
// their type in __type, which Luau's typeof reads, so typeof(game) is "Instance" as on Roblox even
// when typeof runs as a FASTCALL. A newproxy can't do that: typeof ignores __type on a proxy
// SAFETY: called by Luau with its arguments on the stack
unsafe extern "C-unwind" fn newobject(state: *mut mlua::ffi::lua_State) -> c_int {
    unsafe {
        mlua::ffi::luaL_checktype(state, 1, mlua::ffi::LUA_TTABLE);
        let _ = mlua::ffi::lua_newuserdatatagged(state, 0, 0);
        mlua::ffi::lua_pushvalue(state, 1);
        mlua::ffi::lua_setmetatable(state, -2);
    }
    1
}

// Runs once in every VM, before the prelude and the program: the standard library functions that
// change something (a table, a metatable, a buffer, which coroutine runs) are wrapped so calling
// one is recorded first. Pure functions are left alone: what they return already shows in what the
// program does, and the compiler folds some of them away when their arguments are constants, so
// two faithful programs can call them a different number of times. Programs run with the VM's fast
// paths on, so a builtin called through a FASTCALL never reaches these wrappers: its fast path is
// wrapped natively instead (native/fastcalls.cpp), recording the same thing, so a call is recorded
// whatever shape the code making it has. buffer.writei8 shares its fast path with writeu8, which
// can't tell them apart, so both are recorded as writeu8 (and the 16 and 32 bit pairs alike).
// It gets the globals rather than calling getfenv, which would turn the fast paths off. math.random
// is seeded the same way every time, so a program drawing random numbers does the same thing run
// after run.
const TRACER: &str = r#"
local record, env = ...
math.randomseed(1)
local unsigned = { writei8 = "writeu8", writei16 = "writeu16", writei32 = "writeu32" }
local traced = {
	table = { "insert", "remove", "sort", "clear", "move", "freeze" },
	coroutine = { "create", "resume", "yield", "wrap", "close" },
	buffer = {
		"writei8", "writeu8", "writei16", "writeu16", "writei32", "writeu32", "writef32", "writef64",
		"writestring", "writebits", "fill", "copy",
	},
	_G = { "setmetatable", "rawset" },
}
for lib, names in traced do
	local t = if lib == "_G" then env else env[lib]
	if type(t) == "table" then
		for _, name in names do
			local f = t[name]
			if type(f) == "function" then
				local label = if lib == "_G" then name else lib .. "." .. (unsigned[name] or name)
				t[name] = function(...)
					record(label, ...)
					return f(...)
				end
			end
		end
	end
end
"#;

pub const ENV_LEVELS: u8 = 2;
// Bump when the observed environment changes what it logs: the observed tier's fingerprint has it
pub const OBSERVED_VERSION: &str = "observed-1";

// The observed environment (+e): the program's function environment becomes an empty table whose
// metamethods log every global read ("get x") and write ("set x = v") before passing it through to
// the real globals. At level 2 the standard library tables come back as proxies that log their
// fields the same way ("get math.floor"). Nothing in Luau makes reading a global free of effects:
// any environment can have metamethods, so a faithful decompile reads the same globals, as often,
// in the same order. A non-safe environment also turns off GETIMPORT's cached value, so an import
// reaches __index every time it runs, exactly like the GETGLOBAL/GETTABLEKS it stands for.
const ENV_PROXY: &str = r#"
local main, level, log = ...
local real = getfenv(0)
local tostring, type, typeof, format, next, rawlen, setfenv, setmetatable = tostring, type, typeof, string.format, next, rawlen, setfenv, setmetatable
local function show(v)
	if type(v) == "string" then return format("%q", v) end
	if type(v) == "function" or type(v) == "table" or type(v) == "userdata" or type(v) == "thread" then return typeof(v) end
	return tostring(v)
end
local function key(k)
	return if type(k) == "string" then k else "[" .. show(k) .. "]"
end
local LIBS = { "math", "string", "table", "bit32", "buffer", "utf8", "os", "coroutine", "debug", "task", "vector" }
local proxies = {}
if level >= 2 then
	for _, name in LIBS do
		local t = real[name]
		if type(t) == "table" then
			proxies[t] = setmetatable({}, {
				__index = function(_, k)
					log("[env] get " .. name .. "." .. key(k))
					return t[k]
				end,
				__newindex = function(_, k, v)
					log("[env] set " .. name .. "." .. key(k) .. " = " .. show(v))
					t[k] = v
				end,
				__iter = function() return next, t end,
				__len = function() return rawlen(t) end,
				__metatable = "the observed environment",
			})
		end
	end
end
local env = setmetatable({}, {
	__index = function(_, k)
		log("[env] get " .. key(k))
		local v = real[k]
		return proxies[v] or v
	end,
	__newindex = function(_, k, v)
		log("[env] set " .. key(k) .. " = " .. show(v))
		real[k] = v
	end,
	__iter = function() return next, real end,
	__metatable = "the observed environment",
})
setfenv(main, env)
return main
"#;

pub const STEP_BUDGET: u64 = 2_000_000;
// real libraries doing real work (LibDeflate compressing a few kilobytes at every level) need
// more, and their specs are fixed, so nothing generated can wander into the extra room
pub const LIBRARY_STEP_BUDGET: u64 = 40_000_000;
// A net under the step budget for programs that spend their steps in library calls doing
// unbounded work, like table.insert(t, 1, v) on a table that keeps growing. Only programs that
// are broken anyway get near it
pub const WALL_LIMIT: Duration = Duration::from_secs(5);
pub const OUT_OF_MEMORY: &str = "memory limit";

// A library case: the program is an open-source library, and its spec (behind the busted shim)
// runs after it in the same VM, reaching it through require(name). Only the library is ever
// decompiled; the spec is the judge
pub struct Library {
    pub name: String,
    pub spec: String,
    tests: Vec<u8>,
}

const BUSTED: &str = include_str!("busted.luau");
// the Roblox environment every program runs in (see roblox.luau)
pub const ROBLOX: &str = include_str!("roblox.luau");

impl Library {
    pub fn new(name: &str, spec: &str) -> Result<Library, String> {
        let source = format!("{BUSTED}\n{spec}\nbusted_run(busted_root, \"\", {{}}, {{}})\n");
        let tests = compile(&source, Profile::new(1, 1)).map_err(|e| format!("{name}'s spec doesn't compile: {e}"))?;
        Ok(Library { name: name.to_string(), spec: spec.to_string(), tests })
    }
}

// A module graph's other modules, by name, for the runs on this thread (see with_modules): a
// program's require resolves to them
thread_local! {
    static MODULES: RefCell<Vec<(String, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    static INPUTS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static CLIENT: Cell<bool> = const { Cell::new(false) };
    static UNTRACED: Cell<bool> = const { Cell::new(false) };
}

// Runs f with programs calling the library functions themselves, not the tracer's wrappers. No
// call is recorded then, and what the wrappers leave on the stack and the heap isn't there: a
// program that does something else has read what it never wrote, or depends on when the GC runs
pub fn untraced<T>(f: impl FnOnce() -> T) -> T {
    let old = UNTRACED.replace(true);
    let result = f();
    UNTRACED.set(old);
    result
}

// Runs f with programs run as the script their source asks to be: a "--!rosetta-client" line near
// the top makes it a LocalScript, with a Players.LocalPlayer, and not a Script on the server
pub fn with_side<T>(source: &str, f: impl FnOnce() -> T) -> T {
    let client = source.lines().take(5).any(|l| l.trim_end() == "--!rosetta-client");
    let old = CLIENT.replace(client);
    let result = f();
    CLIENT.set(old);
    result
}

// Runs f with programs run once per input, each given to the main chunk as its ... (see run_env)
pub fn with_inputs<T>(inputs: &[f64], f: impl FnOnce() -> T) -> T {
    let old = INPUTS.with(|i| i.replace(inputs.to_vec()));
    let result = f();
    INPUTS.with(|i| *i.borrow_mut() = old);
    result
}

pub fn has_inputs() -> bool {
    INPUTS.with(|i| !i.borrow().is_empty())
}

// A program's public inputs: a "--!rosetta-input 1 7 1234" line near the top. A program with
// them runs once per input, and in the private section with inputs only Rosetta's runner knows
pub fn input_directive(text: &str) -> Vec<f64> {
    text.lines().take(5).find_map(|l| l.strip_prefix("--!rosetta-input ")).map(|r| r.split_whitespace().filter_map(|w| w.parse().ok()).collect()).unwrap_or_default()
}

// Runs f with these modules behind require: the originals for what a program has to do, the
// recompiled ones for what it did
pub fn with_modules<T>(modules: &[(String, Vec<u8>)], f: impl FnOnce() -> T) -> T {
    MODULES.with(|m| *m.borrow_mut() = modules.to_vec());
    let result = f();
    MODULES.with(|m| m.borrow_mut().clear());
    result
}

// Splits a module graph's source at its `--- module: <name>` lines: the text before the first
// is the main program, each section after it a module that require(<name>) loads. A program
// without them is all main
pub fn split_modules(source: &str) -> (String, Vec<(String, String)>) {
    let mut main = String::new();
    let mut modules: Vec<(String, String)> = Vec::new();
    for line in source.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix("--- module: ") {
            modules.push((name.trim().to_string(), String::new()));
        } else if let Some((_, text)) = modules.last_mut() {
            text.push_str(line);
        } else {
            main.push_str(line);
        }
    }
    (main, modules)
}

// require as Roblox's works for a ModuleScript: the module runs once, the first time it's
// required, and has to return exactly one value that isn't nil, which every require after gets
// back. A module that requires itself on the way errors. In Luau, so its errors are plain strings
// as Roblox's are (an error out of a Rust function carries a traceback)
const REQUIRE: &str = r#"
local load = ...
local cache, loading = {}, {}
return function(name)
	local value = cache[name]
	if value ~= nil then
		return value
	end
	if loading[name] then
		error(`Requested module '{name}' was required recursively`, 2)
	end
	local f = load(name)
	if f == nil then
		error(`module '{name}' not found`, 2)
	end
	loading[name] = true
	local ok, results = pcall(function()
		return table.pack(f())
	end)
	loading[name] = nil
	if not ok then
		error(results, 0)
	end
	if results.n ~= 1 or results[1] == nil then
		error(`Module code did not return exactly one value ({name})`, 2)
	end
	cache[name] = results[1]
	return results[1]
end
"#;

// Every module loads with the program's globals, where Roblox gives each script its own. So the
// fast paths are on or off for all of a graph at once: a getfenv or setfenv in one module turns
// them off in every module (see set_fast_paths). Only bytecode that's tampered with across modules
// could tell; modules with globals of their own would close that gap
fn module_require(lua: &Lua, modules: Vec<(String, Vec<u8>)>) -> mlua::Result<mlua::Function> {
    static CODE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let code = CODE.get_or_init(|| compile(REQUIRE, Profile::new(1, 1)).expect("require compiles"));
    let load = lua.create_function(move |lua, name: String| match modules.iter().find(|(n, _)| *n == name) {
        Some((_, code)) => lua.load(&code[..]).set_mode(ChunkMode::Binary).set_name(format!("=prog.{name}")).into_function().map(Some),
        None => Ok(None),
    })?;
    lua.load(&code[..]).set_mode(ChunkMode::Binary).set_name("=require").call::<mlua::Function>(load)
}

// Runs bytecode in a fresh VM. print is captured, and anything that differs between two
// faithful compilations of the same program (line numbers in error positions, heap
// addresses) is normalized away.
pub fn run(bytecode: &[u8]) -> Observation {
    run_with(bytecode, None)
}

pub fn run_with(bytecode: &[u8], library: Option<&Library>) -> Observation {
    run_env(bytecode, library, Extra::default())
}

// run_with, watched the way the profile's extras say: in the observed environment (env)
// Runs a program once per input in INPUTS (see with_inputs), or once with no input when there are
// none, and puts what each run did in one observation: a line in the log where each run starts and
// how it ended, each run's state under its number
pub fn run_env(bytecode: &[u8], library: Option<&Library>, watch: Extra) -> Observation {
    let inputs = INPUTS.with(|i| i.borrow().clone());
    if inputs.is_empty() || library.is_some() {
        return run_env_once(bytecode, library, watch, None);
    }
    let mut all = Observation { log: Vec::new(), ending: Ending::Returned, state: Vec::new(), calls: Calls::default() };
    for (i, &input) in inputs.iter().enumerate() {
        let o = run_env_once(bytecode, library, watch, Some(input));
        // (by its number: a private input's value stays private)
        all.log.push(format!("rosetta: input {}", i + 1));
        all.log.extend(o.log);
        all.log.push(format!("rosetta: input {} ended {:?}", i + 1, o.ending));
        all.state.extend(o.state.into_iter().map(|l| format!("input {}: {l}", i + 1)));
        all.calls.count += o.calls.count;
        all.calls.hash = all.calls.hash.wrapping_mul(0x100_0000_01b3) ^ o.calls.hash;
        all.calls.first.extend(o.calls.first);
        all.calls.first.truncate(CALLS_KEPT);
        // a run cut off by the budget or the memory limit makes the whole thing one
        let cut = matches!(&o.ending, Ending::TimedOut) || matches!(&o.ending, Ending::Errored(e) if e == OUT_OF_MEMORY);
        if cut || matches!(all.ending, Ending::Returned) {
            all.ending = o.ending;
        }
        if cut {
            break;
        }
    }
    all
}

fn run_env_once(bytecode: &[u8], library: Option<&Library>, watch: Extra, input: Option<f64>) -> Observation {
    let env = watch.env;
    wrap_fastcalls();
    let lua = Lua::new();
    let _ = lua.set_memory_limit(64 << 20);
    // Luau's GC starts a cycle at a heap size it works out from how fast the program allocated,
    // timed with the wall clock, so how far the heap grows before a collection depended on how
    // fast the machine was, and a program near the memory limit ran out of it on some runs and
    // not on others. With a goal of 100% the trigger is the heap's own size (to within the 99
    // bytes the goal's rounding leaves), whatever the clock says
    // SAFETY: lua_gc only sets the goal on the state exec_raw hands over
    unsafe { lua.exec_raw::<()>((), |state| { mlua::ffi::lua_gc(state, mlua::ffi::LUA_GCSETGOAL, 100); }) }.expect("set the GC goal");

    let log = Rc::new(RefCell::new(Vec::new()));
    let steps = Rc::new(Cell::new(0u64));

    let print = {
        let log = log.clone();
        lua.create_function(move |_, args: MultiValue| {
            let parts = args
                .iter()
                .map(|v| match v {
                    // bytes as they are: decompilers get compared on values, not on UTF-8
                    mlua::Value::String(s) => String::from_utf8_lossy(&s.as_bytes()).into_owned(),
                    // as Luau's tostring writes it, which is how Roblox prints a Vector3
                    mlua::Value::Vector(v) => [v.x(), v.y(), v.z()].map(float_text).join(", "),
                    v => v.to_string().unwrap_or_else(|e| format!("<{e}>")),
                })
                .collect::<Vec<_>>();
            log.borrow_mut().push(parts.join("\t"));
            Ok(())
        })
        .unwrap()
    };
    lua.globals().set("print", print).unwrap();

    // the Roblox environment first, so what it uses itself is the untraced library, and before
    // the step budget starts: setting up the world isn't the program's work
    static ROBLOX_CODE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let roblox = ROBLOX_CODE.get_or_init(|| compile(ROBLOX, Profile::new(1, 1)).expect("the Roblox environment compiles"));
    // SAFETY: newobject is a C function that only uses the stack Luau gives it
    let newobject = unsafe { lua.create_c_function(newobject) }.unwrap();
    // native/fastcalls.cpp knows the environment's code by this chunk name, and leaves its fast
    // calls unrecorded
    let hooks = lua.load(&roblox[..]).set_mode(ChunkMode::Binary).set_name("=roblox").call::<mlua::Table>((newobject, lua.globals(), CLIENT.get())).expect("the Roblox environment runs");
    lua.set_type_metatable::<mlua::Vector>(Some(hooks.get::<mlua::Table>("vectorMeta").unwrap()));
    let run = hooks.get::<mlua::Function>("run").unwrap();
    let dump = hooks.get::<mlua::Function>("dump").unwrap();

    let budget = if library.is_some() { LIBRARY_STEP_BUDGET } else { STEP_BUDGET };
    {
        let steps = steps.clone();
        let deadline = Instant::now() + WALL_LIMIT;
        lua.set_interrupt(move |_| {
            let mut n = steps.get() + 1;
            if n % 4096 == 0 && Instant::now() > deadline {
                n = budget + 1;
            }
            steps.set(n);
            if n > budget {
                Err(mlua::Error::runtime("rosetta: step budget exhausted"))
            } else {
                Ok(VmState::Continue)
            }
        });
    }

    let calls = Rc::new(RefCell::new(Calls::default()));
    // this thread records from here on, through the Lua wrappers and the fast paths' alike
    let _tracing = Tracing::start(calls.clone());
    if !UNTRACED.get() {
        static TRACER_CODE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let tracer = TRACER_CODE.get_or_init(|| compile(TRACER, Profile::new(1, 1)).expect("tracer compiles"));
        let record = lua
            .create_function(|_, (name, args): (String, MultiValue)| {
                trace(&name, args.iter().map(shallow_full));
                Ok(())
            })
            .unwrap();
        lua.load(&tracer[..]).set_mode(ChunkMode::Binary).set_name("=tracer").call::<()>((record, lua.globals())).expect("tracer runs");
    }
    static PRELUDE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let prelude = PRELUDE.get_or_init(|| compile(crate::generator::PRELUDE, Profile::new(1, 1)).expect("prelude compiles"));
    lua.load(&prelude[..]).set_mode(ChunkMode::Binary).set_name("=prelude").exec().expect("prelude runs");
    // the program, its modules and a library's tests load after this, so their imports resolve
    // with the fast paths on, and to the tracer's wrappers. The spoof tier depends on it: what its
    // bytecode does is what the VM does with the fast paths on
    set_fast_paths(&lua);


    let mut returned = Vec::new();
    let before = Snapshot::take(&lua);
    let tree_before = dump.call::<Vec<String>>(()).unwrap_or_default();
    // the main chunk runs as a thread under the environment's scheduler, which then runs
    // whatever it scheduled: run gives back true and the chunk's results, or false and its error
    let finish = |values: MultiValue| -> mlua::Result<Vec<mlua::Value>> {
        let mut values = values.into_iter();
        match values.next() {
            Some(mlua::Value::Boolean(true)) => Ok(values.collect()),
            _ => {
                let text = values.next().and_then(|v| v.to_string().ok()).unwrap_or_default();
                Err(mlua::Error::RuntimeError(if text == "not enough memory" { OUT_OF_MEMORY.to_string() } else { text }))
            }
        }
    };
    // the program's function, in the observed environment when the profile asks for it
    let observe = |main: mlua::Function| -> mlua::Result<mlua::Function> {
        if env == 0 {
            return Ok(main);
        }
        static ENV_CODE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let code = ENV_CODE.get_or_init(|| compile(ENV_PROXY, Profile::new(1, 1)).expect("the observed environment compiles"));
        let log = log.clone();
        let push = lua.create_function(move |_, line: String| {
            log.borrow_mut().push(line);
            Ok(())
        })?;
        lua.load(&code[..]).set_mode(ChunkMode::Binary).set_name("=env").call::<mlua::Function>((main, env, push))
    };
    let result = match library {
        None => (|| {
            let modules = MODULES.with(|m| m.borrow().clone());
            if !modules.is_empty() {
                lua.globals().set("require", module_require(&lua, modules)?)?;
            }
            let main = observe(lua.load(bytecode).set_mode(ChunkMode::Binary).set_name("=prog").into_function()?)?;
            // the chunk's ... is the input, when there's one
            returned = finish(match input {
                Some(x) => run.call::<MultiValue>((main, x))?,
                None => run.call::<MultiValue>(main)?,
            })?;
            Ok(())
        })(),
        Some(library) => (|| {
            // require knows only the library and Luau's own bit32 (as Lua 5.2's require would:
            // md5.lua probes for it), so a library probing for other optional modules (inspect
            // looks for string.buffer) gets the error a missing module gives
            let modules = lua.create_table()?;
            modules.raw_set("bit32", lua.globals().raw_get::<mlua::Value>("bit32")?)?;
            let require = {
                let modules = modules.clone();
                lua.create_function(move |_, name: String| match modules.raw_get::<mlua::Value>(name.as_str())? {
                    mlua::Value::Nil => Err(mlua::Error::runtime(format!("module '{name}' not found"))),
                    module => Ok(module),
                })?
            };
            lua.globals().set("require", require)?;
            let module = observe(lua.load(bytecode).set_mode(ChunkMode::Binary).set_name("=prog").into_function()?)?.call::<mlua::Value>(())?;
            modules.raw_set(library.name.as_str(), module)?;
            let tests = lua.load(&library.tests[..]).set_mode(ChunkMode::Binary).set_name("=tests").into_function()?;
            finish(run.call::<MultiValue>(tests)?).map(|_| ())
        })(),
    };
    let ending = if steps.get() > budget {
        Ending::TimedOut
    } else {
        match result {
            Ok(()) => Ending::Returned,
            Err(e) => Ending::Errored(error_text(&e)),
        }
    };

    let mut addresses = HashMap::new();
    let log = log.borrow().iter().map(|line| normalize(line, &mut addresses)).collect();
    let ending = match ending {
        Ending::Errored(text) => Ending::Errored(normalize(&text, &mut addresses)),
        other => other,
    };
    // a run that hit the budget or ran out of memory is cut off somewhere arbitrary: what it left
    // behind says nothing
    let state = match &ending {
        Ending::TimedOut => Vec::new(),
        Ending::Errored(e) if e == OUT_OF_MEMORY => Vec::new(),
        _ => {
            let mut state = before.changes(&lua);
            // and what changed in the game tree and the data stores
            let tree = dump.call::<Vec<String>>(()).unwrap_or_default();
            // a line per instance, by its path: one that changed shows as it is now, one that's
            // gone as it was
            let path = |l: &String| l.split(' ').next().unwrap_or_default().to_string();
            let old = tree_before.iter().collect::<std::collections::HashSet<_>>();
            let new_paths = tree.iter().map(path).collect::<std::collections::HashSet<_>>();
            state.extend(tree.iter().filter(|l| !old.contains(l)).map(|l| format!("game: {}", normalize(l, &mut addresses))));
            state.extend(tree_before.iter().filter(|l| !new_paths.contains(&path(l))).map(|l| format!("game, gone: {}", normalize(l, &mut addresses))));
            state.extend(returned.iter().map(|v| format!("return: {}", describe(v))));
            state
        }
    };
    let calls = calls.borrow().clone();
    Observation { log, ending, state, calls }
}

// a call argument, uncut
fn shallow_full(value: &mlua::Value) -> String {
    match value {
        mlua::Value::String(s) => format!("{:?}", String::from_utf8_lossy(&s.as_bytes())),
        other => shallow(other),
    }
}

fn clip(text: &str) -> String {
    if text.len() > 80 { format!("{}...", &text[..text.floor_char_boundary(80)]) } else { text.to_string() }
}

// a value as one call argument: no deeper than its type for anything that isn't plain data
fn shallow(value: &mlua::Value) -> String {
    match value {
        mlua::Value::String(s) => {
            let text = String::from_utf8_lossy(&s.as_bytes()).into_owned();
            if text.len() > 60 { format!("{:?}...", &text[..text.floor_char_boundary(60)]) } else { format!("{text:?}") }
        }
        mlua::Value::Nil | mlua::Value::Boolean(_) | mlua::Value::Integer(_) | mlua::Value::Number(_) | mlua::Value::Vector(_) => number_text(value),
        other => other.type_name().to_string(),
    }
}

// numbers the way the prelude's describe writes them: nan and -0 spelled out
// a vector's component, a 32-bit float, in the fewest digits that read back as it
fn float_text(c: f32) -> String {
    if c.is_nan() {
        "nan".into()
    } else if c == 0.0 && c.is_sign_negative() {
        "-0".into()
    } else {
        format!("{c}")
    }
}

fn number_text(value: &mlua::Value) -> String {
    match value {
        mlua::Value::Number(n) if n.is_nan() => "nan".into(),
        mlua::Value::Number(n) if *n == 0.0 && n.is_sign_negative() => "-0".into(),
        other => other.to_string().unwrap_or_else(|_| other.type_name().into()),
    }
}

// a value all the way down, tables with their keys sorted and their metatables, a table seen
// before as a back-reference; nothing that depends on where things are in memory
fn describe(value: &mlua::Value) -> String {
    let mut seen = HashMap::new();
    let mut budget = DESCRIBE_BUDGET;
    let mut out = String::new();
    describe_into(value, &mut seen, &mut budget, &mut out);
    out
}

// tables visited per value: past it, the rest is "..."
const DESCRIBE_BUDGET: usize = 2000;

fn describe_into(value: &mlua::Value, seen: &mut HashMap<usize, usize>, budget: &mut usize, out: &mut String) {
    let mlua::Value::Table(table) = value else {
        out.push_str(&match value {
            mlua::Value::String(_) | mlua::Value::Nil | mlua::Value::Boolean(_) | mlua::Value::Integer(_) | mlua::Value::Number(_) | mlua::Value::Vector(_) => shallow(value),
            other => other.type_name().to_string(),
        });
        return;
    };
    let id = table.to_pointer() as usize;
    if let Some(n) = seen.get(&id) {
        out.push_str(&format!("<table {n}>"));
        return;
    }
    if *budget == 0 {
        out.push_str("...");
        return;
    }
    *budget -= 1;
    let n = seen.len() + 1;
    seen.insert(id, n);
    // keys in a fixed order: a table's own walk order depends on how it was built
    let mut entries = table.pairs::<mlua::Value, mlua::Value>().flatten().map(|(k, v)| (describe_key(&k), v)).collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    out.push('{');
    for (i, (key, v)) in entries.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(key);
        out.push('=');
        describe_into(v, seen, budget, out);
    }
    if let Some(meta) = table.metatable() {
        out.push_str(if entries.is_empty() { "<meta>=" } else { ", <meta>=" });
        describe_into(&mlua::Value::Table(meta), seen, budget, out);
    }
    out.push('}');
}

// a key goes no deeper than its type: a table used as a key is the same key whatever is in it
fn describe_key(key: &mlua::Value) -> String {
    match key {
        mlua::Value::Table(_) => "<table>".into(),
        other => shallow(other),
    }
}

// a global's name as the program wrote it
fn global_name(key: &mlua::Value) -> String {
    match key {
        mlua::Value::String(s) => String::from_utf8_lossy(&s.as_bytes()).into_owned(),
        other => format!("[{}]", describe_key(other)),
    }
}

// The globals and the fields of the tables among them, by identity, before the program runs
struct Snapshot {
    globals: HashMap<String, (mlua::Value, Option<HashMap<String, mlua::Value>>)>,
}

impl Snapshot {
    fn take(lua: &Lua) -> Snapshot {
        let mut globals = HashMap::new();
        let env = lua.globals();
        for (key, value) in env.pairs::<mlua::Value, mlua::Value>().flatten() {
            let fields = match &value {
                // _G is the globals themselves, already gone through one by one
                mlua::Value::Table(t) if t.to_pointer() == env.to_pointer() => None,
                mlua::Value::Table(t) => Some(t.pairs::<mlua::Value, mlua::Value>().flatten().map(|(k, v)| (describe_key(&k), v)).collect()),
                _ => None,
            };
            globals.insert(global_name(&key), (value, fields));
        }
        Snapshot { globals }
    }

    // what changed since: a new or replaced global in full, a field changed in a table that was
    // already a global, and a global that's gone
    fn changes(&self, lua: &Lua) -> Vec<String> {
        let same = |a: &mlua::Value, b: &mlua::Value| match (a, b) {
            (mlua::Value::Number(x), mlua::Value::Number(y)) => x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()),
            _ => a == b,
        };
        let mut lines = Vec::new();
        let mut present = std::collections::HashSet::new();
        for (key, value) in lua.globals().pairs::<mlua::Value, mlua::Value>().flatten() {
            let name = global_name(&key);
            present.insert(name.clone());
            match self.globals.get(&name) {
                Some((old, fields)) if same(old, &value) => {
                    let (Some(fields), mlua::Value::Table(t)) = (fields, &value) else { continue };
                    let mut now = std::collections::HashSet::new();
                    for (k, v) in t.pairs::<mlua::Value, mlua::Value>().flatten() {
                        let field = describe_key(&k);
                        if !fields.get(&field).is_some_and(|old| same(old, &v)) {
                            lines.push(format!("{name}[{field}] = {}", describe(&v)));
                        }
                        now.insert(field);
                    }
                    lines.extend(fields.keys().filter(|f| !now.contains(*f)).map(|f| format!("{name}[{f}] = nil")));
                }
                _ => lines.push(format!("{name} = {}", describe(&value))),
            }
        }
        lines.extend(self.globals.keys().filter(|k| !present.contains(*k)).map(|k| format!("{k} = nil")));
        lines.sort();
        lines
    }
}

fn error_text(error: &mlua::Error) -> String {
    match error {
        mlua::Error::RuntimeError(text) => text.lines().next().unwrap_or_default().to_string(),
        mlua::Error::CallbackError { cause, .. } => error_text(cause),
        mlua::Error::MemoryError(_) => OUT_OF_MEMORY.to_string(),
        other => other.to_string().lines().next().unwrap_or_default().to_string(),
    }
}

// "prog:12: msg" -> "prog:?: msg" and "0x00007f..." -> "0x#1" numbered by first appearance
// (a map, not a list: a program stuck printing a fresh table every iteration has a million of them).
// And "attempt to call missing method 'm' of table" -> "attempt to call a nil value": the same
// failure, worded by whether the call went through NAMECALL, and o:m() and o.m(o) do the same
pub fn normalize(text: &str, addresses: &mut HashMap<String, usize>) -> String {
    const MISSING: &str = "attempt to call missing method '";
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if text[i..].starts_with(MISSING)
            && let Some(of) = text[i + MISSING.len()..].find("' of ")
        {
            let kind = i + MISSING.len() + of + 5;
            let len = bytes[kind..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
            if len > 0 {
                out.push_str("attempt to call a nil value");
                i = kind + len;
                continue;
            }
        }
        // an error a traced function raises (see TRACER) has the wrapper's position in front, where
        // without the tracer it would be the line of the program that called it
        if let Some(rest) = text[i..].strip_prefix("tracer:")
            && let digits = rest.bytes().take_while(u8::is_ascii_digit).count()
            && digits > 0
            && rest.as_bytes().get(digits) == Some(&b':')
        {
            out.push_str("prog:?:");
            i += "tracer:".len() + digits + 1;
            continue;
        }
        // prog, or a module graph's prog.<module>: error prefixes ("prog:12:") and
        // debug.traceback() frames ("prog:448\n", "prog:172 function foo", escaped in trace args)
        if text[i..].starts_with("prog") {
            let name = 4 + bytes[i + 4..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_' || **b == b'.').count();
            let digits = if bytes.get(i + name) == Some(&b':') { bytes[i + name + 1..].iter().take_while(|b| b.is_ascii_digit()).count() } else { 0 };
            if digits > 0 {
                let after = i + name + 1 + digits;
                let frame_end = matches!(bytes.get(after), Some(b':' | b'\n' | b'\r' | b'"') | None)
                    || text[after..].starts_with("\\n")
                    || text[after..].starts_with("\\r")
                    || text[after..].starts_with(" function ");
                if frame_end {
                    out.push_str(&text[i..i + name]);
                    out.push_str(":?");
                    i = after;
                    continue;
                }
            }
        }
        if text[i..].starts_with("0x") {
            let hex = bytes[i + 2..].iter().take_while(|b| b.is_ascii_hexdigit()).count();
            if hex >= 6 {
                let address = &text[i..i + 2 + hex];
                let next = addresses.len() + 1;
                let index = *addresses.entry(address.to_string()).or_insert(next);
                out.push_str(&format!("0x#{index}"));
                i += 2 + hex;
                continue;
            }
        }
        // Windows writes a %p address without 0x: 16 hex digits, after "table: " and the like. Only
        // there: elsewhere 16 hex digits after ": " are a program's own output, and folding them into
        // an address number would let two different values compare equal
        if cfg!(windows) && i >= 2 && &bytes[i - 2..i] == b": " {
            let hex = bytes[i..].iter().take_while(|b| b.is_ascii_hexdigit()).count();
            if hex == 16 {
                let address = format!("0x{}", text[i..i + 16].to_ascii_lowercase());
                let next = addresses.len() + 1;
                let index = *addresses.entry(address).or_insert(next);
                out.push_str(&format!("0x#{index}"));
                i += 16;
                continue;
            }
        }
        let c = text[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_error_and_traceback_lines() {
        let mut addrs = HashMap::new();
        assert_eq!(normalize("prog:12: boom", &mut addrs), "prog:?: boom");
        assert_eq!(
            normalize("tests:1479: err\nprog:448\nprog:172 function runExecutor\nprog.sub:9", &mut addrs),
            "tests:1479: err\nprog:?\nprog:? function runExecutor\nprog.sub:?",
        );
        assert_eq!(
            normalize(r#""tests:1479\nprog:448\nprog:172 function runExecutor\nprog:99""#, &mut addrs),
            r#""tests:1479\nprog:?\nprog:? function runExecutor\nprog:?""#,
        );
        // Non-frame text after digits is left intact
        assert_eq!(normalize("prog:42 items", &mut addrs), "prog:42 items");
    }
}
