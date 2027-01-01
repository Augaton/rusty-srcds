-- What the attacks of NPCs do besides their damage, and the attacks that only one class has: the headcrabs that leave a
-- dead zombie, those that a poison zombie throws, and the grenade and the sprint of a zombine.
-- Everything comes from the public code of Valve and was checked against the stock server.
do
local I, N, AI = __lemni_int, __lemni_npc, __lemni_npc_ai
local E, IDX, NPCS, DEFS = I.E, I.IDX, N.NPCS, N.DEFS
local V, A, band, random, min, max = Vector, Angle, bit.band, math.random, math.min, math.max
local function Rand(a, b) return a + random() * (b - a) end
local DMG_BULLET, DMG_BURN, DMG_BLAST, DMG_CLUB, DMG_REMOVENORAGDOLL, DMG_SNIPER = 2, 8, 64, 128, 4194304, 1073741824
local MASK_NPCSOLID = 33701899

-- What a blow does to a player: how it turns its view, and how hard it pushes it ahead, to the right and upwards. `off`: it
-- also takes it off the ground. `away`: it pushes from the attacker to the player, wherever the attacker looks.
local function any() return random(-5, 5) end
local CLAW = {
	LEFT = { p = -15, y = 20, r = -10, ahead = 200, side = -100, off = true }, RIGHT = { p = -15, y = -20, r = -10, ahead = 200, side = 100, off = true },
	BOTH = { p = 45, y = any, r = any, ahead = 200, off = true },
}
local FAST = {
	LEFT = { p = -3, y = 5, r = -3, side = 50, off = true }, RIGHT = { p = -3, y = -5, r = -3, side = -50, off = true },
	LEAP = { p = 15, y = any, r = any, ahead = 500, off = true },
}
local ANTLION = { HIT1 = { p = 20, r = -12, ahead = 250, away = true }, HIT2 = { p = 20, ahead = 350, away = true }, POUNCE = { p = 4, ahead = 250, away = true } }
local SHOVES = {
	npc_zombie = CLAW, npc_zombie_torso = CLAW, npc_poisonzombie = CLAW, npc_zombine = CLAW, npc_fastzombie = FAST, npc_fastzombie_torso = FAST,
	npc_antlion = ANTLION, npc_antlion_worker = ANTLION,
	npc_hunter = { LEFT = { p = 25, y = 30, r = -20, ahead = 600, side = -100, off = true, red = 1 }, RIGHT = { p = 25, y = -30, r = 20, ahead = 600, side = 100, off = true, red = 1 } },
	npc_antlionguard = { ANY = { p = 20, r = -20, ahead = 400, up = 150, red = 1 } },
	npc_combine_s = { ANY = { p = -12, y = -7, ahead = 100, up = 50 } },
	npc_metropolice = { ANY = { p = -16, y = function() return Rand(-48, -24) end, r = 2, ahead = 500, away = true, red = 0.5 } },
}
local function turn(v) return type(v) == "function" and v() or v or 0 end
function E.shove(st, ply, hand)
	local list = SHOVES[st.class]
	local s = list and (list[hand] or list.ANY)
	if not s or ply:HasGodMode() then return end
	ply:ViewPunch(A(turn(s.p), turn(s.y), turn(s.r)))
	local fwd, on = st.e:GetForward(), ply:IsOnGround()
	if s.away then
		fwd = (ply:GetPos() - st.e:GetPos()):GetNormalized()
		if not on then fwd.z = 0 end
	end
	if s.off and on then E.setint(IDX[ply], "groundentity_clear", 1) end
	ply:SetVelocity(fwd * (s.ahead or 0) + st.e:GetRight() * (s.side or 0) + V(0, 0, s.up or 0))
	if s.red then
		ply:ScreenFade(1, Color(128, 0, 0, 128), s.red, 0.1) -- SCREENFADE.IN
		if s.red == 1 then util.ScreenShake(ply:GetPos(), 100, 1.5, 1, 2) end
	end
end

