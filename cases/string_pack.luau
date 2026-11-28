-- binary strings: string.pack and unpack over integer sizes, endianness, floats, zero-terminated
-- and length-prefixed strings, and the formatting and byte functions around them
local function hex(s)
	return (s:gsub(".", function(c)
		return string.format("%02x", c:byte())
	end))
end

print(hex(string.pack("<i4", -2)), hex(string.pack(">I2", 513)), hex(string.pack("<i8", 2 ^ 40 + 7)))
print(hex(string.pack("<d", 1.5)), hex(string.pack(">f", -0.25)))
print(hex(string.pack("z", "hi")), hex(string.pack("s1", "abc")), hex(string.pack(">s2", "")))
print(string.packsize("<i4i2d"), string.packsize("bBhH"))

local blob = string.pack("<i4 z d s1 B", -123456, "name", 3.25, "xyz", 255)
print(#blob)
local a, b, c, d, e, nextpos = string.unpack("<i4 z d s1 B", blob)
print(a, b, c, d, e, nextpos)
print(string.unpack("<B", blob, 5))

-- round trips over many values
local total = 0
for i = -5, 5 do
	local v = i * 1000003
	local back = string.unpack("<i8", string.pack("<i8", v))
	if back == v then
		total += 1
	end
end
print("round trips", total)

print(pcall(string.pack, "i17", 1))
print(pcall(string.unpack, "<i4", "ab"))

-- byte, char and sub with negative and out-of-range indices
local s = "Hello, Rosetta"
print(s:byte(-3, -1))
print(s:byte(100), select("#", s:byte(100)))
print(string.char(72, 105, 0, 33):len(), hex(string.char(0, 255)))
print(s:sub(-7), s:sub(8, -4), s:sub(0), s:sub(20), s:sub(5, 2) == "")

-- rep with a separator, reverse, and format's corners
print(("ab"):rep(3, "|"), ("x"):rep(0), ("x"):rep(-1) == "", ("abc"):reverse())
print(string.format("%5.2f|%-6s|%06d|%x|%X|%o", 3.14159, "ab", -42, 255, 255, 8))
print(string.format("%q", "tab\tnew\nline\0zero\"quote\\"))
print(string.format("%g %g %g", 1e20, 0.1, 100))
print(string.format("%s %s", 12, "x"), string.format("%%"), string.format("%c%c", 76, 117), pcall(string.format, "%s", nil))
print(pcall(string.format, "%d", 1.5))

-- find and match with special characters, plain finds, anchors and captures
print(("a.b.c"):find(".", 1, true), ("a.b.c"):find("%."), ("a+b"):find("+", 1, true))
print(("key = value"):match("^(%w+)%s*=%s*(%w+)$"))
print(("[tag]"):match("%[(.-)%]"), ("f(a, b)"):match("%((.*)%)"))
print(("x1y22z333"):gsub("%d+", function(n)
	return "<" .. #n .. ">"
end))
print(("hello"):gsub("", "-"))
print(("abc"):gsub("%w", "%0%0"), ("abc"):gsub("(a)(b)", "%2%1"))
for k, v in ("a=1, b=22, c=333"):gmatch("(%a)=(%d+)") do
	print(k, tonumber(v) + 1)
end
