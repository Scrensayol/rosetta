--!rosetta-input 1 7 1234
-- a program whose output depends on what it's given: the chunk's ... is a number, and everything
-- it prints is worked out from it. Rosetta runs it with the numbers above, and in the private
-- section with ones nobody else sees, so remembering what a program printed doesn't help
local seed = ...
assert(type(seed) == "number", "no input")

local state = seed
local function rand(n)
	state = (state * 1103515245 + 12345) % 2147483648
	return state % n
end

-- a table built from the input, sorted with a comparison that ties on purpose
local items = {}
for i = 1, 12 + rand(8) do
	items[i] = { id = i, w = rand(50), tag = string.char(97 + rand(6)) }
end
table.sort(items, function(x, y)
	if x.w ~= y.w then
		return x.w > y.w
	end
	return x.id < y.id
end)
local line = {}
for _, it in items do
	line[#line + 1] = it.tag .. it.w
end
print(#items, table.concat(line, " "))

-- a little state machine stepped by the input
local counts = { a = 0, b = 0, c = 0 }
local at = "a"
for _ = 1, 40 do
	local roll = rand(10)
	if at == "a" then
		at = if roll < 3 then "b" elseif roll < 5 then "c" else "a"
	elseif at == "b" then
		at = if roll % 2 == 0 then "c" else "a"
	else
		at = if roll > 7 then "a" else "c"
	end
	counts[at] += 1
end
print(at, counts.a, counts.b, counts.c)

-- arithmetic the compiler can't fold, since none of it is constant
local x = seed % 97
local y = bit32.bxor(seed, 0x5a5a) % 1000
print(x * y - y // 7, math.floor(math.sqrt(y + 1) * 100) / 100, x % 3 == 0 and "fizz" or tostring(x), string.format("%05d", y))

-- a closure per item, called out of order
local fns = {}
for i, it in items do
	fns[#fns + 1] = function(k)
		return it.w * k + i
	end
end
local total = 0
for i = #fns, 1, -2 do
	total += fns[i](rand(5))
end
print(total, select("#", ...), ... == seed)
