-- Traces between the moves of an entity, among 100, 1000 and 3000 solid props.
local out = {}
local function bench(name, n, f)
	f(1)
	local best = math.huge
	for _ = 1, 5 do
		local t = SysTime()
		for i = 1, n do f(i) end
		best = math.min(best, (SysTime() - t) / n * 1e6)
	end
	out[#out + 1] = string.format("%s|%.3f", name, best)
end
local props = {}
local function grow(count)
	for i = #props + 1, count do
		local e = ents.Create("prop_physics")
		e:SetModel("models/props_junk/wood_crate001a.mdl")
		-- Above gm_construct, spread over the map, away from the traces.
		e:SetPos(Vector(-4500 + (i % 60) * 100, -4500 + math.floor(i / 60) * 150, 3000))
		e:Spawn()
		e:GetPhysicsObject():EnableMotion(false)
		props[i] = e
	end
end
local p = Vector(-1600, -600, 0)
local missile = ents.Create("prop_physics")
missile:SetModel("models/props_junk/PopCan01a.mdl")
missile:SetPos(p)
missile:Spawn()
missile:GetPhysicsObject():EnableMotion(false)
local tr = { start = p, endpos = p + Vector(800, 0, 0), filter = missile }
local trh = { start = p, endpos = p + Vector(800, 0, 0), mins = Vector(-16, -16, 0), maxs = Vector(16, 16, 72), filter = missile }
local function move(i) missile:SetPos(Vector(-1600 + (i % 80) * 10, -600, 0)) end
-- One tick each, so no single one looks like an endless loop.
local function run(count)
	grow(count)
	bench("TraceLine, nothing moves, " .. count .. " props", 5000, function() util.TraceLine(tr) end)
	bench("TraceHull, nothing moves, " .. count .. " props", 5000, function() util.TraceHull(trh) end)
	bench("SetPos alone, " .. count .. " props", 1000, move)
	bench("SetPos then TraceLine, " .. count .. " props", 1000, function(i) move(i) util.TraceLine(tr) end)
	bench("Create, TraceLine and Remove, " .. count .. " props", 100, function()
		local e = ents.Create("prop_physics")
		e:SetModel("models/props_junk/PopCan01a.mdl")
		e:SetPos(p)
		e:Spawn()
		util.TraceLine(tr)
		e:Remove()
	end)
end
timer.Simple(1, function() run(100) end)
timer.Simple(3, function() run(1000) end)
timer.Simple(5, function() run(3000) end)
timer.Simple(8, function()
	missile:Remove()
	for _, e in ipairs(props) do e:Remove() end
	file.Write("benchtracemove_" .. jit.arch .. ".txt", table.concat(out, "\n"))
	print("BENCHTRACEMOVE DONE")
end)
