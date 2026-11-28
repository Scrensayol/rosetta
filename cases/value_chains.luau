-- and/or as values, not just conditions: nil and false in the middle of chains, the ternary idiom
-- with a falsy middle, chains as call arguments, table fields and returns, and the side effects
-- that show which operands ran
local calls = {}
local function v(name, value)
	calls[#calls + 1] = name
	return value
end
local function flush()
	local s = table.concat(calls, "")
	table.clear(calls)
	return s
end

local cases = {
	{ 1, 2, 3 },
	{ false, 2, 3 },
	{ nil, false, 3 },
	{ 1, false, nil },
	{ 1, nil, "c" },
	{ false, nil, false },
}
for idx, c in cases do
	local a, b, x = c[1], c[2], c[3]
	local r1 = v("a", a) and v("b", b) or v("c", x)
	local s1 = flush()
	local r2 = v("a", a) or v("b", b) and v("c", x)
	local s2 = flush()
	local r3 = (v("a", a) or v("b", b)) and v("c", x)
	local s3 = flush()
	local r4 = not (v("a", a) and not v("b", b)) or v("c", x)
	local s4 = flush()
	print(idx, r1, s1, r2, s2, r3, s3, r4, s4)
end

-- the ternary idiom breaks when the middle is falsy; if-expressions don't
local function pick(cond, yes, no)
	return cond and yes or no, if cond then yes else no
end
print(pick(true, false, "no"))
print(pick(true, nil, 0))
print(pick(false, 1, nil))

-- chains as arguments, fields, keys, and multiple returns (only the last keeps all values)
local function many()
	return nil, 2, 3
end
local function count(...)
	return select("#", ...)
end
print(count(many() or "x", many()), count((many())), count(many() and 1))
local t = {
	a = nil or false,
	b = false or nil,
	[1 and "k" or "j"] = 0 and "zero is true",
	many() or "first",
	many(),
}
print(t.a, t.b, t.k, t[1], t[2], t[3], t[4])

-- comparisons mixed into chains, with numbers and strings
local function classify(n)
	return n < 0 and "neg" or n == 0 and "zero" or n < 10 and n % 2 == 0 and "small even" or n < 10 and "small odd" or "big"
end
for _, n in { -3, 0, 4, 7, 12 } do
	print(n, classify(n))
end

-- defaults through or, and the falsy values that slip through
local function opts(o)
	o = o or {}
	local size = o.size or 10
	local flag = o.flag == nil and true or o.flag
	local name = o.name ~= nil and o.name or "anon"
	return size, flag, name
end
print(opts())
print(opts({ size = 0, flag = false, name = false }))
print(opts({ flag = nil, name = "x" }))

-- chains whose operands are assignments' targets in the same statement
local p, q = 1, nil
p, q = q or p + 1, p and q or p * 10
print(p, q)
p, q = q and p, p or q
print(p, q)

-- short-circuit inside loops: the right side must not run when the left decides
local n, hits = 0, 0
for i = 1, 6 do
	if i % 2 == 0 or v("odd" .. i, true) then
		hits += 1
	end
	if i > 4 and v("late" .. i, false) or n > 100 then
		n += 1
	end
end
print(hits, n, flush())

-- nested if-expressions inside chains and chains inside if-expressions
for _, x in { 1, 2, 3, 4 } do
	local r = (if x > 2 then x % 2 == 0 and "big even" or nil else nil) or (x == 1 and "one" or if x == 2 then "two" else "other")
	print(x, r)
end
