-- The heavy Combine units (ceiling turret, camera, strider, attack helicopter, gunship, dropship) and the
-- flechettes of the hunter. Rhythms, damage, poses and sounds were recorded on the stock server; a value without a
-- comment comes from there.
--
-- npc.lua keeps the common part: enemies, animation, health. A class adds here a brain (ten times per second), `tick`
-- (every tick: turning, aiming, shooting), `resist` (what a hit really takes) and `died` (true: no ragdoll).

local N, AI, M, I = __lemni_npc, __lemni_npc_ai, __lemni_mapapi, __lemni_int
local IDX, E = I.IDX, I.E
local DEFS, BRAINS = N.DEFS, N.BRAINS
local V = __lemni_vec
local floor, abs, min, max, random = math.floor, math.abs, math.min, math.max, math.random
local sin, cos, rad, deg, atan2, sqrt = math.sin, math.cos, math.rad, math.deg, math.atan2, math.sqrt
local band, bor = bit.band, bit.bor

local DMG_CRUSH, DMG_SLASH, DMG_BURN, DMG_VEHICLE, DMG_CLUB, DMG_SHOCK, DMG_ACID, DMG_PHYSGUN, DMG_DIRECT, DMG_SNIPER = 1, 4, 8, 16, 128, 256, 1048576, 8388608, 268435456, 1073741824
local DMG_GENERIC, DMG_BULLET, DMG_BLAST, DMG_NEVERGIB, DMG_AIRBOAT, DMG_DISSOLVE, DMG_NOFORCE, DMG_BUCKSHOT = 0, 2, 64, 4096, 33554432, 67108864, 2048, 536870912
local MASK_SHOT, MASK_NPCSOLID = 1174421507, 33701899
local FL_NOTARGET = 65536
local HARMLESS_EXPLOSION = "1065" -- the spawn flags of env_explosion: no damage, no smoke, no sparks, no light

local ACTIVE = {} -- the states that `tick` runs for

local function norm(a) a = a % 360 return a > 180 and a - 360 or a end
local function clamp(x, lo, hi) return x < lo and lo or x > hi and hi or x end
local function setting(name, def) local cv = GetConVar(name) return cv and cv:GetFloat() or def end
local function is_class(e, c) return IsValid(e) and e:GetClass() == c end

