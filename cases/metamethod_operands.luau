-- operand order through metamethods: every arithmetic and concat metamethod logs which operand
-- came first. `1 + v` calls __add(1, v), `v + 1` calls __add(v, 1), a .. b .. c concatenates
-- right to left, and unary minus passes its operand twice
local log = {}
local function flush(label)
	print(label, table.concat(log, " "))
	table.clear(log)
end

local V = {}
local function v(name)
	return setmetatable({ name = name }, V)
end
local function nameOf(x)
	return if type(x) == "table" then x.name else tostring(x)
end
for _, op in { "add", "sub", "mul", "div", "idiv", "mod", "pow", "concat", "unm" } do
	V["__" .. op] = function(x, y)
		log[#log + 1] = op .. "(" .. nameOf(x) .. "," .. nameOf(y) .. ")"
		return v(op .. "<" .. nameOf(x) .. ">")
	end
end
V.__len = function(x)
	log[#log + 1] = "len(" .. x.name .. ")"
	return 3
end

local p, q, r = v("p"), v("q"), v("r")
local _ = p + 1, 1 + p, p - q, q - p, 2 * p, p / 2, 2 // p, p % 3, 3 ^ p
flush("arith")
local s = p .. q .. r
flush("concat3")
local t = "x" .. p .. "y"
flush("concat mixed")
local u = (p .. q) .. r
flush("concat grouped")
print(nameOf(s), nameOf(t), nameOf(u))
local w = -p
flush("unm")
print(#p + 1, -(-p).name:len())
flush("len")

-- a chain of the same operator: left to right for +, right to left for .. and ^
local chain = p + q + r
flush("chain add")
local power = p ^ q ^ r
flush("chain pow")
print(nameOf(chain), nameOf(power))

-- constants folded on the left still reach the metamethod on the left
local k = 10
local left = k - p
local right = p - k
flush("constant sides")
print(nameOf(left), nameOf(right))

-- compound assignment reads the target once
local holder = { val = p }
local function get()
	log[#log + 1] = "get"
	return holder
end
get().val += q
flush("compound")
print(nameOf(holder.val))
