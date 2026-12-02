-- constants that only come back if every bit does: NaN's sign, -0, denormals, the integers past
-- 2^53, sums that need all 17 digits, float32 vector components, and strings a long bracket or a
-- careless escape would change. Every number is printed as its eight bytes, so "close" fails
local function bits(x)
	return table.concat({ string.byte(string.pack("<d", x), 1, -1) }, ".")
end
local function fbits(x)
	return table.concat({ string.byte(string.pack("<f", x), 1, -1) }, ".")
end

local nan = 0 / 0
local negnan = -(0 / 0)
local zero, negzero = 0, -0
print("nan", bits(nan), bits(negnan), bits(-nan), bits(math.huge - math.huge))
print("zero", bits(zero), bits(negzero), bits(-zero), bits(0 * -1), bits(-0 + 0), bits(1 / -math.huge))
print("inf", bits(1e308 * 10), bits(-1e308 * 10), 1 / negzero, 1 / zero)
print("denormal", bits(5e-324), bits(4.9406564584124654e-324 / 2), bits(2.2250738585072014e-308 / 3), bits(2 ^ -1074))
print("big", bits(2 ^ 53 + 1), bits(9007199254740993), bits(2 ^ 63), bits(-2 ^ 63), bits(2 ^ 1023 * 1.5))
print("digits", bits(0.1 + 0.2), bits(1 / 3), bits(1e23), bits(123456789.123456789), bits(-1.7976931348623157e308))
print("ints", 2 ^ 53, 2 ^ 53 + 1, 1e15, 1e16, 123456789012345678)
print("mod", bits(-0 % 1), bits(5 % -0), bits(-5 % math.huge), bits(5 % -math.huge), bits(-7 // 2), bits(7 // -0))

-- folded into one constant at -O2, worked out at run time below that
local third = 1 / 3
local sum = third + third + third
print("fold", bits(sum), bits(third * 3), sum == 1, bits(2 ^ 0.5 * 2 ^ 0.5))

-- a vector constant keeps float32 components: 0.1 isn't 0.1, 1e39 overflows, and 2^24+1 rounds
local v = Vector3.new(0.1, 1e39, 16777217)
print("vector", fbits(v.X), fbits(v.Y), fbits(v.Z), v.X == 0.1)
local w = Vector3.new(-0, 0 / 0, 1e-45)
print("vector2", fbits(w.X), fbits(w.Y) == fbits(0 / 0) or fbits(w.Y) == fbits(-(0 / 0)), fbits(w.Z))

-- table keys: -0 and 0 are one key, 1 and 1.0 are one key, "1" is another; NaN can't be a key
local t = {}
t[0] = "zero"
t[-0] = "negzero"
t[1] = "one"
t[1.0] = "onepointoh"
t["1"] = "string one"
t[2 ^ 53] = "big"
t[2 ^ 53 + 1] = "bigger"
print("keys", t[0], t[1], t["1"], t[2 ^ 53], #t)
print("nan key", pcall(function()
	local u = {}
	u[0 / 0] = 1
end))

-- strings: carriage returns (a long bracket turns \r\n into \n), a leading newline (a long bracket
-- drops it), closers inside, NUL, bytes that aren't UTF-8, and the keyword-ish field names
local s1 = "a\r\nb\rc\n"
local s2 = "\nleading"
local s3 = "]]=]==]]"
local s4 = "nul\0in\0the\0middle\0"
local s5 = "\xff\xfe\x80\xc0\xaf"
local s6 = "\u{7FF}\u{FFFF}\u{10FFFF}"
for _, s in { s1, s2, s3, s4, s5, s6 } do
	print("str", #s, table.concat({ string.byte(s, 1, -1) }, ","))
end
local fields = { ["end"] = 1, ["goto"] = 2, ["continue"] = 3, ["type"] = 4, ["café"] = 5, ["a b"] = 6, [""] = 7, ["1x"] = 8, ["_"] = 9 }
local names = {}
for k, n in fields do
	names[n] = k
end
print("fields", table.concat(names, "|"), fields["end"], fields.continue, fields.type, fields["café"])
print("interp", `{s4}|{#s5}|{s3}|{-0}|{0 / 0 ~= 0 / 0}|{2 ^ 53 + 1}`)
