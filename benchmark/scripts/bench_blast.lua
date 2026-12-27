-- Microseconds of each part of one explosion among 300 props. Same file on stock and on Rusty. Results in data/bench_blast.txt.
local out, ST = {}, SysTime
local e, N = {}, 300
for i = 1, N do e[i] = ents.Create("prop_physics") e[i]:SetModel("models/props_c17/oildrum001.mdl") e[i]:SetPos(Vector(-2600 + (i % 20) * 45, -1200 + math.floor(i / 20) * 45, -60)) e[i]:Spawn() end
local pos, w = Vector(-2200, -900, 0), game.GetWorld()
local function run(name, n, f) local t = ST() for i = 1, n do f(i) end out[#out + 1] = string.format("%s=%.2f", name, (ST() - t) / n * 1e6) end
timer.Simple(3, function()
	collectgarbage()
	for pass = 1, 2 do
		local p = "p" .. pass .. "_"
		run(p .. "sphere", 20, function() ents.FindInSphere(pos, 500) end)
		run(p .. "center", N, function(i) return e[i]:WorldSpaceCenter() end)
		run(p .. "line_shot", N, function(i) return util.TraceLine({ start = pos, endpos = e[i]:GetPos(), filter = w, mask = MASK_SHOT }) end)
		run(p .. "line_world", N, function(i) return util.TraceLine({ start = pos, endpos = e[i]:GetPos(), mask = CONTENTS_SOLID, filter = function(x) return x:GetMoveType() ~= 6 end }) end)
		run(p .. "physobj", N, function(i) local ph = e[i]:GetPhysicsObject() return IsValid(ph) and ph:GetMass() end)
		run(p .. "force", N, function(i) e[i]:GetPhysicsObject():ApplyForceOffset(Vector(1, 1, 1), pos) end)
		run(p .. "damage", N, function(i) local d = DamageInfo() d:SetDamage(1) d:SetDamageType(DMG_BLAST) d:SetAttacker(w) d:SetInflictor(w) d:SetDamageForce(Vector(1, 1, 1)) d:SetDamagePosition(pos) e[i]:TakeDamageInfo(d) end)
		run(p .. "blast", 5, function() util.BlastDamage(w, w, pos, 500, 1) end)
	end
	file.Write("bench_blast.txt", table.concat(out, "\n"))
end)
