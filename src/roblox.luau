--!nolint
-- A deterministic stand-in for Roblox's script environment, loaded before every program (see
-- luau.rs): game and its services, Instances with properties, events and attributes, the task
-- scheduler on a virtual clock that moves in 1/60 s frames, Vector3 (Luau's own vector type, as on
-- Roblox), CFrame, Color3, UDim2, Enum, TweenService, a DataStore, HttpService's JSON, and a
-- fixed story for the program to react to: Player1 is there from the start, Player2 joins at 1 s
-- and leaves at 3 s, E is pressed at 1.5 s and the mouse clicked at 2 s. Nothing in it reads a
-- real clock or a real address, so a program does the same thing every run.
--
-- It isn't Roblox. It's close enough that real Roblox code runs, and the same for the original
-- and a decompile of it, which is all the round trip needs. It returns the hooks luau.rs drives:
-- run (the main chunk, as a thread, then everything it scheduled), dump (the game tree, every
-- property that isn't its default) and the vector type's metatable.
--
-- The program is a Script on the server, where Players.LocalPlayer is nil, unless it asks to be a
-- LocalScript ("--!rosetta-client" near its top), which makes it Player1's. What Roblox does here
-- was checked against Studio, message for message, with a set of 167 probes.

-- luau.rs hands over newobject (a userdata with the metatable given) and the globals, which it
-- installs its own into: getfenv would turn the VM's fast paths off
local newobject, globals, client = ...

local print = print
local tinsert, tremove, tsort, tconcat, tpack, tunpack, tfind, tclone, tfreeze =
	table.insert, table.remove, table.sort, table.concat, table.pack, table.unpack, table.find, table.clone, table.freeze
local cocreate, coresume, costatus, corunning, coyield, coclose, coisyieldable =
	coroutine.create, coroutine.resume, coroutine.status, coroutine.running, coroutine.yield, coroutine.close, coroutine.isyieldable
local setmt, getmt, rawget, rawset, rawequal = setmetatable, getmetatable, rawget, rawset, rawequal
local vcreate = vector.create
local type, typeof, tostring, tonumber, pairs, ipairs, next, select, error, pcall =
	type, typeof, tostring, tonumber, pairs, ipairs, next, select, error, pcall

local FRAME = 1 / 60
-- the scheduler stops after two virtual minutes, whatever is still waiting
local MAX_FRAMES = 60 * 120
-- and a frame-by-frame connection alone keeps it going only until the story's over
local QUIET_AFTER = 60 * 4
local LOCKED = "The metatable is locked"

local hooks = {}

---------------------------------------------------------------------------------------------------
-- userdata with their own __index, the way Roblox's types are, and their type in __type, which
-- Luau's own typeof reads (Vector3, Luau's vector, gets it from the vector metatable below)

local function proxy(kind, index, extra)
	local mt = { __index = index }
	if extra then
		for k, v in extra do
			mt[k] = v
		end
	end
	mt.__type = kind
	mt.__metatable = LOCKED
	return newobject(mt)
end

local kindOf = typeof

-- an error Roblox's own code raises and not Luau's has no script position in front of it
local function fail(message, ...)
	error(string.format(message, ...), 0)
end

-- the key of an index into one of Roblox's types, as its C++ sees it: a string, cut at the first
-- NUL. Called straight from a metamethod, so level 3 is the code doing the indexing
local function keyText(key)
	if type(key) == "number" then
		return tostring(key)
	elseif type(key) ~= "string" then
		error(string.format("invalid argument #2 (string expected, got %s)", kindOf(key)), 3)
	end
	local nul = string.find(key, "\0", 1, true)
	return if nul then string.sub(key, 1, nul - 1) else key
end

-- what a method says when it's called without an argument it needs
local function need(v, n)
	if v == nil then
		fail("Argument %d missing or nil", n)
	end
end

-- Roblox keeps most numbers as 32-bit floats, and they read back as the float they became
local function f32(n)
	return vcreate(n, 0, 0).X
end

---------------------------------------------------------------------------------------------------
-- the scheduler: a virtual clock in whole frames, threads waiting for a frame

local frame = 0
local tasks = {}
local taskSeq = 0
local beatSignals -- RunService's per-frame events, set up below
local internalBeat = {} -- per-frame work of the environment's own (tweens)

local function now()
	return frame / 60
end

local function report(err)
	print("error: " .. tostring(err))
end

local function resumeThread(thread, ...)
	if costatus(thread) ~= "suspended" then
		return
	end
	local ok, err = coresume(thread, ...)
	if not ok then
		report(err)
	end
end

local function schedule(at, thread, args)
	taskSeq += 1
	tinsert(tasks, { at = at, seq = taskSeq, thread = thread, args = args })
end

local function framesFor(seconds)
	seconds = tonumber(seconds) or 0
	if seconds ~= seconds or seconds <= 0 then
		return 0
	end
	if seconds == math.huge then
		return MAX_FRAMES + 1
	end
	return math.ceil(seconds * 60 - 1e-9)
end

local function toThread(f, name)
	if type(f) == "thread" then
		return f
	elseif type(f) == "function" then
		return cocreate(f)
	end
	error(string.format("invalid argument #1 to '%s' (function or thread expected)", name), 3)
end

local function waitFrames(n)
	local thread = corunning()
	if not coisyieldable() then
		error("attempt to yield across metamethod/C-call boundary", 3)
	end
	local start = frame
	schedule(frame + math.max(n, 1), thread, nil)
	coyield()
	return (frame - start) / 60
end

local task = {}
function task.spawn(f, ...)
	local thread = toThread(f, "spawn")
	resumeThread(thread, ...)
	return thread
end
function task.defer(f, ...)
	local thread = toThread(f, "defer")
	schedule(frame, thread, tpack(...))
	return thread
end
function task.delay(seconds, f, ...)
	local thread = toThread(f, "delay")
	schedule(frame + framesFor(seconds), thread, tpack(...))
	return thread
end
function task.wait(seconds)
	return waitFrames(framesFor(seconds))
end
function task.cancel(thread)
	for i = #tasks, 1, -1 do
		if tasks[i].thread == thread then
			tremove(tasks, i)
		end
	end
	if costatus(thread) == "suspended" then
		coclose(thread)
	end
end
function task.synchronize() end
function task.desynchronize() end
tfreeze(task)

local function wait(seconds)
	local elapsed = waitFrames(math.max(framesFor(seconds), 2))
	return elapsed, now()
end
local function delay(seconds, f)
	task.delay(seconds, f)
end
local function spawn(f)
	task.defer(f)
end

local function nextTask(limit)
	local best, at = nil, nil
	for i, t in tasks do
		if t.at <= limit and (best == nil or t.at < tasks[best].at or (t.at == tasks[best].at and t.seq < tasks[best].seq)) then
			best = i
		end
	end
	if best then
		return tremove(tasks, best)
	end
	return nil
end

local function runDue()
	while true do
		local t = nextTask(frame)
		if not t then
			return
		end
		if t.args then
			resumeThread(t.thread, tunpack(t.args, 1, t.args.n))
		elseif type(t.thread) == "function" then
			t.thread()
		else
			resumeThread(t.thread)
		end
	end
end

---------------------------------------------------------------------------------------------------
-- signals and connections

local fireSignal
local signalData = setmt({}, { __mode = "k" })
local connData = setmt({}, { __mode = "k" })

local function disconnect(conn)
	local c = connData[conn]
	if not c or not c.connected then
		return
	end
	c.connected = false
	local list = c.signal.conns
	local i = tfind(list, conn)
	if i then
		tremove(list, i)
	end
end

local connIndex = function(self, key)
	local c = connData[self]
	if key == "Connected" then
		return c.connected
	elseif key == "Disconnect" or key == "disconnect" then
		return disconnect
	end
	fail("%s is not a valid member of RBXScriptConnection", keyText(key))
end

local function connect(signal, fn, once)
	local s = signalData[signal]
	if type(fn) ~= "function" then
		error("Attempt to connect failed: Passed value is not a function", 3)
	end
	local conn = proxy("RBXScriptConnection", connIndex, { __tostring = function() return "Connection" end })
	connData[conn] = { connected = true, fn = fn, once = once, signal = s }
	tinsert(s.conns, conn)
	return conn
end

local signalMethods = {
	Connect = function(self, fn) return connect(self, fn, false) end,
	Once = function(self, fn) return connect(self, fn, true) end,
	ConnectParallel = function(self, fn) return connect(self, fn, false) end,
	Wait = function(self)
		local s = signalData[self]
		local thread = corunning()
		if not coisyieldable() then
			error("attempt to yield across metamethod/C-call boundary", 2)
		end
		tinsert(s.waiting, thread)
		return coyield()
	end,
}
signalMethods.connect = signalMethods.Connect
signalMethods.wait = signalMethods.Wait

local function signalIndex(self, key)
	local m = signalMethods[key]
	if m then
		return m
	end
	fail("%s is not a valid member of RBXScriptSignal", keyText(key))
end

local function newSignal(name)
	local signal = proxy("RBXScriptSignal", signalIndex, { __tostring = function() return "Signal " .. name end })
	signalData[signal] = { conns = {}, waiting = {}, name = name }
	return signal
end

function fireSignal(signal, ...)
	local s = signalData[signal]
	if #s.conns > 0 then
		for _, conn in tclone(s.conns) do
			local c = connData[conn]
			if c.connected then
				if c.once then
					disconnect(conn)
				end
				task.spawn(c.fn, ...)
			end
		end
	end
	if #s.waiting > 0 then
		local waiting = s.waiting
		s.waiting = {}
		for _, thread in waiting do
			resumeThread(thread, ...)
		end
	end
end

local function signalBusy(signal)
	local s = signalData[signal]
	return #s.conns > 0 or #s.waiting > 0
end

local function disconnectAll(signal)
	local s = signalData[signal]
	for _, conn in tclone(s.conns) do
		disconnect(conn)
	end
	s.waiting = {}
end

---------------------------------------------------------------------------------------------------
-- datatypes

local function num(v, default)
	if v == nil then
		return default
	end
	local n = tonumber(v)
	if n == nil then
		error(string.format("number expected, got %s", kindOf(v)), 3)
	end
	return n
end

local function fmtNum(n)
	if n == math.floor(n) and math.abs(n) < 1e15 then
		return string.format("%d", n)
	end
	return string.format("%.6g", n)
end

-- a 32-bit float in the digits that tell it from every other: how a Vector2, a CFrame or a UDim
-- writes its parts
local function fmtFloat(n)
	return string.format("%.9g", n)
end

-- Vector3 is the vector type itself; this is its metatable, for the fields and methods X, Y and
-- Z don't cover
local vmag, vunit, vcross, Vector3
do
local V3 = { __type = "Vector3" }
local function vx(v) return v.X end
function vmag(v)
	return math.sqrt(v.X * v.X + v.Y * v.Y + v.Z * v.Z)
end
function vunit(v)
	local m = vmag(v)
	if m == 0 then
		return vcreate(0 / 0, 0 / 0, 0 / 0)
	end
	return v / m
end
local function vdot(a, b) return a.X * b.X + a.Y * b.Y + a.Z * b.Z end
function vcross(a, b)
	return vcreate(a.Y * b.Z - a.Z * b.Y, a.Z * b.X - a.X * b.Z, a.X * b.Y - a.Y * b.X)
end
local v3methods = {
	Dot = vdot,
	Cross = vcross,
	Lerp = function(a, b, t) return a + (b - a) * t end,
	FuzzyEq = function(a, b, eps)
		eps = eps or 1e-5
		return math.abs(a.X - b.X) <= eps and math.abs(a.Y - b.Y) <= eps and math.abs(a.Z - b.Z) <= eps
	end,
	Max = function(a, b) return vcreate(math.max(a.X, b.X), math.max(a.Y, b.Y), math.max(a.Z, b.Z)) end,
	Min = function(a, b) return vcreate(math.min(a.X, b.X), math.min(a.Y, b.Y), math.min(a.Z, b.Z)) end,
	Abs = function(a) return vcreate(math.abs(a.X), math.abs(a.Y), math.abs(a.Z)) end,
	Floor = function(a) return vcreate(math.floor(a.X), math.floor(a.Y), math.floor(a.Z)) end,
	Ceil = function(a) return vcreate(math.ceil(a.X), math.ceil(a.Y), math.ceil(a.Z)) end,
	Sign = function(a) return vcreate(math.sign(a.X), math.sign(a.Y), math.sign(a.Z)) end,
	Angle = function(a, b)
		local d = vdot(a, b) / (vmag(a) * vmag(b))
		return math.acos(math.clamp(d, -1, 1))
	end,
}
V3.__index = function(v, key)
	-- v.X is the VM's own, but v[k] with k = "X" comes here
	if key == "X" or key == "x" then
		return v.X
	elseif key == "Y" or key == "y" then
		return v.Y
	elseif key == "Z" or key == "z" then
		return v.Z
	elseif key == "Magnitude" or key == "magnitude" then
		return vmag(v)
	elseif key == "Unit" or key == "unit" then
		return vunit(v)
	end
	local m = v3methods[key]
	if m then
		-- a new function every time, as on Roblox: v.Dot ~= v.Dot
		return function(...)
			return m(...)
		end
	end
	fail("%s is not a valid member of Vector3", keyText(key))
end
V3.__newindex = function(_, key)
	fail("%s cannot be assigned to", keyText(key))
end
hooks.vectorMeta = V3

Vector3 = {
	new = function(x, y, z) return vcreate(num(x, 0), num(y, 0), num(z, 0)) end,
	zero = vcreate(0, 0, 0),
	one = vcreate(1, 1, 1),
	xAxis = vcreate(1, 0, 0),
	yAxis = vcreate(0, 1, 0),
	zAxis = vcreate(0, 0, 1),
}
function Vector3.FromNormalId(id)
	local name = tostring(id)
	local map = {
		["Enum.NormalId.Right"] = vcreate(1, 0, 0), ["Enum.NormalId.Left"] = vcreate(-1, 0, 0),
		["Enum.NormalId.Top"] = vcreate(0, 1, 0), ["Enum.NormalId.Bottom"] = vcreate(0, -1, 0),
		["Enum.NormalId.Back"] = vcreate(0, 0, 1), ["Enum.NormalId.Front"] = vcreate(0, 0, -1),
	}
	return map[name] or error("invalid NormalId", 2)
end
function Vector3.FromAxis(axis)
	local name = tostring(axis)
	local map = { ["Enum.Axis.X"] = Vector3.xAxis, ["Enum.Axis.Y"] = Vector3.yAxis, ["Enum.Axis.Z"] = Vector3.zAxis }
	return map[name] or error("invalid Axis", 2)
end
tfreeze(Vector3)

end

-- a value type: a userdata over a frozen table of its fields, with the metamethods its kind has
local valueData = setmt({}, { __mode = "k" })
local function valueType(kind, fields, methods, meta)
	local function index(self, key)
		local d = valueData[self]
		local f = fields[key]
		if f then
			return f(d, self)
		end
		local m = methods[key]
		if m then
			return m
		end
		fail("%s is not a valid member of %s", keyText(key), kind)
	end
	meta.__newindex = function(_, key)
		fail("%s cannot be assigned to", keyText(key))
	end
	-- equal when every part is, unless the type says otherwise
	meta.__eq = meta.__eq or function(a, b)
		local p, q = valueData[a], valueData[b]
		if #p ~= #q then
			return false
		end
		for k = 1, #p do
			if p[k] ~= q[k] then
				return false
			end
		end
		return true
	end
	return function(d)
		local p = proxy(kind, index, meta)
		valueData[p] = d
		return p
	end
end

local function isKind(v, kind)
	return kindOf(v) == kind
end

local function expect(v, kind, what, level)
	if not isKind(v, kind) then
		error(string.format("invalid argument #%s (%s expected, got %s)", what, kind, kindOf(v)), (level or 2) + 1)
	end
	return valueData[v]
end

local v2, Vector2
do
-- Vector2
local makeV2
local v2meta = {}
function v2(x, y) return makeV2({ f32(x), f32(y) }) end
local v2methods = {
	Dot = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] * q[1] + p[2] * q[2] end,
	Cross = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] * q[2] - p[2] * q[1] end,
	Lerp = function(a, b, t) local p, q = valueData[a], valueData[b]; return v2(p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t) end,
	Max = function(a, b) local p, q = valueData[a], valueData[b]; return v2(math.max(p[1], q[1]), math.max(p[2], q[2])) end,
	Min = function(a, b) local p, q = valueData[a], valueData[b]; return v2(math.min(p[1], q[1]), math.min(p[2], q[2])) end,
}
local v2fields = {
	X = function(d) return d[1] end,
	Y = function(d) return d[2] end,
	Magnitude = function(d) return math.sqrt(d[1] * d[1] + d[2] * d[2]) end,
	Unit = function(d)
		local m = math.sqrt(d[1] * d[1] + d[2] * d[2])
		return v2(d[1] / m, d[2] / m)
	end,
}
local function v2parts(v)
	if type(v) == "number" then
		return v, v
	end
	local d = expect(v, "Vector2", "2", 3)
	return d[1], d[2]
end
v2meta.__add = function(a, b) local ax, ay = v2parts(a); local bx, by = v2parts(b); return v2(ax + bx, ay + by) end
v2meta.__sub = function(a, b) local ax, ay = v2parts(a); local bx, by = v2parts(b); return v2(ax - bx, ay - by) end
v2meta.__mul = function(a, b) local ax, ay = v2parts(a); local bx, by = v2parts(b); return v2(ax * bx, ay * by) end
v2meta.__div = function(a, b) local ax, ay = v2parts(a); local bx, by = v2parts(b); return v2(ax / bx, ay / by) end
v2meta.__unm = function(a) local d = valueData[a]; return v2(-d[1], -d[2]) end
v2meta.__eq = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] == q[1] and p[2] == q[2] end
v2meta.__tostring = function(a) local d = valueData[a]; return fmtFloat(d[1]) .. ", " .. fmtFloat(d[2]) end
makeV2 = valueType("Vector2", v2fields, v2methods, v2meta)
Vector2 = tfreeze({
	new = function(x, y) return v2(num(x, 0), num(y, 0)) end,
	zero = v2(0, 0),
	one = v2(1, 1),
	xAxis = v2(1, 0),
	yAxis = v2(0, 1),
})

end

