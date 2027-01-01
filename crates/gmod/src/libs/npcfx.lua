local I = __lemni_int
local IDX, E, wrap, CLASSES, STATE = I.IDX, I.E, I.wrap, I.CLASSES, I.STATE
local metas = __lemni_metas
local EntityMeta = metas.Entity
local sqrt, abs, max, min = math.sqrt, math.abs, math.max, math.min

local DMG_CRUSH, DMG_SLASH, DMG_VEHICLE = 1, 4, 16
local VPHYSICS_LARGE_OBJECT_MASS = 500

local NPC_TABLE = {
	linear = { { 150 * 150, 5 }, { 250 * 250, 10 }, { 350 * 350, 50 }, { 500 * 500, 100 }, { 1000 * 1000, 500 } },
	angular = { { 100 * 100, 10 }, { 150 * 150, 25 }, { 200 * 200, 50 }, { 250 * 250, 500 } },
	minSpeedSqr = 24 * 24, minMass = 2,
	smallMassMax = 5, smallMassCap = 5, smallMassMinSpeedSqr = 36 * 36,
	largeMassMin = VPHYSICS_LARGE_OBJECT_MASS, largeMassScale = 4, largeMassFallingScale = 5, myMinVelocity = 0,
}

local PLAYER_TABLE = {
	linear = { { 150 * 150, 5 }, { 250 * 250, 10 }, { 450 * 450, 20 }, { 550 * 550, 50 }, { 700 * 700, 100 }, { 1000 * 1000, 500 } },
	angular = { { 100 * 100, 10 }, { 150 * 150, 20 }, { 200 * 200, 50 }, { 300 * 300, 500 } },
	minSpeedSqr = 24 * 24, minMass = 2,
	smallMassMax = 5, smallMassCap = 5, smallMassMinSpeedSqr = 36 * 36,
	largeMassMin = VPHYSICS_LARGE_OBJECT_MASS, largeMassScale = 4, largeMassFallingScale = 5, myMinVelocity = 0,
}
local PROP_TABLE = NPC_TABLE
local PLAYER_MASS = 85
local PLAYER_IMPACT_SCALE = 4
local HELD = setmetatable({}, { __mode = "k" })
E.NPC_HELD = HELD
local SHADOWED = {}

local function valid(e) return e ~= nil and e ~= NULL and IsValid(e) end

local function read_table(t, impulse)
	local i = 0
	for k = 1, #t do
		if impulse < t[k][1] then break end
		i = k
	end
	if i > 0 then return t[i][2] end
	return 0
end

local function len(x, y, z) return (sqrt(x * x + y * y + z * z)) end

local function physics_attacker(ent, dt)
	local ply = valid(ent) and ent:GetPhysicsAttacker(dt)
	return valid(ply) and ply or nil
end
E.physics_attacker = physics_attacker

local function energy_scale(npc)
	local s = STATE[npc]
	local v = s and s.lkv and tonumber(s.lkv.physdamagescale)
	if v == nil and s and s.kv then v = tonumber(s.kv.physdamagescale) end
	return v or 1
end

local function is_floating(npc)
	local mt = npc:GetMoveType()
	return mt == (MOVETYPE_FLY or 4) or mt == (MOVETYPE_FLYGRAVITY or 5)
end

local function calc_impact(t, my_mass, my_held, other, other_static, pre_my, post_my, pre_ot, post_ot, scale, allow_static)
	if scale <= 0 then return 0 end
	local other_mass = 0
	if not other_static then
		local po = other:GetPhysicsObject()
		if not valid(po) then return 0 end
		if HELD[other] then return 0 end
		other_mass = po:GetMass()
		local n = other.GetPhysicsObjectCount and other:GetPhysicsObjectCount() or 1
		if n > 1 then
			other_mass = 0
			for k = 0, n - 1 do
				local p2 = other:GetPhysicsObjectNum(k)
				if valid(p2) then other_mass = other_mass + p2:GetMass() end
			end
		end
	end
	if my_held then
		if valid(other) and other:IsPlayer() then return 0 end
		allow_static = false
	end
	local osq = pre_ot[1] * pre_ot[1] + pre_ot[2] * pre_ot[2] + pre_ot[3] * pre_ot[3]
	if not allow_static then
		if other_mass < t.minMass then return 0 end
		if other_mass < t.smallMassMax and osq < t.smallMassMinSpeedSqr then return 0 end
		if osq < t.minSpeedSqr then return 0 end
	end
	local dv = len(pre_my[1], pre_my[2], pre_my[3]) - len(post_my[1], post_my[2], post_my[3])
	if dv > 0 and dv < t.myMinVelocity then dv = 0 end
	local e = dv * dv * my_mass
	dv = len(pre_ot[1], pre_ot[2], pre_ot[3]) - len(post_ot[1], post_ot[2], post_ot[3])
	-- Of the blow of a ragdoll, a player only takes the speed that it gets, as measured on stock.
	local oe = (t ~= PLAYER_TABLE or not other:IsRagdoll()) and dv * dv * other_mass or 0
	if other_mass >= t.largeMassMin then
		oe = oe * t.largeMassScale
		local dz = pre_ot[3] - post_ot[3]
		if dv > 0 and dz < 0 and pre_ot[3] < 0 then oe = oe * (1 + abs(dz / dv) * (t.largeMassFallingScale - 1)) end
	end
	e = (e + oe) / math.max(my_mass, 0.001) * scale
	local damage = read_table(t.linear, e)
	if not other_static and other_mass < t.smallMassMax and t.smallMassCap > 0 then damage = math.Clamp(damage, 0, t.smallMassCap) end
	return damage
