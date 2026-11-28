-- CollectionService components: every part tagged "KillBrick" or "Spinner" gets behaviour, parts
-- tagged later get it too and lose it when untagged, with a janitor that cleans up connections
local CollectionService = game:GetService("CollectionService")
local RunService = game:GetService("RunService")
local Players = game:GetService("Players")

local Janitor = {}
Janitor.__index = Janitor
function Janitor.new()
	return setmetatable({ tasks = {} }, Janitor)
end
function Janitor:add(task)
	table.insert(self.tasks, task)
	return task
end
function Janitor:clean()
	for i = #self.tasks, 1, -1 do
		local item = self.tasks[i]
		if typeof(item) == "RBXScriptConnection" then
			item:Disconnect()
		elseif typeof(item) == "Instance" then
			item:Destroy()
		elseif type(item) == "function" then
			item()
		end
		self.tasks[i] = nil
	end
end

local components = {}

components.KillBrick = function(part: BasePart, janitor)
	part.Color = Color3.fromRGB(255, 0, 0)
	janitor:add(part:GetAttributeChangedSignal("Damage"):Connect(function()
		print(part.Name, "damage now", part:GetAttribute("Damage"))
	end))
	janitor:add(function()
		part.Color = Color3.new(0.5, 0.5, 0.5)
	end)
end

components.Spinner = function(part: BasePart, janitor)
	local speed = part:GetAttribute("Speed") or 90
	local spun = 0
	janitor:add(RunService.Heartbeat:Connect(function(dt)
		spun += speed * dt
		part.CFrame *= CFrame.Angles(0, math.rad(speed * dt), 0)
	end))
	janitor:add(function()
		print(part.Name, "spun", math.floor(spun + 0.5))
	end)
end

local active: { [Instance]: { [string]: any } } = {}

local function attach(tag: string)
	local function added(inst: Instance)
		active[inst] = active[inst] or {}
		local janitor = Janitor.new()
		active[inst][tag] = janitor
		components[tag](inst, janitor)
		print("attached", tag, inst.Name)
	end
	local function removed(inst: Instance)
		local janitor = active[inst] and active[inst][tag]
		if janitor then
			janitor:clean()
			active[inst][tag] = nil
			print("detached", tag, inst.Name)
		end
	end
	for _, inst in CollectionService:GetTagged(tag) do
		added(inst)
	end
	CollectionService:GetInstanceAddedSignal(tag):Connect(added)
	CollectionService:GetInstanceRemovedSignal(tag):Connect(removed)
end

local function brick(name: string, ...: string): Part
	local part = Instance.new("Part")
	part.Name = name
	part.Anchored = true
	for _, tag in { ... } do
		CollectionService:AddTag(part, tag)
	end
	part.Parent = workspace
	return part
end

local lava = brick("Lava", "KillBrick")
lava:SetAttribute("Damage", 100)
brick("Fan", "Spinner")

local ok = pcall(attach, "KillBrick")
attach("Spinner")
print("attached all", ok)

local saw = brick("Saw", "KillBrick", "Spinner")
saw:SetAttribute("Speed", 180)
lava:SetAttribute("Damage", 25)

task.wait(0.5)
CollectionService:RemoveTag(saw, "Spinner")
saw:SetAttribute("Damage", 5)
task.wait(0.5)
lava:RemoveTag("KillBrick")
lava:SetAttribute("Damage", 1)
print(table.concat(CollectionService:GetAllTags(), ","), #CollectionService:GetTagged("KillBrick"))
for _, part in workspace:GetChildren() do
	if part:HasTag("Spinner") then
		print(part.Name, "still spinning")
	end
end