local cf, cfMul, cfPoint, cfVector, cfInverse, CFrame
do
-- CFrame: a position and a rotation matrix, {x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22}
local makeCF
function cf(x, y, z, a, b, c, d, e, f, g, h, i)
	return makeCF({ f32(x), f32(y), f32(z), f32(a), f32(b), f32(c), f32(d), f32(e), f32(f), f32(g), f32(h), f32(i) })
end
function cfMul(p, q)
	local x, y, z, a, b, c, d, e, f, g, h, i = tunpack(p)
	local X, Y, Z, A, B, C, D, E, F, G, H, I = tunpack(q)
	return cf(
		a * X + b * Y + c * Z + x, d * X + e * Y + f * Z + y, g * X + h * Y + i * Z + z,
		a * A + b * D + c * G, a * B + b * E + c * H, a * C + b * F + c * I,
		d * A + e * D + f * G, d * B + e * E + f * H, d * C + e * F + f * I,
		g * A + h * D + i * G, g * B + h * E + i * H, g * C + h * F + i * I
	)
end
function cfPoint(p, v)
	local x, y, z, a, b, c, d, e, f, g, h, i = tunpack(p)
	return vcreate(a * v.X + b * v.Y + c * v.Z + x, d * v.X + e * v.Y + f * v.Z + y, g * v.X + h * v.Y + i * v.Z + z)
end
function cfVector(p, v)
	local _, _, _, a, b, c, d, e, f, g, h, i = tunpack(p)
	return vcreate(a * v.X + b * v.Y + c * v.Z, d * v.X + e * v.Y + f * v.Z, g * v.X + h * v.Y + i * v.Z)
end
function cfInverse(p)
	local x, y, z, a, b, c, d, e, f, g, h, i = tunpack(p)
	-- the rotation is orthonormal: its inverse is its transpose
	return cf(
		-(a * x + d * y + g * z), -(b * x + e * y + h * z), -(c * x + f * y + i * z),
		a, d, g, b, e, h, c, f, i
	)
end
local function toQuat(p)
	local _, _, _, m00, m01, m02, m10, m11, m12, m20, m21, m22 = tunpack(p)
	local trace = m00 + m11 + m22
	if trace > 0 then
		local s = math.sqrt(1 + trace) * 2
		return (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, s / 4
	elseif m00 > m11 and m00 > m22 then
		local s = math.sqrt(1 + m00 - m11 - m22) * 2
		return s / 4, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s
	elseif m11 > m22 then
		local s = math.sqrt(1 + m11 - m00 - m22) * 2
		return (m01 + m10) / s, s / 4, (m12 + m21) / s, (m02 - m20) / s
	end
	local s = math.sqrt(1 + m22 - m00 - m11) * 2
	return (m02 + m20) / s, (m12 + m21) / s, s / 4, (m10 - m01) / s
end
local function fromQuat(x, y, z, qx, qy, qz, qw)
	local n = math.sqrt(qx * qx + qy * qy + qz * qz + qw * qw)
	if n == 0 then
		return cf(x, y, z, 1, 0, 0, 0, 1, 0, 0, 0, 1)
	end
	qx, qy, qz, qw = qx / n, qy / n, qz / n, qw / n
	return cf(
		x, y, z,
		1 - 2 * (qy * qy + qz * qz), 2 * (qx * qy - qz * qw), 2 * (qx * qz + qy * qw),
		2 * (qx * qy + qz * qw), 1 - 2 * (qx * qx + qz * qz), 2 * (qy * qz - qx * qw),
		2 * (qx * qz - qy * qw), 2 * (qy * qz + qx * qw), 1 - 2 * (qx * qx + qy * qy)
	)
end
local function rotX(t) local c, s = math.cos(t), math.sin(t); return { 0, 0, 0, 1, 0, 0, 0, c, -s, 0, s, c } end
local function rotY(t) local c, s = math.cos(t), math.sin(t); return { 0, 0, 0, c, 0, s, 0, 1, 0, -s, 0, c } end
local function rotZ(t) local c, s = math.cos(t), math.sin(t); return { 0, 0, 0, c, -s, 0, s, c, 0, 0, 0, 1 } end
local function lookAt(at, target, up)
	up = up or vcreate(0, 1, 0)
	local look = vunit(target - at)
	local right = vcross(look, up)
	if vmag(right) < 1e-9 then
		right = vcross(look, vcreate(0, 0, 1))
	end
	right = vunit(right)
	local top = vcross(right, look)
	return cf(at.X, at.Y, at.Z, right.X, top.X, -look.X, right.Y, top.Y, -look.Y, right.Z, top.Z, -look.Z)
end
local cfFields = {
	Position = function(d) return vcreate(d[1], d[2], d[3]) end,
	p = function(d) return vcreate(d[1], d[2], d[3]) end,
	X = function(d) return d[1] end,
	Y = function(d) return d[2] end,
	Z = function(d) return d[3] end,
	LookVector = function(d) return vcreate(-d[6], -d[9], -d[12]) end,
	RightVector = function(d) return vcreate(d[4], d[7], d[10]) end,
	UpVector = function(d) return vcreate(d[5], d[8], d[11]) end,
	XVector = function(d) return vcreate(d[4], d[7], d[10]) end,
	YVector = function(d) return vcreate(d[5], d[8], d[11]) end,
	ZVector = function(d) return vcreate(d[6], d[9], d[12]) end,
	Rotation = function(d) return cf(0, 0, 0, tunpack(d, 4, 12)) end,
}
local cfMethods = {}
function cfMethods.Inverse(self) return cfInverse(valueData[self]) end
function cfMethods.ToWorldSpace(self, other) return cfMul(valueData[self], expect(other, "CFrame", "1")) end
function cfMethods.ToObjectSpace(self, other) return cfMul(valueData[cfInverse(valueData[self])], expect(other, "CFrame", "1")) end
function cfMethods.PointToWorldSpace(self, v) return cfPoint(valueData[self], v) end
function cfMethods.PointToObjectSpace(self, v) return cfPoint(valueData[cfInverse(valueData[self])], v) end
function cfMethods.VectorToWorldSpace(self, v) return cfVector(valueData[self], v) end
function cfMethods.VectorToObjectSpace(self, v) return cfVector(valueData[cfInverse(valueData[self])], v) end
function cfMethods.GetComponents(self) return tunpack(valueData[self]) end
cfMethods.components = cfMethods.GetComponents
function cfMethods.ToEulerAnglesXYZ(self)
	local d = valueData[self]
	local m02 = math.clamp(d[6], -1, 1)
	local ry = math.asin(m02)
	local rx = math.atan2(-d[9], d[12])
	local rz = math.atan2(-d[5], d[4])
	return rx, ry, rz
end
function cfMethods.ToEulerAnglesYXZ(self)
	local d = valueData[self]
	local rx = math.asin(-math.clamp(d[9], -1, 1))
	local ry = math.atan2(d[6], d[12])
	local rz = math.atan2(d[7], d[8])
	return rx, ry, rz
end
cfMethods.ToOrientation = cfMethods.ToEulerAnglesYXZ
function cfMethods.ToAxisAngle(self)
	local qx, qy, qz, qw = toQuat(valueData[self])
	local angle = 2 * math.acos(math.clamp(qw, -1, 1))
	local s = math.sqrt(math.max(0, 1 - qw * qw))
	if s < 1e-9 then
		return vcreate(1, 0, 0), 0
	end
	return vcreate(qx / s, qy / s, qz / s), angle
end
function cfMethods.Lerp(self, goal, t)
	local p, q = valueData[self], expect(goal, "CFrame", "1")
	local ax, ay, az, aw = toQuat(p)
	local bx, by, bz, bw = toQuat(q)
	local dot = ax * bx + ay * by + az * bz + aw * bw
	if dot < 0 then
		bx, by, bz, bw, dot = -bx, -by, -bz, -bw, -dot
	end
	local wa, wb
	if dot > 0.9995 then
		wa, wb = 1 - t, t
	else
		local theta = math.acos(dot)
		local s = math.sin(theta)
		wa, wb = math.sin((1 - t) * theta) / s, math.sin(t * theta) / s
	end
	return fromQuat(
		p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t, p[3] + (q[3] - p[3]) * t,
		ax * wa + bx * wb, ay * wa + by * wb, az * wa + bz * wb, aw * wa + bw * wb
	)
end
function cfMethods.FuzzyEq(self, other, eps)
	local p, q = valueData[self], valueData[other]
	eps = eps or 1e-5
	for k = 1, 12 do
		if math.abs(p[k] - q[k]) > eps then
			return false
		end
	end
	return true
end
local cfMeta = {}
cfMeta.__mul = function(a, b)
	local p = expect(a, "CFrame", "1", 2)
	if isKind(b, "CFrame") then
		return cfMul(p, valueData[b])
	elseif kindOf(b) == "Vector3" then
		return cfPoint(p, b)
	end
	error(string.format("invalid argument #2 (CFrame or Vector3 expected, got %s)", kindOf(b)), 2)
end
cfMeta.__add = function(a, b)
	local p = expect(a, "CFrame", "1", 2)
	if kindOf(b) ~= "Vector3" then
		error(string.format("invalid argument #2 (Vector3 expected, got %s)", kindOf(b)), 2)
	end
	return cf(p[1] + b.X, p[2] + b.Y, p[3] + b.Z, tunpack(p, 4, 12))
end
cfMeta.__sub = function(a, b)
	local p = expect(a, "CFrame", "1", 2)
	if kindOf(b) ~= "Vector3" then
		error(string.format("invalid argument #2 (Vector3 expected, got %s)", kindOf(b)), 2)
	end
	return cf(p[1] - b.X, p[2] - b.Y, p[3] - b.Z, tunpack(p, 4, 12))
end
cfMeta.__eq = function(a, b)
	local p, q = valueData[a], valueData[b]
	for k = 1, 12 do
		if p[k] ~= q[k] then
			return false
		end
	end
	return true
end
cfMeta.__tostring = function(a)
	local parts = {}
	for k, v in valueData[a] do
		parts[k] = fmtFloat(v)
	end
	return tconcat(parts, ", ")
end
makeCF = valueType("CFrame", cfFields, cfMethods, cfMeta)
local function fromRot(r, x, y, z)
	return cf(x or 0, y or 0, z or 0, tunpack(r, 4, 12))
end
CFrame = {}
CFrame.identity = cf(0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
function CFrame.new(...)
	local n = select("#", ...)
	local a, b, c = ...
	if n == 0 then
		return CFrame.identity
	elseif n == 1 then
		return cf(a.X, a.Y, a.Z, 1, 0, 0, 0, 1, 0, 0, 0, 1)
	elseif n == 2 then
		return lookAt(a, b)
	elseif n == 3 then
		return cf(num(a), num(b), num(c), 1, 0, 0, 0, 1, 0, 0, 0, 1)
	elseif n == 7 then
		local x, y, z, qx, qy, qz, qw = ...
		return fromQuat(x, y, z, qx, qy, qz, qw)
	elseif n == 12 then
		return cf(...)
	end
	error("Invalid number of arguments: " .. n, 2)
end
function CFrame.lookAt(at, target, up) return lookAt(at, target, up) end
function CFrame.fromEulerAnglesXYZ(rx, ry, rz)
	local m = valueData[cfMul(valueData[cfMul(rotX(rx), rotY(ry))], rotZ(rz))]
	return fromRot(m)
end
CFrame.Angles = CFrame.fromEulerAnglesXYZ
function CFrame.fromEulerAnglesYXZ(rx, ry, rz)
	local m = valueData[cfMul(valueData[cfMul(rotY(ry), rotX(rx))], rotZ(rz))]
	return fromRot(m)
end
CFrame.fromOrientation = CFrame.fromEulerAnglesYXZ
function CFrame.fromAxisAngle(axis, angle)
	local u = vunit(axis)
	local s = math.sin(angle / 2)
	return fromQuat(0, 0, 0, u.X * s, u.Y * s, u.Z * s, math.cos(angle / 2))
end
function CFrame.fromMatrix(pos, vx, vy, vz)
	vz = vz or vcross(vx, vy)
	return cf(pos.X, pos.Y, pos.Z, vx.X, vy.X, vz.X, vx.Y, vy.Y, vz.Y, vx.Z, vy.Z, vz.Z)
end
tfreeze(CFrame)

end

local color, Color3
do
-- Color3
local makeColor
function color(r, g, b) return makeColor({ f32(r), f32(g), f32(b) }) end
local function toHSV(r, g, b)
	local max, min = math.max(r, g, b), math.min(r, g, b)
	local d = max - min
	local h = 0
	if d > 0 then
		if max == r then
			h = ((g - b) / d) % 6
		elseif max == g then
			h = (b - r) / d + 2
		else
			h = (r - g) / d + 4
		end
		h /= 6
	end
	return h, if max == 0 then 0 else d / max, max
end
local colorMethods = {
	Lerp = function(a, b, t)
		local p, q = valueData[a], expect(b, "Color3", "1")
		return color(p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t, p[3] + (q[3] - p[3]) * t)
	end,
	ToHSV = function(a) return toHSV(tunpack(valueData[a])) end,
	ToHex = function(a)
		local d = valueData[a]
		return string.format("%02x%02x%02x", math.clamp(math.floor(d[1] * 255 + 0.5), 0, 255), math.clamp(math.floor(d[2] * 255 + 0.5), 0, 255), math.clamp(math.floor(d[3] * 255 + 0.5), 0, 255))
	end,
}
local colorFields = {
	R = function(d) return d[1] end, G = function(d) return d[2] end, B = function(d) return d[3] end,
	r = function(d) return d[1] end, g = function(d) return d[2] end, b = function(d) return d[3] end,
}
makeColor = valueType("Color3", colorFields, colorMethods, {
	__eq = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] == q[1] and p[2] == q[2] and p[3] == q[3] end,
	__tostring = function(a) local d = valueData[a]; return fmtNum(d[1]) .. ", " .. fmtNum(d[2]) .. ", " .. fmtNum(d[3]) end,
})
Color3 = {}
function Color3.new(r, g, b) return color(num(r, 0), num(g, 0), num(b, 0)) end
function Color3.fromRGB(r, g, b) return color(num(r, 0) / 255, num(g, 0) / 255, num(b, 0) / 255) end
function Color3.fromHSV(h, s, v)
	h, s, v = num(h), num(s), num(v)
	local i = math.floor(h * 6)
	local f = h * 6 - i
	local p, q, t = v * (1 - s), v * (1 - f * s), v * (1 - (1 - f) * s)
	i %= 6
	if i == 0 then return color(v, t, p) elseif i == 1 then return color(q, v, p) elseif i == 2 then return color(p, v, t)
	elseif i == 3 then return color(p, q, v) elseif i == 4 then return color(t, p, v) end
	return color(v, p, q)
end
function Color3.toHSV(c) return toHSV(tunpack(valueData[c])) end
function Color3.fromHex(hex)
	hex = string.gsub(hex, "^#", "")
	local r, g, b = tonumber(string.sub(hex, 1, 2), 16), tonumber(string.sub(hex, 3, 4), 16), tonumber(string.sub(hex, 5, 6), 16)
	if not (r and g and b) then
		error("Unable to convert characters to hex value", 2)
	end
	return color(r / 255, g / 255, b / 255)
end
tfreeze(Color3)

end

local udim, udim2, UDim, UDim2
do
-- UDim and UDim2
local makeUDim, makeUDim2
function udim(s, o) return makeUDim({ f32(s), o }) end
function udim2(xs, xo, ys, yo) return makeUDim2({ f32(xs), xo, f32(ys), yo }) end
makeUDim = valueType("UDim", {
	Scale = function(d) return d[1] end,
	Offset = function(d) return d[2] end,
}, {}, {
	__add = function(a, b) local p, q = valueData[a], valueData[b]; return udim(p[1] + q[1], p[2] + q[2]) end,
	__sub = function(a, b) local p, q = valueData[a], valueData[b]; return udim(p[1] - q[1], p[2] - q[2]) end,
	__eq = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] == q[1] and p[2] == q[2] end,
	__tostring = function(a) local d = valueData[a]; return fmtFloat(d[1]) .. ", " .. fmtFloat(d[2]) end,
})
makeUDim2 = valueType("UDim2", {
	X = function(d) return udim(d[1], d[2]) end,
	Y = function(d) return udim(d[3], d[4]) end,
	Width = function(d) return udim(d[1], d[2]) end,
	Height = function(d) return udim(d[3], d[4]) end,
}, {
	Lerp = function(a, b, t)
		local p, q = valueData[a], expect(b, "UDim2", "1")
		return udim2(p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t, p[3] + (q[3] - p[3]) * t, p[4] + (q[4] - p[4]) * t)
	end,
}, {
	__add = function(a, b) local p, q = valueData[a], valueData[b]; return udim2(p[1] + q[1], p[2] + q[2], p[3] + q[3], p[4] + q[4]) end,
	__sub = function(a, b) local p, q = valueData[a], valueData[b]; return udim2(p[1] - q[1], p[2] - q[2], p[3] - q[3], p[4] - q[4]) end,
	__eq = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] == q[1] and p[2] == q[2] and p[3] == q[3] and p[4] == q[4] end,
	__tostring = function(a)
		local d = valueData[a]
		return "{" .. fmtFloat(d[1]) .. ", " .. fmtFloat(d[2]) .. "}, {" .. fmtFloat(d[3]) .. ", " .. fmtFloat(d[4]) .. "}"
	end,
})
UDim = tfreeze({ new = function(s, o) return udim(num(s, 0), num(o, 0)) end })
UDim2 = tfreeze({
	new = function(a, b, c, d)
		if isKind(a, "UDim") then
			local x, y = valueData[a], valueData[b]
			return udim2(x[1], x[2], y[1], y[2])
		end
		return udim2(num(a, 0), num(b, 0), num(c, 0), num(d, 0))
	end,
	fromScale = function(x, y) return udim2(num(x, 0), 0, num(y, 0), 0) end,
	fromOffset = function(x, y) return udim2(0, num(x, 0), 0, num(y, 0)) end,
})

end

local NumberRange
do
-- NumberRange
local makeRange = valueType("NumberRange", {
	Min = function(d) return d[1] end,
	Max = function(d) return d[2] end,
}, {}, {
	__eq = function(a, b) local p, q = valueData[a], valueData[b]; return p[1] == q[1] and p[2] == q[2] end,
	__tostring = function(a) local d = valueData[a]; return fmtNum(d[1]) .. " " .. fmtNum(d[2]) .. " " end,
})
NumberRange = tfreeze({
	new = function(min, max)
		min = num(min)
		max = num(max, min)
		if max < min then
			fail("NumberRange: invalid range")
		end
		return makeRange({ f32(min), f32(max) })
	end,
})

