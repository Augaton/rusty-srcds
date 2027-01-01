local match, gmatch, tonumber, type, next = string.match, string.gmatch, tonumber, type, next
-- The stack comes as the console shows it: "  1. name - file:line".
local function frames(stack)
	local out, addon = {}, nil
	for name, file, line in gmatch(stack, "%d+%. ([^\n]-) %- ([^\n]+):(%-?%d+)") do
		out[#out + 1] = { Function = name ~= "unknown" and name or "", File = file, Line = tonumber(line) }
		addon = addon or match(file, "^addons/([^/]+)/")
	end
	return out, addon
end
return function(msg, stack)
	local h = hook
	if type(h) ~= "table" or type(h.Call) ~= "function" or type(h.GetTable) ~= "function" then return end
	local gm, list = GAMEMODE, h.GetTable().OnLuaError
	if (type(list) ~= "table" or next(list) == nil) and not (type(gm) == "table" and gm.OnLuaError) then return end
	local out, addon = frames(stack)
	if addon then h.Call("OnLuaError", gm, msg, "server", out, addon, "0") else h.Call("OnLuaError", gm, msg, "server", out) end
end
