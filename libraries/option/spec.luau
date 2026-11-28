-- RbxUtil runs its tests with ci/Test.luau, which is inlined here as upstream has it (MIT, same
-- repository) up to its runner, except that each test prints one line. Then the module's own
-- init.test.luau, whose require(script.Parent) is require("option")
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



local busted_rbxutil_spec = function(ctx: TestContext)
	local Option = require("option")

	ctx:Describe("Some", function()
		ctx:Test("should create some option", function()
			local opt = Option.Some(true)
			ctx:Expect(opt:IsSome()):ToBe(true)
		end)

		ctx:Test("should fail to create some option with nil", function()
			ctx:Expect(function()
				Option.Some(nil)
			end):ToThrow()
		end)

		ctx:Test("should not be none", function()
			local opt = Option.Some(10)
			ctx:Expect(opt:IsNone()):ToBe(false)
		end)
	end)

	ctx:Describe("None", function()
		ctx:Test("should be able to reference none", function()
			ctx:Expect(function()
				local _none = Option.None
			end)
				:Not()
				:ToThrow()
		end)

		ctx:Test("should be able to check if none", function()
			local none = Option.None
			ctx:Expect(none:IsNone()):ToBe(true)
		end)

		ctx:Test("should be able to check if not some", function()
			local none = Option.None
			ctx:Expect(none:IsSome()):ToBe(false)
		end)
	end)

	ctx:Describe("Equality", function()
		ctx:Test("should equal the same some from same options", function()
			local opt = Option.Some(32)
			ctx:Expect(opt):ToBe(opt)
		end)

		ctx:Test("should equal the same some from different options", function()
			local opt1 = Option.Some(32)
			local opt2 = Option.Some(32)
			ctx:Expect(opt1):ToBe(opt2)
		end)
	end)

	ctx:Describe("Assert", function()
		ctx:Test("should assert that a some option is an option", function()
			ctx:Expect(Option.Is(Option.Some(10))):ToBe(true)
		end)

		ctx:Test("should assert that a none option is an option", function()
			ctx:Expect(Option.Is(Option.None)):ToBe(true)
		end)

		ctx:Test("should assert that a non-option is not an option", function()
			ctx:Expect(Option.Is(10)):ToBe(false)
			ctx:Expect(Option.Is(true)):ToBe(false)
			ctx:Expect(Option.Is(false)):ToBe(false)
			ctx:Expect(Option.Is("Test")):ToBe(false)
			ctx:Expect(Option.Is({})):ToBe(false)
			ctx:Expect(Option.Is(function() end)):ToBe(false)
			ctx:Expect(Option.Is(coroutine.create(function() end))):ToBe(false)
			ctx:Expect(Option.Is(Option)):ToBe(false)
		end)
	end)

	ctx:Describe("Unwrap", function()
		ctx:Test("should unwrap a some option", function()
			local opt = Option.Some(10)
			ctx:Expect(function()
				opt:Unwrap()
			end)
				:Not()
				:ToThrow()
			ctx:Expect(opt:Unwrap()):ToBe(10)
		end)

		ctx:Test("should fail to unwrap a none option", function()
			local opt = Option.None
			ctx:Expect(function()
				opt:Unwrap()
			end):ToThrow()
		end)
	end)

	ctx:Describe("Expect", function()
		ctx:Test("should expect a some option", function()
			local opt = Option.Some(10)
			ctx:Expect(function()
				opt:Expect("Expecting some value")
			end)
				:Not()
				:ToThrow()
			ctx:Expect(opt:Unwrap()):ToBe(10)
		end)

		ctx:Test("should fail when expecting on a none option", function()
			local opt = Option.None
			ctx:Expect(function()
				opt:Expect("Expecting some value")
			end):ToThrow()
		end)
	end)

	ctx:Describe("ExpectNone", function()
		ctx:Test("should fail to expect a none option", function()
			local opt = Option.Some(10)
			ctx:Expect(function()
				opt:ExpectNone("Expecting some value")
			end):ToThrow()
		end)

		ctx:Test("should expect a none option", function()
			local opt = Option.None
			ctx:Expect(function()
				opt:ExpectNone("Expecting some value")
			end)
				:Not()
				:ToThrow()
		end)
	end)

	ctx:Describe("UnwrapOr", function()
		ctx:Test("should unwrap a some option", function()
			local opt = Option.Some(10)
			ctx:Expect(opt:UnwrapOr(20)):ToBe(10)
		end)

		ctx:Test("should unwrap a none option", function()
			local opt = Option.None
			ctx:Expect(opt:UnwrapOr(20)):ToBe(20)
		end)
	end)

	ctx:Describe("UnwrapOrElse", function()
		ctx:Test("should unwrap a some option", function()
			local opt = Option.Some(10)
			local result = opt:UnwrapOrElse(function()
				return 30
			end)
			ctx:Expect(result):ToBe(10)
		end)

		ctx:Test("should unwrap a none option", function()
			local opt = Option.None
			local result = opt:UnwrapOrElse(function()
				return 30
			end)
			ctx:Expect(result):ToBe(30)
		end)
	end)

	ctx:Describe("And", function()
		ctx:Test("should return the second option with and when both are some", function()
			local opt1 = Option.Some(1)
			local opt2 = Option.Some(2)
			ctx:Expect(opt1:And(opt2)):ToBe(opt2)
		end)

		ctx:Test("should return none when first option is some and second option is none", function()
			local opt1 = Option.Some(1)
			local opt2 = Option.None
			ctx:Expect(opt1:And(opt2):IsNone()):ToBe(true)
		end)

		ctx:Test("should return none when first option is none and second option is some", function()
			local opt1 = Option.None
			local opt2 = Option.Some(2)
			ctx:Expect(opt1:And(opt2):IsNone()):ToBe(true)
		end)

		ctx:Test("should return none when both options are none", function()
			local opt1 = Option.None
			local opt2 = Option.None
			ctx:Expect(opt1:And(opt2):IsNone()):ToBe(true)
		end)
	end)

	ctx:Describe("AndThen", function()
		ctx:Test("should pass the some value to the predicate", function()
			local opt = Option.Some(32)
			opt:AndThen(function(value)
				ctx:Expect(value):ToBe(32)
				return Option.None
			end)
		end)

		ctx:Test("should throw if an option is not returned from predicate", function()
			local opt = Option.Some(32)
			ctx:Expect(function()
				opt:AndThen(function() end)
			end):ToThrow()
		end)

		ctx:Test("should return none if the option is none", function()
			local opt = Option.None
			ctx:Expect(opt:AndThen(function()
				return Option.Some(10)
			end):IsNone()):ToBe(true)
		end)

		ctx:Test("should return option of predicate if option is some", function()
			local opt = Option.Some(32)
			local result = opt:AndThen(function()
				return Option.Some(10)
			end)
			ctx:Expect(result:IsSome()):ToBe(true)
			ctx:Expect(result:Unwrap()):ToBe(10)
		end)
	end)

	ctx:Describe("Or", function()
		ctx:Test("should return the first option if it is some", function()
			local opt1 = Option.Some(10)
			local opt2 = Option.Some(20)
			ctx:Expect(opt1:Or(opt2)):ToBe(opt1)
		end)

		ctx:Test("should return the second option if the first one is none", function()
			local opt1 = Option.None
			local opt2 = Option.Some(20)
			ctx:Expect(opt1:Or(opt2)):ToBe(opt2)
		end)
	end)

	ctx:Describe("OrElse", function()
		ctx:Test("should return the first option if it is some", function()
			local opt1 = Option.Some(10)
			local opt2 = Option.Some(20)
			ctx:Expect(opt1:OrElse(function()
				return opt2
			end)):ToBe(opt1)
		end)

		ctx:Test("should return the second option if the first one is none", function()
			local opt1 = Option.None
			local opt2 = Option.Some(20)
			ctx:Expect(opt1:OrElse(function()
				return opt2
			end)):ToBe(opt2)
		end)

		ctx:Test("should throw if the predicate does not return an option", function()
			local opt1 = Option.None
			ctx:Expect(function()
				opt1:OrElse(function() end)
			end):ToThrow()
		end)
	end)

	ctx:Describe("XOr", function()
		ctx:Test("should return first option if first option is some and second option is none", function()
			local opt1 = Option.Some(1)
			local opt2 = Option.None
			ctx:Expect(opt1:XOr(opt2)):ToBe(opt1)
		end)

		ctx:Test("should return second option if first option is none and second option is some", function()
			local opt1 = Option.None
			local opt2 = Option.Some(2)
			ctx:Expect(opt1:XOr(opt2)):ToBe(opt2)
		end)

		ctx:Test("should return none if first and second option are some", function()
			local opt1 = Option.Some(1)
			local opt2 = Option.Some(2)
			ctx:Expect(opt1:XOr(opt2)):ToBe(Option.None)
		end)

		ctx:Test("should return none if first and second option are none", function()
			local opt1 = Option.None
			local opt2 = Option.None
			ctx:Expect(opt1:XOr(opt2)):ToBe(Option.None)
		end)
	end)

	ctx:Describe("Filter", function()
		ctx:Test("should return none if option is none", function()
			local opt = Option.None
			ctx:Expect(opt:Filter(function() end)):ToBe(Option.None)
		end)

		ctx:Test("should return none if option is some but fails predicate", function()
			local opt = Option.Some(10)
			ctx:Expect(opt:Filter(function(_v)
				return false
			end)):ToBe(Option.None)
		end)

		ctx:Test("should return self if option is some and passes predicate", function()
			local opt = Option.Some(10)
			ctx:Expect(opt:Filter(function(_v)
				return true
			end)):ToBe(opt)
		end)
	end)

	ctx:Describe("Contains", function()
		ctx:Test("should return true if some option contains the given value", function()
			local opt = Option.Some(32)
			ctx:Expect(opt:Contains(32)):ToBe(true)
		end)

		ctx:Test("should return false if some option does not contain the given value", function()
			local opt = Option.Some(32)
			ctx:Expect(opt:Contains(64)):ToBe(false)
		end)

		ctx:Test("should return false if option is none", function()
			local opt = Option.None
			ctx:Expect(opt:Contains(64)):ToBe(false)
		end)
	end)

	ctx:Describe("ToString", function()
		ctx:Test("should return string of none option", function()
			local opt = Option.None
			ctx:Expect(tostring(opt)):ToBe("Option<None>")
		end)

		ctx:Test("should return string of some option with type", function()
			local values = { 10, true, false, "test", {}, function() end, coroutine.create(function() end), workspace }
			for _, value in ipairs(values) do
				local expectedString = ("Option<%s>"):format(typeof(value))
				ctx:Expect(tostring(Option.Some(value))):ToBe(expectedString)
			end
		end)
	end)
end
busted_rbxutil_spec(TestContext.new("option"))
