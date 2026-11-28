-- The part of busted's API the library specs use, put in front of every spec.luau. As in
-- busted, the spec's top level only declares; a describe's body runs when the run reaches it,
-- after the tests before it (specs lean on that: a body can read what an earlier test's
-- before_each left behind). Each test runs after its describes' before_each hooks and prints one
-- line. Everything here is a local of the test chunk, so the library never sees any of it
local busted_root = { befores = {}, afters = {}, tests = {} }
local busted_current = busted_root

local function describe(name, body)
	table.insert(busted_current.tests, { describe = name, body = body })
end

local function it(name, body)
	table.insert(busted_current.tests, { name = name, body = body })
end

local function before_each(body)
	table.insert(busted_current.befores, body)
end

local function after_each(body)
	table.insert(busted_current.afters, body)
end

local busted_finally = nil
local function finally(body)
	table.insert(busted_finally, body)
end

local function busted_show(v)
	local kind = type(v)
	if kind == "string" then
		return string.format("%q", v)
	elseif kind == "number" or kind == "boolean" or kind == "nil" then
		return tostring(v)
	end
	-- tables and functions print by kind: their addresses say nothing, and a library's
	-- __tostring is code under test, which only the assertions get to judge
	return kind
end

local function busted_fail(message)
	error(message, 0)
end

local busted_count = 0

local function busted_same(a, b, seen)
	if a == b then
		return true
	end
	if type(a) ~= "table" or type(b) ~= "table" then
		return false
	end
	seen = seen or {}
	if seen[a] == b then
		return true
	end
	seen[a] = b
	for k, v in next, a do
		if not busted_same(v, rawget(b, k), seen) then
			return false
		end
	end
	for k in next, b do
		if rawget(a, k) == nil then
			return false
		end
	end
	return true
end

-- callable like luassert, so specs with their own runner keep using plain assert(...)
local assert = setmetatable({}, { __call = function(_, ...) return assert(...) end })
assert.are = assert
assert.is = assert

function assert.equal(expected, actual)
	busted_count += 1
	if expected ~= actual then
		busted_fail(`expected {busted_show(expected)}, got {busted_show(actual)}`)
	end
end
assert.equals = assert.equal

function assert.same(expected, actual)
	busted_count += 1
	if not busted_same(expected, actual) then
		busted_fail("tables differ")
	end
end

function assert.is_true(v)
	busted_count += 1
	if v ~= true then
		busted_fail(`expected true, got {busted_show(v)}`)
	end
end

function assert.is_false(v)
	busted_count += 1
	if v ~= false then
		busted_fail(`expected false, got {busted_show(v)}`)
	end
end

function assert.is_falsy(v)
	busted_count += 1
	if v then
		busted_fail(`expected a falsy value, got {busted_show(v)}`)
	end
end

function assert.is_nil(v)
	busted_count += 1
	if v ~= nil then
		busted_fail(`expected nil, got {busted_show(v)}`)
	end
end

function assert.not_table(v)
	busted_count += 1
	if type(v) == "table" then
		busted_fail("expected something other than a table")
	end
end

function assert.error(f, ...)
	busted_count += 1
	if pcall(f, ...) then
		busted_fail("expected an error")
	end
end

function assert.not_error(f, ...)
	busted_count += 1
	local ok, err = pcall(f, ...)
	if not ok then
		busted_fail(`expected no error, got {busted_show(err)}`)
	end
end

function assert.truthy(v)
	busted_count += 1
	if not v then
		busted_fail(`expected a truthy value, got {busted_show(v)}`)
	end
end

function assert.not_equal(unexpected, actual)
	busted_count += 1
	if unexpected == actual then
		busted_fail(`expected anything but {busted_show(unexpected)}`)
	end
end

assert.falsy = assert.is_falsy
assert.Nil = assert.is_nil
assert.is_error = assert.error
assert.has_error = assert.error
assert.has = assert

-- spy.on(t, name) wraps t[name] to count its calls; assert.spy(f).was.called(n) checks the count
-- (any number but 0 when n is left out)
local busted_spies = {}
local spy = {}

function spy.on(t, name)
	local original = t[name]
	local state = { calls = 0 }
	local function wrapper(...)
		state.calls += 1
		return original(...)
	end
	busted_spies[wrapper] = state
	t[name] = wrapper
	return wrapper
end

function assert.spy(f)
	local state = busted_spies[f]
	return {
		was = {
			called = function(n)
				busted_count += 1
				if not state then
					busted_fail("not a spy")
				elseif if n == nil then state.calls == 0 else state.calls ~= n then
					busted_fail(`expected {n or "some"} calls, got {state.calls}`)
				end
			end,
		},
	}
end

-- TestEZ's spelling of the same things, for specs written for Roblox: expect(v).to.equal(x),
-- .to.be.ok(), .to.be.a("table"), .to.throw(), .to.be.near(x), with never anywhere in the chain
-- negating it. beforeEach and afterEach are before_each and after_each; itSKIP skips
local beforeEach, afterEach = before_each, after_each
local function itSKIP() end
local function describeSKIP() end

local function expect(value)
	local chain = { negated = false }
	local function check(holds, what)
		busted_count += 1
		if holds == chain.negated then
			busted_fail(`expected {busted_show(value)} {if chain.negated then "not " else ""}{what}`)
		end
	end
	local matchers = {
		equal = function(other)
			check(value == other, `to equal {busted_show(other)}`)
		end,
		ok = function()
			check(value ~= nil, "to be ok")
		end,
		a = function(kind)
			check(typeof(value) == kind, `to be a {kind}`)
		end,
		near = function(other, limit)
			check(math.abs(value - other) <= (limit or 1e-7), `to be near {busted_show(other)}`)
		end,
		throw = function(message)
			local ok, err = pcall(value)
			check(not ok and (message == nil or string.find(tostring(err), message, 1, true) ~= nil), "to throw")
		end,
	}
	matchers.an = matchers.a
	return setmetatable(chain, {
		__index = function(self, key)
			if key == "never" then
				chain.negated = not chain.negated
				return self
			elseif matchers[key] then
				return matchers[key]
			end
			-- to, be, been, have, was, at: words that only read well
			return self
		end,
	})
end

local function busted_run(block, path, outer_befores, outer_afters)
	local befores = table.clone(outer_befores)
	for _, f in block.befores do
		table.insert(befores, f)
	end
	local afters = table.clone(outer_afters)
	for i = #block.afters, 1, -1 do
		table.insert(afters, 1, block.afters[i])
	end
	for _, test in block.tests do
		if test.describe then
			local inner = { befores = {}, afters = {}, tests = {} }
			local outer = busted_current
			busted_current = inner
			test.body()
			busted_current = outer
			busted_run(inner, `{path}{test.describe} / `, befores, afters)
		else
			busted_count = 0
			busted_finally = {}
			local ok, err = pcall(function()
				for _, f in befores do
					f()
				end
				test.body()
			end)
			for _, f in afters do
				pcall(f)
			end
			for _, f in busted_finally do
				pcall(f)
			end
			if ok then
				print("ok", `{path}{test.name}`, busted_count)
			else
				print("FAIL", `{path}{test.name}`, tostring(err))
			end
		end
	end
end
