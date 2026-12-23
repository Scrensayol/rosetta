-- an update to something reached through an index: the table and the key are worked out once, the
-- old value is read before the right side runs, and metamethods see every read and write in order
local trace = {}
local function note(tag, v)
	trace[#trace + 1] = tag
	return v
end
local function flush(tag, ...)
	print(tag, table.concat(trace, " "), ...)
	table.clear(trace)
end

local store = { a = 1, b = { c = { 5, 6 } }, s = "x" }
note("t", store)[note("k", "a")] += note("v", 4)
flush("add", store.a)
note("t", store).b.c[note("i", 2)] *= note("v", 3)
flush("deep", store.b.c[2])
store[note("k", "s")] ..= note("1", "y") .. note("2", "z")
flush("concat", store.s)

-- the right side changes what the left side reads from
local n = 1
local list = { 10, 20, 30 }
local function shift()
	n += 1
	list[1] = 1000
	return 1
end
list[n] += shift()
print(n, table.concat(list, " "))
list[n] = list[n] + shift() * n
print(n, table.concat(list, " "))
local cell = { v = 1 }
local held = cell
local function replace()
	cell = { v = 100 }
	return 10
end
cell.v += replace()
print(held.v, cell.v)

-- a proxy that writes down every access
local function watched(name, inner)
	return setmetatable({}, {
		__index = function(_, k)
			note(name .. ".get " .. tostring(k))
			return inner[k]
		end,
		__newindex = function(_, k, v)
			note(name .. ".set " .. tostring(k) .. "=" .. tostring(v))
			inner[k] = v
		end,
	})
end
local w = watched("w", { hp = 10, bag = watched("bag", { gold = 3 }) })
w.hp -= 4
w.bag.gold *= w.hp
flush("proxy")
w.hp, w.mp = w.mp, w.hp
flush("swap")
w.hp = w.hp or w.mp and w.mp // 4
flush("default")
local hp = w.hp
if hp > 1 and w.bag.gold > hp then
	w.bag.gold -= hp
end
flush("branch", hp)

-- counts kept in upvalues, updated from a loop and from a function called in the same expression
local total, calls = 0, 0
local function tally(k)
	calls += 1
	total += k
	return total
end
total += tally(5)
print(total, calls)
total = total + tally(1) + total
print(total, calls)
for i = 1, 3 do
	total -= tally(i) - i
end
print(total, calls)
