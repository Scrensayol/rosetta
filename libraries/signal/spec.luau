-- RbxUtil runs its tests with ci/Test.luau, which is inlined here as upstream has it (MIT, same
-- repository) up to its runner, except that each test prints one line. Then the module's own
-- init.test.luau, whose require(script.Parent) is require("signal")
export type TestExpect = {
	Not: (self: TestExpect) -> TestExpect,
	ToBe: (self: TestExpect, value: any) -> (),
	ToBeNaN: (self: TestExpect, value: any) -> (),
	ToBeNil: (self: TestExpect) -> (),
	ToBeOk: (self: TestExpect) -> (),
	ToBeTruthy: (self: TestExpect) -> (),
	ToBeFalsy: (self: TestExpect) -> (),
	ToThrow: (self: TestExpect, err: any?) -> (),
	ToHaveLength: (self: TestExpect, length: number) -> (),
	ToHaveProperty: (self: TestExpect, property: string) -> (),
	ToBeGreaterThan: (self: TestExpect, value: number) -> (),
	ToBeGreaterThanOrEqual: (self: TestExpect, value: number) -> (),
	ToBeLessThan: (self: TestExpect, value: number) -> (),
	ToBeLessThanOrEqual: (self: TestExpect, value: number) -> (),
	ToContain: (self: TestExpect, value: any) -> (),
	ToBeNear: (self: TestExpect, value: number, epsilon: number) -> (),
	ToBeA: (self: TestExpect, typeOf: string) -> (),
}

local TestExpect = {}
TestExpect.__index = TestExpect

function TestExpect:ToBe(value: any)
	local condition = self.Value == value
	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "!=" else "=="} {value}`, 0)
	end
end

function TestExpect:ToBeNil()
	local condition = self.Value == nil
	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "!=" else "=="} nil`, 0)
	end
end

function TestExpect:ToBeOk()
	local condition = self.Value ~= nil
	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "is not" else "is"} ok`, 0)
	end
end

function TestExpect:ToBeNaN()
	local condition = self.Value ~= self.Value
	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "!=" else "=="} NaN`, 0)
	end
end

function TestExpect:ToThrow(err: any?)
	local condition: boolean
	if err ~= nil then
		condition = (not self.Success) and self.Err == err
	else
		condition = not self.Success
	end

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{if self.Flip then "expected to not throw" else "expected to throw"}`, 0)
	end
end

function TestExpect:ToBeTruthy()
	local condition = not not self.Value

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "not truthy" else "truthy"}`, 0)
	end
end

function TestExpect:ToBeFalsy()
	local condition = not self.Value

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "not falsy" else "falsy"}`, 0)
	end
end

function TestExpect:ToHaveLength(length: number)
	local t = typeof(self.Value)
	local validType = t == "string" or t == "table"
	local condition = validType and #self.Value == length

	if self.Flip and validType then
		condition = not condition
	end

	if not condition then
		if validType then
			error(`{t} length ({#self.Value}) {if self.Flip then "!=" else "=="} {length}`, 0)
		else
			error(`invalid type "{t}" (expected table or string)`, 0)
		end
	end
end

function TestExpect:ToHaveProperty(property: string)
	local t = typeof(self.Value)
	local validType = t == "table"
	local condition = validType and self.Value[property] ~= nil

	if self.Flip and validType then
		condition = not condition
	end

	if not condition then
		if validType then
			error(`table {if self.Flip then "does not contain" else "contains"} property "{property}"`, 0)
		else
			error(`invalid type "{t}" (expected table)`, 0)
		end
	end
end

function TestExpect:ToBeGreaterThan(value: number)
	local condition = self.Value > value

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "<=" else ">"} {value}`, 0)
	end
end

function TestExpect:ToBeGreaterThanOrEqual(value: number)
	local condition = self.Value >= value

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "<" else ">="} {value}`, 0)
	end
end

function TestExpect:ToBeLessThan(value: number)
	local condition = self.Value < value

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then ">=" else "<"} {value}`, 0)
	end
end

function TestExpect:ToBeLessThanOrEqual(value: number)
	local condition = self.Value <= value

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then ">" else "<="} {value}`, 0)
	end
end

function TestExpect:ToContain(value: any)
	local t = typeof(self.Value)
	local valid = t == "table" or t == "string"
	if t == "string" then
		valid = typeof(value) == "string"
	end

	local condition = false

	if valid then
		if t == "table" then
			condition = table.find(self.Value, value) ~= nil
		else
			condition = string.find(self.Value, value) ~= nil
		end
	end

	if self.Flip and valid then
		condition = not condition
	end

	if not condition then
		if valid then
			error(`"{value}" {if self.Flip then "not in" else "in"} {t}`, 0)
		else
			error(`invalid type "{t}" (expected table or string)`, 0)
		end
	end