-- What a unit does with an attack whose trace hit it, before any hook. False: nothing gets through, and no hook runs.
-- `resist` comes after the hooks and also for the damage that has no trace.
do
	local function blast_or_airboat(dmg, t) return band(t, bor(DMG_BLAST, DMG_AIRBOAT)) ~= 0 end
	local TRACED = {
		npc_strider = function(dmg, t, group) if band(t, DMG_BULLET) ~= 0 and group ~= 1 then dmg:SetDamage(0.01) end end,
		npc_helicopter = function(dmg, t) return band(t, DMG_AIRBOAT) ~= 0 or is_class(dmg:GetInflictor(), "rpg_missile") or is_class(dmg:GetAttacker(), "rpg_missile") end,
		npc_combinegunship = blast_or_airboat,
		npc_combinedropship = blast_or_airboat,
		npc_hunter = function(dmg, t)
			if band(t, DMG_BUCKSHOT) ~= 0 then dmg:ScaleDamage(setting("sk_hunter_buckshot_damage_scale", 0.5))
			elseif band(t, bor(DMG_BULLET, DMG_NEVERGIB)) ~= 0 then dmg:ScaleDamage(game.GetAmmoName(dmg:GetAmmoType()) == "357" and 1.16 or setting("sk_hunter_bullet_damage_scale", 0.6)) end
		end,
		npc_antlionguard = function(dmg, t)
			if band(t, DMG_BUCKSHOT) ~= 0 then dmg:ScaleDamage(0.5) elseif band(t, DMG_BULLET) ~= 0 then dmg:ScaleDamage(0.25) end
		end,
		-- Its chest and its belly resist, and group 10 is its head behind a plate that stops 20 damage.
		npc_vortigaunt = function(dmg, t, group)
			if band(t, DMG_SHOCK) ~= 0 and is_class(dmg:GetAttacker(), "npc_vortigaunt") then dmg:SetDamage(0.01) end
			if (group == 2 or group == 3) and band(t, bor(DMG_BULLET, DMG_SLASH, DMG_BLAST)) ~= 0 then dmg:ScaleDamage(0.5) end
			if group ~= 10 then return end
			if band(t, bor(DMG_BULLET, DMG_SLASH, DMG_CLUB)) ~= 0 then dmg:SetDamage(max(dmg:GetDamage() - 20, 0.01)) end
			return true, 1
		end,
		npc_rollermine = function(dmg, t) if band(t, bor(DMG_BULLET, DMG_CLUB)) ~= 0 then dmg:SetDamageForce(dmg:GetDamageForce() * 20) end end,
	}
	local HUMANOID = { npc_combine_s = true, npc_metropolice = true, npc_citizen = true, npc_alyx = true, npc_barney = true, npc_monk = true, npc_eli = true, npc_kleiner = true, npc_mossman = true, npc_magnusson = true, npc_breen = true, npc_vortigaunt = true, npc_hunter = true }
	local ZOMBIES = { "npc_zombie", "npc_zombie_torso", "npc_fastzombie", "npc_fastzombie_torso", "npc_poisonzombie", "npc_zombine" }
	for _, c in ipairs(ZOMBIES) do
		TRACED[c] = function(dmg, t, group, st)
			if st and group == 1 then st.headshot = true end
			if st and st.frag then E.zombine_hit(st, dmg, group) end
			if band(t, DMG_BUCKSHOT) ~= 0 then dmg:ScaleDamage(0.625) end
		end
	end
	-- The shot of a gravity gun kills a bird, and takes a third of the health of a headcrab.
	for c, part in pairs({ npc_crow = 1, npc_pigeon = 1, npc_seagull = 1, npc_headcrab = 3, npc_headcrab_fast = 3, npc_headcrab_black = 3, npc_headcrab_poison = 3 }) do
		TRACED[c] = function(dmg, t, _, st)
			if not st or band(t, DMG_PHYSGUN) == 0 then return end
			dmg:SetDamage(st.e:GetMaxHealth() / part)
			if part == 3 and not st.leap then E.npc_throw(st, dmg:GetDamageForce() * 1000, true) end
		end
	end
	-- It throws an antlion on its back.
	for _, c in ipairs({ "npc_antlion", "npc_antlion_worker" }) do
		TRACED[c] = function(dmg, t, _, st)
			if not st or band(t, DMG_PHYSGUN) == 0 or st.leap then return end
			if st.onground and st.sched then AI.set_sched(st, "SCHED_ANTLION_FLIP", CurTime()) end
			E.npc_throw(st, dmg:GetDamageForce() * random(500, 1000) + V(0, 0, 64), true)
		end
	end
	E.npc_traced = function(ent, dmg, group)
		local st = N.NPCS[IDX[ent] or -1]
		if st then st.hitgroup = group end
		local class = st and st.class or ent:GetClass()
		local f = TRACED[class]
		if f then
			local through, other = f(dmg, dmg:GetDamageType(), group, st)
			if through == false then return false end
			group = other or group
		end
		-- A hit on the head by a player it hates, never saw and has within 360 units kills any of these at once (CAI_BaseHumanoid).
		local by = dmg:GetAttacker()
		if group == 1 and st and HUMANOID[class] and IsValid(by) and by:IsPlayer() and by ~= st.enemy and not st.mem[by] and st.npcstate ~= 4
			and N.disp(st, by) == D_HT and by:GetPos():DistToSqr(ent:GetPos()) <= 360 * 360 then dmg:SetDamage(ent:Health()) end
		return true, group
	end
	-- What is left of a wound after the hooks, with or without a trace.
	local function set_resist(classes, f) for _, c in ipairs(classes) do DEFS[c].resist = f end end
	set_resist(ZOMBIES, function(st, dmg, amt)
		local t, head, most = dmg:GetDamageType(), st.headshot, max(st.e:GetMaxHealth(), 1)
		st.headshot = nil
		-- Hurt by a fifth of its health, a poison zombie throws its next headcrab at once.
		if st.nest and amt >= most * 0.2 then st.next_crab = CurTime() end
		if band(t, DMG_BURN) ~= 0 then
			-- One that burns only suffers from its own flames; the others catch fire after a tenth of their health in 5 seconds.
			if st.e:IsOnFire() then return band(t, DMG_DIRECT) ~= 0 and amt or 0 end
			local now = CurTime()
			st.burnt = (now < (st.burnt_until or 0) and st.burnt or 0) + amt
			st.burnt_until = now + 5
			if st.burnt >= st.e:GetMaxHealth() * 0.1 then st.e:Ignite(100) end
		end
		-- Bullets do half of their damage outside the head, those of a shotgun or of a sniper aside.
		if not head and band(t, bor(DMG_BULLET, DMG_BUCKSHOT, DMG_SNIPER)) == DMG_BULLET then amt = amt * 0.5 end
		st.wound_head, st.wound_part = head, min(amt / most, 1) -- for its headcrab, if it dies
		return amt
	end)
	set_resist({ "npc_headcrab", "npc_headcrab_fast", "npc_headcrab_black" }, function(st, dmg, amt)
		local t = dmg:GetDamageType()
		if band(t, DMG_ACID) ~= 0 then amt = 0 end
		if band(t, DMG_CLUB) ~= 0 then amt = st.e:Health() end
		if band(t, DMG_BLAST) ~= 0 and random(0, 1) == 0 then st.e:Ignite(30) end
		if band(t, DMG_BURN) ~= 0 then
			amt = amt * 0.25
			st.e:Ignite(30)
		end
		return amt
	end)
	set_resist({ "npc_barnacle" }, function(st, dmg, amt)
		if band(dmg:GetDamageType(), DMG_CLUB) ~= 0 then amt = st.e:Health() end
		return is_class(dmg:GetAttacker(), "npc_alyx") and amt * 2 or amt
	end)
	local function no_crush_no_burn(_, dmg, amt) return band(dmg:GetDamageType(), bor(DMG_CRUSH, DMG_BURN)) ~= 0 and 0 or amt end
	set_resist({ "npc_vortigaunt" }, no_crush_no_burn)
	-- A wound takes a quarter of the health of these at most, unless an object crushes them.
	set_resist({ "npc_alyx", "npc_barney", "npc_monk" }, function(st, dmg, amt)
		local t = dmg:GetDamageType()
		if st.class == "npc_alyx" then amt = no_crush_no_burn(st, dmg, amt) end
		return t ~= DMG_GENERIC and band(t, DMG_CRUSH) == 0 and min(amt, st.e:GetMaxHealth() * 0.25) or amt
	end)
	set_resist({ "npc_manhack" }, function(st, dmg, amt)
		local t, by = dmg:GetDamageType(), dmg:GetAttacker()
		if IsValid(st.body) and t ~= DMG_GENERIC and band(t, DMG_CRUSH) == 0 then
			st.stall = CurTime() + 0.25
			if band(t, DMG_CLUB) ~= 0 and IsValid(by) then st.body:AddVelocity((st.e:GetPos() - by:EyePos()):GetNormalized() * 160) else E.npc_push(st.e, dmg, 1) end
		end
		if game.GetAmmoName(dmg:GetAmmoType()) == "SniperRound" then amt = floor(st.e:GetMaxHealth() / 2) end
		return band(t, DMG_PHYSGUN) ~= 0 and 1 or band(t, DMG_AIRBOAT) ~= 0 and st.e:Health() or band(t, DMG_CLUB) ~= 0 and amt * 1.5 or amt
	end)
	-- An object only hurts these two when a player threw it. A vehicle does more to a hunter.
	set_resist({ "npc_hunter" }, function(_, dmg, amt)
		local t = dmg:GetDamageType()
		if band(t, DMG_CRUSH) == 0 then return amt end
		local vehicle = band(t, DMG_VEHICLE) ~= 0
		if not vehicle and not E.physics_attacker(dmg:GetInflictor(), 4) then return 0 end
		if amt < 10 then return 0 end
		return vehicle and amt * setting("sk_hunter_vehicle_damage_scale", 2.2) or amt
	end)
	set_resist({ "npc_antlionguard" }, function(st, dmg, amt)
		local t, by = dmg:GetDamageType(), dmg:GetAttacker()
		if by ~= st.e and is_class(by, "npc_antlionguard") then return 0 end
		if band(t, DMG_CRUSH) == 0 then return setting("skill", 1) >= 3 and amt * 0.75 or amt end
		if band(t, DMG_VEHICLE) == 0 and not E.physics_attacker(dmg:GetInflictor(), 4) then return 0 end
		return min(amt, 100)
	end)
	-- Some allies heal by themselves: 5 points per second, as measured on stock, and a third of it on the hardest skill.
	for _, c in ipairs({ "npc_alyx", "npc_barney", "npc_monk" }) do DEFS[c].heals = true end
	function E.ally_heal(st, now)
		local hp, full, last = st.e:Health(), st.e:GetMaxHealth(), st.healed or now
		st.healed = now
		if hp >= full then return end
		local got = (st.heal_part or 0) + (now - last) * 1.5 / max(setting("sk_ally_regen_time", 0.3003), 0.01) / (setting("skill", 1) >= 3 and 3 or 1)
		local whole = floor(got)
		st.heal_part = got - whole
		if whole > 0 then st.e:SetHealth(min(hp + whole, full)) end
	end

	-- Fire. False: this one does not burn.
	local IS_ZOMBIE = {}
	for _, c in ipairs(ZOMBIES) do IS_ZOMBIE[c] = true end
	local ON_FIRE = { npc_combine_s = { idle = "ACT_COMBINE_BUGBAIT", angry = "ACT_COMBINE_BUGBAIT" }, npc_metropolice = { idle = "ACT_IDLE_ON_FIRE", angry = "ACT_IDLE_ON_FIRE" } }
	for _, c in ipairs(ZOMBIES) do ON_FIRE[c] = { idle = "ACT_IDLE_ON_FIRE", angry = "ACT_IDLE_ON_FIRE", ACT_IDLE = "ACT_IDLE_ON_FIRE" } end
	function E.npc_ignites(e)
		local st = N.NPCS[IDX[e] or -1]
		if not st or st.dead then return true end
		if st.class == "npc_manhack" then return false end
		if st.class == "npc_antlion" or st.class == "npc_antlion_worker" then
			local d = DamageInfo()
			d:SetDamage(e:Health() + 1) d:SetAttacker(e) d:SetInflictor(e)
			e:TakeDamageInfo(d)
			return false
		end
		if not e:IsOnFire() and IS_ZOMBIE[st.class] then e:SetHealth(min(e:Health(), floor(5 * (8 + random() * 4)))) end
		st.lit = true
		return true
	end
	function E.burning_act(st, key)
		if not st.e:IsOnFire() then st.lit = nil return key end
		local acts = ON_FIRE[st.class]
		local act = acts and acts[key]
		return act and N.has_act(st, act) and act or key
	end

	-- The push of a wound on an NPC that is a physics object, and the types of damage that do not push.
	local STILL = bor(DMG_CRUSH, DMG_BURN, 32, 2048, 16384, 32768, 65536, 131072, 262144, 524288, DMG_ACID, 2097152, DMG_PHYSGUN, 16777216)
	local function push(e, dmg, scale)
		local t, ph = dmg:GetDamageType(), e:GetPhysicsObject()
		if t == DMG_GENERIC or band(t, STILL) ~= 0 or not IsValid(ph) or e:IsPlayerHolding() then return end
		ph:ApplyForceOffset(dmg:GetDamageForce() * scale, dmg:GetDamagePosition())
	end
	E.npc_push = push
	local function toss(ph) if IsValid(ph) then ph:AddAngleVelocity(V(random(-400, 400), random(-400, 400), random(-400, 400))) end end

	local TURRET = DEFS.npc_turret_floor
	local function deploy(st, now)
		st.turret_state, st.last_target = "opening", now
		N.play(st, "open", true)
		st.open_at = now + N.seq_dur(st)
		st.e:EmitSound("NPC_FloorTurret.Deploy")
	end
	-- Nothing hurts a floor turret, but bullets, blasts and above all blows push it, and wake it.
	TURRET.resist = function(st, dmg)
		local t, now = dmg:GetDamageType(), CurTime()
		local blow = band(t, bor(DMG_SLASH, DMG_CLUB)) ~= 0
		if blow then st.unsteady = now + 2 end
		push(st.e, dmg, (blow or band(t, DMG_BLAST) ~= 0) and 2 or band(t, bor(DMG_BULLET, DMG_BUCKSHOT)) == DMG_BULLET and 2.5 or 1)
		st.last_target = now
		if not st.down and (st.turret_state or "closed") == "closed" then deploy(st, now) end
		return 0, true
	end
	-- On its side, it shoots at random for two seconds, closes and counts as dead until somebody puts it upright again. One
	-- of the citizens does not shoot, and beeps for help. True while it is down.
	local WILD = { ammo = "Pistol", spread = 0.1743, tracer = "AR2Tracer" }
	function E.turret_down(st, now)
		local e, d = st.e, st.down
		local i = st.idx
		if e:GetUp().z >= 0.5 then
			if not d then return false end
			st.down, st.npcstate = nil, 1
			E.setint(i, "prop:m_lifeState", 0)
			e:SetCollisionGroup(0)
			deploy(st, now)
			return false
		end
		if not d then
			if e:IsPlayerHolding() then return false end
			d = { wild = now + 2 + random() * 0.5 }
			st.down, st.npcstate, st.firing, st.lookat = d, 7, false, nil
			N.set_enemy(st, NULL, now)
			E.setint(i, "prop:m_lifeState", 2)
			e:EmitSound("NPC_FloorTurret.Alarm")
		end
		local ours = st.cls == 2
		if now < d.wild then
			if ours then return true end
			N.play(st, "fire")
			N.set_pose(st, "aim_yaw", random(-60, 60))
			N.set_pose(st, "aim_pitch", random(-15, 15))
			local id = e:LookupAttachment("eyes")
			local at = id > 0 and e:GetAttachment(id)
			e:EmitSound("NPC_FloorTurret.ShotSounds")
			E.shoot_wild(st, at and at.Pos or N.center_of(e), at and at.Ang:Forward() or e:GetForward(), WILD)
		elseif not d.closed then
			N.set_pose(st, "aim_yaw", 0)
			N.set_pose(st, "aim_pitch", 0)
			e:EmitSound("NPC_FloorTurret.Die")
			e:EmitSound("NPC_FloorTurret.Retract")
			N.play(st, "close", true)
			d.closed = now + N.seq_dur(st)
			E.setint(i, "prop:m_lifeState", 1)
			__lemni_hrun("OnNPCKilled", e, NULL, NULL)
		elseif not d.off then
			if now < d.closed then return true end
			d.off = true
			N.play(st, "closed")
			e:SetCollisionGroup(2)
			M.fire_output(e, "OnTipped", e)
		elseif ours and now >= (d.beep or 0) then
			d.beep = now + 0.5
			e:EmitSound("NPC_FloorTurret.AlarmPing")
		end
		return true
	end

	-- Fire and explosions set off a rollermine a moment later; those of another rollermine only make it hop.
	local function hop(st, now)
		local ph = st.e:GetPhysicsObject()
		if now < (st.next_hop or 0) or not IsValid(ph) then return end
		st.next_hop = now + 2
		ph:ApplyForceCenter(V(0, 0, 300 * ph:GetMass()))
		toss(ph)
	end
	DEFS.npc_rollermine.resist = function(st, dmg)
		local e, t, by = st.e, dmg:GetDamageType(), dmg:GetAttacker()
		if band(t, DMG_BURN) == 0 then
			push(e, dmg, 1)
			toss(e:GetPhysicsObject())
		end
		if band(t, bor(DMG_BURN, DMG_BLAST)) == 0 or st.fuse then return 0, true end
		if is_class(by, st.class) then
			st.dazed = CurTime() + setting("sk_rollermine_stun_delay", 1)
			hop(st, CurTime())
			return 0, true
		end
		st.fuse = true
		timer.Simple(0.1 + random() * 0.4, function()
			if not IsValid(e) or st.dead then return end
			hop(st, CurTime())
			e:EmitSound("NPC_RollerMine.Hurt")
			timer.Simple(0.5, function()
				if not IsValid(e) or st.dead then return end
				local x = ents.Create("env_explosion")
				x:SetPos(N.center_of(e))
				x:SetKeyValue("spawnflags", "1") -- no damage: the mine does it
				x:SetKeyValue("iMagnitude", "25")
				x:Spawn()
				x:Fire("Explode")
				util.BlastDamage(e, e, N.center_of(e), 128, 25)
				local d = DamageInfo()
				d:SetDamage(1) d:SetAttacker(e) d:SetInflictor(e)
				N.die(st, d)
			end)
		end)
		return 0, true
	end
	DEFS.npc_rollermine.died = function(st) st.e:Remove() return true end
	-- How each class takes a wound: whether it counts at all, and whether it is a heavy one (IsLightDamage and IsHeavyDamage).
	local WOUND = {
		npc_antlion = function(st, amt) return amt > 3 and random(0, 1) == 1, amt > 20 end,
		npc_antlionguard = function(st, amt, t) return false, band(t, DMG_BLAST) ~= 0 and amt > 25 or band(t, DMG_CRUSH) ~= 0 and amt >= 20 and st.e:Health() > st.e:GetMaxHealth() * 0.25 end,
		npc_metropolice = function(st, amt, t) return true, amt > 20 or band(t, DMG_BULLET) ~= 0 end,
		-- CNPC_CombineS::IsHeavyDamage. It also counts a blast of buckshot from 28 on, which is more than 20 anyway.
		npc_combine_s = function(st, amt, t, ammo)
			return true, amt > 20 or ammo == "AR2" or ammo == "357" or band(t, DMG_SHOCK) ~= 0 and setting("hl2_episodic", 1) ~= 0
		end,
		npc_hunter = function(st, amt)
			local now = CurTime()
			if amt < 45 or amt < 180 and now < (st.next_heavy or 0) then return true, false end
			st.next_heavy = now + 15 + random() * 10
			return true, true
		end,
		npc_zombie = function(st, amt, t)
			if band(t, DMG_BUCKSHOT) ~= 0 and amt > st.e:GetMaxHealth() / 3 then return true, true end
			if band(t, bor(DMG_BULLET, DMG_BUCKSHOT)) ~= 0 and not st.conds.COND_CAN_MELEE_ATTACK1 and random() > 0.5 then
				if random() > 0.75 then st.flinched = false end
				return true, true
			end
			return true, amt > 20
		end,
	}
	WOUND.npc_antlion_worker = WOUND.npc_antlion
	function E.wound(st, dmg, amt)
		local f = WOUND[st.class]
		if f then return f(st, amt, dmg:GetDamageType(), game.GetAmmoName(dmg:GetAmmoType())) end
		return true, amt > 20
	end
	-- A hunter flinches to the side that the blow pushes it to.
	function E.hunter_flinch(st, dmg)
		local now = CurTime()
		if now < (st.next_shake or 0) then st.next_shake = now + 0.3 + random() * 0.7 return end
		local fwd, way = st.e:GetForward(), dmg:GetDamageForce():GetNormalized()
		local dot = fwd:Dot(way)
		local side = dot > 0.707 and "N" or dot < -0.707 and "S" or fwd:Cross(way).z > 0 and "W" or "E"
		if st.shake == side and now < (st.shake_until or 0) then return end
		st.shake, st.shake_until = side, now + E.gesture(st, "ACT_HUNTER_FLINCH_" .. side)
		st.next_shake = now + 0.3 + random() * 0.7
	end
