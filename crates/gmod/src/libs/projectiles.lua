-- The projectiles of the engine that an addon spawns by hand with ents.Create: the bases of NPCs throw their own grenades,
-- bolts and energy balls this way. Speeds, damage and attackers were measured on the stock server.
-- The weapons of the game move theirs (hl2weapons.lua) and mark them with `weapon_moves`.
do
local I, M = __lemni_int, __lemni_mapapi
local MC, CONT, state = M.MC, M.CONT, I.state
local V = Vector
local FLY, FLYGRAVITY, BBOX, WEAPON_GROUP, PROJECTILE_GROUP = 4, 5, 2, 11, 22

local function setting(name, def) local cv = GetConVar(name) return cv and cv:GetFloat() or def end
local function by_owner(e, what, plr, npc)
	local o = e:GetOwner()
	if IsValid(o) and o:IsPlayer() then return setting("sk_plr_dmg_" .. what, plr) end
	return setting("sk_npc_dmg_" .. what, npc)
end
local function prepare(e, model, size)
	if (e:GetModel() or "") == "" then e:SetModel(model) end
	e:SetCollisionBounds(V(-size, -size, -size), V(size, size, size))
end
-- `hit` replaces the touch of a scripted entity (flight.lua).
local function fly(e, s, gravity, hit)
	e:SetMoveType(FLYGRAVITY)
	e:SetSolid(BBOX)
	e:SetGravity(gravity)
	s.fly.hit = hit
end
local function thrower(e)
	local t = e:GetInternalVariable("m_hThrower")
	return IsValid(t) and t or nil
end
-- Damage and radius are those of the entity, which an addon may set, unless the class has its own.
local function explode(e, damage, radius)
	local s, o = state(e), e:GetOwner()
	local attacker = s.itself and (thrower(e) or e) or IsValid(o) and o or e
	damage = damage or e:GetInternalVariable("m_flDamage")
	radius = radius or tonumber(s.radius) or s.radius and setting(s.radius, 250) or e:GetInternalVariable("m_DmgRadius")
	local pos = e:GetPos()
	e:SetSaveValue("m_takedamage", 0)
	-- The blast of a rocket is an entity of its own, which is said to attack when the rocket has no owner.
	local blast = s.lights_up and (attacker == e or s.by_blast) and ents.Create("env_explosion") or nil
	if IsValid(blast) then
		blast:SetPos(pos)
		e:SetSolid(0) -- or it shelters from its own blast what is in front of it
		if attacker == e then attacker = blast end
	end
	I.explode(pos, attacker, s.by_blast and IsValid(blast) and blast or e, tonumber(damage) or 0, tonumber(radius) or 0)
	if IsValid(blast) then blast:Remove() end
	e:Remove()
end
-- Only the damage of the types in `only` counts, and never that of the types in `never`: it pushes the projectile.
local function hurt(only, never)
	return function(e, s, d)
		if s.weapon_moves or e:GetInternalVariable("m_takedamage") ~= 2 then return end
		local kind = d:GetDamageType()
		if only and bit.band(kind, only) == 0 or never and bit.band(kind, never) ~= 0 then
			local ph = e:GetPhysicsObject()
			if IsValid(ph) then ph:ApplyForceOffset(d:GetDamageForce(), d:GetDamagePosition()) end
			return true
		end
		if d:GetDamage() <= 0 then return true end
		e:SetHealth(e:Health() - math.floor(d:GetDamage()))
		if e:Health() <= 0 then explode(e) end
		return true
	end
end

MC.grenade_ar2 = { brushphys = false, damage = hurt(), init = function(e, s)
	if s.weapon_moves then return end
	prepare(e, "models/weapons/ar2_grenade.mdl", 3)
	s.radius = "sk_smg1_grenade_radius"
	fly(e, s, 400 / 600, function(_, tr) if tr.HitSky then e:Remove() else explode(e) end end)
	e:SetCollisionGroup(PROJECTILE_GROUP)
	e:SetHealth(1)
	e:SetSaveValue("m_takedamage", 2)
	e:SetSaveValue("m_flDamage", by_owner(e, "smg1_grenade", 100, 50))
	CONT[e] = true
end, cont = function(e, s, now) I.grenade_flies(s, e, s.fly.vel, now) end }

