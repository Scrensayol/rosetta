-- errors as values: tables thrown and caught whole, xpcall handlers that read them, rethrown from
-- inside a handler, error levels, error(nil), and pcall's extra results passed straight through
local Err = {}
Err.__index = Err
Err.__tostring = function(e)
	return `Err({e.code}: {e.msg})`
end

local function fail(code, msg)
	error(setmetatable({ code = code, msg = msg }, Err))
end

local function risky(n)
	if n == 0 then
		return "zero", nil, n
	elseif n < 0 then
		fail(n, "negative")
	elseif n > 100 then
		error("too big: " .. n, 0)
	end
	return n * 2, n % 3 == 0, nil
end

for _, n in { 0, 4, 9, -2, 101 } do
	print(n, pcall(risky, n))
end

local caught = {}
local function handler(e)
	if type(e) == "table" then
		caught[#caught + 1] = e.code
		return tostring(e), getmetatable(e) == Err
	end
	return "plain: " .. tostring(e)
end

for _, n in { 3, -7, 500 } do
	print(xpcall(risky, handler, n))
end
print("caught", #caught, caught[1])

-- a handler that itself throws: what xpcall gives back is the handler's problem
local ok, why = xpcall(function()
	fail(1, "inner")
end, function(e)
	error("handler broke on " .. tostring(e), 0)
end)
print(ok, type(why))

-- rethrowing a caught table keeps its identity
local first
local ok2, again = pcall(function()
	local ok3, e = pcall(fail, 42, "deep")
	first = e
	error(e)
end)
print(ok2, again == first, again.code, tostring(again))

-- error levels: 0 adds no position, 1 the thrower's, 2 its caller's
local function lvl(n)
	error("at level " .. n, n)
end
for n = 0, 2 do
	local _, msg = pcall(lvl, n)
	print(n, msg)
end

-- error(nil) and error with no arguments both give nil
print(pcall(error))
print(pcall(error, nil))
print(select("#", pcall(error, nil)))

-- a non-string, non-table error value
print(pcall(error, 12.5))
print(pcall(error, false))

-- an error inside a metamethod surfaces through the operator
local V = setmetatable({}, {
	__add = function(a, b)
		fail(7, "no adding")
	end,
	__index = function(t, k)
		if k == "boom" then
			error({ code = "idx" })
		end
		return k .. "?"
	end,
})
local ok4, e4 = pcall(function()
	return V + 1
end)
print(ok4, tostring(e4))
print(V.hello, pcall(function()
	return V.boom
end))
local _, e5 = pcall(function()
	return V.boom
end)
print(type(e5), e5.code)

-- errors unwinding through nested loops and closures
local log = {}
local function walk(t)
	for i, row in t do
		for j, v in row do
			if v == "x" then
				error({ at = i * 10 + j })
			end
			log[#log + 1] = v
		end
	end
end
local okw, ew = pcall(walk, { { "a", "b" }, { "c", "x", "d" } })
print(okw, ew.at, table.concat(log, ","))