-- The headcrabs of zombies.
local CRAB = { npc_zombie = "npc_headcrab", npc_zombie_torso = "npc_headcrab", npc_zombine = "npc_headcrab", npc_fastzombie = "npc_headcrab_fast", npc_fastzombie_torso = "npc_headcrab_fast", npc_poisonzombie = "npc_headcrab_poison" }
local TORSO = { npc_zombie_torso = true, npc_fastzombie_torso = true }
local function new_crab(st, pos, yaw, flags)
	local c = ents.Create(CRAB[st.class])
	if not IsValid(c) then return end
	c:SetKeyValue("spawnflags", tostring(flags))
	c:SetOwner(st.e)
	c:SetPos(pos)
	c:SetAngles(A(0, yaw, 0))
	c:Spawn()
	c:Activate()
	local cs = NPCS[IDX[c]]
	if not cs then return end
	-- It comes out of the body of the zombie, which must not stop it.
	cs.from = { cs.idx, st.idx, e = st.e }
	cs.onground, cs.vel, cs.vz = false, V(0, 0, 0), nil
	return c, cs
end
local function fits(st, c)
	local pos = c:GetPos()
	return not util.TraceHull({ start = pos, endpos = pos - V(0, 0, 1), mins = V(-13.2, -13.2, 0), maxs = V(13.2, 13.2, 26.4), filter = { c, st.e }, mask = MASK_NPCSOLID }).Hit
end
-- Puts a crab where the head of the zombie holds it: its first bone on the attachment of the zombie.
local function on_head(st, c)
	local id = st.e:LookupAttachment("headcrab")
	local at = id > 0 and st.e:GetAttachment(id)
	if not at then return end
	local bone, turned = c:GetBonePosition(0)
	local p, a = WorldToLocal(c:GetPos(), c:GetAngles(), bone, turned)
	p, a = LocalToWorld(p, a, at.Pos, at.Ang)
	c:SetPos(p)
	c:SetAngles(A(0, a.y, 0))
	return a.y
end
-- A part of a zombie that falls limp, drawn by the clients alone.
local function limp(st, model, pos)
	local g = ents.Create("raggib")
	if not IsValid(g) then return end
	g:SetModel(model)
	g:SetOwner(st.e)
	g:SetPos(pos)
	g:SetAngles(st.e:GetAngles())
	g:Spawn()
	return g
end
local function let_fall(g, force)
	if not g then return end
	g.__lemni_ragforce = force
	__lemni_ehidden.BecomeRagdollOnClient(g)
end
-- A bullet that did not hit the head lets the crab live. One that did, or a blast, kills it too. Without room around it, it
-- stays on the head, and this returns true.
local function release_crab(st, dmg)
	local t = dmg:GetDamageType()
	if band(t, DMG_REMOVENORAGDOLL) ~= 0 then return end
	local bullet, sniper = band(t, DMG_BULLET) ~= 0, band(t, DMG_SNIPER) ~= 0
	local alive = bullet and not sniper and not st.wound_head
	if not alive and not sniper and band(t, DMG_BLAST) == 0 and not (bullet and (st.wound_part or 0) > 0.25) then return end
	local e = st.e
	local spot = e:EyePos() - V(0, 0, TORSO[st.class] and 0 or 16)
	if not alive then
		local g = limp(st, DEFS[CRAB[st.class]].model, spot)
		if not g then return end
		on_head(st, g)
		if not fits(st, g) then g:Remove() return true end
		e:SetBodygroup(1, 0)
		let_fall(g, dmg:GetDamageForce() * 0.25)
		return
	end
	-- It falls, and keeps the flags of the zombie that say how it thinks, sounds and fades.
	local c, cs = new_crab(st, spot, st.yaw, 4 + band(e:GetSpawnFlags(), 2 + 256 + 512 + 1024))
	if not c then return end
	local yaw = on_head(st, c)
	if yaw then cs.yaw, cs.ideal_yaw = yaw, yaw end
	if not fits(st, c) then c:Remove() return true end
	e:SetBodygroup(1, 0)
	if st.squad then c:SetSquad(st.squad) end
	c:SetColor(e:GetColor())
	cs.next_attack = CurTime() + 1
	if IsValid(st.enemy) then N.set_enemy(cs, st.enemy, CurTime()) end
	if e:IsOnFire() then c:Ignite(30) end
end

