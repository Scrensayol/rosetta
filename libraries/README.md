# Libraries

Each directory is one library case: `<name>.luau` is the library exactly as upstream ships it,
`spec.luau` is its upstream test suite (LibDeflate's is Rosetta's own, see below) and `LICENSE`
is its license. Rosetta compiles and
decompiles only the library. The spec runs after it in the same VM, behind the busted shim in
`src/busted.luau`, and reaches the library through `require("<name>")`. Each test prints one
line, so the comparison names the test that broke.

`rosetta library-check` vets a library: its spec has to pass in full against the compiler's own
bytecode, the same way at every profile. A spec that depends on garbage collection timing or
heap addresses can't be compared across decompilers, so those tests are left out.

| library | upstream | commit | license | tests |
|---|---|---|---|---|
| inspect.lua 3.1.0 | [kikito/inspect.lua](https://github.com/kikito/inspect.lua) | a8ca312 | MIT | 48 |
| json.lua 0.1.2 | [rxi/json.lua](https://github.com/rxi/json.lua) | dbf4b2d | MIT | 14 |
| LibDeflate 1.0.2 | [SafeteeWoW/LibDeflate](https://github.com/SafeteeWoW/LibDeflate) | afc3b78 | zlib | 159 (Rosetta's own) |
| lume 2.3.0 | [rxi/lume](https://github.com/rxi/lume) | 98847e7 | MIT | 257 assertions |
| middleclass 4.1.1 | [kikito/middleclass](https://github.com/kikito/middleclass) | 359f0e2 | MIT | 118 |
| tween.lua 2.1.1 | [kikito/tween.lua](https://github.com/kikito/tween.lua) | 9cdcd39 | BSD-3-Clause | 51 |
| bump.lua 3.1.7 | [kikito/bump.lua](https://github.com/kikito/bump.lua) | 95d9e40 | MIT | 60 |
| binaryheap.lua 0.4 | [Tieske/binaryheap.lua](https://github.com/Tieske/binaryheap.lua) | 5527c54 | MIT | 60 |
| semver.lua 1.2.1 | [kikito/semver.lua](https://github.com/kikito/semver.lua) | a4b708b | MIT | 53 |
| md5.lua 1.1.0 | [kikito/md5.lua](https://github.com/kikito/md5.lua) | 4b5ce0c | MIT | 2 (14 assertions) |
| Lua Fun | [luafun/luafun](https://github.com/luafun/luafun) | 057ede7 | MIT | 250 |
| Promise 4.0.0 | [evaera/roblox-lua-promise](https://github.com/evaera/roblox-lua-promise) | 031d429 | MIT | 104 (TestEZ) |
| t 3.1.1 | [osyrisrblx/t](https://github.com/osyrisrblx/t) | 1dbfccc | MIT | 36 (TestEZ) |
| TableUtil 1.2.1 | [Sleitnick/RbxUtil](https://github.com/Sleitnick/RbxUtil) table-util | 5437776 | MIT | 40 |
| Option 1.0.5 | [Sleitnick/RbxUtil](https://github.com/Sleitnick/RbxUtil) option | 5437776 | MIT | 46 |
| Signal 2.0.3 | [Sleitnick/RbxUtil](https://github.com/Sleitnick/RbxUtil) signal | 5437776 | MIT | 12 |

The last five are Luau written for Roblox (types, `continue`, compound assignment, string
interpolation, `task`, signals) and run in Rosetta's Roblox environment: Promise's spec waits on
`task.wait` and Heartbeat, which the environment's scheduler drives.

Library cases get a bigger step budget than generated programs (40 million interrupts, not 2
million), since LibDeflate compressing a few kilobytes at every level does real work.

## What was ported

The libraries themselves are untouched. In the specs:

- **middleclass**: the spec files are joined into one, each in a `do ... end` block.
  `debug.getmetatable(v)` (not in Luau) became `v.class.__instanceDict`, which is the same
  table. The Lua 5.2 and 5.3 metamethod specs are replaced by a Luau one: `__len` stays,
  `__idiv` and `__iter` stand in for `__pairs`, `__ipairs`, `__gc` and the bitwise operators,
  which Luau doesn't have.
- **json.lua**: upstream's `test/test.lua` with its own runner. Only `loadfile("../json.lua")()`
  became `require("json")`.
- **lume**: `test/test.lua` and its runner `test/util/tester.lua`. The runner prints each result
  by its line in the test chunk instead of reading the source line through `io`, and finds that
  line with `debug.info` instead of `debug.getinfo`; colors are gone. The `lume.trace` test
  (needs `debug.getinfo`) and the `lume.hotswap` test (needs `package`) are left out.
- **tween.lua**: the userdata subject comes from `newproxy()` instead of `io.input()`.
- **LibDeflate**: upstream's tests need `io`, files on disk and luaunit, so `spec.luau` is
  Rosetta's own. Eight fixed inputs (built in the spec, no `math.random`) go through every level,
  every strategy, zlib, a preset dictionary and every encoding, and each compressed result is
  printed with its length and Adler-32. A decompile that still round-trips but compresses
  differently shows up that way. Truncated and corrupted streams and bad arguments are checked
  too.
- **bump.lua** and **binaryheap.lua**: the spec files are joined into one, each in a
  `do ... end` block. bump's one `spy.on` test uses the shim's small spy.
- **semver.lua**: `spec/custom_assertions.lua` registers `less` and `greater` through luassert
  and say; the spec defines them (and their `not_` forms) as plain assertions instead.
- **md5.lua**: the spec as upstream ships it. A library's `require` gives it Luau's own `bit32`
  (as Lua 5.2's would), so md5.lua takes its `bit32` path: its pure Lua bit operations take over a
  second for the spec, too close to the 5 second wall-clock limit to grade fairly.
- **Lua Fun**: upstream's `tests/*.lua` are code followed by the output it must print, which
  `tests/runtest` checks. `spec-from-tests.py` turns each piece into a test the same way: the code
  runs on its own, prints numbers the way runtest does, and has to print exactly upstream's text
  (an error as `error: ` and its message). The code and the expected text are upstream's.
- **Promise** and **t**: TestEZ suites. Their `return function() ... end` becomes a function the spec
  calls, `require(script.Parent)` becomes `require("promise")` / `require("t")`, and the shim has
  TestEZ's `expect(...).to.equal(...)` chains, `beforeEach`, `afterEach` and `itSKIP`. Promise's
  three tests that look for upstream's file and function names in an error's stack trace are
  skipped: a decompile can't keep those names, and Rosetta's chunks aren't named like upstream's.
- **TableUtil**, **Option**, **Signal**: RbxUtil runs its tests with its own `ci/Test.luau`, which
  each spec inlines as upstream has it up to the runner, except that every test prints one line.
  Then the module's `init.test.luau`, without the two lines that find the runner in
  ServerScriptService, and with `require(script.Parent)` naming the library.
- **inspect.lua**: `spec/unindent.lua` is inlined. "does not allow collecting weak tables while
  they are being inspected" is left out: it needs `collectgarbage('stop')`, which Luau doesn't
  have, and without it the result depends on when the collector runs. "allows changing the global
  tostring" calls the replaced global as `_G.tostring(...)`: programs run with Luau's fast paths
  on, as on Roblox, where a plain `tostring(...)` runs the builtin whatever the global holds.
