-- what a function says about itself: its name and its arity are behavior once something reads
-- them. A parameter that's never used still counts, `...` that's never read still makes the
-- function variadic, and the way a function was declared decides the name it carries. At debug
-- level 0 there are no names at all, and that has to come back the same too
local function show(tag, f)
	local name = debug.info(f, "n")
	local params, variadic = debug.info(f, "a")
	print(tag, if name == nil or name == "" then "-" else name, params, variadic)
end

local function plain(a, b, c)
	return a
end
local function unusedvar(x, ...)
	return x
end
local function onlyvar(...)
	return select("#", ...)
end
local function noargs() end
local assigned = function(p, q) end
local M = {}
function M.field(a) end
function M:method(a, b) end
M.anon = function(z) end
M["with space"] = function() end
local nested = {
	deep = {
		fn = function(a, b, c, d) end,
	},
}
local shadow = function(...) end
local function outer()
	local function inner(k) end
	return inner
end

show("plain", plain)
show("unusedvar", unusedvar)
show("onlyvar", onlyvar)
show("noargs", noargs)
show("assigned", assigned)
show("field", M.field)
show("method", M.method)
show("anon", M.anon)
show("space", M["with space"])
show("deep", nested.deep.fn)
show("shadow", shadow)
show("inner", outer())
show("builtin", print)
print("main", debug.info(1, "a"))

-- names a decompiler might "tidy": a local function that's reassigned, one returned from a
-- factory under another name, and a recursive one referring to itself
local function first() end
local second = first
first = function(a) end
show("first", first)
show("second", second)
local function factory(tag)
	local function made(x, y) end
	local alias = function(...) end
	return if tag then made else alias
end
show("made", factory(true))
show("alias", factory(false))
local function fact(n)
	return if n <= 1 then 1 else n * fact(n - 1)
end
show("fact", fact)
print("fact", fact(10))

-- the source a function says it came from, and whether it's a Luau function at all
local function what(f)
	local source, kind = debug.info(f, "s"), if debug.info(f, "l") == -1 then "C" else "Luau"
	return source, kind
end
print("what", what(plain), what(print), what(M.method))