end

function TestExpect:ToBeA(t: string)
	local condition = typeof(self.Value) == t

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`"{typeof(self.Value)}" {if self.Flip then "!=" else "=="} "{t}"`, 0)
	end
end

function TestExpect:ToBeNear(value: number, epsilon: number)
	local condition = math.abs(self.Value - value) < epsilon

	if self.Flip then
		condition = not condition
	end

	if not condition then
		error(`{self.Value} {if self.Flip then "is not near" else "is near"} {value}`, 0)
	end
end

function TestExpect:Not()
	self.Flip = not self.Flip
	return self
end

------------------------------------------------------------------------------------------------------------

export type TestContext = {
	Test: (self: TestContext, name: string, fn: () -> ()) -> (),
	Describe: (self: TestContext, name: string, fn: () -> ()) -> (),
	Expect: (self: TestContext, value: any) -> TestExpect,
	BeforeAll: (self: TestContext, fn: () -> ()) -> (),
	AfterAll: (self: TestContext, fn: () -> ()) -> (),
	BeforeEach: (self: TestContext, fn: () -> ()) -> (),
	AfterEach: (self: TestContext, fn: () -> ()) -> (),
}

type TestContextGroup = {
	Name: string,
	Items: { any },
	AnyFail: boolean,
	AfterAllFns: { () -> () },
	BeforeEachFns: { () -> () },
	AfterEachFns: { () -> () },
}

local function CreateGroup(name: string): TestContextGroup
	return {
		Name = name,
		Items = {},
		AnyFail = false,
		AfterAllFns = {},
		BeforeEachFns = {},
		AfterEachFns = {},
	}
end

local TestContext = {}
TestContext.__index = TestContext

function TestContext.new(root: string): TestContext
	local testContext = setmetatable({
		TotalTests = 0,
		TotalFails = 0,
		Group = CreateGroup(root),
		Path = {},
	}, TestContext) :: any

	testContext.Current = testContext.Group

	return testContext
end

function TestContext:Test(name: string, fn: () -> ())
	for _, fn in self.Current.BeforeEachFns do
		fn()
	end
	local success, err = pcall(fn)
	table.insert(self.Path, name)
	print(if success then "ok" else "FAIL", table.concat(self.Path, " / "), if success then 1 else tostring(err))
	table.remove(self.Path)
	self.Current.Items[name] = {
		Success = success,
		Err = err,
	}
	self.TotalTests += 1
	if not success then
		self.TotalFails += 1
		self.Current.AnyFail = true
	end
	for _, fn in self.Current.AfterEachFns do
		fn()
	end
end

function TestContext:Describe(name: string, fn: () -> ())
	local parentGroup = self.Current
	local group = CreateGroup(name)
	self.Current = group
	parentGroup.Items[name] = group
	table.insert(self.Path, name)
	for _, fn in parentGroup.BeforeEachFns do
		fn()
	end
	fn()
	table.remove(self.Path)
	self.Current = parentGroup
	if group.AnyFail then
		parentGroup.AnyFail = true
	end
	for _, fn in group.AfterAllFns do
		fn()
	end
	for _, fn in parentGroup.AfterEachFns do
		fn()
	end
end

function TestContext:Expect(value: any): TestExpect
	local resolvedValue = value
	local success, err = true, nil
	if typeof(value) == "function" then
		success, err = pcall(value)
		resolvedValue = if success then err else nil
	end
	return setmetatable({ Value = resolvedValue, Success = success, Err = err, Flip = false }, TestExpect) :: any
end

function TestContext:BeforeAll(fn: () -> ())
	fn()
end

function TestContext:AfterAll(fn: () -> ())
	table.insert(self.Current.AfterAllFns, fn)
end

function TestContext:BeforeEach(fn: () -> ())
	table.insert(self.Current.BeforeEachFns, fn)
end

function TestContext:AfterEach(fn: () -> ())
	table.insert(self.Current.AfterEachFns, fn)
end



local function AwaitCondition(predicate: () -> boolean, timeout: number?)
	local start = os.clock()
	timeout = (timeout or 10)
	while true do
		if predicate() then
			return true
		end
		if (os.clock() - start) > timeout then
			return false
		end
		task.wait()
	end
end

