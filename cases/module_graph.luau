-- a program in several modules, each compiled, decompiled and recompiled on its own: what one
-- module hands another (state behind closures, a table both sides change, a class and its
-- metatable, a module that's a bare function or a number) has to survive each side being
-- rebuilt without seeing the other. Modules run once, in the order they're first required, and
-- what they print when they load counts too
local log = require("log")
local Stack = require("stack")
local counter = require("counter")
local config = require("config")
local scale = require("scale")

log.say("main", "start", config.name, config.depth)
local s = Stack.new()
for i = 1, 5 do
	s:push(i * counter())
end
log.say("stack", s:size(), s:pop(), s:pop(), s:peek())
log.say("counter", counter(), counter(), require("counter")())
log.say("same", require("stack") == Stack, rawequal(require("log"), log), getmetatable(s) == Stack)
config.depth += 10
log.say("shared", require("deep").depth(), config.depth)
log.say("scale", scale, scale * 2, typeof(scale))
log.say("lines", #log.lines(), log.lines()[1])
local ok, e = pcall(require, "missing")
log.say("missing", ok, e)
local ok2, e2 = pcall(require, "broken")
log.say("broken", ok2, e2)
local ok3, e3 = pcall(require, "broken")
log.say("broken again", ok3, e3)
--- module: log
-- shared by everything: requiring it again gets this same table
local lines = {}
local M = {}
function M.say(...)
	local parts = table.pack(...)
	for i = 1, parts.n do
		parts[i] = tostring(parts[i])
	end
	local line = table.concat(parts, " ")
	lines[#lines + 1] = line
	print(line)
end
function M.lines()
	return lines
end
M.say("log", "loaded", select("#", ...))
return M
--- module: stack
local log = require("log")
local Stack = {}
Stack.__index = Stack
local made = 0
function Stack.new()
	made += 1
	return setmetatable({ items = {}, id = made }, Stack)
end
function Stack:push(v)
	self.items[#self.items + 1] = v
end
function Stack:pop()
	local v = self.items[#self.items]
	self.items[#self.items] = nil
	return v
end
function Stack:peek()
	return self.items[#self.items]
end
function Stack:size()
	return #self.items
end
log.say("stack", "loaded")
return Stack
--- module: counter
-- a module that's a function, with its state where nothing else can reach it
local n = 0
local step = if require("config").depth > 2 then 2 else 1
return function()
	n += step
	return n
end
--- module: config
require("log").say("config", "loaded")
return { name = "graph", depth = 3 }
--- module: deep
-- reaches config through a chain, and sees main's change to it
local chain = require("chain")
return {
	depth = function()
		return chain.config().depth
	end,
}
--- module: chain
local config
return {
	config = function()
		config = config or require("config")
		return config
	end,
}
--- module: scale
local base = 1.5
for _ = 1, 3 do
	base *= 2
end
return base
--- module: broken
require("log").say("broken", "loading")
local t = {}
return t.missing.field