end

local function player_shadow_collision(ply, other, px, py, pz, pre_my, post_my, pre_ot, post_ot)
	if not ply:Alive() or ply:InVehicle() then return end
	if not valid(other) or other:IsWorld() then return end
	if other:GetMoveType() ~= (MOVETYPE_VPHYSICS or 6) then return end
	if ply:GetGroundEntity() == other then return end
	if ply == physics_attacker(other, 0) then return end
	local po = other:GetPhysicsObject()
	if not valid(po) or not po:IsMotionEnabled() then return end
	local damage = calc_impact(PLAYER_TABLE, PLAYER_MASS, false, other, false, pre_my, post_my, pre_ot, post_ot, PLAYER_IMPACT_SCALE, false)
	if damage <= 0 then return end
	local fs = (GetConVarNumber and GetConVarNumber("phys_impactforcescale")) or 1
	local force = Vector(post_my[1], post_my[2], post_my[3]) * PLAYER_MASS * fs
	if force:LengthSqr() == 0 then force = Vector(pre_my[1], pre_my[2], pre_my[3]) * PLAYER_MASS * fs end
	local dtype = DMG_CRUSH
	if other:IsVehicle() and valid(other:GetDriver()) then
		dtype = bit.bor(dtype, DMG_VEHICLE)
		local l = force:Length()
		force.z = force.z + l * ((GetConVarNumber and GetConVarNumber("phys_upimpactforcescale")) or 0.375)
	end
	local dmg = __lemni_newdmg()
	dmg:SetInflictor(other)
	local att = physics_attacker(other, 1)
	if not att and other:IsVehicle() and valid(other:GetDriver()) then att = other:GetDriver() end
	dmg:SetAttacker(att or other)
	dmg:SetDamageForce(force)
	dmg:SetDamagePosition(Vector(px, py, pz))
	dmg:SetDamage(damage)
	dmg:SetDamageType(dtype)
	ply:TakeDamageInfo(dmg)
end

local BREAKABLE_PROPS = { prop_physics = true, prop_physics_multiplayer = true, prop_physics_override = true, prop_physics_respawnable = true }
E.BREAKABLE_PROPS = BREAKABLE_PROPS
local function prop_collision(prop, other, other_idx, px, py, pz, pre_my, post_my, pre_ot, post_ot)
	if prop:Health() <= 0 then return end
	if prop:GetInternalVariable("m_takedamage") == 0 then return end
	local po = prop:GetPhysicsObject()
	if not valid(po) then return end
	local s = STATE[prop]
	local scale = s and s.kv and tonumber(s.kv.physdamagescale)
	if not scale or scale == 0 then scale = 0.1 end
	local other_static = other_idx == 0 or not valid(other)
	if not other_static then
		local op = other:GetPhysicsObject()
		other_static = not valid(op) or not op:IsMoveable()
	end
	local damage = calc_impact(PROP_TABLE, po:GetMass(), HELD[prop] ~= nil, other, other_static, pre_my, post_my, pre_ot, post_ot, scale, true)
	if damage <= 0 then return end
	local hit = valid(other) and other or game.GetWorld()
	local force = Vector(post_my[1], post_my[2], post_my[3]) * po:GetMass()
	if force:LengthSqr() == 0 then force = Vector(pre_my[1], pre_my[2], pre_my[3]) * po:GetMass() end
	local dmg = __lemni_newdmg()
	dmg:SetInflictor(hit)
	dmg:SetAttacker(physics_attacker(prop, 1) or physics_attacker(other, 1) or hit)
	dmg:SetDamageForce(force)
	dmg:SetDamagePosition(Vector(px, py, pz))
	dmg:SetDamage(damage)
	dmg:SetDamageType(DMG_CRUSH)
	timer.Simple(0, function() if valid(prop) then prop:TakeDamageInfo(dmg) end end)
