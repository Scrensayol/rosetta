-- the newer half of Luau, dense: compound assignment whose target has side effects (the index is
-- worked out once, not twice), floor division at its edges, if-expressions inside conditions and
-- arguments, interpolation with nested calls and braces, generalized iteration with __iter,
-- buffers, the vector library, and attributes
local calls = 0
local function key(k)
	calls += 1
	return k
end
local t = { a = 1, b = { c = 2 }, [3] = 4 }
t[key("a")] += 10
t.b[key("c")] *= 3
t[key(3)] //= 3
t[key("a")] ..= "!"
local s = "x"
s ..= s .. s
print("compound", t.a, t.b.c, t[3], s, calls)

local function counter()
	local n = 0
	return function()
		n += 1
		return n
	end
end
local next1 = counter()
local arr = { 0, 0, 0 }
arr[next1()] += next1() * 10
print("order", arr[1], arr[2], arr[3], next1())

print("idiv", 7 // 2, -7 // 2, 7 // -2, 7.5 // 2, -0.5 // 1, 1 // 0, -1 // 0, 0 // 0 ~= 0 // 0, 5 // math.huge, -5 // math.huge)
print("mod", 7 % 3, -7 % 3, 7 % -3, 5.5 % 2, -5.5 % 2, 5 % math.huge, -5 % math.huge)

local function classify(x)
	return if x == nil then "nil" elseif type(x) == "number" then if x ~= x then "nan" elseif x < 0 then "neg" else "num" else typeof(x)
end
local flags = {}
for _, x in { 1, -1, 0 / 0, "s", nil, true } do
	if (if x then classify(x) else "falsy") == "num" or (if type(x) == "string" then #x > 0 else false) then
		flags[#flags + 1] = classify(x)
	end
end
print("ifexpr", table.concat(flags, ","), classify(nil), classify(0 / 0), classify(Vector3.new(1, 2, 3)))

local name, n = "world", 3
print(`interp {name} {n + 1} {`nested {n * 2} {`deeper {name:upper()}`}`} \{literal\} {if n > 2 then "big" else "small"}`)
print(`{select("#", 1, nil, 3)}{("x"):rep(n)}{({ 1, 2, 3 })[n]}{#`{name}`}`)

local Range = {}
Range.__index = Range
Range.__iter = function(self)
	local i = self.from - self.step
	return function()
		i += self.step
		if i <= self.to then
			return i, i * i
		end
		return nil
	end
end
local r = setmetatable({ from = 1, to = 9, step = 3 }, Range)
local seen = {}
for i, sq in r do
	seen[#seen + 1] = `{i}:{sq}`
end
for k, v in { 10, 20, x = 30 } do
	seen[#seen + 1] = `{k}={v}`
end
print("iter", table.concat(seen, " "))

local b = buffer.create(16)
buffer.writei32(b, 0, -123456)
buffer.writef32(b, 4, 0.1)
buffer.writeu16(b, 8, 65535)
buffer.writestring(b, 10, "hey")
buffer.writei8(b, 13, -1)
print("buffer", buffer.readi32(b, 0), buffer.readf32(b, 4), buffer.readu16(b, 8), buffer.readstring(b, 10, 3), buffer.readu8(b, 13), buffer.len(b), buffer.tostring(b):byte(14))

local v1, v2 = vector.create(1, 2, 3), vector.create(-4, 0.5, 2)
print("vector", vector.dot(v1, v2), vector.cross(v1, v2), vector.magnitude(vector.create(3, 4, 0)), vector.floor(v2), vector.abs(v2), v1 + v2 * 2, -v1, v1 / 2, v1 // 2)
print("vector2", vector.min(v1, v2), vector.max(v1, v2), vector.clamp(vector.create(5, -5, 0), vector.create(0, 0, 0), vector.create(1, 1, 1)), vector.sign(v2), v1 == vector.create(1, 2, 3))

@native
local function hot(x: number, y: number): number
	local acc = 0
	for i = 1, x do
		acc += i * y
	end
	return acc
end
@checked
local function checked(a: string): number
	return #a
end
print("attrs", hot(100, 0.5), checked("abc"))

local wrapped: (number) -> number = function(x)
	return x * 2
end
local casted = (wrapped :: any)(21)
print("types", casted, typeof(wrapped), (1 :: number) + 1)
