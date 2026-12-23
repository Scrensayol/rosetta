-- exits the compiler shortens: a jump to a jump goes straight to the end of it, so the ends of
-- nested branches, loops and conditions land in places no block of the source ends
local log = {}
local function note(...)
	log[#log + 1] = table.concat({ ... }, ":")
end
local function flush(tag)
	print(tag, table.concat(log, " "))
	table.clear(log)
end

-- an else that falls out of three ifs and into the loop's next round
local function sieve(list, a, b)
	local kept = 0
	for i, v in list do
		if v % 2 == 0 then
			if v > a then
				if v < b then
					kept += 1
				elseif v == b then
					note("edge", i)
				end
			end
		else
			if v == 7 then
				continue
			end
			if v > b then
				break
			end
			note("odd", v)
		end
	end
	return kept
end
print(sieve({ 2, 7, 4, 6, 3, 8, 10, 1 }, 2, 8), sieve({ 11, 2 }, 0, 9))
flush("sieve")

-- a while whose condition is half in the body, with a continue that has to go through the update
local function scan(text)
	local i, depth, best = 1, 0, 0
	while i <= #text and (depth >= 0 or best > 0) do
		local c = string.byte(text, i)
		i += 1
		if c == 40 then
			depth += 1
			if depth > best then
				best = depth
			end
		elseif c == 41 then
			depth -= 1
			if depth < 0 then
				note("closed early", i)
				if best == 0 then
					return -1
				end
				depth = 0
			end
		elseif c ~= 32 then
			continue
		end
		if i > 40 then
			return best, "long"
		end
	end
	return best, depth
end
print(scan("(a (b) ((c)))"))
print(scan(")("))
print(scan("(()) ) (x (y (z (w"))
print(scan("( ( ( (") )
flush("scan")

-- a repeat inside a for, whose break leaves only the repeat, and whose until reads the body
local function drain(queues)
	local taken = 0
	for q = 1, #queues do
		local queue = queues[q]
		repeat
			local item = table.remove(queue)
			local last = item == "last"
			if item == nil then
				break
			elseif item == "skip" then
				continue
			elseif item == "stop" then
				return taken, q
			end
			taken += 1
		until last or #queue == 0
		note("queue", q, #queue)
	end
	return taken
end
print(drain({ { "a", "b" }, { "x", "last", "y" }, { "skip", "skip" }, {}, { "z" } }))
print(drain({ { "a" }, { "b", "stop", "c" }, { "never" } }))
flush("drain")

-- and/or in every position a jump can land: a branch, a value, a return, an argument
local function pick(a, b, c)
	if (a or b) and not (b and c) or a == c and b ~= nil then
		return a and b or c, (a or b) and c
	elseif not a and (b or not c) then
		return not (a or c), b and not c
	end
	return (a and not b) == (c and true or false), nil
end
for bits = 0, 7 do
	local a, b, c = bits % 2 == 1, bits // 2 % 2 == 1, bits // 4 % 2 == 1
	print(bits, pick(a, b, c))
end

-- the same end reached from a loop, a nested loop and after both
local function find(grid, want)
	local where = "nowhere"
	for y, row in grid do
		for x, v in row do
			if v == want then
				where = x .. "," .. y
				break
			elseif v == "wall" then
				where = "wall"
				break
			end
		end
		if where ~= "nowhere" then
			break
		end
	end
	return where
end
print(find({ { 1, 2 }, { 3, 4 } }, 4), find({ { 1, "wall", 4 } }, 4), find({}, 1))