end

-- The health of an NPC without end is below zero until its first blow, a scripted one may have none, and one that is dying
-- keeps its body.
local function gone(npc) return npc:Health() <= 0 and npc:GetLifeState() == 2 end -- LIFE_DEAD

local function shadow_collision(npc, other, px, py, pz, pre_my, post_my, pre_ot, post_ot)
	if not valid(other) or other:IsWorld() then return end
	if gone(npc) then return end
	if other:GetMoveType() ~= (MOVETYPE_VPHYSICS or 6) then return end
	if npc:GetGroundEntity() == other then return end
	if npc == physics_attacker(other, 0) then return end
	local po = other:GetPhysicsObject()
	if not valid(po) or not po:IsMotionEnabled() then return end
	local scale = energy_scale(npc)
	if scale > 0 and scale < 3 and is_floating(npc) then scale = 3 end
	local mass, dtype = npc:GetPhysicsObject():GetMass(), DMG_CRUSH
	local damage = calc_impact(NPC_TABLE, mass, false, other, false, pre_my, post_my, pre_ot, post_ot, scale, false)
	if damage <= 0 then return end
	local force = Vector(post_my[1], post_my[2], post_my[3]) * mass * ((GetConVarNumber and GetConVarNumber("phys_impactforcescale")) or 1)
	if other:IsVehicle() and valid(other:GetDriver()) then
		dtype = bit.bor(dtype, DMG_VEHICLE)
		local l = force:Length()
		force.z = force.z + l * ((GetConVarNumber and GetConVarNumber("phys_upimpactforcescale")) or 0.375)
	end
	local dmg = __lemni_newdmg()
	dmg:SetInflictor(other)
	dmg:SetAttacker(physics_attacker(other, 1) or other)
	dmg:SetDamageForce(force)
	dmg:SetDamagePosition(Vector(px, py, pz))
	dmg:SetDamage(damage)
	dmg:SetDamageType(dtype)
	npc:TakeDamageInfo(dmg)
end

-- CNPC_Manhack and CNPC_BaseScanner::VPhysicsCollision: their own flight does not hurt them. Being thrown does, and so does what
-- somebody threw at them, an energy ball, or a vehicle for a manhack. The amounts of a thrown one are measured on stock.
local function flyer_collision(npc, other, px, py, pz, pre_my, post_my, pre_ot, post_ot)
	if gone(npc) or HELD[npc] then return end
	local manhack, real = CLASSES[npc] == "npc_manhack", valid(other) and not other:IsWorld()
	local by = physics_attacker(npc, manhack and 0.35 or 0.75)
	if by and manhack and real and other:IsNPC() then by = nil end
	local mass, damage, dtype, with = npc:GetPhysicsObject():GetMass(), 0, 0, npc
	if by then
		damage = min(60, 0.04 * len(pre_my[1] - post_my[1], pre_my[2] - post_my[2], pre_my[3] - post_my[3]))
	elseif real then
		by = physics_attacker(other, 0.5) or (CLASSES[other] == "prop_combine_ball" or manhack and other:IsVehicle()) and other
		if by then damage, dtype, with = calc_impact(NPC_TABLE, mass, false, other, false, pre_my, post_my, pre_ot, post_ot, energy_scale(npc), true), DMG_CRUSH, other end
	end
	if damage < 1 then return end
	local dmg = __lemni_newdmg()
	dmg:SetInflictor(with)
	dmg:SetAttacker(by)
	dmg:SetDamageForce(Vector(0, 0, 0))
	dmg:SetDamagePosition(Vector(px, py, pz))
	dmg:SetDamage(damage)
	dmg:SetDamageType(dtype)
	timer.Simple(0, function() if valid(npc) then npc:TakeDamageInfo(dmg) end end)
end

local base_collide = __lemni_phys_collide
-- Whether phys_extra has something to do: most contacts are between the world and a prop that cannot break, and cost no table.
local function player_or_breakable(i, dt)
	if i <= 0 then return false end
	if i <= game.MaxPlayers() then return true end
	if dt <= 0.05 then return false end
	local e = wrap(i)
	return BREAKABLE_PROPS[CLASSES[e] or ""] ~= nil and e:Health() > 0