-- The three headcrabs on the back of a poison zombie. Bodygroups 2 to 4 show them, and 5 the one it holds to throw it.
local HELD = 5
local function nest(st) st.nest = { [2] = true, [3] = true, [4] = true, n = 3 } end
function E.nest_left(st) return st.nest ~= nil and st.nest.n > 0 end
local function empty_nest(st, dmg)
	local e, blast, by = st.e, dmg:GetDamageType() == DMG_BLAST, dmg:GetAttacker()
	e:SetBodygroup(HELD, 0)
	for g = 2, 4 do
		local id = st.nest[g] and e:LookupAttachment("headcrab" .. g) or 0
		local at = id > 0 and e:GetAttachment(id)
		if at then
			local c, cs = new_crab(st, at.Pos, Rand(0, 360), 4)
			if c and not fits(st, c) then c:Remove()
			elseif c then
				cs.vel = V(Rand(-1, 1), Rand(-1, 1), Rand(0.5, 1)) * random(20, 50) * (blast and dmg:GetDamage() > 10 and dmg:GetDamage() * 0.1 or 2)
				if e:IsOnFire() then c:Ignite(100) end
				if IsValid(by) and by ~= e then N.set_enemy(cs, by, CurTime()) end
				-- It hides for a few seconds before it fights.
				cs.panic = CurTime() + Rand(2, 8)
				e:SetBodygroup(g, 0)
			end
		end
	end
	st.nest.n = 0
end
-- RangeAttack1Conditions and RangeAttack2Conditions of a poison zombie: a crab that leaps off its back, or one that it throws.
function AI.nest_conditions(st, C, now, dist, dot)
	if now < (st.next_crab or 0) then return end
	if dot < 0.6 then C.COND_NOT_FACING_ATTACK = true end
	if dist > 800 then C.COND_TOO_FAR_TO_ATTACK = true return end
	if dist < 12 then C.COND_TOO_CLOSE_TO_ATTACK = true return end
	if dot < 0.6 then return end
	C.COND_CAN_RANGE_ATTACK1, C.COND_CAN_RANGE_ATTACK2 = dist <= 256, dist >= 250
	C.COND_TOO_CLOSE_TO_ATTACK, C.COND_TOO_FAR_TO_ATTACK = false, false
end
AI.CLASS.npc_poisonzombie.before = function(st, now)
	if st.conds.COND_NEW_ENEMY == true then st.next_crab = now + random(1, 2) end
end
local function throw_crab(st)
	local e, now = st.e, CurTime()
	e:SetBodygroup(HELD, 0)
	st.next_crab = now + random(4, 10)
	local c, cs = new_crab(st, e:EyePos(), st.yaw, 4 + band(e:GetSpawnFlags(), 512))
	if not c then return end
	if e:IsOnFire() then c:Ignite(100) end
	if not IsValid(st.enemy) then return end
	N.set_enemy(cs, st.enemy, now)
	N.play(cs, "leap", true)
	local a = { kind = "leap", target = st.enemy, md = cs.def.leap, at = st.enemy:EyePos(), t0 = now, launched = true, thrown = true, done = now + 4 }
	cs.attack = a
	E.crab_jump(cs, a)
end

-- The grenade of a zombine. All of them together pull one every ten seconds at most.
local next_pull = 0
local function holds(st)
	if st.frag and not IsValid(st.frag) then st.frag = nil end
	return st.frag ~= nil
end
local function sprints(st) return CurTime() < (st.sprint_until or 0) end
local function stop_sprint(st)
	st.sprint_until = CurTime()
	st.sprint_rest = st.sprint_until + Rand(2.5, 5)
	st.run = false
end
local function sprint(st, mad)
	if sprints(st) then return end
	AI.occupy_range(st, AI.SLOT.ZOMBINE_SPRINT1, AI.SLOT.ZOMBINE_SPRINT2)
	-- With a grenade in its hand, it runs until it blows up.
	st.sprint_until = CurTime() + ((mad or holds(st)) and 9999 or Rand(3.5, 5.5))
	st.sprint_rest = st.sprint_until + Rand(2.5, 5)
	st.run = true
	st.e:EmitSound("Zombine.Charge")
end
local function pull_pin(st)
	local e = st.e
	local id = e:LookupAttachment("grenade_attachment")
	local at = id > 0 and e:GetAttachment(id)
	if not at then return end
	local g = I.throw_grenade(e, at.Pos, V(0, 0, 0), V(0, 0, 0), 3.5)
	if not g then return end
	g:PhysicsDestroy()
	g:SetMoveType(0)
	g:SetSolid(0)
	g:SetCollisionGroup(1)
	g:SetAngles(at.Ang)
	g:SetParent(e, id)
	g:SetSaveValue("m_flDamage", 200)
	st.frag, st.has_pulled, st.actkey = g, true, nil
	e:EmitSound("Zombine.ReadyGrenade")
	-- The friends of the player take care of it first.
	for _, o in pairs(NPCS) do
		if not o.dead and IsValid(o.e) and (o.cls == 2 or o.cls == 3 and N.visible_from(o, N.eye_of(o), e)) then
			local d, pri = N.disp(o, e)
			o.e:AddEntityRelationship(e, d, (pri or 0) + 1)
		end
	end
