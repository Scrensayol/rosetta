--!rosetta-input 3 99 4096
-- the input drives control flow, not just values: a string built from the number, parsed back,
-- and a recursive descent over it. Rosetta runs it with the numbers above, and in the private
-- section with ones nobody else sees
local n = ...
local digits = tostring(n * 7919 % 1000003)
local expr = {}
for i = 1, #digits do
	expr[#expr + 1] = digits:sub(i, i)
	if i < #digits then
		local d = tonumber(digits:sub(i, i)) :: number
		expr[#expr + 1] = if d % 3 == 0 then "+" elseif d % 3 == 1 then "*" else "-"
	end
end
local src = table.concat(expr)
print(src)

local pos = 1
local function peek()
	return src:sub(pos, pos)
end
local term, expression
function term()
	local v = tonumber(peek()) :: number
	pos += 1
	while peek() == "*" do
		pos += 1
		v *= tonumber(peek()) :: number
		pos += 1
	end
	return v
end
function expression()
	local v = term()
	while true do
		local op = peek()
		if op == "+" then
			pos += 1
			v += term()
		elseif op == "-" then
			pos += 1
			v -= term()
		else
			break
		end
	end
	return v
end
print(expression(), pos)

-- goto-like control: break and continue picked by the input's digits
local kept = {}
for i = 1, #digits do
	local d = tonumber(digits:sub(i, i)) :: number
	if d == 0 then
		continue
	end
	if d == 9 then
		break
	end
	kept[#kept + 1] = d * i
end
print(#kept, table.concat(kept, ","))

local co = coroutine.wrap(function(limit)
	for i = 1, limit do
		coroutine.yield(i * n % 13)
	end
	return "done"
end)
local got = { co(n % 5 + 2) }
for _ = 1, n % 5 + 2 do
	got[#got + 1] = co()
end
print(table.concat(got, " "))
