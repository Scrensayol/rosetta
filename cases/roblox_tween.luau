-- a door that slides open with TweenService when a bindable fires, waits, and closes again; a
-- light that fades with it; reads the tween's progress partway and chains on Completed
local TweenService = game:GetService("TweenService")

local door = Instance.new("Model")
door.Name = "Door"
local panel = Instance.new("Part")
panel.Name = "Panel"
panel.Anchored = true
panel.Size = Vector3.new(6, 10, 1)
panel.CFrame = CFrame.new(0, 5, -10)
panel.Parent = door
door.PrimaryPart = panel
local light = Instance.new("PointLight")
light.Brightness = 0
light.Parent = panel
door.Parent = workspace

local toggle = Instance.new("BindableEvent")
toggle.Name = "Toggle"
toggle.Parent = door

local CLOSED = panel.CFrame
local OPEN = CLOSED * CFrame.new(6, 0, 0)
local info = TweenInfo.new(0.5, Enum.EasingStyle.Quad, Enum.EasingDirection.Out)
local busy = false

local function round(n: number, places: number): number
	local m = 10 ^ places
	return math.floor(n * m + 0.5) / m
end

local function move(goal: CFrame, brightness: number): Tween
	local tween = TweenService:Create(panel, info, { CFrame = goal })
	local glow = TweenService:Create(light, TweenInfo.new(0.25, Enum.EasingStyle.Linear), { Brightness = brightness })
	tween:Play()
	glow:Play()
	return tween
end

toggle.Event:Connect(function(who: string)
	if busy then
		print("busy, ignoring", who)
		return
	end
	busy = true
	print("opening for", who, round(os.clock(), 2))
	local opening = move(OPEN, 2)
	task.wait(0.25)
	print("halfway", round(panel.Position.X, 3), round(light.Brightness, 3), opening.PlaybackState)
	opening.Completed:Wait()
	print("open", panel.Position, round(os.clock(), 2))
	task.wait(1)
	local closing = move(CLOSED, 0)
	closing.Completed:Connect(function(state)
		print("closed", state, panel.Position, round(os.clock(), 2))
		busy = false
	end)
end)

toggle:Fire("Player1")
task.wait(0.1)
toggle:Fire("Player2")
task.wait(2)
toggle:Fire("Player2")

local style = TweenService:GetValue(0.5, Enum.EasingStyle.Sine, Enum.EasingDirection.InOut)
print("sine at half", round(style, 4))