end
local function drop_grenade(st, force)
	if not holds(st) then return end
	local g, e = st.frag, st.e
	st.frag, st.actkey = nil, nil
	local id = e:LookupAttachment("grenade_attachment")
	local at = id > 0 and e:GetAttachment(id)
	g:SetParent(NULL)
	if at then g:SetPos(at.Pos) g:SetAngles(at.Ang) end
	g:PhysicsInit(6)
	g:SetMoveType(6)
	g:SetCollisionGroup(11)
	local ph = g:GetPhysicsObject()
	if IsValid(ph) then
		ph:Wake()
		if force then ph:ApplyForceCenter(force * 0.2) end
	end
end
-- Only a player shoots or knocks the grenade out of its left hand.
function E.zombine_hit(st, dmg, group)
	local by = dmg:GetAttacker()
	if group ~= 4 or band(dmg:GetDamageType(), DMG_BULLET + DMG_CLUB) == 0 or IsValid(by) and by:IsNPC() or not holds(st) then return end
	drop_grenade(st, dmg:GetDamageForce())
	stop_sprint(st)
end
DEFS.npc_zombine.translate = function(st, key)
	local frag = holds(st)
	local act = key == "melee" and (frag or CurTime() < (st.fast_until or 0)) and "ACT_ZOMBINE_ATTACK_FAST"
		or frag and (key == "run" and "ACT_ZOMBINE_GRENADE_RUN" or key == "walk" and "ACT_ZOMBINE_GRENADE_WALK" or (key == "idle" or key == "angry") and "ACT_ZOMBINE_GRENADE_IDLE")
	return act and N.has_act(st, act) and act or key
end
local ZOMBINE = AI.CLASS.npc_zombine
-- Whether a player who sees it and its enemy are near enough for the grenade.
local function wants_grenade(st, en, now)
	if st.has_pulled or now < next_pull or now < (st.next_pull or 0) or now < (st.fast_until or 0) or sprints(st) or st.e:IsOnFire() or st.conds.COND_HAVE_ENEMY_LOS ~= true then return false end
	local pos = st.e:GetPos()
	local away, ply = en:GetPos():Distance(pos), N.nearest_player(pos, 256)
	if away > 256 or not ply or not ply:VisibleVec(st.e:WorldSpaceCenter()) then return false end
	st.next_pull = now + 0.5
	return 1 - away / 256 >= random()
end
local function may_sprint(st, en)
	local e = st.e
	if sprints(st) or e:IsOnFire() or en:WorldSpaceCenter():Distance(e:WorldSpaceCenter()) > 1024 then return false end
	-- Below half of its health, it always runs.
	if e:Health() <= e:GetMaxHealth() * 0.5 then return true end
	if CurTime() < (st.sprint_rest or 0) or AI.range_occupied(st, AI.SLOT.ZOMBINE_SPRINT1, AI.SLOT.ZOMBINE_SPRINT2) then return false end
	local chance, ply = 10, N.nearest_player(e:GetPos(), 1e9)
	if ply and not AI.looks_at(ply, e) then chance = chance * 2 end
	return random(0, 100) <= (holds(st) and chance * 4 or chance)
end
ZOMBINE.before = function(st, now)
	local e, C, en = st.e, st.conds, st.enemy
	if holds(st) then
		I.add_hint(8, e:GetPos() + (st.vel or V(0, 0, 0)) * 0.5, 256, 0.15, e, 9) -- SOUND_DANGER, SOUNDENT_CHANNEL_ZOMBINE_GRENADE
		-- Near enough to strike it walks, which leaves time to run away from it.
		if C.COND_CAN_MELEE_ATTACK1 == true and sprints(st) then stop_sprint(st) end
	end
	if not IsValid(en) then return end
	if wants_grenade(st, en, now) then C.COND_ZOMBINE_GRENADE, next_pull = true, now + 10 end
	if not st.moving then return end
	if e:IsOnFire() and sprints(st) then stop_sprint(st) end
	if may_sprint(st, en) then sprint(st, e:Health() <= e:GetMaxHealth() * 0.5) end
	st.run = sprints(st)
end
local base_select, base_translate = ZOMBINE.select, ZOMBINE.translate
ZOMBINE.select = function(st)
	if st.conds.COND_ZOMBINE_GRENADE then
		st.conds.COND_ZOMBINE_GRENADE = nil
		return "SCHED_ZOMBINE_PULL_GRENADE"
	end
	return base_select(st)
