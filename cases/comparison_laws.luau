-- comparison laws a decompiler can't use: with metamethods, `a > b` calls __lt(b, a), `not (a < b)`
-- isn't `a >= b` (that's __le(b, a)), and __eq runs only between two tables. Every metamethod
-- call is logged with its operands, so a flipped or negated comparison shows
local log = {}
local function flush(label)
	print(label, table.concat(log, " "))
	table.clear(log)
end

local Box = {}
Box.__index = Box
local function box(name, v)
	return setmetatable({ name = name, v = v }, Box)
end
function Box.__lt(a, b)
	log[#log + 1] = "lt(" .. a.name .. "," .. b.name .. ")"
	return a.v < b.v
end
function Box.__le(a, b)
	log[#log + 1] = "le(" .. a.name .. "," .. b.name .. ")"
	return a.v <= b.v
end
function Box.__eq(a, b)
	log[#log + 1] = "eq(" .. a.name .. "," .. b.name .. ")"
	return a.v == b.v
end

local nan = 0 / 0
local a, b, c, n = box("a", 1), box("b", 2), box("c", 1), box("n", nan)

print(a < b, a > b, a <= b, a >= b)
flush("plain")
print(not (a < b), not (a > b), not (a <= b), not (a >= b))
flush("negated")
print(a == c, a ~= c, not (a == c), a == a, rawequal(a, c))
flush("equality")
-- with a NaN inside, `not (x < y)` and `x >= y` part ways
print(not (n < a), n >= a, not (a <= n), a > n)
flush("nan inside")

local function decide(x, y)
	local out = {}
	if x < y then out[#out + 1] = "lt" end
	if not (x < y) then out[#out + 1] = "nlt" end
	if x >= y then out[#out + 1] = "ge" end
	if y > x then out[#out + 1] = "gt'" end
	if not (y <= x) then out[#out + 1] = "nle'" end
	while x <= y do
		out[#out + 1] = "w"
		break
	end
	local rounds = 0
	repeat
		rounds += 1
		out[#out + 1] = "r"
	until not (x > y) or rounds == 2
	return table.concat(out, ",")
end
for _, x in { a, b, n } do
	for _, y in { a, c, n } do
		print(x.name, y.name, decide(x, y))
		flush("decide")
	end
end

-- comparisons as values, and with a constant on one side
local values = { 0, 1, nan, -0.0, math.huge }
for i, x in values do
	local r = { x < 1, 1 < x, x <= 1, not (x <= 1), x == x, x ~= x, 1 >= x, not (1 > x) }
	for k, v in r do
		r[k] = tostring(v)
	end
	print(i, table.concat(r, " "))
end

-- and/or over comparisons whose metamethods return non-booleans
local Odd = {}
Odd.__lt = function(p, q)
	log[#log + 1] = "olt"
	return p.k
end
Odd.__le = function(p, q)
	log[#log + 1] = "ole"
	return q.k
end
local o1 = setmetatable({ k = "yes" }, Odd)
local o2 = setmetatable({ k = false }, Odd)
print(o1 < o2, o2 < o1, o1 <= o2, o2 <= o1, (o1 < o2) and "t" or "f", not (o2 < o1))
flush("odd")
