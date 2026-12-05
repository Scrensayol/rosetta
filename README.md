# Rosetta

A standardized, open-source benchmark for Luau decompilers.

Rosetta compiles a program, runs it, hands the bytecode to a decompiler, recompiles what comes
back and runs that. If the two runs do the same thing, it passes. Leaderboard and every
official result: [rosetta.wtf](https://rosetta.wtf/). News: [Discord](https://discord.gg/7qE27wRwnd).

## Grading

Every program is compiled at six profiles (`-O0`, `-O1`, `-O2`, each at debug level 1 and 2),
and every decompiler gets the same bytes.

| verdict | meaning |
| --- | --- |
| pass | recompiles and does exactly what the original did: see below |
| wrong | recompiles but behaves differently: the worst outcome |
| doesn't recompile | the output isn't valid Luau |
| refused | a clean non-zero exit: no output, but no wrong output either |
| failed | crashed, or ran past 30 seconds |
| unusable | the input itself doesn't finish; it counts for nobody |

"Does the same thing" means four things match: everything it prints, in order; how it ends
(returns, or errors with which message, or runs out of time); every global it creates, changes
or removes, and every field it changes in a table that was already there (the standard library
included), compared all the way down, and what changed in the Roblox world it runs in (see
below); and what the main chunk returns. Line numbers in error
messages and heap addresses are normalized away, since a faithful decompile can't keep them, and
so is the one error worded by how a method was called (`o:m()` with no `m` says "attempt to call
missing method", `o.m(o)` says "attempt to call a nil value").

Passes also get a stricter, separate check: whether the output made the same calls that change
things (`table.insert`, `table.remove`, `table.sort`, `setmetatable`, `rawset`, coroutine
switches, buffer writes) with the same arguments, in the same order. A program can get the same
result through different calls, so this is reported beside the score as "same calls" and doesn't
change it. Pure functions aren't tracked, since the compiler folds some of them away.

In the tiers of about 900 round trips (quick, hard-quick, obfuscated), every pass is decompiled a
second time. A decompiler whose output changes from run to run has to be right every time, so a
second output that's wrong turns the pass into a failure. One that's different but still right
only shows beside the score, as "same output again".

The score is passes out of usable round trips. Wrong output is reported on its own, because
refusing 1% is far better than being quietly wrong 1% of the time. Passes are also measured
against the source for readability (token similarity, size, locals, nesting, added endless loops,
recovered names). No model is in the loop.

## The Roblox environment

Every program runs inside a deterministic stand-in for Roblox ([src/roblox.luau](src/roblox.luau)),
so real Roblox code runs the way it would in a game:

- `game` and its services, with Instances that have properties, events, attributes and tags, and
  that error the way Roblox does on a bad member or a bad value;
- `task`, `wait` and signals on a virtual clock that moves in 1/60 s frames;
- Vector3 (Luau's own vector type, with `Vector3.new` compiled as the vector constructor, as on
  Roblox), CFrame, Color3, UDim2 and Enum;
- TweenService, DataStoreService (in memory, with a request that fails now and then), HttpService's
  JSON and CollectionService.

The world tells the same story every run: Player1 is there from the start, Player2 joins at 1 s
and leaves at 3 s, E is pressed at 1.5 s and the mouse clicked at 2 s. The main chunk runs as a
thread, so it can yield, and the scheduler then runs whatever it left behind for up to two
virtual minutes, then `BindToClose`. What changed in the game tree and the data stores is part
of what has to match. It isn't Roblox, but it doesn't have to be: the original and the decompile
run in the same one.

## Programs

- **cases/**: hand-written programs aimed at what decompilers get wrong: inlining, loop exits,
  upvalues, NaN and number edges, precedence, deep nesting, metamethods, `getfenv`, type
  syntax, register limits and more, plus Roblox-shaped scripts (`roblox_*`: leaderstats with a
  data store, tweens, a round loop, CFrame math, remotes, CollectionService components, input and
  UI). New edge cases are welcome.
- **limits** ([src/limits.rs](src/limits.rs)): six programs written out by code at the sizes where
  the bytecode changes shape: 33,000 constants (LOADKX, and globals that can't be GETIMPORT),
  branch and loop bodies past 32,767 instructions (JUMPX), a closure over 190 upvalues and a chain
  of 60 nested ones, 100 nested ifs and 40 nested loops, constructors of 5,000 items and 600 keys,
  a 70 KB string and a 100-operand concatenation. Every tier but obfuscated runs them.
- **libraries/**: real open-source libraries (middleclass, inspect, json.lua, lume, tween.lua,
  LibDeflate, bump.lua, binaryheap.lua, semver.lua, md5.lua, Lua Fun) and Luau written for Roblox
  (evaera's Promise, t, and RbxUtil's TableUtil, Option and Signal). Only the library is
  decompiled, then its own test suite runs against the output.
  See [libraries/README.md](libraries/README.md).
- **generated**: random programs built from a seed. Half of them (`nasty<seed>`, odd seeds) come
  from a meaner grammar: longer, nested deeper, more templates, `...` and multi-value calls spread
  into argument lists, values rotated through multiple assignment, and closures that change their
  upvalues from inside loops.
- **mutants**: the cases mutated over and over, keeping only the ones whose bytecode shows
  something new.

## Running it

A decompiler is a command: `name=command`, where `{}` is a raw bytecode file and the source comes
out on stdout. Web APIs get a small script in [adapters/](adapters).

```sh
cargo build --release
./target/release/rosetta bench --decompiler "mine=/path/to/decompiler {}" --version mine=1.0
./target/release/rosetta bench --tier full --decompiler "mine=/path/to/decompiler {}" --version mine=1.0
```

| tier | programs | round trips |
| --- | --- | --- |
| quick | the 62 cases, 6 limits programs, 16 libraries, the 27 gauntlet programs, and the 100 generated programs and mutants with the most bytecode features | 1,266 |
| full | the cases, limits programs, libraries, gauntlet, 1000 generated programs and 1000 mutants | 12,666 |
| hard-quick / hard-full | the same programs with their bytecode rewritten first | 1,266 / 12,666 |
| obfuscated | quick's programs but the limits ones, obfuscated as source first | 1,230 |
| observed | quick's programs in an environment that logs every global they touch | 1,266 |
| nightmare | quick's programs but the limits ones, obfuscated as source and then rewritten at x6 or x7 | 1,230 |
| malformed | quick's programs but the limits ones, with their bytecode broken on purpose | 1,230 |
| typed | the cases and libraries that have types, compiled with type information | 204 |
| matrix | quick's programs compiled by five older Luau releases (bytecode v3 to v6) | 1,260 |
| readable | quick's programs, where a pass also has to read like the original | 1,266 |

Every tier has the gauntlet too: generated programs from far past the bench's own seeds that a
strong decompiler got wrong when they were searched for (`GAUNTLET` in
[src/bench.rs](src/bench.rs)). A case split by `--- module: <name>` lines is a module graph: each
module is compiled, decompiled and recompiled on its own, and `require` (as Roblox's: once, one
value, a cycle errors) loads them, the originals for what the program has to do and the
recompiled ones for what it did.

`bench` writes `<name>-<tier>.json` with every program's verdict at every profile.
`--options name=...` records the settings a decompiler ran with, which the result page shows. `--gallery`
also writes `<name>-<tier>.gallery.json`, with the source, output and where they differ for every
failure, which the website shows in a failed test's "see why" panel.

Other commands: `check` (cases only), `fuzz`, `mutate`, `gen`, `compile`, `transform-check`,
`library-check`, `gallery`, plus `--reduce` to shrink a failing program and
`--baseline` for CI. `rosetta help` lists them all.

The suite is pinned as `rosetta-6` (Luau 0.747): which programs run and how is hashed, so two
results with the same hash ran the same programs.

### The hard tiers

Roblox bytecode always comes from Roblox's compiler, so a decompiler can lean on its patterns.
The hard tiers rewrite the bytecode so it does exactly the same thing but looks different
([src/transform.rs](src/transform.rs)), and every rewrite is checked to print exactly what
the original did. They measure real control-flow and data-flow analysis, and are scored apart
from quick and full.

| level | what changes |
| --- | --- |
| x1 | shifted registers, no-ops, jumps to the next instruction, unreachable junk |
| x2 | + shuffled registers, equivalent instruction swaps, shuffled basic blocks, no local debug info |
| x3 | + opaque always-taken branches guarding junk, shuffled functions, no upvalue names |
| x4 | + debug info that lies: every register named over ranges that mean nothing, with keywords, non-identifiers, the program's own globals and decompiler-style names like `v1`, often two live registers under one name; fake parameter, upvalue and function names; scrambled line info |
| x5 | + control flow no compiler writes: short blocks copied in wherever something jumps to them (loops rotated so the test runs in two places, if/else branches that never meet again), returns merged into shared exits, method calls without `NAMECALL`, comparisons with constants through a scratch register |
| x6 | + loops with two ways in: a loop's head copied before it, with a branch that jumps past it into the body (irreducible control flow, which no structured source has) |
| x7 | + values written on one path only: an instruction split into a copy that writes a scratch register and a test that picks it up later, so a register holds a value only when an earlier branch went one way |

Each hard profile runs at one level: `O0g1+x7`, `O1g0+x2`, `O2g1+x4`, `O0g0+x1`, `O1g2+x6`,
`O2g2+x7`. Two of them are stripped (debug level 0: no function names, no locals, no line info),
the way some dumps are. None of this changes what a program does, which the round trip checks: a decompiler
that trusts debug info has to check it against the code first, and one that recognizes the
compiler's shapes instead of following the control flow has nothing to recognize from x5 up.

### The obfuscated tier

Scripts in the wild are often obfuscated as source before they're ever compiled. The obfuscated
tier does the same to quick's programs: each is lowered to Lua 5.1 with
[darklua](https://github.com/seaofvoices/darklua), then obfuscated from a fixed seed by one of two
open-source obfuscators ([src/obfuscate.rs](src/obfuscate.rs)). All of it runs inside Rosetta, so
nothing has to be installed. The decompiler gets the obfuscated program's bytecode and has to give
back something that still prints what it printed: nobody has to deobfuscate anything, but the
obfuscator's VM, decoders and flattened control flow all have to survive. A program the
obfuscator breaks counts as unusable. `rosetta obfuscate-check` shows how many survive at each
level, and `rosetta obfuscate <file> --level N` prints what a program becomes.

| level | obfuscator | programs kept (rosetta-5, of 171) | average size |
| --- | --- | --- | --- |
| o1 | Prometheus Weak: flattened control flow, a constant array | 150 | 50 KB |
| o2 | Prometheus Medium: a VM, encrypted strings, flattening outside the VM, numbers as expressions | 134 | 1.25 MB |
| o3 | Prometheus Strong: all of the above, flattening inside the VM too | 133 | 1.26 MB |
| o4 | Hercules: compiled to Lua 5.1 bytecode for its own interpreter, then junk control flow, junk code, renaming, a wrapper, compression | 33 | 75 KB |

The obfuscated tier's profiles are `O0g1+o1`, `O1g1+o4`, `O2g1+o3`, `O0g2+o2`, `O1g2+o3` and
`O2g2+o4`.

Prometheus's anti-tamper step is left out, since it trips on any change to the program's line
layout, which every decompiler makes. So is Strong's number representation mutation, which breaks
nearly every program under Luau. Based on Prometheus by Elias Oelschner,
https://github.com/prometheus-lua/Prometheus (vendored in [vendor/prometheus](vendor/prometheus)).

[Hercules](https://github.com/zeusssz/hercules-obfuscator) (Apache-2.0, vendored untouched in
[vendor/hercules](vendor/hercules)) is written for Lua 5.2 and up, so Rosetta adapts it as it
loads: its `goto continue` becomes Luau's `continue`, its VM's `math.tointeger` (a no-op with
Luau's one number type) goes, and the functions and watermark its VM keeps in globals become
locals, since they'd otherwise count as globals every program changed. `\u{...}` escapes are
turned into byte escapes first, which its lexer can't read. Its anti-tamper and run-time loaders
are left out like Prometheus's anti-tamper, and so are its opaque predicates, inlining,
string-to-expressions and string encoding, which rewrite source as text and leave a third of the
cases as something its own VM compiler can't parse. Where its VM can't compile a program at all,
the program is left out rather than passed along without one. What survives is few but mean: its
VM still has bugs (`{ b = false or nil, 5 }` does arithmetic on nil), and a Lua-in-Lua interpreter
runs the harder generated programs past the step budget.

### The nightmare tier

The obfuscated tier's programs with their bytecode then rewritten at x6 or x7: `O0g1+o1+x7`,
`O1g1+o4+x6`, `O2g1+o3+x7`, `O0g2+o2+x6`, `O1g2+o3+x6`, `O2g2+o4+x7`. Each step is checked
like its own tier's.

### The observed tier

Printing the same thing isn't all a program does. The observed tier runs each program in an
environment that logs every global and library field it reads or writes, in order
(`[env] get print`, `+e2`). The output has to touch the same globals in the same order: a
decompiler that hoists a global read, drops one it thinks is unused, or adds a `math.sqrt` that
wasn't there fails. Since Luau's compiler folds builtins it knows (`type("x")`) only when nothing
could have changed them, this tier compiles with every builtin turned off, so what's folded
doesn't depend on the source's shape. Error messages are compared without their line numbers.

### The malformed tier

A decompiler that reads bytecode from the internet gets broken bytecode sooner or later. The
malformed tier breaks it on purpose ([src/malformed.rs](src/malformed.rs)), one way per profile:
`b1` cut short, `b2` bits flipped, `b3` opcodes that don't exist, `b4` operands out of range, `b5`
jumps out of the function or into an AUX word, `b6` tables pointing nowhere. Nothing right can
come back, so nothing is compared: a decompiler passes when it ends on its own, refusing or
giving output, and fails when it crashes or runs past 30 seconds.

### The typed tier

The cases and libraries that have types, compiled with type information for every function
(`+t1+y1`). A pass has to bring back every function's parameter and upvalue types as well, which
the recompiled bytecode's type information shows.

### The compiler matrix

Scripts in old dumps came from old compilers. The matrix tier compiles quick's programs with five
older Luau releases (545, 609, 624, 663 and 701: bytecode v3, v4, v5 and v6), built from
[luau0-src](https://crates.io/crates/luau0-src) by [compilers/build.sh](compilers/build.sh)
(`+k545`). What comes back is recompiled with today's compiler, since the old bytecode runs on
today's VM all the same. `debug_observable` is left out: older releases name fewer functions.

### The readability tier

Quick's programs, where a pass also has to read like the original (`+r1`): no more than 1.5
times its tokens, no endless loops it didn't have, nesting no more than two deeper, half its token
shape in order, and at debug level 2 nine in ten of its local names. Each of those is something a
reader would have to undo by hand.

### Recompile fidelity

`rosetta fidelity <dir> --decompiler ...` scores a decompiler on real scripts, Roblox-encoded
bytecode as an executor dumps it (any version from 3 to 14). Nothing can run, so it's a score
and not a tier: each script is decompiled and recompiled at O2, and the recompiled chunk's
functions, string constants and opcode mix are set beside the original's. Run `--decompiler
empty=true` next to it for the floor: about half of a game's scripts are a lone main function.

## Results

Suite rosetta-6. sunberry's rows ran 2026-12-03, everyone else's overnight into 2026-12-04, the
rest and the reruns from the evening of 2026-12-04 on, and the board fills in as they finish.
Round trips passed, out of what's usable for each tier:

| decompiler | quick | full | hard-quick | hard-full | observed | typed | matrix | readable | malformed | obfuscated | nightmare |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Composite rust | 1,261 / 1,261 | 12,662 / 12,662 | 752 / 1,256 | 7,708 / 12,645 | 1,173 / 1,264 | 126 / 204 | 953 / 953 | 869 / 1,260 | 1,230 / 1,230 | 740 / 741 | 25 / 741 |
| Composite luau | 1,256 / 1,261 | 12,655 / 12,660 | 706 / 1,256 | 7,032 / 12,646 | 1,154 / 1,264 | 123 / 204 | 950 / 954 | 1,012 / 1,261 | 1,230 / 1,230 | 573 / 740 | 8 / 742 |
| luarust 2.10 | 1,260 / 1,262 | 12,653 / 12,660 | - | - | 1,109 / 1,264 | 115 / 204 | 416 / 953 | 978 / 1,261 | - | - | - |
| luacid | 1,234 / 1,262 | 12,608 / 12,660 | 415 / 1,256 | 4,182 / 12,646 | 881 / 1,265 | 42 / 204 | 930 / 954 | 876 / 1,261 | 1,230 / 1,230 | 243 / 739 | 0 / 739 |
| AnnonyA 0.2.0 (da2374e) | 1,212 / 1,262 | 12,518 / 12,663 | 802 / 1,256 | 8,335 / 12,645 | 1,111 / 1,262 | 46 / 204 | 907 / 953 | 597 / 1,262 | 1,230 / 1,230 | - | 0 / 740 |
| sunberry 0.5.7 (c2e089e) | 1,239 / 1,261 | 12,509 / 12,661 | 467 / 1,256 | 4,633 / 12,645 | 1,243 / 1,263 | 117 / 204 | 938 / 953 | 931 / 1,261 | 1,208 / 1,230 | 111 / 741 | 0 / 740 |
| lua.expert | 1,207 / 1,262 | 12,288 / 12,661 | 185 / 1,257 | 1,836 / 12,645 | 1,211 / 1,264 | 108 / 204 | 914 / 953 | 399 / 1,264 | 1,230 / 1,230 | 552 / 739 | 0 / 739 |
| Tovek 2.7 | 1,149 / 1,262 | 12,009 / 12,661 | 182 / 1,256 | 1,852 / 12,645 | 1,066 / 1,264 | 123 / 204 | 741 / 953 | 876 / 1,261 | 1,229 / 1,230 | - | 0 / 739 |
| Oracle v2 | 1,139 / 1,261 | 11,604 / 12,662 | 408 / 1,256 | - | 1,192 / 1,265 | 109 / 204 | 911 / 953 | 942 / 1,261 | - | - | - |
| sunberry (old core) | 790 / 1,261 | 8,177 / 12,660 | 87 / 1,258 | 719 / 12,645 | 668 / 1,264 | 68 / 204 | 534 / 953 | 397 / 1,261 | 803 / 1,230 | 0 / 739 | 0 / 739 |
| Fission 1.0.5-beta | 701 / 1,261 | 7,281 / 12,662 | 128 / 1,256 | 1,333 / 12,645 | 704 / 1,264 | 86 / 204 | 556 / 953 | 574 / 1,264 | 1,230 / 1,230 | 386 / 741 | 0 / 740 |

Wrong: different output or output that doesn't recompile, plus crashes and timeouts (in typed:
types that didn't come back; in readable: output past the readability bar; in malformed, where
nothing right can come back: crashes and hangs only):

| decompiler | quick | full | hard-quick | hard-full | observed | typed | matrix | readable | malformed | obfuscated | nightmare |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Composite rust | 0 | 0 | 0 | 0 | 91 | 78 | 0 | 391 | 0 | 0 | 0 |
| Composite luau | 2 | 2 | 1 | 1 | 109 | 81 | 4 | 247 | 0 | 0 | 0 |
| luarust 2.10 | 2 | 7 | - | - | 155 | 89 | 1 | 283 | - | - | - |
| luacid | 20 | 44 | 251 | 2,605 | 376 | 162 | 14 | 377 | 0 | 17 | 2 |
| AnnonyA 0.2.0 (da2374e) | 50 | 145 | 454 | 4,306 | 151 | 158 | 46 | 665 | 0 | - | 676 |
| sunberry 0.5.7 (c2e089e) | 18 | 130 | 5 | 41 | 16 | 87 | 10 | 326 | 22 | 630 | 526 |
| lua.expert | 20 | 158 | 1 | 1 | 18 | 96 | 16 | 830 | 0 | 0 | 0 |
| Tovek 2.7 | 35 | 70 | 2 | 2 | 118 | 79 | 48 | 307 | 1 | - | 0 |
| Oracle v2 | 119 | 1,056 | 739 | - | 71 | 95 | 37 | 316 | - | - | - |
| sunberry (old core) | 471 | 4,483 | 1,171 | 11,926 | 596 | 136 | 419 | 864 | 427 | 739 | 739 |
| Fission 1.0.5-beta | 555 | 5,369 | 1,114 | 11,273 | 558 | 118 | 395 | 688 | 0 | 311 | 685 |

A dash means not run yet or held back for a rerun. Still to come: Oracle's hard-full onward.
Held back because something other than the decompiler got in the way: luarust's hard, obfuscated
and nightmare tiers (its server answered slowly for hours, so timeouts land at every level, x1
included), luarust's and Oracle's malformed (their adapters counted an HTTP error answer as a
crash, but a web API can only fail malformed by hanging), and AnnonyA's and Tovek's obfuscated
(they ran next to the web benches, so they may have timed out more than they would alone).
sunberry's obfuscated and nightmare were held for that too and reran alone; most of their misses
are still 30-second timeouts (630 and 526), so those are sunberry's own. Each tier's total
leaves out what's unusable for it: the matrix tier,
for one, can't use programs an older compiler doesn't take.

Notes: the old core ran with its address space capped at 4 GiB, after one quick program took it
to 4.7 GB (going over counts as a crash; its quick score is the same either way). Composite ran as
build luau 53262fd9d3d1 / rust 4584ff7834b5 for every tier. luarust is 2.10. AnnonyA's hard-quick
timeouts are its own: every one of them is at x7. Composite rust is the first to pass every quick
and full round trip, and both Composite backends are wrong once at most on hard-full; what they
don't pass there they refuse ("unstructured jump is not yet ported"). rosetta-6 shipped with a
line-exact tier, which kept line numbers in error messages; it's gone (2026-12-04), since it
failed output laid out to read well, the thing the readable tier asks for.

### rosetta-5

Suite rosetta-5. Quick and full ran 2026-11-28 and 29 (AnnonyA and sunberry 2026-12-01); every
hard-tier row but lua.expert's, every Fission row, and the obfuscated rows of AnnonyA, sunberry and
Composite ran 2026-12-01 and 02. Round trips passed (obfuscated is out of 615 or 616 usable, the
others out of 1,062 and 12,462):

| decompiler | quick | full | hard-quick | hard-full | obfuscated | wrong (full / hard-full / obfuscated) |
| --- | --- | --- | --- | --- | --- | --- |
| AnnonyA 0.2.0 (8209bed) | 1,062 | 12,462 | 1,029 | 12,024 | 211 | 0 / 437 / 3 |
| sunberry 0.5.7 (c2e089e) | 1,058 | 12,450 | 588 | 6,954 | 80 | 0 / 0 / 0 |
| Composite rust | 1,047 | 12,417 | 1,061 | 12,462 | 570 | 32 / 0 / 0 |
| Composite luau | 1,045 | 12,405 | 1,059 | 12,447 | 494 | 25 / 0 / 0 |
| luacid | 1,050 | 12,290 | 396 | 4,651 | 216 | 164 / 2,240 / 14 |
| luarust 2.7.1 (hard tiers 2.9) | 1,045 | 12,288 | 1,053 | 12,430 | 401 | 165 / 26 / 88 |
| lua.expert | 1,035 | 12,087 | 160 | 1,828 | 481 | 176 / 1 / 0 |
| Tovek 2.7 | 966 | 11,900 | 161 | 1,840 | 490 | 38 / 0 / 0 |
| Oracle v2 | 989 | 11,740 | 366 | 4,264 | 463 | 720 / 1,379 / 0 |
| sunberry (old core) | 684 | 8,259 | 99 | 706 | 0 | 4,195 / 11,751 / 614 |
| Fission 1.0.5-beta | 643 | 7,612 | 133 | 1,340 | 323 | 4,838 / 11,120 / 260 |

"wrong" counts wrong output plus output that doesn't recompile: luarust's 88 on the obfuscated
tier don't recompile, and most of luacid's hard-full ones don't either. The hard tiers got
meaner in rosetta-5 (x4 lies in the debug info, x5 writes control flow no compiler writes, two
profiles strip debug info to level 0). Composite rust is the first to pass all of hard-full, and
Composite luau, luarust and AnnonyA get almost all of it; Composite rust also gets the most of the
obfuscated tier, wrong nowhere on either. Tovek is wrong nowhere on hard-full or obfuscated;
sunberry fails most of the obfuscated tier but isn't wrong there either. sunberry c2e089e's
obfuscated score is below 0.5.7's 103 because of 30 s timeouts: a fix for closures made in loops
made its lifter slower on that bytecode. The obfuscated tier's usable count is 615 or 616 because
one md5 variant runs close to the time limit: usable in some runs, not in others.

Composite runs as two rows, one per backend (`?backend=luau` or `rust`), each result naming the
Composite build it ran on (Composite redeployed during the rust obfuscated run). lua.expert's
server answered every request with Cloudflare's 522 for the whole rerun, so its hard-tier rows
are still from before transform-5 (#4), when x5 picked its rewrites in a different order every run;
the website marks them "old bytecode" until they're rerun. Per-test verdicts, failures, readability
and "same calls" for every run are on [the website](https://rosetta.wtf/), and rosetta-4's results
are archived there.

Rosetta started inside sunberry and shares its author, so be suspicious: everything needed to
rerun these numbers is here, and cases that break sunberry are as welcome as any other.

## Website

[site/](site) is the static GitHub Pages site: the leaderboard (every tier at once, then one at a
time), a page of decompilers, and the result viewer. The viewer marks a file **verified** (an
official result, by SHA-256 or signature), **spoofed** (its numbers contradict themselves) or
**unverified**. To publish an official result, copy it into `site/results/` and run
`site/build-index.sh`. Older suites' results live in `site/results/<suite>/`.

## License

MIT, see [LICENSE](LICENSE).

The logos in [site/assets/logos/](site/assets/logos) (decompilers, AI companies, key providers)
belong to their owners. They're there only to name what the decompiler pages talk about, and
aren't covered by Rosetta's MIT license.