end

-- The enemy, if it was in view a moment ago: an NPC looks around only a few times per second.
local function seen(st, now)
	local en = st.enemy
	if not IsValid(en) or not N.alive(en) then return nil end
	local m = st.mem[en]
	return m and now - m.last < 0.6 and en or nil
end

local function attach(st, name)
	local e = st.e
	local id = e:LookupAttachment(name)
	local at = id > 0 and e:GetAttachment(id)
	return at and at.Pos or N.center_of(e), id
end
-- The end of the gun, computed again for a shot and otherwise a few times per second: it costs all the bones of the model.
local function muzzle(st, name, now, shot)
	if shot or now >= (st.muzzle_until or 0) then
		st.muzzle, st.muzzle_att = attach(st, name)
		st.muzzle_until = now + 0.15
	end
	return st.muzzle, st.muzzle_att
end

-- Guns aim at the eyes of players and at the middle of the others. `spread`: at random between the eyes of a player and
-- the chest.
local function aim_point(en, spread)
	if not en:IsPlayer() then return N.target_pos(en) end
	local eye = en:EyePos()
	return spread and LerpVector(random() * 0.3, eye, en:GetPos()) or eye
end

-- Yaw (to the left) and pitch (downwards) from a point to another, relative to the body.
local function angles_to(st, from, to)
	local dx, dy, dz = to.x - from.x, to.y - from.y, to.z - from.z
	return norm(deg(atan2(dy, dx)) - st.yaw), -deg(atan2(dz, sqrt(dx * dx + dy * dy)))
end

local function pose_to(st, name, goal, step)
	local cur = st.aim[name] or 0
	if cur == goal then return end
	cur = cur + clamp(goal - cur, -step, step)
	st.aim[name] = cur
	N.set_pose(st, name, cur)
end

local function turn(st, dt, goal, speed, accel, gain)
	local w = st.yawvel or 0
	local want = clamp(norm(goal - st.yaw) * gain, -speed, speed)
	st.yawvel = w + clamp(want - w, -accel * dt, accel * dt)
	st.yaw = norm(st.yaw + st.yawvel * dt)
	st.ideal_yaw = st.yaw
end
local function turn_to(st, dt, en, speed, accel, gain)
	local p, ep = st.e:GetPos(), en:GetPos()
	turn(st, dt, deg(atan2(ep.y - p.y, ep.x - p.x)), speed, accel, gain)
end

local function place(st, pos, pitch, roll)
	E.setvec(st.idx, "origin", pos.x, pos.y, pos.z)
	E.setvec(st.idx, "angles", pitch, st.yaw, roll)
end

-- Stays around the place where it was put. When something else moves it (physgun, SetPos), that is the new place.
local function hover(st, now, side, height)
	local p = st.e:GetPos()
	local h = st.hover
	if not h or p:DistToSqr(h.last) > 4 then
		h = { at = p, t0 = now, last = p, room = 1 }
		for _, d in ipairs({ V(side, 0, 0), V(-side, 0, 0), V(0, side, 0), V(0, -side, 0), V(0, 0, height), V(0, 0, -height) }) do
			h.room = min(h.room, N.trace_hull(st, p, p + d).Fraction)
		end
		st.hover = h
	end
	local t = now - h.t0
	local k = h.room * min(t / 2, 1)
	h.last = V(h.at.x + side * k * sin(t * 1.3), h.at.y + side * k * sin(t * 1.1), h.at.z + height * k * sin(t * 2.6))
	place(st, h.last, 5 * k * sin(t * 1.9), 4 * k * sin(t * 1.5) - clamp((st.yawvel or 0) * 0.05, -6, 6))
end

-- Without an enemy, a flying unit looks elsewhere every few seconds.
local function wander_yaw(st, now)
	if now >= (st.next_yaw or 0) then
		st.next_yaw = now + 3 + random() * 3
		st.want_yaw = norm(st.yaw + random(-120, 120))
	end
	return st.want_yaw
end

-- A direction within so many degrees of another.
local function jitter(dir, degrees)
	local a = dir:Angle()
	a.p, a.y = a.p + (random() * 2 - 1) * degrees, a.y + (random() * 2 - 1) * degrees
	return a:Forward()
end

-- One bullet. Hooks see a damage of 0, as on stock: the real one is the one of the ammo for NPCs, or for players with
-- `vs_player`, the ammos that spare them.
local function shoot(st, src, dir, gun)
	local e, id = st.e, game.GetAmmoID(gun.ammo)
	local npc, ply, push = game.GetAmmoNPCDamage(id), game.GetAmmoPlayerDamage(id), game.GetAmmoForce(id)
	local hit
	local bullet = { Attacker = e, Src = src, Dir = dir, Spread = V(gun.spread or 0, gun.spread or 0, 0), Num = 1, Damage = 0, Force = 1, Tracer = 1, AmmoType = gun.ammo }
	bullet.Callback = function(_, tr, dmg)
		hit = tr
		dmg:SetDamageForce(tr.Normal * push)
		local on_player = gun.vs_player and IsValid(tr.Entity) and tr.Entity:IsPlayer()
		if bullet.Damage == 0 then dmg:SetDamage(on_player and ply or npc) end
		if on_player then dmg:SetDamageType(bor(DMG_BULLET, DMG_NEVERGIB)) end
	end
	e:FireBullets(bullet)
	if not hit then return end
	local ed = EffectData()
	ed:SetStart(src) ed:SetOrigin(hit.HitPos) ed:SetEntity(e) ed:SetScale(5000) ed:SetFlags(1)
	util.Effect(gun.tracer, ed)
	if not hit.Hit or hit.HitSky then return end
	ed = EffectData()
	ed:SetStart(src) ed:SetOrigin(hit.HitPos) ed:SetNormal(hit.HitNormal) ed:SetSurfaceProp(hit.SurfaceProps or 0) ed:SetDamageType(DMG_BULLET) ed:SetHitBox(hit.HitBox or 0)
	ed:SetEntity(IsValid(hit.Entity) and hit.Entity or game.GetWorld())
	util.Effect("Impact", ed)
	if gun.impact then util.Effect(gun.impact, ed) end
end

E.shoot_wild = shoot

