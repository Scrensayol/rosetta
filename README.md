# Rosetta

A standardized, open-source benchmark for Luau decompilers.

Rosetta compiles a program, runs it, hands the bytecode to a decompiler, recompiles what comes back
and runs that. If the two runs do the same thing, it passes. Leaderboard and every official result:
[rosetta.wtf](https://rosetta.wtf/). News: [Discord](https://discord.gg/7qE27wRwnd).

## Grading

Every program is compiled at several profiles (an optimization level, a debug level, and what else
is asked of it, like `O2g1+e2`), and every decompiler gets the same bytes.

| verdict | meaning |
| --- | --- |
| pass | recompiles and does exactly what the original did: see below |
| not recovered | does what the original did, but the types or the readable source its profile asks for didn't come back |
| wrong | recompiles but behaves differently: the worst outcome |
| doesn't recompile | the output isn't valid Luau |
| refused | a clean non-zero exit: no output, but no wrong output either |
| failed | crashed, or ran past 30 seconds |
| unusable | the input itself doesn't finish or compile there; it counts for nobody |
| not run | this program says nothing at this profile (no types to bring back, say); it counts for nobody |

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

One pass in ten is decompiled a second time, always the same ones, and if any of those comes back
different, every pass is. A decompiler whose output changes from run to run has to be right every
time, so a second output that's wrong turns the pass into a failure. One that's different but still
right only shows beside the score, as "same output again". Until 2026-12-27 every pass was
decompiled twice, whatever came back. That was close to half of a good decompiler's requests, and in
rosetta-8's first ten results it changed no public verdict, so those stand as they are.

Two numbers come out of it. The **score** is passes out of the round trips that count, over the
public programs, and anyone can rerun it. The **ranking** is what decompilers are placed by from
rosetta-8 on: it adds the private programs (see [Hidden tests](#hidden-tests)), and every wrong
output takes half a pass away. A refusal costs only the pass it isn't. Whoever gets no output knows
it, and whoever gets wrong code that looks right doesn't, so a guess has to be right more than a
third of the time to be worth making. Both numbers are in every result.

Passes are also measured against the source for readability (token similarity, size, locals,
nesting, added endless loops, recovered names). No model is in the loop.

The grading is checked too: `rosetta perfect-check` runs a decompiler that hands back every
program's own source, and it has to pass everywhere.

## The Roblox environment

Every program runs inside a deterministic stand-in for Roblox ([src/roblox.luau](src/roblox.luau)),
so real Roblox code runs the way it would in a game:

- `game` and its services, with Instances that have properties, events, attributes and tags, and
  that error the way Roblox does on a bad member or a bad value;
- `task`, `wait` and signals on a virtual clock that moves in 1/60 s frames;
- Vector3 (Luau's own vector type, with `Vector3.new` compiled as the vector constructor, as on
  Roblox), CFrame, Color3, UDim2 and Enum;
- the smaller value types: BrickColor, NumberSequence, ColorSequence, Rect, Region3, Ray, DateTime,
  Font, PhysicalProperties;
- TweenService, DataStoreService (in memory, with a request that fails now and then), HttpService's
  JSON and CollectionService.

The world tells the same story every run: Player1 is there from the start, Player2 joins at 1 s and
leaves at 3 s, E is pressed at 1.5 s and the mouse clicked at 2 s. The main chunk runs as a thread,
so it can yield, and the scheduler then runs whatever it left behind for up to two virtual minutes,
then `BindToClose`. What changed in the game tree and the data stores is part of what has to match.
It isn't Roblox, but where the two were compared it does what Studio does: of 167 probes of values,
errors and events, 166 give the same text (the other asks whether this is Studio). And the original
and the decompile always run in the same one.

A program is a Script on the server, where `Players.LocalPlayer` is nil. One with
`--!rosetta-client` near its top is a LocalScript, and Player1's.

Programs run with Luau's fast paths on, as on Roblox: a builtin called as a FASTCALL runs without
calling whatever its global holds, and imports are looked up once, when the chunk loads. A program
that calls `getfenv` or `setfenv` turns them off for itself, as it would on Roblox, and the
environment that watches globals (`+e2`, below) turns them off too. Roblox's types are userdata
that name their type in `__type`, so Luau's own `typeof` says `Instance` or `Vector3` even when it
runs as a FASTCALL.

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
  a 70 KB string and a 100-operand concatenation.
- **libraries/**: real open-source libraries (middleclass, inspect, json.lua, lume, tween.lua,
  LibDeflate, bump.lua, binaryheap.lua, semver.lua, md5.lua, Lua Fun) and Luau written for Roblox
  (evaera's Promise, t, and RbxUtil's TableUtil, Option and Signal). Only the library is
  decompiled, then its own test suite runs against the output.
  See [libraries/README.md](libraries/README.md).
- **gauntlet**: 38 generated programs from far past the bench's own seeds that some decompiler got
  wrong. 26 are rosetta-7's, and 12 come from a search where nine decompilers were given the same
  900 programs. `GAUNTLET` in [src/bench.rs](src/bench.rs) says who got which wrong.
- **generated**: random programs built from a seed, the 30 with the most bytecode features out of
  1,000. Half of them (`nasty<seed>`, odd seeds) come from a meaner grammar: longer, nested deeper,
  more templates, `...` and multi-value calls spread into argument lists, values rotated through
  multiple assignment, and closures that change their upvalues from inside loops.
- **mutants**: the cases mutated over and over, keeping only the ones whose bytecode shows
  something new, and of 1,000 of those the 30 with the most features, each from another case.
- **private**: programs nobody outside sees (see [Hidden tests](#hidden-tests)).

A case with a `--!rosetta-input 1 7 1234` line near the top takes input: it runs once per number,
each given to the main chunk as its `...`, and every run has to match. A case split by
`--- module: <name>` lines is a module graph: each module is compiled, decompiled and recompiled on
its own, and `require` (as Roblox's: once, one value, a cycle errors) loads them, the originals for
what the program has to do and the recompiled ones for what it did. Unlike Roblox, where every
script has globals of its own, a graph's modules share one set, so a `getfenv` in one module turns
the fast paths off in all of them.

## Running it

A decompiler is a command: `name=command`, where `{}` is a raw bytecode file and the source comes
out on stdout. Web APIs get a small script in [adapters/](adapters), and so does luauDec, which is a
library: `adapters/luaudec/build.sh` builds it at a pinned commit.

```sh
cargo build --release
./target/release/rosetta bench --decompiler "mine=/path/to/decompiler {}" --version mine=1.0
./target/release/rosetta bench --tier hostile --decompiler "mine=/path/to/decompiler {}" --version mine=1.0
```

| tier | what it asks | programs | round trips |
| --- | --- | --- | --- |
| correct | does the output do what the original did, whatever compiled it? | 196 | 1,176 |
| hostile | is it still right when the bytecode is rewritten, or lies? | 196 | 1,568 |
| recovery | does it read like the original, and are the types back? | 196 | 980 |
| malformed | does it survive broken bytecode? | the 76 cases | 456 |

Until rosetta-7 there were twelve tiers and 37,000 round trips. The big ones had ranked decompilers
the way the small ones did (a rank correlation of 0.96 between quick and full, 0.99 between
hard-quick and hard-full), and several profiles told nobody apart, so those are gone. The
obfuscated tiers are too: they took more than a third of a full run's hours.

`bench` writes `<name>-<tier>.json` with every program's verdict at every profile. `--options
name=...` records the settings a decompiler ran with, which the result page shows. `--gallery` also
writes `<name>-<tier>.gallery.json`, with the source, output and where they differ for every
failure, which the website shows in a failed test's "see why" panel.

A whole tier can take a while, most of all through a web API with a rate limit:

- `bench --quick` runs about 150 of a tier's round trips, always the same ones, for trying out a
  change. It prints the ranking it points to and how far off that can be. It's no official result.
- `bench --resume` goes on with a run that was stopped, if neither the command nor the suite changed
  since. It can't tell when a web API's own decompiler did.
- `retry <result> --decompiler name=command` reruns only what a result says didn't pass.

The programs a run picks are kept in `~/.cache/rosetta` (or `ROSETTA_CACHE`), and so is what a
stopped run got so far, private programs included.

Other commands: `check` (cases only), `fuzz`, `mutate`, `gen`, `compile`, `transform-check`,
`spoof-check`, `perfect-check`, `library-check`, `gallery`, plus `--reduce` to shrink a failing
program and `--baseline` for CI. `rosetta help` lists them all.

The suite is pinned as `rosetta-8` (Luau 0.748): which programs run and how is hashed, so two
results with the same hash ran the same programs. From 0.748 the compiler gives most calls a
feedback slot (`CALLFB`), as Roblox's own does, so a decompiler has to read it.

### Correct

| profile | what's special |
| --- | --- |
| `O0g1+e2`, `O1g2+e2`, `O2g1+e2` | every global and library field the program reads or writes is logged, in order |
| `O2g2` | as Roblox runs a script: fast paths on, imports looked up once |
| `O2g1+k590`, `O1g2+k663` | compiled by Luau 590 and 663 (bytecode v3 and v6) |

Printing the same thing isn't all a program does. Under `+e2` it runs in an environment that logs
what it touches (`[env] get print`), and the output has to touch the same globals in the same
order: a decompiler that hoists a global read, drops one it thinks is unused, or adds a
`math.sqrt` that wasn't there fails. Since Luau's compiler folds builtins it knows (`type("x")`)
only when nothing could have changed them, these profiles compile with every builtin turned off, so
what's folded doesn't depend on the source's shape. Watching turns the VM's fast paths off, and with
them the difference between an import and an index, so the other profiles don't.

Scripts in old dumps came from old compilers. The `+k` profiles compile with older Luau releases,
built from [luau0-src](https://crates.io/crates/luau0-src) by
[compilers/build.sh](compilers/build.sh). What comes back is recompiled with today's compiler,
since the old bytecode runs on today's VM all the same. A program that uses syntax a release
doesn't have is unusable there. Luau 590 has no `//`, so programs get a `%` in its place, which
makes them other programs but no less useful ones.

### Hostile

Roblox bytecode always comes from Roblox's compiler, so a decompiler can lean on its patterns.
Five profiles rewrite the bytecode so it does exactly the same thing but looks different
([src/transform.rs](src/transform.rs)), and every rewrite is checked to print exactly what
the original did. They measure real control-flow and data-flow analysis.

| level | what changes |
| --- | --- |
| x1 | shifted registers, no-ops, jumps to the next instruction, unreachable junk |
| x2 | + shuffled registers, equivalent instruction swaps, shuffled basic blocks, no local debug info |
| x3 | + opaque always-taken branches guarding junk, shuffled functions, no upvalue names |
| x4 | + debug info that lies: every register named over ranges that mean nothing, with keywords, non-identifiers, the program's own globals and decompiler-style names like `v1`, often two live registers under one name; fake parameter, upvalue and function names; scrambled line info |
| x5 | + control flow no compiler writes: short blocks copied in wherever something jumps to them (loops rotated so the test runs in two places, if/else branches that never meet again), returns merged into shared exits, method calls without `NAMECALL`, comparisons with constants through a scratch register |
| x6 | + loops with two ways in: a loop's head copied before it, with a branch that jumps past it into the body (irreducible control flow, which no structured source has) |
| x7 | + values written on one path only: an instruction split into a copy that writes a scratch register and a test that picks it up later, so a register holds a value only when an earlier branch went one way |

Each profile runs at one level: `O0g0+x1`, `O1g0+x2`, `O2g1+x4`, `O1g2+x6`, `O2g2+x7`. Two of them
are stripped (debug level 0: no function names, no locals, no line info), the way some dumps are.
A decompiler that trusts debug info has to check it against the code first, and one that recognizes
the compiler's shapes instead of following the control flow has nothing to recognize from x5 up.

The other three profiles lie. Luau's bytecode says some things twice. A fast call names its builtin
and is followed by the plain call it falls back to. `GETIMPORT` carries its path both in a constant
and in its AUX word. A `pairs` or `ipairs` loop says which it is in its `FORGPREP` and again in its
`FORGLOOP`. The compiler always says the same thing both times, so a decompiler can read either. A
spoof ([src/spoof.rs](src/spoof.rs)) makes them disagree, so only the one the VM goes by decides
what happens.

Unlike a rewrite, a spoof changes what a program does on purpose. Programs run in a safe
environment, as Roblox runs scripts: builtins take their fast paths, and imports resolve when the
chunk loads. What the spoofed bytecode does there is what the decompile has to do. Every rewrite is
valid bytecode that Luau's VM runs as it is. `spoof-check` checks that each one is deterministic,
and that what it does comes from the program and not from what Rosetta itself leaves on the stack
or the heap.

| level | what lies |
| --- | --- |
| s1 | the builtin isn't the call: at a fast call, the function the fallback `CALL` loads is swapped for another (`math.floor` for `math.ceil`, `bit32.band` for `bit32.bor`, `type` for `typeof`). The fast path runs the builtin the `FASTCALL` names, and the `CALL` only runs when that builtin turns its arguments down |
| s2 | + the arguments aren't the call's: `FASTCALL2` and `FASTCALL3` read their arguments from registers of their own, so those are swapped |
| s3 | + the skip lies: a fast call's skip lands on a later `CALL` instead of its own, so when the builtin takes the fast path everything up to that call is skipped, and the builtin's results land where that call's would have. A register that would be read later without a value gets one just before the fast call |
| s4 | + every hint lies: `GETIMPORT`'s AUX path and its constant name different functions; `FORGPREP_NEXT` and `FORGPREP_INEXT` trade places and the loop's ipairs bit flips (the bit decides how the VM walks the table, the opcode doesn't); captures by reference become captures by value; `NEWCLOSURE` and `DUPCLOSURE` trade places (`DUPCLOSURE` hands back the same closure while its upvalues are the same); `NEWTABLE`'s size hints change, which decides what `#` says of a table with holes and the order `pairs` walks it in |

The profiles are `O1g1+s1`, `O2g2+s3` and `O2g1+s4`. About 40% of spoofs change what a
program prints.

### Recovery

| profile | what a pass needs besides doing the same thing |
| --- | --- |
| `O2g1+r1`, `O2g2+r1` | source that reads like the original |
| `O2g1+x3+r1` | the same, from bytecode full of junk and branches that always go one way |
| `O1g1+t1+y1`, `O2g2+t1+y1` | the functions' parameter and upvalue types |

To read like the original (`+r1`), the output can have no more than 1.5 times its tokens, no
endless loops it didn't have, nesting no more than two deeper, and half its token shape in order.
It has to be built the same way too: an `elseif` written as one and not as an `if` inside an
`else`, and nine in ten of the original's numeric loops, `for ... in` loops, method calls and
functions still being that. At debug level 2 it also needs nine in ten of the local names. Each of
those is something a reader would have to undo by hand.

What the original had is read from its bytecode, over the code that can run. The compiler folds
locals away and leaves functions in the chunk that nothing ever creates, and nobody can be asked
for those. Up to rosetta-7 they were, so its readable and typed scores came out lower than they
should have. At x3 the junk never runs, so leaving it in is correct, and unreadable.

The typed profiles (`+t1+y1`) compile with type information for every function, and nine in ten of
the functions with any type have to come back with the same parameter and upvalue types. Only
programs with types run there.

Output that does the right thing and falls short here is "not recovered", which costs a pass and
nothing more. Output that does the wrong thing is wrong, as everywhere.

### Malformed

A decompiler that reads bytecode from the internet gets broken bytecode sooner or later. This tier
breaks the cases' on purpose ([src/malformed.rs](src/malformed.rs)), one way per profile: `b1` cut
short, `b2` bits flipped, `b3` opcodes that don't exist, `b4` operands out of range, `b5` jumps out
of the function or into an AUX word, `b6` tables pointing nowhere. Nothing right can come back, so
nothing is compared: a decompiler passes when it ends on its own, refusing or giving output, and
fails when it crashes or runs past 30 seconds. It has to decompile the program as it was before it
was broken, too, or refusing everything would pass.

### Hidden tests

Every program a public suite runs can be looked at, and a decompiler can be tuned to them. So a
run with a secret seed adds a private section to every tier but malformed: 40 generated programs
and as many mutants from that seed, and the cases that take input, run on inputs from it. They count
toward the ranking.

The secret is 64 hex digits in `~/.config/rosetta/private-seed-rosetta-8` (or the file
`ROSETTA_PRIVATE_SEED` names) and never goes in the repo. Its SHA-256 is in every result as the
private section's `key`, and for official results it's

```
05037513650a05fa6135f3639435a1d3a739004b54865c9eb0aba934399e86ec
```

When rosetta-8 retires the seed is published here, and `printf %s "$seed" | sha256sum` shows
it was the same one from the start. Without a seed there's no private section, and the ranking is
over the public programs alone. Nothing private goes into the public score, the suite's hash or the
gallery. A decompiler that does well in public and badly in private has been fitted to the public
programs.

### Recompile fidelity

`rosetta fidelity <dir> --decompiler ...` scores a decompiler on real scripts, Roblox-encoded
bytecode as an executor dumps it (any version from 3 to 14). Nothing can run, so it's a score
and not a tier: each script is decompiled and recompiled at O2, and the recompiled chunk's
functions, string constants and opcode mix are set beside the original's. Run `--decompiler
empty=true` next to it for the floor: about half of a game's scripts are a lone main function.

## Results

Every official run, with per-test verdicts, failures and notes on anything that got in the way
(timeouts, runs held back for a rerun), is on [rosetta.wtf](https://rosetta.wtf/leaderboard).
Rosetta started inside sunberry and shares its author, so be suspicious: everything needed to
rerun those numbers is here, and cases that break sunberry are as welcome as any other.

## Website

[site/](site) is the static GitHub Pages site: the leaderboard (every tier at once, then one at a
time, placed by ranking), a page of decompilers, and the result viewer. The viewer marks a file
**verified** (an official result, by SHA-256 or signature), **spoofed** (its numbers contradict
themselves) or **unverified**. To publish an official result, copy it into `site/results/` and run
`site/build-index.sh`. Older suites' results live in `site/results/<suite>/`. The deploy gzips the
failure galleries, which are most of the site's size.

## License

MIT, see [LICENSE](LICENSE).

The logos in [site/assets/logos/](site/assets/logos) (decompilers, AI companies, key providers)
belong to their owners. They're there only to name what the decompiler pages talk about, and
aren't covered by Rosetta's MIT license.
