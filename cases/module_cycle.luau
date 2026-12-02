-- modules that reach for each other: a cycle require catches, a module that requires another
-- only when it's called (and so isn't a cycle), a module that wraps a module, and one that hands
-- out a table it keeps changing after it's returned
local a = require("a")
print("a", a.name, a.partner())
print("b", require("b").name, require("b").ask())
local ok, e = pcall(require, "self_cycle")
print("self", ok, e)
local registry = require("registry")
registry.add("main")
print("registry", #registry.items, table.concat(registry.items, ","), registry.count)
local wrapped = require("wrapper")
print("wrapped", wrapped.add(2, 3), wrapped.calls(), wrapped.add(10, -1), wrapped.calls())
print("tick", registry.tick(), registry.tick(), registry.count)
--- module: a
local M = { name = "a" }
function M.partner()
	-- required here, after both have loaded, so not a cycle
	return require("b").name
end
return M
--- module: b
local a = require("a")
return {
	name = "b",
	ask = function()
		return a.name .. "!" .. a.partner()
	end,
}
--- module: self_cycle
local ok, e = pcall(require, "self_cycle")
print("inner", ok, e)
return { ok = ok }
--- module: registry
local R = { items = {}, count = 0 }
function R.add(name)
	R.items[#R.items + 1] = name
	R.count += 1
end
function R.tick()
	R.count *= 2
	return R.count
end
R.add("registry")
return R
--- module: math2
return {
	add = function(x, y)
		return x + y
	end,
}
--- module: wrapper
local inner = require("math2")
local registry = require("registry")
registry.add("wrapper")
local calls = 0
return setmetatable({
	calls = function()
		return calls
	end,
}, {
	__index = function(_, k)
		local f = inner[k]
		return f and function(...)
			calls += 1
			return f(...)
		end
	end,
})