local busted_rbxutil_spec = function(ctx: TestContext)
	local Signal = require("signal")

	local signal

	local function NumConns(sig)
		sig = sig or signal
		return #sig:GetConnections()
	end

	ctx:BeforeEach(function()
		signal = Signal.new()
	end)

	ctx:AfterEach(function()
		signal:Destroy()
	end)

	ctx:Describe("Constructor", function()
		ctx:Test("should create a new signal and fire it", function()
			ctx:Expect(Signal.Is(signal)):ToBe(true)
			task.defer(function()
				signal:Fire(10, 20)
			end)
			local n1, n2 = signal:Wait()
			ctx:Expect(n1):ToBe(10)
			ctx:Expect(n2):ToBe(20)
		end)

		ctx:Test("should create a proxy signal and connect to it", function()
			local signalWrap = Signal.Wrap(game:GetService("RunService").Heartbeat)
			ctx:Expect(Signal.Is(signalWrap)):ToBe(true)
			local fired = false
			signalWrap:Connect(function()
				fired = true
			end)
			ctx:Expect(AwaitCondition(function()
				return fired
			end, 2)):ToBe(true)
			signalWrap:Destroy()
		end)
	end)

	ctx:Describe("FireDeferred", function()
		ctx:Test("should be able to fire primitive argument", function()
			local send = 10
			local value
			signal:Connect(function(v)
				value = v
			end)
			signal:FireDeferred(send)
			ctx:Expect(AwaitCondition(function()
				return (send == value)
			end, 1)):ToBe(true)
		end)

		ctx:Test("should be able to fire a reference based argument", function()
			local send = { 10, 20 }
			local value
			signal:Connect(function(v)
				value = v
			end)
			signal:FireDeferred(send)
			ctx:Expect(AwaitCondition(function()
				return (send == value)
			end, 1)):ToBe(true)
		end)
	end)

	ctx:Describe("Fire", function()
		ctx:Test("should be able to fire primitive argument", function()
			local send = 10
			local value
			signal:Connect(function(v)
				value = v
			end)
			signal:Fire(send)
			ctx:Expect(value):ToBe(send)
		end)

		ctx:Test("should be able to fire a reference based argument", function()
			local send = { 10, 20 }
			local value
			signal:Connect(function(v)
				value = v
			end)
			signal:Fire(send)
			ctx:Expect(value):ToBe(send)
		end)
	end)

	ctx:Describe("ConnectOnce", function()
		ctx:Test("should only capture first fire", function()
			local value
			local c = signal:ConnectOnce(function(v)
				value = v
			end)
			ctx:Expect(c.Connected):ToBe(true)
			signal:Fire(10)
			ctx:Expect(c.Connected):ToBe(false)
			signal:Fire(20)
			ctx:Expect(value):ToBe(10)
		end)
	end)

	ctx:Describe("Wait", function()
		ctx:Test("should be able to wait for a signal to fire", function()
			task.defer(function()
				signal:Fire(10, 20, 30)
			end)
			local n1, n2, n3 = signal:Wait()
			ctx:Expect(n1):ToBe(10)
			ctx:Expect(n2):ToBe(20)
			ctx:Expect(n3):ToBe(30)
		end)
	end)

	ctx:Describe("DisconnectAll", function()
		ctx:Test("should disconnect all connections", function()
			signal:Connect(function() end)
			signal:Connect(function() end)
			ctx:Expect(NumConns()):ToBe(2)
			signal:DisconnectAll()
			ctx:Expect(NumConns()):ToBe(0)
		end)
	end)

	ctx:Describe("Disconnect", function()
		ctx:Test("should disconnect connection", function()
			local con = signal:Connect(function() end)
			ctx:Expect(NumConns()):ToBe(1)
			con:Disconnect()
			ctx:Expect(NumConns()):ToBe(0)
		end)

		ctx:Test("should still work if connections disconnected while firing", function()
			local a = 0
			local c
			signal:Connect(function()
				a += 1
			end)
			c = signal:Connect(function()
				c:Disconnect()
				a += 1
			end)
			signal:Connect(function()
				a += 1
			end)
			signal:Fire()
			ctx:Expect(a):ToBe(3)
		end)

		ctx:Test("should still work if connections disconnected while firing deferred", function()
			local a = 0
			local c
			signal:Connect(function()
				a += 1
			end)
			c = signal:Connect(function()
				c:Disconnect()
				a += 1
			end)
			signal:Connect(function()
				a += 1
			end)
			signal:FireDeferred()
			ctx:Expect(AwaitCondition(function()
				return a == 3
			end)):ToBe(true)
		end)
	end)
end
busted_rbxutil_spec(TestContext.new("signal"))