-- It only goes off after its input SetTimer, or when a blast or a fire reaches it. Its attacker is itself, whoever owns it.
MC.npc_grenade_frag = { brushphys = false, damage = hurt(64 + 8), -- DMG_BLAST, DMG_BURN
	init = function(e, s)
		if s.weapon_moves then return end
		prepare(e, "models/weapons/w_npcnade.mdl", 4)
		e:PhysicsInit(6)
		e:SetCollisionBounds(V(-4, -4, -4), V(4, 4, 4))
		e:SetCollisionGroup(WEAPON_GROUP)
		e:SetHealth(1)
		e:SetSaveValue("m_flDamage", by_owner(e, "fraggrenade", 125, 75))
		e:SetSaveValue("m_takedamage", 2)
		s.radius, s.itself = "sk_fraggrenade_radius", true
		local ph = e:GetPhysicsObject()
		if IsValid(ph) then ph:Wake() end
		e:SetSolid(BBOX)
		I.grenade_glow(e)
		e:EmitSound("Grenade.Blip")
		CONT[e] = true
	end,
	input = { settimer = function(e, s, p) s.boom, s.blip_at = CurTime() + (tonumber(p) or 0), CurTime() + 1 end },
	cont = function(e, s, now)
		I.grenade_bounces(s, e)
		if not IsValid(e) or not s.boom then return end
		I.grenade_lies(s, e, s.boom, now)
		if now >= s.boom then
			s.boom = nil
			I.grenade_heard(e:GetPos())
			explode(e)
		end
	end,
}

-- The grenade that `thrower` throws: its blast is the thrower's, and neither shots nor other blasts set it off.
function I.throw_grenade(thrower, pos, vel, spin, fuse)
	local g = ents.Create("npc_grenade_frag")
	if not IsValid(g) then return end
	g:SetPos(pos)
	g:SetOwner(thrower)
	g:Spawn()
	local s = state(g)
	s.itself, s.boom, s.blip_at = nil, CurTime() + fuse, CurTime() + 1
	g:SetSaveValue("m_takedamage", 1)
	g:SetSaveValue("m_hThrower", thrower)
	local ph = g:GetPhysicsObject()
	if IsValid(ph) then ph:SetVelocity(vel) ph:AddAngleVelocity(spin) end
	return g
end
-- The addon that shot it decides of its damage: 0 by default.
MC.crossbow_bolt = { brushphys = false,
	init = function(e, s)
		if s.weapon_moves then return end
		prepare(e, "models/crossbow_bolt.mdl", 1)
		fly(e, s, 0.05, function(_, tr, vel)
			local ent, dir = tr.Entity, vel:GetNormalized()
			if IsValid(ent) then
				local d, o = DamageInfo(), e:GetOwner()
				d:SetDamage(tonumber((e:GetInternalVariable("m_iDamage"))) or 0)
				d:SetDamageType(4098) -- DMG_BULLET, DMG_NEVERGIB
				d:SetInflictor(e)
				d:SetAttacker(IsValid(o) and o or e)
				d:SetDamagePosition(tr.HitPos)
				d:SetDamageForce(dir * 300)
				ent:TakeDamageInfo(d)
				if IsValid(e) then e:EmitSound("Weapon_Crossbow.BoltHitBody") e:Remove() end
				return
			end
			if tr.HitSky then e:Remove() return end
			e:EmitSound("Weapon_Crossbow.BoltHitWorld")
			e:SetMoveType(0)
			e:AddEffects(32) -- EF_NODRAW: the effect draws the bolt in the wall
			local ed = EffectData()
			ed:SetOrigin(tr.HitPos)
			ed:SetNormal(dir)
			util.Effect("BoltImpact", ed, true)
			s.gone = CurTime() + 2
			CONT[e] = true
		end)
		e:SetMoveCollide(2)
	end,
	cont = function(e, s, now) if s.gone and now >= s.gone then e:Remove() end end,
}

-- Where a rocket goes: after the laser of its owner, the point of it that is 256 units ahead, or its end when that is far from the rocket.
local function laser_target(e)
	local pos, owner, best, bd = e:GetPos(), e:GetOwner(), nil, math.huge
	for _, dot in ipairs(ents.FindByClass("env_laserdot")) do
		if dot:GetInternalVariable("m_bIsOn") and dot:GetOwner() == owner then
			local at = dot:GetPos()
			local d = at:Distance(pos)
			if d < bd then best, bd = at, d end
		end
	end
	if not best or not IsValid(owner) then return best end
	local from = owner:WorldSpaceCenter()
	local along = best - from
	local length = along:Length()
	along:Normalize()
	if pos:Distance(from) >= length and bd > 512 then return best end
	return from + along * (math.min(math.max((pos - from):Dot(along), 0), length) + 256)