end

---------------------------------------------------------------------------------------------------
-- Enum

local enumItemData, Enum, enumItem, coerceEnum
do
local ENUMS = {
	KeyCode = { "Unknown", 0, "Backspace", 8, "Tab", 9, "Return", 13, "Escape", 27, "Space", 32, "Zero", 48, "One", 49, "Two", 50, "Three", 51, "Four", 52, "Five", 53, "Six", 54, "Seven", 55, "Eight", 56, "Nine", 57,
		"A", 97, "B", 98, "C", 99, "D", 100, "E", 101, "F", 102, "G", 103, "H", 104, "I", 105, "J", 106, "K", 107, "L", 108, "M", 109, "N", 110, "O", 111, "P", 112, "Q", 113, "R", 114, "S", 115, "T", 116, "U", 117, "V", 118, "W", 119, "X", 120, "Y", 121, "Z", 122,
		"Up", 273, "Down", 274, "Right", 275, "Left", 276, "F1", 282, "F2", 283, "F3", 284, "LeftShift", 304, "RightShift", 303, "LeftControl", 306, "RightControl", 305, "LeftAlt", 308, "ButtonA", 1000, "ButtonB", 1001, "ButtonX", 1002, "ButtonY", 1003 },
	UserInputType = { "MouseButton1", 0, "MouseButton2", 1, "MouseButton3", 2, "MouseWheel", 3, "MouseMovement", 4, "Touch", 7, "Keyboard", 8, "Focus", 9, "Accelerometer", 10, "Gyro", 11, "Gamepad1", 12, "TextInput", 20, "None", 25 },
	UserInputState = { "Begin", 0, "Change", 1, "End", 2, "Cancel", 3, "None", 4 },
	EasingStyle = { "Linear", 0, "Sine", 1, "Back", 2, "Quad", 3, "Quart", 4, "Quint", 5, "Bounce", 6, "Elastic", 7, "Exponential", 8, "Circular", 9, "Cubic", 10 },
	EasingDirection = { "In", 0, "Out", 1, "InOut", 2 },
	PlaybackState = { "Begin", 0, "Delayed", 1, "Playing", 2, "Paused", 3, "Completed", 4, "Cancelled", 5 },
	Material = { "Plastic", 256, "SmoothPlastic", 272, "Neon", 288, "Wood", 512, "WoodPlanks", 528, "Marble", 784, "Slate", 800, "Concrete", 816, "Granite", 832, "Brick", 848, "Pebble", 864, "Cobblestone", 880, "Metal", 1088, "DiamondPlate", 1056, "Foil", 1072, "CorrodedMetal", 1040, "Grass", 1280, "Sand", 1296, "Fabric", 1312, "Ice", 1536, "Glass", 1568, "ForceField", 1584 },
	PartType = { "Ball", 0, "Block", 1, "Cylinder", 2, "Wedge", 3 },
	HumanoidStateType = { "FallingDown", 0, "Ragdoll", 1, "GettingUp", 2, "Jumping", 3, "Swimming", 4, "Freefall", 5, "Flying", 6, "Landed", 7, "Running", 8, "Climbing", 12, "Seated", 13, "PlatformStanding", 14, "Dead", 15, "Physics", 16, "None", 18 },
	SortOrder = { "Name", 0, "Custom", 1, "LayoutOrder", 2 },
	FillDirection = { "Horizontal", 0, "Vertical", 1 },
	HorizontalAlignment = { "Center", 0, "Left", 1, "Right", 2 },
	VerticalAlignment = { "Center", 0, "Top", 1, "Bottom", 2 },
	TextXAlignment = { "Left", 0, "Right", 1, "Center", 2 },
	TextYAlignment = { "Top", 0, "Center", 1, "Bottom", 2 },
	Font = { "Legacy", 0, "Arial", 1, "ArialBold", 2, "SourceSans", 3, "SourceSansBold", 4, "Gotham", 17, "GothamBold", 18, "GothamMedium", 19, "Code", 16, "FredokaOne", 32 },
	Axis = { "X", 0, "Y", 1, "Z", 2 },
	FontWeight = { "Thin", 100, "ExtraLight", 200, "Light", 300, "Regular", 400, "Medium", 500, "SemiBold", 600, "Bold", 700, "ExtraBold", 800, "Heavy", 900 },
	FontStyle = { "Normal", 0, "Italic", 1 },
	NormalId = { "Right", 0, "Top", 1, "Back", 2, "Left", 3, "Bottom", 4, "Front", 5 },
	RaycastFilterType = { "Exclude", 0, "Include", 1 },
	ZIndexBehavior = { "Global", 0, "Sibling", 1 },
	ScaleType = { "Stretch", 0, "Slice", 1, "Tile", 2, "Fit", 3, "Crop", 4 },
	AutomaticSize = { "None", 0, "X", 1, "Y", 2, "XY", 3 },
	ThumbnailType = { "HeadShot", 0, "AvatarBust", 1, "AvatarThumbnail", 2 },
	ThumbnailSize = { "Size48x48", 0, "Size180x180", 1, "Size420x420", 2, "Size60x60", 3, "Size100x100", 4, "Size150x150", 5, "Size352x352", 6 },
	MembershipType = { "None", 0, "BuildersClub", 1, "TurboBuildersClub", 2, "OutrageousBuildersClub", 3, "Premium", 4 },
	CameraType = { "Fixed", 0, "Attach", 1, "Watch", 2, "Track", 3, "Follow", 4, "Custom", 5, "Scriptable", 6, "Orbital", 7 },
	ActuatorType = { "None", 0, "Motor", 1, "Servo", 2 },
	AnimationPriority = { "Idle", 0, "Movement", 1, "Action", 2, "Action2", 3, "Action3", 4, "Action4", 5, "Core", 1000 },
}

enumItemData = setmt({}, { __mode = "k" })
local enumTypes = {}
local enumTypeData = setmt({}, { __mode = "k" })

local function itemIndex(self, key)
	local d = enumItemData[self]
	if key == "Name" then
		return d.name
	elseif key == "Value" then
		return d.value
	elseif key == "EnumType" then
		return d.enum
	elseif key == "IsA" then
		return function(_, name) return enumTypeData[d.enum].name == name end
	end
	fail("%s is not a valid member of \"Enum.%s.%s\"", keyText(key), enumTypeData[d.enum].name, d.name)
end

for name, list in ENUMS do
	local items, order = {}, {}
	local enumType
	enumType = proxy("Enum", function(_, key)
		if key == "GetEnumItems" then
			return function()
				return tclone(order)
			end
		elseif key == "FromName" then
			return function(_, n) return items[n] end
		elseif key == "FromValue" then
			return function(_, v)
				for _, item in order do
					if enumItemData[item].value == v then
						return item
					end
				end
				return nil
			end
		end
		local item = items[key]
		if item == nil then
			fail("%s is not a valid member of \"Enum.%s\"", keyText(key), name)
		end
		return item
	end, { __tostring = function() return name end })
	enumTypeData[enumType] = { name = name, items = items }
	for k = 1, #list, 2 do
		local itemName = list[k]
		local item = proxy("EnumItem", itemIndex, { __tostring = function() return "Enum." .. name .. "." .. itemName end })
		enumItemData[item] = { name = itemName, value = list[k + 1], enum = enumType }
		items[itemName] = item
		tinsert(order, item)
	end
	enumTypes[name] = enumType
end

Enum = proxy("Enums", function(_, key)
	if key == "GetEnums" then
		return function()
			local names = {}
			for name in enumTypes do
				tinsert(names, name)
			end
			tsort(names)
			local out = {}
			for _, name in names do
				tinsert(out, enumTypes[name])
			end
			return out
		end
	end
	local e = enumTypes[key]
	if e == nil then
		fail("%s is not a valid member of \"Enum\"", keyText(key))
	end
	return e
end, { __tostring = function() return "Enums" end })

function enumItem(enumName, name)
	return enumTypeData[enumTypes[enumName]].items[name]
end

-- an enum property takes the item, its name or its value
function coerceEnum(enumName, v)
	local e = enumTypes[enumName]
	if kindOf(v) == "EnumItem" and enumItemData[v].enum == e then
		return v
	elseif type(v) == "string" then
		return enumTypeData[e].items[v]
	elseif type(v) == "number" then
		for _, item in enumTypeData[e].items do
			if enumItemData[item].value == v then
				return item
			end
		end
	end
	return nil
end

end

-- TweenInfo
local tweenInfoData = setmt({}, { __mode = "k" })
local TweenInfo = tfreeze({
	new = function(time, style, direction, repeatCount, reverses, delayTime)
		local d = {
			Time = num(time, 1),
			EasingStyle = style or enumItem("EasingStyle", "Quad"),
			EasingDirection = direction or enumItem("EasingDirection", "Out"),
			RepeatCount = num(repeatCount, 0),
			Reverses = not not reverses,
			DelayTime = num(delayTime, 0),
		}
		local info = proxy("TweenInfo", function(_, key)
			local v = d[key]
			if v == nil then
				fail("%s is not a valid member of TweenInfo", keyText(key))
			end
			return v
		end, {
			__tostring = function()
				return string.format("Time:%s DelayTime:%s RepeatCount:%s Reverses:%s EasingDirection:%s EasingStyle:%s",
					fmtNum(d.Time), fmtNum(d.DelayTime), fmtNum(d.RepeatCount), tostring(d.Reverses), enumItemData[d.EasingDirection].name, enumItemData[d.EasingStyle].name)
			end,
		})
		tweenInfoData[info] = d
		return info
	end,
})

local Random
do
-- Random: xorshift32, so a seed gives the same numbers forever
local randomData = setmt({}, { __mode = "k" })
local makeRandom
local function nextRandom(state)
	local x = state.x
	x = bit32.bxor(x, bit32.lshift(x, 13))
	x = bit32.bxor(x, bit32.rshift(x, 17))
	x = bit32.bxor(x, bit32.lshift(x, 5))
	state.x = x
	return x / 4294967296
end
local randomMethods = {
	NextNumber = function(self, min, max)
		local u = nextRandom(randomData[self])
		min, max = num(min, 0), num(max, 1)
		return min + (max - min) * u
	end,
	NextInteger = function(self, min, max)
		min, max = num(min), num(max)
		if max < min then
			error("invalid argument #2 to 'NextInteger' (interval is empty)", 2)
		end
		local u = nextRandom(randomData[self])
		return min + math.floor(u * (max - min + 1))
	end,
	NextUnitVector = function(self)
		local s = randomData[self]
		local z = nextRandom(s) * 2 - 1
		local t = nextRandom(s) * 2 * math.pi
		local r = math.sqrt(1 - z * z)
		return vcreate(r * math.cos(t), r * math.sin(t), z)
	end,
	Shuffle = function(self, t)
		local s = randomData[self]
		for i = #t, 2, -1 do
			local j = 1 + math.floor(nextRandom(s) * i)
			t[i], t[j] = t[j], t[i]
		end
	end,
	Clone = function(self) return makeRandom(randomData[self].x) end,
}
function makeRandom(x)
	local r = proxy("Random", function(_, key)
		local m = randomMethods[key]
		if m == nil then
			fail("%s is not a valid member of Random", keyText(key))
		end
		return m
	end, { __tostring = function() return "Random" end })
	randomData[r] = { x = x }
	return r
end
Random = tfreeze({
	new = function(seed)
		local x = bit32.band(math.floor(num(seed, 0)) % 4294967296, 0xFFFFFFFF)
		if x == 0 then
			x = 0x9E3779B9
		end
		local r = makeRandom(x)
		for _ = 1, 4 do
			nextRandom(randomData[r])
		end
		return r
	end,
})

end

local brickColor, nearestBrickColor, brickColorValue
local types = {} -- the types below by name, for the globals
do
-- BrickColor: the best known of the palette, by number, name and 8-bit color
local PALETTE = {
	{ 1, "White", 242, 243, 243 }, { 2, "Grey", 161, 165, 162 }, { 3, "Light yellow", 249, 233, 153 }, { 5, "Brick yellow", 215, 197, 154 },
	{ 9, "Light reddish violet", 232, 186, 200 }, { 11, "Pastel Blue", 128, 187, 219 }, { 18, "Nougat", 204, 142, 105 },
	{ 21, "Bright red", 196, 40, 28 }, { 23, "Bright blue", 13, 105, 172 }, { 24, "Bright yellow", 245, 205, 48 },
	{ 25, "Earth orange", 98, 71, 50 }, { 26, "Black", 27, 42, 53 }, { 27, "Dark grey", 109, 110, 108 }, { 28, "Dark green", 40, 127, 71 },
	{ 29, "Medium green", 161, 196, 140 }, { 37, "Bright green", 75, 151, 75 }, { 38, "Dark orange", 160, 95, 53 },
	{ 102, "Medium blue", 110, 153, 202 }, { 104, "Bright violet", 107, 50, 124 }, { 106, "Bright orange", 218, 133, 65 },
	{ 107, "Bright bluish green", 0, 143, 156 }, { 192, "Reddish brown", 105, 64, 40 }, { 194, "Medium stone grey", 163, 162, 165 },
	{ 199, "Dark stone grey", 99, 95, 98 }, { 208, "Light stone grey", 229, 228, 223 }, { 1001, "Institutional white", 248, 248, 248 },
	{ 1002, "Mid gray", 205, 205, 205 }, { 1003, "Really black", 17, 17, 17 }, { 1004, "Really red", 255, 0, 0 },
	{ 1009, "New Yeller", 255, 255, 0 }, { 1010, "Really blue", 0, 0, 255 }, { 1019, "Toothpaste", 0, 255, 255 },
	{ 1020, "Lime green", 0, 255, 0 }, { 1032, "Hot pink", 255, 0, 191 },
}
local byNumber, byName = {}, {}
local make = valueType("BrickColor", {
	Number = function(d) return d[1] end,
	Name = function(d) return d[2] end,
	Color = function(d) return color(d[3] / 255, d[4] / 255, d[5] / 255) end,
	r = function(d) return f32(d[3] / 255) end, g = function(d) return f32(d[4] / 255) end, b = function(d) return f32(d[5] / 255) end,
}, {}, { __tostring = function(a) return valueData[a][2] end })
for _, entry in PALETTE do
	local b = make(entry)
	byNumber[entry[1]], byName[entry[2]] = b, b
end
function brickColor(number) return byNumber[number] or byNumber[194] end
function brickColorValue(b) local d = valueData[b]; return color(d[3] / 255, d[4] / 255, d[5] / 255) end
function nearestBrickColor(c)
	local r, g, b = tunpack(valueData[c])
	local best, distance = nil, math.huge
	for _, entry in PALETTE do
		local x, y, z = r * 255 - entry[3], g * 255 - entry[4], b * 255 - entry[5]
		local far = x * x + y * y + z * z
		if far < distance then
			best, distance = entry[1], far
		end
	end
	return byNumber[best]
