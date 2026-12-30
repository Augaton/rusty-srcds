-- The projectiles of the engine that an addon spawns by hand with ents.Create: the bases of NPCs throw their own grenades,
-- bolts and energy balls this way. Speeds, damage and attackers were measured on the stock server.
-- The weapons of the game move theirs (hl2weapons.lua) and mark them with `weapon_moves`.
do
local I, M = __lemni_int, __lemni_mapapi
local MC, CONT, state = M.MC, M.CONT, I.state
local V = Vector
local FLYGRAVITY, BBOX, WEAPON_GROUP, PROJECTILE_GROUP = 5, 2, 11, 22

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
local function explode(e)
	local s, o = state(e), e:GetOwner()
	local attacker, radius = s.itself and e or IsValid(o) and o or e, setting(s.radius, 250)
	local dmg = e:GetInternalVariable("m_flDamage")
	local pos = e:GetPos()
	e:SetSaveValue("m_takedamage", 0)
	I.explode(pos, attacker, e, tonumber(dmg) or 0, radius)
	e:Remove()
end
-- Only the damage of the types in `only` counts, the other pushes it.
local function hurt(only)
	return function(e, s, d)
		if s.weapon_moves or e:GetInternalVariable("m_takedamage") ~= 2 then return end
		if only and bit.band(d:GetDamageType(), only) == 0 then
			local ph = e:GetPhysicsObject()
			if IsValid(ph) then ph:ApplyForceOffset(d:GetDamageForce(), d:GetDamagePosition()) end
			return true
		end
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
	end,
	input = { settimer = function(e, s, p) s.boom, s.blip_at = CurTime() + (tonumber(p) or 0), CurTime() + 1 CONT[e] = true end },
	cont = function(e, s, now)
		if not s.boom then return end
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
	CONT[g] = true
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

MC.prop_combine_ball = { brushphys = false, input = { explode = function(e) I.burst_ball(e) end } }

MC.point_combine_ball_launcher = { brushphys = false, input = { launchball = function(e, s)
	local kv = s.lkv
	local ang, noise = e:GetAngles(), M.kn(kv, "launchconenoise", 0)
	ang = Angle(ang.p + math.Rand(-noise, noise), ang.y + math.Rand(-noise, noise), 0)
	local speed = math.Rand(M.kn(kv, "minspeed", 300), M.kn(kv, "maxspeed", 600))
	I.launch_ball(NULL, e:GetPos(), ang:Forward() * speed, M.kn(kv, "ballradius", 20), math.huge, M.kn(kv, "maxballbounces", 8))
end } }
end
