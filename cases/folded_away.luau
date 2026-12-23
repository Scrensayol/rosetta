-- what the compiler takes out before it writes anything: branches on constants, loops it unrolls,
-- helpers it copies in, code after a return. What's left has to add up to the same program
local DEBUG = false
local MODE = 2
local LIMIT = 3 * 4 - 8

local function log(...)
	if DEBUG then
		print("debug", ...)
	end
end
log("never", MODE)

-- one arm of this survives, and its locals are the only ones there
local function describe(x)
	if MODE == 1 then
		return "one " .. x
	elseif MODE == 2 then
		local y = x * LIMIT
		if DEBUG and y > 3 then
			return "debug"
		end
		return "two " .. y
	else
		return "other"
	end
end
print(describe(1), describe(5))

-- unrolled: a body that breaks, one that continues, and one that captures its variable
local seen = {}
for i = 1, 4 do
	if seen[i - 1] == 9 then
		break
	end
	seen[i] = i * i
end
print(table.concat(seen, " "))
local odd = 0
for i = 5, 1, -1 do
	if i % 2 == 0 then
		continue
	end
	odd = odd * 10 + i
end
print(odd)
local fns = {}
for i = 1, 3 do
	fns[i] = function(k)
		i += k
		return i
	end
end
print(fns[1](10), fns[1](10), fns[2](1), fns[3](0))
for i = 3, 1 do
	print("no rounds", i)
end

-- a loop that runs once, one that never ends but returns, and one whose condition is known
repeat
	local once = LIMIT
	print("once", once)
until true
local function spin(n)
	while true do
		n -= 1
		if n < 0 then
			return "out", n
		end
	end
end
print(spin(4))
while DEBUG do
	print("unreachable")
end

-- helpers copied into their callers: one that changes its parameter, one that's given the same
-- variable twice, one called for its effect in an expression, one that returns nothing
local function bump(n, by)
	n += by
	by *= 2
	return n, by
end
local a = 5
local b, c = bump(a, a)
print(a, b, c, (bump(a, 1)))
local calls = 0
local function count()
	calls += 1
	return calls
end
print(count() + count() * 10, count() - count(), calls)
local function nothing() end
print(select("#", nothing()), (nothing()), #{ nothing(), nothing() })
local function first(...)
	return (...)
end
print(first(count(), count()), calls)

-- arithmetic known ahead, next to arithmetic that only looks it
local zero = 0
print(1 / 0, -1 / 0, 0 / 0 ~= 0 / 0, 1 / -zero, 1 / (0 * -1), 2 ^ 53 + 1, 7 // -2, 7 % -3, -7 % 3)
print(#"four" + LIMIT, "a" .. "b" .. LIMIT, not DEBUG, DEBUG == nil, LIMIT == 4 and "yes" or "no")
