--!rosetta-input 11 4242 777777
-- an expression written out from the input, then tokenized, parsed by precedence climbing and
-- evaluated two ways: mutual recursion, string scanning and early returns with several values
local seed = ...
local state = seed
local function rand(n)
	state = (state * 16807 + 11) % 2147483647
	return state % n
end

local function write(depth)
	if depth == 0 or rand(5) == 0 then
		return if rand(3) == 0 then "x" else tostring(rand(30))
	end
	local op = ({ "+", "-", "*", "^", "<", "&" })[1 + rand(6)]
	local left, right = write(depth - 1), write(depth - 1)
	if rand(2) == 0 then
		return "(" .. left .. " " .. op .. " " .. right .. ")"
	end
	return (if rand(6) == 0 then "-" else "") .. left .. op .. right
end

local function tokenize(text)
	local tokens, i = {}, 1
	while i <= #text do
		local c = string.sub(text, i, i)
		if c == " " then
			i += 1
			continue
		end
		local digits = string.match(text, "^%d+", i)
		if digits then
			tokens[#tokens + 1] = { kind = "num", value = tonumber(digits) }
			i += #digits
		else
			tokens[#tokens + 1] = { kind = if c == "x" then "var" else c }
			i += 1
		end
	end
	return tokens
end

local PREC = { ["&"] = 1, ["<"] = 2, ["+"] = 3, ["-"] = 3, ["*"] = 4, ["^"] = 6 }
local function parse(tokens)
	local at = 1
	local expression
	local function atom()
		local t = tokens[at]
		if t == nil then
			return nil, "unexpected end"
		end
		at += 1
		if t.kind == "num" then
			return { "num", t.value }
		elseif t.kind == "var" then
			return { "var" }
		elseif t.kind == "-" then
			local inner, err = expression(5)
			if not inner then
				return nil, err
			end
			return { "neg", inner }
		elseif t.kind == "(" then
			local inner, err = expression(1)
			if not inner then
				return nil, err
			elseif not tokens[at] or tokens[at].kind ~= ")" then
				return nil, "expected )"
			end
			at += 1
			return inner
		end
		return nil, "unexpected " .. t.kind
	end
	function expression(min)
		local left, err = atom()
		while left do
			local t = tokens[at]
			local p = t and PREC[t.kind]
			if not p or p < min then
				break
			end
			at += 1
			local right
			right, err = expression(if t.kind == "^" then p else p + 1)
			if not right then
				return nil, err
			end
			left = { t.kind, left, right }
		end
		return left, err
	end
	local tree, err = expression(1)
	if tree and at <= #tokens then
		return nil, "trailing " .. tokens[at].kind
	end
	return tree, err
end

local function eval(node, x)
	local kind = node[1]
	if kind == "num" then
		return node[2]
	elseif kind == "var" then
		return x
	elseif kind == "neg" then
		return -eval(node[2], x)
	end
	local a = eval(node[2], x)
	if kind == "&" and a == 0 then
		return 0
	end
	local b = eval(node[3], x)
	return if kind == "+" then a + b
		elseif kind == "-" then a - b
		elseif kind == "*" then (a * b) % 10007
		elseif kind == "^" then (a % 7) ^ (b % 4)
		elseif kind == "<" then (if a < b then 1 else 0)
		else b
end
local function show(node)
	if node[1] == "num" then
		return tostring(node[2])
	elseif node[1] == "var" then
		return "x"
	elseif node[1] == "neg" then
		return "(-" .. show(node[2]) .. ")"
	end
	return "(" .. show(node[2]) .. node[1] .. show(node[3]) .. ")"
end

for n = 1, 8 do
	local text = write(1 + n % 4)
	if n % 4 == 0 then
		text = string.sub(text, 1, #text - 1 - rand(2))
	end
	local tree, err = parse(tokenize(text))
	if tree then
		print(n, text, show(tree), eval(tree, 3), eval(tree, rand(50)))
	else
		print(n, text, "error", err)
	end
end
