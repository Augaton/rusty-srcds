-- Microseconds to create, spawn, remove and blow up entities, first with cold models and then warm. Same file on stock and on Rusty.
-- Results in data/bench_entities.txt.
local out, ST = {}, SysTime
local function run(name, n, f) collectgarbage() local t = ST() for i = 1, n do f(i) end out[#out + 1] = string.format("%s=%.2f", name, (ST() - t) / n * 1e6) end
for pass = 1, 2 do
	local e, N = {}, 1500
	local p = "p" .. pass .. "_"
	run(p .. "create", N, function(i) e[i] = ents.Create("prop_dynamic") end)
	run(p .. "setmodel", N, function(i) e[i]:SetModel("models/props_junk/wood_crate001a.mdl") end)
	run(p .. "setpos", N, function(i) e[i]:SetPos(Vector(i % 90 * 20, math.floor(i / 90) * 20, 0)) end)
	run(p .. "spawn", N, function(i) e[i]:Spawn() end)
	run(p .. "remove", N, function(i) e[i]:Remove() end)
	e = {}
	run(p .. "phys_create", 300, function(i) e[i] = ents.Create("prop_physics") e[i]:SetModel("models/props_c17/oildrum001.mdl") e[i]:SetPos(Vector(-2600 + (i % 20) * 45, -1200 + math.floor(i / 20) * 45, -60)) end)
	run(p .. "phys_spawn", 300, function(i) e[i]:Spawn() end)
	local x = {}
	run(p .. "expl_create", 50, function(i) x[i] = ents.Create("env_explosion") x[i]:SetPos(Vector(-2600 + i * 18, -900, 0)) x[i]:SetKeyValue("iMagnitude", "200") x[i]:Spawn() end)
	run(p .. "expl_fire", 1, function(i) x[i]:Fire("Explode") end)
	run(p .. "blast", 20, function(i) util.BlastDamage(game.GetWorld(), game.GetWorld(), Vector(-2600 + i * 30, -900, 0), 500, 200) end)
	run(p .. "phys_remove", 300, function(i) if IsValid(e[i]) then e[i]:Remove() end end)
	for i = 1, 50 do x[i]:Remove() end
end
file.Write("bench_entities.txt", table.concat(out, "\n"))
