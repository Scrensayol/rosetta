--!rosetta-input 3 58 90210
-- a small stack machine running programs written from the input: dispatch through a long
-- if/elseif chain and through a table of closures, jumps inside the machine's own code, and a loop
-- with several ways out
local seed = ...
local state = seed % 2147483647
local function rand(n)
	state = (state * 48271) % 2147483647
	return state % n
end

local OPS = { "push", "add", "sub", "mul", "dup", "swap", "jz", "jmp", "emit", "over" }
local function assemble(length)
	local code = {}
	for i = 1, length do
		local op = OPS[1 + rand(#OPS)]
		local arg = nil
		if op == "push" then
			arg = rand(20) - 6
		elseif op == "jz" or op == "jmp" then
			arg = 1 + rand(length)
		end
		code[i] = { op = op, arg = arg }
	end
	return code
end

local function run(code, fuel)
	local stack, top, pc, out = {}, 0, 1, {}
	local reason
	while true do
		if fuel == 0 then
			reason = "fuel"
			break
		end
		fuel -= 1
		local ins = code[pc]
		if not ins then
			reason = if pc > #code then "end" else "lost"
			break
		end
		pc += 1
		local op, arg = ins.op, ins.arg
		if op == "push" then
			top += 1
			stack[top] = arg
		elseif op == "jmp" then
			pc = arg
		elseif top == 0 then
			if op == "emit" then
				reason = "underflow"
				break
			end
			continue
		elseif op == "emit" then
			out[#out + 1] = stack[top]
			top -= 1
			if #out >= 8 then
				return out, "full", fuel
			end
		elseif op == "dup" then
			stack[top + 1] = stack[top]
			top += 1
		elseif op == "jz" then
			local v = stack[top]
			top -= 1
			if v == 0 or v < 0 and v % 2 == 0 then
				pc = arg
			end
		elseif top < 2 then
			continue
		else
			local b, a = stack[top], stack[top - 1]
			if op == "swap" then
				stack[top], stack[top - 1] = a, b
			elseif op == "over" then
				top += 1
				stack[top] = a
			else
				top -= 1
				stack[top] = if op == "add" then a + b elseif op == "sub" then a - b else (a * b) % 1009
			end
		end
	end
	return out, reason, fuel
end

for n = 1, 6 do
	local code = assemble(8 + rand(20))
	local out, reason, left = run(code, 200)
	print(n, #code, reason, left, table.concat(out, " "))
end

-- the same thing through closures that share their state
local function machine(limit)
	local acc, steps = 0, 0
	local ops
	ops = {
		add = function(x) acc += x return acc < limit end,
		flip = function() acc = -acc return true end,
		twice = function(x) return ops.add(x) and ops.add(x) end,
		stop = function() return false, "stopped" end,
	}
	return function(name, x)
		steps += 1
		local go, why = ops[name](x)
		return go, why or acc, steps
	end
end
local step = machine(60 + rand(40))
local names = { "add", "flip", "twice", "add", "twice", "stop" }
for _ = 1, 30 do
	local go, value, steps = step(names[1 + rand(6)], rand(25))
	if not go then
		print("machine", value, steps)
		break
	end
end
