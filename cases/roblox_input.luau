--!rosetta-client
-- a LocalScript: keybinds through UserInputService and ContextActionService, a sprint toggle on the
-- humanoid, a click counter in a ScreenGui built in code, with UDim2 layout and Color3 lerps
local Players = game:GetService("Players")
local UserInputService = game:GetService("UserInputService")
local ContextActionService = game:GetService("ContextActionService")

local player = Players.LocalPlayer
local character = player.Character or player.CharacterAdded:Wait()
local humanoid = character:WaitForChild("Humanoid") :: Humanoid
local playerGui = player:WaitForChild("PlayerGui")

local gui = Instance.new("ScreenGui")
gui.Name = "HUD"
gui.ResetOnSpawn = false
local frame = Instance.new("Frame")
frame.Name = "Panel"
frame.AnchorPoint = Vector2.new(0.5, 1)
frame.Position = UDim2.new(0.5, 0, 1, -20)
frame.Size = UDim2.fromOffset(240, 60)
frame.BackgroundColor3 = Color3.fromRGB(30, 30, 30)
frame.Parent = gui
local layout = Instance.new("UIListLayout")
layout.FillDirection = Enum.FillDirection.Horizontal
layout.Padding = UDim.new(0, 6)
layout.Parent = frame
local label = Instance.new("TextLabel")
label.Name = "Clicks"
label.Size = UDim2.new(1, -12, 1, 0)
label.Text = "Clicks: 0"
label.Font = Enum.Font.GothamBold
label.TextScaled = true
label.Parent = frame
gui.Parent = playerGui

local WALK, SPRINT = humanoid.WalkSpeed, 28
local sprinting = false
local clicks = 0

local function setSprint(on: boolean)
	sprinting = on
	humanoid.WalkSpeed = if on then SPRINT else WALK
	local from, to = Color3.fromRGB(30, 30, 30), Color3.fromRGB(0, 170, 255)
	frame.BackgroundColor3 = from:Lerp(to, if on then 1 else 0)
	print("sprint", on, humanoid.WalkSpeed, frame.BackgroundColor3:ToHex())
end

ContextActionService:BindAction("Sprint", function(name, state, input)
	if state == Enum.UserInputState.Begin then
		setSprint(not sprinting)
	end
	return nil
end, false, Enum.KeyCode.E, Enum.KeyCode.LeftShift)

UserInputService.InputBegan:Connect(function(input: InputObject, processed: boolean)
	if processed then
		return
	end
	if input.UserInputType == Enum.UserInputType.MouseButton1 then
		clicks += 1
		label.Text = ("Clicks: %d"):format(clicks)
		print("click", clicks, input.Position, os.clock())
	elseif input.KeyCode == Enum.KeyCode.E then
		print("E down", UserInputService:IsKeyDown(Enum.KeyCode.E), os.clock())
	end
end)

UserInputService.InputEnded:Connect(function(input)
	if input.KeyCode ~= Enum.KeyCode.Unknown then
		print("released", input.KeyCode.Name, UserInputService:IsKeyDown(input.KeyCode))
	end
end)

local size = frame.Size
print("layout", size, size.X.Offset, frame.Position:Lerp(UDim2.fromScale(0, 0), 0.5))
print("enum", Enum.KeyCode.E.Value, Enum.KeyCode.E.Name, Enum.UserInputType.MouseButton1 == Enum.UserInputType.MouseButton1, #Enum.EasingStyle:GetEnumItems())