end
types.BrickColor = {
	new = function(a, b, c)
		if type(a) == "string" then
			-- a name it doesn't know is Medium stone grey
			return byName[a] or byNumber[194]
		elseif isKind(a, "Color3") then
			return nearestBrickColor(a)
		elseif b ~= nil then
			return nearestBrickColor(color(num(a), num(b), num(c)))
		end
		return brickColor(num(a, 194))
	end,
	palette = function(index) return byNumber[PALETTE[num(index) % #PALETTE + 1][1]] end,
	White = function() return byNumber[1] end, Gray = function() return byNumber[194] end, DarkGray = function() return byNumber[199] end,
	Black = function() return byNumber[26] end, Red = function() return byNumber[21] end, Yellow = function() return byNumber[24] end,
	Green = function() return byNumber[28] end, Blue = function() return byNumber[23] end,
}

-- NumberSequence and ColorSequence, and their keypoints
local function sequence(name, valueKind, check)
	local keypoint = name .. "Keypoint"
	local isColor = valueKind == "Color3"
	local function text(v)
		if isColor then
			local d = valueData[v]
			return fmtNum(d[1]) .. " " .. fmtNum(d[2]) .. " " .. fmtNum(d[3])
		end
		return fmtNum(v)
	end
	local makeKeypoint = valueType(keypoint, {
		Time = function(d) return d[1] end, Value = function(d) return d[2] end,
		Envelope = if isColor then nil else function(d) return d[3] end,
	}, {}, { __tostring = function(a) local d = valueData[a]; return fmtNum(d[1]) .. " " .. text(d[2]) .. " " .. fmtNum(d[3]) .. " " end })
	local makeSequence = valueType(name, { Keypoints = function(d) return tclone(d) end }, {}, {
		__tostring = function(a)
			local parts = {}
			for k, point in valueData[a] do
				parts[k] = tostring(point)
			end
			return tconcat(parts)
		end,
	})
	local function value(v)
		if kindOf(v) ~= valueKind then
			error(string.format("%s expected, got %s", valueKind, kindOf(v)), 3)
		end
		return if isColor then v else f32(v)
	end
	types[keypoint] = { new = function(time, v, envelope) return makeKeypoint({ f32(num(time)), value(v), f32(num(envelope, 0)) }) end }
	types[name] = {
		new = function(a, b)
			if type(a) ~= "table" then
				return makeSequence({ makeKeypoint({ 0, value(a), 0 }), makeKeypoint({ 1, value(if b == nil then a else b), 0 }) })
			end
			if #a < 2 then
				fail("%s: requires at least 2 keypoints", name)
			end
			local last = -1
			for k, point in ipairs(a) do
				local d = expect(point, keypoint, "1")
				if d[1] < last then
					fail("%s: all time values must be increasing", name)
				end
				last = d[1]
			end
			if valueData[a[1]][1] ~= 0 then
				fail("%s must start at time=0.0", name)
			elseif last ~= 1 then
				fail("%s must end at time=1.0", name)
			end
			return makeSequence(tclone(a))
		end,
	}
end
sequence("NumberSequence", "number")
sequence("ColorSequence", "Color3")

-- Rect, Region3 and Ray
local makeRect = valueType("Rect", {
	Min = function(d) return v2(d[1], d[2]) end, Max = function(d) return v2(d[3], d[4]) end,
	Width = function(d) return d[3] - d[1] end, Height = function(d) return d[4] - d[2] end,
}, {}, { __tostring = function(a) local d = valueData[a]; return fmtFloat(d[1]) .. ", " .. fmtFloat(d[2]) .. ", " .. fmtFloat(d[3]) .. ", " .. fmtFloat(d[4]) end })
types.Rect = {
	new = function(a, b, c, d)
		if isKind(a, "Vector2") then
			local p, q = valueData[a], expect(b, "Vector2", "2")
			return makeRect({ p[1], p[2], q[1], q[2] })
		end
		return makeRect({ f32(num(a, 0)), f32(num(b, 0)), f32(num(c, 0)), f32(num(d, 0)) })
	end,
}
local makeRegion
makeRegion = valueType("Region3", {
	CFrame = function(d) local c = (d[1] + d[2]) / 2; return cf(c.X, c.Y, c.Z, 1, 0, 0, 0, 1, 0, 0, 0, 1) end,
	Size = function(d) return d[2] - d[1] end,
}, {
	ExpandToGrid = function(self, resolution)
		local d = valueData[self]
		local function snap(v, f) return vcreate(f(v.X / resolution), f(v.Y / resolution), f(v.Z / resolution)) * resolution end
		return makeRegion({ snap(d[1], math.floor), snap(d[2], math.ceil) })
	end,
}, { __tostring = function(a) return tostring(a.CFrame) .. "; " .. tostring(a.Size) end })
types.Region3 = { new = function(min, max) return makeRegion({ min, max }) end }
local makeRay
local function closest(d, point)
	local along = vunit(d[2])
	local t = (point.X - d[1].X) * along.X + (point.Y - d[1].Y) * along.Y + (point.Z - d[1].Z) * along.Z
	return d[1] + along * math.max(t, 0)
end
makeRay = valueType("Ray", {
	Origin = function(d) return d[1] end, Direction = function(d) return d[2] end,
	Unit = function(d) return makeRay({ d[1], vunit(d[2]) }) end,
}, {
	ClosestPoint = function(self, point) return closest(valueData[self], point) end,
	Distance = function(self, point) return vmag(point - closest(valueData[self], point)) end,
}, { __tostring = function(a) local d = valueData[a]; return "{" .. tostring(d[1]) .. "}, {" .. tostring(d[2]) .. "}" end })
types.Ray = { new = function(origin, direction) return makeRay({ origin or vcreate(0, 0, 0), direction or vcreate(0, 0, 0) }) end }

-- PhysicalProperties: a material's own, or the numbers given
local PHYSICAL = { Plastic = { 0.7, 0.3, 0.5, 1, 1 }, Wood = { 0.35, 0.48, 0.2, 1, 1 }, Metal = { 7.85, 0.4, 0.25, 1, 1 }, Ice = { 0.919, 0.02, 0.15, 3, 1 } }
local makePhysical = valueType("PhysicalProperties", {
	Density = function(d) return d[1] end, Friction = function(d) return d[2] end, Elasticity = function(d) return d[3] end,
	FrictionWeight = function(d) return d[4] end, ElasticityWeight = function(d) return d[5] end,
}, {}, {
	__tostring = function(a)
		local parts = {}
		for k, v in valueData[a] do
			parts[k] = fmtNum(v)
		end
		return tconcat(parts, ", ")
	end,
})
types.PhysicalProperties = {
	new = function(a, friction, elasticity, frictionWeight, elasticityWeight)
		local d = if kindOf(a) == "EnumItem"
			then PHYSICAL[enumItemData[a].name] or PHYSICAL.Plastic
			else { num(a), num(friction), num(elasticity), num(frictionWeight, 1), num(elasticityWeight, 1) }
		local out = {}
		for k, v in d do
			out[k] = f32(v)
		end
		return makePhysical(out)
	end,
}

-- Font
local makeFont = valueType("Font", {
	Family = function(d) return d[1] end, Weight = function(d) return d[2] end, Style = function(d) return d[3] end,
	Bold = function(d) return enumItemData[d[2]].value >= 600 end,
}, {}, {
	__tostring = function(a)
		local d = valueData[a]
		return string.format("Font { Family = %s, Weight = %s, Style = %s }", d[1], enumItemData[d[2]].name, enumItemData[d[3]].name)
	end,
})
local function font(family, weight, style)
	return makeFont({ family, weight or enumItem("FontWeight", "Regular"), style or enumItem("FontStyle", "Normal") })
end
types.Font = {
	new = font,
	fromName = function(name, weight, style) return font("rbxasset://fonts/families/" .. name .. ".json", weight, style) end,
	fromId = function(id, weight, style) return font("rbxassetid://" .. string.format("%d", id), weight, style) end,
	fromEnum = function(item)
		local name, bold = string.gsub(enumItemData[item].name, "Bold$", "")
		return font("rbxasset://fonts/families/" .. name .. ".json", if bold > 0 then enumItem("FontWeight", "Bold") else nil)
	end,
}

-- Vector3int16 and Vector2int16: whole numbers that wrap at 16 bits
local function int16(n)
	n = math.modf(num(n, 0))
	return (n + 32768) % 65536 - 32768
end
for _, size in { 2, 3 } do
	local name = "Vector" .. size .. "int16"
	local make
	local fields = {
		X = function(d) return d[1] end, Y = function(d) return d[2] end,
		Z = if size == 3 then function(d) return d[3] end else nil,
	}
	local function each(f)
		return function(a, b)
			local p, q = valueData[a], if type(b) == "number" then { b, b, b } else valueData[b]
			local out = {}
			for k = 1, size do
				out[k] = int16(f(p[k], q[k]))
			end
			return make(out)
		end
	end
	make = valueType(name, fields, {}, {
		__add = each(function(x, y) return x + y end), __sub = each(function(x, y) return x - y end),
		__mul = each(function(x, y) return x * y end), __div = each(function(x, y) return x / y end),
		__tostring = function(a) return tconcat(valueData[a], ", ") end,
	})
	types[name] = {
		new = function(x, y, z)
			return make(if size == 3 then { int16(x), int16(y), int16(z) } else { int16(x), int16(y) })
		end,
	}
end

-- DateTime, in UTC: there's no local time zone here to differ by
local date, time = os.date, os.time
local makeDate = valueType("DateTime", {
	UnixTimestamp = function(d) return math.floor(d[1] / 1000) end,
	UnixTimestampMillis = function(d) return d[1] end,
}, {
	ToIsoDate = function(self) return date("!%Y-%m-%dT%H:%M:%SZ", math.floor(valueData[self][1] / 1000)) end,
	ToUniversalTime = function(self)
		local ms = valueData[self][1]
		local t = date("!*t", math.floor(ms / 1000))
		return { Year = t.year, Month = t.month, Day = t.day, Hour = t.hour, Minute = t.min, Second = t.sec, Millisecond = ms % 1000 }
	end,
}, { __tostring = function(a) return string.format("%d", valueData[a][1]) end })
types.DateTime = {
	now = function() return makeDate({ math.floor((1700000000 + now()) * 1000) }) end,
	fromUnixTimestamp = function(seconds) return makeDate({ math.floor(num(seconds) * 1000) }) end,
	fromUnixTimestampMillis = function(ms) return makeDate({ math.floor(num(ms)) }) end,
	fromUniversalTime = function(year, month, day, hour, minute, second, ms)
		local seconds = time({ year = num(year, 1970), month = num(month, 1), day = num(day, 1), hour = num(hour, 0), min = num(minute, 0), sec = num(second, 0) })
		return makeDate({ seconds * 1000 + num(ms, 0) })
	end,
	fromIsoDate = function(text)
		local y, mo, d, h, mi, s = string.match(text, "^(%d%d%d%d)-(%d%d)-(%d%d)T(%d%d):(%d%d):(%d%d)")
		if not y then
			return nil
		end
		return makeDate({ time({ year = tonumber(y), month = tonumber(mo), day = tonumber(d), hour = tonumber(h), min = tonumber(mi), sec = tonumber(s) }) * 1000 })
	end,
}
for _, t in types do
	tfreeze(t)
end

end

---------------------------------------------------------------------------------------------------
-- Instances

-- a property: its default, and the kind of value it takes ("bool", "number" for a 32-bit float,
-- "double", "int", "string", "Vector3", "CFrame", "Color3", "UDim2", "UDim", "Vector2", "Instance",
-- "Enum:<name>", "any")
local function P(default, kind, readonly)
	if kind == "number" and default ~= nil then
		default = f32(default)
	end
	return { default = default, kind = kind, readonly = readonly }
end

local classes = {}
local function class(name, super, props, methods, events, flags)
	local c = { name = name, super = super and classes[super], props = props or {}, methods = methods or {}, events = events or {}, flags = flags or {} }
	classes[name] = c
	return c
end

local instData = setmt({}, { __mode = "k" })
local instIndex, instNewindex, instTostring
local newInstance

local function lookup(c, field, key)
	while c do
		local v = c[field][key]
		if v ~= nil then
			return v
		end
		c = c.super
	end
	return nil
end

local function isA(c, name)
	while c do
		if c.name == name then
			return true
		end
		c = c.super
	end
	return false
end

local function fullName(inst)
	local parts = {}
	local d = instData[inst]
	while d and d.class.name ~= "DataModel" do
		tinsert(parts, 1, d.props.Name)
		d = d.parent and instData[d.parent]
	end
	return tconcat(parts, ".")
end

local function instError(inst, key)
	local d = instData[inst]
	fail("%s is not a valid member of %s \"%s\"", tostring(key), d.class.name, fullName(inst))
end

local function signalOf(inst, name)
	local d = instData[inst]
	local s = d.signals[name]
	if s == nil then
		s = newSignal(name)
		d.signals[name] = s
	end
	return s
end

local function fire(inst, name, ...)
	local s = instData[inst].signals[name]
	if s then
		fireSignal(s, ...)
	end
end

local function getProp(inst, key)
	local d = instData[inst]
	local v = d.props[key]
	if v == nil and not d.nils[key] then
		local spec = lookup(d.class, "props", key)
		return spec and spec.default
	end
	return v
end

local function descendants(inst, out)
	for _, child in instData[inst].children do
		tinsert(out, child)
		descendants(child, out)
	end
	return out
end

local function isAncestor(a, b)
	local d = instData[b]
	local p = d.parent
	while p do
		if p == a then
			return true
		end
		p = instData[p].parent
	end
	return false
end

local valuesEqual

local function coerce(key, spec, v)
	local kind = spec.kind
	local function bad()
		fail("Unable to assign property %s. %s expected, got %s", key, if string.sub(kind, 1, 5) == "Enum:" then "EnumItem" else kind, kindOf(v))
	end
	if kind == "any" then
		return v
	elseif kind == "bool" then
		-- anything goes, by whether it's true
		return not not v
	elseif kind == "number" or kind == "double" or kind == "int" then
		-- and what isn't a number is 0
		local n = tonumber(v) or 0
		return if kind == "int" then math.round(n) elseif kind == "number" then f32(n) else n
	elseif kind == "string" then
		if type(v) == "number" then
			return tostring(v)
		elseif type(v) ~= "string" then
			bad()
		end
		return v
	elseif kind == "Instance" then
		if v ~= nil and kindOf(v) ~= "Instance" then bad() end
		return v
	elseif string.sub(kind, 1, 5) == "Enum:" then
		local enumName = string.sub(kind, 6)
		local item = coerceEnum(enumName, v)
		if item == nil then
			if type(v) == "string" or type(v) == "number" then
				fail("Unable to assign property %s. Invalid value %s for enum %s", key, if type(v) == "string" then '"' .. v .. '"' else tostring(v), enumName)
			end
			bad()
		end
		return item
	elseif kind == "function" then
		if v ~= nil and type(v) ~= "function" then bad() end
		return v
	end
	if not isKind(v, kind) then bad() end
	return v
end

local reparent
local moveTags -- keeps CollectionService's lists as instances come into the game and leave it

local function setProp(inst, key, v, level, quiet)
	local d = instData[inst]
	local spec = lookup(d.class, "props", key)
	if spec == nil then
		if lookup(d.class, "methods", key) or lookup(d.class, "events", key) then
			fail("%s cannot be assigned to", tostring(key))
		end
		instError(inst, key)
	end
	if spec.readonly and not quiet then
		fail("Unable to assign property %s. Property is read only", key)
	end
	if key == "Parent" then
		return reparent(inst, v, level + 1)
	end
	v = coerce(key, spec, v)
	local setter = lookup(d.class, "flags", "set:" .. key)
	if setter then
		v = setter(inst, v)
	end
	local old = getProp(inst, key)
	if valuesEqual(old, v) then
		return
	end
	if v == nil then
		d.nils[key] = true
		d.props[key] = nil
	else
		d.nils[key] = nil
		d.props[key] = v
	end
	local after = lookup(d.class, "flags", "after:" .. key)
	if after then
		after(inst, v, old)
	end
	-- a value object's Changed is only about its Value, and passes it
	if not isA(d.class, "ValueBase") then
		fire(inst, "Changed", key)
	elseif key == "Value" then
		fire(inst, "Changed", v)
	end
	local ps = d.propSignals[key]
	if ps then
		fireSignal(ps)
	end
end

function reparent(inst, parent, level)
	local d = instData[inst]
	if parent ~= nil and kindOf(parent) ~= "Instance" then
		error(string.format("invalid argument #3 (Instance expected, got %s)", kindOf(parent)), level + 1)
	end
	if d.locked then
		fail("The Parent property of %s is locked, current parent: NULL, new parent %s", d.props.Name, if parent then instData[parent].props.Name else "NULL")
	end
	if d.class.flags.service then
		fail("Unable to change %s's Parent", d.props.Name)
	end
	if parent == d.parent then
		return
	end
	if parent == inst then
		fail("Attempt to set %s as its own parent", fullName(inst))
	elseif parent and isAncestor(inst, parent) then
		fail("Attempt to set parent of %s to %s would result in circular reference", fullName(inst), fullName(parent))
	end
	local old = d.parent
	local below = descendants(inst, {})
	if old then
		-- DescendantRemoving comes first, with everything still in place
		local a = old
		while a do
			fire(a, "DescendantRemoving", inst)
			for _, x in below do
				fire(a, "DescendantRemoving", x)
			end
			a = instData[a].parent
		end
		local siblings = instData[old].children
		local i = tfind(siblings, inst)
		if i then
			tremove(siblings, i)
		end
	end
	d.parent = parent
	if parent then
		tinsert(instData[parent].children, inst)
	end
	moveTags(inst, below)
	if old then
		fire(old, "ChildRemoved", inst)
	end
	fire(inst, "AncestryChanged", inst, parent)
	for _, x in below do
		fire(x, "AncestryChanged", inst, parent)
	end
	if not isA(d.class, "ValueBase") then
		fire(inst, "Changed", "Parent")
	end
	local ps = d.propSignals.Parent
	if ps then
		fireSignal(ps)
	end
	if parent then
		fire(parent, "ChildAdded", inst)
		local a = parent
		while a do
			fire(a, "DescendantAdded", inst)
			for _, x in below do
				fire(a, "DescendantAdded", x)
			end
			a = instData[a].parent
		end
		local waiting = instData[parent].childWaiters
		if waiting then
			for i = #waiting, 1, -1 do
				local w = waiting[i]
				if w.name == d.props.Name then
					tremove(waiting, i)
					resumeThread(w.thread, inst)
				end
			end
		end
	end
end

local function destroy(inst)
	local d = instData[inst]
	if d.destroyed then
		return
	end
	fire(inst, "Destroying")
	if d.parent then
		reparent(inst, nil, 2)
	end
	d.destroyed = true
	d.locked = true
	for _, child in tclone(d.children) do
		destroy(child)
	end
	for _, s in d.signals do
		disconnectAll(s)
	end
	for _, s in d.propSignals do
		disconnectAll(s)
	end
end

local function copyInstance(inst, copies)
	local d = instData[inst]
	if d.class.flags.service or getProp(inst, "Archivable") == false then
		return nil
	end
	local copy = newInstance(d.class.name)
	local c = instData[copy]
	copies[inst] = copy
	for k, v in d.props do
		c.props[k] = v
	end
	for k, v in d.nils do
		c.nils[k] = v
	end
	for k, v in d.attributes do
		c.attributes[k] = v
	end
	for _, tag in d.tags do
		tinsert(c.tags, tag)
	end
	for _, child in d.children do
		local cc = copyInstance(child, copies)
		if cc then
			instData[cc].parent = copy
			tinsert(c.children, cc)
		end
	end
	return copy
end

local function cloneInstance(inst)
	local copies = {}
	local copy = copyInstance(inst, copies)
	-- what pointed at an instance that was copied too (a PrimaryPart, an ObjectValue's Value)
	-- points at its copy
	for _, c in copies do
		local props = instData[c].props
		for k, v in props do
			if kindOf(v) == "Instance" and copies[v] then
				props[k] = copies[v]
			end
		end
	end
	return copy
end

local ATTRIBUTE_KINDS = { boolean = true, number = true, string = true, Vector3 = true, Vector2 = true, CFrame = true, Color3 = true, UDim = true, UDim2 = true, EnumItem = true, NumberRange = true, BrickColor = true, NumberSequence = true, ColorSequence = true, Rect = true, Font = true }

local collectionAdded, collectionRemoved = {}, {}
local tagged = {}

-- CollectionService only knows instances that are in the game
local function inGame(inst)
	while instData[inst].parent do
		inst = instData[inst].parent
	end
	return instData[inst].class.name == "DataModel"
end

local function enterTag(inst, tag)
	tagged[tag] = tagged[tag] or {}
	tinsert(tagged[tag], inst)
	if collectionAdded[tag] then
		fireSignal(collectionAdded[tag], inst)
	end
end

local function leaveTag(inst, tag)
	local list = tagged[tag]
	local i = list and tfind(list, inst)
	if i then
		tremove(list, i)
		if collectionRemoved[tag] then
			fireSignal(collectionRemoved[tag], inst)
		end
	end
end

function moveTags(inst, below)
	local inside
	local function move(x)
		local tags = instData[x].tags
		if #tags == 0 then
			return
		end
		if inside == nil then
			inside = inGame(inst)
		end
		for _, tag in tclone(tags) do
			local list = tagged[tag]
			local listed = list ~= nil and tfind(list, x) ~= nil
			if inside and not listed then
				enterTag(x, tag)
			elseif listed and not inside then
				leaveTag(x, tag)
			end
		end
	end
	move(inst)
	for _, x in below do
		move(x)
	end
end

local function addTag(inst, tag)
	local d = instData[inst]
	tag = tostring(tag)
	if tfind(d.tags, tag) then
		return
	end
	tinsert(d.tags, tag)
	if inGame(inst) then
		enterTag(inst, tag)
	end
end

local function removeTag(inst, tag)
	local d = instData[inst]
	local i = tfind(d.tags, tag)
	if not i then
		return
	end
	tremove(d.tags, i)
	leaveTag(inst, tag)
end

local function findChild(inst, name, recursive)
	for _, child in instData[inst].children do
		if instData[child].props.Name == name then
			return child
		end
	end
	if recursive then
		for _, child in instData[inst].children do
			local found = findChild(child, name, true)
			if found then
				return found
			end
		end
	end
	return nil
end

local function pivotOf(inst)
	local d = instData[inst]
	if isA(d.class, "BasePart") then
		return getProp(inst, "CFrame")
	end
	local primary = getProp(inst, "PrimaryPart")
	if primary then
		return getProp(primary, "CFrame")
	end
	for _, part in descendants(inst, {}) do
		if isA(instData[part].class, "BasePart") then
			return getProp(part, "CFrame")
		end
	end
	return CFrame.identity
end

local Players -- the Players service, set up below

class("Instance", nil, {
	Name = P("Instance", "string"),
	Parent = P(nil, "Instance"),
	ClassName = P("Instance", "string", true),
	Archivable = P(true, "bool"),
}, {
	IsA = function(self, name) need(name, 1) return isA(instData[self].class, name) end,
	FindFirstChild = function(self, name, recursive) need(name, 1) return findChild(self, name, recursive) end,
	FindFirstChildOfClass = function(self, name)
		need(name, 1)
		for _, child in instData[self].children do
			if instData[child].class.name == name then
				return child
			end
		end
		return nil
	end,
	FindFirstChildWhichIsA = function(self, name, recursive)
		need(name, 1)
		local list = if recursive then descendants(self, {}) else instData[self].children
		for _, child in list do
			if isA(instData[child].class, name) then
				return child
			end
		end
		return nil
	end,
	FindFirstAncestor = function(self, name)
		need(name, 1)
		local p = instData[self].parent
		while p do
			if instData[p].props.Name == name then
				return p
			end
			p = instData[p].parent
		end
		return nil
	end,
	FindFirstAncestorOfClass = function(self, name)
		need(name, 1)
		local p = instData[self].parent
		while p do
			if instData[p].class.name == name then
				return p
			end
			p = instData[p].parent
		end
		return nil
	end,
	FindFirstAncestorWhichIsA = function(self, name)
		need(name, 1)
		local p = instData[self].parent
		while p do
			if isA(instData[p].class, name) then
				return p
			end
			p = instData[p].parent
		end
		return nil
	end,
	GetChildren = function(self) return tclone(instData[self].children) end,
	GetDescendants = function(self) return descendants(self, {}) end,
	IsDescendantOf = function(self, other) return isAncestor(other, self) end,
	IsAncestorOf = function(self, other) return isAncestor(self, other) end,
	GetFullName = function(self) return fullName(self) end,
	Destroy = function(self) destroy(self) end,
	Remove = function(self) reparent(self, nil, 2) end,
	ClearAllChildren = function(self)
		for _, child in tclone(instData[self].children) do
			destroy(child)
		end
	end,
	Clone = function(self) return cloneInstance(self) end,
	WaitForChild = function(self, name, timeout)
		need(name, 1)
		local found = findChild(self, name)
		if found then
			return found
		end
		local d = instData[self]
		d.childWaiters = d.childWaiters or {}
		local thread = corunning()
		if not coisyieldable() then
			error("attempt to yield across metamethod/C-call boundary", 2)
		end
		local waiter = { name = name, thread = thread }
		tinsert(d.childWaiters, waiter)
		if timeout then
			task.delay(timeout, function()
				local i = tfind(d.childWaiters, waiter)
				if i then
					tremove(d.childWaiters, i)
					resumeThread(thread, nil)
				end
			end)
		else
			-- what Roblox says about a wait that may never end
			task.delay(5, function()
				if tfind(d.childWaiters, waiter) then
					print(string.format("warn: Infinite yield possible on '%s:WaitForChild(\"%s\")'", fullName(self), tostring(name)))
				end
			end)
		end
		return coyield()
	end,
	GetPropertyChangedSignal = function(self, key)
		local d = instData[self]
		need(key, 1)
		if lookup(d.class, "props", key) == nil then
			fail("%s is not a valid property name.", tostring(key))
		end
		local s = d.propSignals[key]
		if s == nil then
			s = newSignal(key)
			d.propSignals[key] = s
		end
		return s
	end,
	SetAttribute = function(self, name, value)
		local d = instData[self]
		need(name, 1)
		name = tostring(name)
		local illegal = string.match(name, "[^%w_%.%-/]")
		if illegal then
			fail("Attribute name contains illegal character '%s' (\"%s\")", illegal, name)
		elseif #name == 0 or #name > 100 then
			fail("Attribute name must be 1 to 100 characters long")
		elseif string.sub(name, 1, 3) == "RBX" then
			fail("Attempt to assign attribute %s. CoreScript permission required", name)
		end
		if value ~= nil and not ATTRIBUTE_KINDS[kindOf(value)] then
			local kind = kindOf(value)
			if kind == "table" then
				kind = if #value > 0 or next(value) == nil then "Array" else "Dictionary"
			end
			fail("%s is not a supported attribute type", kind)
		end
		if valuesEqual(d.attributes[name], value) then
			return
		end
		d.attributes[name] = value
		fire(self, "AttributeChanged", name)
		local s = d.attrSignals[name]
		if s then
			fireSignal(s)
		end
	end,
	GetAttribute = function(self, name) return instData[self].attributes[name] end,
	GetAttributes = function(self) return tclone(instData[self].attributes) end,
	GetAttributeChangedSignal = function(self, name)
		local d = instData[self]
		local s = d.attrSignals[name]
		if s == nil then
			s = newSignal(name)
			d.attrSignals[name] = s
		end
		return s
	end,
	AddTag = function(self, tag) addTag(self, tag) end,
	RemoveTag = function(self, tag) removeTag(self, tag) end,
	HasTag = function(self, tag) return tfind(instData[self].tags, tag) ~= nil end,
	GetTags = function(self) return tclone(instData[self].tags) end,
	GetActor = function() return nil end,
	isA = function(self, name) return isA(instData[self].class, name) end,
}, {
	Changed = true, ChildAdded = true, ChildRemoved = true, DescendantAdded = true, DescendantRemoving = true,
	AncestryChanged = true, Destroying = true, AttributeChanged = true,
})

class("PVInstance", "Instance", {}, {
	GetPivot = function(self) return pivotOf(self) end,
	PivotTo = function(self, target)
		local d = instData[self]
		if isA(d.class, "BasePart") then
			setProp(self, "CFrame", target, 2)
			return
		end
		local from = pivotOf(self)
		local delta = cfMul(valueData[target], valueData[cfInverse(valueData[from])])
		for _, part in descendants(self, {}) do
			if isA(instData[part].class, "BasePart") then
				setProp(part, "CFrame", cfMul(valueData[delta], valueData[getProp(part, "CFrame")]), 2)
			end
		end
	end,
})

-- a part's Position, Orientation and Rotation are its CFrame seen three ways: each follows the others
local function degrees(x, y, z)
	-- (+ 0 turns a -0 into a 0)
	return vcreate(math.deg(x) + 0, math.deg(y) + 0, math.deg(z) + 0)
end
local function place(inst, c)
	local props, d = instData[inst].props, valueData[c]
	props.CFrame = c
	props.Position = vcreate(d[1], d[2], d[3])
	props.Orientation = degrees(c:ToOrientation())
	props.Rotation = degrees(c:ToEulerAnglesXYZ())
end
local function placeAt(inst, v)
	place(inst, cf(v.X, v.Y, v.Z, tunpack(valueData[getProp(inst, "CFrame")], 4, 12)))
	return v
end
local function turned(turn)
	return function(inst, v)
		local at = valueData[getProp(inst, "CFrame")]
		local rotation = valueData[turn(math.rad(v.X), math.rad(v.Y), math.rad(v.Z))]
		place(inst, cf(at[1], at[2], at[3], tunpack(rotation, 4, 12)))
		return v
	end
end

class("BasePart", "PVInstance", {
	Anchored = P(false, "bool"),
	CanCollide = P(true, "bool"),
	CanTouch = P(true, "bool"),
	CanQuery = P(true, "bool"),
	CastShadow = P(true, "bool"),
	Locked = P(false, "bool"),
	Massless = P(false, "bool"),
	Transparency = P(0, "number"),
	Reflectance = P(0, "number"),
	Size = P(vcreate(4, 1.2, 2), "Vector3"),
	CFrame = P(CFrame.identity, "CFrame"),
	Position = P(vcreate(0, 0, 0), "Vector3"),
	Orientation = P(vcreate(0, 0, 0), "Vector3"),
	Rotation = P(vcreate(0, 0, 0), "Vector3"),
	AssemblyLinearVelocity = P(vcreate(0, 0, 0), "Vector3"),
	Color = P(color(163 / 255, 162 / 255, 165 / 255), "Color3"),
	BrickColor = P(brickColor(194), "BrickColor"),
	Material = P(enumItem("Material", "Plastic"), "Enum:Material"),
	CollisionGroup = P("Default", "string"),
}, {
	GetMass = function(self)
		local s = getProp(self, "Size")
		return s.X * s.Y * s.Z * 0.7
	end,
	GetTouchingParts = function() return {} end,
	BreakJoints = function() end,
	SetNetworkOwner = function() end,
	ApplyImpulse = function() end,
}, { Touched = true, TouchEnded = true }, {
	["set:Position"] = placeAt,
	["set:Orientation"] = turned(CFrame.fromOrientation),
	["set:Rotation"] = turned(CFrame.Angles),
	["after:CFrame"] = place,
	["set:Size"] = function(_, v)
		return vcreate(math.clamp(v.X, 0.001, 2048), math.clamp(v.Y, 0.001, 2048), math.clamp(v.Z, 0.001, 2048))
	end,
	-- a part's color, as itself and as the nearest BrickColor
	["after:Color"] = function(inst, v)
		instData[inst].props.BrickColor = nearestBrickColor(v)
	end,
	["set:BrickColor"] = function(inst, v)
		instData[inst].props.Color = brickColorValue(v)
		return v
	end,
})
class("Part", "BasePart", { Shape = P(enumItem("PartType", "Block"), "Enum:PartType") })
class("MeshPart", "BasePart", { MeshId = P("", "string"), TextureID = P("", "string") })
class("WedgePart", "BasePart")
class("SpawnLocation", "Part", { Neutral = P(true, "bool"), Duration = P(10, "number") })
class("Model", "PVInstance", { PrimaryPart = P(nil, "Instance"), WorldPivot = P(CFrame.identity, "CFrame") }, {
	SetPrimaryPartCFrame = function(self, target)
		local primary = getProp(self, "PrimaryPart")
		if not primary then
			error("Model:SetPrimaryPartCFrame() failed because no PrimaryPart has been set, or the PrimaryPart no longer exists. Please set Model.PrimaryPart before using this.", 2)
		end
		classes.PVInstance.methods.PivotTo(self, target)
	end,
	GetBoundingBox = function(self) return pivotOf(self), vcreate(4, 4, 4) end,
	GetExtentsSize = function() return vcreate(4, 4, 4) end,
	MoveTo = function(self, pos)
		local from = pivotOf(self)
		classes.PVInstance.methods.PivotTo(self, cf(pos.X, pos.Y, pos.Z, tunpack(valueData[from], 4, 12)))
	end,
})
class("Folder", "Instance")
class("Configuration", "Instance")
class("Actor", "Model")
class("Attachment", "Instance", { CFrame = P(CFrame.identity, "CFrame"), Position = P(vcreate(0, 0, 0), "Vector3"), Visible = P(false, "bool") })
class("WeldConstraint", "Instance", { Part0 = P(nil, "Instance"), Part1 = P(nil, "Instance"), Enabled = P(true, "bool") })
class("Weld", "Instance", { Part0 = P(nil, "Instance"), Part1 = P(nil, "Instance"), C0 = P(CFrame.identity, "CFrame"), C1 = P(CFrame.identity, "CFrame") })
class("Motor6D", "Weld", { MaxVelocity = P(0.1, "number"), DesiredAngle = P(0, "number") })
class("PointLight", "Instance", { Brightness = P(1, "number"), Range = P(8, "number"), Color = P(color(1, 1, 1), "Color3"), Enabled = P(true, "bool") })
class("Sound", "Instance", {
	SoundId = P("", "string"), Volume = P(0.5, "number"), Playing = P(false, "bool"), Looped = P(false, "bool"),
	PlaybackSpeed = P(1, "number"), TimePosition = P(0, "double"), TimeLength = P(0, "double", true),
}, {
	Play = function(self) setProp(self, "Playing", true, 2); fire(self, "Played", getProp(self, "SoundId")) end,
	Stop = function(self) setProp(self, "Playing", false, 2); fire(self, "Stopped", getProp(self, "SoundId")) end,
	Pause = function(self) setProp(self, "Playing", false, 2); fire(self, "Paused", getProp(self, "SoundId")) end,
	Resume = function(self) setProp(self, "Playing", true, 2); fire(self, "Resumed", getProp(self, "SoundId")) end,
}, { Played = true, Stopped = true, Paused = true, Resumed = true, Ended = true, Loaded = true })
class("Animation", "Instance", { AnimationId = P("", "string") })
class("ParticleEmitter", "Instance", { Enabled = P(true, "bool"), Rate = P(20, "number"), Lifetime = P(NumberRange.new(5, 10), "NumberRange"), Color = P(nil, "any") }, {
	Emit = function(self, n) fire(self, "Changed", "Emit") end,
})
class("ProximityPrompt", "Instance", {
	ActionText = P("Interact", "string"), ObjectText = P("", "string"), HoldDuration = P(0, "number"),
	MaxActivationDistance = P(10, "number"), Enabled = P(true, "bool"), KeyboardKeyCode = P(enumItem("KeyCode", "E"), "Enum:KeyCode"),
}, {}, { Triggered = true, TriggerEnded = true, PromptButtonHoldBegan = true, PromptButtonHoldEnded = true })
class("ClickDetector", "Instance", { MaxActivationDistance = P(32, "number") }, {}, { MouseClick = true, MouseHoverEnter = true, MouseHoverLeave = true })
class("Camera", "PVInstance", {
	CFrame = P(CFrame.identity, "CFrame"), FieldOfView = P(70, "number"), CameraType = P(enumItem("CameraType", "Custom"), "Enum:CameraType"),
	CameraSubject = P(nil, "Instance"), Focus = P(CFrame.identity, "CFrame"), ViewportSize = P(v2(1920, 1080), "Vector2", true),
}, {
	WorldToViewportPoint = function(self, p)
		local rel = cfPoint(valueData[cfInverse(valueData[getProp(self, "CFrame")])], p)
		local depth = -rel.Z
		local scale = 1 / math.tan(math.rad(getProp(self, "FieldOfView")) / 2)
		local x = 960 + rel.X / depth * scale * 540
		local y = 540 - rel.Y / depth * scale * 540
		return vcreate(x, y, depth), depth > 0
	end,
})

-- scripts and values
class("LuaSourceContainer", "Instance")
class("BaseScript", "LuaSourceContainer", { Disabled = P(false, "bool"), Enabled = P(true, "bool"), RunContext = P(nil, "any") })
class("Script", "BaseScript")
class("LocalScript", "Script")
class("ModuleScript", "LuaSourceContainer")
class("ValueBase", "Instance")
class("StringValue", "ValueBase", { Value = P("", "string") })
class("IntValue", "ValueBase", { Value = P(0, "int") })
class("NumberValue", "ValueBase", { Value = P(0, "double") })
class("BoolValue", "ValueBase", { Value = P(false, "bool") })
class("ObjectValue", "ValueBase", { Value = P(nil, "Instance") })
class("Vector3Value", "ValueBase", { Value = P(vcreate(0, 0, 0), "Vector3") })
class("CFrameValue", "ValueBase", { Value = P(CFrame.identity, "CFrame") })
class("Color3Value", "ValueBase", { Value = P(color(0, 0, 0), "Color3") })
class("BrickColorValue", "ValueBase", { Value = P(brickColor(194), "BrickColor") })

-- events and functions: a table goes through as a copy, all the way down and without its metatable
local function sentValue(v, seen)
	if type(v) ~= "table" then
		return v
	elseif seen[v] then
		fail("tables cannot be cyclic")
	end
	seen[v] = true
	local copy = {}
	for k, x in next, v do
		copy[k] = sentValue(x, seen)
	end
	seen[v] = nil
	return copy
end
local function sent(...)
	local args = tpack(...)
	for i = 1, args.n do
		args[i] = sentValue(args[i], {})
	end
	return tunpack(args, 1, args.n)
end
class("BindableEvent", "Instance", {}, {
	Fire = function(self, ...) fire(self, "Event", sent(...)) end,
}, { Event = true })
class("BindableFunction", "Instance", { OnInvoke = P(nil, "function") }, {
	Invoke = function(self, ...)
		local f = instData[self].props.OnInvoke
		if f == nil then
			error("BindableFunction has no OnInvoke callback", 2)
		end
		return sent(f(sent(...)))
	end,
})
-- (whoever the client is: Player1, which only a LocalScript sees as LocalPlayer)
local function localPlayer()
	return Players and findChild(Players, "Player1")
end
-- remote events cross the network: what's fired arrives a frame later
class("RemoteEvent", "Instance", {}, {
	FireServer = function(self, ...)
		local args = tpack(sent(...))
		task.delay(FRAME, function() fire(self, "OnServerEvent", localPlayer(), tunpack(args, 1, args.n)) end)
	end,
	FireClient = function(self, player, ...)
		if kindOf(player) ~= "Instance" or not isA(instData[player].class, "Player") then
			error("FireClient: player argument must be a Player object", 2)
		end
		local args = tpack(sent(...))
		task.delay(FRAME, function() fire(self, "OnClientEvent", tunpack(args, 1, args.n)) end)
	end,
	FireAllClients = function(self, ...)
		local args = tpack(sent(...))
		task.delay(FRAME, function() fire(self, "OnClientEvent", tunpack(args, 1, args.n)) end)
	end,
}, { OnServerEvent = true, OnClientEvent = true })
class("UnreliableRemoteEvent", "RemoteEvent")
class("RemoteFunction", "Instance", { OnServerInvoke = P(nil, "function"), OnClientInvoke = P(nil, "function") }, {
	InvokeServer = function(self, ...)
		local f = instData[self].props.OnServerInvoke
		if f == nil then
			error("OnServerInvoke is not set", 2)
		end
		return sent(f(localPlayer(), sent(...)))
	end,
	InvokeClient = function(self, player, ...)
		local f = instData[self].props.OnClientInvoke
		if f == nil then
			error("OnClientInvoke is not set", 2)
		end
		return sent(f(sent(...)))
	end,
})

-- characters
local function setHealth(inst, v)
	return math.clamp(v, 0, getProp(inst, "MaxHealth"))
end
class("Humanoid", "Instance", {
	Health = P(100, "number"), MaxHealth = P(100, "number"), WalkSpeed = P(16, "number"), JumpPower = P(50, "number"),
	JumpHeight = P(7.2, "number"), UseJumpPower = P(true, "bool"), Jump = P(false, "bool"), Sit = P(false, "bool"),
	DisplayName = P("", "string"), AutoRotate = P(true, "bool"), HipHeight = P(2, "number"),
	MoveDirection = P(vcreate(0, 0, 0), "Vector3", true), RootPart = P(nil, "Instance", true),
	BreakJointsOnDeath = P(true, "bool"), RequiresNeck = P(true, "bool"),
}, {
	TakeDamage = function(self, amount)
		if instData[self].children and findChild(instData[self].parent or self, "ForceField") then
			return
		end
		setProp(self, "Health", getProp(self, "Health") - num(amount), 2)
	end,
	MoveTo = function(self, pos)
		local root = getProp(self, "RootPart")
		if root then
			setProp(root, "Position", pos, 2)
		end
		task.delay(FRAME, function() fire(self, "MoveToFinished", true) end)
	end,
	ChangeState = function(self, state) fire(self, "StateChanged", enumItem("HumanoidStateType", "Running"), state) end,
	GetState = function(self)
		return if getProp(self, "Health") <= 0 then enumItem("HumanoidStateType", "Dead") else enumItem("HumanoidStateType", "Running")
	end,
	LoadAnimation = function(self, animation)
		local track = newInstance("AnimationTrack")
		instData[track].props.Animation = animation
		return track
	end,
	GetPlayingAnimationTracks = function() return {} end,
	EquipTool = function(self, tool)
		local character = instData[self].parent
		if character then
			reparent(tool, character, 2)
		end
	end,
	UnequipTools = function() end,
	GetAppliedDescription = function() return nil end,
}, { Died = true, HealthChanged = true, StateChanged = true, MoveToFinished = true, Running = true, Jumping = true, Seated = true, Touched = true }, {
	["set:Health"] = setHealth,
	["after:Health"] = function(inst, v, old)
		fire(inst, "HealthChanged", v)
		if v <= 0 and old > 0 then
			fire(inst, "Died")
		end
	end,
})
class("AnimationTrack", "Instance", { Animation = P(nil, "Instance", true), IsPlaying = P(false, "bool", true), Speed = P(1, "number", true), Looped = P(false, "bool") }, {
	Play = function(self) instData[self].props.IsPlaying = true end,
	Stop = function(self)
		instData[self].props.IsPlaying = false
		fire(self, "Stopped")
	end,
	AdjustSpeed = function(self, s) instData[self].props.Speed = s end,
}, { Stopped = true, Ended = true, KeyframeReached = true })
class("Tool", "Instance", { RequiresHandle = P(true, "bool"), CanBeDropped = P(true, "bool"), ToolTip = P("", "string"), Enabled = P(true, "bool") }, {
	Activate = function(self) fire(self, "Activated") end,
}, { Activated = true, Deactivated = true, Equipped = true, Unequipped = true })
class("ForceField", "Instance", { Visible = P(true, "bool") })
class("Highlight", "Instance", { FillColor = P(color(1, 0, 0), "Color3"), OutlineColor = P(color(1, 1, 1), "Color3"), FillTransparency = P(0.5, "number"), Enabled = P(true, "bool"), Adornee = P(nil, "Instance") })

-- GUI
class("GuiBase2d", "Instance", { AbsoluteSize = P(v2(0, 0), "Vector2", true), AbsolutePosition = P(v2(0, 0), "Vector2", true) })
class("LayerCollector", "GuiBase2d", { Enabled = P(true, "bool"), ResetOnSpawn = P(true, "bool") })
class("ScreenGui", "LayerCollector", { DisplayOrder = P(0, "int"), IgnoreGuiInset = P(false, "bool"), ZIndexBehavior = P(enumItem("ZIndexBehavior", "Sibling"), "Enum:ZIndexBehavior") })
class("BillboardGui", "LayerCollector", { Size = P(udim2(0, 0, 0, 0), "UDim2"), StudsOffset = P(vcreate(0, 0, 0), "Vector3"), AlwaysOnTop = P(false, "bool"), Adornee = P(nil, "Instance") })
class("SurfaceGui", "LayerCollector", { Face = P(enumItem("NormalId", "Front"), "Enum:NormalId"), Adornee = P(nil, "Instance") })
class("GuiObject", "GuiBase2d", {
	Size = P(udim2(0, 100, 0, 100), "UDim2"), Position = P(udim2(0, 0, 0, 0), "UDim2"), AnchorPoint = P(v2(0, 0), "Vector2"),
	BackgroundColor3 = P(color(1, 1, 1), "Color3"), BackgroundTransparency = P(0, "number"), BorderSizePixel = P(1, "int"),
	Visible = P(true, "bool"), ZIndex = P(1, "int"), LayoutOrder = P(0, "int"), Rotation = P(0, "number"), ClipsDescendants = P(false, "bool"),
	AutomaticSize = P(enumItem("AutomaticSize", "None"), "Enum:AutomaticSize"), Active = P(false, "bool"),
}, {
	TweenPosition = function(self, pos) setProp(self, "Position", pos, 2); return true end,
	TweenSize = function(self, size) setProp(self, "Size", size, 2); return true end,
	TweenSizeAndPosition = function(self, size, pos) setProp(self, "Size", size, 2); setProp(self, "Position", pos, 2); return true end,
}, { MouseEnter = true, MouseLeave = true, InputBegan = true, InputEnded = true, InputChanged = true })
class("Frame", "GuiObject")
class("ScrollingFrame", "GuiObject", { CanvasSize = P(udim2(0, 0, 2, 0), "UDim2"), CanvasPosition = P(v2(0, 0), "Vector2"), ScrollBarThickness = P(12, "int") })
do
local textProps = {
	Text = P("", "string"), TextColor3 = P(color(27 / 255, 42 / 255, 53 / 255), "Color3"), TextSize = P(14, "number"),
	TextScaled = P(false, "bool"), TextWrapped = P(false, "bool"), Font = P(enumItem("Font", "Legacy"), "Enum:Font"),
	TextTransparency = P(0, "number"), TextXAlignment = P(enumItem("TextXAlignment", "Center"), "Enum:TextXAlignment"),
	TextYAlignment = P(enumItem("TextYAlignment", "Center"), "Enum:TextYAlignment"), RichText = P(false, "bool"),
	TextStrokeTransparency = P(1, "number"), MaxVisibleGraphemes = P(-1, "int"),
}
local function textClass(name, super, extra, events)
	local props = tclone(textProps)
	for k, v in extra or {} do
		props[k] = v
	end
	class(name, super, props, {}, events)
end
class("GuiButton", "GuiObject", { AutoButtonColor = P(true, "bool"), Modal = P(false, "bool") }, {}, { Activated = true, MouseButton1Click = true, MouseButton1Down = true, MouseButton1Up = true, MouseButton2Click = true })
textClass("TextLabel", "GuiObject")
textClass("TextButton", "GuiButton")
textClass("TextBox", "GuiObject", { PlaceholderText = P("", "string"), ClearTextOnFocus = P(true, "bool") }, { FocusLost = true, Focused = true })
end

class("ImageLabel", "GuiObject", { Image = P("", "string"), ImageColor3 = P(color(1, 1, 1), "Color3"), ImageTransparency = P(0, "number"), ScaleType = P(enumItem("ScaleType", "Stretch"), "Enum:ScaleType") })
class("ImageButton", "GuiButton", { Image = P("", "string"), ImageColor3 = P(color(1, 1, 1), "Color3"), ImageTransparency = P(0, "number") })
class("UIComponent", "Instance")
class("UIListLayout", "UIComponent", { Padding = P(udim(0, 0), "UDim"), SortOrder = P(enumItem("SortOrder", "Name"), "Enum:SortOrder"), FillDirection = P(enumItem("FillDirection", "Vertical"), "Enum:FillDirection"), HorizontalAlignment = P(enumItem("HorizontalAlignment", "Left"), "Enum:HorizontalAlignment"), VerticalAlignment = P(enumItem("VerticalAlignment", "Top"), "Enum:VerticalAlignment") })
class("UIGridLayout", "UIComponent", { CellSize = P(udim2(0, 100, 0, 100), "UDim2"), CellPadding = P(udim2(0, 5, 0, 5), "UDim2"), SortOrder = P(enumItem("SortOrder", "Name"), "Enum:SortOrder") })
class("UICorner", "UIComponent", { CornerRadius = P(udim(0, 8), "UDim") })
class("UIStroke", "UIComponent", { Thickness = P(1, "number"), Color = P(color(0, 0, 0), "Color3"), Transparency = P(0, "number"), Enabled = P(true, "bool") })
class("UIPadding", "UIComponent", { PaddingTop = P(udim(0, 0), "UDim"), PaddingBottom = P(udim(0, 0), "UDim"), PaddingLeft = P(udim(0, 0), "UDim"), PaddingRight = P(udim(0, 0), "UDim") })
class("UIScale", "UIComponent", { Scale = P(1, "number") })
class("UIGradient", "UIComponent", { Rotation = P(0, "number"), Offset = P(v2(0, 0), "Vector2"), Enabled = P(true, "bool") })
class("UIAspectRatioConstraint", "UIComponent", { AspectRatio = P(1, "number") })

class("Tween", "Instance", { PlaybackState = P(enumItem("PlaybackState", "Begin"), "Enum:PlaybackState", true), TweenInfo = P(nil, "any", true), Instance = P(nil, "Instance", true) }, {}, { Completed = true })
class("Player", "Instance", {
	UserId = P(0, "int", true), DisplayName = P("", "string"), Character = P(nil, "Instance"), Team = P(nil, "Instance"),
	AccountAge = P(0, "int", true), MembershipType = P(enumItem("MembershipType", "None"), "Enum:MembershipType", true),
	CameraMaxZoomDistance = P(128, "number"), CameraMinZoomDistance = P(0.5, "number"), RespawnLocation = P(nil, "Instance"),
	Neutral = P(true, "bool"), CanLoadCharacterAppearance = P(true, "bool"), LocaleId = P("en-us", "string", true),
}, {
	Kick = function(self, message)
		task.defer(function()
			if instData[self].parent then
				fire(Players, "PlayerRemoving", self)
				reparent(self, nil, 2)
			end
		end)
	end,
	GetMouse = function(self)
		return newInstance("Mouse")
	end,
	LoadCharacter = function(self) end,
	IsInGroup = function(_, group) return group == 1 end,
	GetRankInGroup = function(_, group) return if group == 1 then 255 else 0 end,
	GetRoleInGroup = function(_, group) return if group == 1 then "Owner" else "Guest" end,
	IsFriendsWith = function(_, id) return id == 2 end,
	DistanceFromCharacter = function(self, point)
		local character = instData[self].props.Character
		local root = character and findChild(character, "HumanoidRootPart")
		if not root then
			return 0
		end
		return vmag(getProp(root, "Position") - point)
	end,
}, { CharacterAdded = true, CharacterRemoving = true, CharacterAppearanceLoaded = true, Chatted = true, Idled = true })
class("Mouse", "Instance", { Hit = P(CFrame.identity, "CFrame", true), Target = P(nil, "Instance", true), X = P(0, "number", true), Y = P(0, "number", true), Icon = P("", "string") }, {}, { Button1Down = true, Button1Up = true, Button2Down = true, Button2Up = true, Move = true, KeyDown = true })
class("Team", "Instance", { TeamColor = P(brickColor(1), "BrickColor"), AutoAssignable = P(true, "bool") }, {
	GetPlayers = function(self)
		local out = {}
		for _, p in instData[Players].children do
			if instData[p].props.Team == self then
				tinsert(out, p)
			end
		end
		return out
	end,
}, { PlayerAdded = true, PlayerRemoved = true })
class("Backpack", "Instance")
class("PlayerGui", "Instance")
class("PlayerScripts", "Instance")
class("InputObject", "Instance", {
	KeyCode = P(enumItem("KeyCode", "Unknown"), "Enum:KeyCode"), UserInputType = P(enumItem("UserInputType", "None"), "Enum:UserInputType"),
	UserInputState = P(enumItem("UserInputState", "None"), "Enum:UserInputState"), Position = P(vcreate(0, 0, 0), "Vector3"), Delta = P(vcreate(0, 0, 0), "Vector3"),
})

-- services
local function service(name, super, props, methods, events)
	local c = class(name, super or "Instance", props, methods, events)
	c.flags.service = true
	return c
end

local httpCounter = 0
local jsonEncode, jsonDecode
service("Workspace", "Model", { Gravity = P(196.2, "number"), CurrentCamera = P(nil, "Instance"), DistributedGameTime = P(0, "double", true) }, {
	GetServerTimeNow = function() return 1700000000 + now() end,
	Raycast = function() return nil end,
	GetPartBoundsInBox = function() return {} end,
	GetPartBoundsInRadius = function() return {} end,
	GetPartsInPart = function() return {} end,
})
service("Players", nil, { LocalPlayer = P(nil, "Instance", true), MaxPlayers = P(12, "int", true), RespawnTime = P(5, "number") }, {
	GetPlayers = function(self) return tclone(instData[self].children) end,
	GetPlayerByUserId = function(self, id)
		for _, p in instData[self].children do
			if instData[p].props.UserId == id then
				return p
			end
		end
		return nil
	end,
	GetPlayerFromCharacter = function(self, character)
		for _, p in instData[self].children do
			if character ~= nil and instData[p].props.Character == character then
				return p
			end
		end
		return nil
	end,
	GetNameFromUserIdAsync = function(_, id) return "Player" .. tostring(id) end,
	GetUserIdFromNameAsync = function(_, name) return tonumber(string.match(name, "%d+")) or 0 end,
	GetUserThumbnailAsync = function(_, id) return "rbxthumb://type=AvatarHeadShot&id=" .. tostring(id) .. "&w=420&h=420", true end,
}, { PlayerAdded = true, PlayerRemoving = true })
service("Lighting", nil, { ClockTime = P(14, "number"), Brightness = P(2, "number"), Ambient = P(color(0, 0, 0), "Color3"), FogEnd = P(100000, "number"), TimeOfDay = P("14:00:00", "string"), GlobalShadows = P(true, "bool") }, {
	GetMinutesAfterMidnight = function(self) return getProp(self, "ClockTime") * 60 end,
	SetMinutesAfterMidnight = function(self, m) setProp(self, "ClockTime", (m / 60) % 24, 2) end,
})
service("ReplicatedStorage")
service("ReplicatedFirst")
service("ServerStorage")
service("ServerScriptService")
service("StarterGui", nil, {}, { SetCore = function() end, GetCore = function() return nil end, SetCoreGuiEnabled = function() end })
service("StarterPack")
service("StarterPlayer", nil, { CharacterWalkSpeed = P(16, "number"), CharacterJumpPower = P(50, "number") })
service("SoundService", nil, { RespectFilteringEnabled = P(true, "bool") }, { PlayLocalSound = function() end })
service("Teams")
service("Chat")
service("RunService", nil, {}, {
	IsServer = function() return not client end,
	IsClient = function() return client end,
	IsStudio = function() return false end,
	IsRunning = function() return true end,
	BindToRenderStep = function(self, name, priority, fn)
		local d = instData[self]
		d.renderSteps = d.renderSteps or {}
		d.renderSteps[name] = connect(signalOf(self, "RenderStepped"), fn, false)
	end,
	UnbindFromRenderStep = function(self, name)
		local d = instData[self]
		local conn = d.renderSteps and d.renderSteps[name]
		if conn then
			disconnect(conn)
			d.renderSteps[name] = nil
		end
	end,
}, { Heartbeat = true, Stepped = true, RenderStepped = true, PreSimulation = true, PostSimulation = true })
service("HttpService", nil, { HttpEnabled = P(false, "bool") }, {
	JSONEncode = function(_, v) return jsonEncode(v) end,
	JSONDecode = function(_, s) return jsonDecode(s) end,
	GenerateGUID = function(_, wrap)
		httpCounter += 1
		local id = string.format("%08X-0000-4000-8000-%012X", httpCounter * 2654435761 % 4294967296, httpCounter)
		if wrap == false then
			return id
		end
		return "{" .. id .. "}"
	end,
	UrlEncode = function(_, s)
		return (string.gsub(s, "[^%w%-_%.~]", function(c) return string.format("%%%02X", string.byte(c)) end))
	end,
	GetAsync = function() error("Http requests are not enabled. Enable via game settings", 2) end,
	PostAsync = function() error("Http requests are not enabled. Enable via game settings", 2) end,
	RequestAsync = function() error("Http requests are not enabled. Enable via game settings", 2) end,
})
local playTween
service("TweenService", nil, {}, {
	Create = function(_, inst, info, goals)
		if kindOf(inst) ~= "Instance" then
			error("Unable to cast value to Object", 2)
		end
		if kindOf(info) ~= "TweenInfo" then
			error("Unable to cast value to TweenInfo", 2)
		end
		if type(goals) ~= "table" then
			error("Unable to cast to Dictionary", 2)
		end
		local d = instData[inst]
		for k, v in goals do
			local spec = lookup(d.class, "props", k)
			if spec == nil then
				fail("TweenService:Create no property named '%s' for object '%s'", tostring(k), d.props.Name)
			end
			local kind = spec.kind
			local fits = if kind == "number" or kind == "double" or kind == "int"
				then type(v) == "number"
				elseif kind == "bool" then type(v) == "boolean"
				elseif string.sub(kind, 1, 5) == "Enum:" then coerceEnum(string.sub(kind, 6), v) ~= nil
				else isKind(v, kind)
			if not fits then
				local names = { number = "float", CFrame = "CoordinateFrame" }
				local given = if type(v) == "number" then "double" else kindOf(v)
				fail("TweenService:Create property named '%s' cannot be tweened due to type mismatch (property is a '%s', but given type is '%s')", tostring(k), names[kind] or kind, names[given] or given)
			end
		end
		local tween = newInstance("Tween")
		local t = instData[tween]
		t.props.TweenInfo = info
		t.props.Instance = inst
		t.goals = tclone(goals)
		return tween
	end,
	GetValue = function(_, alpha, style, direction)
		return playTween(nil, alpha, style, direction)
	end,
})
service("Debris", nil, { MaxItems = P(1000, "int") }, {
	AddItem = function(_, inst, lifetime)
		task.delay(num(lifetime, 10), function()
			if not instData[inst].destroyed then
				destroy(inst)
			end
		end)
	end,
})
service("CollectionService", nil, {}, {
	AddTag = function(_, inst, tag) addTag(inst, tag) end,
	RemoveTag = function(_, inst, tag) removeTag(inst, tag) end,
	HasTag = function(_, inst, tag) return tfind(instData[inst].tags, tag) ~= nil end,
	GetTags = function(_, inst) return tclone(instData[inst].tags) end,
	GetTagged = function(_, tag) return tclone(tagged[tag] or {}) end,
	GetAllTags = function()
		local out = {}
		for tag, list in tagged do
			if #list > 0 then
				tinsert(out, tag)
			end
		end
		tsort(out)
		return out
	end,
	GetInstanceAddedSignal = function(_, tag)
		collectionAdded[tag] = collectionAdded[tag] or newSignal("InstanceAdded")
		return collectionAdded[tag]
	end,
	GetInstanceRemovedSignal = function(_, tag)
		collectionRemoved[tag] = collectionRemoved[tag] or newSignal("InstanceRemoved")
		return collectionRemoved[tag]
	end,
})
local keysDown = {}
service("UserInputService", nil, {
	TouchEnabled = P(false, "bool", true), KeyboardEnabled = P(true, "bool", true), MouseEnabled = P(true, "bool", true),
	GamepadEnabled = P(false, "bool", true), MouseBehavior = P(nil, "any"), MouseIconEnabled = P(true, "bool"),
}, {
	IsKeyDown = function(_, key) return keysDown[key] == true end,
	IsMouseButtonPressed = function(_, button) return keysDown[button] == true end,
	GetMouseLocation = function() return v2(960, 540) end,
	GetKeysPressed = function() return {} end,
	GetFocusedTextBox = function() return nil end,
	GetLastInputType = function() return enumItem("UserInputType", "Keyboard") end,
}, { InputBegan = true, InputEnded = true, InputChanged = true, JumpRequest = true, TouchTap = true, WindowFocused = true, WindowFocusReleased = true })
service("ContextActionService", nil, {}, {
	BindAction = function(self, name, fn, touch, ...)
		local d = instData[self]
		d.actions = d.actions or {}
		d.actions[name] = { fn = fn, keys = { ... } }
	end,
	BindActionAtPriority = function(self, name, fn, touch, priority, ...)
		local d = instData[self]
		d.actions = d.actions or {}
		d.actions[name] = { fn = fn, keys = { ... } }
	end,
	UnbindAction = function(self, name)
		local d = instData[self]
		if d.actions then
			d.actions[name] = nil
		end
	end,
	SetTitle = function() end,
	SetPosition = function() end,
}, {})
service("MarketplaceService", nil, {}, {
	UserOwnsGamePassAsync = function(_, userId, passId) return userId == 1 end,
	PlayerOwnsAsset = function() return false end,
	PromptProductPurchase = function() end,
	PromptGamePassPurchase = function() end,
	GetProductInfo = function(_, id) return { Name = "Product " .. tostring(id), PriceInRobux = 100, AssetId = id } end,
}, { PromptGamePassPurchaseFinished = true, PromptProductPurchaseFinished = true })
service("TextService", nil, {}, {
	GetTextSize = function(_, text, size) return v2(#text * size / 2, size) end,
	FilterStringAsync = function(_, text)
		return newInstance("TextFilterResult", { text = text })
	end,
})
class("TextFilterResult", "Instance", {}, {
	GetNonChatStringForBroadcastAsync = function(self) return instData[self].extra.text end,
	GetChatForUserAsync = function(self) return instData[self].extra.text end,
	GetNonChatStringForUserAsync = function(self) return instData[self].extra.text end,
})
service("PathfindingService", nil, {}, {
	CreatePath = function() return newInstance("Path") end,
})
class("Path", "Instance", { Status = P(nil, "any") }, {
	ComputeAsync = function(self, from, to) instData[self].extra.points = { from, to } end,
	GetWaypoints = function(self)
		local out = {}
		for _, p in instData[self].extra.points or {} do
			tinsert(out, { Position = p, Action = nil })
		end
		return out
	end,
}, { Blocked = true })
service("BadgeService", nil, {}, {
	AwardBadge = function() return true end,
	UserHasBadgeAsync = function() return false end,
})
service("GroupService", nil, {}, { GetGroupInfoAsync = function(_, id) return { Name = "Group " .. tostring(id), Id = id } end })
service("SocialService")
service("PhysicsService", nil, {}, {
	RegisterCollisionGroup = function() end,
	CollisionGroupSetCollidable = function() end,
	CollisionGroupsAreCollidable = function() return true end,
})
service("LocalizationService", nil, { RobloxLocaleId = P("en-us", "string", true) })
service("GuiService", nil, {}, { GetGuiInset = function() return v2(0, 36), v2(0, 0) end })
service("TeleportService", nil, {}, { Teleport = function() end, TeleportAsync = function() end })
service("MessagingService", nil, {}, {
	PublishAsync = function(self, topic, message)
		local d = instData[self]
		d.topics = d.topics or {}
		for _, fn in d.topics[topic] or {} do
			task.defer(fn, { Data = message, Sent = now() })
		end
	end,
	SubscribeAsync = function(self, topic, fn)
		local d = instData[self]
		d.topics = d.topics or {}
		d.topics[topic] = d.topics[topic] or {}
		tinsert(d.topics[topic], fn)
	end,
})
service("ProximityPromptService", nil, { Enabled = P(true, "bool") }, {}, { PromptTriggered = true })

-- DataStoreService: in memory, with a request that fails now and then, the way the real one does
local stores, storeOrder
do
stores = {}
storeOrder = {}
local requests = 0
local function storeRequest(level)
	requests += 1
	if coisyieldable() then
		waitFrames(1)
	end
	if requests % 7 == 4 then
		error("502: API Services rejected request with error. HTTP 500 (Internal Server Error)", level + 1)
	end
end
local function storeCopy(v, seen)
	local t = type(v)
	if t == "table" then
		seen = seen or {}
		if seen[v] then
			error("Values can't contain cycles", 4)
		end
		seen[v] = true
		local out = {}
		for k, x in v do
			if type(k) ~= "string" and type(k) ~= "number" then
				error("Cannot store keys of type " .. type(k), 4)
			end
			out[k] = storeCopy(x, seen)
		end
		seen[v] = nil
		return out
	elseif t == "function" or t == "userdata" or t == "thread" or t == "vector" then
		error(string.format("Cannot store %s in data store. Data stores can only accept valid UTF-8 characters.", kindOf(v)), 4)
	end
	return v
end
class("GlobalDataStore", "Instance", {}, {
	GetAsync = function(self, key)
		storeRequest(2)
		local v = instData[self].extra.data[tostring(key)]
		return storeCopy(v), if v == nil then nil else { Version = "1" }
	end,
	SetAsync = function(self, key, value)
		storeRequest(2)
		instData[self].extra.data[tostring(key)] = storeCopy(value)
		return "1"
	end,
	UpdateAsync = function(self, key, transform)
		storeRequest(2)
		local data = instData[self].extra.data
		local new = transform(storeCopy(data[tostring(key)]), nil)
		if new ~= nil then
			data[tostring(key)] = storeCopy(new)
		end
		return storeCopy(data[tostring(key)])
	end,
	IncrementAsync = function(self, key, delta)
		storeRequest(2)
		local data = instData[self].extra.data
		local v = (tonumber(data[tostring(key)]) or 0) + num(delta, 1)
		data[tostring(key)] = v
		return v
	end,
	RemoveAsync = function(self, key)
		storeRequest(2)
		local data = instData[self].extra.data
		local old = data[tostring(key)]
		data[tostring(key)] = nil
		return storeCopy(old)
	end,
})
class("DataStore", "GlobalDataStore")
class("OrderedDataStore", "GlobalDataStore", {}, {
	GetSortedAsync = function(self, ascending, pageSize)
		storeRequest(2)
		local data = instData[self].extra.data
		local entries = {}
		for k, v in data do
			tinsert(entries, { key = k, value = v })
		end
		tsort(entries, function(a, b)
			if a.value == b.value then
				return a.key < b.key
			end
			if ascending then
				return a.value < b.value
			end
			return a.value > b.value
		end)
		local page = {}
		for i = 1, math.min(#entries, pageSize or 50) do
			page[i] = entries[i]
		end
		return newInstance("DataStorePages", { page = page })
	end,
})
class("DataStorePages", "Instance", { IsFinished = P(true, "bool", true) }, {
	GetCurrentPage = function(self) return storeCopy(instData[self].extra.page) end,
	AdvanceToNextPageAsync = function(self) instData[self].extra.page = {} end,
})
local function getStore(className, name, scope)
	local key = className .. "\0" .. tostring(name) .. "\0" .. tostring(scope or "global")
	local store = stores[key]
	if store == nil then
		store = newInstance(className, { data = {}, label = className .. " " .. tostring(name) .. (if scope then "/" .. tostring(scope) else "") })
		instData[store].props.Name = tostring(name)
		stores[key] = store
		tinsert(storeOrder, key)
	end
	return store
end
service("DataStoreService", nil, {}, {
	GetDataStore = function(_, name, scope) return getStore("DataStore", name, scope) end,
	GetGlobalDataStore = function() return getStore("DataStore", "global", nil) end,
	GetOrderedDataStore = function(_, name, scope) return getStore("OrderedDataStore", name, scope) end,
	GetRequestBudgetForRequestType = function() return 60 end,
})
end

service("MemoryStoreService")
service("DataModel", nil, {
	PlaceId = P(1818, "int", true), GameId = P(1, "int", true), JobId = P("00000000-0000-0000-0000-000000000000", "string", true),
	CreatorId = P(1, "int", true), PlaceVersion = P(1, "int", true),
}, {
	GetService = function(self, name)
		need(name, 1)
		local s = findChild(self, name)
		if s and instData[s].class.flags.service then
			return s
		end
		local c = classes[name]
		if c == nil or not c.flags.service or name == "DataModel" then
			fail("'%s' is not a valid Service name", tostring(name))
		end
		local inst = newInstance(name)
		instData[inst].parent = self
		tinsert(instData[self].children, inst)
		return inst
	end,
	FindService = function(self, name)
		local s = findChild(self, name)
		if s and instData[s].class.flags.service then
			return s
		end
		return nil
	end,
	IsLoaded = function() return true end,
	BindToClose = function(self, fn)
		local d = instData[self]
		d.closing = d.closing or {}
		tinsert(d.closing, fn)
	end,
}, { Loaded = true, Close = true })

local CREATABLE_NOT = { Tween = true, Player = true, InputObject = true, TextFilterResult = true, DataStorePages = true, Mouse = true }

function newInstance(className, extra)
	local c = classes[className]
	local inst = proxy("Instance", instIndex, { __newindex = instNewindex, __tostring = instTostring })
	instData[inst] = {
		class = c, props = { Name = className, ClassName = className }, nils = {}, children = {}, parent = nil,
		signals = {}, propSignals = {}, attrSignals = {}, attributes = {}, tags = {}, extra = extra or {},
	}
	return inst
end

function instIndex(self, key)
	local d = instData[self]
	local c = d.class
	if lookup(c, "props", key) ~= nil then
		if key == "Parent" then
			return d.parent
		end
		return getProp(self, key)
	end
	local m = lookup(c, "methods", key)
	if m then
		return m
	end
	if lookup(c, "events", key) then
		return signalOf(self, key)
	end
	local child = findChild(self, key)
	if child then
		return child
	end
	instError(self, keyText(key))
end

function instNewindex(self, key, value)
	setProp(self, keyText(key), value, 2)
end

function instTostring(self)
	return instData[self].props.Name
end

local Instance = tfreeze({
	new = function(...)
		local className, parent = ...
		if select("#", ...) == 0 then
			error("missing argument #1 to 'new' (string expected)", 2)
		elseif type(className) ~= "string" then
			error(string.format("invalid argument #1 to 'new' (string expected, got %s)", kindOf(className)), 2)
		end
		local c = classes[className]
		if c == nil or c.flags.service or CREATABLE_NOT[className] or className == "Instance" or className == "BasePart" then
			fail("Unable to create an Instance of type \"%s\"", className)
		end
		local inst = newInstance(className)
		if parent ~= nil then
			reparent(inst, parent, 2)
		end
		return inst
	end,
	fromExisting = function(inst) return cloneInstance(inst) end,
})

---------------------------------------------------------------------------------------------------
-- tweens

local ease, lerpValue
do
local EASE = {}
function EASE.Linear(t) return t end
function EASE.Sine(t) return 1 - math.cos(t * math.pi / 2) end
function EASE.Quad(t) return t * t end
function EASE.Cubic(t) return t * t * t end
function EASE.Quart(t) return t * t * t * t end
function EASE.Quint(t) return t * t * t * t * t end
function EASE.Exponential(t) return if t == 0 then 0 else 2 ^ (10 * t - 10) end
function EASE.Circular(t) return 1 - math.sqrt(1 - t * t) end
function EASE.Back(t) local s = 1.70158; return t * t * ((s + 1) * t - s) end
function EASE.Elastic(t)
	if t == 0 or t == 1 then
		return t
	end
	return -(2 ^ (10 * t - 10)) * math.sin((t * 10 - 10.75) * (2 * math.pi) / 3)
end
function EASE.Bounce(t)
	t = 1 - t
	local r
	if t < 1 / 2.75 then
		r = 7.5625 * t * t
	elseif t < 2 / 2.75 then
		t -= 1.5 / 2.75
		r = 7.5625 * t * t + 0.75
	elseif t < 2.5 / 2.75 then
		t -= 2.25 / 2.75
		r = 7.5625 * t * t + 0.9375
	else
		t -= 2.625 / 2.75
		r = 7.5625 * t * t + 0.984375
	end
	return 1 - r
end

function ease(alpha, style, direction)
	local f = EASE[enumItemData[style].name]
	local dir = enumItemData[direction].name
	if dir == "In" then
		return f(alpha)
	elseif dir == "Out" then
		return 1 - f(1 - alpha)
	end
	if alpha < 0.5 then
		return f(alpha * 2) / 2
	end
	return 1 - f((1 - alpha) * 2) / 2
end

function lerpValue(a, b, t)
	local kind = kindOf(a)
	if kind == "number" then
		return a + (b - a) * t
	elseif kind == "Vector3" then
		return a + (b - a) * t
	elseif kind == "CFrame" or kind == "Color3" or kind == "UDim2" or kind == "Vector2" then
		return a:Lerp(b, t)
	elseif kind == "UDim" then
		local p, q = valueData[a], valueData[b]
		return udim(p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t)
	end
	return if t >= 1 then b else a
end

end

local activeTweens = {}

function playTween(tween, alpha, style, direction)
	if tween == nil then
		return ease(math.clamp(alpha, 0, 1), style, direction)
	end
end

local function tweenState(tween, name)
	instData[tween].props.PlaybackState = enumItem("PlaybackState", name)
end

local function stepTween(tween)
	local t = instData[tween]
	local info = tweenInfoData[t.props.TweenInfo]
	local inst = t.props.Instance
	if instData[inst].destroyed then
		activeTweens[tween] = nil
		return
	end
	local elapsed = (frame - t.started) / 60 - info.DelayTime
	if elapsed < 0 then
		return
	end
	tweenState(tween, "Playing")
	local cycle = if info.Reverses then info.Time * 2 else info.Time
	local round = if info.Time > 0 then math.floor(elapsed / cycle) else 0
	local done = info.Time <= 0 or (info.RepeatCount >= 0 and round > info.RepeatCount)
	local alpha
	if done then
		alpha = if info.Reverses then 0 else 1
	else
		local within = elapsed - round * cycle
		alpha = within / info.Time
		if alpha > 1 then
			alpha = 2 - alpha
		end
	end
	local k = ease(math.clamp(alpha, 0, 1), info.EasingStyle, info.EasingDirection)
	for prop, goal in t.goals do
		setProp(inst, prop, lerpValue(t.from[prop], goal, k), 3, true)
	end
	if done then
		activeTweens[tween] = nil
		tweenState(tween, "Completed")
		fire(tween, "Completed", enumItem("PlaybackState", "Completed"))
	end
end

classes.Tween.methods.Play = function(self)
	local t = instData[self]
	if activeTweens[self] then
		return
	end
	local inst = t.props.Instance
	t.from = {}
	for prop in t.goals do
		t.from[prop] = getProp(inst, prop)
	end
	t.started = frame - (t.pausedAt or 0)
	t.pausedAt = nil
	activeTweens[self] = true
	tinsert(internalBeat, self)
	tweenState(self, if tweenInfoData[t.props.TweenInfo].DelayTime > 0 then "Delayed" else "Playing")
end
classes.Tween.methods.Pause = function(self)
	local t = instData[self]
	if activeTweens[self] then
		activeTweens[self] = nil
		t.pausedAt = frame - t.started
		tweenState(self, "Paused")
	end
end
classes.Tween.methods.Cancel = function(self)
	local t = instData[self]
	if activeTweens[self] then
		activeTweens[self] = nil
	end
	t.pausedAt = nil
	tweenState(self, "Cancelled")
	fire(self, "Completed", enumItem("PlaybackState", "Cancelled"))
end

---------------------------------------------------------------------------------------------------
-- JSON, as HttpService writes it: objects with their keys sorted, so the text is the same every run

local encodeString
do
function encodeString(s)
	return '"' .. string.gsub(s, '[%c"\\]', function(c)
		local map = { ['"'] = '\\"', ["\\"] = "\\\\", ["\b"] = "\\b", ["\f"] = "\\f", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }
		return map[c] or string.format("\\u%04x", string.byte(c))
	end) .. '"'
end

end

function jsonEncode(v, seen)
	local t = type(v)
	if t == "nil" then
		return "null"
	elseif t == "boolean" then
		return tostring(v)
	elseif t == "number" then
		if v ~= v or v == math.huge or v == -math.huge then
			error("Can't convert to JSON", 3)
		end
		if v == math.floor(v) and math.abs(v) < 2 ^ 53 then
			return string.format("%d", v)
		end
		return string.format("%.14g", v)
	elseif t == "string" then
		return encodeString(v)
	elseif t == "table" then
		seen = seen or {}
		if seen[v] then
			error("Can't convert to JSON", 3)
		end
		seen[v] = true
		local n = #v
		local count = 0
		for _ in v do
			count += 1
		end
		local out = {}
		if count == n and n > 0 then
			for i = 1, n do
				out[i] = jsonEncode(v[i], seen)
			end
			seen[v] = nil
			return "[" .. tconcat(out, ",") .. "]"
		elseif count == 0 then
			seen[v] = nil
			return "[]"
		end
		local keys = {}
		for k in v do
			tinsert(keys, k)
		end
		tsort(keys, function(a, b)
			if type(a) == type(b) then
				return a < b
			end
			return type(a) == "number"
		end)
		for _, k in keys do
			tinsert(out, encodeString(tostring(k)) .. ":" .. jsonEncode(v[k], seen))
		end
		seen[v] = nil
		return "{" .. tconcat(out, ",") .. "}"
	end
	error("Can't convert to JSON", 3)
end

function jsonDecode(s)
	if type(s) ~= "string" then
		error("Can't parse JSON", 2)
	end
	local pos = 1
	local function fail()
		error("Can't parse JSON", 4)
	end
	local function ws()
		pos = string.find(s, "[^ \t\r\n]", pos) or #s + 1
	end
	local value
	local function str()
		pos += 1
		local out = {}
		while true do
			local c = string.sub(s, pos, pos)
			if c == "" then
				fail()
			elseif c == '"' then
				pos += 1
				return tconcat(out)
			elseif c == "\\" then
				local e = string.sub(s, pos + 1, pos + 1)
				local map = { ['"'] = '"', ["\\"] = "\\", ["/"] = "/", b = "\b", f = "\f", n = "\n", r = "\r", t = "\t" }
				if map[e] then
					tinsert(out, map[e])
					pos += 2
				elseif e == "u" then
					local code = tonumber(string.sub(s, pos + 2, pos + 5), 16)
					if not code then
						fail()
					end
					tinsert(out, utf8.char(code))
					pos += 6
				else
					fail()
				end
			else
				tinsert(out, c)
				pos += 1
			end
		end
	end
	function value()
		ws()
		local c = string.sub(s, pos, pos)
		if c == "{" then
			pos += 1
			local out = {}
			ws()
			if string.sub(s, pos, pos) == "}" then
				pos += 1
				return out
			end
			while true do
				ws()
				if string.sub(s, pos, pos) ~= '"' then
					fail()
				end
				local k = str()
				ws()
				if string.sub(s, pos, pos) ~= ":" then
					fail()
				end
				pos += 1
				out[k] = value()
				ws()
				local d = string.sub(s, pos, pos)
				pos += 1
				if d == "}" then
					return out
				elseif d ~= "," then
					fail()
				end
			end
		elseif c == "[" then
			pos += 1
			local out, n = {}, 0
			ws()
			if string.sub(s, pos, pos) == "]" then
				pos += 1
				return out
			end
			while true do
				-- (by its place: a null leaves a hole)
				n += 1
				out[n] = value()
				ws()
				local d = string.sub(s, pos, pos)
				pos += 1
				if d == "]" then
					return out
				elseif d ~= "," then
					fail()
				end
			end
		elseif c == '"' then
			return str()
		elseif string.sub(s, pos, pos + 3) == "true" then
			pos += 4
			return true
		elseif string.sub(s, pos, pos + 4) == "false" then
			pos += 5
			return false
		elseif string.sub(s, pos, pos + 3) == "null" then
			pos += 4
			return nil
		end
		local text = string.match(s, "^-?%d+%.?%d*[eE]?[-+]?%d*", pos)
		if not text or text == "" then
			fail()
		end
		pos += #text
		return tonumber(text) or fail()
	end
	local v = value()
	ws()
	if pos <= #s then
		error("Can't parse JSON", 2)
	end
	return v
end

---------------------------------------------------------------------------------------------------
-- the world the program starts in

local game = newInstance("DataModel")
instData[game].props.Name = "Game"
local function addService(name)
	return classes.DataModel.methods.GetService(game, name)
end
local SERVICES = {
	"Workspace", "Players", "Lighting", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage",
	"StarterGui", "StarterPack", "StarterPlayer", "Teams", "SoundService", "Chat", "RunService", "HttpService",
	"TweenService", "Debris", "CollectionService", "UserInputService", "ContextActionService", "MarketplaceService",
	"TextService", "PathfindingService", "BadgeService", "GroupService", "SocialService", "PhysicsService",
	"LocalizationService", "GuiService", "TeleportService", "MessagingService", "ProximityPromptService",
	"DataStoreService", "MemoryStoreService",
}
for _, name in SERVICES do
	addService(name)
end
local workspace = findChild(game, "Workspace")
Players = findChild(game, "Players")
local RunService = findChild(game, "RunService")
local UserInputService = findChild(game, "UserInputService")
local ContextActionService = findChild(game, "ContextActionService")
beatSignals = { "Stepped", "PreSimulation", "PostSimulation", "Heartbeat", "RenderStepped" }

local script
do
local camera = newInstance("Camera")
reparent(camera, workspace, 1)
instData[camera].props.CFrame = cf(0, 10, 20, 1, 0, 0, 0, 1, 0, 0, 0, 1)
instData[workspace].props.CurrentCamera = camera
local baseplate = newInstance("Part")
instData[baseplate].props.Name = "Baseplate"
instData[baseplate].props.Anchored = true
instData[baseplate].props.Size = vcreate(512, 20, 512)
instData[baseplate].props.CFrame = cf(0, -10, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
instData[baseplate].props.Position = vcreate(0, -10, 0)
reparent(baseplate, workspace, 1)
local spawnLocation = newInstance("SpawnLocation")
instData[spawnLocation].props.Anchored = true
instData[spawnLocation].props.CFrame = cf(0, 0.5, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
instData[spawnLocation].props.Position = vcreate(0, 0.5, 0)
reparent(spawnLocation, workspace, 1)

local function makeCharacter(player, x)
	local name = instData[player].props.Name
	local model = newInstance("Model")
	instData[model].props.Name = name
	local function part(partName, size, y)
		local p = newInstance("Part")
		local pd = instData[p].props
		pd.Name = partName
		pd.Size = size
		pd.CFrame = cf(x, y, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
		pd.Position = vcreate(x, y, 0)
		reparent(p, model, 1)
		return p
	end
	local root = part("HumanoidRootPart", vcreate(2, 2, 1), 3)
	instData[root].props.Transparency = 1
	part("Head", vcreate(2, 1, 1), 4.5)
	part("Torso", vcreate(2, 2, 1), 3)
	local humanoid = newInstance("Humanoid")
	instData[humanoid].props.DisplayName = instData[player].props.DisplayName
	instData[humanoid].props.RootPart = root
	reparent(humanoid, model, 1)
	instData[model].props.PrimaryPart = root
	return model
end

local function makePlayer(name, userId, x)
	local player = newInstance("Player")
	local d = instData[player].props
	d.Name = name
	d.DisplayName = name
	d.UserId = userId
	d.AccountAge = 100 * userId
	for _, child in { "Backpack", "PlayerGui", "PlayerScripts" } do
		reparent(newInstance(child), player, 1)
	end
	return player
end

local player1 = makePlayer("Player1", 1, 0)
reparent(player1, Players, 1)
local character1 = makeCharacter(player1, 0)
reparent(character1, workspace, 1)
instData[player1].props.Character = character1
script = newInstance(if client then "LocalScript" else "Script")
instData[script].props.Name = "Main"
if client then
	instData[Players].props.LocalPlayer = player1
	reparent(script, findChild(player1, "PlayerScripts"), 1)
else
	reparent(script, findChild(game, "ServerScriptService"), 1)
end

-- the fixed story: Player2 joins at 1 s and leaves at 3 s, E goes down at 1.5 s and up 0.1 s
-- later, and the mouse clicks at 2 s
local function input(kind, key, state)
	local obj = newInstance("InputObject")
	local d = instData[obj].props
	d.UserInputType = enumItem("UserInputType", kind)
	if key then
		d.KeyCode = enumItem("KeyCode", key)
	end
	d.UserInputState = enumItem("UserInputState", state)
	d.Position = vcreate(960, 540, 0)
	return obj
end
local function press(kind, key, down)
	local obj = input(kind, key, if down then "Begin" else "End")
	local item = if key then enumItem("KeyCode", key) else enumItem("UserInputType", kind)
	keysDown[item] = down or nil
	fireSignal(signalOf(UserInputService, if down then "InputBegan" else "InputEnded"), obj, false)
	local actions = instData[ContextActionService].actions
	if actions then
		local names = {}
		for name in actions do
			tinsert(names, name)
		end
		tsort(names)
		for _, name in names do
			local a = actions[name]
			if a and (tfind(a.keys, item) or tfind(a.keys, enumItem("UserInputType", kind))) then
				task.spawn(a.fn, name, enumItem("UserInputState", if down then "Begin" else "End"), obj)
			end
		end
	end
end
local STORY = {
	{ 60, function()
		local p = makePlayer("Player2", 2, 10)
		reparent(p, Players, 1)
		fire(Players, "PlayerAdded", p)
		task.defer(function()
			if instData[p].parent then
				local character = makeCharacter(p, 10)
				reparent(character, workspace, 1)
				setProp(p, "Character", character, 1)
				fire(p, "CharacterAdded", character)
			end
		end)
	end },
	{ 90, function() press("Keyboard", "E", true) end },
	{ 96, function() press("Keyboard", "E", false) end },
	{ 120, function() press("MouseButton1", nil, true) end },
	{ 121, function() press("MouseButton1", nil, false) end },
	{ 180, function()
		local p = findChild(Players, "Player2")
		if p then
			fire(Players, "PlayerRemoving", p)
			local character = instData[p].props.Character
			if character then
				fire(p, "CharacterRemoving", character)
				destroy(character)
			end
			reparent(p, nil, 1)
		end
	end },
}
for _, step in STORY do
	schedule(step[1], step[2], nil)
end

end

local function beatBusy()
	if #internalBeat > 0 then
		return true
	end
	local d = instData[RunService]
	for _, name in beatSignals do
		local s = d.signals[name]
		if s and signalBusy(s) then
			return true
		end
	end
	return false
end

local function beat()
	local dt = FRAME
	local d = instData[RunService]
	local s = d.signals.Stepped
	if s then fireSignal(s, now(), dt) end
	s = d.signals.PreSimulation
	if s then fireSignal(s, dt) end
	s = d.signals.PostSimulation
	if s then fireSignal(s, dt) end
	local list = internalBeat
	internalBeat = {}
	for _, tween in list do
		if activeTweens[tween] then
			stepTween(tween)
			if activeTweens[tween] then
				tinsert(internalBeat, tween)
			end
		end
	end
	s = d.signals.Heartbeat
	if s then fireSignal(s, dt) end
	s = d.signals.RenderStepped
	if s then fireSignal(s, dt) end
end

-- runs whatever is due, frame by frame, until nothing waits or the frame limit
local function drain(limit)
	runDue()
	while frame < limit do
		local busy = beatBusy()
		-- per-frame connections that never let go are normal: once the story is over and nothing
		-- else is waiting, they've had their turn
		if #tasks == 0 and (not busy or frame >= QUIET_AFTER) then
			break
		end
		if busy then
			frame += 1
		else
			local soonest = math.huge
			for _, t in tasks do
				soonest = math.min(soonest, t.at)
			end
			if soonest > limit then
				break
			end
			frame = math.max(frame + 1, soonest)
		end
		runDue()
		if busy then
			beat()
			runDue()
		end
	end
end

-- runs the main chunk as a thread, then the scheduler until nothing is waiting (per-frame
-- connections count only until 4 s, when the story's over) or two virtual minutes have passed,
-- then BindToClose. Returns true and what the chunk returned, or false and its error; anything
-- still running after that just stops
function hooks.run(main, ...)
	local args = tpack(...)
	local final
	local thread = cocreate(function()
		final = tpack(pcall(main, tunpack(args, 1, args.n)))
	end)
	resumeThread(thread)
	drain(MAX_FRAMES)
	-- then BindToClose's handlers, with the 30 s Roblox gives them
	local closing = instData[game].closing
	if closing then
		for _, fn in closing do
			task.spawn(fn)
		end
		drain(frame + 30 * 60)
	end
	if final == nil then
		return false, "rosetta: the main chunk yielded and nothing resumed it"
	elseif not final[1] then
		return false, tostring(final[2])
	end
	return tunpack(final, 1, final.n)
end

---------------------------------------------------------------------------------------------------
-- the dump: every Instance under game with the properties that aren't their defaults, its
-- attributes and tags, then every data store's keys

function valuesEqual(a, b)
	if rawequal(a, b) then
		return true
	end
	local ka, kb = kindOf(a), kindOf(b)
	if ka ~= kb then
		return false
	end
	if ka == "number" then
		return a == b or (a ~= a and b ~= b)
	end
	return (ka == "Vector3" or valueData[a] ~= nil) and a == b
end

local function show(v, depth)
	local kind = kindOf(v)
	if kind == "string" then
		return string.format("%q", v)
	elseif kind == "number" then
		if v ~= v then
			return "nan"
		end
		return tostring(v)
	elseif kind == "Instance" then
		local d = instData[v]
		if d.parent == nil and d.class.name ~= "DataModel" then
			return "<" .. d.class.name .. " " .. d.props.Name .. ", no parent>"
		end
		return fullName(v)
	elseif kind == "table" then
		depth = depth or 0
		if depth > 3 then
			return "{...}"
		end
		local parts = {}
		for k, x in v do
			tinsert(parts, show(k, depth + 1) .. "=" .. show(x, depth + 1))
		end
		tsort(parts)
		return "{" .. tconcat(parts, ", ") .. "}"
	elseif kind == "nil" or kind == "boolean" or kind == "EnumItem" then
		return tostring(v)
	elseif kind == "function" or kind == "thread" then
		return kind
	end
	return kind .. "(" .. tostring(v) .. ")"
end

-- a part's other views of its CFrame and its Color
local DERIVED = { Position = true, Orientation = true, Rotation = true, BrickColor = true }

local function dumpInstance(inst, path, out)
	local d = instData[inst]
	local c = d.class
	local props = {}
	local seen = {}
	local k = c
	while k do
		for name, spec in k.props do
			if not seen[name] and name ~= "Parent" and name ~= "ClassName" and name ~= "Name" and not (DERIVED[name] and isA(c, "BasePart")) then
				seen[name] = true
				local v = getProp(inst, name)
				if not valuesEqual(v, spec.default) then
					tinsert(props, name .. "=" .. show(v))
				end
			end
		end
		k = k.super
	end
	tsort(props)
	for name, v in d.attributes do
		tinsert(props, "@" .. name .. "=" .. show(v))
	end
	tsort(props)
	if #d.tags > 0 then
		tinsert(props, "tags=" .. tconcat(d.tags, ","))
	end
	tinsert(out, path .. " " .. c.name .. (if #props > 0 then " " .. tconcat(props, " ") else ""))
	local names = {}
	for _, child in d.children do
		local name = instData[child].props.Name
		names[name] = (names[name] or 0) + 1
		local suffix = if names[name] > 1 then "#" .. names[name] else ""
		dumpInstance(child, path .. "." .. name .. suffix, out)
	end
end

function hooks.dump()
	local out = {}
	dumpInstance(game, "game", out)
	for _, key in storeOrder do
		local store = stores[key]
		local data = instData[store].extra.data
		local keys = {}
		for k in data do
			tinsert(keys, k)
		end
		tsort(keys)
		for _, k in keys do
			tinsert(out, "store " .. instData[store].extra.label .. " " .. string.format("%q", k) .. " = " .. show(data[k]))
		end
	end
	return out
end

---------------------------------------------------------------------------------------------------
-- globals

local G = globals
G.game = game
G.Game = game
G.workspace = workspace
G.Workspace = workspace
G.script = script
G.Instance = Instance
G.Vector3 = Vector3
G.Vector2 = Vector2
G.CFrame = CFrame
G.Color3 = Color3
G.UDim = UDim
G.UDim2 = UDim2
G.NumberRange = NumberRange
for name, t in types do
	G[name] = t
end
G._VERSION = "Luau"
G.TweenInfo = TweenInfo
G.Enum = Enum
G.Random = Random
G.task = task
G.wait = wait
G.delay = delay
G.spawn = spawn
G.Delay = delay
G.Spawn = spawn
G.Wait = wait
G.tick = function() return 1700000000 + now() end
G.time = now
G.elapsedTime = now
G.shared = {}
G.warn = function(...)
	local parts = tpack(...)
	for i = 1, parts.n do
		parts[i] = tostring(parts[i])
	end
	print("warn: " .. tconcat(parts, " ", 1, parts.n))
end
-- the clocks all read the virtual one, in UTC
local os = tclone(G.os)
local osTime, osDate = os.time, os.date
os.clock = function() return now() end
os.time = function(t)
	if t == nil then
		return math.floor(1700000000 + now())
	end
	return osTime(t)
end
os.date = function(format, at)
	format = string.gsub(format or "%c", "^!?", "!")
	return osDate(format, at or os.time())
end
G.os = tfreeze(os)
G.settings = function() return newInstance("Folder") end
G.UserSettings = function() return newInstance("Folder") end
G.version = function() return "0.600.0.6000000" end
G.printidentity = function() print("Current identity is 2") end

return hooks
