--!rosetta-client
-- an inventory and shop behind remotes: a RemoteFunction the client invokes to buy, server-side
-- validation of every argument, a RemoteEvent that tells the client what changed, an OOP class
local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Players = game:GetService("Players")
local HttpService = game:GetService("HttpService")

local remotes = Instance.new("Folder")
remotes.Name = "Remotes"
remotes.Parent = ReplicatedStorage
local buy = Instance.new("RemoteFunction")
buy.Name = "Buy"
buy.Parent = remotes
local changed = Instance.new("RemoteEvent")
changed.Name = "InventoryChanged"
changed.Parent = remotes

local CATALOG = {
	sword = { price = 100, slot = "weapon", stack = 1 },
	potion = { price = 15, slot = "consumable", stack = 5 },
	shield = { price = 80, slot = "offhand", stack = 1 },
}

local Inventory = {}
Inventory.__index = Inventory

function Inventory.new(owner: Player, gold: number)
	return setmetatable({ owner = owner, gold = gold, items = {}, log = {} }, Inventory)
end

function Inventory:count(id: string): number
	return self.items[id] or 0
end

function Inventory:add(id: string, n: number): (boolean, string?)
	local entry = CATALOG[id]
	if not entry then
		return false, "unknown item"
	end
	if self:count(id) + n > entry.stack then
		return false, "stack full"
	end
	self.items[id] = self:count(id) + n
	table.insert(self.log, ("+%d %s"):format(n, id))
	return true
end

function Inventory:snapshot()
	return { gold = self.gold, items = table.clone(self.items) }
end

local inventories: { [Player]: typeof(Inventory.new(nil :: any, 0)) } = {}

buy.OnServerInvoke = function(player: Player, id: unknown, amount: unknown)
	if type(id) ~= "string" or type(amount) ~= "number" or amount ~= math.floor(amount) or amount < 1 then
		return false, "bad request"
	end
	local inv = inventories[player]
	local entry = CATALOG[id]
	if not inv or not entry then
		return false, "no such item"
	end
	local cost = entry.price * amount
	if inv.gold < cost then
		return false, ("need %d more gold"):format(cost - inv.gold)
	end
	local ok, why = inv:add(id, amount)
	if not ok then
		return false, why
	end
	inv.gold -= cost
	changed:FireClient(player, inv:snapshot())
	return true, inv.gold
end

changed.OnClientEvent:Connect(function(snapshot)
	print("client sees", HttpService:JSONEncode(snapshot))
end)

for _, player in Players:GetPlayers() do
	inventories[player] = Inventory.new(player, 250)
end

local requests = {
	{ "sword", 1 }, { "sword", 1 }, { "potion", 3 }, { "potion", 3 }, { "shield", 1 },
	{ "potion", 1.5 }, { 42, 1 }, { "dragon", 1 }, { "potion", 2 }, { "shield", 1 },
}
for i, request in requests do
	local ok, result = buy:InvokeServer(request[1], request[2])
	print(i, tostring(request[1]), ok, result)
end
task.wait(0.1)

local inv = inventories[Players.LocalPlayer]
print(table.concat(inv.log, ", "), inv.gold)
local encoded = HttpService:JSONEncode(inv:snapshot())
local decoded = HttpService:JSONDecode(encoded)
print(encoded, decoded.items.potion, decoded.gold == inv.gold)