local function muzzle_flash(st, name, src, att)
	local ed = EffectData()
	ed:SetOrigin(src) ed:SetEntity(st.e) ed:SetAttachment(att) ed:SetScale(1)
	util.Effect(name, ed)
end

local function explosion(pos, owner)
	local x = ents.Create("env_explosion")
	if not IsValid(x) then return end
	x:SetPos(pos)
	if IsValid(owner) then x:SetOwner(owner) end
	x:SetKeyValue("spawnflags", HARMLESS_EXPLOSION)
	x:SetKeyValue("iMagnitude", "100")
	x:Spawn()
	x:Fire("Explode")
	sound.Play("BaseExplosionEffect.Sound", pos, 140, 100, 1)
end

local function gibs(st, models, speed)
	local pos, ang = N.center_of(st.e), st.e:GetAngles()
	for _, m in ipairs(models) do
		local g = ents.Create("prop_physics")
		if IsValid(g) then
			g:SetModel("models/gibs/" .. m .. ".mdl")
			g:SetPos(pos + VectorRand() * 20)
			g:SetAngles(ang)
			g:SetKeyValue("spawnflags", "4") -- debris
			g:Spawn()
			local ph = g:GetPhysicsObject()
			if IsValid(ph) then
				ph:SetVelocity(VectorRand() * speed + V(0, 0, speed * 0.5))
				ph:AddAngleVelocity(VectorRand() * 200)
			end
			timer.Simple(15, function() if IsValid(g) then g:Remove() end end)
		end
	end
end

