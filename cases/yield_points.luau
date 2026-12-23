-- a coroutine that yields in the middle of things: between two arguments, inside a constructor, in
-- a condition, in a metamethod's caller, under pcall, in an iterator. What was worked out before the
-- yield has to stay worked out after it
local yield = coroutine.yield
local function drive(f, ...)
	local co = coroutine.create(f)
	local out = {}
	local sent = table.pack(...)
	for round = 1, 12 do
		local got = table.pack(coroutine.resume(co, table.unpack(sent, 1, sent.n)))
		local words = {}
		for i = 1, got.n do
			words[i] = tostring(got[i])
		end
		out[#out + 1] = table.concat(words, ",")
		if coroutine.status(co) == "dead" then
			break
		end
		sent = table.pack(round * 10)
	end
	print(table.concat(out, " | "))
end

local x = 1
drive(function(start)
	x = start
	local function three(a, b, c)
		return a .. b .. c
	end
	local joined = three(x, yield("arg"), x)
	return joined
end, 5)
drive(function()
	local t = { 1, yield("one"), k = yield("two"), yield("three", "extra") }
	return #t, t[2], t[3], t.k
end)
drive(function()
	local n = 0
	while (yield("cond", n) or 0) < 30 and n < 5 do
		n += 1
	end
	return "done", n
end)
drive(function()
	local ok, a, b = pcall(function()
		local v = yield("in pcall")
		if v > 5 then
			error({ code = v })
		end
		return v
	end)
	return ok, type(a) == "table" and a.code, b
end)
drive(function()
	local sum = 0
	for i, v in coroutine.wrap(function()
		for k = 1, 3 do
			yield(k, k * k)
		end
	end) do
		sum += i * v + (yield("body", i) or 0)
	end
	return sum
end)
drive(function()
	local s = yield("a") .. yield("b") .. (if yield("c") > 20 then "big" else "small")
	return s, (yield("d", "e"))
end)
drive(function(...)
	local first = ...
	return select("#", ...), first, select(2, yield(...))
end, "p", nil, "q")

-- closed while it holds something
local closing = coroutine.create(function()
	local guard = setmetatable({}, { __tostring = function() return "guard" end })
	yield(tostring(guard))
	return "not reached"
end)
print(coroutine.resume(closing))
print(coroutine.close(closing), coroutine.status(closing), pcall(coroutine.wrap(function() error("boom", 0) end)))
