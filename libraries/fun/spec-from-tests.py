# Converts luafun's tests/*.lua (code, then its expected output in a --[[test ... --test]] block)
# into one busted spec: each block is a test comparing what the code printed with upstream's text
import re, sys, os
files = ["basic", "generators", "slicing", "indexing", "filtering", "reducing", "transformations", "compositions", "operators", "stateful"]
out = ['''-- luafun's tests/*.lua, as tests/runtest runs them: each piece of code before a --[[test block
-- runs on its own and has to print exactly what the block says, with numbers printed as runtest
-- prints them and an error as "error: " and its message. Generated from upstream's files: the
-- code and the expected text are theirs
require("fun")()

local busted_fun_out = {}
local function print(...)
  local parts = {}
  local n = select("#", ...)
  for i = 1, n do
    local x = select(i, ...)
    if type(x) == "number" then
      if math.floor(x) == math.ceil(x) then
        x = string.match(tostring(x), "^-?%d+")
      else
        x = string.format("%.14g", x)
      end
    end
    parts[i] = tostring(x)
  end
  table.insert(busted_fun_out, table.concat(parts, " "))
end

local function dump(gen, init, state) each(print, gen, init, state) end

local function dump_state(gen, init, state)
  for s in gen, init, state do
    print(s)
  end
end

local function busted_fun_check(expected, body)
  busted_fun_out = {}
  local ok, err = pcall(body)
  if not ok then
    table.insert(busted_fun_out, "error: " .. tostring(string.match(tostring(err), ".-:%d+:%s*(.*)") or err))
  end
  assert.equal(expected, table.concat(busted_fun_out, "\\n"))
end
''']
src = sys.argv[1]
count = 0
for f in files:
    text = open(os.path.join(src, f + ".lua")).read()
    out.append(f'\ndescribe("{f}.lua", function()')
    pos = 0
    for m in re.finditer(r'(.*?)\s*--\[\[test\n(.*?)--test\]\]', text, re.S):
        code, expected = m.group(1), m.group(2)
        code = code.strip("\n")
        if not code.strip():
            continue
        # named by the line of its first statement (past comments and blank lines)
        first = text.count("\n", 0, m.start(1)) + 1
        in_long = False
        for l in m.group(1).split("\n"):
            t = l.strip()
            if in_long:
                in_long = "]]" not in t
            elif t.startswith("--[["):
                in_long = "]]" not in t
            elif t and not t.startswith("--"):
                break
            first += 1
        exp = expected[:-1] if expected.endswith("\n") else expected
        eq = "=" * 1
        while f"]{eq}]" in exp or f"]{eq}]" in code:
            eq += "="
        count += 1
        out.append(f'  it("line {first}", function()\n    busted_fun_check([{eq}[\n{exp}]{eq}], function()\n{code}\n    end)\n  end)')
    out.append("end)")
sys.stdout.write("\n".join(out) + "\n")
sys.stderr.write(f"{count} tests\n")
