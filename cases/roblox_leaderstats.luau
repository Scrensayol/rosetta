-- a leaderstats server script: a folder of values per player, kept in a data store with retries
-- around the requests that fail, coins awarded on a timer and saved when a player leaves
local Players = game:GetService("Players")
local DataStoreService = game:GetService("DataStoreService")

local store = DataStoreService:GetDataStore("PlayerData_v2")
local DEFAULTS = { Coins = 50, Gems = 0, Level = 1 }
local sessions: { [number]: { [string]: number } } = {}

local function retry<T>(label: string, fn: () -> T): (boolean, T?)
	for attempt = 1, 3 do
		local ok, result = pcall(fn)
		if ok then
			return true, result
		end
		warn(("%s failed (attempt %d): %s"):format(label, attempt, tostring(result)))
		task.wait(attempt * 0.5)
	end
	return false, nil
end

local function load(player: Player)
	local key = "user_" .. player.UserId
	local ok, saved = retry("load " .. player.Name, function()
		return store:GetAsync(key)
	end)
	local data = table.clone(DEFAULTS)
	if ok and type(saved) == "table" then
		for k, v in saved do
			data[k] = v
		end
	end
	sessions[player.UserId] = data

	local leaderstats = Instance.new("Folder")
	leaderstats.Name = "leaderstats"
	for _, stat in { "Coins", "Gems", "Level" } do
		local value = Instance.new("IntValue")
		value.Name = stat
		value.Value = data[stat]
		value.Changed:Connect(function(new)
			data[stat] = new
		end)
		value.Parent = leaderstats
	end
	leaderstats.Parent = player
	print("loaded", player.Name, data.Coins, data.Gems, data.Level)
end

local function save(player: Player)
	local data = sessions[player.UserId]
	if not data then
		return
	end
	local ok = retry("save " .. player.Name, function()
		return store:UpdateAsync("user_" .. player.UserId, function(old)
			old = old or {}
			for k, v in data do
				old[k] = v
			end
			old.Saves = (old.Saves or 0) + 1
			return old
		end)
	end)
	print("saved", player.Name, ok)
	sessions[player.UserId] = nil
end

store:SetAsync("user_2", { Coins = 900, Gems = 3 })

Players.PlayerAdded:Connect(load)
Players.PlayerRemoving:Connect(save)
for _, player in Players:GetPlayers() do
	task.spawn(load, player)
end

task.spawn(function()
	for tick = 1, 6 do
		task.wait(0.5)
		for _, player in Players:GetPlayers() do
			local stats = player:FindFirstChild("leaderstats")
			if stats then
				stats.Coins.Value += 10 * tick
				if stats.Coins.Value >= 200 and stats.Level.Value < 2 then
					stats.Level.Value = 2
					print(player.Name, "levelled up at", stats.Coins.Value)
				end
			end
		end
	end
end)

game:BindToClose(function()
	for _, player in Players:GetPlayers() do
		save(player)
	end
end)
