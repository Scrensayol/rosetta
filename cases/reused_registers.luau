-- registers handed on: a local the compiler can tell is finished gives its register to the next
-- one, under another name and often another type, and captured variables have to survive it
local function stats(list)
	local n = #list
	local label = "n=" .. n
	local parts = { label }
	local sum = 0
	for _, v in list do
		sum += v
	end
	local mean = sum / n
	local text = string.format("%.2f", mean)
	parts[2] = text
	local spread = 0
	for _, v in list do
		local d = v - mean
		spread += d * d
	end
	local root = math.sqrt(spread / n)
	parts[3] = string.format("%.3f", root)
	return table.concat(parts, " ")
end
print(stats({ 1, 2, 3, 4 }), stats({ 5 }))

-- the same register is a counter, then captured, then something else again
local function build()
	local out = {}
	do
		local k = 1
		out[#out + 1] = function()
			k += 1
			return k
		end
		k = 10
	end
	do
		local k = "text"
		out[#out + 1] = function()
			k ..= "!"
			return k
		end
	end
	do
		local first, second = {}, {}
		out[#out + 1] = function()
			first, second = second, first
			first[#first + 1] = #second
			return #first, #second
		end
	end
	local k = out[1]()
	return out, k
end
local fns, k = build()
print(k, fns[1](), fns[2](), fns[2](), fns[3]())
print(fns[3](), fns[1]())

-- a result written to a register a closure already holds
local current = "before"
local function get()
	return current
end
local function swap(v)
	local old = current
	current = v
	return old
end
current = swap("during")
print(current, get())
current = swap("a") .. get()
print(current, get())
local held, reader = 1, nil
reader = function() return held end
held = (function(x)
	local r = reader()
	held = 50
	return x + r
end)(held)
print(held, reader())

-- swaps and rotations through as few registers as there are
local x, y, z = 1, 2, 3
for _ = 1, 4 do
	x, y, z = y, z, x
end
print(x, y, z)
local p, q = { v = 1 }, { v = 2 }
p.v, q.v, p, q = q.v, p.v, q, p
print(p.v, q.v)
local i = 1
local arr = { 10, 20, 30 }
i, arr[i] = i + 1, i * 100
print(i, arr[1], arr[2])

-- arguments worked out while the variables they came from change
local function three(a, b, c)
	return a .. "/" .. b .. "/" .. c
end
local n = 1
local function inc()
	n += 1
	return n
end
print(three(n, inc(), n), three(inc(), n, inc()), n)
