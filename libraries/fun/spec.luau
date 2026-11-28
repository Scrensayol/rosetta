-- luafun's tests/*.lua, as tests/runtest runs them: each piece of code before a --[[test block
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
  assert.equal(expected, table.concat(busted_fun_out, "\n"))
end


describe("basic.lua", function()
  it("line 10", function()
    busted_fun_check([=[
1
2
3]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- iter
--------------------------------------------------------------------------------

--
-- Arrays
--

for _it, a in iter({1, 2, 3}) do print(a) end
    end)
  end)
  it("line 17", function()
    busted_fun_check([=[
1
2
3]=], function()
for _it, a in iter(iter(iter({1, 2, 3}))) do print(a) end
    end)
  end)
  it("line 24", function()
    busted_fun_check([=[
1
2
3]=], function()
for _it, a in wrap(wrap(iter({1, 2, 3}))) do print(a) end
    end)
  end)
  it("line 31", function()
    busted_fun_check([=[
1
2
3]=], function()
for _it, a in wrap(wrap(ipairs({1, 2, 3}))) do print(a) end
    end)
  end)
  it("line 38", function()
    busted_fun_check([=[
]=], function()
for _it, a in iter({}) do print(a) end
    end)
  end)
  it("line 42", function()
    busted_fun_check([=[
]=], function()
for _it, a in iter(iter(iter({}))) do print(a) end
    end)
  end)
  it("line 46", function()
    busted_fun_check([=[
]=], function()
for _it, a in wrap(wrap(iter({}))) do print(a) end
    end)
  end)
  it("line 50", function()
    busted_fun_check([=[
]=], function()
for _it, a in wrap(wrap(ipairs({}))) do print(a) end
    end)
  end)
  it("line 55", function()
    busted_fun_check([=[
true true true]=], function()
-- Check that ``iter`` for arrays is equivalent to ``ipairs``
local t = {1, 2, 3}
gen1, param1, state1 = iter(t):unwrap()
gen2, param2, state2 = ipairs(t)
print(gen1 == gen2, param1 == param2, state1 == state2)
    end)
  end)
  it("line 64", function()
    busted_fun_check([=[
true true true]=], function()
-- Test that ``wrap`` do nothing for wrapped iterators
gen1, param1, state1 = iter({1, 2, 3})
gen2, param2, state2 = wrap(gen1, param1, state1):unwrap()
print(gen1 == gen2, param1 == param2, state1 == state2)
    end)
  end)
  it("line 75", function()
    busted_fun_check([=[
a
b
c]=], function()
--
-- Maps
--

local t = {}
for _it, k, _v in iter({ a = 1, b = 2, c = 3}) do t[#t + 1] = k end
table.sort(t)
for _it, v in iter(t) do print(v) end
    end)
  end)
  it("line 85", function()
    busted_fun_check([=[
a
b
c]=], function()
local t = {}
for _it, k, _v in iter(iter(iter({ a = 1, b = 2, c = 3}))) do t[#t + 1] = k end
table.sort(t)
for _it, v in iter(t) do print(v) end
    end)
  end)
  it("line 95", function()
    busted_fun_check([=[
]=], function()
for _it, k, v in iter({}) do print(k, v) end
    end)
  end)
  it("line 99", function()
    busted_fun_check([=[
]=], function()
for _it, k, v in iter(iter(iter({}))) do print(k, v) end
    end)
  end)
  it("line 107", function()
    busted_fun_check([=[
a
b
c
d
e]=], function()
--
-- String
--

for _it, a in iter("abcde") do print(a) end
    end)
  end)
  it("line 116", function()
    busted_fun_check([=[
a
b
c
d
e]=], function()
for _it, a in iter(iter(iter("abcde"))) do print(a) end
    end)
  end)
  it("line 125", function()
    busted_fun_check([=[
]=], function()
for _it, a in iter("") do print(a) end
    end)
  end)
  it("line 129", function()
    busted_fun_check([=[
]=], function()
for _it, a in iter(iter(iter(""))) do print(a) end
    end)
  end)
  it("line 137", function()
    busted_fun_check([=[
1
2
3
4
5
6
7
8
9
10]=], function()
--
-- Custom generators
--

local function mypairs_gen(max, state)
    if (state >= max) then
            return nil
        end
        return state + 1, state + 1
end

local function mypairs(max)
    return mypairs_gen, max, 0
end

for _it, a in iter(mypairs(10)) do print(a) end
    end)
  end)
  it("line 166", function()
    busted_fun_check([=[
error: object 1 of type "number" is not iterable]=], function()
--
-- Invalid values
--

for _it, a in iter(1) do print(a) end
    end)
  end)
  it("line 171", function()
    busted_fun_check([=[
error: object 1 of type "number" is not iterable]=], function()
for _it, a in iter(1, 2, 3, 4, 5, 6, 7) do print(a) end
    end)
  end)
  it("line 180", function()
    busted_fun_check([=[
1
2
3]=], function()
--------------------------------------------------------------------------------
-- each
--------------------------------------------------------------------------------

each(print, {1, 2, 3})
    end)
  end)
  it("line 187", function()
    busted_fun_check([=[
1
2
3]=], function()
each(print, iter({1, 2, 3}))
    end)
  end)
  it("line 194", function()
    busted_fun_check([=[
]=], function()
each(print, {})
    end)
  end)
  it("line 199", function()
    busted_fun_check([=[
]=], function()
each(print, iter({}))
    end)
  end)
  it("line 203", function()
    busted_fun_check([=[
a
b
c
1
2
3]=], function()
local keys, vals = {}, {}
each(function(k, v)
    keys[#keys + 1] = k
    vals[#vals + 1] = v
end, { a = 1, b = 2, c = 3})
table.sort(keys)
table.sort(vals)
each(print, keys)
each(print, vals)
    end)
  end)
  it("line 221", function()
    busted_fun_check([=[
a
b
c]=], function()
each(print, "abc")
    end)
  end)
  it("line 228", function()
    busted_fun_check([=[
a
b
c]=], function()
each(print, iter("abc"))
    end)
  end)
  it("line 235", function()
    busted_fun_check([=[
true]=], function()
print(for_each == each) -- an alias
    end)
  end)
  it("line 240", function()
    busted_fun_check([=[
true]=], function()
print(foreach == each) -- an alias
    end)
  end)
  it("line 249", function()
    busted_fun_check([=[
table 5
1
2
3
4
5]=], function()
--------------------------------------------------------------------------------
-- totable
--------------------------------------------------------------------------------

local tab = totable(range(5))
print(type(tab), #tab)
each(print, tab)
    end)
  end)
  it("line 261", function()
    busted_fun_check([=[
table 0]=], function()
local tab = totable(range(0))
print(type(tab), #tab)
    end)
  end)
  it("line 267", function()
    busted_fun_check([=[
table 6
a
b
c
d
e
f]=], function()
local tab = totable("abcdef")
print(type(tab), #tab)
each(print, tab)
    end)
  end)
  it("line 280", function()
    busted_fun_check([=[
table 3
a
b c
d e f]=], function()
local unpack = rawget(table, "unpack") or unpack
local tab = totable({ 'a', {'b', 'c'}, {'d', 'e', 'f'}})
print(type(tab), #tab)
each(print, tab[1])
each(print, map(unpack, drop(1, tab)))
    end)
  end)
  it("line 296", function()
    busted_fun_check([=[
table 6
a
b
c
d
e
f]=], function()
--------------------------------------------------------------------------------
-- tomap
--------------------------------------------------------------------------------

local tab = tomap(zip(range(1, 7), 'abcdef'))
print(type(tab), #tab)
each(print, iter(tab))
    end)
  end)
  it("line 309", function()
    busted_fun_check([=[
table 0
1 a
2 b
3 c]=], function()
local tab = tomap({a = 1, b = 2, c = 3})
print(type(tab), #tab)
local t = {}
for _it, k, v in iter(tab) do t[v] = k end
table.sort(t)
for k, v in ipairs(t) do print(k, v) end
    end)
  end)
  it("line 322", function()
    busted_fun_check([=[
table 6
a
b
c
d
e
f]=], function()
local tab = tomap(enumerate("abcdef"))
print(type(tab), #tab)
each(print, tab)
    end)
  end)
end)

describe("generators.lua", function()
  it("line 6", function()
    busted_fun_check([=[
--]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- range
--------------------------------------------------------------------------------

dump(range(0))
print('--')
for i=1,0 do print(i) end
    end)
  end)
  it("line 13", function()
    busted_fun_check([=[
0
--
0]=], function()
dump(range(0, 0))
print('--')
for i=0,0 do print(i) end
    end)
  end)
  it("line 22", function()
    busted_fun_check([=[
1
2
3
4
5
--
1
2
3
4
5]=], function()
dump(range(5))
print('--')
for i=1,5 do print(i) end
    end)
  end)
  it("line 39", function()
    busted_fun_check([=[
0
1
2
3
4
5
--
0
1
2
3
4
5]=], function()
dump(range(0, 5))
print('--')
for i=0,5 do print(i) end
    end)
  end)
  it("line 58", function()
    busted_fun_check([=[
0
1
2
3
4
5
--
0
1
2
3
4
5]=], function()
dump(range(0, 5, 1))
print('--')
for i=0,5,1 do print(i) end
    end)
  end)
  it("line 77", function()
    busted_fun_check([=[
0
2
4
6
8
10
--
0
2
4
6
8
10]=], function()
dump(range(0, 10, 2))
print('--')
for i=0,10,2 do print(i) end
    end)
  end)
  it("line 96", function()
    busted_fun_check([=[
-1
-2
-3
-4
-5
--
-1
-2
-3
-4
-5]=], function()
dump(range(-5))
print('--')
for i=-1,-5,-1 do print(i) end
    end)
  end)
  it("line 113", function()
    busted_fun_check([=[
--]=], function()
dump(range(0, -5, 1))
print('--')
for i=0,-5,1 do print(i) end
    end)
  end)
  it("line 120", function()
    busted_fun_check([=[
0
-1
-2
-3
-4
-5
--
0
-1
-2
-3
-4
-5]=], function()
dump(range(0, -5, -1))
print('--')
for i=0,-5,-1 do print(i) end
    end)
  end)
  it("line 139", function()
    busted_fun_check([=[
0
-2
-4
-6
-8
-10
--
0
-2
-4
-6
-8
-10]=], function()
dump(range(0, -10, -2))
print('--')
for i=0,-10,-2 do print(i) end
    end)
  end)
  it("line 158", function()
    busted_fun_check([=[
1.2
1.3
1.4
1.5]=], function()
dump(range(1.2, 1.6, 0.1))
    end)
  end)
  it("line 167", function()
    busted_fun_check([=[
error: step must not be zero]=], function()
-- Invalid step
dump(range(0, 5, 0))
    end)
  end)
  it("line 176", function()
    busted_fun_check([=[
48
48
48
48
48]=], function()
--------------------------------------------------------------------------------
-- duplicate
--------------------------------------------------------------------------------

dump(take(5, duplicate(48)))
    end)
  end)
  it("line 185", function()
    busted_fun_check([=[
1 2 3 4 5
1 2 3 4 5
1 2 3 4 5
1 2 3 4 5
1 2 3 4 5]=], function()
dump(take(5, duplicate(1,2,3,4,5)))
    end)
  end)
  it("line 194", function()
    busted_fun_check([=[
true]=], function()
print(xrepeat == duplicate) -- an alias
    end)
  end)
  it("line 199", function()
    busted_fun_check([=[
true]=], function()
print(replicate == duplicate) -- an alias
    end)
  end)
  it("line 208", function()
    busted_fun_check([=[
0
2
4
6
8]=], function()
--------------------------------------------------------------------------------
-- tabulate
--------------------------------------------------------------------------------

dump(take(5, tabulate(function(x) return 2 * x end)))
    end)
  end)
  it("line 221", function()
    busted_fun_check([=[
0
0
0
0
0]=], function()
--------------------------------------------------------------------------------
-- zeros
--------------------------------------------------------------------------------

dump(take(5, zeros()))
    end)
  end)
  it("line 234", function()
    busted_fun_check([=[
1
1
1
1
1]=], function()
--------------------------------------------------------------------------------
-- ones
--------------------------------------------------------------------------------

dump(take(5, ones()))
    end)
  end)
  it("line 247", function()
    busted_fun_check([=[
true]=], function()
--------------------------------------------------------------------------------
-- rands
--------------------------------------------------------------------------------

print(all(function(x) return x >= 0 and x < 1 end, take(5, rands())))
    end)
  end)
  it("line 252", function()
    busted_fun_check([=[
error: empty interval]=], function()
dump(take(5, rands(0)))
    end)
  end)
  it("line 257", function()
    busted_fun_check([=[
true]=], function()
print(all(function(x) return math.floor(x) == x end, take(5, rands(10))))
    end)
  end)
  it("line 262", function()
    busted_fun_check([=[
true]=], function()
print(all(function(x) return math.floor(x) == x end, take(5, rands(1024))))
    end)
  end)
  it("line 267", function()
    busted_fun_check([=[
0
0
0
0
0]=], function()
dump(take(5, rands(0, 1)))
    end)
  end)
  it("line 276", function()
    busted_fun_check([=[
5
5
5
5
5]=], function()
dump(take(5, rands(5, 6)))
    end)
  end)
  it("line 285", function()
    busted_fun_check([=[
true]=], function()
print(all(function(x) return x >= 10 and x < 20 end, take(20, rands(10, 20))))
    end)
  end)
end)

describe("slicing.lua", function()
  it("line 6", function()
    busted_fun_check([=[
2]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- nth
--------------------------------------------------------------------------------

print(nth(2, range(5)))
    end)
  end)
  it("line 11", function()
    busted_fun_check([=[
nil]=], function()
print(nth(10, range(5)))
    end)
  end)
  it("line 16", function()
    busted_fun_check([=[
nil]=], function()
print(nth(2, range(0)))
    end)
  end)
  it("line 21", function()
    busted_fun_check([=[
b]=], function()
print(nth(2, {"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 26", function()
    busted_fun_check([=[
2 b]=], function()
print(nth(2, enumerate({"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 31", function()
    busted_fun_check([=[
a]=], function()
print(nth(1, "abcdef"))
    end)
  end)
  it("line 36", function()
    busted_fun_check([=[
b]=], function()
print(nth(2, "abcdef"))
    end)
  end)
  it("line 41", function()
    busted_fun_check([=[
f]=], function()
print(nth(6, "abcdef"))
    end)
  end)
  it("line 46", function()
    busted_fun_check([=[
error: invalid first argument to nth]=], function()
print(nth(0, "abcdef"))
    end)
  end)
  it("line 51", function()
    busted_fun_check([=[
nil]=], function()
print(nth(7, "abcdef"))
    end)
  end)
  it("line 57", function()
    busted_fun_check([=[
d]=], function()
-- gh-55: consider input iterator state in array/string optimizations
print(nth(1, drop_n(3, {"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 63", function()
    busted_fun_check([=[
d]=], function()
-- gh-55: consider input iterator state in array/string optimizations
print(nth(1, drop_n(3, "abcdef")))
    end)
  end)
  it("line 72", function()
    busted_fun_check([=[
a]=], function()
--------------------------------------------------------------------------------
-- head
--------------------------------------------------------------------------------

print(head({"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 77", function()
    busted_fun_check([=[
error: head: iterator is empty]=], function()
print(head({}))
    end)
  end)
  it("line 82", function()
    busted_fun_check([=[
error: head: iterator is empty]=], function()
print(head(range(0)))
    end)
  end)
  it("line 87", function()
    busted_fun_check([=[
1 a]=], function()
print(head(enumerate({"a", "b"})))
    end)
  end)
  it("line 92", function()
    busted_fun_check([=[
true]=], function()
print(car == head) -- an alias
    end)
  end)
  it("line 101", function()
    busted_fun_check([=[
b
c
d
e]=], function()
--------------------------------------------------------------------------------
-- tail
--------------------------------------------------------------------------------

dump(tail({"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 109", function()
    busted_fun_check([=[
]=], function()
dump(tail({}))
    end)
  end)
  it("line 113", function()
    busted_fun_check([=[
]=], function()
dump(tail(range(0)))
    end)
  end)
  it("line 117", function()
    busted_fun_check([=[
2 b]=], function()
dump(tail(enumerate({"a", "b"})))
    end)
  end)
  it("line 122", function()
    busted_fun_check([=[
true]=], function()
print(cdr == tail) -- an alias
    end)
  end)
  it("line 127", function()
    busted_fun_check([=[
2
3
4
5]=], function()
dump_state(tail(ipairs({"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 140", function()
    busted_fun_check([=[
]=], function()
--------------------------------------------------------------------------------
-- take_n
--------------------------------------------------------------------------------

dump(take_n(0, duplicate(48)))
    end)
  end)
  it("line 144", function()
    busted_fun_check([=[
]=], function()
dump(take_n(5, range(0)))
    end)
  end)
  it("line 148", function()
    busted_fun_check([=[
48]=], function()
dump(take_n(1, duplicate(48)))
    end)
  end)
  it("line 153", function()
    busted_fun_check([=[
48
48
48
48
48]=], function()
dump(take_n(5, duplicate(48)))
    end)
  end)
  it("line 162", function()
    busted_fun_check([=[
1 x
2 x
3 x
4 x
5 x]=], function()
dump(take_n(5, enumerate(duplicate('x'))))
    end)
  end)
  it("line 175", function()
    busted_fun_check([=[
1
2
3
4]=], function()
--------------------------------------------------------------------------------
-- take_while
--------------------------------------------------------------------------------

dump(take_while(function(x) return x < 5 end, range(10)))
    end)
  end)
  it("line 183", function()
    busted_fun_check([=[
]=], function()
dump(take_while(function(x) return x < 5 end, range(0)))
    end)
  end)
  it("line 187", function()
    busted_fun_check([=[
]=], function()
dump(take_while(function(x) return x > 100 end, range(10)))
    end)
  end)
  it("line 191", function()
    busted_fun_check([=[
1 5]=], function()
dump(take_while(function(i, a) return i ~=a end, enumerate({5, 2, 1, 3, 4})))
    end)
  end)
  it("line 196", function()
    busted_fun_check([=[
1
2
3
4]=], function()
dump_state(take_while(function(x) return x < 3 end, ipairs({0, 0, 0, 2, 3})))
    end)
  end)
  it("line 208", function()
    busted_fun_check([=[
1
2
3
4]=], function()
--------------------------------------------------------------------------------
-- take
--------------------------------------------------------------------------------

dump(take(function(x) return x < 5 end, range(10)))
    end)
  end)
  it("line 216", function()
    busted_fun_check([=[
48
48
48
48
48]=], function()
dump(take(5, duplicate(48)))
    end)
  end)
  it("line 229", function()
    busted_fun_check([=[
6
7
8
9
10]=], function()
--------------------------------------------------------------------------------
-- drop_n
--------------------------------------------------------------------------------

dump(drop_n(5, range(10)))
    end)
  end)
  it("line 238", function()
    busted_fun_check([=[
1
2
3
4
5]=], function()
dump(drop_n(0, range(5)))
    end)
  end)
  it("line 247", function()
    busted_fun_check([=[
]=], function()
dump(drop_n(5, range(0)))
    end)
  end)
  it("line 251", function()
    busted_fun_check([=[
3 c
4 d
5 e]=], function()
dump(drop_n(2, enumerate({'a', 'b', 'c', 'd', 'e'})))
    end)
  end)
  it("line 258", function()
    busted_fun_check([=[
4
5]=], function()
dump_state(drop_n(3, ipairs({'a', 'b', 'c', 'd', 'e'})))
    end)
  end)
  it("line 268", function()
    busted_fun_check([=[
5
6
7
8
9
10]=], function()
--------------------------------------------------------------------------------
-- drop_while
--------------------------------------------------------------------------------

dump(drop_while(function(x) return x < 5 end, range(10)))
    end)
  end)
  it("line 278", function()
    busted_fun_check([=[
]=], function()
dump(drop_while(function(x) return x < 5 end, range(0)))
    end)
  end)
  it("line 282", function()
    busted_fun_check([=[
1
2
3
4
5
6
7
8
9
10]=], function()
dump(drop_while(function(x) return x > 100 end, range(10)))
    end)
  end)
  it("line 296", function()
    busted_fun_check([=[
2 2
3 1
4 3
5 4]=], function()
dump(drop_while(function(i, a) return i ~=a end, enumerate({5, 2, 1, 3, 4})))
    end)
  end)
  it("line 304", function()
    busted_fun_check([=[
3 3
4 2
5 1]=], function()
dump(drop_while(function(i, a) return i ~=a end,
    zip({1, 2, 3, 4, 5}, {5, 4, 3, 2, 1})))
    end)
  end)
  it("line 312", function()
    busted_fun_check([=[
4
5]=], function()
dump_state(drop_while(function(x) return x < 5 end, ipairs({0, 0, 4, 6, 2})))
    end)
  end)
  it("line 322", function()
    busted_fun_check([=[
6
7
8
9
10]=], function()
--------------------------------------------------------------------------------
-- drop
--------------------------------------------------------------------------------

dump(drop(5, range(10)))
    end)
  end)
  it("line 331", function()
    busted_fun_check([=[
5
6
7
8
9
10]=], function()
dump(drop(function(x) return x < 5 end, range(10)))
    end)
  end)
  it("line 346", function()
    busted_fun_check([=[
1 5
2 6
3 7
4 8]=], function()
--------------------------------------------------------------------------------
-- span
--------------------------------------------------------------------------------

dump(zip(span(function(x) return x < 5 end, range(10))))
    end)
  end)
  it("line 354", function()
    busted_fun_check([=[
1 6
2 7
3 8
4 9
5 10]=], function()
dump(zip(span(5, range(10))))
    end)
  end)
  it("line 363", function()
    busted_fun_check([=[
]=], function()
dump(zip(span(function(x) return x < 5 end, range(0))))
    end)
  end)
  it("line 367", function()
    busted_fun_check([=[
1 5]=], function()
dump(zip(span(function(x) return x < 5 end, range(5))))
    end)
  end)
  it("line 372", function()
    busted_fun_check([=[
true]=], function()
print(split == span) -- an alias
    end)
  end)
  it("line 377", function()
    busted_fun_check([=[
true]=], function()
print(split_at == span) -- an alias
    end)
  end)
end)

describe("indexing.lua", function()
  it("line 6", function()
    busted_fun_check([=[
2]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- index
--------------------------------------------------------------------------------

print(index(2, range(5)))
    end)
  end)
  it("line 11", function()
    busted_fun_check([=[
nil]=], function()
print(index(10, range(5)))
    end)
  end)
  it("line 16", function()
    busted_fun_check([=[
nil]=], function()
print(index(2, range(0)))
    end)
  end)
  it("line 21", function()
    busted_fun_check([=[
2]=], function()
print(index("b", {"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 26", function()
    busted_fun_check([=[
1]=], function()
print(index(1, enumerate({"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 31", function()
    busted_fun_check([=[
2]=], function()
print(index("b", "abcdef"))
    end)
  end)
  it("line 36", function()
    busted_fun_check([=[
true]=], function()
print(index_of == index) -- an alias
    end)
  end)
  it("line 41", function()
    busted_fun_check([=[
true]=], function()
print(elem_index == index) -- an alias
    end)
  end)
  it("line 50", function()
    busted_fun_check([=[
1
6
10
11]=], function()
--------------------------------------------------------------------------------
-- indexes
--------------------------------------------------------------------------------

dump(indexes("a", {"a", "b", "c", "d", "e", "a", "b", "c", "d", "a", "a"}))
    end)
  end)
  it("line 58", function()
    busted_fun_check([=[
]=], function()
dump(indexes("f", {"a", "b", "c", "d", "e", "a", "b", "c", "d", "a", "a"}))
    end)
  end)
  it("line 62", function()
    busted_fun_check([=[
]=], function()
dump(indexes("f", {}))
    end)
  end)
  it("line 66", function()
    busted_fun_check([=[
1]=], function()
dump(indexes(1, enumerate({"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 71", function()
    busted_fun_check([=[
true]=], function()
print(indices == indexes) -- an alias
    end)
  end)
  it("line 76", function()
    busted_fun_check([=[
true]=], function()
print(elem_indexes == indexes) -- an alias
    end)
  end)
  it("line 81", function()
    busted_fun_check([=[
true]=], function()
print(elem_indices == indexes) -- an alias
    end)
  end)
end)

describe("filtering.lua", function()
  it("line 6", function()
    busted_fun_check([=[
3
6
9]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- filter
--------------------------------------------------------------------------------

dump(filter(function(x) return x % 3 == 0 end, range(10)))
    end)
  end)
  it("line 13", function()
    busted_fun_check([=[
]=], function()
dump(filter(function(x) return x % 3 == 0 end, range(0)))
    end)
  end)
  it("line 18", function()
    busted_fun_check([=[
3 x
6 x
9 x
12 x
15 x]=], function()
dump(take(5, filter(function(i, _x) return i % 3 == 0 end,
    enumerate(duplicate('x')))))
    end)
  end)
  it("line 28", function()
    busted_fun_check([=[
0 0 0
16 48 32]=], function()
function filter_fun(a, _b, _c)
    if a % 16 == 0 then
        return true
    else
        return false
    end
end

function test3(a, b, c)
    return a, c, b
end

n = 50
dump(filter(filter_fun, map(test3, zip(range(0, n, 1),
     range(0, n, 2), range(0, n, 3)))))
    end)
  end)
  it("line 48", function()
    busted_fun_check([=[
true]=], function()
print(remove_if == filter) -- an alias
    end)
  end)
  it("line 53", function()
    busted_fun_check([=[
1
4
6]=], function()
dump_state(filter(function(x) return x % 2 == 0 end, ipairs({0, 1, 1, 2, 3, 4})))
    end)
  end)
  it("line 64", function()
    busted_fun_check([=[
sed do eiusmod tempor incididunt ut labore et dolore magna 
ullamco laboris nisi ut aliquip ex ea commodo consequat.
deserunt mollit anim id est laborum.]=], function()
--------------------------------------------------------------------------------
-- grep
--------------------------------------------------------------------------------

lines_to_grep = {
    [[Lorem ipsum dolor sit amet, consectetur adipisicing elit, ]],
    [[sed do eiusmod tempor incididunt ut labore et dolore magna ]],
    [[aliqua. Ut enim ad minim veniam, quis nostrud exercitation ]],
    [[ullamco laboris nisi ut aliquip ex ea commodo consequat.]],
    [[Duis aute irure dolor in reprehenderit in voluptate velit ]],
    [[esse cillum dolore eu fugiat nulla pariatur. Excepteur sint ]],
    [[occaecat cupidatat non proident, sunt in culpa qui officia ]],
    [[deserunt mollit anim id est laborum.]]
}

dump(grep("lab", lines_to_grep))
-- luacheck: push ignore 614
    end)
  end)
  it("line 84", function()
    busted_fun_check([=[
Emily
Emma]=], function()
-- luacheck: pop

lines_to_grep = {
    [[Emily]],
    [[Chloe]],
    [[Megan]],
    [[Jessica]],
    [[Emma]],
    [[Sarah]],
    [[Elizabeth]],
    [[Sophie]],
    [[Olivia]],
    [[Lauren]]
}

dump(grep("^Em", lines_to_grep))
    end)
  end)
  it("line 103", function()
    busted_fun_check([=[
1
5]=], function()
dump_state(grep("^Em", lines_to_grep))
    end)
  end)
  it("line 113", function()
    busted_fun_check([=[
3 1
6 2
9 4]=], function()
--------------------------------------------------------------------------------
-- partition
--------------------------------------------------------------------------------

dump(zip(partition(function(i, _x) return i % 3 == 0 end, range(10))))
    end)
  end)
end)

describe("reducing.lua", function()
  it("line 6", function()
    busted_fun_check([=[
15]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- foldl
--------------------------------------------------------------------------------

print(foldl(function(acc, x) return acc + x end, 0, range(5)))
    end)
  end)
  it("line 11", function()
    busted_fun_check([=[
15]=], function()
print(foldl(operator.add, 0, range(5)))
    end)
  end)
  it("line 16", function()
    busted_fun_check([=[
20]=], function()
print(foldl(function(acc, x, y) return acc + x * y; end, 0,
    zip(range(1, 5), {4, 3, 2, 1})))
    end)
  end)
  it("line 22", function()
    busted_fun_check([=[
true]=], function()
print(reduce == foldl) -- an alias
    end)
  end)
  it("line 31", function()
    busted_fun_check([=[
5]=], function()
--------------------------------------------------------------------------------
-- length
--------------------------------------------------------------------------------

print(length({"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 36", function()
    busted_fun_check([=[
0]=], function()
print(length({}))
    end)
  end)
  it("line 41", function()
    busted_fun_check([=[
0]=], function()
print(length(range(0)))
    end)
  end)
  it("line 47", function()
    busted_fun_check([=[
2]=], function()
-- gh-55: consider input iterator state in array/string optimizations
print(length(drop_n(3, {"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 53", function()
    busted_fun_check([=[
3]=], function()
-- gh-55: consider input iterator state in array/string optimizations
print(length(drop_n(3, "abcdef")))
    end)
  end)
  it("line 63", function()
    busted_fun_check([=[
false]=], function()
--------------------------------------------------------------------------------
-- is_null
--------------------------------------------------------------------------------

print(is_null({"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 68", function()
    busted_fun_check([=[
true]=], function()
print(is_null({}))
    end)
  end)
  it("line 73", function()
    busted_fun_check([=[
true]=], function()
print(is_null(range(0)))
    end)
  end)
  it("line 78", function()
    busted_fun_check([=[
false
1
2
3
4
5]=], function()
local gen, init, state = range(5)
print(is_null(gen, init, state))
dump(gen, init, state)
    end)
  end)
  it("line 94", function()
    busted_fun_check([=[
true]=], function()
--------------------------------------------------------------------------------
-- is_prefix_of
--------------------------------------------------------------------------------

print(is_prefix_of({"a"}, {"a", "b", "c"}))
    end)
  end)
  it("line 99", function()
    busted_fun_check([=[
true]=], function()
print(is_prefix_of({}, {"a", "b", "c"}))
    end)
  end)
  it("line 104", function()
    busted_fun_check([=[
true]=], function()
print(is_prefix_of({}, {}))
    end)
  end)
  it("line 109", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of({"a"}, {}))
    end)
  end)
  it("line 114", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of({"a"}, {"b"}))
    end)
  end)
  it("line 119", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of({"a", "b"}, {"a", "c"}))
    end)
  end)
  it("line 124", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of({"a", "b", "c"}, {"a", "b"}))
    end)
  end)
  it("line 129", function()
    busted_fun_check([=[
true]=], function()
print(is_prefix_of(range(5), range(6)))
    end)
  end)
  it("line 134", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of(range(6), range(5)))
    end)
  end)
  it("line 139", function()
    busted_fun_check([=[
true]=], function()
print(is_prefix_of(range(15), range(15)))
    end)
  end)
  it("line 144", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of(range(21), range(20)))
    end)
  end)
  it("line 149", function()
    busted_fun_check([=[
true]=], function()
print(is_prefix_of(range(15), range(20)))
    end)
  end)
  it("line 154", function()
    busted_fun_check([=[
false]=], function()
print(is_prefix_of(
    range(3):map(function(v) return v < 3 and v or nil end), -- {1, 2, nil}
    { 1, 2 }
))
    end)
  end)
  it("line 162", function()
    busted_fun_check([=[
true
true
3]=], function()
local function range_once(stop)
    local v = 0
    return function()
        v = v + 1
        if v <= stop then
            return v, v
        end

        return nil
    end
end

local prefix = range_once(2) -- null expected
local iterator = range_once(3) -- trimmed prefix expected

print(is_prefix_of(wrap(prefix), wrap(iterator)))
print(is_null(prefix))
print((iterator()))
    end)
  end)
  it("line 190", function()
    busted_fun_check([=[
true]=], function()
--------------------------------------------------------------------------------
-- all
--------------------------------------------------------------------------------

print(all(function(x) return x end, {true, true, true, true}))
    end)
  end)
  it("line 195", function()
    busted_fun_check([=[
false]=], function()
print(all(function(x) return x end, {true, true, true, false}))
    end)
  end)
  it("line 200", function()
    busted_fun_check([=[
true]=], function()
print(all(function(x) return x end, {}))
    end)
  end)
  it("line 205", function()
    busted_fun_check([=[
true]=], function()
print(every == all) -- an alias
    end)
  end)
  it("line 214", function()
    busted_fun_check([=[
false]=], function()
--------------------------------------------------------------------------------
-- any
--------------------------------------------------------------------------------

print(any(function(x) return x end, {false, false, false, false}))
    end)
  end)
  it("line 219", function()
    busted_fun_check([=[
true]=], function()
print(any(function(x) return x end, {false, false, false, true}))
    end)
  end)
  it("line 224", function()
    busted_fun_check([=[
false]=], function()
print(any(function(x) return x end, {}))
    end)
  end)
  it("line 229", function()
    busted_fun_check([=[
true]=], function()
print(some == any) -- an alias
    end)
  end)
  it("line 238", function()
    busted_fun_check([=[
15]=], function()
--------------------------------------------------------------------------------
-- sum
--------------------------------------------------------------------------------

print(sum(range(1, 5)))
    end)
  end)
  it("line 243", function()
    busted_fun_check([=[
27]=], function()
print(sum(range(1, 5, 0.5)))
    end)
  end)
  it("line 248", function()
    busted_fun_check([=[
0]=], function()
print(sum(range(0)))
    end)
  end)
  it("line 257", function()
    busted_fun_check([=[
120]=], function()
--------------------------------------------------------------------------------
-- product
--------------------------------------------------------------------------------

print(product(range(1, 5)))
    end)
  end)
  it("line 262", function()
    busted_fun_check([=[
7087.5]=], function()
print(product(range(1, 5, 0.5)))
    end)
  end)
  it("line 267", function()
    busted_fun_check([=[
1]=], function()
print(product(range(0)))
    end)
  end)
  it("line 277", function()
    busted_fun_check([=[
1]=], function()
--------------------------------------------------------------------------------
-- min
--------------------------------------------------------------------------------

print(min(range(1, 10, 1)))
    end)
  end)
  it("line 282", function()
    busted_fun_check([=[
c]=], function()
print(min({"f", "d", "c", "d", "e"}))
    end)
  end)
  it("line 287", function()
    busted_fun_check([=[
error: min: iterator is empty]=], function()
print(min({}))
    end)
  end)
  it("line 292", function()
    busted_fun_check([=[
true]=], function()
print(minimum == min) -- an alias
    end)
  end)
  it("line 301", function()
    busted_fun_check([=[
]=], function()
--------------------------------------------------------------------------------
-- min_by
--------------------------------------------------------------------------------

function min_cmp(a, b) if -a < -b then return a else return b end end
    end)
  end)
  it("line 305", function()
    busted_fun_check([=[
10]=], function()
print(min_by(min_cmp, range(1, 10, 1)))
    end)
  end)
  it("line 310", function()
    busted_fun_check([=[
error: min: iterator is empty]=], function()
print(min_by(min_cmp, {}))
    end)
  end)
  it("line 315", function()
    busted_fun_check([=[
true]=], function()
print(minimum_by == min_by) -- an alias
    end)
  end)
  it("line 324", function()
    busted_fun_check([=[
10]=], function()
--------------------------------------------------------------------------------
-- max
--------------------------------------------------------------------------------

print(max(range(1, 10, 1)))
    end)
  end)
  it("line 329", function()
    busted_fun_check([=[
f]=], function()
print(max({"f", "d", "c", "d", "e"}))
    end)
  end)
  it("line 334", function()
    busted_fun_check([=[
error: max: iterator is empty]=], function()
print(max({}))
    end)
  end)
  it("line 339", function()
    busted_fun_check([=[
true]=], function()
print(maximum == max) -- an alias
    end)
  end)
  it("line 348", function()
    busted_fun_check([=[
]=], function()
--------------------------------------------------------------------------------
-- max_by
--------------------------------------------------------------------------------

function max_cmp(a, b) if -a > -b then return a else return b end end
    end)
  end)
  it("line 352", function()
    busted_fun_check([=[
1]=], function()
print(max_by(max_cmp, range(1, 10, 1)))
    end)
  end)
  it("line 357", function()
    busted_fun_check([=[
error: max: iterator is empty]=], function()
print(max_by(max_cmp, {}))
    end)
  end)
  it("line 362", function()
    busted_fun_check([=[
true]=], function()
print(maximum_by == max_by) -- an alias
    end)
  end)
end)

describe("transformations.lua", function()
  it("line 6", function()
    busted_fun_check([=[
]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- map
--------------------------------------------------------------------------------

fun = function(...) return 'map', ... end

dump(map(fun, range(0)))
    end)
  end)
  it("line 13", function()
    busted_fun_check([=[
map 1
map 2
map 3
map 4]=], function()
dump(map(fun, range(4)))
    end)
  end)
  it("line 21", function()
    busted_fun_check([=[
map 1 a
map 2 b
map 3 c
map 4 d
map 5 e]=], function()
dump(map(fun, enumerate({"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 30", function()
    busted_fun_check([=[
2
4
6
8]=], function()
dump(map(function(x) return 2 * x end, range(4)))
    end)
  end)
  it("line 42", function()
    busted_fun_check([=[
1 a
2 b
3 c
4 d
5 e]=], function()
--------------------------------------------------------------------------------
-- enumerate
--------------------------------------------------------------------------------

dump(enumerate({"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 51", function()
    busted_fun_check([=[
1 1 1 a
2 2 2 b
3 3 3 c
4 4 4 d
5 5 5 e]=], function()
dump(enumerate(enumerate(enumerate({"a", "b", "c", "d", "e"}))))
    end)
  end)
  it("line 60", function()
    busted_fun_check([=[
1 one a
2 two b
3 three c
4 four d
5 five e]=], function()
dump(enumerate(zip({"one", "two", "three", "four", "five"},
    {"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 74", function()
    busted_fun_check([=[
a
x
b
x
c
x
d
x
e
x]=], function()
--------------------------------------------------------------------------------
-- intersperse
--------------------------------------------------------------------------------

dump(intersperse("x", {}))

dump(intersperse("x", {"a", "b", "c", "d", "e"}))
    end)
  end)
  it("line 90", function()
    busted_fun_check([=[
a
x
b
x
c
x
d
x
e
x
f
x]=], function()
dump(intersperse("x", {"a", "b", "c", "d", "e", "f"}))
    end)
  end)
end)

describe("compositions.lua", function()
  it("line 6", function()
    busted_fun_check([=[
a one
b two
c three]=], function()
---@diagnostic disable: undefined-global
--------------------------------------------------------------------------------
-- zip
--------------------------------------------------------------------------------

dump(zip({"a", "b", "c", "d"}, {"one", "two", "three"}))
    end)
  end)
  it("line 13", function()
    busted_fun_check([=[
]=], function()
dump(zip())
    end)
  end)
  it("line 17", function()
    busted_fun_check([=[
error: invalid iterator]=], function()
dump(zip(range(0)))
    end)
  end)
  it("line 22", function()
    busted_fun_check([=[
error: invalid iterator]=], function()
dump(zip(range(0), range(0)))
    end)
  end)
  it("line 27", function()
    busted_fun_check([=[
28 46 64]=], function()
print(nth(10, zip(range(1, 100, 3), range(1, 100, 5), range(1, 100, 7))))
    end)
  end)
  it("line 32", function()
    busted_fun_check([=[
8 1
9 2
10 3
11 4
12 5
13 6
14 7]=], function()
dump(zip(partition(function(x) return x > 7 end, range(1, 15, 1))))
    end)
  end)
  it("line 47", function()
    busted_fun_check([=[
a
b
c
d
e
a
b
c
d
e
a
b
c
d
e]=], function()
--------------------------------------------------------------------------------
-- cycle
--------------------------------------------------------------------------------

dump(take(15, cycle({"a", "b", "c", "d", "e"})))
    end)
  end)
  it("line 67", function()
    busted_fun_check([=[
1
2
3
4
5
1
2
3
4
5
1
2
3
4
5]=], function()
dump(take(15, cycle(range(5))))
    end)
  end)
  it("line 86", function()
    busted_fun_check([=[
1 a
2 b
3 c
4 d
5 e
1 a
2 b
3 c
4 d
5 e
1 a
2 b
3 c
4 d
5 e]=], function()
dump(take(15, cycle(zip(range(5), {"a", "b", "c", "d", "e"}))))
    end)
  end)
  it("line 109", function()
    busted_fun_check([=[
1
2]=], function()
--------------------------------------------------------------------------------
-- chain
--------------------------------------------------------------------------------

dump(chain(range(2)))
    end)
  end)
  it("line 115", function()
    busted_fun_check([=[
1
2
a
b
c
one
two
three]=], function()
dump(chain(range(2), {"a", "b", "c"}, {"one", "two", "three"}))
    end)
  end)
  it("line 127", function()
    busted_fun_check([=[
1 a
2 b
3 c
one
two
three
1 a
2 b
3 c
one
two
three
1 a
2 b
3 c]=], function()
dump(take(15, cycle(chain(enumerate({"a", "b", "c"}),
    {"one", "two", "three"}))))
    end)
  end)
  it("line 147", function()
    busted_fun_check([=[
a 11
b 12
c 13
d 21
e 22]=], function()
local tab = {}
local keys = {}
for _it, k, v in chain({ a = 11, b = 12, c = 13}, { d = 21, e = 22 }) do
    tab[k] = v
    table.insert(keys, k)
end
table.sort(keys)
for _, key in ipairs(keys) do print(key, tab[key]) end
    end)
  end)
  it("line 163", function()
    busted_fun_check([=[
error: invalid iterator]=], function()
dump(chain(range(0), range(0), range(0)))
    end)
  end)
  it("line 168", function()
    busted_fun_check([=[
error: invalid iterator]=], function()
dump(chain(range(0), range(1), range(0)))
    end)
  end)
  it("line 178", function()
    busted_fun_check([=[
1
2
3
1
2
3
1
2
3]=], function()
-- Similar to fun.range(), but accepts just 'stop' for simplicity.
--
-- The key point of this iterator generator is that it doesn't use
-- 'param' (the second value in the gen-param-state triplet) and
-- pass nil to it. This is needed to reproduce the next scenario.
function myrange(stop)
    local function gen(_param, i)
        if i < stop then
            return i + 1, i + 1
        end
        return nil
    end
    return wrap(gen, nil, 0)
end

-- gh-86: verify that chain don't stop on an iterator that uses
-- param = nil.
dump(chain(myrange(3), myrange(3), myrange(3)))
    end)
  end)
end)

describe("operators.lua", function()
  it("line 7", function()
    busted_fun_check([=[
true]=], function()
---@diagnostic disable: undefined-global
--
-- All these functions are fully covered by Lua tests.
-- This test just checks that all functions were defined correctly.
--

print(op == operator) -- an alias
    end)
  end)
  it("line 16", function()
    busted_fun_check([=[
op le
==
num:
true
false
true
str:
true
false
true

op lt
==
num:
true
false
false
str:
true
false
false

op eq
==
num:
false
false
true
str:
false
false
true

op ne
==
num:
true
true
false
str:
true
true
false

op ge
==
num:
false
true
true
str:
false
true
true

op gt
==
num:
false
true
false
str:
false
true
false
]=], function()
--------------------------------------------------------------------------------
-- Comparison operators
--------------------------------------------------------------------------------

local comparators = { 'le', 'lt', 'eq', 'ne', 'ge', 'gt' }
for _k, op in iter(comparators) do
    print('op', op)
    print('==')
    print('num:')
    print(operator[op](0, 1))
    print(operator[op](1, 0))
    print(operator[op](0, 0))
    print('str:')
    print(operator[op]("abc", "cde"))
    print(operator[op]("cde", "abc"))
    print(operator[op]("abc", "abc"))
    print('')
end
    end)
  end)
  it("line 103", function()
    busted_fun_check([=[
0
0
14]=], function()
--------------------------------------------------------------------------------
-- Arithmetic operators
--------------------------------------------------------------------------------

print(operator.add(-1.0, 1.0))
print(operator.add(0, 0))
print(operator.add(12, 2))
    end)
  end)
  it("line 112", function()
    busted_fun_check([=[
5
3.3333333333333
-3.3333333333333]=], function()
print(operator.div(10, 2))
print(operator.div(10, 3))
print(operator.div(-10, 3))
    end)
  end)
  it("line 121", function()
    busted_fun_check([=[
3
3
4
-4
-4
-4]=], function()
print(operator.floordiv(10, 3))
print(operator.floordiv(11, 3))
print(operator.floordiv(12, 3))
print(operator.floordiv(-10, 3))
print(operator.floordiv(-11, 3))
print(operator.floordiv(-12, 3))
    end)
  end)
  it("line 136", function()
    busted_fun_check([=[
3
3
4
-3
-3
-4]=], function()
print(operator.intdiv(10, 3))
print(operator.intdiv(11, 3))
print(operator.intdiv(12, 3))
print(operator.intdiv(-10, 3))
print(operator.intdiv(-11, 3))
print(operator.intdiv(-12, 3))
    end)
  end)
  it("line 151", function()
    busted_fun_check([=[
3.3333333333333
3.6666666666667
4
-3.3333333333333
-3.6666666666667
-4]=], function()
print(operator.truediv(10, 3))
print(operator.truediv(11, 3))
print(operator.truediv(12, 3))
print(operator.truediv(-10, 3))
print(operator.truediv(-11, 3))
print(operator.truediv(-12, 3))
    end)
  end)
  it("line 166", function()
    busted_fun_check([=[
0
1
2]=], function()
print(operator.mod(10, 2))
print(operator.mod(10, 3))
print(operator.mod(-10, 3))
    end)
  end)
  it("line 175", function()
    busted_fun_check([=[
1
0
1]=], function()
print(operator.mul(10, 0.1))
print(operator.mul(0, 0))
print(operator.mul(-1, -1))
    end)
  end)
  it("line 184", function()
    busted_fun_check([=[
-1
true
true
1]=], function()
print(operator.neq(1))
print(operator.neq(0) == 0)
print(operator.neq(-0) == 0)
print(operator.neq(-1))
    end)
  end)
  it("line 195", function()
    busted_fun_check([=[
-1
true
true
1]=], function()
print(operator.unm(1))
print(operator.unm(0) == 0)
print(operator.unm(-0) == 0)
print(operator.unm(-1))
    end)
  end)
  it("line 206", function()
    busted_fun_check([=[
8
0
1]=], function()
print(operator.pow(2, 3))
print(operator.pow(0, 10))
print(operator.pow(2, 0))
    end)
  end)
  it("line 215", function()
    busted_fun_check([=[
-1
-10
0]=], function()
print(operator.sub(2, 3))
print(operator.sub(0, 10))
print(operator.sub(2, 2))
    end)
  end)
  it("line 228", function()
    busted_fun_check([=[
aabb
aa
bb]=], function()
--------------------------------------------------------------------------------
-- String operators
--------------------------------------------------------------------------------

print(operator.concat("aa", "bb"))
print(operator.concat("aa", ""))
print(operator.concat("", "bb"))
    end)
  end)
  it("line 237", function()
    busted_fun_check([=[
0
2
4]=], function()
print(operator.len(""))
print(operator.len("ab"))
print(operator.len("abcd"))
    end)
  end)
  it("line 246", function()
    busted_fun_check([=[
0
2
4]=], function()
print(operator.length(""))
print(operator.length("ab"))
print(operator.length("abcd"))
    end)
  end)
  it("line 259", function()
    busted_fun_check([=[
true
false
false
false
0
1
1
0]=], function()
----------------------------------------------------------------------------
-- Logical operators
----------------------------------------------------------------------------

print(operator.land(true, true))
print(operator.land(true, false))
print(operator.land(false, true))
print(operator.land(false, false))
print(operator.land(1, 0))
print(operator.land(0, 1))
print(operator.land(1, 1))
print(operator.land(0, 0))
    end)
  end)
  it("line 278", function()
    busted_fun_check([=[
true
true
true
false
1
0
1
0]=], function()
print(operator.lor(true, true))
print(operator.lor(true, false))
print(operator.lor(false, true))
print(operator.lor(false, false))
print(operator.lor(1, 0))
print(operator.lor(0, 1))
print(operator.lor(1, 1))
print(operator.lor(0, 0))
    end)
  end)
  it("line 297", function()
    busted_fun_check([=[
false
true
1
0]=], function()
print(operator.lnot(true))
print(operator.lnot(false))
print(operator.lor(1))
print(operator.lor(0))
    end)
  end)
  it("line 308", function()
    busted_fun_check([=[
true
false
true
true
false
true
true]=], function()
print(operator.truth(true))
print(operator.truth(false))
print(operator.truth(1))
print(operator.truth(0))
print(operator.truth(nil))
print(operator.truth(""))
print(operator.truth({}))
    end)
  end)
end)

describe("stateful.lua", function()
  it("line 4", function()
    busted_fun_check([=[
5
6
5
4
3]=], function()
---@diagnostic disable: undefined-global

-- compatibility with Lua 5.1/5.2
local unpack = rawget(table, "unpack") or unpack

-- table.maxn was removed in Lua 5.3+
local maxn = table.maxn or function(t)
    local maxn = 0.0
    for k in pairs(t) do
        if type(k) == "number" and k > maxn then
            maxn = k
        end
    end
    return maxn
end

function gen_stateful_iter(values)
    local i = 1
    local gen = function(_param, values)
        if i > #values then
            return nil
        end
        local t = values[i]
        i = i + 1
        if type(t) == 'table' then
            return values, unpack(t, 1, maxn(t))
        else
            return values, t
        end
    end
    return iter(gen, nil, values)
end

--------------------------------------------------------------------------------
-- drop_while
--------------------------------------------------------------------------------

-- Simple test
dump(gen_stateful_iter({1, 2, 3, 4, 5, 6, 5, 4, 3}):drop_while(function(x) return x < 5 end))
    end)
  end)
  it("line 49", function()
    busted_fun_check([=[
5 50
6 60
3 20]=], function()
-- Multireturn
dump(gen_stateful_iter({{1, 10}, {3, 30}, {5, 50}, {6, 60}, {3, 20}}):drop_while(function(x) return x < 5 end))
    end)
  end)
  it("line 58", function()
    busted_fun_check([=[
5 nil 50
6 nil 60
3 nil 20]=], function()
-- Multireturn with nil
-- luacheck: ignore 631
dump(gen_stateful_iter({{1, nil, 10}, {3, nil, 30}, {5, nil, 50}, {6, nil, 60}, {3, nil, 20}}):drop_while(function(x) return x < 5 end))
    end)
  end)
  it("line 66", function()
    busted_fun_check([=[
0 5
0 4]=], function()
-- Multireturn with condition on second returned value
dump(gen_stateful_iter({{0, 1}, {0, 3}, {0, 5}, {0, 4}}):drop_while(function(_x, y) return y < 5 end))
    end)
  end)
  it("line 73", function()
    busted_fun_check([=[
]=], function()
-- Empty iterator
dump(gen_stateful_iter({}):drop_while(function(x) return x < 5 end))
    end)
  end)
  it("line 78", function()
    busted_fun_check([=[
1
2
3
4
5]=], function()
-- Always false
dump(gen_stateful_iter({1, 2, 3, 4, 5}):drop_while(function(x) return x > 100 end))
    end)
  end)
end)
