-- which closures share a variable and which each got their own: loop variables captured in nested
-- loops left by break and continue (each way out closes the iteration's upvalues), locals declared
-- after a capture point, a repeat whose until reads a captured local, and closures that write the
-- variable another one reads. Every closure is called after its loop is gone
local made = {}
local function keep(tag, f)
	made[#made + 1] = { tag, f }
end

for i = 1, 4 do
	local shared = i * 10
	for j = 1, 3 do
		local own = j
		keep(`n{i}.{j}`, function(d)
			own += d
			shared += d
			return own, shared
		end)
		if j == 2 and i % 2 == 0 then
			break
		end
		if (i + j) % 3 == 0 then
			continue
		end
		own += 100
	end
	if i == 3 then
		continue
	end
	shared += 1000
end

local list = { "a", "b", "c", "d" }
for k, v in list do
	local seen = 0
	local tagged
	while true do
		seen += 1
		local step = seen
		if step == 1 then
			tagged = function()
				seen += 1
				return v .. seen .. step
			end
		end
		if seen >= k then
			break
		end
	end
	keep(`g{k}`, tagged)
	keep(`g{k}b`, function()
		return seen, tagged()
	end)
end

local n = 0
repeat
	local r = n * 2
	keep(`r{n}`, function(d)
		r += d or 1
		return r
	end)
	n += 1
until r >= 4 and (function()
	r += 1000
	return true
end)()

-- two closures over one variable, then the variable is captured again after it changed
local function pair()
	local x = 0
	local inc = function()
		x += 1
		return x
	end
	local get = function()
		return x
	end
	x = 50
	local later = function()
		x *= 2
		return x
	end
	return inc, get, later
end
local inc, get, later = pair()
keep("p.inc", inc)
keep("p.get", get)
keep("p.later", later)
local inc2 = pair()
keep("p2.inc", inc2)

for round = 1, 2 do
	for _, entry in made do
		local results = { entry[2](round) }
		for idx, r in results do
			results[idx] = tostring(r)
		end
		print(entry[1], table.concat(results, " "))
	end
end