end
-- It falls for 0.3 seconds, then lights up. The addon that shot it decides of its damage: 0 by default. Bullets do nothing to it.
MC.rpg_missile = { brushphys = false,
	init = function(e, s)
		if s.weapon_moves then return end
		prepare(e, "models/weapons/w_missile_launch.mdl", 4)
		fly(e, s, 1, function(_, tr) e:StopSound("Missile.Ignite") if tr.HitSky then e:Remove() else s.bursts(e) end end)
		e:SetHealth(100)
		e:SetSaveValue("m_takedamage", 2)
		s.bursts, s.radius, s.lights_up, s.lights_at = explode, 200, true, CurTime() + 0.3
		CONT[e] = true
	end,
	damage = function(e, s, d)
		if s.weapon_moves then return end
		if bit.band(d:GetDamageType(), 0x82000000) == 0 then return true end -- DMG_AIRBOAT, DMG_MISSILEDEFENSE
		e:SetHealth(e:Health() - math.floor(d:GetDamage()))
		if e:Health() <= 80 and not s.falls then
			s.falls, s.turns_at = CurTime() + 1.5, 0
			local ed = EffectData()
			ed:SetOrigin(e:GetPos())
			util.Effect("RPGShotDown", ed, true)
		end
		return true
	end,
	cont = function(e, s, now)
		local r = s.fly
		if s.falls then
			if now > s.falls then s.bursts(e) return end
			if now < s.turns_at then return end
			s.turns_at = now + 0.05
			e:SetAngles(e:GetAngles() + Angle(math.Rand(-1, 8), math.Rand(-20, 20), 0))
			r.vel = e:GetForward() * 1000
		elseif s.lights_at then
			if now < s.lights_at - 0.001 then return end
			s.lights_at, r.line = nil, true
			e:SetMoveType(FLY)
			e:SetModel("models/weapons/w_missile.mdl")
			e:SetCollisionBounds(V(0, 0, 0), V(0, 0, 0))
			e:EmitSound("Missile.Ignite")
			I.missile_smoke(e)
			r.vel = e:GetForward() * 1500
		else
			local at = not s.straight and laser_target(e)
			if not at then return end
			local speed = r.vel:Length()
			if speed == 0 then s.bursts(e) return end
			local dir = r.vel * (0.875 / speed) + (at - e:GetPos()):GetNormalized() * 0.125
			dir:Normalize()
			e:SetAngles(dir:Angle())
			r.vel = dir * speed
		end
	end,
}
-- The same rocket, but no laser steers it, and no addon decides of its damage.
MC.apc_missile = { brushphys = false, damage = MC.rpg_missile.damage, cont = MC.rpg_missile.cont, init = function(e, s)
	MC.rpg_missile.init(e, s)
	s.straight, s.by_blast = true, true
	s.bursts = function() explode(e, setting("sk_apc_missile_damage", 50), 100) end
end }

local function grenade(e, s, health, damage, radius)
	e:SetCollisionGroup(13)
	e:SetHealth(health)
	e:SetSaveValue("m_takedamage", 2)
	e:SetSaveValue("m_flDamage", damage)
	e:SetSaveValue("m_DmgRadius", radius)
	s.itself = true
end
-- It tumbles, and goes off at the first contact or shot.
MC.npc_contactgrenade = { brushphys = false, damage = hurt(), init = function(e, s)
	prepare(e, "models/weapons/w_grenade.mdl", 0)
	fly(e, s, 400 / 600, function(_, tr) if tr.HitSky then e:Remove() else explode(e) end end)
	e:SetMoveCollide(1)
	e:SetAngles(Angle(90, e:GetAngles().y, 0))
	e:SetLocalAngularVelocity(Angle(math.Rand(-500, -100), 0, 0))
	grenade(e, s, 0, 150, 100)
end }

