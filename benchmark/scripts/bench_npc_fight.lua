-- NPCs that fight each other: HL2, VJ Base (workshop 131759821), ZBase (workshop 3146473253, with its library) and DrGBase (workshop 1560118657).
-- Put this file in lua/autorun/server/, and "<kind> <count> <count>..." in data/npc_cfg.txt. Kinds: hl2, vj, vjcreature, zbase, zbcreature, rusty, drg.
-- Start the server, let the players join in the first 9 seconds. Results in the console and in data/npc_out.txt: 10 seconds for each count.
-- "vjcreature" needs an entity of your own, class npc_vj_bench_zombie, based on npc_vj_creature_base with a melee attack.
-- "rusty" is the same creature on rusty_npc, the base of Rusty SRCDS.
local cfg = file.Read("npc_cfg.txt", "DATA") if not cfg then return end
cfg = string.Explode(" ", string.Trim(cfg))
local kind, npcs, spots, stage = cfg[1], {}, nil, 0
local WARM, TIME = 6, 10
file.Write("npc_out.txt", "")
local function out(s) file.Append("npc_out.txt", s .. "\n") print("NPC " .. s) end
math.randomseed(3)

if kind == "rusty" then
	scripted_ents.Register({
		Base = "rusty_npc", Model = "models/zombie/classic.mdl", HP = 200,
		Melee = { Damage = 10, Sound = "Zombie.Attack", HitSound = "Zombie.AttackHit", MissSound = "Zombie.AttackMiss" },
		Sounds = { Idle = "Zombie.Idle", Alert = "Zombie.Alert", Pain = "Zombie.Pain", Death = "Zombie.Die" },
	}, "npc_rusty_bench_zombie")
end

-- Free ground around the first spawn point, nearest first.
local function find_spots()
	local o = ents.FindByClass("info_player_start")[1]:GetPos() + Vector(0, 0, 40) spots = {}
	for x = -24, 24 do for y = -24, 24 do
		local p = o + Vector(x * 90, y * 90, 0)
		local t = util.TraceHull({ start = p, endpos = p - Vector(0, 0, 300), mins = Vector(-20, -20, 0), maxs = Vector(20, 20, 72), mask = MASK_NPCSOLID })
		if not t.StartSolid and t.Hit and t.HitNormal.z > 0.9 and util.TraceLine({ start = o, endpos = p, mask = MASK_SOLID_BRUSHONLY }).Fraction == 1 then spots[#spots + 1] = t.HitPos + Vector(0, 0, 2) end
	end end
	table.sort(spots, function(a, b) return a:DistToSqr(o) < b:DistToSqr(o) end)
end

local make = {
	hl2 = function(i, p)
		local e = ents.Create(i % 2 == 0 and "npc_combine_s" or "npc_citizen") e:SetPos(p)
		e:SetKeyValue("additionalequipment", i % 2 == 0 and "weapon_ar2" or "weapon_smg1") e:SetKeyValue("spawnflags", "8192")
		return e
	end,
	vj = function(i, p)
		local e = ents.Create("npc_vj_test_player") if not IsValid(e) then return e end
		e:SetPos(p)
		if i % 2 == 0 then e.VJ_NPC_Class = { "CLASS_BENCH" } e.AlliedWithPlayerAllies = false end
		return e, function() e:Give(({ "weapon_vj_smg1", "weapon_vj_ar2", "weapon_vj_ak47" })[i % 3 + 1]) end
	end,
	vjcreature = function(i, p)
		local e = ents.Create("npc_vj_bench_zombie") if not IsValid(e) then return e end
		e:SetPos(p) if i % 2 == 0 then e.VJ_NPC_Class = { "CLASS_BENCH" } end
		return e
	end,
	rusty = function(i, p)
		local e = ents.Create("npc_rusty_bench_zombie") e:SetPos(p)
		if i % 2 == 0 then e.NPCClass = CLASS_ANTLION end
		return e
	end,
	drg = function(i, p)
		local e = ents.Create(({ "npc_drg_zombie", "npc_drg_antlion", "npc_drg_headcrab" })[i % 3 + 1])
		if IsValid(e) then e:SetPos(p) end
		return e
	end,
	-- ZBase places, spawns and arms its NPCs itself.
	zbase = function(i, p) return ZBaseSpawnZBaseNPC(i % 2 == 0 and "zb_combine_soldier" or "zb_human_rebel", p, vector_up, ({ "weapon_smg1", "weapon_ar2", "weapon_shotgun" })[i % 3 + 1]), "spawned" end,
	zbcreature = function(i, p) return ZBaseSpawnZBaseNPC(i % 2 == 0 and "zb_antlion" or i % 4 == 1 and "zb_zombie" or "zb_fastzombie", p, vector_up), "spawned" end,
}
local function fill(n)
	for i = 1, n do
		if not IsValid(npcs[i]) then
			local e, after = make[kind](i, spots[(i * 2 - 1) % #spots + 1])
			if IsValid(e) then
				if after ~= "spawned" then e:Spawn() e:Activate() if after then after() end end
				e:SetMaxHealth(1000000) e:SetHealth(1000000) npcs[i] = e
			end
		end
	end
end

local measuring, last, times = false, nil, {}
-- What the NPCs do: NPCs that stand still cost nothing, and prove nothing. Shots are the cartridges that leave the clips.
local shots, walked, bites, clips, places = 0, 0, 0, {}, {}
hook.Add("Tick", "npc_bench", function()
	for i, e in pairs(npcs) do
		if IsValid(e) then
			local w = e.GetActiveWeapon and e:GetActiveWeapon()
			local clip = IsValid(w) and w:Clip1() or 0
			if measuring and clip < (clips[i] or 0) then shots = shots + clips[i] - clip end
			clips[i] = clip
			local p = e:GetPos()
			if measuring and places[i] then walked = walked + math.min(p:Distance(places[i]), 50) end
			places[i] = p
		end
	end
end)
hook.Add("EntityTakeDamage", "npc_bench", function(e, d) local a = d:GetAttacker() if measuring and IsValid(a) and (a:IsNPC() or a:IsNextBot()) and not d:IsBulletDamage() then bites = bites + 1 end end)
hook.Add("Think", "npc_bench", function()
	local now = SysTime()
	if measuring and last then times[#times + 1] = (now - last) * 1000 end
	last = now
end)
local function step()
	stage = stage + 1
	local want = tonumber(cfg[stage + 1])
	if not want then out("end") return end
	fill(want)
	timer.Simple(WARM, function()
		fill(want) times, measuring, last, shots, walked, bites = {}, true, nil, 0, 0, 0
		timer.Simple(TIME, function()
			measuring = false table.sort(times)
			local alive, fight, sum = 0, 0, 0
			for i = 1, want do
				local e = npcs[i]
				if IsValid(e) then alive = alive + 1 if e.GetEnemy and IsValid(e:GetEnemy()) then fight = fight + 1 end end
			end
			for _, t in ipairs(times) do sum = sum + t end
			out(string.format("%s %d: %.1f ticks per second, 99%% under %.1f ms, longest %.1f ms, %d alive, %d with an enemy, %d shots, %d other attacks, %d units walked per NPC", kind, want, #times / sum * 1000, times[math.ceil(#times * 0.99)], times[#times], alive, fight, shots, bites, walked / want))
			step()
		end)
	end)
end
hook.Add("PlayerSpawn", "npc_bench", function(p) p:GodEnable() end)
timer.Simple(9, function()
	find_spots()
	for _, p in ipairs(player.GetAll()) do p:GodEnable() end
	step()
end)