-- The NPCs that burst, and the pieces that they leave.
do
	-- The pieces that the model lists, each away from the middle at `speed` on top of `vel`.
	local function break_up(st, pos, vel, speed, spin)
		local turn = VectorRand() * spin
		for _, g in ipairs(I.break_server(st.e, nil, pos)) do
			local v = vel + VectorRand():GetNormalized() * speed
			for n = 0, g:GetPhysicsObjectCount() - 1 do
				local ph = g:GetPhysicsObjectNum(n)
				if IsValid(ph) then ph:SetVelocity(v) ph:AddAngleVelocity(turn) end
			end
		end
	end
	-- CGib::SpawnSpecificGibs: pieces from anywhere in its box, upwards, and faster when the blow was far too strong.
	local function throw_gibs(st, models, slow, fast)
		local e, mins, maxs = st.e, st.mins, st.maxs
		local hp = e:Health()
		local k = hp > -50 and 0.7 or hp > -200 and 2 or 3
		for _, m in ipairs(models) do
			local g = ents.Create("gib")
			if IsValid(g) then
				g:SetModel("models/gibs/" .. m .. ".mdl")
				g:SetPos(e:GetPos() + V(mins.x + random() * (maxs.x - mins.x), mins.y + random() * (maxs.y - mins.y), mins.z + random() * (maxs.z - mins.z)))
				g:SetAngles(e:GetAngles())
				g:Spawn()
				g:PhysicsInit(6)
				g:SetCollisionGroup(1)
				local ph = g:GetPhysicsObject()
				if IsValid(ph) then
					ph:SetVelocity(V(random() * 0.5 - 0.25, random() * 0.5 - 0.25, 0.75 + random() * 0.5) * (slow + random() * (fast - slow)) * k)
					ph:AddAngleVelocity(VectorRand() * 300)
				end
				SafeRemoveEntityDelayed(g, 25)
			end
		end
	end
	local function gone(st) st.e:Remove() return true end

	-- An antlion bursts when an explosion kills it, or when a blow takes far more than it had left.
	local WHOLE = bor(DMG_NEVERGIB, DMG_DISSOLVE)
	DEFS.npc_antlion.died = function(st, dmg)
		local t = dmg:GetDamageType()
		if band(t, WHOLE) ~= 0 or band(t, bor(DMG_BLAST, 8192)) == 0 and st.e:Health() >= -20 then return false end -- DMG_ALWAYSGIB
		ParticleEffect("AntlionGib", N.center_of(st.e), Angle(0, 0, 0))
		st.e:GibBreakClient(V(0, 0, 0))
		return gone(st)
	end
	-- A worker always does, and its poison hurts all around.
	DEFS.npc_antlion_worker.undissolved, DEFS.npc_antlionguard.undissolved = true, true
	DEFS.npc_antlion_worker.died = function(st, dmg)
		if band(dmg:GetDamageType(), WHOLE) ~= 0 then return false end
		local e = st.e
		if e:WaterLevel() < 2 then
			local d = __lemni_newdmg()
			d:SetDamage(setting("sk_antlion_worker_burst_damage", 50))
			d:SetDamageType(134348800) -- DMG_BLAST_SURFACE, DMG_POISON
			d:SetAttacker(e)
			d:SetInflictor(e)
			E.blast(d, e:GetPos(), setting("sk_antlion_worker_burst_radius", 160), e)
			ParticleEffect("antlion_gib_02", N.center_of(e), e:GetAngles())
		end
		break_up(st, N.eye_of(st), V(0, 0, 150), 250, 150)
		return gone(st)
	end
	-- A club, a crash or a blast shatters a manhack; anything else does half of the time, and the rest leaves it whole.
	DEFS.npc_manhack.died = function(st, dmg)
		local t, by = dmg:GetDamageType(), dmg:GetAttacker()
		if band(t, bor(DMG_CLUB, DMG_CRUSH, DMG_BLAST)) == 0 and random(0, 1) == 0 then return false end
		local pos, clubbed = st.e:GetPos(), band(t, DMG_CLUB) ~= 0 and IsValid(by)
		local vel = clubbed and (pos - by:WorldSpaceCenter()):GetNormalized() * 150 or st.e:GetVelocity()
		break_up(st, pos, vel, 60, clubbed and 2000 or 500)
		return gone(st)
	end
	local function scanner(pieces)
		return function(st)
			local e = st.e
			throw_gibs(st, pieces, 250, 500)
			if random() < 0.3 and not e:HasSpawnFlags(8192) then
				local cell = ents.Create("item_battery")
				if IsValid(cell) then cell:SetPos(e:GetPos()) cell:Spawn() end
			end
			explosion(N.center_of(e))
			return gone(st)
		end
	end
	DEFS.npc_cscanner.died = scanner({ "scanner_gib01", "scanner_gib02", "scanner_gib04", "scanner_gib05" })
	DEFS.npc_clawscanner.died = scanner({ "shield_scanner_gib1", "shield_scanner_gib2", "shield_scanner_gib3", "shield_scanner_gib4", "shield_scanner_gib5", "shield_scanner_gib6" })
	-- What a barnacle ate falls with it.
	DEFS.npc_barnacle.died = function(st)
		local bones = {}
		for _, b in ipairs({ "hgibs", "hgibs_rib", "hgibs_spine" }) do if random(0, 1) == 1 then bones[#bones + 1] = b end end
		throw_gibs(st, bones[1] and bones or { "hgibs" }, 10, 50)
		return false
	end
end

-- Looping sounds: { file, level, volume if it plays from the start }. npc.lua stops `loopsnd` when the NPC goes.
local function loops(st, list)
	local on = {}
	for k, l in pairs(list) do
		local s = CreateSound(st.e, l[1])
		s:SetSoundLevel(l[2])
		if l[3] then s:PlayEx(l[3], 100) end
		on[k] = s
	end
	st.looping = on -- not st.loops, which says whether the sequence of the NPC loops
	st.loopsnd = { Stop = function() for _, s in pairs(on) do s:Stop() end end }
end

local function define(class, new)
	local def = DEFS[class]
	for k, v in pairs(new) do def[k] = v end
	def.brain = class
	BRAINS[class] = function(st, now)
		if not ACTIVE[st] then
			ACTIVE[st] = true
			st.aim = {}
			st.fovdot = new.fovdot
			st.caps = new.caps or 0
			-- Without this, npc.lua would turn aim_yaw and aim_pitch back to 0.
			if st.m then st.m.__look = false end
			if new.start then new.start(st, now) end
		end
		new.think(st, now)
	end
end

local base_think = __lemni_ent_think
function __lemni_ent_think(now)
	base_think(now)
	if next(ACTIVE) == nil or N.cvnum("ai_disabled", 0) ~= 0 then return end
	local ai = __lemni_ai_ctl
	if ai and (ai.disabled or ai.stepping) then return end
	local dt = engine.TickInterval()
	for st in pairs(ACTIVE) do
		if not IsValid(st.e) or N.NPCS[st.idx] ~= st then
			ACTIVE[st] = nil
		else
			local ok, err = pcall(st.def.tick, st, now, dt)
			if not ok then ErrorNoHalt("[npc] " .. tostring(err) .. "\n") end
		end
	end
end

-- The two machines of the ceilings stay in place when they die. npc.lua no longer animates a dead NPC.
local function machine_died(sound, act)
	return function(st)
		local e = st.e
		explosion(e:GetPos(), e)
		e:SetHealth(0)
		timer.Simple(0.1, function() if IsValid(e) then e:EmitSound(sound) end end)
		N.play(st, act, true)
		return true
	end
end
local function machine_dead(st, dt)
	pose_to(st, "aim_yaw", 0, 90 * dt)
	pose_to(st, "aim_pitch", 0, 90 * dt)
	if st.si and st.cycle < 1 then
		st.cycle = min(1, st.cycle + dt / max(st.si.duration or 1, 0.1))
		E.setnum(st.idx, "prop:m_flCycle", st.cycle)
		E.setint(st.idx, "animtime", 0)
	end
end
-- `auto` of the class tells whether it works without waiting for an input, which may come before its first think.
local function machine_on(st)
	if st.on == nil then st.on = st.def.auto(st.e) end
	return st.on
end
local function machine_inputs(class, set)
	local function input(wanted)
		return function(e)
			local st = N.NPCS[IDX[e]]
			if st and st.e == e and not st.dead then set(st, wanted(st)) end
		end
	end
	M.MC[class] = { brushphys = false, input = {
		enable = input(function() return true end),
		disable = input(function() return false end),
		toggle = input(function(st) return not machine_on(st) end),
	} }
end
-- Looks from side to side.
local function machine_search(st, now, dt, name)
	pose_to(st, "aim_yaw", 45 * sin(now), 90 * dt)
	pose_to(st, "aim_pitch", 21, 90 * dt)
	if now >= (st.next_ping or 0) then
		st.next_ping = now + 1.02
		st.e:EmitSound(name .. ".Ping")
	end
end

do
local GUN = { ammo = "AR2", tracer = "AR2Tracer" }
local SNDS = "NPC_CeilingTurret"
local function go(st, mode, now, wait) st.mode, st.mode_end = mode, now + wait end
local function retire(st, now)
	st.e:EmitSound(SNDS .. ".Retire")
	N.play(st, "ACT_CEILING_TURRET_CLOSE", true)
	go(st, "closing", now, N.seq_dur(st))
end
define("npc_turret_ceiling", {
	bounds = { -16, -16, -24, 16, 16, 0 }, eye = -50, nogravity = true, nodrop = true, fovdot = 0.01,
	acts = { idle = { "ACT_CEILING_TURRET_CLOSED_IDLE" } },
	-- With spawn flag 32 it searches by itself, unless flag 64 makes it wait for the Enable input.
	auto = function(e) return e:HasSpawnFlags(32) and not e:HasSpawnFlags(64) end,
	start = function(st) st.mode = st.mode or "closed" end,
	think = function(st, now)
		local e = st.e
		local en = machine_on(st) and seen(st, now) or nil
		if en and abs((angles_to(st, e:GetPos(), en:GetPos()))) >= 90 then en = nil end
		st.target = en
		if st.mode == "closed" then
			if en then e:EmitSound(SNDS .. ".Alert") go(st, "alert", now, 0.25) end
		elseif now < st.mode_end then
			return
		elseif st.mode == "alert" then
			e:EmitSound(SNDS .. ".Deploy")
			N.play(st, "ACT_CEILING_TURRET_OPEN", true)
			go(st, "opening", now, N.seq_dur(st))
		elseif st.mode == "opening" then
			e:EmitSound(SNDS .. ".Move")
			e:EmitSound(SNDS .. ".Active")
			N.play(st, "ACT_CEILING_TURRET_OPEN_IDLE")
			go(st, "active", now, 0)
			st.next_shot, st.last_target = now + 0.15, now
		elseif st.mode == "active" then
			if en then
				st.last_target = now
			elseif now - st.last_target > 5.2 and not e:HasSpawnFlags(128) then -- 128: never retires
				retire(st, now)
			else
				N.play(st, "ACT_CEILING_TURRET_OPEN_IDLE")
			end
		elseif st.mode == "closing" then
			N.play(st, "idle")
			go(st, "closed", now, 0)
		end
	end,
	tick = function(st, now, dt)
		if st.dead then return machine_dead(st, dt) end
		if st.mode ~= "active" then
			pose_to(st, "aim_yaw", 0, 180 * dt)
			pose_to(st, "aim_pitch", 0, 180 * dt)
			return
		end
		local en = st.target
		if not IsValid(en) or not N.alive(en) then return machine_search(st, now, dt, SNDS) end
		local src = muzzle(st, "eyes", now, now >= st.next_shot)
		local tp = aim_point(en, true)
		local yaw, pitch = angles_to(st, src, tp)
		pose_to(st, "aim_yaw", yaw, 360 * dt)
		pose_to(st, "aim_pitch", pitch, 360 * dt)
		if now < st.next_shot or abs(norm(yaw - (st.aim.aim_yaw or 0))) > 10 then return end
		st.next_shot = now + 0.1
		st.e:EmitSound(SNDS .. ".Shoot")
		N.play(st, "ACT_CEILING_TURRET_FIRE", true)
		shoot(st, src, jitter(tp - src, 2), GUN)
	end,
	resist = function(st, dmg, amt) return st.mode == "active" and amt or amt * 0.1 end,
	died = machine_died(SNDS .. ".Die", "ACT_CEILING_TURRET_CLOSE"),
})
-- Enable opens it at once, enemy or not.
machine_inputs("npc_turret_ceiling", function(st, on)
	st.on, st.target = on, nil
	if not on then retire(st, CurTime()) elseif st.mode ~= "active" then go(st, "alert", CurTime(), 0) end
end)
end

-- The camera never attacks: it follows the players who come close.
do
local SNDS = "NPC_CombineCamera"
local function find_player(st)
	if N.cvnum("ai_ignoreplayers", 0) ~= 0 or st.e:HasSpawnFlags(64) then return nil end
	local eye = N.eye_of(st)
	local best, bd
	for _, p in ipairs(player.GetAll()) do
		local d = p:GetPos():Distance(st.e:GetPos())
		if p:Alive() and not p:IsFlagSet(FL_NOTARGET) and d <= (p == st.target and 450 or 300) and (not bd or d < bd) then
			local yaw = angles_to(st, eye, p:EyePos())
			if abs(norm(yaw - (st.aim.aim_yaw or 0))) <= 60 and N.visible_from(st, eye, p) then best, bd = p, d end
		end
	end
	return best
end
local function set(st, on)
	if st.on == on and st.open_at then return end
	st.on = on
	st.target = nil
	N.play(st, "ACT_COMBINE_CAMERA_CLOSE", true)
	-- Two animations of the model share the activity that opens it, and the other one closes it.
	if on then st.e:ResetSequence("deploy") end
	st.open_at = CurTime() + (on and 1.26 or N.seq_dur(st))
end
define("npc_combine_camera", {
	bounds = { -16, -16, -64, 16, 16, 0 }, eye = -50, nogravity = true, nodrop = true, fovdot = 0.5,
	acts = { idle = { "ACT_COMBINE_CAMERA_CLOSED_IDLE" } },
	-- Spawn flags: with 64 it ignores the players, with 128 it waits for the Enable input.
	auto = function(e) return not e:HasSpawnFlags(128) end,
	start = function(st) if machine_on(st) then set(st, true) end end,
	think = function(st, now)
		if now < (st.open_at or 0) then return end
		N.play(st, st.on and "ACT_COMBINE_CAMERA_OPEN_IDLE" or "idle")
		local p = st.on and find_player(st) or nil
		if p == st.target then return end
		if p and not IsValid(st.target) then
			st.e:EmitSound(SNDS .. ".Active")
			M.fire_output(st.e, "OnFoundPlayer", p)
		elseif not p then
			st.e:EmitSound(SNDS .. ".BecomeIdle")
		end
		st.target = p
	end,
	tick = function(st, now, dt)
		if st.dead then return machine_dead(st, dt) end
		if not st.on or now < (st.open_at or 0) then return end
		if not IsValid(st.target) then
			if now >= (st.next_ping or 0) then st.e:EmitSound(SNDS .. ".Move") end
			return machine_search(st, now, dt, SNDS)
		end
		local yaw, pitch = angles_to(st, N.eye_of(st), st.target:EyePos())
		pose_to(st, "aim_yaw", yaw, 180 * dt)
		pose_to(st, "aim_pitch", pitch, 180 * dt)
	end,
	died = machine_died(SNDS .. ".Die", "ACT_COMBINE_CAMERA_CLOSE"),
})
machine_inputs("npc_combine_camera", set)
end

do
local GUN = { ammo = "StriderMinigun", tracer = "StriderTracer", impact = "AR2Impact" }
-- Heights of its body over the ground: where it appears, and where it comes down to. Its legs are always unfolded.
local SPAWN_HEIGHT, HEIGHT, BODY_HEIGHT = 506, 487, 490
-- An explosion at its feet does nothing: it has to be within 200 units of a box around the neck.
local function near_head(e, pos)
	local neck = e:GetBonePosition(e:LookupBone("Combine_Strider.Neck_Bone") or 0)
	local d = 0
	for _, k in ipairs({ "x", "y", "z" }) do d = d + max(abs(pos[k] - neck[k]) - 38, 0) ^ 2 end
	return d < 200 * 200
end
define("npc_strider", {
	hull = 8, bounds = false, collision = 29, movetype = 3, fly = true, blood = -1, eye = -56.4, fovdot = 0, caps = 68943876,
	snd = { alert = "NPC_Strider.Alert", pain = "NPC_Strider.Pain", die = "NPC_Strider.Death" },
	-- It stands on its legs as soon as it appears, even through a ceiling and when nothing thinks: they are what an attack
	-- hits. Without ground near, it goes up as much and falls once it thinks.
	spawned = function(st)
		local p = st.e:GetPos()
		local down = util.TraceLine({ start = p, endpos = p - V(0, 0, 1024), filter = st.e, mask = MASK_NPCSOLID })
		st.yaw = st.e:GetAngles().y
		place(st, V(p.x, p.y, down.Hit and down.HitPos.z + SPAWN_HEIGHT or p.z + BODY_HEIGHT), 0, 0)
		N.set_pose(st, "body_height", BODY_HEIGHT)
	end,
	start = function(st, now) st.next_burst, st.left = now, 0 end,
	think = function(st, now)
		N.play(st, "idle")
		st.target = seen(st, now)
		local p = st.e:GetPos()
		local down = util.TraceHull({ start = p, endpos = p - V(0, 0, 4096), mins = V(-8, -8, 0), maxs = V(8, 8, 8), filter = st.e, mask = MASK_NPCSOLID })
		st.low_z = down.Hit and not down.StartSolid and down.HitPos.z + HEIGHT or nil
		if not st.target and now >= (st.next_gun_look or 0) then
			st.next_gun_look = now + 0.3 + random() * 1.5
			st.gun_yaw, st.gun_pitch = random(-87, 87), random(-40, 30)
		end
	end,
	tick = function(st, now, dt)
		local p = st.e:GetPos()
		-- It falls down to its height, and never goes up by itself.
		local z, low = p.z, st.low_z or p.z
		st.fall = z > low + 1 and (st.fall or 0) + 630 * dt or 0
		if st.fall > 0 then z = max(low, z - st.fall * dt) end
		local yaw0 = st.yaw
		local en = st.target
		if IsValid(en) and N.alive(en) then
			turn_to(st, dt, en, 140, 900, 6)
		else
			en, st.left = nil, 0
			turn(st, dt, yaw0, 140, 900, 6)
			pose_to(st, "minigunYaw", st.gun_yaw or 0, 330 * dt)
			pose_to(st, "minigunPitch", st.gun_pitch or 0, 330 * dt)
		end
		if z ~= p.z or st.yaw ~= yaw0 then place(st, V(p.x, p.y, z), 0, 0) end
		if not en then return end
		if st.left <= 0 then
			if now < st.next_burst then return end
			st.left, st.shots, st.next_shot = random(13, 17), 0, now
			st.side = random(2) == 1 and 1 or -1
		end
		local src, att = muzzle(st, "MiniGun", now, now >= st.next_shot)
		local tp = aim_point(en)
		local yaw, pitch = angles_to(st, src, tp)
		-- A burst starts above the enemy and to one side, and reaches it at the thirteenth shot.
		local off = max(0, 1 - st.shots / 12.5)
		pose_to(st, "minigunYaw", clamp(-yaw - st.side * 2.6 * off, -90, 90), 330 * dt)
		-- At a pose of 0 the gun of the model points 42 degrees down.
		pose_to(st, "minigunPitch", clamp(pitch - 42 - 12.5 * off, -45, 45), 330 * dt)
		if now < st.next_shot then return end
		st.next_shot = now + 0.2
		st.shots, st.left = st.shots + 1, st.left - 1
		if st.left <= 0 then st.next_burst = now + 1.15 end
		local a = (tp - src):Angle()
		a.p, a.y = a.p - 12.5 * off, a.y + st.side * 2.6 * off
		st.e:EmitSound("NPC_Strider.FireMinigun")
		muzzle_flash(st, "StriderMuzzleFlash", src, att)
		shoot(st, src, jitter(a:Forward(), 0.6), GUN)
	end,
	resist = function(st, dmg, amt)
		local t, inf = dmg:GetDamageType(), dmg:GetInflictor()
		if t == DMG_GENERIC then return amt end
		if is_class(inf, "prop_combine_ball") and band(t, DMG_DISSOLVE) ~= 0 then
			-- The ball of a player's pulse rifle does little, the one of a launcher kills.
			local ply = inf:GetOwner()
			return IsValid(ply) and ply:IsPlayer() and setting("strider_ar2_altfire_dmg", 25) or amt
		end
		if band(t, DMG_BLAST) ~= 0 and dmg:GetMaxDamage() > 50 and near_head(st.e, dmg:GetDamagePosition()) then
			local skill = clamp(floor(setting("skill", 2)), 1, 3)
			return floor(setting("sk_strider_health", 350) / max(1, setting("sk_strider_num_missiles" .. skill, skill == 1 and 5 or 7)))
		end
		return 0
	end,
	died = function(st, dmg)
		if not is_class(dmg:GetInflictor(), "prop_combine_ball") then return false end
		st.e:EmitSound("NPC_Strider.StriderBusterExplode")
		explosion(N.center_of(st.e))
		gibs(st, { "strider_gib1", "strider_gib2", "strider_gib3", "strider_gib4", "strider_gib5", "strider_gib6", "strider_gib7" }, 400)
		st.e:Remove()
		return true
	end,
})
end

do
local EXACT = { ammo = "HelicopterGun", tracer = "HelicopterTracer", impact = "HelicopterImpact", vs_player = true }
local WIDE = { ammo = "HelicopterGun", tracer = "HelicopterTracer", impact = "HelicopterImpact", vs_player = true, spread = 0.1736 }
define("npc_helicopter", {
	hull = 8, bounds = false, hp = 5600, blood = -1, fovdot = -1,
	start = function(st)
		loops(st, { rotor = { "^npc/attack_helicopter/aheli_rotor_loop1.wav", 130, 1 }, gun = { "npc/attack_helicopter/aheli_weapon_fire_loop3.wav", 140 } })
		st.last_hp = st.e:Health()
	end,
	think = function(st, now)
		st.target = seen(st, now)
		if not st.target then
			if st.gun == "fire" then st.looping.gun:Stop() end
			st.gun = nil
		elseif not st.gun then
			st.gun, st.gun_until = "wait", now + 1.7 + random() * 0.6
		end
		-- It loses pieces when it is hit, at most every second or so.
		local hp = st.e:Health()
		if hp < st.last_hp and now >= (st.next_piece or 0) then
			st.next_piece = now + 1.2
			explosion((attach(st, "Damage" .. random(0, 4))), st.e)
			gibs(st, { "metal_gib" .. random(1, 5) }, 500)
		end
		st.last_hp = hp
	end,
	tick = function(st, now, dt)
		local en = st.target
		if IsValid(en) and N.alive(en) then turn_to(st, dt, en, 90, 160, 3) else en = nil turn(st, dt, st.yaw, 90, 160, 3) end
		hover(st, now, 15, 20)
		pose_to(st, "rudder", clamp(-(st.yawvel or 0), -45, 45), 170 * dt)
		if not en then return end
		local firing = st.gun == "fire" and now < st.gun_until
		local src, att = muzzle(st, "Muzzle", now, firing and now >= st.next_shot)
		local tp = N.target_pos(en)
		local yaw, pitch = angles_to(st, src, tp)
		pose_to(st, "weapon_yaw", clamp(yaw, -40, 40), 120 * dt)
		pose_to(st, "weapon_pitch", clamp(-pitch, -90, 20), 120 * dt)
		if firing then
			if now < st.next_shot or abs(yaw) > 45 then return end
			st.next_shot = now + 0.1
			local dir = (tp - src):GetNormalized()
			muzzle_flash(st, "ChopperMuzzleFlash", src, att)
			shoot(st, src, jitter(dir, 5), EXACT)
			for _ = 1, 4 do shoot(st, src, dir, WIDE) end
		elseif st.gun and now >= st.gun_until then
			if st.gun == "wait" then
				st.gun, st.gun_until = "charge", now + setting("g_helicopter_chargetime", 2)
				st.e:EmitSound("NPC_AttackHelicopter.ChargeGun")
			elseif st.gun == "charge" then
				st.gun, st.gun_until, st.next_shot = "fire", now + 2 + random() * 0.4, now
				st.looping.gun:PlayEx(1, 100)
			else
				st.gun, st.gun_until = "wait", now + setting("g_helicopter_idletime", 3) + random()
				st.looping.gun:Stop()
			end
		end
	end,
	resist = function(st, dmg, amt)
		local t = dmg:GetDamageType()
		if band(t, DMG_AIRBOAT) ~= 0 or band(t, DMG_BLAST) ~= 0 and is_class(dmg:GetInflictor(), "rpg_missile") then return amt end
		return 0
	end,
	died = function(st)
		local pos = N.center_of(st.e)
		st.e:EmitSound("NPC_CombineGunship.Explode")
		for _ = 1, 3 do explosion(pos + VectorRand() * 60) end
		gibs(st, { "helicopter_brokenpiece_01", "helicopter_brokenpiece_02", "helicopter_brokenpiece_03", "helicopter_brokenpiece_04_cockpit", "helicopter_brokenpiece_05_tailfan", "helicopter_brokenpiece_06_body" }, 500)
		st.e:Remove()
		return true
	end,
})
end

do
local GUN = { ammo = "CombineCannon", tracer = "GunshipTracer", vs_player = true }
local GIBS = { "gunship_gibs_engine", "gunship_gibs_eye", "gunship_gibs_headsection", "gunship_gibs_midsection", "gunship_gibs_nosegun", "gunship_gibs_sensorarray", "gunship_gibs_tailsection", "gunship_gibs_wing" }
local HOLD = 5 -- how many shots of a burst stay on the enemy
local function cease(st, now, wait)
	st.e:EmitSound("NPC_CombineGunship.CannonStopSound")
	st.left, st.next_burst = nil, now + wait
	st.looping.gun:Stop()
end
local function crash(st, now, dt)
	local c = st.crash
	local t = now - c.t0
	local a = rad(c.yaw + 100 * t)
	local p = st.e:GetPos()
	local to = p + V(cos(a) * 320, sin(a) * 320, -60 * t) * dt
	local tr = N.trace_hull(st, p, to)
	if t < 3 and (tr.StartSolid or not tr.Hit) then
		st.yaw = norm(st.yaw + 200 * dt)
		place(st, to, 15, 20 * sin(t * 4))
		if now >= c.next_blast then
			c.next_blast = now + 0.1 + random() * 0.7
			explosion(p + VectorRand() * 18, st.e)
		end
		return
	end
	st.loopsnd:Stop()
	st.e:EmitSound("NPC_CombineGunship.Explode")
	for _ = 1, 6 do explosion(p + VectorRand() * 100) end
	gibs(st, GIBS, 600)
	st.e:Remove()
end
define("npc_combinegunship", {
	hull = 8, bounds = false, collision = 30, hp = 100, blood = -1, fovdot = -0.7, caps = 67108864,
	acts = { idle = { "ACT_GUNSHIP_PATROL" }, fly = { "ACT_GUNSHIP_PATROL" } },
	snd = { alert = "NPC_CombineGunship.SeeEnemy", pain = "NPC_CombineGunship.Pain" },
	start = function(st, now)
		loops(st, {
			whine = { "^npc/combine_gunship/engine_whine_loop1.wav", 130, 1 },
			rotor = { "^npc/combine_gunship/engine_rotor_loop1.wav", 120, 1 },
			gun = { "npc/combine_gunship/gunship_weapon_fire_loop6.wav", 140 },
		})
		st.next_burst, st.next_ping = now, now + 3
	end,
	-- `left` is set from the sound that announces a burst to its last shot.
	think = function(st, now)
		st.target = seen(st, now)
		if st.target then
			if not st.left and now >= st.next_burst then
				st.e:EmitSound("NPC_CombineGunship.CannonStartSound")
				st.next_shot = now + (st.engaged and 0.5 or 1.2)
				st.engaged = true
				st.left, st.shots = floor(setting("sk_gunship_burst_size", 15)), 0
				st.side = random(2) == 1 and 1 or -1
			end
			return
		end
		if st.left then cease(st, now, 0.5) end
		st.engaged = false
		if now >= st.next_ping then
			st.next_ping = now + 3
			st.e:EmitSound("NPC_CombineGunship.PatrolPing")
		end
	end,
	tick = function(st, now, dt)
		if st.dead then return crash(st, now, dt) end
		local en = st.target
		if not IsValid(en) or not N.alive(en) then
			turn(st, dt, wander_yaw(st, now), 60, 200, 2)
			hover(st, now, 15, 15)
			return
		end
		turn_to(st, dt, en, 115, 300, 3)
		hover(st, now, 15, 15)
		local src, att = muzzle(st, "muzzle", now, st.left and now >= st.next_shot)
		local aim = N.target_pos(en)
		local yaw, pitch = angles_to(st, src, aim)
		pose_to(st, "flex_horz", clamp(yaw, -75, 75), 140 * dt)
		pose_to(st, "flex_vert", clamp(pitch, -75, 75), 140 * dt)
		if not st.left or now < st.next_shot then return end
		if st.left <= 0 then return cease(st, now, 2.05) end
		if st.shots == 0 then st.looping.gun:PlayEx(1, 100) end
		st.shots, st.left = st.shots + 1, st.left - 1
		st.next_shot = now + 0.1
		-- The impacts come in a line from this side of the enemy, stay on it, and go on beyond.
		local lead = floor((st.shots + st.left - HOLD) * 0.6)
		local k = st.shots <= lead and st.shots - lead - 0.4 or max(0, st.shots - lead - HOLD)
		if k ~= 0 then
			local p, ep = st.e:GetPos(), en:GetPos()
			local fx, fy = ep.x - p.x, ep.y - p.y
			local l = max(1, sqrt(fx * fx + fy * fy))
			fx, fy = fx / l, fy / l
			local along, across = 82 * k, 35 * k * st.side
			aim = V(ep.x + fx * along - fy * across, ep.y + fy * along + fx * across, ep.z)
		end
		muzzle_flash(st, "GunshipMuzzleFlash", src, att)
		shoot(st, src, (aim - src):GetNormalized(), GUN)
	end,
	-- An explosion takes a fixed part of its health, whatever its strength; a small one takes nothing.
	resist = function(st, dmg, amt)
		local t = dmg:GetDamageType()
		if band(t, DMG_BLAST) ~= 0 and max(dmg:GetMaxDamage() or 0, amt) <= 50 then return 0 end
		if t ~= DMG_GENERIC and band(t, DMG_BLAST) == 0 then return 0 end
		return floor(st.e:GetMaxHealth() / max(1, setting("sk_gunship_health_increments", 5))) + 1
	end,
	died = function(st)
		local now = CurTime()
		st.e:EmitSound("NPC_CombineGunship.CannonStopSound")
		loops(st, { crash = { "npc/combine_gunship/gunship_crashing1.wav", 130, 1 } })
		st.crash = { t0 = now, yaw = random(0, 359), next_blast = now + 0.2 }
		return true
	end,
})
end

-- The dropship carries troops and has no weapon: it only flies, and dies if its map or the menu allows it.
define("npc_combinedropship", {
	bounds = { -40, -40, 0, 40, 40, 40 }, hp = 100, cls = 10, blood = -1, fovdot = 0.5,
	acts = { idle = { "ACT_DROPSHIP_FLY_IDLE_EXAGG" }, fly = { "ACT_DROPSHIP_FLY_IDLE_EXAGG" } },
	snd = { pain = "NPC_CombineDropship.Pain", die = "NPC_CombineDropship.DyingSound" },
	start = function(st)
		loops(st, { near = { "npc/combine_gunship/dropship_engine_near_loop1.wav", 130, 1 }, ground = { "npc/combine_gunship/dropship_onground_loop1.wav", 130, 0.53 } })
	end,
	think = function() end,
	tick = function(st, now, dt)
		turn(st, dt, wander_yaw(st, now), 60, 100, 2)
		hover(st, now, 15, 15)
	end,
	resist = function(st, dmg, amt)
		local kv = I.state(st.e).lkv
		return kv and (tonumber(kv.cantakedamageanddie) or 0) ~= 0 and amt or 0
	end,
})

-- The hunter keeps the schedules of npc_ai.lua. It shoots its volleys of flechettes with its legs planted, claws, and
-- charges an enemy to ram it.
do
local HUNTER, T, NPCS = DEFS.npc_hunter, AI.T, N.NPCS
local START, RUN, STOP, CRASH = "ACT_HUNTER_CHARGE_START", "ACT_HUNTER_CHARGE_RUN", "ACT_HUNTER_CHARGE_STOP", "ACT_HUNTER_CHARGE_CRASH"
HUNTER.zap = { min = 100, range = 1200, dot = 0.8 } -- hunter_flechette_min_range, hunter_flechette_max_range; it tells npc_ai.lua that a ranged attack exists

-- Whether its current animation has its legs in the ground.
local function planted(st)
	local l = st.m and st.m.seqbyact.act_hunter_idle_planted
	return l ~= nil and st.si ~= nil and st.si.entry == st.m.sequences[l[1] + 1].entry
end
HUNTER.translate = function(st, key)
	-- It takes its legs out of the ground to turn.
	if key == "idle" or key == "angry" then return planted(st) and not (st.ts and st.ts.face) and "ACT_HUNTER_IDLE_PLANTED" or key end
	if key ~= "run" and key ~= "walk" then return key end
	-- It prowls when its enemy is near.
	local m = IsValid(st.enemy) and st.mem[st.enemy]
	return m and m.pos:DistToSqr(st.e:GetPos()) < 512 * 512 and "ACT_HUNTER_WALK_ANGRY" or key
end
HUNTER.turning = function(st) return st.ts and st.ts.phase == RUN and 5 or planted(st) and not (st.ts and st.ts.face) and 0 or nil end

-- One flechette, from one barrel then from the other. True when the enemy is too far to its side to be aimed at.
local function flechette(st, en, ts)
	local e, n = st.e, ts.shots
	ts.shots, st.top = n + 1, not st.top
	local id = e:LookupAttachment(st.top and "bottom_eye" or "top_eye")
	local at = e:GetAttachment(id)
	local src, pos, to = at and at.Pos or e:EyePos(), e:GetPos(), en:GetPos()
	-- It shoots at the feet of the heroes, to move them away.
	local aim = AI.hero(en) and to or N.body_target(en, true)
	if n < 3 and pos:DistToSqr(to) > 200 * 200 then
		-- The first three miss: before the feet of an enemy that looks at it, beside one that turns its back, and across the
		-- view of the others.
		local look = Angle(0, en:GetAngles().y, 0)
		local dot = look:Forward():Dot(e:GetForward())
		if dot < -0.8 then aim = pos + (to - pos) * (0.7 + 0.1 * n)
		else aim = en:EyePos() + (dot > 0.8 and look:Right() * ts.side or look:Forward()) * (36 * (3 - n)) end
	elseif st.conds.COND_SEE_ENEMY ~= true and st.mem[en] then
		aim = aim + (st.mem[en].pos - to)
	end
	local a = (aim - src):Angle()
	local off = norm(a.y - st.yaw)
	local far = abs(off) > 60
	if far then a.y = st.yaw + (off > 0 and 60 or -60) end
	local dir = E.apply_spread(a:Forward(), 0.0349, 1) -- VECTOR_CONE_4DEGREES
	e:EmitSound("NPC_Hunter.FlechetteShoot")
	muzzle_flash(st, "HunterMuzzleFlash", src, id)
	local f = ents.Create("hunter_flechette")
	if IsValid(f) then
		f:SetPos(src)
		f:SetAngles(dir:Angle())
		f:SetOwner(e)
		f:Spawn()
		f:SetVelocity(dir * setting("hunter_flechette_speed", 2000))
	end
	return far
end
local function volley(st, ts, now)
	if ts.raise and now >= ts.raise then ts.raise = nil N.play(st, "ACT_RANGE_ATTACK2", true) end
	if now < ts.next then return nil end
	local en = st.enemy
	if IsValid(en) and ts.left > 0 then
		ts.wide = flechette(st, en, ts) and ts.wide + 1 or 0
		ts.left, ts.next = ts.left - 1, now + setting("hunter_flechette_delay", 0.1)
		if ts.left > 0 and ts.wide < 3 then return nil end
	end
	AI.hunters_wait(st, 1, 2)
	return true
end
-- Between two volleys from the same place it takes the time to growl.
T.TASK_HUNTER_PRE_RANGE_ATTACK2 = function(st)
	if not planted(st) then return true end
	N.play(st, "ACT_HUNTER_ANGRY", true)
	st.ts = { anim = true }
	return nil
end
local base_attack = T.TASK_RANGE_ATTACK2
T.TASK_RANGE_ATTACK2 = function(st, a, now)
	if st.def ~= HUNTER then return base_attack(st, a, now) end
	if not IsValid(st.enemy) then return false end
	-- The first flechette does not wait for the legs to be planted.
	local lead = N.transition(st, "ACT_RANGE_ATTACK2")
	st.ts = { anim = true, run = volley, raise = now + (lead or 0), next = now + setting("hunter_first_flechette_delay", 0.5),
		left = floor(setting("hunter_flechette_volley_size", 8)), shots = 0, wide = 0, side = random(2) == 1 and 1 or -1 }
	return nil
end

-- The charge. Its animations carry it, and it only turns a little: it goes on past an enemy that steps aside.
local function go(st, ts, phase)
	ts.phase, ts.cycle = phase, 0
	N.play(st, phase, true)
end
local function ram(st, ent)
	local e, way, ply = st.e, (ent:WorldSpaceCenter() - st.e:WorldSpaceCenter()):GetNormalized(), ent:IsPlayer()
	if ply then
		ent:ViewPunch(Angle(20, 20, -30))
		E.setint(IDX[ent], "groundentity_clear", 1)
		ent:SetLocalVelocity(V(way.x * 250, way.y * 250, 128))
		ent:ScreenFade(1, Color(128, 0, 0, 128), 1, 0.1) -- SCREENFADE.IN
	end
	local d = DamageInfo()
	d:SetAttacker(e) d:SetInflictor(e)
	d:SetDamage(ply and setting("sk_hunter_dmg_charge", 20) or 250)
	d:SetDamageType(DMG_CLUB)
	d:SetDamageForce(way * 52500) d:SetDamagePosition(ent:WorldSpaceCenter())
	ent:TakeDamageInfo(d)
	if ply then ent:SetVelocity(e:GetForward() * 400 + V(0, 0, 200)) end
end
-- What it does when it runs into something: the animation that ends the charge, or nil when it runs on.
local function impact(st, en, ent, now)
	local e = st.e
	if not IsValid(ent) then
		-- The enemy itself may be what stopped it, on a step.
		local way = en:WorldSpaceCenter() - e:WorldSpaceCenter()
		local near = way:LengthSqr() < 156 * 156
		way.z = 0
		if not near or way:GetNormalized():Dot(e:GetForward()) <= 0.8 or not e:Visible(en) then return CRASH end
		ent = en
	end
	local living = ent:IsPlayer() or ent:IsNPC() or ent:IsNextBot()
	if living and N.disp(st, ent) == 1 and now >= (st.next_ram or 0) then -- D_HT
		e:EmitSound("NPC_Hunter.ChargeHitEnemy")
		ram(st, ent)
		st.next_ram = now + 2
		return IsValid(ent) and not ent:IsPlayer() and N.alive(ent) and CRASH or STOP
	end
	if ent:GetClass() == "npc_hunter" then return STOP end
	if living then return nil end
	local ph = ent:GetMoveType() == 6 and ent:GetPhysicsObject() -- MOVETYPE_VPHYSICS
	local light = IsValid(ph) and ph:IsMoveable() and ph:GetMass() < 300
	if ent:Health() > 0 and (not ph or light and ent:Health() <= 50) then ram(st, ent) end
	if not light then return CRASH end
	-- It runs through what weighs less than half of itself, and throws it ahead.
	if IsValid(ent) then
		st.from = { IDX[ent], st.idx, e = ent }
		ph:ApplyForceCenter(e:GetForward() * ph:GetMass() * 400)
	end
	return nil
end
-- How far it has to turn to go round what stands before it, on one side or the other.
local function steer(st, pos)
	local reach, side = st.e:GetSequenceGroundSpeed(st.seq) * 0.15, 0
	local mins, filter = V(st.mins.x, st.mins.y, 36), { st.e, st.from and st.from.e }
	for s = -1, 1, 2 do
		local tr = util.TraceHull({ start = pos, endpos = pos + Angle(0, st.yaw + 45 * s, 0):Forward() * reach, mins = mins, maxs = st.maxs, filter = filter, mask = MASK_NPCSOLID })
		side = side + s * (1 - tr.Fraction)
	end
	return -deg(atan2(side * 0.5, 1))
end
local function charge(st, ts, now)
	if ts.lead then
		if now < ts.lead then return nil end
		ts.lead = nil
		go(st, ts, START)
		return nil
	end
	local e, en, a, b = st.e, st.enemy, ts.cycle, st.cycle
	ts.cycle = b
	if ts.phase == STOP or ts.phase == CRASH then
		if a ~= b then N.auto_move(st, a, b) end
		if not st.seqdone then return nil end
		st.from, st.next_charge = nil, now + 10 + random() * 2.5 + random() * 2.5
		for _, o in pairs(NPCS) do if o ~= st and o.class == "npc_hunter" then o.next_charge = max(o.next_charge or 0, now + 2 + random() * 2) end end
		return true
	end
	local C, pos, fwd = st.conds, e:GetPos(), e:GetForward()
	local way = IsValid(en) and en:GetPos() - pos
	if not way or C.COND_NEW_ENEMY == true or C.COND_LOST_ENEMY == true or C.COND_ENEMY_DEAD == true or way:GetNormalized():Dot(fwd) < 0.25 then go(st, ts, STOP) return nil end
	st.ideal_yaw = deg(atan2(way.y, way.x)) + (ts.phase == RUN and steer(st, pos) or 0)
	local d = e:GetSequenceMoveDist(st.seq) * ((b - a) % 1)
	local up = V(0, 0, st.step or 18)
	local tr = d > 0 and N.trace_hull(st, pos + up, pos + up + fwd * (d + 1))
	if tr and tr.Fraction < 1 then
		local np = E.step_move(st, pos, fwd, d * tr.Fraction)
		if np then E.npc_set_pos(st, np) end
		local ends = impact(st, en, tr.Entity, now)
		if ends == CRASH and ts.phase == START then return false end
		if ends == CRASH and not (IsValid(tr.Entity) and tr.Entity:IsNPC()) then
			e:EmitSound("NPC_Hunter.ChargeHitWorld")
			util.ScreenShake(pos, 16, 4, 1, 400)
		end
		if ends then go(st, ts, ends) return nil end
	elseif d > 0 and not N.auto_move(st, a, b) then
		go(st, ts, STOP) -- at the edge of a drop
		return nil
	end
	if ts.phase == START and st.seqdone then go(st, ts, RUN) end
	return nil
end
T.TASK_HUNTER_CHARGE = function(st, a, now)
	if not IsValid(st.enemy) then return false end
	local lead = N.transition(st, START)
	st.ts = { anim = true, run = charge, lead = now + (lead or 0) }
	return nil
end
T.TASK_HUNTER_CHARGE_DELAY = function(st, a, now) st.next_charge = now + (tonumber(a) or 0) return true end
end

-- hunter_flechette, for the hunter and for the weapons of addons that create it. It flies with the velocity it was
-- given, hurts what it hits, stays in what does not live, and explodes there.
do
local STUCK, WARNING = 2.5, 1
local function damage(e, amount, types)
	local owner, d = e:GetOwner(), DamageInfo()
	d:SetDamage(amount)
	d:SetDamageType(bor(DMG_DISSOLVE, types))
	d:SetInflictor(e)
	d:SetAttacker(IsValid(owner) and owner or e)
	return d
end
local function stick(e, s, tr, now)
	e:SetPos(tr.HitPos)
	e:SetMoveType(0)
	s.fly = nil
	e:SetSaveValue("m_takedamage", 0)
	if IsValid(tr.Entity) then
		e:AddSolidFlags(4)
		e:SetParent(tr.Entity)
	end
	s.boom = now + STUCK
	e:EmitSound("NPC_Hunter.FlechetteHitWorld")
end
local function explode(e)
	e:EmitSound("NPC_Hunter.FlechetteExplode")
	ParticleEffect("hunter_projectile_explosion_1", e:GetPos(), e:GetAngles())
	util.BlastDamageInfo(damage(e, setting("sk_hunter_flechette_explode_dmg", 12), DMG_NOFORCE), e:GetPos(), setting("sk_hunter_flechette_explode_radius", 128))
end
local function hit(e, s, tr, dir, now)
	local ent = tr.Entity
	if tr.HitSky then e:Remove() return end
	if not IsValid(ent) then return stick(e, s, tr, now) end
	local living = ent:IsPlayer() or ent:IsNPC() or ent:IsNextBot()
	local d = damage(e, setting("sk_hunter_dmg_flechette", 4), DMG_NEVERGIB)
	d:SetDamagePosition(tr.HitPos)
	d:SetDamageForce(dir * 840)
	ent:TakeDamageInfo(d)
	if not living and IsValid(ent) then return stick(e, s, tr, now) end
	if living then e:EmitSound("NPC_Hunter.FlechetteHitBody") end
	e:Remove()
end
M.MC.hunter_flechette = {
	brushphys = false,
	init = function(e, s)
		e:SetModel("models/weapons/hunter_flechette.mdl")
		e:SetSkin(1)
		e:SetMoveType(5)
		s.fly.manual = true
		e:SetMoveCollide(2)
		e:SetGravity(0.05)
		e:SetSolid(2)
		e:SetCollisionGroup(13)
		e:SetCollisionBounds(V(-1, -1, -1), V(1, 1, 1))
		ParticleEffectAttach("hunter_flechette_trail", 1, e, 0)
		s.lost = CurTime() + 15
		M.CONT[e] = true
	end,
	cont = function(e, s, now, dt)
		if s.gone then
			if now >= s.gone then e:Remove() end
			return
		end
		if s.boom then
			if now >= s.boom then
				s.gone = now + 0.1
				e:AddEffects(32) -- EF_NODRAW
				explode(e)
			elseif not s.warned and now >= s.boom - WARNING then
				s.warned = true
				e:EmitSound("NPC_Hunter.FlechettePreExplode")
			end
			return
		end
		if now >= s.lost then e:Remove() return end
		if not s.fly then return end -- an addon gave it a physics object
		local v = s.fly.vel
		if v:LengthSqr() < 1 then return end
		v = v - V(0, 0, e:GetGravity() * setting("sv_gravity", 600) * dt)
		local from, owner = e:GetPos(), e:GetOwner()
		local to = from + v * dt
		-- Its own small box against the whole box of what it meets, not against its limbs.
		local tr = util.TraceHull({ start = from, endpos = to, mins = V(-1, -1, -1), maxs = V(1, 1, 1), mask = 33570819, filter = { e, owner }, collisiongroup = 13 }) -- MASK_SOLID without the grates
		if tr.Hit then return hit(e, s, tr, v:GetNormalized(), now) end
		e:SetPos(to)
		s.fly.vel = v
		if s.passed then return end
		-- It whistles once, when it goes past a player.
		for _, p in ipairs(player.GetAll()) do
			local pp = p:EyePos()
			if v:Dot(pp - from) > 0 and v:Dot(pp - to) <= 0 and pp:DistToSqr(to) < 300 * 300 then
				s.passed = true
				e:EmitSound("NPC_Hunter.FlechetteNearMiss")
				break
			end
		end
	end,
}
end
