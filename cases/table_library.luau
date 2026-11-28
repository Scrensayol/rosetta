-- the table library and varargs at their edges: pack's n with nils, unpack over ranges with holes,
-- move in both directions over overlapping ranges, insert and remove at the ends, select with
-- negative indices, and trailing nils that only select("#") can see
local function show(t, n)
	local parts = {}
	for i = 1, n or #t do
		parts[i] = tostring(t[i])
	end
	return "{" .. table.concat(parts, ",") .. "}"
end

local p = table.pack(1, nil, 3, nil)
print(p.n, show(p, p.n))
local q = table.pack()
print(q.n, #q)

print(table.unpack({ 1, 2, 3, 4, 5 }, 2, 4))
print(table.unpack({ 1, nil, 3 }, 1, 3))
print(select("#", table.unpack({}, 1, 3)))
print(table.unpack({ "a", "b" }, 3, 2))
print(table.unpack({ "x", "y", "z" }, -1, 1))

-- move: forward over an overlap, backward over an overlap, and into another table
local m = { 1, 2, 3, 4, 5, 6 }
table.move(m, 1, 4, 3)
print(show(m))
local n2 = { 1, 2, 3, 4, 5, 6 }
table.move(n2, 3, 6, 1)
print(show(n2))
local dst = { "a", "b", "c" }
local same = table.move({ 7, 8, 9 }, 1, 3, 2, dst)
print(show(dst), same == dst)
print(show(table.move({ 1, 2 }, 1, 0, 1, { "kept" })))

-- insert and remove at both ends and past them
local t = {}
table.insert(t, "b")
table.insert(t, 1, "a")
table.insert(t, #t + 1, "c")
table.insert(t, 2, "ab")
print(show(t))
print(table.remove(t), table.remove(t, 1), show(t))
print(table.remove({}), table.remove({}, 0), #t)
print(table.remove(t, #t + 1), show(t))

-- concat with numbers, separators and ranges
print(table.concat({ 1, 2.5, "x", 4 }, "-"), table.concat({ 1, 2, 3 }, ", ", 2, 3), table.concat({}, "?"))

-- select: negative indices count from the end, "#" counts trailing nils
local function count(...)
	return select("#", ...), select(-1, ...), (select(2, ...))
end
print(count(1, 2, 3))
print(count(nil, nil))
print(count("only"))
print(select(-2, "a", "b", "c"))
print(pcall(select, 0, "a"))

-- varargs forwarded through several calls keep their nils
local function pass(...)
	return ...
end
local function wrap(...)
	return pass(pass(...))
end
print(select("#", wrap(nil, 2, nil, nil)))
local packed = table.pack(wrap(1, nil, nil))
print(packed.n, show(packed, packed.n))

-- a call's results in the middle of a list are cut to one, at the end they all come
local function three()
	return 1, 2, 3
end
local list = { three(), three(), (three()) }
print(#list, show(list))
print(select("#", three(), three()))

-- sort with a comparator, stability not assumed: keys are unique
local rows = { { k = 3, v = "c" }, { k = 1, v = "a" }, { k = 2, v = "b" }, { k = -1, v = "z" } }
table.sort(rows, function(a, b)
	return a.k > b.k
end)
local order = {}
for i, r in rows do
	order[i] = r.v
end
print(table.concat(order))

-- clear, clone and freeze
local orig = { 1, 2, { 3 } }
local copy = table.clone(orig)
print(copy[3] == orig[3], #copy)
table.clear(orig)
print(#orig, #copy)
local frozen = table.freeze({ 1 })
print(table.isfrozen(frozen), pcall(function()
	frozen[2] = 2
end))
print(table.find({ "a", "b", "c", "b" }, "b"), table.find({ "a", "b", "c", "b" }, "b", 3), table.find({}, 1))
