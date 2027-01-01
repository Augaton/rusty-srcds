-- Searches of entities by place: when nothing moves, when one prop has just moved, and when an entity has just come and gone.
-- 400 frozen props on a grid, 60 of them with something attached. Put this file in lua/autorun/server/ and start a map.
-- The results, in microseconds, are in the console 15 seconds later.
timer.Simple(5, function()
	local out, v = { "Searches, us (lowest of 15)" }, {}
	local o = Vector(-2000, -2000, 2000)
	local function prop(p) local e = ents.Create("prop_physics") e:SetModel("models/props_c17/oildrum001.mdl") e:SetPos(p) e:Spawn() local h = e:GetPhysicsObject() if IsValid(h) then h:EnableMotion(false) end return e end
	for x = 0, 19 do for y = 0, 19 do v[#v + 1] = prop(o + Vector(x * 100, y * 100, 0)) end end
	for i = 1, 60 do local e = prop(v[i]:GetPos() + Vector(0, 0, 50)) e:SetParent(v[i]) end
	local mover, zero, c = v[400], Vector(0, 0, 0), o + Vector(1000, 1000, 0)
	local function best(name, n, f)
		local m = 1e9
		for r = 1, 15 do local a = SysTime() for i = 1, n do f(i) end m = math.min(m, (SysTime() - a) * 1e6 / n) end
		out[#out + 1] = string.format("  %-50s %7.2f", name, m)
	end
	local b1, b2 = Vector(150, 150, 50), c + Vector(100, 0, 0)
	local lo, hi = c - b1, c + b1
	local box, sphere, ray = function() return ents.FindInBox(lo, hi) end, function() return ents.FindInSphere(c, 300) end, function() return ents.FindAlongRay(c, b2, zero, zero) end
	out[#out + 1] = "  found: box " .. #box() .. ", sphere " .. #sphere() .. ", ray " .. #ray()
	local move = function(i) mover:SetPos(o + Vector(1900, 1900, i % 50)) end
	local come = function() local e = ents.Create("info_target") e:SetPos(o) e:Spawn() e:Remove() end
	for _, t in ipairs({ { "FindInBox", box }, { "FindInSphere", sphere }, { "FindAlongRay", ray } }) do
		best(t[1] .. ", nothing moves", 300, t[2])
		best(t[1] .. ", one prop moves before", 300, function(i) move(i) t[2]() end)
		best(t[1] .. ", an entity comes and goes before", 60, function(i) come() t[2]() end)
	end
	best("one prop moves", 300, move) best("an entity comes and goes", 60, come)
	print(table.concat(out, "\n"))
end)