end
ZOMBINE.translate = function(st, name)
	-- One that arrives at a run strikes faster.
	if st.conds.COND_CAN_MELEE_ATTACK1 == true and sprints(st) then st.fast_until = CurTime() + 1 end
	return base_translate(st, name)
end
function E.zombine_input(st, input)
	if input == "startsprint" then sprint(st) return true end
	if input == "pullgrenade" then st.conds.COND_ZOMBINE_GRENADE, next_pull = true, CurTime() + 5 return true end
end

-- What the animations of a class do when they reach one of their events.
E.EVENTS = {
	npc_combine_s = E.soldier_event,
	npc_zombine = function(st, ev) if ev.name == "AE_ZOMBINE_PULLPIN" then pull_pin(st) end end,
	npc_poisonzombie = function(st, ev)
		local n, e = ev.name, st.e
		if n == "AE_ZOMBIE_POISON_THROW_WARN_SOUND" then e:EmitSound("NPC_PoisonZombie.ThrowWarn")
		elseif n == "AE_ZOMBIE_POISON_THROW_SOUND" then e:EmitSound("NPC_PoisonZombie.Throw")
		elseif n == "AE_ZOMBIE_POISON_PICKUP_CRAB" and E.nest_left(st) then
			local g = random(2, 4)
			while not st.nest[g] do g = random(2, 4) end
			st.nest[g], st.nest.n = nil, st.nest.n - 1
			e:SetBodygroup(g, 0)
			e:SetBodygroup(HELD, 1)
		elseif n == "AE_ZOMBIE_POISON_THROW_CRAB" then throw_crab(st) end
	end,
}

-- A blast that takes half of its health cuts a zombie: a slow one that still has its crab becomes a torso, alive or not, and any
-- other that dies of it falls in two halves, one time out of three.
local HALVES = {
	npc_zombie = { legs = "models/zombie/classic_legs.mdl", torso = "models/zombie/classic_torso.mdl" },
	npc_fastzombie = { legs = "models/gibs/fast_zombie_legs.mdl", torso = "models/gibs/fast_zombie_torso.mdl" },
}
local function severed(st, dmg)
	local t = dmg:GetDamageType()
	return band(t, DMG_BLAST) ~= 0 and band(t, DMG_REMOVENORAGDOLL) == 0 and (st.wound_part or 0) >= 0.5
end
-- It goes on without its legs: the same entity, which is now a torso with half of its health.
local function lose_legs(st, dmg)
	local e, def, head = st.e, DEFS.npc_zombie_torso, st.e:GetBodygroup(1)
	let_fall(limp(st, HALVES.npc_zombie.legs, e:GetPos()), dmg:GetDamageForce() * 0.5)
	N.stop_move(st)
	st.class, st.def, st.melee, st.eye = "npc_zombie_torso", def, def.melee, def.eye
	if st.cur and st.cur.task_running then AI.end_task(st) end
	st.attack, st.cur = nil, nil
	if e:IsOnFire() then e:Extinguish() end
	e:SetModel(def.model)
	e:SetBodygroup(1, head)
	e:SetPos(e:GetPos() + V(0, 0, 40))
	st.onground = false
	if not st.dead then
		N.apply_hull(st, e)
		E.model_eye(st)
		E.setnum(st.idx, "prop:m_vecViewOffset[2]", st.eye)
		local half = max(1, math.floor(e:GetMaxHealth() / 2))
		e:SetMaxHealth(half)
		e:SetHealth(half)
	end
	if random(0, 1) == 0 then e:Ignite(Rand(5, 10)) end
end
DEFS.npc_zombie.hurt = function(st, dmg) if severed(st, dmg) then lose_legs(st, dmg) end end

__lemni_mapapi.MC.raggib = {}
for c in pairs(CRAB) do
	local halves = HALVES[c]
	DEFS[c].died = function(st, dmg)
		local stays = release_crab(st, dmg)
		if st.nest then empty_nest(st, dmg) end
		drop_grenade(st)
		if not halves or not severed(st, dmg) then return end
		if stays and c == "npc_zombie" then lose_legs(st, dmg) return end
		if random(3) > 1 then return end
		local e, force = st.e, dmg:GetDamageForce()
		let_fall(limp(st, halves.legs, e:GetPos()), force * 0.5)
		let_fall(limp(st, halves.torso, e:GetPos() + V(0, 0, 64)), force)
		e:Remove()
		return true
	end
end
DEFS.npc_poisonzombie.spawned = nest
end
