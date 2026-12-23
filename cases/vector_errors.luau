-- Vector3 and Luau's vector are one type, and what they do wrong is behavior too: the text of an
-- error, lowercase fields, a key cut at a NUL (which a constant key gets past and a computed one
-- doesn't). From Luna's Vector3 test, checked against Roblox
local vec: any = vector.create(1, 2, 3)
local Vec3: any = Vector3.new(1, 2, 3)

local function try(tag, f, ...)
	local ok, e = pcall(f, ...)
	print(tag, ok, if type(e) == "string" then (string.gsub(e, "^[^:]*:%d+: ", "")) else e)
end

try("empty key", function() return vec[""] end)
try("function key", function() return vec[print] end)
try("set empty", function() vec[""] = 1 end)
try("set function", function() vec[print] = 1 end)
try("set x", function() vec.x = 1 end)
try("add", function() return vec + 1 end)
try("sub", function() return vec - 1 end)
try("pow", function() return vec ^ 1 end)
try("mul", function() return vec * 2 end)
try("rmul", function() return 2 * vec end)
try("idiv", function() return vec // 2 end)
try("call", vec)
try("less", function() return vec < Vec3 end)
try("concat", function() return "v" .. vec end)
try("len", function() return #vec end)

try("magnitude", function() return Vec3.magnitude == vec.Magnitude end)
try("unit", function() return Vec3.unit == vec.Unit end)
try("dot", function() return Vec3.dot end)

-- a constant key is read by the VM itself, which stops at the NUL; a computed one isn't
try("nul constant", function() return vec["x\0"] end)
try("nul computed", function(k) return vec[k] end, "x\0")
try("computed", function(k) return vec[k] end, "Y")

print(vec == Vec3, rawequal(vec, Vec3), type(vec), typeof(vec), type(Vec3), typeof(Vec3))
print(vector.dot(vec, Vec3) == vec:Dot(Vec3), vec:Cross(vector.create(0, 0, 1)), Vec3:Lerp(vector.zero, 0.5))
local t = { [vec] = "same key" }
print(t[Vec3], t[Vector3.new(1, 2, 3)], t[vec * 1])
