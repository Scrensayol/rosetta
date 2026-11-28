-- a round-based game loop: intermission, a countdown in a StringValue, players moved to the arena,
-- an elimination timer and a winner, with the state machine in a table of handlers
local Players = game:GetService("Players")
local ReplicatedStorage = game:GetService("ReplicatedStorage")

local status = Instance.new("StringValue")
status.Name = "Status"
status.Parent = ReplicatedStorage
status.Changed:Connect(function(text)
	print("[status]", text)
end)

local arena = Instance.new("Folder")
arena.Name = "Arena"
arena.Parent = workspace
local spawns = {}
for i = 1, 4 do
	local pad = Instance.new("SpawnLocation")
	pad.Name = "Spawn" .. i
	pad.Position = Vector3.new(i * 8, 1, 50)
	pad.Parent = arena
	spawns[i] = pad
end

local State = { Intermission = "Intermission", Playing = "Playing", Ended = "Ended" }
local round = { state = State.Intermission, number = 0, alive = {} :: { Player } }

local handlers = {}

function handlers.Intermission()
	for t = 3, 1, -1 do
		status.Value = ("Intermission: %d"):format(t)
		task.wait(0.25)
	end
	return State.Playing
end

function handlers.Playing()
	round.number += 1
	table.clear(round.alive)
	for i, player in Players:GetPlayers() do
		local character = player.Character
		if character then
			character:PivotTo(spawns[(i - 1) % #spawns + 1].CFrame + Vector3.new(0, 3, 0))
			table.insert(round.alive, player)
		end
	end
	status.Value = ("Round %d: %d players"):format(round.number, #round.alive)
	local timeLeft = 1
	while timeLeft > 0 and #round.alive > 1 do
		task.wait(0.25)
		timeLeft -= 0.25
		local last = table.remove(round.alive)
		if last then
			local humanoid = last.Character and last.Character:FindFirstChildOfClass("Humanoid")
			if humanoid then
				humanoid:TakeDamage(150)
			end
			print("eliminated", last.Name, "health", humanoid and humanoid.Health)
		end
	end
	return State.Ended
end

function handlers.Ended()
	local winner = round.alive[1]
	status.Value = if winner then winner.Name .. " wins!" else "Nobody wins"
	if winner then
		local wins = winner:GetAttribute("Wins") or 0
		winner:SetAttribute("Wins", wins + 1)
	end
	task.wait(0.5)
	return if round.number < 2 then State.Intermission else nil
end

while round.state do
	local nextState = handlers[round.state]()
	print("transition", round.state, "->", nextState)
	round.state = nextState
end

for _, player in Players:GetPlayers() do
	print(player.Name, player:GetAttribute("Wins"), player.Character:GetPivot().Position)
end
