-- Microseconds of one util.BlastDamage among barrels that cannot move: 300 side by side, then 400 inside each other. Nothing moves, so
-- every server hurts the same barrels each time. No more than 400: stock forgets the entities past the 512th around an explosion.
-- Results in data/bench_blast_still.txt.
local out, e, hurt = {}, {}, 0
local cases = {
	{ "side by side", 300, 45, 0, Vector(-2200, -900, 0) },
	{ "inside each other", 400, 12, 3, Vector(-2480, -1020, 0) },
}
hook.Add("EntityTakeDamage", "bench_blast", function() hurt = hurt + 1 end)
local function run(c)
	local k = cases[c]
	if not k then file.Write("bench_blast_still.txt", table.concat(out, "\n")) return end
	for _, x in ipairs(e) do x:Remove() end
	for i = 1, k[2] do
		local x = ents.Create("prop_physics")
		x:SetModel("models/props_c17/oildrum001.mdl")
		x:SetPos(Vector(-2600 + i % 20 * k[3], -1200 + math.floor(i / 20) * k[3], -60 + i % 7 * k[4]))
		x:SetAngles(Angle(0, i * 37 % 360, 0))
		x:Spawn()
		x:SetHealth(1000000)
		x:GetPhysicsObject():EnableMotion(false)
		e[i] = x
	end
	local t, w = {}, game.GetWorld()
	timer.Simple(1, function()
		hook.Add("Think", "bench_blast", function()
			hurt = 0
			local a = SysTime()
			util.BlastDamage(w, w, k[5], 500, 100)
			t[#t + 1] = (SysTime() - a) * 1e6
			if #t < 600 then return end
			hook.Remove("Think", "bench_blast")
			table.sort(t)
			out[#out + 1] = string.format("%s: %.0f us, %d hurt", k[1], t[300], hurt)
			run(c + 1)
		end)
	end)
end
timer.Simple(2, function() run(1) end)
