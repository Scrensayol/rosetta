-- coroutines at their edges: values in and out of resume and yield (with nils in the middle),
-- yielding across pcall, wrap as a generic-for iterator, status in every state, close, and
-- errors that kill a coroutine
local co = coroutine.create(function(a, b, ...)
	print("start", a, b, select("#", ...))
	local x, y, z = coroutine.yield(a + b, nil, "mid")
	print("got", x, y, z)
	local packed = table.pack(coroutine.yield())
	print("packed", packed.n, packed[1], packed[3])
	return "done", nil, nil
end)
print(coroutine.status(co))
print(coroutine.resume(co, 1, 2, nil, nil))
print(coroutine.status(co))
print(coroutine.resume(co, "x", nil, "z"))
print(coroutine.resume(co, nil, false, nil))
print(coroutine.status(co))
print(coroutine.resume(co))

-- yields straight through a pcall, and the pcall still catches what comes after
local guarded = coroutine.wrap(function()
	local ok, err = pcall(function()
		local v = coroutine.yield("inside pcall")
		print("resumed with", v)
		error("after the yield", 0)
	end)
	print("pcall gave", ok, err)
	return "out"
end)
print(guarded())
print(guarded(99))

-- wrap as an iterator: a generator that yields pairs, then a filter built on it
local function range(n, step)
	return coroutine.wrap(function()
		for i = 1, n, step do
			coroutine.yield(i, i * i)
		end
	end)
end
for i, sq in range(10, 3) do
	print("range", i, sq)
end

local function evens(gen)
	return coroutine.wrap(function()
		for i, sq in gen do
			if sq % 2 == 0 then
				coroutine.yield(i, sq)
			end
		end
	end)
end
for i, sq in evens(range(8, 1)) do
	print("even", i, sq)
end

-- status from inside, running and isyieldable
local inner
inner = coroutine.create(function()
	print("inside", coroutine.status(inner), coroutine.running() == inner, coroutine.isyieldable())
	coroutine.yield()
end)
coroutine.resume(inner)
print("outside", coroutine.status(inner), coroutine.isyieldable())

-- a coroutine resuming another: the outer one is "normal" while the inner runs
local outer
outer = coroutine.create(function()
	local nested = coroutine.create(function()
		print("outer is", coroutine.status(outer))
		coroutine.yield(1)
	end)
	print(coroutine.resume(nested))
	coroutine.yield(2)
end)
print(coroutine.resume(outer))

-- errors: a dead coroutine stays dead, and wrap rethrows
local bad = coroutine.create(function()
	coroutine.yield("once")
	error({ reason = "kaput" })
end)
print(coroutine.resume(bad))
local ok, e = coroutine.resume(bad)
print(ok, type(e), e.reason, coroutine.status(bad))
print(coroutine.resume(bad))

local w = coroutine.wrap(function()
	error("wrapped failure", 0)
end)
print(pcall(w))

-- close: a suspended coroutine closes cleanly, a dead one with an error reports it
local suspended = coroutine.create(function()
	coroutine.yield()
end)
coroutine.resume(suspended)
print(coroutine.close(suspended), coroutine.status(suspended))
print(coroutine.close(bad))

-- upvalues shared between a coroutine and the code driving it
local shared = 0
local ticker = coroutine.wrap(function()
	while true do
		shared += 1
		if coroutine.yield(shared) == "stop" then
			break
		end
	end
	shared = -shared
	return "stopped"
end)
print(ticker(), ticker(), shared)
shared += 10
print(ticker(), ticker("stop"), shared)