end
-- `along_a` and `along_b` are the speeds of both along the normal, which goes from the first to the second. A character that runs into
-- a prop, or after the one it pushes, does not hurt itself: only what comes at it does.
local function phys_extra(a, b, dt, px, py, pz, va, vb, pa, pb, along_a, along_b)
	if a == b then return end
	local maxp = game.MaxPlayers()
	local ea = a > 0 and wrap(a) or nil
	local eb = b > 0 and wrap(b) or nil
	if a > 0 and a <= maxp and valid(ea) and ea:IsPlayer() then
		if along_b < 0 then pcall(player_shadow_collision, ea, eb, px, py, pz, va, pa, vb, pb) end
	elseif valid(ea) and BREAKABLE_PROPS[CLASSES[ea] or ""] and dt > 0.05 then
		pcall(prop_collision, ea, eb, b, px, py, pz, va, pa, vb, pb)
	end
	if b > 0 and b <= maxp and valid(eb) and eb:IsPlayer() then
		if along_a > 0 then pcall(player_shadow_collision, eb, ea, px, py, pz, vb, pb, va, pa) end
	elseif valid(eb) and BREAKABLE_PROPS[CLASSES[eb] or ""] and dt > 0.05 then
		pcall(prop_collision, eb, ea, a, px, py, pz, vb, pb, va, pa)
	end
end
function __lemni_phys_collide(a, b, speed, dt, sa, sb, px, py, pz, nx, ny, nz, avx, avy, avz, bvx, bvy, bvz, aax, aay, aaz, bax, bay, baz, apx, apy, apz, bpx, bpy, bpz, cx, cy, cz, bone_a, bone_b)
	local along_a, along_b = avx * nx + avy * ny + avz * nz, bvx * nx + bvy * ny + bvz * nz
	if player_or_breakable(a, dt) or player_or_breakable(b, dt) then phys_extra(a, b, dt, px, py, pz, { avx, avy, avz }, { bvx, bvy, bvz }, { apx, apy, apz }, { bpx, bpy, bpz }, along_a, along_b) end
	local ea = a > 0 and SHADOWED[a]
	local eb = b > 0 and SHADOWED[b]
	if ea and valid(ea) and E.FLYERS[CLASSES[ea] or ""] then
		pcall(flyer_collision, ea, wrap(b), px, py, pz, { avx, avy, avz }, { apx, apy, apz }, { bvx, bvy, bvz }, { bpx, bpy, bpz })
		ea = nil
	end
	if eb and valid(eb) and E.FLYERS[CLASSES[eb] or ""] then
		pcall(flyer_collision, eb, wrap(a), px, py, pz, { bvx, bvy, bvz }, { bpx, bpy, bpz }, { avx, avy, avz }, { apx, apy, apz })
		eb = nil
	end
	if ea and valid(ea) and IDX[ea] == a and a ~= b then
		local o = wrap(b)
		if along_b < 0 then pcall(shadow_collision, ea, o, px, py, pz, { avx, avy, avz }, { apx, apy, apz }, { bvx, bvy, bvz }, { bpx, bpy, bpz }) end
		return bit.bor(base_collide(a, b, speed, dt, sa, sb, px, py, pz, nx, ny, nz, avx, avy, avz, bvx, bvy, bvz, aax, aay, aaz, bax, bay, baz, apx, apy, apz, bpx, bpy, bpz, cx, cy, cz, bone_a, bone_b), 1)
	end
	if eb and valid(eb) and IDX[eb] == b and a ~= b then
		local o = wrap(a)
		if along_a > 0 then pcall(shadow_collision, eb, o, px, py, pz, { bvx, bvy, bvz }, { bpx, bpy, bpz }, { avx, avy, avz }, { apx, apy, apz }) end
		return bit.bor(base_collide(a, b, speed, dt, sa, sb, px, py, pz, nx, ny, nz, avx, avy, avz, bvx, bvy, bvz, aax, aay, aaz, bax, bay, baz, apx, apy, apz, bpx, bpy, bpz, cx, cy, cz, bone_a, bone_b), 2)
	end
	return base_collide(a, b, speed, dt, sa, sb, px, py, pz, nx, ny, nz, avx, avy, avz, bvx, bvy, bvz, aax, aay, aaz, bax, bay, baz, apx, apy, apz, bpx, bpy, bpz, cx, cy, cz, bone_a, bone_b)
