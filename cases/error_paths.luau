-- control flow that only exists when something goes wrong: errors thrown from inside every kind of
-- metamethod, from an iterator mid-loop, from an xpcall handler (twice), with values that aren't
-- strings, and the error messages whose wording depends on which operand came first. A decompiler
-- that swaps `a < b` for `b > a` gets the same answers and a different message
local function try(tag, f, ...)
	local results = { pcall(f, ...) }
	for i, r in results do
		results[i] = if type(r) == "table" then `table:{r.code}` else tostring(r)
	end
	print(tag, table.concat(results, " | "))
end

local boom = setmetatable({}, {
	__index = function(_, k)
		if k == "fine" then
			return 1
		end
		error({ code = "index:" .. tostring(k) })
	end,
	__newindex = function(_, k, v)
		error(`newindex {k}={v}`, 0)
	end,
	__call = function(self, a)
		if a == nil then
			error(nil)
		end
		return a * 2
	end,
	__lt = function(a, b)
		error(false)
	end,
	__le = function()
		error(42, 2)
	end,
	__concat = function(a, b)
		error(if type(a) == "table" then "left" else "right", 0)
	end,
	__len = function()
		error(function() end)
	end,
	__unm = function()
		return coroutine.yield(1)
	end,
	__eq = function()
		error("eq", 0)
	end,
	__tostring = function()
		error("tostring", 0)
	end,
})

try("index", function()
	return boom.fine + boom.missing
end)
try("newindex", function()
	boom.x = 5
end)
try("call nil", boom)
try("call", boom, 21)
try("lt", function()
	return boom < boom
end)
try("le", function()
	return boom <= boom
end)
try("concat l", function()
	return boom .. "x"
end)
try("concat r", function()
	return "x" .. boom
end)
try("len", function()
	return type(#boom)
end)
try("unm yield", function()
	return -boom
end)
try("eq", function()
	return boom == setmetatable({}, getmetatable(boom))
end)
try("tostring", tostring, boom)

-- the operand order is in the message
local n, s, nothing, t = 1, "s", nil, {}
try("cmp1", function()
	return n < nothing
end)
try("cmp2", function()
	return nothing < n
end)
try("cmp3", function()
	return n > s
end)
try("cmp4", function()
	return t <= n
end)
try("arith1", function()
	return n + nothing
end)
try("arith2", function()
	return nothing * n
end)
try("arith3", function()
	return -t
end)
try("arith4", function()
	return s .. t
end)
try("idx", function()
	return nothing.field
end)
try("idx2", function()
	return t.a.b
end)
try("call2", function()
	return t.method()
end)
try("self", function()
	return t:method()
end)

-- an iterator that dies half way, an __iter that dies, and the loop's state afterwards
local count = 0
try("iter", function()
	for i, v in
		function(_, i)
			i += 1
			if i > 3 then
				error("iter done at " .. i, 0)
			end
			count += i
			return i, i * i
		end,
		nil,
		0
	do
		count += v
	end
end)
print("count", count)
try("__iter", function()
	for _ in setmetatable({}, {
		__iter = function()
			error({ code = "iter" })
		end,
	}) do
	end
end)

-- handlers: one that errors (twice deep), one that returns several values, one that yields
print("xp1", xpcall(function()
	error("first")
end, function(e)
	error("second")
end))
print("xp2", xpcall(function()
	error({ code = 7 })
end, function(e)
	return e.code, "extra", nil
end))
print("xp3", xpcall(function(a, b)
	return a + b
end, function(e)
	return "unused"
end, 3, 4))
local co = coroutine.wrap(function()
	local ok, a = pcall(function()
		local got = coroutine.yield("from inside pcall")
		error("after resume: " .. got, 0)
	end)
	coroutine.yield(tostring(ok) .. " " .. a)
	return "end"
end)
print("co", co(), co("x"), co())

-- error levels name the caller, and a rethrow keeps the original value
local function check(x)
	if type(x) ~= "number" then
		error("not a number", 2)
	end
	return x
end
try("level", function()
	return check("y")
end)
try("rethrow", function()
	local ok, e = pcall(error, { code = "inner" })
	error(e)
end)
try("assert", assert, false, { code = "assert table" })
try("assert2", assert, nil)
try("assert3", assert, 1, 2, 3)
