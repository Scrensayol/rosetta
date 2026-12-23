-- vector.one.Dot is one import, worked out once when the chunk loads, so it's the same function
-- every time it's written. (vector.one).Dot indexes a vector while running, and every index makes
-- a new one. The parentheses are the only difference, and == can tell. From Luna's Vector3 test,
-- checked against Roblox
print(vector.one.Dot == vector.one.Dot)
print((vector.one).Dot ~= (vector.one).Dot)
print(vector.one["Dot"] ~= vector.one["Dot"])
print(Vector3.one.Dot == Vector3.one.Dot)
print(Vector3.one.Dot ~= vector.one.Dot)

local one = vector.one
local dot = one.Dot
print(dot == one.Dot, dot == dot, dot(one, one), one:Dot(one))
