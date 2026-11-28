-- camera and CFrame math: an orbit around a target, lookAt, object and world space, rotation
-- angles back out, offsets relative to a part, the kind of thing every camera script does
local camera = workspace.CurrentCamera
local target = Instance.new("Part")
target.Name = "Target"
target.CFrame = CFrame.new(10, 4, -6) * CFrame.Angles(0, math.rad(30), 0)
target.Parent = workspace

local function fmt(v: Vector3): string
	return ("(%.3f, %.3f, %.3f)"):format(v.X, v.Y, v.Z)
end

local function orbit(center: Vector3, radius: number, angle: number, height: number): CFrame
	local offset = Vector3.new(math.cos(angle) * radius, height, math.sin(angle) * radius)
	return CFrame.lookAt(center + offset, center)
end

for step = 0, 3 do
	local cf = orbit(target.Position, 12, step * math.pi / 2, 5)
	camera.CFrame = cf
	print(step, fmt(cf.Position), fmt(cf.LookVector))
end

local relative = target.CFrame:ToObjectSpace(camera.CFrame)
print("relative", fmt(relative.Position))
print("back", fmt(target.CFrame:ToWorldSpace(relative).Position), fmt(camera.CFrame.Position))

local rx, ry, rz = target.CFrame:ToEulerAnglesXYZ()
print("angles", ("%.3f %.3f %.3f"):format(math.deg(rx), math.deg(ry), math.deg(rz)))

local hand = target.CFrame * CFrame.new(1.5, -1, -0.5)
print("hand", fmt(hand.Position), fmt(target.CFrame:PointToObjectSpace(hand.Position)))

local inverse = target.CFrame:Inverse()
print("identity", (inverse * target.CFrame):FuzzyEq(CFrame.identity, 1e-4))

local a, b = CFrame.new(0, 0, 0), CFrame.new(10, 0, 0) * CFrame.Angles(0, math.pi / 2, 0)
for _, t in { 0, 0.25, 0.5, 1 } do
	local mid = a:Lerp(b, t)
	print("lerp", t, fmt(mid.Position), fmt(mid.LookVector))
end

local up = Vector3.yAxis
local forward = Vector3.new(0, 0, -1)
print("cross", up:Cross(forward), forward:Dot(Vector3.new(0, 0, -5)), math.deg(up:Angle(forward)))
local p, q = Vector3.new(1, 2, 3), Vector3.new(-2, 0.5, 4)
print("ops", p + q, p * 2, p - q, p:Lerp(q, 0.5), (p - q).Magnitude > 3, p:Max(q), p:Min(q))

local viewport, onScreen = camera:WorldToViewportPoint(target.Position)
print("viewport", math.floor(viewport.X), math.floor(viewport.Y), onScreen)
