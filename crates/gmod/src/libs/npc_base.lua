-- The server side of lemni_npc, the NPC base for addons (data/lua/entities/lemni_npc.lua lists its fields).
-- The fields of an NPC become a definition like those of npc.lua, so it runs on the brain of the HL2 NPCs.

local N, AI, I = __lemni_npc, __lemni_npc_ai, __lemni_int
local E, TABLES, CLASSES, call_ent = I.E, I.TABLES, I.CLASSES, I.call_ent
local V = __lemni_vec
local BASE = "lemni_npc"
local MIN_GAP = 25 -- two bodies that touch by their corners are this far apart, measured as npc.lua does
local DMG_SLASH, CHAN_WEAPON = 4, 1
local max, floor, rad, sin = math.max, math.floor, math.rad, math.sin

local function num(v, default) return tonumber(v) or default end
local function sound(s) return s ~= "" and not (istable(s) and #s == 0) and s or nil end
local function act(a, default)
	if isnumber(a) then a = util.GetActivityNameByID(a) end
	return a and a ~= "" and a:upper() or default
end
-- `true` is an attack with the default values.
local function fields(attack) return istable(attack) and attack or {} end

local function shoot(st, target)
	local e, r = st.e, st.wdef
	if call_ent(e, "OnAttack", target, true) == true then return end
	local src = e:GetShootPos()
	local dir = (N.target_pos(target) - src):GetNormalized()
	N.emit(st, r.sound, 90, CHAN_WEAPON)
	if not r.class then
		e:FireBullets({ Attacker = e, Src = src, Dir = dir, Spread = V(r.cone, r.cone, 0), Damage = r.dmg, Force = r.dmg, Tracer = 1 })
		e:MuzzleFlash()
		return
	end
	local a = dir:Angle()
	a.p, a.y = a.p + math.Rand(-r.spread, r.spread), a.y + math.Rand(-r.spread, r.spread)
	local p = ents.Create(r.class)
	if not IsValid(p) then return end
	p:SetPos(src)
	p:SetAngles(a)
	p:SetOwner(e)
	p:Spawn()
	if not IsValid(p) then return end
	p:Activate()
	local body = p:GetPhysicsObject()
	local moved = IsValid(body) and body or p
	moved:SetVelocity(a:Forward() * r.speed)
end

local function melee(m)
	if not m then return nil end
	m = fields(m)
	return {
		range = max(MIN_GAP, num(m.Range, 50)), dmg = num(m.Damage, 10), cooldown = num(m.Cooldown, 0.5), dmgtype = num(m.DamageType, DMG_SLASH),
		hitfrac = num(m.HitTime, 0.4), act = act(m.Act, "melee"), sound = sound(m.Sound), hit = sound(m.HitSound), miss = sound(m.MissSound),
	}
end
local function ranged(r)
	if not r then return nil end
	r = fields(r)
	local burst, rest, spread = max(1, floor(num(r.Burst, 1))), num(r.Cooldown, 2), num(r.Spread, 2)
	return {
		shoot = shoot, class = r.Class, dmg = num(r.Damage, 10), range = num(r.Range, 1000), burst = { burst, burst }, rate = num(r.Delay, 0.1),
		rest = { rest, rest }, speed = num(r.Speed, 1000), spread = spread, cone = sin(rad(spread)), act = act(r.Act, "attack"), sound = sound(r.Sound),
		clip = math.huge, -- it never reloads
	}
end

-- As for the HL2 creatures, but the one that has both attacks hits what is within reach instead of shooting at it.
local SELECT = { select = function(st)
	local c = st.conds
	if c.COND_CAN_MELEE_ATTACK1 and not c.COND_ENEMY_DEAD then return "SCHED_MELEE_ATTACK1" end
	return AI.select_base(st)
end }

-- The definition of an NPC that derives from the base, nil for any other.
function E.npc_def(e)
	local class, t = CLASSES[e], TABLES[e]
	if not t or not scripted_ents or class ~= BASE and not scripted_ents.IsBasedOn(class, BASE) then return nil end
	AI.CLASS[class] = SELECT
	-- The empty Think of base_entity would run on every tick.
	local empty = scripted_ents.GetStored("base_entity")
	if empty and t.Think == empty.t.Think then t.Think = nil end
	local snd = fields(t.Sounds)
	return {
		brain = "sched", model = t.Model, hp = max(1, num(t.HP, 100)), cls = num(t.NPCClass, 0), hull = num(t.Hull, 0), lookdist = num(t.SightDistance, 2048),
		blood = num(t.BloodColor, 0), eye = 64, melee = melee(t.Melee), gun = ranged(t.Ranged),
		snd = { idle = sound(snd.Idle), alert = sound(snd.Alert), pain = sound(snd.Pain), die = sound(snd.Death) },
		found = t.OnNewEnemy and function(st, enemy) call_ent(st.e, "OnNewEnemy", enemy) end,
		resist = t.OnTakeDamage and function(st, dmg)
			return call_ent(st.e, "OnTakeDamage", dmg) == true and 0 or dmg:GetDamage()
		end,
		died = t.OnDeath and function(st, dmg)
			if call_ent(st.e, "OnDeath", dmg) ~= true then return false end
			st.e:Remove()
			return true
		end,
		struck = t.OnAttack and function(st, enemy) return call_ent(st.e, "OnAttack", enemy, false) == true end,
	}
end

local hit = N.do_melee_hit
function N.do_melee_hit(st, a)
	local struck = st.def.struck
	if struck and struck(st, a.target) then return true end
	return hit(st, a)
end