end

-- What stock gives no body at all, and what does not weigh what its model says.
local NO_SHADOW = { npc_bullseye = true, npc_turret_ceiling = true, npc_combine_camera = true }
local WEIGHTS = { npc_barnacle = 500, npc_sniper = 100, npc_fisherman = 1 }
local function make_shadow(e)
	local i = IDX[e]
	if not i or i <= 0 or not valid(e) or gone(e) then return end
	local mn, mx, class = e:OBBMins(), e:OBBMaxs(), CLASSES[e] or ""
	if mx.x <= mn.x or mx.z <= mn.z or NO_SHADOW[class] then return end
	if E.FLYERS[class] then SHADOWED[i] = e return end
	-- One that made its own box in Initialize keeps it.
	if E.get(i, "phys_valid") == true then SHADOWED[i] = e return end
	if not E.setint(i, "physinit_shadow", 1) then return end
	SHADOWED[i] = e
	-- An NPC weighs what its model says (CAI_BaseNPC::SetupVPhysicsHull).
	local model = __lemni_model_info(e:GetModel() or "")
	local mass = WEIGHTS[class] or model and model.mass or 0
	if mass > 0 then e:GetPhysicsObject():SetMass(mass) end
	return mn, mx
end

local HOOKED = false
local function add_hooks()
if HOOKED or not hook or not hook.Add then return end
HOOKED = true
__lemni_ihook_add("OnPhysgunPickup", function(ply, ent) HELD[ent] = ply end)
__lemni_ihook_add("PhysgunDrop", function(ply, ent) HELD[ent] = nil E.thrown_by(ent, ply) end)
__lemni_ihook_add("GravGunOnPickedUp", function(ply, ent) HELD[ent] = ply end)
__lemni_ihook_add("GravGunOnDropped", function(ply, ent) HELD[ent] = nil E.thrown_by(ent, ply) end)
-- What the gravity gun takes, and what it throws or punts: the engine of a flying NPC stalls, and the fuse of a grenade starts again.
function E.gun_took(ent, ply, throws)
	local st = throws and E.FLYERS[CLASSES[ent] or ""] and __lemni_npc.NPCS[IDX[ent]]
	if st then st.stall = CurTime() + 2 end
	if CLASSES[ent] == "npc_grenade_frag" then I.grenade_taken(ent, ply) end
end
__lemni_ihook_add("OnPlayerPhysicsPickup", function(ply, ent) HELD[ent] = ply end)
__lemni_ihook_add("OnPlayerPhysicsDrop", function(ply, ent, thrown) HELD[ent] = nil E.thrown_by(ent, ply) end)
end

local base_spawn = EntityMeta.Spawn
function EntityMeta:Spawn()
	local first = not (STATE[self] and STATE[self].spawned)
	base_spawn(self)
	if first and valid(self) and self:IsNPC() then
		local i, flyer = IDX[self], E.FLYERS[CLASSES[self] or ""]
		if not flyer and self:GetMoveType() == (MOVETYPE_VPHYSICS or 6) then return end
		-- Addons read its physics object right after Spawn. What they then change of its box or its health makes another one.
		local mn, mx = make_shadow(self)
		timer.Simple(0, function()
			if not valid(self) or IDX[self] ~= i or flyer or self:GetMoveType() == (MOVETYPE_VPHYSICS or 6) then return end
			if mn and mn == self:OBBMins() and mx == self:OBBMaxs() then return end
			if mn then E.setint(i, "physshadow_remove", 1) end
			make_shadow(self)
		end)
	end
end

-- A nextbot has no body, and props go through it, until an addon gives it one. Props only hurt it when that body can be moved.
local base_initshadow = EntityMeta.PhysicsInitShadow
function EntityMeta:PhysicsInitShadow(movable, turnable)
	local ok = base_initshadow(self, movable, turnable)
	if ok and self:IsNextBot() then SHADOWED[IDX[self]] = movable and self or nil end
	return ok
end

do
	local base_think = __lemni_ent_think
	function __lemni_ent_think(now)
		base_think(now)
		add_hooks()
		for i, e in pairs(SHADOWED) do
			if not valid(e) or IDX[e] ~= i then SHADOWED[i] = nil
			elseif gone(e) and e:IsNPC() then
				SHADOWED[i] = nil
				E.setint(i, "physshadow_remove", 1)
			end
		end
	end
end

__lemni_npcfx = { shadows = SHADOWED }
