-- table layout a decompiler can't redo another way: # on a table with holes depends on how big
-- its array part was made, and the order pairs walks a table in depends on where each key went.
-- A constructor, a run of assignments and table.create each lay a table out differently
local function keys(t)
	local out = {}
	for k, v in pairs(t) do
		out[#out + 1] = tostring(k) .. "=" .. tostring(v)
	end
	return table.concat(out, " ")
end

local a = { 1, 2, nil, 4 }
local b = {}
b[1] = 1
b[2] = 2
b[4] = 4
local c = { 1, 2, nil, nil, 5, nil }
local d = table.create(4, 0)
d[2] = nil
d[3] = nil
print(#a, #b, #c, #d)

local e = { [1] = 1, [2] = 2, [3] = 3, [5] = 5 }
local f = { 1, 2, 3, [5] = 5 }
print(#e, #f)

-- the order pairs walks in, for the same keys put in different ways
local g = { x = 1, y = 2, z = 3, 10, 20 }
local h = {}
h.z = 3
h.y = 2
h.x = 1
h[1] = 10
h[2] = 20
print(keys(g))
print(keys(h))
local m = {}
for i = 10, 1, -1 do
	m[i * 3] = i
end
print(keys(m))
local s = {}
for _, w in { "alpha", "beta", "gamma", "delta", "eps", "zeta", "eta", "theta", "iota" } do
	s[w] = #w
end
print(keys(s))

-- removing while walking, then filling the holes back
local r = { 1, 2, 3, 4, 5, 6, 7, 8 }
for k in pairs(r) do
	if k % 2 == 0 then
		r[k] = nil
	end
end
print(#r, keys(r))
r[2] = "b"
r[9] = "i"
print(#r, keys(r))

-- next over a table grown past its constructor's size
local grown = { a = 1 }
for i = 1, 6 do
	grown["k" .. i] = i
end
grown.a = nil
print(keys(grown))
print(next({}), select("#", next({})))

-- table.insert and # on a table whose border isn't where the array part ends
local holes = { 1, 2, 3, nil, nil, nil, nil, 8 }
table.insert(holes, "end")
print(#holes, holes[4], holes[9], keys(holes))