-- The bomb of a helicopter goes off at once against a player, an NPC or what moves with physics, five seconds after its first
-- contact with anything else, and at any damage but a blast, which pushes it.
local HUM = "npc/attack_helicopter/aheli_mine_seek_loop1.wav"
local function bomb_starts(e, s, delay)
	if not s.boom then
		e:EmitSound(HUM)
		e:CallOnRemove("lemni_hum", function() e:StopSound(HUM) end)
	end
	s.boom, s.blinks = CurTime() + delay, 0
end
MC.grenade_helicopter = { brushphys = false, damage = hurt(nil, 64), -- DMG_BLAST
	init = function(e, s)
		prepare(e, "models/combine_helicopter/helicopter_bomb01.mdl", 16)
		e:PhysicsInit(6)
		grenade(e, s, 0, setting("sk_helicopter_grenadedamage", 30), 100)
		local ph = e:GetPhysicsObject()
		if IsValid(ph) then ph:Wake() end
		-- It explodes in the next tick: an entity may not go while the physics engine reports what it hit.
		e:AddCallback("PhysicsCollide", function(_, data)
			local o = data.HitEntity
			if IsValid(o) and (o:IsPlayer() or o:IsNPC() or o:GetMoveType() == 6) then s.struck = true
			elseif not s.boom then s.lands = true end
		end)
		CONT[e] = true
	end,
	input = { explodein = function(e, s, p) bomb_starts(e, s, tonumber(p) or 0) end },
	cont = function(e, s, now)
		if s.lands and not s.boom then bomb_starts(e, s, 5) end
		if s.struck or s.boom and now >= s.boom then
			explode(e, setting("sk_helicopter_grenadedamage", 30), setting("sk_helicopter_grenaderadius", 275))
		elseif s.boom and now >= s.blinks and s.boom - now <= 2 then
			e:SetSkin(1 - e:GetSkin())
			s.blinks = now + (s.boom - now < 1 and 0.1 or 0.2)
		end
	end,
}

-- A satchel waits for its input Explode, or for a shot: that blast has the radius of the entity, 0 unless an addon sets it.
MC.npc_satchel = { brushphys = false, damage = hurt(),
	init = function(e, s)
		if s.weapon_moves then return end
		prepare(e, "models/weapons/w_slam.mdl", 6)
		e:PhysicsInit(6)
		e:SetSolid(BBOX)
		e:SetCollisionBounds(V(-6, -6, -2), V(6, 6, 2))
		grenade(e, s, 1, 150, 0)
		e:SetCollisionGroup(WEAPON_GROUP)
		local ph = e:GetPhysicsObject()
		if IsValid(ph) then ph:Wake() end
		local glow = ents.Create("env_sprite")
		if not IsValid(glow) then return end
		for k, v in pairs({ model = "sprites/redglow1.vmt", scale = "0.2", rendermode = "5", rendercolor = "255 255 255", renderamt = "255", renderfx = "10" }) do glow:SetKeyValue(k, v) end
		glow:SetPos(e:GetPos())
		glow:SetParent(e)
		glow:Spawn()
		e:DeleteOnRemove(glow)
	end,
	input = { explode = function(e, s)
		local o = e:GetOwner()
		local blast = ents.Create("env_explosion")
		blast:SetPos(e:GetPos())
		local own = tonumber((e:GetInternalVariable("m_DmgRadius"))) or 0
		I.explode(e:GetPos(), thrower(e) or IsValid(o) and o or blast, e, tonumber((e:GetInternalVariable("m_flDamage"))) or 0, 200)
		blast:Remove()
		if not IsValid(e) then return end
		if own > 0 then explode(e) else e:Remove() end
	end },
}
-- The end of a laser that an addon places is lit from the start.
MC.env_laserdot = { init = function(e) e:SetSaveValue("m_bIsOn", true) end }

MC.prop_combine_ball = { brushphys = false, input = { explode = function(e) I.burst_ball(e) end } }

MC.point_combine_ball_launcher = { brushphys = false, input = { launchball = function(e, s)
	local kv = s.lkv
	local ang, noise = e:GetAngles(), M.kn(kv, "launchconenoise", 0)
	ang = Angle(ang.p + math.Rand(-noise, noise), ang.y + math.Rand(-noise, noise), 0)
	local speed = math.Rand(M.kn(kv, "minspeed", 300), M.kn(kv, "maxspeed", 600))
	I.launch_ball(NULL, e:GetPos(), ang:Forward() * speed, M.kn(kv, "ballradius", 20), math.huge, M.kn(kv, "maxballbounces", 8))
end } }
end
