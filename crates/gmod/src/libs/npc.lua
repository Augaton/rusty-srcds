local I = __lemni_int
local IDX, E, state, wrap, num, call_ent = I.IDX, I.E, I.state, I.wrap, I.num, I.call_ent
local SCRIPTED, CLASSES, TABLES, STATE, eidx = I.SCRIPTED, I.CLASSES, I.TABLES, I.STATE, I.eidx
local metas = __lemni_metas
local EntityMeta, NPCMeta = metas.Entity, metas.NPC
local V, A = __lemni_vec, __lemni_ang
local minfo = function(m) local r = __lemni_model_info(m) if not r and type(m) == "string" and string.lower(string.sub(m, -4)) == ".mdl" then r = __lemni_model_info("models/error.mdl") end return r end
local floor, abs, sqrt, min, max, random = math.floor, math.abs, math.sqrt, math.min, math.max, math.random
local sin, cos, atan2, rad, deg = math.sin, math.cos, math.atan2, math.rad, math.deg

local D_ER, D_HT, D_FR, D_LI, D_NU = 0, 1, 2, 3, 4
local MASK_NPCSOLID, MASK_BLOCKLOS, MASK_SHOT = 33701899, 16449, 1174421507
local DMG_BULLET, DMG_SLASH, DMG_CLUB, DMG_SHOCK, DMG_BURN, DMG_POISON = 2, 4, 128, 256, 8, 131072
local CHAN_WEAPON, CHAN_VOICE = 1, 2
local EF_BONEMERGE, EF_NODRAW, EF_BONEMERGE_FASTCULL = 1, 32, 128

local NPCS = {}
local ANIM = {}
local SQUADS = {}

local function valid(e)
	local i = IDX[e]
	if not i or i < 0 then return false end
	local s = E.serial(i)
	return s ~= nil
end

local function cvnum(name, def)
	local cv = GetConVar and GetConVar(name)
	if not cv and CreateConVar then cv = CreateConVar(name, tostring(def), 0) end
	if not cv then return def end
	return cv:GetFloat()
end
local function skill(name, def) local cv = GetConVar and GetConVar(name) if not cv then return def end return cv:GetFloat() end

-- Into ]-180, 180], without a branch: half of the angles would take each side, and the compiler makes a trace for both.
local function normyaw(a) return a + 360 * floor((180 - a) / 360) end
local function yawto(a, b) return deg(atan2(b.y - a.y, b.x - a.x)) end
local function dist2d(a, b) local dx, dy = a.x - b.x, a.y - b.y return (sqrt(dx * dx + dy * dy)) end
local function fwd_of(yaw) local r = rad(yaw) return V(cos(r), sin(r), 0) end

local HULLS = {
	[0] = { -13, -13, 0, 13, 13, 72 }, [1] = { -20, -20, -20, 20, 20, 20 }, [2] = { -15, -15, 0, 15, 15, 72 }, [3] = { -12, -12, 0, 12, 12, 24 },
	[4] = { -35, -35, 0, 35, 35, 32 }, [5] = { -16, -16, 0, 16, 16, 64 }, [6] = { -8, -8, -4, 8, 8, 4 }, [7] = { -40, -40, 0, 40, 40, 100 },
	[8] = { -38, -38, -38, 38, 38, 38 }, [9] = { -18, -18, 0, 18, 18, 100 },
}

local default_disp
do
	local REL_ROWS = { [0] = "44444444444444444444444444", "44331113311411111131144431", "43331144414421111132244431", "43331144414411111131244432", "41113441114111111111144411", "41111341114112114111444114", "44444444444444444444444444", "44441244444422444432424442", "44441244414411111131424441", "41111244133114444411444413", "41111444133144444411424413", "44441244414411111141444441", "41111441114144144414444424", "41111441144114444411444414", "41111444144114444411444414", "41111444144114444411444414", "41111444133143333314344413", "41111444144144444414444414", "43331243314411111141444431", "41111441114142124414444411", "41111441144114444411444414", "41111444144114444411444414", "44444444444444444444444444", "11111441111111111114111441", "43341444414414114131444144", "41111441133114444411444413" }
	local REL_OVERRIDE = { npc_citizen = { npc_turret_floor = D_NU }, npc_vortigaunt = { npc_turret_floor = D_NU }, npc_alyx = { npc_turret_floor = D_FR, npc_antlion = D_FR, npc_antlionguard = D_FR }, npc_barney = { npc_turret_floor = D_FR }, npc_fisherman = { npc_turret_floor = D_FR } }
	default_disp = function(me, them, mycls, theircls)
		if mycls == "npc_gman" then return D_NU end
		local ov = mycls and REL_OVERRIDE[mycls]
		if ov and theircls and ov[theircls] then return ov[theircls] end
		local r = REL_ROWS[me]
		if not r or them < 0 or them > 25 then return D_NU end
		return tonumber(r:sub(them + 1, them + 1))
	end
end

-- The bullets of these weapons have the damage and the push of their ammo, unless `dmg` and `push` give others.
local NW = {
	weapon_pistol = { t = "pistol", rate = 0.5, burst = { 1, 3 }, rest = { 0.3, 0.6 }, spread = 0.04, sound = "Weapon_Pistol.NPC_Single", tracer = "Tracer", clip = 18, range = 1500, minrange = 24, ammo = "Pistol", model = "models/weapons/w_pistol.mdl" },
	weapon_357 = { t = "pistol", rate = 0, burst = { 1, 1 }, rest = { 1, 2 }, spread = 0.02, sound = "Weapon_357.Single", tracer = "Tracer", clip = 6, range = 1024, minrange = 65, ammo = "357", model = "models/weapons/w_357.mdl" },
	weapon_alyxgun = { t = "pistol", rate = 0.1, burst = { 4, 7 }, rest = { 0.3, 0.6 }, spread = 0.04, sound = "Weapon_Alyx_Gun.NPC_Single", tracer = "Tracer", clip = 30, range = 5000, ammo = "AlyxGun", model = "models/weapons/w_alyx_gun.mdl" },
	weapon_smg1 = { t = "smg", rate = 0.075, burst = { 2, 5 }, rest = { 0.3, 0.6 }, spread = 0.05, sound = "Weapon_SMG1.NPC_Single", tracer = "Tracer", clip = 45, range = 1400, ammo = "SMG1", model = "models/weapons/w_smg1.mdl" },
	weapon_ar2 = { t = "ar2", rate = 0.1, burst = { 2, 5 }, rest = { 0.3, 0.6 }, spread = 0.03, sound = "Weapon_AR2.NPC_Single", tracer = "AR2Tracer", clip = 30, range = 2048, minrange = 65, ammo = "AR2", model = "models/weapons/w_irifle.mdl" },
	weapon_shotgun = { t = "shotgun", pellets = 8, rate = 0.7, burst = { 1, 3 }, rest = { 0.3, 0.6 }, spread = 0.087, sound = "Weapon_Shotgun.NPC_Single", tracer = "Tracer", clip = 6, range = 500, ammo = "Buckshot", model = "models/weapons/w_shotgun.mdl" },
	weapon_annabelle = { t = "shotgun", acts = "annabelle", rate = 1.5, burst = { 1, 3 }, rest = { 1, 1.5 }, spread = 0.02, sound = "Weapon_Shotgun.NPC_Single", tracer = "Tracer", clip = 2, range = 500, ammo = "357", model = "models/weapons/w_annabelle.mdl" },
	weapon_crossbow = { t = "ar2", dmg = 20, push = 4200, dmgtype = DMG_BULLET + 4096, rate = 2.0, burst = { 1, 1 }, rest = { 1.5, 2.5 }, spread = 0.0, sound = "Weapon_Crossbow.Single", clip = 1, range = 1024, minrange = 65, ammo = "XBowBolt", model = "models/weapons/w_crossbow.mdl" },
	weapon_rpg = { t = "rpg", rocket = true, dmg = 70, rate = 1, burst = { 1, 1 }, rest = { 4, 4.1 }, sound = "Weapon_RPG.NPC_Single", clip = -1, range = 6000, minrange = 480, ammo = "RPG_Round", model = "models/weapons/w_rocket_launcher.mdl" },
	weapon_stunstick = { t = "melee", melee = { range = 48, within = 48, lead = true, swing = { gun = true, len = 32, mins = { -16, -16, -40 }, maxs = { 16, 16, 16 } }, dmg = { "sk_npc_dmg_stunstick", 40 }, dmgtype = DMG_CLUB, act = "melee", sound = "Weapon_StunStick.Swing", hit = "Weapon_StunStick.Melee_Hit", hitfrac = 0.35, cooldown = 0 }, model = "models/weapons/w_stunbaton.mdl" },
	weapon_crowbar = { t = "melee", melee = { range = 48, within = 64, lead = true, swing = { gun = true, len = 50, mins = { -16, -16, -16 }, maxs = { 36, 36, 36 } }, dmg = { "sk_npc_dmg_crowbar", 5 }, dmgtype = DMG_CLUB, act = "melee", sound = "Weapon_Crowbar.Single", hit = "Weapon_Crowbar.Melee_Hit", hitfrac = 0.35, cooldown = 0 }, model = "models/weapons/w_crowbar.mdl" },
}
local HOLD_TO_T = { pistol = "pistol", revolver = "pistol", duel = "pistol", smg = "smg", ar2 = "ar2", crossbow = "ar2", shotgun = "shotgun", rpg = "rpg", melee = "melee", melee2 = "melee", knife = "melee", fist = "melee" }

local BASEACT = {
	idle = { "ACT_IDLE" }, angry = { "ACT_IDLE_ANGRY", "ACT_IDLE" }, walk = { "ACT_WALK", "ACT_RUN", "ACT_WALK_RIFLE", "ACT_RUN_RIFLE" }, run = { "ACT_RUN", "ACT_WALK", "ACT_RUN_RIFLE", "ACT_WALK_RIFLE" },
	attack = { "ACT_RANGE_ATTACK_SMG1", "ACT_RANGE_ATTACK1", "ACT_IDLE_ANGRY" }, melee = { "ACT_MELEE_ATTACK1", "ACT_MELEE_ATTACK_SWING" }, reload = { "ACT_RELOAD" },
	leap = { "ACT_RANGE_ATTACK1", "ACT_JUMP" }, fly = { "ACT_FLY", "ACT_IDLE" }, cower = { "ACT_COWER", "ACT_IDLE" }, land = { "ACT_LAND", "ACT_IDLE" },
	zap = { "ACT_RANGE_ATTACK1" }, flee = { "ACT_RUN_PROTECTED", "ACT_RUN_PANICKED", "ACT_RUN", "ACT_WALK" },
	idle_low = { "ACT_CROUCHIDLE" }, attack_low = { "ACT_RANGE_ATTACK_SMG1_LOW" }, reload_low = { "ACT_RELOAD_LOW" },
}
-- What a crouched NPC plays instead, when its model has it.
local LOW = { idle = "idle_low", angry = "idle_low", attack = "attack_low", reload = "reload_low" }
local WACT = {
	pistol = { walk_aim = { "ACT_WALK_AIM_PISTOL" }, run_aim = { "ACT_RUN_AIM_PISTOL" }, idle = { "ACT_IDLE_PISTOL" }, angry = { "ACT_IDLE_ANGRY_PISTOL", "ACT_RANGE_ATTACK_PISTOL" }, walk = { "ACT_WALK_PISTOL" }, run = { "ACT_RUN_PISTOL" }, attack = { "ACT_RANGE_ATTACK_PISTOL", "ACT_RANGE_ATTACK1", "ACT_RANGE_ATTACK_AR2" }, reload = { "ACT_RELOAD_PISTOL" }, attack_low = { "ACT_RANGE_ATTACK_PISTOL_LOW", "ACT_RANGE_ATTACK_AR2_LOW" } },
	smg = { walk_aim = { "ACT_WALK_AIM_RIFLE" }, run_aim = { "ACT_RUN_AIM_RIFLE" }, idle = { "ACT_IDLE_SMG1_RELAXED", "ACT_IDLE_SMG1" }, angry = { "ACT_IDLE_ANGRY_SMG1" }, walk = { "ACT_WALK_RIFLE" }, run = { "ACT_RUN_RIFLE" }, attack = { "ACT_RANGE_ATTACK_SMG1" }, reload = { "ACT_RELOAD_SMG1" } },
	ar2 = { walk_aim = { "ACT_WALK_AIM_RIFLE" }, run_aim = { "ACT_RUN_AIM_RIFLE" }, idle = { "ACT_IDLE_SMG1_RELAXED", "ACT_IDLE_SMG1" }, angry = { "ACT_IDLE_ANGRY_SMG1" }, walk = { "ACT_WALK_AR2", "ACT_WALK_RIFLE" }, run = { "ACT_RUN_AR2", "ACT_RUN_RIFLE" }, attack = { "ACT_RANGE_ATTACK_AR2", "ACT_RANGE_ATTACK_SMG1" }, reload = { "ACT_RELOAD_SMG1" } },
	shotgun = { walk_aim = { "ACT_WALK_AIM_SHOTGUN", "ACT_WALK_AIM_RIFLE" }, run_aim = { "ACT_RUN_AIM_SHOTGUN", "ACT_RUN_AIM_RIFLE" }, idle = { "ACT_IDLE_SHOTGUN_RELAXED", "ACT_IDLE_SMG1" }, angry = { "ACT_IDLE_ANGRY_SHOTGUN", "ACT_IDLE_SHOTGUN_AGITATED", "ACT_IDLE_ANGRY_SMG1" }, walk = { "ACT_WALK_RIFLE" }, run = { "ACT_RUN_RIFLE" }, attack = { "ACT_RANGE_ATTACK_SHOTGUN", "ACT_RANGE_ATTACK_SMG1" }, reload = { "ACT_RELOAD_SHOTGUN", "ACT_RELOAD_SMG1" }, attack_low = { "ACT_RANGE_ATTACK_SHOTGUN_LOW" } },
	annabelle = { walk_aim = { "ACT_WALK_AIM_RIFLE" }, run_aim = { "ACT_RUN_AIM_RIFLE" }, idle = { "ACT_IDLE_SHOTGUN_RELAXED", "ACT_IDLE_SMG1" }, angry = { "ACT_IDLE_ANGRY_SMG1" }, walk = { "ACT_WALK_RIFLE" }, run = { "ACT_RUN_RIFLE" }, attack = { "ACT_RANGE_ATTACK_SHOTGUN", "ACT_RANGE_ATTACK_SMG1" }, reload = { "ACT_RELOAD_SMG1" }, attack_low = { "ACT_RANGE_ATTACK_SHOTGUN_LOW" } },
	rpg = { idle = { "ACT_IDLE_RPG" }, angry = { "ACT_IDLE_ANGRY_RPG" }, walk = { "ACT_WALK_RPG" }, run = { "ACT_RUN_RPG" }, attack = { "ACT_RANGE_ATTACK_RPG" }, idle_low = { "ACT_RANGE_AIM_AR2_LOW" } },
	melee = { angry = { "ACT_IDLE_ANGRY_MELEE" }, melee = { "ACT_MELEE_ATTACK_SWING", "ACT_MELEE_ATTACK1" } },
}

local citizen_model
do
local CIT_HEADS = { "male_01", "male_02", "male_03", "male_04", "male_05", "male_06", "male_07", "male_08", "male_09", "female_01", "female_02", "female_03", "female_04", "female_06", "female_07" }
citizen_model = function(e, kv, cur)
	local ct = tonumber(kv.citizentype or "") or 0
	if ct == 4 and cur and cur ~= "" then return cur end
	if ct == 0 then
		local map = string.lower(game.GetMap() or "")
		ct = 1
		for _, mt in ipairs({ { "trainstation", 1 }, { "canals", 2 }, { "town", 2 }, { "coast", 2 }, { "prison", 1 }, { "c17", 3 }, { "citadel", 1 } }) do
			if string.find(map, mt[1], 1, true) then ct = mt[2] end
		end
	end
	local sf = e:GetSpawnFlags()
	local dir = "group01"
	if ct == 2 then dir = "group02" elseif ct == 3 then dir = bit.band(sf, 131072) ~= 0 and "group03m" or "group03" end
	local heads = CIT_HEADS
	if bit.band(sf, 4194304) ~= 0 then heads = { "male_01", "male_02", "male_03", "male_04", "male_05", "male_06", "male_07", "male_08", "male_09" }
	elseif bit.band(sf, 8388608) ~= 0 then heads = { "female_01", "female_02", "female_03", "female_04", "female_06", "female_07" } end
	local base = cur and cur ~= "" and cur:lower():gsub("\\", "/"):match("([^/]+)$")
	if base and bit.band(sf, 4194304 + 8388608 + 262144) == 0 then
		return "models/humans/" .. dir .. "/" .. base
	end
	return "models/humans/" .. dir .. "/" .. heads[random(#heads)] .. ".mdl"
end
end

local DEFS
do
local SND_ZOMBIE = { idle = "Zombie.Idle", alert = "Zombie.Alert", pain = "Zombie.Pain", die = "Zombie.Die" }
-- `reach`: how near the enemy has to be for the attack to begin, from the code of Valve; without it, `range` between the two boxes.
local ZMELEE = function(dmgcv, dmgdef, range, snd) return { range = range or 55, reach = 55, dmg = { dmgcv, dmgdef }, both = { "sk_zombie_dmg_both_slash", 25 }, dmgtype = DMG_SLASH, act = "melee", sound = snd and snd.attack or "Zombie.Attack", hit = snd and snd.hit or "Zombie.AttackHit", miss = snd and snd.miss or "Zombie.AttackMiss", hitfrac = 0.45, cooldown = 0 } end

DEFS = {
	npc_citizen = { model = citizen_model, hull = 0, hp = { "sk_citizen_health", 40 }, cls = 2, blood = 0, brain = "human", weapons = true, prof = 1, eye = 64, die = "npc_citizen.die", unarmed = "flee", ally = true },
	npc_alyx = { model = "models/alyx.mdl", hull = 0, hp = { "sk_alyx_health", 80 }, cls = 3, brain = "human", weapons = true, prof = 3, eye = 64, unarmed = "flee", ally = true },
	npc_barney = { model = "models/barney.mdl", hull = 0, hp = 80, cls = 3, brain = "human", weapons = true, prof = 2, eye = 64, unarmed = "flee", ally = true },
	npc_monk = { model = "models/monk.mdl", hull = 0, hp = 100, cls = 3, brain = "human", weapons = true, prof = 3, eye = 64, unarmed = "flee", ally = true },
	npc_kleiner = { model = "models/kleiner.mdl", hull = 0, hp = 8, cls = 3, brain = "human", weapons = true, eye = 64, unarmed = "flee", ally = true },
	npc_eli = { model = "models/eli.mdl", hull = 0, hp = 8, cls = 3, brain = "human", weapons = true, eye = 64, unarmed = "flee", ally = true },
	npc_mossman = { model = "models/mossman.mdl", hull = 0, hp = 8, cls = 3, brain = "human", weapons = true, eye = 64, unarmed = "flee", ally = true },
	npc_magnusson = { model = "models/magnusson.mdl", hull = 0, hp = 8, cls = 3, brain = "human", weapons = true, eye = 64, unarmed = "flee", ally = true },
	npc_breen = { model = "models/breen.mdl", hull = 0, hp = 8, cls = 0, brain = "human", weapons = true, eye = 64, unarmed = "flee" },
	npc_gman = { model = "models/gman.mdl", hull = 0, hp = 8, cls = 3, brain = "static", eye = 64 },
	npc_fisherman = { model = "models/lostcoast/fisherman/fisherman.mdl", hull = 0, hp = 8, cls = 3, brain = "human", weapons = true, eye = 64, unarmed = "flee", ally = true },
	npc_dog = { model = "models/dog.mdl", hull = 2, hp = 999, cls = 3, brain = "static", eye = 70, blood = 3 },
	npc_vortigaunt = { model = "models/vortigaunt.mdl", hull = 2, bounds = { -13, -13, 0, 13, 13, 72 }, hp = { "sk_vortigaunt_health", 100 }, cls = 18, blood = 2, brain = "human", eye = 64, ally = true, acts = { run_aim = { "ACT_RUN_AIM" }, walk_aim = { "ACT_WALK_AIM" } },
		melee = { range = 60, dmg = { "sk_vortigaunt_dmg_claw", 10 }, dmgtype = DMG_SLASH, act = "melee", sound = "NPC_Vortigaunt.Swing", hit = "NPC_Vortigaunt.Claw", hitfrac = 0.4, cooldown = 0.8 },
		-- A beam from each hand.
		zap = { min = 32, range = 1200, beams = 2, dmg = { "sk_vortigaunt_dmg_zap", 25 }, dmgtype = DMG_SHOCK, act = "zap", sound = "NPC_Vortigaunt.ZapPowerup", hit = "NPC_Vortigaunt.Shoot", hitfrac = 0.52, cooldown = 3 } },
	npc_combine_s = { model = "models/combine_soldier.mdl", hull = 0, hp = { "sk_combine_s_health", 50 }, cls = 9, brain = "human", weapons = true, prof = 2, eye = 64, unarmed = "melee",
		-- One blow after the other.
		melee = { range = 35, within = 64, swing = { one = true, len = 70, mins = { -16, -16, -18 }, maxs = { 16, 16, 18 } }, dmg = { "sk_combine_s_kick", 10 }, dmgtype = DMG_CLUB, act = "melee", hit = "NPC_Combine.WeaponBash", hitfrac = 0.48, cooldown = 0 } },
	npc_metropolice = { model = "models/police.mdl", hull = 0, hp = { "sk_metropolice_health", 40 }, cls = 14, brain = "human", weapons = true, prof = 1, eye = 64, unarmed = "flee", die = "NPC_MetroPolice.Die", pain = "NPC_MetroPolice.Pain", alert = "NPC_MetroPolice.Alert" }, -- it only strikes with a baton
	npc_zombie = { model = "models/zombie/classic.mdl", hull = 0, hp = { "sk_zombie_health", 50 }, cls = 19, blood = 5, brain = "human", eye = 64, snd = SND_ZOMBIE, norun = true, headcrab = { 1 }, melee = ZMELEE("sk_zombie_dmg_one_slash", 10) },
	npc_zombie_torso = { model = "models/zombie/classic_torso.mdl", hull = 3, hp = { "sk_zombie_health", 50 }, cls = 19, blood = 5, brain = "human", eye = 16, snd = SND_ZOMBIE, norun = true, headcrab = { 1 }, melee = ZMELEE("sk_zombie_dmg_one_slash", 10, 40) },
	npc_fastzombie = { model = "models/zombie/fast.mdl", hull = 0, hp = { "sk_fastzombie_health", 50 }, cls = 19, blood = 5, brain = "human", eye = 64, headcrab = { 1 },
		snd = { idle = "NPC_FastZombie.Idle", alert = "NPC_FastZombie.AlertNear", pain = "NPC_FastZombie.Pain", die = "NPC_FastZombie.Die" },
		melee = { range = 50, reach = 50, dmg = { "sk_fastzombie_dmg_slash", 3 }, dmgtype = DMG_SLASH, act = "melee", hit = "NPC_FastZombie.AttackHit", miss = "NPC_FastZombie.AttackMiss", hitfrac = 0.3, cooldown = 0 },
		leap = { min = 200, max = 300, running = true, dmg = 5, dmgtype = DMG_SLASH, act = "leap", sound = "NPC_FastZombie.LeapAttack", hit = "NPC_FastZombie.AttackHit", windup = 0.25, cooldown = 1.4, melee_after = 0.5, t = 0.6 } },
	npc_fastzombie_torso = { model = "models/zombie/fast_torso.mdl", hull = 3, hp = { "sk_fastzombie_health", 50 }, cls = 19, blood = 5, brain = "human", eye = 16, headcrab = { 1 },
		snd = { idle = "NPC_FastZombie.Idle", alert = "NPC_FastZombie.AlertNear", pain = "NPC_FastZombie.Pain", die = "NPC_FastZombie.Die" },
		melee = { range = 40, reach = 50, dmg = { "sk_fastzombie_dmg_slash", 3 }, dmgtype = DMG_SLASH, act = "melee", sound = "NPC_FastZombie.Attack", hit = "NPC_FastZombie.AttackHit", miss = "NPC_FastZombie.AttackMiss", hitfrac = 0.3, cooldown = 0 } },
	npc_poisonzombie = { model = "models/zombie/poison.mdl", hull = 0, hp = { "sk_zombie_poison_health", 175 }, cls = 19, blood = 5, brain = "human", eye = 64, norun = true, headcrab = { 1, 2, 3, 4 },
		snd = { idle = "NPC_PoisonZombie.Idle", alert = "NPC_PoisonZombie.Alert", pain = "NPC_PoisonZombie.Pain", die = "NPC_PoisonZombie.Die" },
		melee = { range = 70, reach = 70, dmg = { "sk_zombie_dmg_one_slash", 10 }, both = { "sk_zombie_dmg_both_slash", 25 }, dmgtype = DMG_SLASH, act = "melee", sound = "NPC_PoisonZombie.Attack", hit = "Zombie.AttackHit", miss = "Zombie.AttackMiss", hitfrac = 0.5, cooldown = 0 } },
	npc_zombine = { model = "models/zombie/zombie_soldier.mdl", fallback = "models/zombie/classic.mdl", hull = 0, hp = { "sk_zombie_soldier_health", 100 }, cls = 19, blood = 5, brain = "human", eye = 64, headcrab = { 1 },
		snd = { idle = "Zombine.Idle", alert = "Zombine.Alert", pain = "Zombine.Pain", die = "Zombine.Die" }, melee = ZMELEE("sk_zombie_dmg_one_slash", 15) },
	npc_headcrab = { model = "models/headcrabclassic.mdl", drowns = true, hull = 3, collision = 28, hp = { "sk_headcrab_health", 10 }, cls = 12, blood = 1, brain = "human", eye = 10,
		snd = { idle = "NPC_HeadCrab.Idle", alert = "NPC_HeadCrab.Alert", pain = "NPC_HeadCrab.Pain", die = "NPC_HeadCrab.Die" },
		leap = { crab = true, min = 48, max = 256, dmg = { "sk_headcrab_melee_dmg", 5 }, dmgtype = DMG_SLASH, act = "leap", sound = "NPC_Headcrab.Attack", hit = "NPC_HeadCrab.Bite", cooldown = 1.2 } },
	npc_headcrab_fast = { model = "models/headcrab.mdl", drowns = true, hull = 3, collision = 28, hp = { "sk_headcrab_fast_health", 10 }, cls = 12, blood = 1, brain = "human", eye = 10,
		snd = { idle = "NPC_FastHeadcrab.Idle", alert = "NPC_FastHeadcrab.Alert", pain = "NPC_FastHeadcrab.Pain", die = "NPC_FastHeadcrab.Die" },
		leap = { crab = true, min = 48, max = 256, dmg = { "sk_headcrab_melee_dmg", 5 }, dmgtype = DMG_SLASH, act = "leap", sound = "NPC_FastHeadcrab.Attack", hit = "NPC_FastHeadcrab.Bite", cooldown = 1.2 } },
	npc_headcrab_black = { model = "models/headcrabblack.mdl", drowns = true, hull = 3, collision = 28, hp = { "sk_headcrab_poison_health", 35 }, cls = 12, blood = 1, brain = "human", eye = 10,
		snd = { idle = "NPC_BlackHeadcrab.Idle", alert = "NPC_BlackHeadcrab.Alert", pain = "NPC_BlackHeadcrab.Pain", die = "NPC_BlackHeadcrab.Die" },
		leap = { crab = true, min = 48, max = 256, poison = true, dmg = { "sk_headcrab_melee_dmg", 5 }, dmgtype = DMG_SLASH, act = "leap", telegraph = "NPC_BlackHeadcrab.Telegraph", sound = "NPC_BlackHeadcrab.Attack", hit = "NPC_BlackHeadcrab.Bite", cooldown = 1.2 } },
	npc_antlion = { model = "models/antlion.mdl", hull = 5, collision = 31, hp = { "sk_antlion_health", 30 }, cls = 4, blood = 4, brain = "human", eye = 30, skins = 4,
		snd = { idle = "NPC_Antlion.Idle", pain = "NPC_Antlion.Pain", die = "NPC_Antlion.Pain" },
		melee = { range = 100, reach = 100, tall = 32, ahead = 0.5, dmg = { "sk_antlion_swipe_damage", 5 }, dmgtype = DMG_SLASH, act = "melee", sound = "NPC_Antlion.MeleeAttackSingle", hit = "NPC_Antlion.MeleeAttack", slays = "npc_combine_s", hitfrac = 0.45, cooldown = 0 },
		pounce = { reach = 64, tall = 32, min = 64, max = 175, ahead = 0.25, dmg = { "sk_antlion_swipe_damage", 5 }, dmgtype = DMG_SLASH, hit = "NPC_Antlion.MeleeAttack", slays = "npc_combine_s" } },
	npc_antlion_worker = { model = "models/antlion_worker.mdl", hull = 5, hp = { "sk_antlion_worker_health", 60 }, cls = 4, blood = 6, brain = "human", eye = 30,
		snd = { idle = "NPC_Antlion.Idle", pain = "NPC_Antlion.Pain", die = "NPC_Antlion.PoisonBurstExplode" },
		melee = { range = 100, reach = 100, tall = 32, ahead = 0.5, dmg = { "sk_antlion_swipe_damage", 5 }, dmgtype = DMG_SLASH, act = "melee", sound = "NPC_Antlion.MeleeAttackSingle", hit = "NPC_Antlion.MeleeAttack", slays = "npc_combine_s", hitfrac = 0.45, cooldown = 0 } },
	npc_antlionguard = { model = "models/antlion_guard.mdl", hull = 7, hp = { "sk_antlionguard_health", 500 }, cls = 4, blood = 4, brain = "human", eye = 80,
		snd = { idle = "NPC_AntlionGuard.GrowlIdle", alert = "NPC_AntlionGuard.Roar", pain = "NPC_AntlionGuard.Pain_Roar", die = "NPC_AntlionGuard.Die" },
		-- Two blows at once: the trace strikes what it meets, then the shove does.
		melee = { range = 90, within = 156, swing = { any = true, len = 156, mins = { -16, -16, -16 }, maxs = { 16, 16, 16 } }, first = DMG_SLASH, dmg = { "sk_antlionguard_dmg_shove", 10 }, others = 250, dmgtype = DMG_CLUB, act = "melee", hit = "NPC_AntlionGuard.Shove", hitfrac = 0.24, cooldown = 1, knock = 400, knockup = 150 } },
	npc_hunter = { model = "models/hunter.mdl", hull = 9, hp = { "sk_hunter_health", 210 }, cls = 25, blood = 1, brain = "human", eye = 80,
		snd = { idle = "NPC_Hunter.Idle", alert = "NPC_Hunter.Alert", pain = "NPC_Hunter.Pain", die = "NPC_Hunter.Death" },
		melee = { range = 80, reach = 80, dmg = { "sk_hunter_dmg_one_slash", 20 }, dmgtype = DMG_SLASH, act = "melee", vs_player = "ACT_HUNTER_MELEE_ATTACK1_VS_PLAYER", sound = "NPC_Hunter.MeleeAnnounce", hit = "NPC_Hunter.MeleeHit", hitfrac = 0.4, cooldown = 2 } },
	npc_stalker = { model = "models/stalker.mdl", hull = 0, hp = { "sk_stalker_health", 50 }, cls = 17, blood = 0, brain = "human", eye = 60,
		snd = { alert = "NPC_Stalker.Alert", pain = "NPC_Stalker.Pain", die = "NPC_Stalker.Die" },
		gun = { t = "beam", dmg = 3, rate = 0.15, burst = { 6, 12 }, rest = { 0.8, 1.5 }, spread = 0, sound = "NPC_Stalker.BurnFlesh", range = 600, dmgtype = DMG_BURN, clip = 1000, act = "ACT_RANGE_ATTACK1" } },
	npc_crow = { model = "models/crow.mdl", hull = 3, collision = 27, hp = { "sk_crow_health", 1 }, cls = 23, blood = 0, brain = "bird", acts = { fly = { "ACT_FLY" }, land = { "ACT_CROW_LAND", "ACT_LAND", "ACT_IDLE" } }, eye = 8, snd = { idle = "NPC_Crow.Idle", alert = "NPC_Crow.Alert", pain = "NPC_Crow.Pain", die = "NPC_Crow.Die" } },
	npc_pigeon = { model = "models/pigeon.mdl", hull = 3, collision = 27, hp = { "sk_crow_health", 1 }, cls = 23, blood = 0, brain = "bird", acts = { fly = { "ACT_FLY" }, land = { "ACT_CROW_LAND", "ACT_LAND", "ACT_IDLE" } }, eye = 8, snd = { idle = "NPC_Pigeon.Idle" } },
	npc_seagull = { model = "models/seagull.mdl", hull = 3, collision = 27, hp = { "sk_crow_health", 1 }, cls = 23, blood = 0, brain = "bird", acts = { fly = { "ACT_FLY" }, land = { "ACT_CROW_LAND", "ACT_LAND", "ACT_IDLE" } }, eye = 10, snd = { idle = "NPC_Seagull.Idle", pain = "NPC_Seagull.Pain" } },
	npc_manhack = { model = "models/manhack.mdl", hull = 6, collision = 0, movetype = 6, hp = { "sk_manhack_health", 25 }, cls = 13, blood = 3, brain = "manhack", eye = 0, fly = true, loop = "NPC_Manhack.EngineSound1", snd = { die = "NPC_Manhack.Die" },
		melee = { range = 24, dmg = { "sk_manhack_melee_dmg", 20 }, dmgtype = DMG_SLASH, hit = "NPC_Manhack.Slice", cooldown = 0.6 } },
	npc_cscanner = { model = "models/combine_scanner.mdl", hull = 6, movetype = 6, hp = { "sk_scanner_health", 30 }, cls = 16, blood = 3, brain = "scanner", eye = 0, fly = true, loop = "NPC_CScanner.FlyLoop", snd = { idle = "NPC_CScanner.Idle", alert = "NPC_CScanner.Alert", pain = "NPC_CScanner.Pain", die = "NPC_CScanner.Die" } },
	npc_clawscanner = { model = "models/shield_scanner.mdl", hull = 6, movetype = 6, hp = { "sk_scanner_health", 30 }, cls = 16, blood = 3, brain = "scanner", eye = 0, fly = true, loop = "NPC_CScanner.FlyLoop", snd = { idle = "NPC_CScanner.Idle", alert = "NPC_CScanner.Alert", pain = "NPC_CScanner.Pain", die = "NPC_CScanner.Die" } },
	npc_rollermine = { model = "models/roller.mdl", bounds = { -20, -20, -20, 20, 20, 20 }, vphys = true, vbounds = true, sflags = 80, hp = 0, nohealth = true, hull = 1, cls = 9, blood = 3, brain = "roller", eye = 12,
		melee = { range = 30, dmg = { "sk_rollermine_shock", 10 }, dmgtype = DMG_SHOCK, hit = "NPC_RollerMine.Shock", cooldown = 1, knock = 300, knockup = 150 } },
	npc_turret_floor = { model = "models/combine_turrets/floor_turret.mdl", bounds = { -12, -12, 0, 12, 12, 64 }, vphys = true, idlestart = true, hp = 100, cls = 9, blood = 3, brain = "turret", eye = 50,
		gun = { t = "turret", ammo = "Pistol", rate = 0.1, burst = { 6, 12 }, rest = { 0.1, 0.3 }, spread = 0.05, sound = "NPC_FloorTurret.ShotSounds", tracer = "AR2Tracer", range = 1200, clip = 1000 },
		acts = { open = { "ACT_FLOOR_TURRET_OPEN" }, openidle = { "ACT_FLOOR_TURRET_OPEN_IDLE" }, fire = { "ACT_FLOOR_TURRET_FIRE" }, close = { "ACT_FLOOR_TURRET_CLOSE" }, closed = { "ACT_FLOOR_TURRET_CLOSED_IDLE", "ACT_IDLE" } } },
	npc_turret_ceiling = { model = "models/combine_turrets/ceiling_turret.mdl", movetype = 0, bounds = { -32, -32, -50, 32, 32, 0 }, hp = 1000, cls = 9, blood = 3, brain = "static", eye = -30 },
	npc_combine_camera = { model = "models/combine_camera/combine_camera.mdl", movetype = 0, bounds = { -12, -12, -30, 12, 12, 0 }, hp = 50, cls = 15, blood = 3, brain = "static", eye = -20 },
	npc_barnacle = { model = "models/barnacle.mdl", movetype = 7, nogravity = true, nodrop = true, nostate = true, bounds = { -16, -16, -40, 16, 16, 0 }, hp = { "sk_barnacle_health", 35 }, cls = 5, blood = 1, brain = "static", eye = -10 },
	npc_antlion_grub = { model = "models/antlion_grub.mdl", bounds = { -16, -16, 0, 16, 16, 16 }, hp = 1, cls = 23, blood = 4, brain = "static", eye = 8 },
	npc_strider = { model = "models/combine_strider.mdl", bounds = { -64, -64, -500, 64, 64, 0 }, hp = { "sk_strider_health", 350 }, cls = 9, blood = 3, brain = "static", eye = -50, nogravity = true },
	npc_helicopter = { model = "models/combine_helicopter.mdl", movetype = 3, bounds = { -100, -100, -60, 100, 100, 60 }, hp = 600, cls = 10, blood = 3, brain = "static", eye = 0, fly = true },
	npc_combinegunship = { model = "models/gunship.mdl", movetype = 3, bounds = { -100, -100, -60, 100, 100, 60 }, hp = 600, cls = 10, blood = 3, brain = "static", eye = 0, fly = true },
	npc_combinedropship = { model = "models/combine_dropship.mdl", movetype = 3, bounds = { -200, -200, -100, 200, 200, 100 }, hp = 1000, cls = 9, blood = 3, brain = "static", eye = 0, fly = true },
	npc_bullseye = { hidden = true, bounds = { -16, -16, -16, 16, 16, 16 }, hp = 35, cls = 6, brain = "none", eye = 0, nogravity = true, movetype = 0, sflags = 16, takedamage = 2 },
}
-- The one that a poison zombie carries has a class of its own.
DEFS.npc_headcrab_poison = DEFS.npc_headcrab_black
DEFS.npc_zombine.melee.sound = nil
end
local SKIP = { npc_maker = true, npc_template_maker = true, npc_grenade_frag = true, npc_satchel = true, npc_tripmine = true, npc_launcher = true, npc_enemyfinder = true, npc_enemyfinder_combinecannon = true,
	npc_heli_avoidsphere = true, npc_heli_avoidbox = true, npc_heli_nobomb = true, npc_missiledefense = true, npc_spotlight = true, npc_puppet = true, npc_grenade_bugbait = true, npc_contactgrenade = true, npc_concussiongrenade = true }

local function kvget(kv, key)
	local v = kv[key]
	if v ~= nil then return v end
	key = key:lower()
	for k, x in pairs(kv) do if type(k) == "string" and k:lower() == key then return x end end
end

local function setprop(i, k, v) E.setnum(i, "prop:" .. k, v) end
local function setpropi(i, k, v) E.setint(i, "prop:" .. k, floor(v)) end

local function model_acts(m) if not m.__npcacts then m.__npcacts = {} end return m.__npcacts end
local function cands(st, key)
	if key:sub(1, 4) == "ACT_" then return { key } end
	local out = {}
	local d = st.def and st.def.acts and st.def.acts[key]
	if d then for _, n in ipairs(d) do out[#out + 1] = n end end
	local w = st.wtype and WACT[st.wtype]
	if w and w[key] then for _, n in ipairs(w[key]) do out[#out + 1] = n end end
	if key == "run" and st.def and st.def.norun then out[#out + 1] = "ACT_WALK" end
	for _, n in ipairs(BASEACT[key] or {}) do out[#out + 1] = n end
	return out
end
local function act_entry(st, key)
	local m = st.m
	if not m then return nil end
	local low = st.crouching and LOW[key] and act_entry(st, LOW[key])
	if low then return low end
	local cache = model_acts(m)
	local ck = (st.wtype or "") .. "|" .. ((st.def and st.def.norun and key == "run") and "nr" or "") .. key
	local e = cache[ck]
	if e == nil then
		e = false
		for _, n in ipairs(cands(st, key)) do
			local l = m.seqbyact[n:lower()]
			if l and #l > 0 then e = { list = l, name = n } break end
		end
		cache[ck] = e
	end
	return e or nil
end
local function pick(m, list)
	if #list == 1 then return list[1] end
	local total = 0
	for _, s in ipairs(list) do total = total + max(1, m.sequences[s + 1].weight or 1) end
	local r = random() * total
	for _, s in ipairs(list) do
		r = r - max(1, m.sequences[s + 1].weight or 1)
		if r <= 0 then return s end
	end
	return list[#list]
end

local function anim_of(e)
	local i = IDX[e]
	if not i or i < 0 then return nil end
	local st = ANIM[i]
	if st and st.e == e then return st end
	return nil
end
local function new_anim(e)
	local i = IDX[e]
	local st = { e = e, idx = i, seq = -1, cycle = 0, rate = 1, par = 0, posev = {}, m = minfo(e:GetModel() or "") }
	ANIM[i] = st
	return st
end
local function anim_get(e) return anim_of(e) or new_anim(e) end

local function set_seq(st, seq, reset)
	local i = st.idx
	if not st.m then return end
	if seq == nil or seq < 0 then return end
	if seq ~= st.seq or reset then
		st.seq = seq
		st.si = st.m.sequences[seq + 1]
		st.loops = st.si and st.si.looping and true or false
		st.cycle, st.anim_dt = 0, 0
		st.evc = -1
		st.seqdone = false
		st.par = (st.par + 1) % 8
		setpropi(i, "m_nSequence", seq)
		setpropi(i, "m_nNewSequenceParity", st.par)
		setpropi(i, "m_nResetEventsParity", st.par)
		setprop(i, "m_flCycle", 0)
		E.setint(i, "animtime", 0)
	end
end
local function set_rate(st, r)
	r = r or 1
	if st.rate ~= r then
		st.rate = r
		setprop(st.idx, "m_flPlaybackRate", r)
	end
end
local function play(st, key, force, rate)
	if st.lit then key = E.burning_act(st, key) end
	local own = st.def and st.def.translate -- the class may have its own animation for this one
	if own then key = own(st, key) end
	if st.actkey == key and not force and st.seq >= 0 and not (st.seqdone and st.si and not st.si.looping) then
		if rate then set_rate(st, rate) end
		return true
	end
	-- To walk or run, it stands up (CAI_BaseNPC::OnChangeActivity).
	if st.crouching and (key == "run" or key == "run_aim" or key == "walk") then E.posture(st, false) end
	local en = act_entry(st, key)
	if not en then return false end
	st.actkey = key
	st.actname = en.name
	set_seq(st, pick(st.m, en.list), true)
	set_rate(st, rate or 1)
	return true
end
local function has_act(st, key) return act_entry(st, key) ~= nil end
-- Crouch and Stand of CAI_BaseNPC, for those with CAP_DUCK. A crouched NPC sees from 40 units above the ground, shoots from
-- 36, and its next animation is a low one. Its box stays the same.
function E.posture(st, low)
	low = (low or st.force_low) and bit.band(st.caps or 0, 134217728) ~= 0 or false
	if not low then st.want_low = nil end
	if low == (st.crouching or false) then return end
	st.crouching, st.actkey = low, nil
	if low then st.eye_high, st.eye = st.eye, 40 else st.eye, st.eye_high = st.eye_high, nil end
	setprop(st.idx, "m_vecViewOffset[2]", st.eye)
end
-- Plays the gesture of an activity that only the model names, over the current animation. Returns how long it lasts.
function E.gesture(st, name)
	local en = act_entry(st, name)
	if not en then return 0 end
	local seq = pick(st.m, en.list)
	st.e:AddGestureSequence(seq)
	return st.e:SequenceDuration(seq)
end
-- Starts the animation that leads from the current one to `key` and returns how long it lasts; nil when the model has none.
function E.transition(st, key)
	local en = act_entry(st, key)
	local goal = en and en.list and en.list[1]
	if not goal or st.seq < 0 then return nil end
	local seq = st.e:FindTransitionSequence(st.seq, goal)
	if seq == goal and key ~= "idle" and st.si and (st.si.speed or 0) > 5 then
		-- After a run that no animation ends, it first comes to a stop.
		local stand = act_entry(st, "angry")
		seq = stand and st.e:FindTransitionSequence(stand.list[1], goal) or goal
	end
	if seq == goal or seq == st.seq or seq < 0 then return nil end
	st.actkey = nil
	set_seq(st, seq, true)
	set_rate(st, 1)
	return E.act_dur(st)
end
local function seq_dur(st)
	local si = st.si
	if not si or not si.duration or si.duration <= 0 then return 0.5 end
	return si.duration / max(0.05, st.rate or 1)
end
-- The time until an animation counts as over. When it does not loop, it is over as soon as it starts to fade out (CBaseAnimating::GetLastVisibleCycle).
function E.act_dur(st)
	local si = st.si
	return (max(seq_dur(st) - (si and not si.looping and si.fadeout or 0), 0))
end
-- The police take their pistol out for their first enemy (AE_METROPOLICE_DRAW_PISTOL).
function E.draw_pistol(st)
	if IsValid(st.undrawn) then st.undrawn:RemoveEffects(EF_NODRAW) end
	st.undrawn = nil
end
-- The clip of an NPC is full again. It never runs out of ammunition.
function E.fill_clip(st)
	st.clip, st.need_reload = st.wdef and st.wdef.clip or 30, false
	-- The next schedule is chosen before the conditions are gathered again.
	if st.conds then st.conds.COND_LOW_PRIMARY_AMMO, st.conds.COND_NO_PRIMARY_AMMO = false, false end
	if IsValid(st.weapon) then st.weapon:SetClip1(st.clip) end
end
E.RELOAD_SOUND = { weapon_pistol = "Weapon_Pistol.NPC_Reload", weapon_smg1 = "Weapon_SMG1.NPC_Reload", weapon_ar2 = "Weapon_AR2.NPC_Reload", weapon_shotgun = "Weapon_Shotgun.NPC_Reload", weapon_annabelle = "Weapon_Shotgun.NPC_Reload", weapon_alyxgun = "Weapon_Alyx_Gun.NPC_Reload" }
-- The animation says when the weapon clicks and when its clip is full: EVENT_WEAPON_RELOAD (both), EVENT_WEAPON_RELOAD_SOUND,
-- EVENT_WEAPON_RELOAD_FILL_CLIP, and COMBINE_AE_RELOAD (both) for the soldiers.
function E.reload_event(st, ev)
	local id = ev.event
	local both = id == 3015 or id == 2 and st.class == "npc_combine_s" and bit.band(ev.type or 0, 1024) == 0
	if both or id == 3017 then
		local s = IsValid(st.weapon) and E.RELOAD_SOUND[st.weapon:GetClass()]
		if s then st.e:EmitSound(s) end
	end
	if both or id == 3018 then E.fill_clip(st) end
end
-- The steps that other NPCs hear, and how far: those of zombies and antlions only.
E.STEPS = { AE_ZOMBIE_STEP_LEFT = 180, AE_ZOMBIE_STEP_RIGHT = 180, AE_ZOMBIE_SCUFF_LEFT = 180, AE_ZOMBIE_SCUFF_RIGHT = 180, AE_ZOMBIE_STARTSWAT = 180, AE_ZOMBIE_GET_UP = 180, AE_ANTLION_WALK_FOOTSTEP = 240 }
local function seq_events(st, si, a, b, wrapped)
	local evs = si.events
	if not evs then return end
	local e = st.e
	local t = SCRIPTED[st.idx] and TABLES[e]
	local h = t and t.HandleAnimEvent
	for k = 1, #evs do
		local ev = evs[k]
		local c = ev.cycle
		local hit
		if wrapped then hit = c > a or c <= b else hit = c > a and c <= b end
		if hit then
			local r
			if st.undrawn and ev.name == "AE_METROPOLICE_DRAW_PISTOL" then E.draw_pistol(st) end
			if h then r = call_ent(e, "HandleAnimEvent", ev.event, CurTime(), c, ev.type, ev.options) end
			if r ~= true and st.wdef then E.reload_event(st, ev) end
			local own = r ~= true and E.EVENTS[st.class]
			if own then own(st, ev) end
			local loud = r ~= true and E.STEPS[ev.name]
			if loud then __lemni_int.add_hint(1, E.npc_eye(e, st.idx) or e:EyePos(), loud, ev.name == "AE_ZOMBIE_GET_UP" and 3 or 0.5, e, 7) end -- SOUNDENT_CHANNEL_NPC_FOOTSTEP
			if r ~= true and ev.options ~= "" then
				if ev.event == 1100 then
					local inp, prm = string.match(ev.options, "^(%S+)%s*(.*)$")
					if inp then __lemni_accept_input(st.idx, inp, prm or "", e, e, true) end
				elseif ev.name == "AE_SV_PLAYSOUND" or ev.event == 1004 or ev.event == 1008 then
					e:EmitSound(ev.options)
				end
			end
		end
	end
end
-- The gestures of an NPC go on each time it thinks, and their events come with them (CBaseAnimatingOverlay). `LAYERED`: the
-- entities that got a gesture since they last had none.
E.LAYERED = {}
local LKEY = {}
for k = 0, 14 do local p = "anim:layer:" .. k .. ":" LKEY[k] = { seq = p .. "seq", cycle = p .. "cycle", rate = p .. "rate", done = p .. "lasteventcheck", over = p .. "finished", active = p .. "active" } end
function E.layers_think(st, dt)
	local i = st.idx
	if not E.LAYERED[i] then return end
	E.setnum(i, "anim:layersadvance", min(dt, 0.2))
	local any = false
	for k = 0, min(E.get(i, "anim:numlayers") or 0, 15) - 1 do
		local key = LKEY[k]
		if E.get(i, key.active) then
			any = true
			local si = st.m and st.m.sequences[(E.get(i, key.seq) or -1) + 1]
			local a, b = E.get(i, key.done) or 0, E.get(i, key.cycle) or 0
			-- A gesture is over as soon as it starts to fade out.
			if si and not si.looping and b >= 1 - (si.fadeout or 0) * (E.get(i, key.rate) or 1) / max(si.duration or 0, 0.1) then
				b = 1
				E.setnum(i, key.over, 1)
			end
			if si and a ~= b then
				E.setnum(i, key.done, b)
				if si.events then seq_events(st, si, a == 0 and -1 or a, b, b < a) end
			end
		end
	end
	if not any then E.LAYERED[i] = nil end
end
local function anim_tick(st, dt)
	local si = st.si
	if not si then return end
	do
		-- The legs follow the pace of the walk.
		local c = st.cycle + dt * (st.rate or 1) * (st.gait or 1) / ((si.duration and si.duration > 0) and si.duration or 0.1)
		if c - c ~= 0 then c = 0 end -- an addon set an infinite rate
		-- It is over as soon as it starts to fade out, and its last events come at that moment.
		local over = not si.looping and c > 1 - (si.fadeout or 0) * (st.rate or 1) / max(si.duration or 0, 0.1)
		if si.events and (st.rate or 1) > 0 then
			local a = st.evc or st.cycle
			if c >= 1 and si.looping then seq_events(st, si, a, c - floor(c), true)
			else seq_events(st, si, a, over and 1 or c, false) end
		end
		if c >= 1 then
			if si.looping then c = c - floor(c) else c = 1 end
			st.seqdone = true
		elseif over then
			st.seqdone = true
		elseif c < 0 then
			if si.looping then c = c - floor(c) else c = 0 end
		end
		st.evc = over and 1 or c
		if c ~= st.cycle then
			st.cycle = c
			setprop(st.idx, "m_flCycle", c)
			E.setint(st.idx, "animtime", 0)
		end
	end
end

-- Moves the NPC as its animation does from cycle `a` to cycle `b`, like CAI_BaseNPC::AutoMovement. False when the animation goes nowhere.
function E.auto_move(st, a, b)
	local si = st.si
	local mv = si and si.movements
	if not mv or #mv == 0 or si.frames <= 1 or a == b then return false end
	local ax, ay, az, aa = E.seq_move_at(si, a)
	local bx, by, bz, ba = E.seq_move_at(si, b)
	if b < a then
		local ex, ey, ez, ea = E.seq_move_at(si, 1)
		bx, by, bz, ba = bx + ex, by + ey, bz + ez, ba + ea
	end
	if ba ~= aa then
		st.yaw = normyaw(st.yaw + ba - aa)
		st.ideal_yaw = normyaw((st.ideal_yaw or st.yaw) + ba - aa)
		E.setvec(st.idx, "angles", st.pitch or 0, st.yaw, st.roll or 0)
	end
	local dx, dy = bx - ax, by - ay
	local dist = sqrt(dx * dx + dy * dy)
	local pos = st.e:GetPos()
	if st.fly then
		local way = V(dx, dy, bz - az)
		way:Rotate(A(0, st.yaw, 0))
		E.npc_set_pos(st, pos + way)
		return true
	end
	if dist < 0.01 then return true end
	local way = atan2(dy, dx) + rad(st.yaw)
	local np, ground = E.step_move(st, pos, V(cos(way), sin(way), 0), dist)
	if not np then return false end
	E.npc_set_pos(st, np)
	if ground then st.onground = true end
	return true
end

-- The cycles at which an animation strikes, from its events, or false: a fast zombie strikes twice in one attack. `hands`
-- says what each of them strikes with: LEFT, RIGHT, BOTH, HIT1, HIT2 or POUNCE.
function E.blows(si)
	local l = si.blows
	if l == nil then
		l = false
		local hands = {}
		for _, ev in ipairs(si.events or {}) do
			local n = ev.name or ""
			if n:find("_ATTACK_LEFT$") or n:find("_ATTACK_RIGHT$") or n:find("_ATTACK_BOTH$") or n:find("_MELEE_HIT%d$") or n:find("_MELEE_POUNCE$") or n:find("^AE_VORTIGAUNT_CLAW_") or n == "AE_VORTIGAUNT_KICK"
				or ev.event == 3001 then -- EVENT_WEAPON_MELEE_HIT, the crowbar and the baton
				l = l or {}
				l[#l + 1] = ev.cycle
				hands[ev.cycle] = n:match("_ATTACK_(%u+)$") or n:match("_MELEE_(%w+)$")
			end
		end
		if l then table.sort(l) l.hands = hands end
		si.blows = l
	end
	return l
end

local POSEPROP = {}
for k = 0, 23 do POSEPROP[k] = string.format("m_flPoseParameter.%03d", k) end
local function pose_index(m, name)
	local pi = m.__poseidx
	if not pi then
		pi = {}
		for i, p in ipairs(m.pose) do local k = p.name:lower() if pi[k] == nil then pi[k] = i - 1 end end
		m.__poseidx = pi
	end
	local v = pi[name]
	if v == nil then
		v = pi[name:lower()] or false
		pi[name] = v
	end
	return v or nil
end
local posef32 = __lemni_f32
local function posecalc(p, v)
	local s, e = p.start, p["end"]
	v = posef32(v)
	local lp = p.loop
	if lp then
		local wrap = (s + e) / 2 + lp / 2
		v = posef32(v - lp * floor((v + (lp - wrap)) / lp))
	end
	local span = posef32(e - s)
	local n = 0
	if span ~= 0 then n = max(min(posef32(posef32(v - s) / span), 1), 0) end
	return n, posef32(posef32(n * span) + s)
end
E.posecalc = posecalc
local function set_pose(st, name, val)
	local m = st.m
	if not m then return end
	local pi = type(name) == "number" and name or pose_index(m, name)
	if not pi then return end
	local p = m.pose[pi + 1]
	if not p then return end
	local n, g = posecalc(p, val)
	local raw = st.poseraw
	if not raw then raw = {} st.poseraw = raw end
	raw[pi] = g
	local old = st.posev[pi]
	if not old or abs(old - n) > 0.002 then
		st.posev[pi] = n
		setprop(st.idx, POSEPROP[pi] or string.format("m_flPoseParameter.%03d", pi), n)
	end
end

-- Like E.trace_result in entity.lua.
function E.hull_result(frac, ent, T)
	local bits = T[24]
	local ss, inside = bit.band(bits, 1) ~= 0, bit.band(bits, 2) ~= 0
	local on = ent > 0 and wrap(ent) or ent == 0 and game.GetWorld() or NULL
	return { StartSolid = ss, AllSolid = inside, Entity = on, Fraction = frac, HitPos = V(T[17], T[18], T[19]), HitNormal = V(T[20], T[21], T[22]) }
end

-- The traces of the NPCs themselves: util.TraceLine and util.TraceHull fill a table of 23 fields, of which these need few.
local function trace_hull(st, a, b, mn, mx)
	local run, T = E.trace_run, E.TRB
	if not run or not T then run, T = E.slow_run, E.SLOWT end
	T[0], T[1], T[2], T[3], T[4], T[5] = a.x, a.y, a.z, b.x, b.y, b.z
	mn, mx = mn or st.mins or vector_origin, mx or st.maxs or vector_origin
	T[6], T[7], T[8], T[9], T[10], T[11] = mn.x, mn.y, mn.z, mx.x, mx.y, mx.z
	local from = st.from -- a headcrab goes through the zombie it comes from
	if from and not valid(from.e) then st.from, from = nil, nil end
	local frac, ent = run(MASK_NPCSOLID, from or st.idx, 0)
	return E.hull_result(frac, ent, T)
end
E.LINE_FILTER = { 0, 0 }
-- Whether nothing stops this line, the NPC and the entity of index `other` aside.
function E.npc_line(st, a, b, mask, other)
	local fill, T = E.trace_fill, E.TRB
	if not fill or not T then fill, T = E.slow_fill, E.SLOWT end
	local f = E.LINE_FILTER
	f[1], f[2] = st.idx, other or -1
	return fill(a.x, a.y, a.z, b.x, b.y, b.z, 0, 0, 0, 0, 0, 0, mask, f, 0) >= 1 and bit.band(T[24], 1) == 0
end
-- What stops the sight between two points: nil for nothing, else the index of the entity (0 for the world). Entities that
-- hide nothing, characters first, do not count, nor do the entities `one` and `other`. `without` drops contents of the mask.
function E.sight_block(a, b, one, other, without)
	local fill, T = E.trace_fill, E.TRB
	if not fill or not T then fill, T = E.slow_fill, E.SLOWT end
	local f = E.LINE_FILTER
	f[1], f[2] = one, other or -1
	local mask = 33570881 -- MASK_BLOCKLOS_AND_NPCS
	if without then mask = bit.band(mask, bit.bnot(without)) end
	local frac, on = fill(a.x, a.y, a.z, b.x, b.y, b.z, 0, 0, 0, 0, 0, 0, mask, f, 4)
	if frac >= 1 and bit.band(T[24], 1) == 0 then return nil end
	return on or 0
end
-- Whether the entity `one` sees `c` from the point `eye` (FVisible in the code of Valve). The vehicle of a player shows its driver.
function E.sees(one, eye, c, without)
	if c:IsFlagSet(FL_NOTARGET or 128) then return false end
	local on = E.sight_block(eye, E.eye(c), one, IDX[c], without)
	if not on then return true end
	local car = on > 0 and c:IsPlayer() and c:GetVehicle()
	return car and IDX[car] == on or false
end
-- What a shot meets between two points: nil for nothing, else the index of the entity (0 for the world).
function E.shot_block(st, a, b, other)
	local fill, T = E.trace_fill, E.TRB
	if not fill or not T then fill, T = E.slow_fill, E.SLOWT end
	local f = E.LINE_FILTER
	f[1], f[2] = st.idx, other or -1
	local frac, on = fill(a.x, a.y, a.z, b.x, b.y, b.z, 0, 0, 0, 0, 0, 0, MASK_SHOT, f, 0)
	if frac >= 1 and bit.band(T[24], 1) == 0 then return nil end
	return on or 0
end

local function set_pos(st, p)
	E.setvec(st.idx, "origin", p.x, p.y, p.z)
end

-- Vectors put in this table are pointers for the JIT compiler. Those that only live in variables are three numbers each, which
-- it carries over at every branch (see E.trace_result): the walk of an NPC has more of them than there are registers.
E.HELD = {}
-- `way`: how far its waypoint is in that direction. It slides along an obstacle no further than in front of that point: with
-- somebody on its goal, it would go past on one side, then on the other, for ever.
local function step_move(st, pos, dir, dist, way)
	local sh = st.step or 18
	local up = V(0, 0, sh)
	local start = pos + up
	E.HELD[5] = start
	local tr = trace_hull(st, start, start + dir * dist)
	if tr.StartSolid then
		start = pos + V(0, 0, 1)
		tr = trace_hull(st, start, start + dir * dist)
		if tr.StartSolid then
			local blk = tr.Entity
			if IsValid(blk) and blk ~= game.GetWorld() then
				-- It may go through a player or an NPC whose box it is in, any way, but only get away from something else.
				local c = blk:WorldSpaceCenter() - (pos + V(0, 0, (st.maxs and st.maxs.z or 72) * 0.5))
				c.z = 0
				if not (blk:IsPlayer() or blk:IsNPC()) and c:LengthSqr() > 0.01 and dir:Dot(c:GetNormalized()) >= 0 then return nil end
				local ig = util.TraceHull({ start = start, endpos = start + dir * dist, mins = st.mins, maxs = st.maxs, filter = { st.e, blk }, mask = MASK_NPCSOLID })
				if not ig.StartSolid then
					local dn = util.TraceHull({ start = ig.HitPos, endpos = ig.HitPos - V(0, 0, sh * 2 + 2), mins = st.mins, maxs = st.maxs, filter = { st.e, blk }, mask = MASK_NPCSOLID })
					return dn.Fraction < 1 and dn.HitPos or ig.HitPos, dn.Fraction < 1, dist2d(ig.HitPos, start)
				end
			end
			return pos + dir * dist, true
		end
	end
	local endp = tr.HitPos
	if tr.Fraction < 1 then
		local n = tr.HitNormal
		local d2 = dir - n * dir:Dot(n)
		d2.z = 0
		local l = d2:Length()
		if l > 0.1 then
			d2 = d2 / l
			local side = dist * (1 - tr.Fraction)
			if way then side = min(side, way * l) end
			local tr2 = trace_hull(st, endp, endp + d2 * side)
			if not tr2.StartSolid then endp = tr2.HitPos end
		end
	end
	local moved = dist2d(endp, start)
	if moved < dist * 0.15 then return nil end
	local dn = trace_hull(st, endp, endp - V(0, 0, sh * 2 + 2))
	if dn.StartSolid then return nil end
	if dn.Fraction < 1 and dn.HitNormal.z >= 0.7 then
		-- A step ends 1/16 unit above what the hull touches (MOVE_HEIGHT_EPSILON): what an NPC then traces along the ground does not scrape it.
		local at = dn.HitPos
		at.z = at.z + 0.0625
		return at, true, moved
	end
	if not st.allowfall then
		local deep = trace_hull(st, endp, endp - V(0, 0, st.maxdrop or 160))
		if deep.Fraction >= 1 then return nil end
	end
	st.onground = false
	return endp - up, false, moved
end

E.step_move, E.npc_set_pos = step_move, set_pos

local function fly_step(st, pos, dir, dist)
	local tr = trace_hull(st, pos, pos + dir * dist)
	if tr.StartSolid then return pos + dir * dist end
	local endp = tr.HitPos
	if tr.Fraction < 1 then
		local n = tr.HitNormal
		local d2 = dir - n * dir:Dot(n)
		local l = d2:Length()
		if l > 0.1 then
			local tr2 = trace_hull(st, endp, endp + (d2 / l) * (dist * (1 - tr.Fraction)))
			if not tr2.StartSolid then endp = tr2.HitPos end
		end
	end
	return endp
end

local function alive(c)
	if not IsValid(c) then return false end
	if c:IsPlayer() then return c:Alive() end
	local st = NPCS[IDX[c]]
	if st and (st.dead or st.down) then return false end
	return c:GetLifeState() == 0
end

local function class_of(c)
	if c:IsPlayer() then return 1 end
	local st = NPCS[IDX[c]]
	if st then return st.cls end
	if c:IsNPC() then
		local t = TABLES[c]
		local mc = t and rawget(t, "m_iClass")
		if mc == nil and t then mc = t.m_iClass end
		if mc then return mc end
	end
	return 0
end

local function disp(st, c)
	local r = st.entrel[c]
	if r then return r[1], r[2] end
	local cls, them = c:GetClass(), class_of(c)
	r = them ~= 0 and st.classrel[cls] -- CLASS_NONE: a bot or an object is only hated for itself
	if r then return r[1], r[2] end
	if st.scripted then
		local d = call_ent(st.e, "GetRelationship", c)
		if type(d) == "number" then return d, 0 end
	end
	if st.hostile and c:IsPlayer() then return D_HT, 0 end
	return E.class_disp(st, them, cls), 0
end
-- default_disp only depends on the two classes and the two class names, so its results are kept.
E.DISPS = {}
function E.class_disp(st, them, theircls)
	local mine = E.DISPS[st.class or ""]
	if not mine then mine = {} E.DISPS[st.class or ""] = mine end
	local by = mine[theircls]
	if not by then by = {} mine[theircls] = by end
	local k = st.cls * 256 + them
	local d = by[k]
	if d == nil then d = default_disp(st.cls, them, st.class, theircls) by[k] = d end
	return d
end

local function emit(st, snd, lvl, ch)
	if type(snd) == "table" then snd = snd[random(#snd)] end
	if snd and snd ~= "" then st.e:EmitSound(snd, lvl or 75, 100, 1, ch or CHAN_VOICE) end
end
local function snd_of(st, k)
	local d = st.def
	if d[k] then return d[k] end
	return d.snd and d.snd[k]
end
local function voice(st, kind, lvl)
	if __lemni_npc_voice and __lemni_npc_voice(st, kind) then return end
	emit(st, snd_of(st, kind), lvl)
end

-- The eyes of people and of scripted NPCs follow the "eyes" attachment of the model (CAI_BaseActor in the code of Valve).
-- Its place comes from the pose of the sequence, read once for each eighth of it. Nil for the NPCs that see from a fixed height.
E.ACTORS = { npc_citizen = true, npc_metropolice = true, npc_alyx = true, npc_barney = true, npc_monk = true, npc_eli = true, npc_kleiner = true, npc_breen = true, npc_mossman = true, npc_gman = true, npc_magnusson = true, npc_vortigaunt = true, npc_dog = true }
E.EYE_POSES = setmetatable({}, { __mode = "k" })
function E.npc_eye(e, i)
	local st = NPCS[i]
	if not st or st.e ~= e or not st.m or not (st.scripted or E.ACTORS[st.class]) then return nil end
	local c = E.EYE_POSES[st.m]
	if not c then c = {} E.EYE_POSES[st.m] = c end
	local key = num(e, "prop:m_nSequence") * 8 + min(7, floor(num(e, "prop:m_flCycle") * 8))
	local v = c[key]
	if not v then
		local id = e:LookupAttachment("eyes")
		local at = id > 0 and e:GetAttachment(id)
		if not at then return nil end
		v = WorldToLocal(at.Pos, Angle(0, 0, 0), e:GetPos(), e:GetAngles()) / e:GetModelScale()
		c[key] = v
	end
	local p, y, s = e:GetPos(), rad(e:GetAngles().y), e:GetModelScale()
	local cy, sy = cos(y) * s, sin(y) * s
	return V(p.x + v.x * cy - v.y * sy, p.y + v.x * sy + v.y * cy, p.z + v.z * s)
end
-- The view offset of the model, when it has one.
function E.model_eye(st)
	local v = st.m and st.m.eye
	if not v then return end
	local x, y, z = v.x or v[1] or 0, v.y or v[2] or 0, v.z or v[3] or 0
	if x ~= 0 or y ~= 0 or z ~= 0 then st.eye = z end
end
local function eye_of(st)
	local v = E.npc_eye(st.e, st.idx)
	if v then return v end
	local p = st.e:GetPos()
	return V(p.x, p.y, p.z + (st.eye or 0))
end
local function center_of(c)
	local st = NPCS[IDX[c]]
	if st and st.e == c and st.mins then
		local p = c:GetPos()
		return V(p.x + (st.mins.x + st.maxs.x) * 0.5, p.y + (st.mins.y + st.maxs.y) * 0.5, p.z + (st.mins.z + st.maxs.z) * 0.5)
	end
	return c:WorldSpaceCenter()
end
local function target_pos(c)
	if c:IsPlayer() then local p = c:GetPos() return V(p.x, p.y, p.z + (c:Crouching() and 24 or 40)) end
	return center_of(c)
end
-- Where shots and blasts aim: BodyTarget in the code of Valve. For an NPC, halfway between the bottom of the chest and the
-- eyes; `noisy` takes a point at random between the two. Heights measured on stock for the classes that have their own.
E.AIM_Z = { npc_headcrab = 6, npc_headcrab_fast = 6, npc_headcrab_black = 6, npc_headcrab_poison = 6, npc_crow = 6, npc_pigeon = 6, npc_seagull = 6, npc_manhack = 0, npc_strider = -16 }
function E.body_target(c, noisy)
	local k = noisy and (random() + random()) * 0.5 or 0.5
	if c:IsPlayer() then
		local p = c:GetPos()
		if c:InVehicle() then return V(p.x, p.y, p.z + 40) end
		return p + (c:EyePos() - p) * (noisy and 0.7 + random() * 0.3 or 1)
	end
	local st = NPCS[IDX[c]]
	if not (st and st.e == c and st.mins) then return c:WorldSpaceCenter() end
	local at, class = center_of(c), st.class
	local z = c:GetPos().z
	if class == "npc_hunter" then
		-- The middle of its head.
		local r = noisy and k * 24 or 0
		return V(at.x + math.Rand(-r, r), at.y + math.Rand(-r, r), z + 83 + math.Rand(-r, r))
	end
	local fixed = E.AIM_Z[class]
	if fixed then at.z = z + fixed return at end
	at.z = z + (at.z - z) * 0.75
	if class == "npc_turret_floor" then at.z = at.z + (z + 52 - at.z) * k return at end
	return at + (eye_of(st) - at) * k
end
local function visible_from(st, eye, c) return E.sees(st.idx, eye, c) end

-- What is neither a player nor an NPC and has FL_OBJECT at its spawn, by index (CAI_SensedObjectsManager in the code of Valve):
-- the vehicles and the bots of addons ask for it. NPCs look at nothing else, not even at a bot without this flag.
E.OBJECTS = {}
-- What an NPC can see, with the position, class and class name of each: read once per tick for all the NPCs.
local CANDS, CANDS_T = { n = 0, x = {}, y = {}, z = {}, cls = {}, name = {}, idx = {} }, -1
function E.cand_add(c)
	local C = CANDS
	local n, p = C.n + 1, c:GetPos()
	C.n, C[n], C.idx[n] = n, c, IDX[c]
	C.x[n], C.y[n], C.z[n] = p.x, p.y, p.z
	C.cls[n], C.name[n] = class_of(c), c:GetClass()
end
local function candidates(now)
	if CANDS_T == now then return CANDS end
	CANDS_T = now
	local last = CANDS.n
	CANDS.n = 0
	local ignore_players = cvnum("ai_ignoreplayers", 0) ~= 0
	if not ignore_players then
		for _, p in ipairs(player.GetAll()) do
			if p:Alive() and not p:IsFlagSet(65536) then E.cand_add(p) end
		end
	end
	for _, st in pairs(NPCS) do
		if not st.dead and not st.def.hidden and valid(st.e) and not st.e:IsFlagSet(65536) then E.cand_add(st.e) end
	end
	for i, e in pairs(E.OBJECTS) do
		if not valid(e) then E.OBJECTS[i] = nil
		elseif e:IsFlagSet(67108864) and alive(e) then E.cand_add(e) end
	end
	for k = CANDS.n + 1, last do CANDS[k] = nil end
	return CANDS
end

local function squad_members(name)
	local s = SQUADS[name]
	local out = {}
	if not s then return out end
	for e in pairs(s) do
		if valid(e) and alive(e) then out[#out + 1] = e else s[e] = nil end
	end
	table.sort(out, function(a, b) return IDX[a] < IDX[b] end)
	return out
end

local remember
local function set_enemy(st, c, now, nosquad)
	if st.enemy == c then return end
	local had = IsValid(st.enemy)
	st.enemy = c
	if IsValid(c) then
		if st.npcstate ~= 4 then st.npcstate = 3 end
		remember(st, c, now).valid = now
		if not had and (now - (st.last_alert or -100)) > 6 then
			st.last_alert = now
			voice(st, "alert")
		end
		if st.scripted then call_ent(st.e, "OnCondition", 7) end
		if st.def.found then st.def.found(st, c) end
		if not nosquad and st.squad then
			for _, m in ipairs(squad_members(st.squad)) do
				local ms = NPCS[IDX[m]]
				if ms and ms ~= st and not IsValid(ms.enemy) then
					local d = disp(ms, c)
					if d == D_HT or d == D_FR then set_enemy(ms, c, now, true) end
				end
			end
		end
	end
end
remember = function(st, c, now)
	local m = st.mem[c]
	if not m then m = { first = now, last = now, pos = c:GetPos() } st.mem[c] = m end
	if now - m.last > 0.5 then m.reacquired = now end
	m.last = now
	m.pos = c:GetPos()
	m.seen, m.eluded = m.pos, nil
	return m
end
-- An NPC that finds no way to an entity remembers it for 3 seconds, or until that entity has moved by 120 units.
function E.no_way(st, c, secs)
	st.unreachable = st.unreachable or setmetatable({}, { __mode = "k" })
	st.unreachable[c] = { t = CurTime() + (secs or 3), pos = c:GetPos() }
end
function E.unreachable(st, c, now)
	local u = st.unreachable and st.unreachable[c]
	return u ~= nil and now < u.t and (not IsValid(c) or c:GetPos():DistToSqr(u.pos) < 120 * 120)
end
-- The NPC gives up its enemy, but stays alert.
function E.lose(st, now)
	st.enemy = NULL
	if st.npcstate ~= 4 then st.npcstate = 2 end
	st.alert_until = now + 5
end
-- For how many seconds an NPC still knows where an enemy is once it no longer sees it (SetFreeKnowledgeDuration); 1.75 for the others.
E.KNOWS = {
	npc_metropolice = 6, npc_zombie = 6, npc_zombie_torso = 6, npc_fastzombie = 6, npc_fastzombie_torso = 6, npc_poisonzombie = 6, npc_zombine = 6,
	npc_headcrab = 5, npc_headcrab_fast = 5, npc_headcrab_black = 5, npc_headcrab_poison = 5, npc_hunter = 10, npc_manhack = 30, npc_rollermine = 30, npc_antlionguard = 60,
}
-- What an NPC still knows of its enemies (CAI_Enemies::RefreshMemories), and whether its enemy got away: it is no longer
-- where the NPC last knew it to be. An enemy that got away is only chosen again once it is seen.
function E.recall(st, now)
	local knows, keeps = E.KNOWS[st.class] or 1.75, st.class == "npc_antlionguard" and 120 or 60
	for c, m in pairs(st.mem) do
		local ago = now - m.last
		if not IsValid(c) or ago > keeps and not m.unforgettable then st.mem[c] = nil
		elseif ago <= knows and not c:IsFlagSet(65536) then m.pos = c:GetPos() end -- FL_NOTARGET
	end
	local m = IsValid(st.enemy) and st.mem[st.enemy]
	-- A wide NPC stops further from its goal than 48 units.
	local near = st.nav_target == st.enemy and max(48, st.goal_tol or 0) or 48
	if m and now - m.last > 8 and (dist2d(m.pos, st.e:GetPos()) <= near or E.unreachable(st, st.enemy, now) and not st.e:VisibleVec(m.pos)) then m.eluded = true end
end

-- The field of view of each class, as the cosine of its half (m_flFieldOfView); 0.5 for the others.
E.FOV = {
	npc_combine_s = -0.2, npc_metropolice = -0.2, npc_citizen = 0.02, npc_alyx = 0.02, npc_barney = 0.02, npc_vortigaunt = 0.02, npc_fisherman = 0.02, npc_monk = -0.707,
	npc_zombie = 0.2, npc_zombie_torso = 0.2, npc_fastzombie = 0.2, npc_fastzombie_torso = 0.2, npc_poisonzombie = 0.2, npc_zombine = 0.2, npc_cscanner = 0.2, npc_clawscanner = 0.2,
	npc_antlion = -0.7, npc_antlion_worker = -0.7, npc_antlionguard = -0.4, npc_hunter = 0, npc_stalker = 0.1, npc_turret_floor = 0.4, npc_turret_ceiling = 0,
	npc_rollermine = -1, npc_manhack = -1, npc_crow = -1, npc_pigeon = -1, npc_seagull = -1, npc_ichthyosaur = -0.707,
}
E.SEEN, E.SCORES = {}, {}
-- Whether an NPC that sees `c` for the first time has had the time to react to it (GetReactionDelay). Zombies and headcrabs react at once.
function E.reacted(st, c, now)
	if st.cls == 19 or st.cls == 12 then return true end
	local m = st.mem[c]
	if not m.valid then m.valid = m.first + ((st.npcstate == 2 or st.npcstate == 3) and cvnum("ai_reaction_delay_alert", 0.1) or cvnum("ai_reaction_delay_idle", 0.3)) end
	return now >= m.valid
end
local function sense(st, now)
	if (st.thinkn or 99) < 2 then return end
	if now < (st.next_sense or 0) then return end
	st.next_sense = now + 0.2 + random() * 0.15
	local pos = st.e:GetPos()
	local px, py, pz = pos.x, pos.y, pos.z
	local fx, fy = cos(rad(st.yaw)), sin(rad(st.yaw))
	local look2, fovdot, scripted, hostile = st.lookdist * st.lookdist, st.fovdot, st.scripted, st.hostile
	local me, enemy = st.idx, IDX[st.enemy] or -1
	local mem, ignore, entrel, classrel, unreachable = st.mem, st.ignore, st.entrel, st.classrel, st.unreachable
	local hidden = st.hidden
	if not hidden then hidden = {} st.hidden = hidden end
	local C = candidates(now)
	local X, Y, Z, CI, NAME, CLS = C.x, C.y, C.z, C.idx, C.name, C.cls
	local L, S, n = E.SEEN, E.SCORES, 0
	for k = 1, C.n do
		local dx, dy, dz = X[k] - px, Y[k] - py, Z[k] - pz
		local flat = dx * dx + dy * dy
		local d2 = flat + dz * dz
		if d2 <= look2 and CI[k] ~= me then
			local c = C[k]
			local ok = d2 < 160 * 160 or flat < 1 or dx * fx + dy * fy >= fovdot * sqrt(flat)
			if not ok then
				-- It still knows of the enemies behind it, and turns to the nearest one in the open.
				local m = mem[c]
				ok = m ~= nil and not m.eluded
			end
			if ok and not ignore[c] then
				local r = entrel[c] or CLS[k] ~= 0 and classrel[NAME[k]]
				local d, pri
				if r then
					d, pri = r[1], r[2]
				else
					if scripted then
						d = call_ent(st.e, "GetRelationship", c)
						if type(d) ~= "number" then d = nil end
					end
					if not d then d = hostile and CLS[k] == 1 and c:IsPlayer() and D_HT or E.class_disp(st, CLS[k], NAME[k]) end
				end
				if d == D_HT or d == D_FR then
					-- One the NPC can reach, then the highest priority, then the nearest (BestEnemy in the code of Valve).
					local score = sqrt(d2) - (pri or 0) * 65536
					if unreachable and E.unreachable(st, c, now) then score = score + 1e12 end
					-- Those that something hid a moment ago come last, so that the four lines below end up reaching everybody.
					if (hidden[CI[k]] or 0) > now then score = score + 1e9 end
					n = n + 1
					L[n], S[n] = k, score
				end
			end
		end
	end
	-- At most four lines, from the best score on, until one is free. The current enemy always gets its own.
	local best
	if n > 0 then
		local eye = eye_of(st)
		local pending
		for k = 1, n do if CI[L[k]] == enemy then pending = k end end
		for _ = 1, min(n, 4) do
			local bk, bs = 1, S[1]
			for k = 2, n do if S[k] < bs then bk, bs = k, S[k] end end
			S[bk] = 1e300
			if bk == pending then pending = nil end
			local c = C[L[bk]]
			if valid(c) and visible_from(st, eye, c) then
				remember(st, c, now)
				if E.reacted(st, c, now) then best = c break end
			else hidden[CI[L[bk]]] = now + 0.75 end
		end
		if pending then
			local c = C[L[pending]]
			if valid(c) and visible_from(st, eye, c) then remember(st, c, now) best = best or E.reacted(st, c, now) and c or nil end
		end
	end
	-- An NPC keeps a living enemy as long as its schedule does not stop for a new one, but it chooses again as each schedule begins.
	local cur = st.brain == "sched" and st.cur
	if best and best ~= st.enemy and not (cur and cur.chosen and not cur.def.ints.COND_NEW_ENEMY and IsValid(st.enemy) and alive(st.enemy)) then set_enemy(st, best, now) end
	if cur then cur.chosen = true end
	E.recall(st, now)
	local en = st.enemy
	if IsValid(en) then
		local d = disp(st, en)
		local m = st.mem[en]
		if not alive(en) or (d ~= D_HT and d ~= D_FR) or not m or m.eluded then
			if not alive(en) then st.mem[en] = nil end
			E.lose(st, now)
		end
	elseif st.enemy ~= NULL then
		st.enemy = NULL
	end
end

local NAV = { CAPS = {
	npc_citizen = 1, npc_alyx = 1, npc_barney = 1, npc_monk = 1, npc_kleiner = 1, npc_eli = 1, npc_mossman = 1, npc_magnusson = 1, npc_breen = 1, npc_gman = 1, npc_fisherman = 1, npc_dog = 1,
	npc_vortigaunt = 1, npc_combine_s = 1, npc_metropolice = 1, npc_zombie = 1, npc_zombie_torso = 1, npc_fastzombie = 11, npc_fastzombie_torso = 1, npc_poisonzombie = 1, npc_zombine = 1,
	npc_headcrab = 1, npc_headcrab_fast = 1, npc_headcrab_black = 1, npc_headcrab_poison = 1, npc_antlion = 3 + 128, npc_antlion_worker = 3 + 128, npc_antlionguard = 1 + 128, npc_hunter = 1 + 128, npc_stalker = 1,
	npc_crow = 1 + 4, npc_pigeon = 1 + 4, npc_seagull = 1 + 4, npc_manhack = 4, npc_cscanner = 4, npc_clawscanner = 4, npc_rollermine = 1,
} }
local NAV_GROUND, NAV_JUMP, NAV_FLY, NAV_CLIMB = 0, 1, 2, 3
local WP_TO_DETOUR, WP_TO_NODE, WP_TO_GOAL = 1, 4, 8

function NAV.caps(st)
	if st.scripted then return st.caps or 0 end
	local c = NAV.CAPS[st.class]
	if c == nil then c = st.fly and 4 or 1 end
	if st.fly then c = bit.bor(c, 4) end
	return c
end

function NAV.hull(st)
	if st.scripted then return st.hull or 0 end
	local h = st.def and st.def.hull
	if h then return h end
	if st.def and st.def.brain == "bird" then return 3 end
	return 0
end

function NAV.p(st, target)
	local p = st.navp
	if not p then p = {} st.navp = p end
	local e = st.e
	local o = e:GetPos()
	p.idx = st.idx
	p.hull = NAV.hull(st)
	p.caps = NAV.caps(st)
	p.ox, p.oy, p.oz = o.x, o.y, o.z
	local mn, mx = st.mins or V(-13, -13, 0), st.maxs or V(13, 13, 72)
	p.minx, p.miny, p.minz, p.maxx, p.maxy, p.maxz = mn.x, mn.y, mn.z, mx.x, mx.y, mx.z
	p.vx, p.vy, p.vz = 0, 0, st.eye or 64
	p.step = st.step or 18
	p.gravity = cvnum("sv_gravity", 600)
	p.nav = st.fly and NAV_FLY or (st.climbing and NAV_CLIMB or NAV_GROUND)
	p.now = CurTime()
	p.class = st.class or ""
	p.name = e:GetName() or ""
	p.hintgroup = st.hintgroup or ""
	p.target = (target and IsValid(target)) and IDX[target] or -1
	p.tol = st.goal_tol or 24
	p.closeok = nil
	p.ignorestale = nil
	p.sx, p.sy, p.sz = nil, nil, nil
	return p
end

function __lemni_ai_giveway(me, ent)
	local ms = NPCS[me]
	local bs = NPCS[ent]
	if not ms or not bs then return false end
	local d = disp(bs, ms.e)
	return d == D_LI or d == D_NU
end

function NAV.wp_pos(w) return V(w.x, w.y, w.z) end

function NAV.build(st, pos, tol, target)
	local p = NAV.p(st, target)
	p.tol = tol
	-- As on stock, a straight way that something stops short of the goal does not count: the nodes come next. Only the birds and
	-- the machines, whose goals are our own, make do with it.
	p.closeok = st.brain ~= "sched" and not st.scripted
	local r = __lemni_ainet.route(p, pos.x, pos.y, pos.z)
	if not r or #r == 0 then return nil end
	return r
end

function NAV.path_dist(st)
	local r = st.route
	if not r then return 0 end
	local pos = st.e:GetPos()
	local d = 0
	local px, py, pz = pos.x, pos.y, pos.z
	for _, w in ipairs(r) do
		local dx, dy, dz = w.x - px, w.y - py, w.z - pz
		if w.nav == NAV_GROUND then d = d + sqrt(dx * dx + dy * dy) else d = d + sqrt(dx * dx + dy * dy + dz * dz) end
		px, py, pz = w.x, w.y, w.z
	end
	return d
end

function NAV.simplify(st, first)
	local r = st.route
	if not r or #r < 2 then return end
	local now = CurTime()
	local full = (st.next_simplify or 0) <= now
	if first and not full then full = true end
	if full then st.next_simplify = now + 0.5 end
	local p = NAV.p(st, st.nav_target)
	local nr = __lemni_ainet.simplify(p, r, full, first and true or false, 0)
	if nr then st.route = nr end
end

local function move_to(st, pos, run, tol, target)
	local now = CurTime()
	if st.scripted and bit.band(st.caps or 0, 1 + 2 + 4 + 8) == 0 then return false end
	run = run and true or false
	-- To the exact point, as on stock: the tolerance counts for somebody to reach, or when something stands on the goal (see NAV.avoid).
	st.exact = target == nil
	if st.goal and st.moving and st.route and #st.route > 0 then
		if st.goal:DistToSqr(pos) < 16 and st.run == run then st.goal_tol = tol or st.goal_tol return true end
		if st.goal:DistToSqr(pos) < 128 * 128 and now < (st.next_repath or 0) then
			st.goal = V(pos.x, pos.y, pos.z)
			local last = st.route[#st.route]
			if bit.band(last.flags, WP_TO_GOAL) ~= 0 then last.x, last.y, last.z = pos.x, pos.y, pos.z end
			st.run = run
			st.goal_tol = tol or st.goal_tol
			return true
		end
	end
	if st.failed and st.fail_goal and st.fail_goal:DistToSqr(pos) < 4096 and now < (st.next_route_try or 0) then return false end
	st.goal_tol = tol or ((st.maxs and st.mins) and (st.maxs.x - st.mins.x) * 2) or 52
	local r = NAV.build(st, pos, st.goal_tol, target)
	st.next_repath = now + 0.5
	st.run = run
	st.nav_target = target
	if not r then
		st.route = nil
		st.moving = false
		st.goal = nil
		st.failed = true
		st.fail_goal = V(pos.x, pos.y, pos.z)
		st.next_route_try = now + 1
		st.arrived = false
		E.setint(st.idx, "prop:m_bIsMoving", 0)
		return false
	end
	st.route = r
	st.route_built = now
	st.goal = V(pos.x, pos.y, pos.z)
	st.moving = true
	st.arrived = false
	st.failed = false
	st.fail_goal = nil
	st.blocked = 0
	st.npc_wait = nil
	st.next_side, st.next_dodge, st.dodge = nil, nil, nil
	st.refinds = 0
	st.prog_d = 1e9
	st.prog_t = now
	NAV.simplify(st, true)
	return true
end
local function stop_move(st)
	st.moving = false
	st.goal = nil
	st.route = nil
	st.detour = nil
	st.climbing = nil
	st.pace, st.gait, st.pace_x, st.front, st.probe_t, st.moveyaw = nil, nil, nil, nil, nil, nil
	if st.vel and not st.kick then st.vel.x, st.vel.y = 0, 0 end
	E.setint(st.idx, "prop:m_bIsMoving", 0)
end
local function face(st, p) st.ideal_yaw = yawto(st.e:GetPos(), p) end
local function facing(st, p, tol) return abs(normyaw(yawto(st.e:GetPos(), p) - st.yaw)) <= (tol or 15) end

local function move_speed(st)
	local si = st.si
	local sp = st.moveyaw and st.aimspeed or si and si.speed or 0
	-- The speed of a player model comes from its move_x and move_y.
	if sp < 5 and st.scripted and st.moving and si then
		local now = CurTime()
		if now >= (st.blend_t or 0) or st.blend_seq ~= st.seq then
			local gs = st.e:GetSequenceGroundSpeed(st.seq)
			-- They are still at 0 when it leaves: the last speed of this animation.
			if gs >= 5 then si.blend_speed = gs else gs = si.blend_speed end
			st.blend, st.blend_t, st.blend_seq = gs, now + 0.1, st.seq
		end
		sp = st.blend or 0
	end
	if sp < 5 then
		if st.fly then sp = st.def.flyspeed or 250 else sp = st.run and (st.def.runspeed or 190) or (st.def.walkspeed or 80) end
	end
	return sp * (st.rate or 1)
end

-- How far an NPC goes along its route in `dt`, as CAI_BlendedMotor in the code of Valve: it gains and loses its full speed + 50
-- per second, and slows down before corners, hills, whatever stands in its way and the end of the route.
E.PLAIN_MOTOR = { npc_headcrab = true, npc_headcrab_fast = true, npc_headcrab_black = true, npc_headcrab_poison = true, npc_crow = true, npc_pigeon = true, npc_seagull = true, npc_stalker = true, npc_dog = true }
function E.pace(st, pos, dir, dist, dt, now)
	local full = move_speed(st)
	if E.PLAIN_MOTOR[st.class] then return full * dt end
	local acc, cur = full + 50, st.pace or 0
	-- The part of its speed that a slope leaves, from the last two tenths of a second.
	if now >= (st.hill_t or 0) then
		local x, y, z = st.hx2, st.hy2, st.hz2
		if x and now < st.hill_t + 0.1 then
			local d, h = sqrt((pos.x - x) ^ 2 + (pos.y - y) ^ 2), pos.z - z
			local k = d > 0 and min(max(1.1 - abs(h) / d, h > 0 and 0.5 or 0.8), 1) or 1
			local o = st.hill or 1
			st.hill = k < o and o * 0.2 + k * 0.8 or (o + k) * 0.5
		else
			st.hill, st.hx1 = 1, nil
		end
		st.hx2, st.hy2, st.hz2 = st.hx1 or pos.x, st.hy1 or pos.y, st.hz1 or pos.z
		st.hx1, st.hy1, st.hz1 = pos.x, pos.y, pos.z
		st.hill_t = now + 0.1
	end
	local top = full * (st.hill or 1)
	if st.pace_x then
		local dot = dir.x * st.pace_x + dir.y * st.pace_y
		if dot < 1 then cur = cur * max(dot, 0) end
	end
	st.pace_x, st.pace_y = dir.x, dir.y
	local want, d, x, y, R = top, dist, dir.x, dir.y, st.route
	-- Somebody or something in front: it could stop there.
	if now >= (st.probe_t or 0) then
		local far = min(max(full, 32), 120)
		if #R == 1 then far = min(far, dist) end
		local up = V(0, 0, st.step or 18)
		local tr = trace_hull(st, pos + up, pos + up + dir * far)
		local on = tr.Fraction < 1 and not tr.StartSolid and tr.Entity
		st.front = on and on ~= st.nav_target and (IsValid(on) or tr.HitNormal.z < 0.7) and tr.Fraction * far + 16 or nil
		st.probe_t = now + (st.front and 0.1 or 0.25)
		if st.front and IsValid(on) and now >= (st.next_dodge or 0) then st.dodge, st.next_dodge = true, now + 0.5 end
	end
	if st.front then want = min(want, sqrt(1 + 2 * acc * max(st.front, 0))) end
	for i = 1, #R do
		if want * want <= 2 * acc * d then break end
		local w, n, v, l = R[i], R[i + 1], 0, 0
		if n and n.nav == NAV_JUMP then break end
		if n and n.nav == NAV_GROUND then
			local nx, ny = n.x - w.x, n.y - w.y
			l = sqrt(nx * nx + ny * ny)
			if l < 1 then v = top else
				nx, ny = nx / l, ny / l
				v = top * min(max(x * nx + y * ny + 0.2, 0), 1)
				x, y = nx, ny
			end
		end
		want = min(want, sqrt(v * v + 2 * acc * d))
		d = d + l
	end
	cur = min(cur, want)
	local new = min(cur + acc * dt, want)
	st.pace, st.gait = new, full > 0 and max(new / full, 0.2) or nil
	local go = max((cur + new) * 0.5, 5) * dt
	if st.front then st.front = st.front - go end
	return go
end

-- Whether an NPC that moves keeps its body turned to its enemy. Those that aim do, and for 0.8 seconds after they stop aiming.
-- Hunters and antlions do when they run less than 512 units from it. The animation needs legs that can go another way.
E.WATCHERS = { npc_hunter = true, npc_antlion = true, npc_antlion_worker = true, npc_antlionguard = true }
function E.looks_at_enemy(st, pos, now, aim)
	if not IsValid(st.enemy) or not (st.si and st.si.moveyaw) then return false end
	if aim and not st.moveshoot_off then st.look_until = now + 0.8 return true end
	if now < (st.look_until or 0) then return true end
	if not E.WATCHERS[st.class] then return false end
	local m = st.mem[st.enemy]
	return m ~= nil and (st.cur ~= nil and st.cur.name == "SCHED_HUNTER_CHANGE_POSITION" or st.run and m.pos:DistToSqr(pos) < 512 * 512)
end

-- How fast each class turns, in degrees per tenth of a second (MaxYawSpeed in the code of Valve): standing, running, walking,
-- with the animation of a turn, and striking.
E.YAW = { npc_combine_s = { 35, 15, 25, 45, 35 }, npc_metropolice = { 45, 15, 25, 120, 45 }, npc_fastzombie = { 25, 160, 25, 120, 20 }, npc_headcrab = { 30, 20, 20, 15, 30 },
	npc_headcrab_fast = { 120, 150, 150, 120, 120 }, npc_headcrab_black = { 30, 10, 10, 30, 30 }, npc_antlion = { 32, 32, 16, 32, 32 }, npc_antlionguard = { 20, 20, 20, 40, 0 },
	npc_hunter = { 35, 35, 15, 45, 35 }, npc_vortigaunt = { 35, 45, 35, 35, 35 } }
E.YAW.npc_fastzombie_torso, E.YAW.npc_antlion_worker, E.YAW.npc_headcrab_poison = E.YAW.npc_fastzombie, E.YAW.npc_antlion, E.YAW.npc_headcrab_black
for _, c in ipairs({ "npc_citizen", "npc_alyx", "npc_barney", "npc_monk", "npc_kleiner", "npc_eli", "npc_mossman", "npc_magnusson", "npc_breen", "npc_fisherman", "npc_zombie", "npc_zombie_torso", "npc_poisonzombie", "npc_zombine" }) do E.YAW[c] = { 45, 15, 15, 45, 45 } end
function E.yaw_speed(st)
	local y = E.YAW[st.class]
	if not y then return 45 end
	local own = st.def.turning and st.def.turning(st)
	if own then return own end
	if st.attack then return y[5] end
	if st.class == "npc_antlionguard" and IsValid(st.enemy) and not st.enemy:IsPlayer() then return 16 end
	return st.moving and (st.run and y[2] or y[3]) or st.ts and st.ts.turn and y[4] or y[1]
end
local function face_tick(st, dt)
	local d = normyaw((st.ideal_yaw or st.yaw) - st.yaw)
	if abs(d) < 0.01 then return end
	local mx = (st.yawspeed or E.yaw_speed(st)) * 10 * min(dt, 0.2)
	st.yaw = normyaw(st.yaw + max(min(d, mx), -mx))
	if not st.body then E.setvec(st.idx, "angles", st.pitch or 0, st.yaw, st.roll or 0) end
end

local function arrive(st)
	stop_move(st)
	st.arrived = true
end

function NAV.fail(st)
	stop_move(st)
	st.failed = true
end

function NAV.refind(st)
	local now = CurTime()
	st.refinds = (st.refinds or 0) + 1
	if st.refinds > 3 or not st.goal then NAV.fail(st) return false end
	local w = st.route and st.route[1]
	local prev = st.last_node
	if w and w.node and w.node >= 0 and prev and prev >= 0 and prev ~= w.node then __lemni_ainet.mark_stale(prev, w.node, now) end
	local goal, tol, target, run = st.goal, st.goal_tol, st.nav_target, st.run
	local r = NAV.build(st, goal, tol, target)
	if not r then NAV.fail(st) return false end
	st.route = r
	st.blocked = 0
	NAV.simplify(st, true)
	return true
end

NAV.BRUSHES = 147467 -- MASK_NPCSOLID_BRUSHONLY
-- What an NPC does about something in its way to the waypoint `w`: true if its route goes on. `ahead`: it sees it, and is not against it yet.
function NAV.avoid(st, w, pos, ahead)
	local p = NAV.p(st, st.nav_target)
	local wpos = NAV.wp_pos(w)
	local mt = __lemni_ainet.move_limit(p, NAV_GROUND, pos.x, pos.y, pos.z, wpos.x, wpos.y, wpos.z, MASK_NPCSOLID, p.target)
	if mt.ok then return true end
	if not ahead then st.blocker = mt.blocker > 0 and Entity(mt.blocker) or nil end
	local last = #st.route == 1
	local tol = last and (st.goal_tol or 24) or ((st.maxs.x - st.mins.x) * 0.5)
	if mt.total < 48 and mt.obstructed < tol then
		if ahead then return true end
		if last then arrive(st) else table.remove(st.route, 1) end
		return true
	end
	if mt.vehicle and mt.blocker > 0 then
		local r = __lemni_ainet.obb_route(p, pos.x, pos.y, pos.z, st.goal.x, st.goal.y, st.goal.z, mt.blocker, NAV_GROUND)
		local pre
		if not r then
			local back = pos - wpos
			back.z = 0
			back:Normalize()
			local width = st.maxs.x - st.mins.x
			local bp = pos + back * width
			local bt = __lemni_ainet.move_limit(p, NAV_GROUND, pos.x, pos.y, pos.z, bp.x, bp.y, bp.z, MASK_NPCSOLID, p.target, 100, 1)
			if bt.ok then
				pre = { x = bt.x, y = bt.y, z = bt.z, nav = NAV_GROUND, flags = WP_TO_DETOUR, node = -1, yaw = 0 }
				p.ox, p.oy, p.oz = bt.x, bt.y, bt.z
				r = __lemni_ainet.obb_route(p, bt.x, bt.y, bt.z, st.goal.x, st.goal.y, st.goal.z, mt.blocker, NAV_GROUND)
				p.ox, p.oy, p.oz = pos.x, pos.y, pos.z
			end
		end
		if r then
			for k = #r, 1, -1 do table.insert(st.route, 1, r[k]) end
			if pre then table.insert(st.route, 1, pre) end
			return true
		end
	end
	if mt.npc and mt.moving then
		if ahead then return true end
		st.npc_wait = st.npc_wait or (CurTime() + 1)
		if CurTime() < st.npc_wait then return true end
	end
	st.npc_wait = nil
	local dist, width = mt.total - mt.obstructed, st.maxs.x - st.mins.x
	if ahead or CurTime() - (st.last_tri or 0) > 0.5 then
		if not ahead then st.last_tri = CurTime() end
		local start = pos
		local pre
		if dist < width * 0.5 then
			local back = (pos - wpos)
			back.z = 0
			back:Normalize()
			local bp = pos + back * width
			local bt = __lemni_ainet.move_limit(p, NAV_GROUND, pos.x, pos.y, pos.z, bp.x, bp.y, bp.z, MASK_NPCSOLID, p.target, 100, 1)
			if bt.ok then start = V(bt.x, bt.y, bt.z) pre = { x = bt.x, y = bt.y, z = bt.z, nav = NAV_GROUND, flags = WP_TO_DETOUR, node = -1, yaw = 0 } end
		end
		-- To a point of the way behind the obstacle: farther than 384 units, triangulate finds nothing, as on stock.
		local to, far = wpos, wpos - start
		if far:LengthSqr() > 256 * 256 then to = start + far:GetNormalized() * 256 end
		local r = __lemni_ainet.triangulate(p, start.x, start.y, start.z, to.x, to.y, to.z, dist, NAV_GROUND)
		if r then
			table.insert(st.route, 1, r[1])
			if pre then table.insert(st.route, 1, pre) end
			return true
		end
	end
	-- Against it, and no such way: two widths to one side along it, if only somebody or something that moves is between there and
	-- the waypoint (OnInsufficientStopDist in the code of Valve).
	if dist < width * 0.5 and CurTime() >= (st.next_side or 0) then
		st.next_side = CurTime() + 5
		local dir, n = wpos - pos, V(mt.nx, mt.ny, 0)
		if n:LengthSqr() < 0.01 then n = V(dir.x, dir.y, 0) end
		n:Normalize()
		local side = V(-n.y, n.x, 0)
		if side:Dot(dir) < 0 then side = side * -1 end
		for k = 2, -2, -4 do
			local to = pos + side * (width * k)
			local a = __lemni_ainet.move_limit(p, NAV_GROUND, pos.x, pos.y, pos.z, to.x, to.y, to.z, MASK_NPCSOLID)
			if a.ok and __lemni_ainet.move_limit(p, NAV_GROUND, a.x, a.y, a.z, wpos.x, wpos.y, wpos.z, NAV.BRUSHES).ok then
				table.insert(st.route, 1, { x = a.x, y = a.y, z = a.z, nav = NAV_GROUND, flags = WP_TO_DETOUR, node = -1, yaw = 0 })
				return true
			end
		end
	end
	return false
end

function NAV.start_jump(st, w, pos)
	local p = NAV.p(st, st.nav_target)
	local mt = __lemni_ainet.move_limit(p, NAV_JUMP, pos.x, pos.y, pos.z, w.x, w.y, w.z, MASK_NPCSOLID, -1)
	if not mt.ok then return false end
	st.navjump = { vel = V(mt.jx, mt.jy, mt.jz), t0 = CurTime(), dest = NAV.wp_pos(w) }
	st.onground = false
	play(st, has_act(st, "ACT_JUMP") and "ACT_JUMP" or "ACT_GLIDE", true)
	return true
end

function NAV.jump_tick(st, now, dt)
	local J = st.navjump
	local pos = st.e:GetPos()
	J.vel.z = J.vel.z - cvnum("sv_gravity", 600) * dt
	local np = pos + J.vel * dt
	local tr = trace_hull(st, pos, np)
	set_pos(st, tr.HitPos)
	if st.seqdone and has_act(st, "ACT_GLIDE") then play(st, "ACT_GLIDE") end
	local landed = (tr.Fraction < 1 and tr.HitNormal.z >= 0.7) or tr.StartSolid
	if landed or now - J.t0 > 3 then
		st.navjump = nil
		st.onground = true
		st.vz = 0
		if has_act(st, "ACT_LAND") then play(st, "ACT_LAND", true) st.land_until = now + seq_dur(st) end
		if st.route and st.route[1] and st.route[1].nav == NAV_JUMP then
			st.last_node = st.route[1].node
			table.remove(st.route, 1)
		end
		if st.route and #st.route == 0 then arrive(st) end
	elseif tr.Fraction < 1 then
		J.vel.x, J.vel.y = 0, 0
	end
end

function NAV.climb_tick(st, w, pos, dt)
	local wpos = NAV.wp_pos(w)
	local to = wpos - pos
	local dist = to:Length()
	local sp = (st.def and st.def.climbspeed) or 100
	local up = to.z >= 0
	play(st, up and "ACT_CLIMB_UP" or "ACT_CLIMB_DOWN")
	st.climbing = true
	if dist <= sp * dt + 0.1 then
		set_pos(st, wpos)
		st.last_node = w.node
		table.remove(st.route, 1)
		local nx = st.route[1]
		if not nx or nx.nav ~= NAV_CLIMB then
			st.climbing = nil
			if has_act(st, "ACT_CLIMB_DISMOUNT") then play(st, "ACT_CLIMB_DISMOUNT", true) end
		end
		if #st.route == 0 then arrive(st) end
		return
	end
	set_pos(st, pos + to / dist * sp * dt)
	if math.abs(to.x) + math.abs(to.y) > 0.5 then st.ideal_yaw = deg(atan2(to.y, to.x)) end
	if w.yaw and w.yaw ~= 0 then st.ideal_yaw = w.yaw end
end

-- The two hooks by which a scripted NPC moves and turns itself, ten times per second as on stock. True stops the default behaviour.
function E.override_move(st, now)
	if now < (st.next_om or 0) then return st.own_move end
	st.own_move = call_ent(st.e, "OverrideMove", st.next_om and min(now - st.next_om + 0.1, 0.2) or 0.1) == true
	st.next_om = now + 0.1
	return st.own_move
end
function E.move_facing(st, now, w, dir, dist)
	if now < (st.next_omf or 0) and st.moving then return st.own_facing end
	local t = TABLES[st.e]
	if not t or not t.OverrideMoveFacing then return false end
	local speed = move_speed(st)
	local go = V(dir.x, dir.y, dir.z)
	st.own_facing = call_ent(st.e, "OverrideMoveFacing", 0.1, {
		dir = go, facing = V(dir.x, dir.y, dir.z), target = V(w.x, w.y, w.z), maxDist = dist, expectedDist = min(speed * 0.1, dist), speed = speed,
		navType = st.fly and 2 or 0, flags = #st.route == 1 and 1 or 0, hasTraced = true, moveTarget = IsValid(st.nav_target) and st.nav_target or NULL,
	}) == true
	st.next_omf = now + 0.1
	return st.own_facing
end

-- On stock an NPC moves when it thinks, by a step of a tenth of a second, and the server sends the places in between at each
-- tick. So does this one: it goes from `a` to `b` in `n` ticks. `done`: it arrives at the end.
function E.glide(st, a, b, n, done)
	local g = st.glider
	if not g then g = {} st.glider = g end
	g.x, g.y, g.z, g.dx, g.dy, g.dz = a.x, a.y, a.z, (b.x - a.x) / n, (b.y - a.y) / n, (b.z - a.z) / n
	g.k, g.n, g.done, st.glide = 0, n, done, g
	E.glide_tick(st)
end
function E.glide_tick(st)
	local g = st.glide
	local k = g.k
	if k > 0 then
		local p = st.e:GetPos()
		-- It was put elsewhere, or stopped on its way.
		if not st.moving or abs(p.x - g.x - g.dx * k) > 0.05 or abs(p.y - g.y - g.dy * k) > 0.05 or abs(p.z - g.z - g.dz * k) > 0.05 then st.glide = nil return end
	end
	k = k + 1
	g.k = k
	E.setvec(st.idx, "origin", g.x + g.dx * k, g.y + g.dy * k, g.z + g.dz * k)
	if k >= g.n then
		st.glide = nil
		if g.done then arrive(st) end
	end
end
E.TICK = engine.TickInterval and engine.TickInterval() or 0.015
-- In how many ticks it covers its next step: those left before it thinks again. Nil when it does not walk on the ground.
function E.glide_ticks(st, now)
	local w = st.route and st.route[1]
	if not (st.moving and w and w.nav == NAV_GROUND and st.onground) or st.pvel or st.climbing or st.navjump then return nil end
	return max(1, min(math.ceil((st.next_think - now) / E.TICK - 0.01), math.ceil(0.1 / E.TICK - 0.01)))
end
-- A long step goes by pieces, as on stock (LOCAL_STEP_SIZE): over stairs, each piece climbs its own.
local function walk(st, pos, dir, dist, way)
	local n = math.ceil(dist / 16)
	if n <= 1 then return step_move(st, pos, dir, dist, way) end
	local x, y = pos.x + dir.x * way, pos.y + dir.y * way
	local part, at, on, gone = dist / n, nil, nil, 0
	for _ = 1, n do
		local np, ground, moved = step_move(st, at or pos, dir, part, way)
		if not np then break end
		at, on, gone = np, ground, gone + (moved or part)
		local dx, dy = x - np.x, y - np.y
		way = sqrt(dx * dx + dy * dy)
		if way < 0.1 then break end
		dir = V(dx / way, dy / way, 0)
		if not ground or moved and moved < part * 0.5 then break end
	end
	return at, on, gone
end

-- With `n`, it covers the way of `dt` in that many ticks.
local function ground_tick(st, now, dt, n)
	local e = st.e
	local pos = e:GetPos()
	if st.navjump then NAV.jump_tick(st, now, dt) return end
	local nt = st.nav_target
	if st.moving and st.goal and nt ~= nil then
		if not IsValid(nt) then
			stop_move(st)
		elseif now >= (st.next_track or 0) then
			st.next_track = now + 0.2
			-- It goes to where it knows its enemy to be, not to where it is.
			local m = nt == st.enemy and st.mem[nt]
			local tp = m and m.pos or nt:GetPos()
			if dist2d(tp, pos) <= (st.goal_tol or 24) and abs(tp.z - pos.z) < 72 then
				arrive(st)
				return
			end
			if st.goal:DistToSqr(tp) > 24 * 24 then move_to(st, tp, st.run, st.goal_tol, nt) end
		end
	end
	if st.moving and st.route then
		if now >= (st.next_simplify or 0) then NAV.simplify(st, false) end
		local w = st.route[1]
		if st.dodge then
			st.dodge = nil
			if w and w.nav == NAV_GROUND then
				NAV.avoid(st, w, pos, true)
				w = st.route[1]
			end
		end
		if not w then arrive(st) return end
		if w.nav == NAV_CLIMB or (st.climbing and w.nav ~= NAV_GROUND) then NAV.climb_tick(st, w, pos, dt) return end
		if w.nav == NAV_JUMP then
			if st.onground and not NAV.start_jump(st, w, pos) then NAV.refind(st) end
			return
		end
		local from, left, went, done = pos, dt, false, false
		-- It goes on to the next waypoint with what is left of its step.
		for _ = 1, 8 do
			w = st.route[1]
			if w.nav ~= NAV_GROUND then break end
			local wpos = NAV.wp_pos(w)
			local to = wpos - pos
			to.z = 0
			local dist = to:Length()
			local last = #st.route == 1
			local gtol = last and not st.exact and (st.goal_tol or 24) or 0.1
			local gd = st.goal and dist2d(st.goal, pos) or dist
			if last and not st.exact and gd <= (st.goal_tol or 24) and st.nav_target == nil then done = true break end
			if dist <= gtol then
				st.last_node = w.node
				table.remove(st.route, 1)
				if #st.route == 0 then done = true break end
			else
				if gd < (st.prog_d or 1e9) - 24 then st.prog_d = gd st.prog_t = now end
				local dir = to / dist
				local held = E.HELD
				held[1], held[2], held[3], held[4] = pos, wpos, to, dir
				local aim = st.aimmove and IsValid(st.enemy)
				if not st.attack and (aim or not st.firing) and st.brain ~= "lua" and st.npcstate ~= 4 and not (st.land_until and now < st.land_until) then play(st, st.flee and "flee" or aim and (st.run and "run_aim" or "walk_aim") or (st.run and "run" or "walk"), false, st.moverate) end
				local go = E.pace(st, pos, dir, dist, left, now)
				local adv = min(go, dist)
				local np, ground, moved = walk(st, pos, dir, adv, dist)
				if not np or moved and moved < adv * 0.5 then
					st.blocked = (st.blocked or 0) + dt
					E.setint(st.idx, "prop:m_bIsMoving", 0)
					if not NAV.avoid(st, w, pos) then
						NAV.refind(st)
					elseif st.blocked > 4 then
						NAV.refind(st)
					end
					break
				end
				pos, went = np, true
				if ground then st.onground = true end
				st.blocked = 0
				st.npc_wait = nil
				local yaw = deg(atan2(dir.y, dir.x))
				if E.looks_at_enemy(st, pos, now, aim) then
					-- The body faces the enemy, and the legs follow the path.
					local m = st.mem[st.enemy]
					st.ideal_yaw = yawto(pos, m and m.pos or st.enemy:GetPos())
					st.moveyaw = normyaw(yaw - st.yaw)
				else
					if not st.face_target and not (st.scripted and E.move_facing(st, now, w, dir, dist)) then st.ideal_yaw = yaw end
					st.moveyaw = aim and normyaw(yaw - st.yaw) or nil
				end
				st.vel = dir * (go / left)
				E.setint(st.idx, "prop:m_bIsMoving", 1)
				if adv >= dist - 0.01 then
					st.last_node = w.node
					if last then
						done = st.nav_target == nil or gd <= (st.goal_tol or 24)
						break
					end
					table.remove(st.route, 1)
				end
				left = left * (1 - adv / go)
				if not ground or left < 0.002 then break end
			end
		end
		if went and n then return E.glide(st, from, pos, n, done) end
		if went then set_pos(st, pos) end
		if done then arrive(st) end
	end
	if st.onground and not st.moving and not st.def.nogravity and not st.climbing and not st.navjump then
		local tr = trace_hull(st, pos, pos - V(0, 0, 2))
		if not tr.StartSolid and tr.Fraction >= 1 then st.onground = false st.vz = 0 end
	end
	if not st.onground and not st.def.nogravity and not st.climbing then
		st.vz = (st.vz or 0) - cvnum("sv_gravity", 600) * dt
		local dz = st.vz * dt
		local tr = trace_hull(st, pos, pos + V(0, 0, dz))
		if tr.StartSolid then
			st.onground = true
			st.vz = 0
		elseif tr.Fraction < 1 then
			set_pos(st, tr.HitPos)
			if tr.HitNormal.z >= 0.7 then st.onground = true st.vz = 0 else st.vz = min(st.vz, 0) end
		else
			set_pos(st, tr.HitPos)
		end
	end
end

local step_phys
do
local function step_clip(v, n)
	local b = v.x * n.x + v.y * n.y + v.z * n.z
	local x, y, z = v.x - n.x * b, v.y - n.y * b, v.z - n.z * b
	if x > -0.1 and x < 0.1 then x = 0 end
	if y > -0.1 and y < 0.1 then y = 0 end
	if z > -0.1 and z < 0.1 then z = 0 end
	return V(x, y, z)
end

local function step_trymove(st, v, t)
	local e = st.e
	local primal = v
	local orig = v
	local planes, np, all, left = {}, 0, 0, t
	for _ = 1, 4 do
		if v.x == 0 and v.y == 0 and v.z == 0 then break end
		local pos = e:GetPos()
		local tr = trace_hull(st, pos, pos + v * left)
		all = all + tr.Fraction
		if tr.AllSolid then return V(0, 0, 0) end
		if tr.Fraction > 0 then
			set_pos(st, tr.HitPos)
			orig = v
			np = 0
		end
		if tr.Fraction >= 1 then break end
		local n = tr.HitNormal
		if n.z > 0.7 then st.onground, st.stand = true, tr.Entity end
		left = left - left * tr.Fraction
		if np >= 5 then return V(0, 0, 0) end
		np = np + 1
		planes[np] = n
		local i, nv = 1, nil
		while i <= np do
			nv = step_clip(orig, planes[i])
			local ok = true
			for j = 1, np do
				if j ~= i and nv:Dot(planes[j]) < 0 then ok = false break end
			end
			if ok then break end
			i = i + 1
		end
		if i <= np then
			v = nv
		else
			if np ~= 2 then v = V(0, 0, 0) break end
			local dir = planes[1]:Cross(planes[2])
			v = dir * dir:Dot(v)
		end
		if v:Dot(primal) <= 0 then v = V(0, 0, 0) break end
	end
	if all == 0 then v = V(0, 0, 0) end
	return v
end

local function step_recheck(st)
	local p = st.e:GetPos()
	local mn, mx = st.mins, st.maxs
	local z = p.z + mn.z - 1
	for x = 0, 1 do
		for y = 0, 1 do
			local q = V(p.x + (x == 1 and mx.x or mn.x), p.y + (y == 1 and mx.y or mn.y), z)
			local tr = util.TraceLine({ start = q, endpos = q, filter = st.e, mask = MASK_NPCSOLID })
			if tr.StartSolid then st.onground, st.stand = true, tr.Entity return end
		end
	end
end

-- What gives a speed to an NPC that walks, a script or the gravity gun: it does not walk until it has lost it.
-- `loose`: it leaves the ground at once, where its feet would brake it.
function E.npc_throw(st, v, loose)
	if not st.kick then
		local now = CurTime()
		if st.moving or not st.vel then st.vel, st.step_last, st.step_at = V(0, 0, 0), now, now + 0.1 end
		st.kick, st.glide, st.macc = true, nil, nil
	end
	st.vel = st.vel + v
	if loose then st.onground = false end
end

step_phys = function(st, dt)
	local v = st.vel or V(0, 0, 0)
	local was = st.onground
	local g = cvnum("sv_gravity", 600)
	local p0 = st.e:GetPos()
	-- Neither water nor FL_FLY lets it fall.
	local flies = bit.band(st.e:GetFlags(), 2048) ~= 0
	local held = flies or bit.band(util.PointContents(V(p0.x, p0.y, p0.z + st.mins.z + 1)), 48) ~= 0
	if not was and not held then v = V(v.x, v.y, v.z - 0.5 * g * dt) end
	if v.x ~= 0 or v.y ~= 0 or v.z ~= 0 then
		st.onground = false
		if was then
			local sp = v:Length()
			if sp > 0 then
				local ctl = max(sp, cvnum("sv_stopspeed", 10))
				local ns = max(sp - dt * ctl * cvnum("sv_friction", 8) * (st.e:GetFriction() or 1), 0) / sp
				v = V(v.x * ns, v.y * ns, v.z)
			end
		end
		v = step_trymove(st, v, dt)
		if not st.onground then step_recheck(st) end
		if not was and not held and not st.onground then v = V(v.x, v.y, v.z - 0.5 * g * dt) end
	end
	st.vel = v
	if st.kick and (st.onground or flies) and v:LengthSqr() < 1 then st.kick = nil end
end
end

-- A manhack and the scanners have a real body, which can be pushed, thrown, held, welded or frozen like a prop: their flight only
-- gives it a speed. For each: how fast it brakes what anything else gave it, and how much more by the square of that speed, as measured
-- on stock. The air adds its own.
E.FLYERS = { npc_manhack = { 1750, -0.00092 }, npc_cscanner = { 560, 0.0004 }, npc_clawscanner = { 540, 0 } }
function E.fly_init(st)
	E.setint(st.idx, "physinit_model", 1)
	__lemni_phys_reset(st.e)
	if E.get(st.idx, "phys_valid") ~= true then return end
	st.body = st.e:GetPhysicsObject()
	-- Its engine carries it. PhysObj:IsGravityEnabled still says true, as on stock.
	E.setint(st.idx, "phys_gravity", 0)
	st.body:Wake()
end
local function fly_to(st, p)
	if st.body then st.fly_to = p else set_pos(st, p) end
end
-- `steer`: what gives the speed of this tick, or nil to stay on the spot.
function E.fly_body(st, now, dt, steer)
	local e, ph = st.e, st.body
	if not IsValid(ph) then st.body = nil if steer then steer(st, now, dt) end return end
	if E.NPC_HELD[e] or IsValid(e:GetParent()) or not ph:IsMotionEnabled() then
		st.drive, st.push, st.turn, st.whirl, st.vel = nil, nil, nil, nil, V(0, 0, 0)
		return
	end
	-- What its speed has that it was not given comes from a collision, a weld, an addon or the gravity gun.
	local v, push = ph:GetVelocity(), st.push
	-- The engine stalls after a wound, or when the gravity gun throws it: only the air brakes it then.
	if now < (st.stall or 0) then
		st.push, st.drive, st.vel, st.turn, st.whirl = v, v, v, nil, ph:GetAngleVelocity()
		return
	end
	local other = st.drive and v - st.drive or v
	if push or other:LengthSqr() > 100 then push = push and push + other or other end
	if push then
		local l, b = push:Length(), E.FLYERS[st.class]
		local left = l - max(b[1] + b[2] * l * l, 0) * dt
		push = left > 0 and push * (left / l) or nil
	end
	st.push, st.fly_to = push, nil
	if steer then steer(st, now, dt) end
	if not IsValid(ph) then return end
	local want = st.fly_to and (st.fly_to - e:GetPos()) / dt or V(0, 0, 0)
	if push then want = want + push end
	st.vel, st.drive = want, want
	ph:SetVelocity(want)
	-- It straightens up, and turns to where its brain looks.
	local a, up = e:GetAngles(), e:GetUp()
	local yaw, spin, whirl = normyaw(st.yaw - a.y), ph:GetAngleVelocity(), st.whirl
	local knock = spin - (st.turn or V(0, 0, 0))
	if knock:LengthSqr() > 900 then whirl = whirl and whirl + knock or knock end
	if whirl then
		whirl = whirl * max(0, 1 - 3 * dt)
		if whirl:LengthSqr() < 100 then whirl = nil end
	end
	st.whirl = whirl
	if not whirl and abs(yaw) < 0.01 and up.z > 0.99999 and spin:LengthSqr() < 1 then st.turn = nil return end
	local turn = V(0, 0, max(-720, min(720, up.z > 0.9 and yaw / dt or 0)))
	if up.z < 0.99999 then
		local axis = up:Cross(V(0, 0, 1))
		if axis:LengthSqr() < 1e-6 then axis = V(1, 0, 0) end
		axis:Normalize()
		turn = turn + axis * (deg(math.acos(max(-1, min(1, up.z)))) * 5)
	end
	turn = ph:WorldToLocalVector(turn)
	if whirl then turn = turn + whirl end
	st.turn = turn
	ph:AddAngleVelocity(turn - spin)
end

local function fly_tick(st, now, dt)
	local pos = st.e:GetPos()
	if st.moving and st.route then
		if now >= (st.next_simplify or 0) then NAV.simplify(st, false) end
		local w = st.route[1]
		if not w then arrive(st) return end
		local wpos = NAV.wp_pos(w)
		local to = wpos - pos
		local dist = to:Length()
		local last = #st.route == 1
		if last and st.goal and st.goal:Distance(pos) <= (st.goal_tol or 24) then arrive(st) return end
		if dist <= (last and (st.goal_tol or 24) or 4) then
			st.last_node = w.node
			table.remove(st.route, 1)
			if #st.route == 0 then arrive(st) end
			return
		end
		local dir = to / dist
		local np = fly_step(st, pos, dir, min(move_speed(st) * dt, dist))
		if np:DistToSqr(pos) < 0.01 then
			st.blocked = (st.blocked or 0) + dt
			if st.blocked > 0.5 then
				local p = NAV.p(st, st.nav_target)
				local r = __lemni_ainet.triangulate(p, pos.x, pos.y, pos.z, wpos.x, wpos.y, wpos.z, 0, NAV_FLY)
				if r then table.insert(st.route, 1, r[1]) st.blocked = 0 elseif st.blocked > 1.5 then NAV.refind(st) end
			end
		else
			st.blocked = 0
		end
		fly_to(st, np)
		if not st.face_target and not (st.scripted and st.route and E.move_facing(st, now, w, dir, dist)) then
			local flat = V(dir.x, dir.y, 0)
			if flat:LengthSqr() > 0.01 then st.ideal_yaw = deg(atan2(dir.y, dir.x)) end
		end
		st.vel = dir * move_speed(st)
	elseif st.pvel and not st.moving then
		local pv = st.pvel
		if st.fvel and now > (st.fvel_t or 0) then
			local d = st.fvel - pv
			local dl = d:Length()
			local mx = 917 * dt
			pv = dl > mx and pv + d * (mx / dl) or V(st.fvel.x, st.fvel.y, st.fvel.z)
			st.pvel = pv
		end
		local l = pv:Length()
		if l > 0.001 then
			fly_to(st, fly_step(st, pos, pv / l, l * dt))
		end
		st.vel = V(pv.x, pv.y, pv.z)
	end
end

-- What the bite of a headcrab does. A black one leaves its victim with one point of health.
function E.bite(st, md, c, pos)
	local v = st.leap.vel * 10
	local hp, amt = c:Health(), skill(md.dmg[1], md.dmg[2])
	if not md.poison then c:TakeDamageInfo(E.make_dmg(st, amt, md.dmgtype, pos, v)) return end
	if hp <= 1 then return end
	c:TakeDamageInfo(E.make_dmg(st, min(amt, hp - 1), md.dmgtype, pos, v))
	if IsValid(c) and c:Health() > 1 then c:TakeDamageInfo(E.make_dmg(st, c:Health() - 1, DMG_POISON, pos, v)) end
end
local function leap_tick(st, now, dt)
	local L = st.leap
	local pos = st.e:GetPos()
	local np = pos + L.vel * dt
	L.vel.z = L.vel.z - cvnum("sv_gravity", 600) * dt
	local tr = trace_hull(st, pos, np)
	local ent, crab = tr.Entity, st.def.leap and st.def.leap.crab
	if not L.hit and IsValid(ent) and ent ~= game.GetWorld() then
		local d = disp(st, ent)
		if d == D_HT then
			L.hit = true
			local a = st.attack and st.attack.md
			if a and a.crab then
				st.attack.bit = true
				emit(st, a.hit)
				E.bite(st, a, ent, tr.HitPos)
				if not st.leap then return end
			elseif a then
				local dmg = __lemni_newdmg()
				local amt = type(a.dmg) == "table" and skill(a.dmg[1], a.dmg[2]) or a.dmg or 5
				dmg:SetDamage(amt)
				dmg:SetAttacker(st.e)
				dmg:SetInflictor(st.e)
				dmg:SetDamageType(a.dmgtype or DMG_SLASH)
				dmg:SetDamagePosition(tr.HitPos)
				dmg:SetDamageForce(L.vel * 10)
				ent:TakeDamageInfo(dmg)
				emit(st, a.hit)
				if IsValid(ent) and ent:IsPlayer() then E.shove(st, ent, "LEAP") end
			end
			if not crab then L.vel.x, L.vel.y = L.vel.x * 0.1, L.vel.y * 0.1 end
		end
	end
	-- A headcrab that meets something else in the air waits before its next jump. After half a second, it no longer bites either.
	if crab and not L.hit and tr.Fraction < 1 and tr.HitNormal.z < 0.7 then
		if st.attack then st.attack.failed = true end
		L.hit = now - L.t0 >= 0.5
	end
	if tr.StartSolid then
		st.leap = nil
		st.onground = true
		return
	end
	set_pos(st, tr.HitPos)
	if tr.Fraction < 1 then
		if tr.HitNormal.z >= 0.7 then
			st.leap = nil
			st.onground, st.stand = true, ent
			st.vz = 0
		elseif crab then
			-- It keeps its speed along what it meets: it passes beside its enemy and lands behind, far enough to jump again.
			local into = L.vel:Dot(tr.HitNormal)
			if into < 0 then L.vel = L.vel - tr.HitNormal * into end
		else
			L.vel.x, L.vel.y = 0, 0
		end
	end
	if now - L.t0 > 3 then st.leap = nil st.onground = false end
end
E.leap_tick = leap_tick

function E.make_dmg(st, amount, dtype, pos, force, inflictor)
	local d = __lemni_newdmg()
	d:SetDamage(amount)
	d:SetAttacker(st.e)
	d:SetInflictor(IsValid(inflictor) and inflictor or st.e)
	d:SetDamageType(dtype or DMG_SLASH)
	d:SetDamagePosition(pos)
	d:SetDamageForce(force or V(0, 0, 0))
	return d
end
local make_dmg = E.make_dmg

local function melee_amount(md) return type(md.dmg) == "table" and skill(md.dmg[1], md.dmg[2]) or md.dmg or 10 end

-- What stands along a blow of claws. On stock it hurts each enemy there, and each object: the filter of the trace does it (CTraceFilterMelee).
-- `md.swing`: the box of a weapon, of a kick or of a shove, which goes towards the enemy when it is in front.
function E.claw_victims(st, md, pos, fwd, target)
	local e, w, sw = st.e, st.maxs.x, md.swing
	local h = sw and sw.maxs[3] or md.tall or w
	local from, mins, maxs = V(pos.x, pos.y, pos.z + max(st.maxs.z * 0.5, h + 1)), V(-w, -w, -h), V(w, w, h)
	local to = from + fwd * (sw and sw.len or md.reach)
	if sw then
		mins, maxs = V(sw.mins[1], sw.mins[2], sw.mins[3]), V(sw.maxs[1], sw.maxs[2], sw.maxs[3])
		if sw.gun then
			local z, side = E.gun_at(st)
			from = V(pos.x + fwd.y * side, pos.y - fwd.x * side, pos.z + z)
			to = from + fwd * sw.len
		end
		if IsValid(target) and (sw.gun or sw.any) then
			local way = target:WorldSpaceCenter() - from
			local flat = sqrt(way.x * way.x + way.y * way.y)
			local dot = flat > 0 and (way.x * fwd.x + way.y * fwd.y) / flat or 1
			if sw.any then
				if dot >= 0.7 and way:LengthSqr() < sw.len * sw.len then to = from + way end
			elseif dot > 0.8 then to = from + way:GetNormalized() * sw.len end
		end
	end
	to = util.TraceHull({ start = from, endpos = to, mins = mins, maxs = maxs, filter = e, mask = 16395 }).HitPos
	local out = {}
	for _, v in ipairs(ents.FindAlongRay(from, to, mins, maxs)) do
		if v ~= e and v:IsSolid() then
			local fights = v:IsPlayer() or v:IsNPC() or v:IsNextBot()
			if fights and alive(v) and (sw and sw.any or disp(st, v) == D_HT) or not fights and (v:Health() > 0 or v:GetClass():find("^prop_physics")) then
				if sw and sw.one and v == target then return { v } end
				out[#out + 1] = v
			end
		end
	end
	-- A kick only strikes one of them.
	return sw and sw.one and { out[1] } or out
end

local function do_melee_hit(st, a)
	local md = a.md
	-- An animation that was cut short does not strike.
	if a.blows and a.seq ~= st.seq then return false end
	if md.reach then st.next_melee = a.hit + (md.cooldown or 0) end
	local hand = a.blows and a.blows.hands and a.blows.hands[a.blows[a.blow]]
	local more = a.blows and a.blows[a.blow + 1]
	if more then a.blow, a.hit, a.didhit = a.blow + 1, a.t0 + a.dur * more, false end
	local e = st.e
	local pos = e:GetPos()
	local fwd = fwd_of(st.yaw)
	local reach = (md.range or 50) + (st.radius or 16) + 24
	local victim
	local many = (md.reach or md.swing) and E.claw_victims(st, md, pos, fwd, a.target)
	local t = a.target
	if not many and IsValid(t) and alive(t) then
		local tp = t:GetPos()
		local to = tp - pos
		to.z = 0
		local l = to:Length()
		if l <= reach and abs(tp.z - pos.z) < 100 and (l < 1 or (to / l):Dot(fwd) > 0.2) then victim = t end
	end
	if not many and not victim then
		local eye = eye_of(st)
		local src = V(pos.x, pos.y, (pos.z + eye.z) * 0.5)
		local tr = util.TraceHull({ start = src, endpos = src + fwd * reach, mins = V(-12, -12, -12), maxs = V(12, 12, 12), filter = e, mask = MASK_SHOT })
		if IsValid(tr.Entity) then victim = tr.Entity end
	end
	if not victim and not (many and many[1]) then
		emit(st, md.miss, 75, CHAN_WEAPON)
		return false
	end
	for k = 1, many and #many or 1 do
		local v = many and many[k] or victim
		if k == 1 or IsValid(v) then
			local ply = v:IsPlayer()
			local amt = md.others and not ply and md.others or hand == "BOTH" and md.both and skill(md.both[1], md.both[2]) or melee_amount(md)
			-- The police spares the players, and strikes with its weapon as the inflictor.
			local cop = md.lead and st.class == "npc_metropolice"
			if cop and ply then amt = amt * 0.25 end
			-- As on stock, an antlion kills a soldier in one blow.
			if md.slays == v:GetClass() then amt = max(amt, v:Health() + 25) end
			local force = fwd * amt * 300
			if md.first then v:TakeDamageInfo(make_dmg(st, amt, md.first, target_pos(v), force)) end
			if IsValid(v) then v:TakeDamageInfo(make_dmg(st, amt, cop and DMG_SLASH or md.dmgtype, target_pos(v), force, cop and st.weapon)) end
			if not IsValid(v) then goto next end
			if ply then E.shove(st, v, hand) end
			if ply or v:IsNPC() then __lemni_int.add_hint(1, target_pos(v), 200, 0.2, e) end -- SOUND_COMBAT
			local ph = v:GetPhysicsObject()
			if IsValid(ph) and not v:IsPlayer() and not v:IsNPC() then ph:ApplyForceCenter(force) end
		end
		::next::
	end
	emit(st, md.hit, 75, CHAN_WEAPON)
	return true
end

-- `playing`: the animation that strikes already plays.
local function start_melee(st, target, now, md, playing)
	md = md or st.melee
	if not md then return end
	if md.act and not playing then play(st, md.vs_player and target:IsPlayer() and md.vs_player or md.act, true) end
	local dur = md.act and seq_dur(st) or 0.3
	local blows = md.act and st.si and E.blows(st.si)
	st.attack = { kind = "melee", target = target, md = md, t0 = now, dur = dur, blows = blows, blow = 1, seq = st.seq, hit = now + dur * (blows and blows[1] or md.hitfrac or 0.4), done = now + (md.act and E.act_dur(st) or dur) }
	if not playing then emit(st, md.sound, 75, CHAN_WEAPON) end
end

local function start_leap(st, target, now, md)
	play(st, md.act or "leap", true)
	if md.crab then
		-- A headcrab jumps when its animation says so. It may choose the place it jumps to before that.
		local dur, jump, choose = seq_dur(st), 0, nil
		for _, ev in ipairs(st.si and st.si.events or {}) do
			if ev.name == "AE_HEADCRAB_JUMPATTACK" then jump = ev.cycle elseif ev.name == "AE_HEADCRAB_JUMP_TELEGRAPH" then choose = ev.cycle end
		end
		st.attack = { kind = "leap", target = target, md = md, t0 = now, choose = choose and now + dur * choose, launch = now + dur * jump, done = now + 4, over = now + E.act_dur(st) }
		return
	end
	st.attack = { kind = "leap", target = target, md = md, t0 = now, launch = now + (md.windup or 0.3), done = now + 4 }
	emit(st, md.sound)
end
-- The jump of a headcrab, at the eyes of its enemy (CBaseHeadcrab::JumpAttack).
function E.crab_jump(st, a)
	local pos, g = st.e:GetPos(), max(cvnum("sv_gravity", 600), 1)
	local at = a.at or IsValid(a.target) and a.target:EyePos()
	local vel
	if at then
		local height = min(max(at.z - pos.z, 16), a.thrown and 400 or 120)
		local more = height < 32 and 8 or 0
		local up = sqrt(2 * g * (height + more))
		local t = up / g + sqrt(2 * more / g)
		vel = V((at.x - pos.x) / t, (at.y - pos.y) / t, up)
		local l = vel:Length()
		local most = a.thrown and 1000 or 650
		if l > most then vel = vel * (most / l) end
	else
		vel = fwd_of(st.yaw) * 350
		vel.z = 350
	end
	emit(st, a.md.sound)
	st.leap = { vel = vel, t0 = CurTime(), hit = false }
	st.onground = false
	set_pos(st, pos + V(0, 0, 1))
end
-- One think of a leap. True when it is over.
function E.leap_think(st, a, now)
	if a.choose and now >= a.choose then
		a.choose = nil
		emit(st, a.md.telegraph)
		if IsValid(a.target) then a.at = a.target:EyePos() end
	end
	if not a.launched and now >= a.launch then a.launched = true E.launch_leap(st, a) end
	return a.launched and not st.leap and now >= (a.over or 0)
end

local function launch_leap(st, a)
	if a.md.crab then return E.crab_jump(st, a) end
	local t = a.target
	local pos = st.e:GetPos()
	local tp = IsValid(t) and target_pos(t) or pos + fwd_of(st.yaw) * 150
	local T = a.md.t or 0.5
	local g = cvnum("sv_gravity", 600)
	local dx, dy, dz = tp.x - pos.x, tp.y - pos.y, tp.z - pos.z - 8
	local vel = V(dx / T, dy / T, dz / T + 0.5 * g * T)
	local hs = sqrt(vel.x * vel.x + vel.y * vel.y)
	if hs > 900 then vel.x, vel.y = vel.x * 900 / hs, vel.y * 900 / hs end
	st.leap = { vel = vel, t0 = CurTime(), hit = false }
	st.onground = false
	set_pos(st, pos + V(0, 0, 2))
end
E.launch_leap = launch_leap

local function zap_hit(st, a)
	local t = a.target
	if not IsValid(t) or not alive(t) then return end
	local eye, fwd = eye_of(st), fwd_of(st.yaw)
	local aim = (E.body_target(t) - eye):GetNormalized()
	-- Too far from where it looks, the beam goes straight ahead.
	if aim:Dot(fwd) < 0.5 then aim = fwd end
	local tr = util.TraceLine({ start = eye, endpos = eye + aim * a.md.range, filter = st.e, mask = MASK_SHOT })
	local c, tp = tr.Entity, tr.HitPos
	emit(st, a.md.hit, 90, CHAN_WEAPON)
	if IsValid(c) then
		local amt = melee_amount(a.md) * (a.md.beams or 1)
		if c:GetClass() == "npc_antlion" then amt = amt * 4 end
		c:DispatchTraceAttack(make_dmg(st, amt, a.md.dmgtype, tp, aim * 6000), tr, aim)
	end
	local ed = EffectData()
	ed:SetOrigin(tp)
	ed:SetStart(eye)
	ed:SetMagnitude(1)
	ed:SetScale(1)
	ed:SetRadius(4)
	util.Effect("TeslaHitBoxes", ed, true, true)
end

-- Where the shots of an NPC start from: its height above the ground and how far to the right (Weapon_ShootPosition in the code
-- of Valve). It is inside the body, so that no friend can stand between it and the gun.
E.GUN_Z = { npc_vortigaunt = 48, npc_antlionguard = 30, npc_hunter = 83, npc_strider = -105 }
for _, c in ipairs({ "npc_zombie", "npc_zombie_torso", "npc_fastzombie", "npc_fastzombie_torso", "npc_poisonzombie", "npc_zombine", "npc_headcrab", "npc_headcrab_fast", "npc_headcrab_black", "npc_headcrab_poison", "npc_antlion", "npc_antlion_worker", "npc_manhack", "npc_cscanner", "npc_clawscanner", "npc_rollermine", "npc_helicopter", "npc_combinegunship", "npc_crow", "npc_pigeon", "npc_seagull", "npc_gman", "npc_dog" }) do E.GUN_Z[c] = 0 end
function E.gun_at(st)
	if st.class == "npc_combine_s" then return (st.crouching or st.wdef and st.wdef.t == "shotgun") and 36 or 57, 8 end
	return st.crouching and 36 or E.GUN_Z[st.class] or 55, 0
end
local function muzzle_pos(st)
	local e = st.e
	local pos = e:GetPos()
	local f = fwd_of(st.yaw)
	local r = V(f.y, -f.x, 0)
	if st.def.brain == "turret" then return V(pos.x, pos.y, pos.z + (st.eye or 50)) + f * 16 end
	local z, side = E.gun_at(st)
	return V(pos.x, pos.y, pos.z + z) + r * side
end

local PROF = {
	default = { { 2.50, 1.0 }, { 2.00, 1.0 }, { 1.50, 1.0 }, { 1.25, 1.0 }, { 1.00, 1.0 } },
	weapon_smg1 = { { 7.0, 0.75 }, { 5.00, 0.75 }, { 10.0 / 3.0, 0.75 }, { 5.0 / 3.0, 0.75 }, { 1.00, 1.0 } },
	weapon_ar2 = { { 7.0, 0.75 }, { 5.00, 0.75 }, { 3.0, 0.85 }, { 5.0 / 3.0, 0.75 }, { 1.00, 1.0 } },
	CONE = { weapon_pistol = 0.04362, weapon_smg1 = 0.04362, weapon_ar2 = 0.02618, weapon_shotgun = 0.08716, weapon_alyxgun = 0.01745, weapon_annabelle = 0, weapon_357 = 0.13053, weapon_crossbow = 0.13053 },
	SHOTGUN_VITAL = 0.02618,
}
function PROF.calc(st, wclass)
	local c = st.class
	local companion = c == "npc_citizen" or c == "npc_alyx" or c == "npc_barney" or c == "npc_monk" or c == "npc_fisherman" or c == "npc_vortigaunt" or c == "npc_kleiner" or c == "npc_eli" or c == "npc_mossman" or c == "npc_magnusson" or c == "npc_dog"
	if companion then return wclass == "weapon_ar2" and 3 or 4 end
	if c == "npc_combine_s" then
		if wclass == "weapon_ar2" then return cvnum("hl2_episodic", 1) ~= 0 and 3 or 2 end
		if wclass == "weapon_shotgun" then if st.e:GetSkin() ~= 1 then st.e:SetSkin(1) end return 4 end
		if wclass == "weapon_smg1" then return 2 end
		return 1
	end
	if c == "npc_metropolice" then
		if wclass == "weapon_pistol" then return 0 end
		if wclass == "weapon_smg1" then return 3 end
		return 1
	end
	return 1
end
function PROF.focus(st, target, now)
	local m = st.mem[target]
	if not m then return 1, 1 end
	local valid_t = now - (m.valid or m.first or now)
	if valid_t < 0 then valid_t = 0 end
	local cone_mul, bias_mul = 1, 1
	local ct = cvnum("ai_spread_cone_focus_time", 0.6)
	if ct > 0 and valid_t < ct then
		local cm = cvnum("ai_spread_defocused_cone_multiplier", 3.0)
		if cm > 1 then cone_mul = (cm - 1) * (1 - valid_t / ct) + 1 end
	end
	local pt = cvnum("ai_spread_pattern_focus_time", 0.8)
	if pt > 0 then
		local reacq = now - (m.reacquired or m.first or now)
		if valid_t < pt then bias_mul = valid_t / pt elseif reacq < pt then bias_mul = reacq / pt end
	end
	return cone_mul, bias_mul
end
function PROF.apply_spread(dir, spread, bias)
	if bias > 1 then bias = 1 elseif bias < 0 then bias = 0 end
	local bmin, bmax = cvnum("ai_shot_bias_min", -1.0), cvnum("ai_shot_bias_max", 1.0)
	local sb = (bmax - bmin) * bias + bmin
	-- With more, or with NaN, no shot falls in the circle and the search below never ends.
	if not (sb > -1) then sb = -1 elseif sb > 1 then sb = 1 end
	local flat = abs(sb) * 0.5
	local x, y, z
	repeat
		x = math.Rand(-1, 1) * flat + math.Rand(-1, 1) * (1 - flat)
		y = math.Rand(-1, 1) * flat + math.Rand(-1, 1) * (1 - flat)
		if sb < 0 then
			x = x >= 0 and 1 - x or -1 - x
			y = y >= 0 and 1 - y or -1 - y
		end
		z = x * x + y * y
	until z <= 1
	local right, up
	if abs(dir.x) < 1e-6 and abs(dir.y) < 1e-6 then
		right, up = V(0, -1, 0), V(-dir.z, 0, 0)
	else
		right = dir:Cross(V(0, 0, 1)):GetNormalized()
		up = right:Cross(dir):GetNormalized()
	end
	return dir + right * (x * spread) + up * (y * spread)
end
E.apply_spread = PROF.apply_spread

-- A citizen guides its rocket from 0.78 s after the shot, once its arm is back. Its laser swings around the enemy.
local function citizen_laser(st)
	local start = CurTime() + 0.78
	return function()
		local t, en = CurTime(), st.enemy
		local m = st.mem[en]
		if t < start or st.dead or not IsValid(st.e) or not IsValid(en) or not m or t - m.last > 0.6 then return end
		local src = muzzle_pos(st)
		local off = 18 * sin(t)
		return I.laser_end(st.e, src, (E.body_target(en) + V(off, off, off) - src):GetNormalized())
	end
end

local function weapon_effects(st, src, hits, wd)
	local w = st.weapon
	for n, tr in ipairs(hits) do
		if wd.tracer and (n == 1 or random() < 0.3) then
			local ed = EffectData()
			ed:SetStart(src)
			ed:SetOrigin(tr.HitPos)
			ed:SetScale(5000)
			if IsValid(w) then
				ed:SetEntity(w)
				ed:SetAttachment(1)
				ed:SetFlags(3)
			else
				ed:SetEntity(st.e)
				ed:SetFlags(1)
			end
			util.Effect(wd.tracer, ed)
		end
		if tr.Hit and not tr.HitSky then
			local ed = EffectData()
			ed:SetOrigin(tr.HitPos)
			ed:SetStart(src)
			ed:SetSurfaceProp(tr.SurfaceProps or 0)
			ed:SetDamageType(DMG_BULLET)
			ed:SetHitBox(tr.HitBox or 0)
			ed:SetEntity(IsValid(tr.Entity) and tr.Entity or game.GetWorld())
			util.Effect("Impact", ed)
		end
	end
end

-- How far from its aim an NPC shoots: the half-width of the cone at one unit, and how much the shots gather in the middle.
function E.attack_spread(st, target)
	local w = st.weapon
	local wclass = IsValid(w) and w:GetClass() or ""
	local t = PROF[wclass] or PROF.default
	t = t[(st.prof or 1) + 1]
	local cone = PROF.CONE[wclass] or 0.13053
	if wclass == "weapon_shotgun" and st.cls == 3 then cone = PROF.SHOTGUN_VITAL end
	local spread, bias = cone * t[1], t[2]
	local own = wclass ~= "" and SCRIPTED[IDX[w]] and TABLES[w]
	if own and own.GetNPCBulletSpread then
		local ok, s = pcall(own.GetNPCBulletSpread, w, st.prof or 1)
		if ok and type(s) == "number" then spread = sin(rad(s * 0.5)) end
	end
	if st.scripted then
		local s = call_ent(st.e, "GetAttackSpread", w, target)
		if type(s) == "number" then spread = sin(rad(s * 0.5)) end
		local b = call_ent(st.e, "GetSpreadBias", w, target)
		if type(b) == "number" then bias = b end
	end
	return spread, bias
end
-- The direction of one shot, with the error of the NPC (GetActualShootTrajectory in the code of Valve).
function E.trajectory(st, target, src, now)
	local m = st.mem[target]
	local lkp = m and m.pos or target:GetPos()
	local tp = lkp + (E.body_target(target, true) - target:GetPos()) + E.speed_of(target) * cvnum("ai_lead_time", 0.0)
	local dir = (tp - src):GetNormalized()
	if target:GetClass() == "npc_bullseye" and bit.band(target:GetSpawnFlags(), 262144) ~= 0 then return dir end
	local spread, bias = E.attack_spread(st, target)
	local cm, bm = PROF.focus(st, target, now)
	if cvnum("ai_shot_bias", 1.0) ~= 1.0 then bias = cvnum("ai_shot_bias", 1.0) end
	dir = PROF.apply_spread(dir, spread * cm, bias * bm)
	dir:Normalize()
	return dir
end

local function shoot_once(st, target, now)
	local wd = st.wdef
	if not wd then return end
	if wd.shoot then return wd.shoot(st, target) end
	local w = st.weapon
	if IsValid(w) and SCRIPTED[IDX[w]] then
		local src = muzzle_pos(st)
		local dir = E.trajectory(st, target, src, now)
		local t = TABLES[w]
		local f = t and (t.NPCShoot_Primary or t.PrimaryAttack)
		if f then
			if t.NPCShoot_Primary then xpcall(f, __lemni_errhandler, w, src, dir) else xpcall(f, __lemni_errhandler, w) end
		end
		return
	end
	local src = muzzle_pos(st)
	local dir = E.trajectory(st, target, src, now)
	local wclass = IsValid(w) and w:GetClass() or ""
	if wd.rocket then
		st.missile = I.fire_missile(st.e, src, dir, wd.dmg, true, st.class == "npc_citizen" and citizen_laser(st) or nil)
		emit(st, wd.sound, 100, CHAN_WEAPON)
		return
	end
	local pellet = wclass == "weapon_shotgun" and (st.cls == 3 and PROF.SHOTGUN_VITAL or PROF.CONE[wclass]) or 0
	local hits = {}
	st.e:FireBullets({
		Attacker = st.e, Inflictor = IsValid(w) and w or st.e, Num = wd.pellets or 1, Src = src, Dir = dir, Spread = V(pellet, pellet, 0),
		Damage = wd.dmg or 0, AmmoType = wd.ammo, TracerName = wd.tracer, Tracer = 1,
		Callback = function(att, tr, dmg)
			if wd.dmgtype then dmg:SetDamageType(wd.dmgtype) end
			if wd.push then dmg:SetDamageForce(tr.Normal * wd.push) end
			hits[#hits + 1] = tr
		end,
	})
	weapon_effects(st, src, hits, wd)
	emit(st, wd.sound, 100, CHAN_WEAPON)
	if IsValid(w) then w:MuzzleFlash() else st.e:MuzzleFlash() end
end

PROF.GESTURE = { pistol = "ACT_GESTURE_RANGE_ATTACK_PISTOL", smg = "ACT_GESTURE_RANGE_ATTACK_SMG1", ar2 = "ACT_GESTURE_RANGE_ATTACK_AR2", shotgun = "ACT_GESTURE_RANGE_ATTACK_SHOTGUN" }
-- A scripted weapon with a clip counts its own ammunition: its code takes the cartridges, and may fill it.
function E.sync_clip(st)
	local w = st.weapon
	if not IsValid(w) or not SCRIPTED[IDX[w]] then return false end
	local size = w:GetMaxClip1()
	if size <= 0 then return false end
	st.wdef.clip, st.clip = size, w:Clip1()
	return true
end
-- The rest that begins and the number of shots of the burst after it (CAI_ShotRegulator::Reset): at the end of a burst, of a
-- reload, and when an NPC on the run loses its line of fire. Anything else that stops a burst only suspends it.
function E.rest(st, now)
	local wd = st.wdef
	if not wd then return end -- something took its weapon in the middle of a burst
	local reg = st.reg and st.reg.wd == wd and st.reg
	local b, p = reg and reg.burst or wd.burst or { 1, 3 }, reg and reg.rest or E.slow_shotgun(st) and { 1.2, 1.5 } or wd.rest or { 0.3, 0.6 }
	st.burst_left, st.next_fire = random(b[1], b[2]), now + p[1] + random() * (p[2] - p[1])
end
function E.slow_shotgun(st) return st.cls == 9 and IsValid(st.weapon) and st.weapon:GetClass() == "weapon_shotgun" and cvnum("hl2_episodic", 1) ~= 0 end
-- What changes after a burst (OnUpdateShotRegulator in the code of Valve): a companion next to its enemy fires twice as long and
-- rests less the time after, and the police slows down with its pistol when its enemy is far. An NPC that begins or resumes an
-- attack knows nothing of its enemy until it thinks again: under heavy fire, a companion seldom fires these long bursts.
E.CLOSE_REST = { 0.1, 0.2 }
function E.regulate(st, target)
	local wd, r = st.wdef, nil
	local pistol = st.class == "npc_metropolice" and wd == NW.weapon_pistol
	if pistol or bit.band(st.caps or 0, 268435456) ~= 0 then
		local d = st.e:GetPos():Distance(target:GetPos())
		if pistol then
			local f = (min(max(d, 180), 1800) - 180) / 1620
			r = { wd = wd, burst = { floor(4 - 2 * f), floor(8 - 3 * f) }, rest = { 0.6 + 0.6 * f, 1.2 + 0.8 * f } }
		elseif d <= 120 and st.conds and st.conds.COND_CAN_RANGE_ATTACK1 and st.attack_t ~= st.last_think then
			if cvnum("hl2_episodic", 1) ~= 0 then r, st.burst_left = { wd = wd, rest = E.CLOSE_REST }, random(10, 15)
			else
				local p = wd.rest or { 0.3, 0.6 }
				r, st.burst_left = { wd = wd, rest = { p[1] * 0.6, p[2] * 0.6 } }, st.burst_left * 2
			end
		end
	end
	st.reg = r
end
-- Without CAP_USE_SHOT_REGULATOR, an NPC that stands never rests between two attacks. Soldiers have bursts of their own; the
-- others, Grigori above all, shoot once per animation, whatever the delay of the weapon.
function E.unpaced(st) return st.brain == "sched" and bit.band(st.caps or 0, 16777216) == 0 end
-- They start their animation again with each shot and let it end, and so does anyone with a shotgun (TASK_RANGE_ATTACK1 in the
-- code of Valve).
function E.whole_shots(st) return E.unpaced(st) or st.wdef ~= nil and st.wdef.t == "shotgun" and st.brain == "sched" end
E.GUNFIRE = { weapon_pistol = true, weapon_smg1 = true, weapon_ar2 = true }
local function fire_tick(st, now)
	local t = st.firetarget
	if not IsValid(t) or not alive(t) or st.dead then st.firing = false return end
	-- A rocket launcher waits for the end of its last rocket.
	if now < (st.next_shot or 0) or IsValid(st.missile) then return end
	-- On the move, each shot needs a free line: a friend that steps in front stops the fire, not the burst.
	if st.movefire and st.conds and not st.conds.COND_CAN_RANGE_ATTACK1 then return end
	if st.brain ~= "turret" and not facing(st, t:GetPos(), st.movefire and 60 or 25) then return end
	local wd = st.wdef
	if not wd then st.firing = false return end
	shoot_once(st, t, now)
	-- As on stock, a shotgun is only heard where its bullets land.
	if E.GUNFIRE[IsValid(st.weapon) and st.weapon:GetClass()] then __lemni_int.add_hint(0x200001, st.e:GetPos(), 1500, 0.2, st.e, 4, t) end -- SOUND_COMBAT and SOUND_CONTEXT_GUNFIRE
	if not st.movefire then st.attacked = now
	else
		local g = _G[PROF.GESTURE[wd.t] or ""]
		if g then st.e:RestartGesture(g) end
	end
	if not E.sync_clip(st) then
		-- A clip of -1 means no magazine, as for a player: nothing to count nor to reload.
		st.clip = st.clip or wd.clip or 30
		if st.clip > 0 then
			st.clip = st.clip - 1
			if IsValid(st.weapon) then st.weapon:SetClip1(st.clip) end
		end
	end
	st.burst_left = (st.burst_left or 1) - 1
	local rate = E.slow_shotgun(st) and 0.8 or st.class == "npc_metropolice" and wd == NW.weapon_pistol and 0.2 + random() * 0.3 or wd.rate or 0.1
	if st.ts and st.ts.burst and E.whole_shots(st) then
		play(st, wd.act or "attack", true)
		rate = max(E.unpaced(st) and st.class ~= "npc_combine_s" and 0 or rate - 0.1, E.act_dur(st))
	end
	st.next_shot = now + rate
	if st.burst_left <= 0 or st.clip == 0 then
		st.firing = false
		E.rest(st, now)
		E.regulate(st, t)
		-- Soldiers that stand only wait for the pause of SCHED_COMBINE_RANGE_ATTACK1, and with a rocket launcher for the end of
		-- the last rocket, see AI.gather.
		if E.unpaced(st) and (wd.rocket or not st.movefire) then st.next_fire = now end
		if st.clip == 0 then st.need_reload = true end
	end
end

local function start_burst(st, target, now, walking)
	local wd = st.wdef
	-- A burst that was cut short goes on where it stopped, except without a regulator, for an NPC that stands.
	local anew = E.unpaced(st) and not walking
	if (st.burst_left or 0) <= 0 or anew then
		local b = wd.burst or { 1, 3 }
		st.burst_left = anew and st.class ~= "npc_combine_s" and 1 or random(b[1], b[2])
	end
	st.firing, st.attack_t = true, now
	st.firetarget = target
	st.next_shot = E.unpaced(st) and now or max(st.next_shot or 0, now)
	st.movefire = walking
	if not walking and st.npcstate ~= 4 then play(st, (wd.act or "attack")) end
end

local function pick_flee_point(st, from)
	local pos = st.e:GetPos()
	local away = pos - from
	away.z = 0
	local base = away:LengthSqr() > 1 and deg(atan2(away.y, away.x)) or random(0, 359)
	for _, off in ipairs({ 0, 35, -35, 70, -70, 110, -110 }) do
		local d = fwd_of(base + off + random(-15, 15))
		local p = pos + d * (250 + random() * 200)
		local tr = trace_hull(st, pos + V(0, 0, 18), p + V(0, 0, 18))
		if tr.Fraction > 0.4 then return tr.HitPos - V(0, 0, 18) end
	end
	return pos + fwd_of(base) * 200
end

local function random_point(st, rmin, rmax)
	local pos = st.e:GetPos()
	for _ = 1, 6 do
		local d = fwd_of(random(0, 359))
		local p = pos + d * (rmin + random() * (rmax - rmin))
		local tr = trace_hull(st, pos + V(0, 0, 18), p + V(0, 0, 18))
		if tr.Fraction > 0.5 then return tr.HitPos - V(0, 0, 18) end
	end
	return nil
end

E.LOOKV = { 0, 0, 0 }
local function look_poses(st, target)
	local m = st.m
	if not m then return end
	local look = m.__look
	if look == nil then
		look = false
		if pose_index(m, "aim_yaw") or pose_index(m, "head_yaw") then
			look = {}
			for k, name in ipairs({ "aim_yaw", "head_yaw", "aim_pitch", "head_pitch", "move_yaw" }) do
				local pi = pose_index(m, name)
				if pi then look[#look + 1] = { pi, k < 3 and 1 or k < 5 and 2 or 3 } end
			end
		end
		m.__look = look
	end
	if not look then return end
	local pos = st.e:GetPos()
	local val = E.LOOKV
	val[1], val[2], val[3] = 0, 0, st.moveyaw or 0
	if IsValid(target) then
		local tp = target:IsPlayer() and target:EyePos() or center_of(target)
		val[1] = normyaw(yawto(pos, tp) - st.yaw)
		val[2] = -deg(atan2(tp.z - eye_of(st).z, max(dist2d(tp, pos), 1)))
	end
	for k = 1, #look do
		local p = look[k]
		set_pose(st, p[1], val[p[2]])
	end
	-- An NPC that aims while it moves goes slower sideways or backwards than towards its enemy.
	if st.moveyaw then st.aimspeed = st.e:GetSequenceGroundSpeed(st.e:GetSequence()) end
end

-- The living players and where they are, read once per tick.
E.PLAYERS = { t = -1, n = 0, x = {}, y = {}, z = {} }
local function nearest_player(pos, maxd)
	local best, bd
	local P, now = E.PLAYERS, CurTime()
	if P.t ~= now then
		P.t, P.n = now, 0
		for _, p in ipairs(player.GetAll()) do
			if p:Alive() then
				local n, o = P.n + 1, p:GetPos()
				P.n, P[n], P.x[n], P.y[n], P.z[n] = n, p, o.x, o.y, o.z
			end
		end
	end
	local px, py, pz = pos.x, pos.y, pos.z
	for k = 1, P.n do
		local dx, dy, dz = P.x[k] - px, P.y[k] - py, P.z[k] - pz
		local d = sqrt(dx * dx + dy * dy + dz * dz)
		if d <= maxd and (not bd or d < bd) and valid(P[k]) then best, bd = P[k], d end
	end
	return best, bd
end

local function idle_behavior(st, now)
	if st.alert_until and now < st.alert_until then play(st, "angry") else play(st, "idle") end
	if now > (st.next_look or 0) then
		st.next_look = now + 1
		st.lookat = nearest_player(st.e:GetPos(), 300)
	end
end

local BRAINS = {}
BRAINS.none = function(st, now) end
BRAINS.static = function(st, now)
	if not st.moving then idle_behavior(st, now) end
end

BRAINS.human = function(st, now)
	local e = st.e
	local a = st.attack
	if a then
		if IsValid(a.target) then face(st, a.target:GetPos()) end
		if a.kind == "melee" and not a.didhit and now >= a.hit then a.didhit = true do_melee_hit(st, a) end
		if a.kind == "zap" and not a.didhit and now >= a.hit then a.didhit = true zap_hit(st, a) end
		if a.kind == "leap" then
			if E.leap_think(st, a, now) then st.attack = nil st.next_attack = now + (a.md.cooldown or 1) end
			if now > a.done then st.attack = nil st.leap = nil end
			return
		end
		if now >= a.done then st.attack = nil st.next_attack = now + (a.md.cooldown or 0.5) else return end
	end
	if st.reload_until then
		if now < st.reload_until then return end
		st.reload_until = nil
		E.fill_clip(st)
	end
	if st.need_reload and not st.firing then
		st.need_reload = false
		if has_act(st, "reload") then
			stop_move(st)
			play(st, "reload", true)
			st.reload_until = now + E.act_dur(st)
			return
		end
		E.fill_clip(st)
	end
	local en = st.enemy
	if st.busy_until and now < st.busy_until and not IsValid(en) then return end
	if IsValid(en) then
		st.npcstate = 3
		local pos = e:GetPos()
		local ep = en:GetPos()
		local dist = dist2d(ep, pos)
		local m = st.mem[en]
		local vis = m and now - m.last < 0.6
		local d = disp(st, en)
		st.lookat = en
		local wd = st.wdef
		local md = st.melee
		if d == D_FR or (not wd and not md and not st.def.leap and not st.def.zap) then
			if now > (st.next_flee or 0) or not st.moving then
				st.next_flee = now + 2.5
				st.flee = true
				move_to(st, pick_flee_point(st, ep), true, 48)
			end
			st.face_target = false
			if not st.moving then play(st, "cower") end
			return
		end
		st.flee = false
		local lp = st.def.leap
		if lp and vis and st.onground and now >= (st.next_attack or 0) and dist >= (lp.min or 0) and dist <= (lp.max or 200) then
			stop_move(st)
			face(st, ep)
			if facing(st, ep, 30) then start_leap(st, en, now, lp) end
			return
		end
		local reach = md and ((md.range or 50) + (st.radius or 16) + 16) or 0
		local zp = st.def.zap
		if zp and vis and dist <= zp.range and now >= (st.next_attack or 0) and dist > reach then
			stop_move(st)
			face(st, ep)
			if facing(st, ep, 20) then
				play(st, zp.act or "zap", true)
				local dur = seq_dur(st)
				st.attack = { kind = "zap", target = en, md = zp, t0 = now, hit = now + dur * (zp.hitfrac or 0.6), done = now + E.act_dur(st) }
				emit(st, zp.sound, 80, CHAN_WEAPON)
			end
			return
		end
		if md and (not wd or wd.t == "melee") then
			if vis and dist <= reach and abs(ep.z - pos.z) < 80 then
				stop_move(st)
				face(st, ep)
				if facing(st, ep, 35) and now >= (st.next_attack or 0) then start_melee(st, en, now, md) else play(st, "angry") end
			else
				move_to(st, vis and ep or (m and m.pos or ep), not st.def.norun, max(reach * 0.6, 20), vis and en or nil)
			end
			return
		end
		if md and vis and dist <= reach and now >= (st.next_attack or 0) then
			stop_move(st)
			face(st, ep)
			if facing(st, ep, 35) then start_melee(st, en, now, md) end
			return
		end
		if wd then
			local inrange = dist <= (wd.range or 1500) and dist >= (wd.minrange or 0)
			if vis and inrange then
				stop_move(st)
				face(st, ep)
				st.face_target = true
				if not st.firing then
					if now >= (st.next_fire or 0) and facing(st, ep, 20) then start_burst(st, en, now) else play(st, "angry") end
				end
			else
				st.firing = false
				st.face_target = false
				local goal = vis and ep or (m and m.pos or ep)
				if wd.minrange and dist < wd.minrange then goal = pick_flee_point(st, ep) end
				move_to(st, goal, true, 64, vis and en or nil)
			end
			return
		end
		move_to(st, ep, true, 64, en)
		return
	end
	st.firing = false
	st.face_target = false
	st.flee = false
	st.npcstate = (st.alert_until and now < st.alert_until) and 2 or 1
	local f = st.follow
	if IsValid(f) and alive(f) then
		local d = f:GetPos():Distance(e:GetPos())
		if d > 140 then
			move_to(st, f:GetPos(), d > 350, 90, f)
			return
		elseif st.moving and d < 100 then
			stop_move(st)
		end
		st.lookat = f
	else
		st.follow = nil
	end
	if st.medic and now > (st.next_heal or 0) then
		local p, d = nearest_player(e:GetPos(), 1000)
		if p and p:Health() < p:GetMaxHealth() * 0.75 and disp(st, p) == D_LI then
			if d > 90 then move_to(st, p:GetPos(), d > 300, 70, p) return end
			stop_move(st)
			face(st, p:GetPos())
			play(st, "ACT_CIT_HEAL", true)
			p:SetHealth(math.min(p:GetMaxHealth(), p:Health() + 25))
			p:EmitSound("HealthKit.Touch", 70)
			st.next_heal = now + 15
			st.busy_until = now + seq_dur(st)
			return
		end
	end
	if st.moving then return end
	if st.wander and now > (st.next_wander or 0) then
		st.next_wander = now + 4 + random() * 6
		local p = random_point(st, 80, 240)
		if p then move_to(st, p, false, 20) return end
	end
	idle_behavior(st, now)
end

BRAINS.bird = function(st, now)
	local e = st.e
	local pos = e:GetPos()
	local threat
	if not st.flying then
		for _, c in ipairs(candidates(now)) do
			if c ~= e and not NPCS[IDX[c]] or (NPCS[IDX[c]] and NPCS[IDX[c]].cls ~= 23) then
				if c ~= e and c:GetPos():DistToSqr(pos) < 220 * 220 then threat = c break end
			end
		end
	end
	if threat or (st.scared_until and now < st.scared_until and not st.flying) then
		st.flying = true
		st.fly = true
		st.allowfall = true
		st.fly_until = now + 2.5 + random() * 2
		local away = threat and (pos - threat:GetPos()) or fwd_of(random(0, 359))
		away.z = 0
		local dir = away:LengthSqr() > 1 and away:GetNormalized() or fwd_of(random(0, 359))
		local goal = pos + dir * (400 + random() * 300) + V(0, 0, 220 + random() * 120)
		local tr = util.TraceHull({ start = pos, endpos = goal, mins = st.mins, maxs = st.maxs, filter = e, mask = MASK_NPCSOLID })
		move_to(st, tr.HitPos, true, 30)
		emit(st, snd_of(st, "alert") or snd_of(st, "idle"))
		play(st, "fly", true)
		return
	end
	if st.flying then
		play(st, "fly")
		if now > (st.fly_until or 0) or not st.moving then
			local tr = util.TraceHull({ start = pos, endpos = pos - V(0, 0, 2000), mins = st.mins, maxs = st.maxs, filter = e, mask = MASK_NPCSOLID })
			if tr.Fraction < 1 and pos.z - tr.HitPos.z < 8 then
				st.flying = false
				st.fly = false
				st.onground = true
				st.allowfall = false
				stop_move(st)
				play(st, "land", true)
			else
				move_to(st, tr.HitPos, false, 4)
			end
		end
		return
	end
	if st.moving then return end
	if not st.next_wander then st.next_wander = now + 3 + random() * 5 end
	if now > st.next_wander then
		st.next_wander = now + 3 + random() * 5
		if random() < 0.5 then
			local p = random_point(st, 30, 90)
			if p then move_to(st, p, false, 8) return end
		end
		if random() < 0.3 then emit(st, snd_of(st, "idle"), 65) end
	end
	play(st, "idle")
end

BRAINS.manhack = function(st, now)
	local e = st.e
	local pos = e:GetPos()
	play(st, "fly")
	set_pose(st, "Panel1", 90)
	set_pose(st, "Panel2", 90)
	set_pose(st, "Panel3", 90)
	set_pose(st, "Panel4", 90)
	local en = st.enemy
	if IsValid(en) then
		-- It goes for the eyes.
		local tp = en:EyePos()
		st.face_target = true
		face(st, tp)
		if now < (st.next_attack or 0) then
			-- After a cut it hovers around its enemy for two to five seconds, as measured on stock.
			if not st.moving or now >= (st.next_swarm or 0) then
				st.next_swarm = now + 0.8
				local r = rad(deg(atan2(pos.y - tp.y, pos.x - tp.x)) + random(-40, 40))
				move_to(st, V(tp.x + cos(r) * 150, tp.y + sin(r) * 150, tp.z + random(-10, 30)), true, 10)
			end
			return
		end
		move_to(st, tp, true, 4, en)
		local at, lo, hi = en:GetPos(), en:OBBMins(), en:OBBMaxs()
		local x, y, z = max(at.x + lo.x - pos.x, pos.x - at.x - hi.x, 0), max(at.y + lo.y - pos.y, pos.y - at.y - hi.y, 0), max(at.z + lo.z - pos.z, pos.z - at.z - hi.z, 0)
		if x * x + y * y + z * z < 16 * 16 then
			-- One think of its blades; soldiers it fights suffer more.
			local amt = melee_amount(st.melee) * 0.105 * (en:IsPlayer() and 2 or en:GetClass() == "npc_combine_s" and 6 or 1)
			local dir = (en:WorldSpaceCenter() - pos):GetNormalized()
			st.next_attack, st.next_swarm = now + 2 + random() * 3, 0
			en:TakeDamageInfo(make_dmg(st, max(amt, 1), DMG_SLASH, pos, dir * amt * 100))
			emit(st, st.melee.hit, 80, CHAN_WEAPON)
			dir.z = 0
			if st.body then st.push = dir * -240 else set_pos(st, fly_step(st, pos, -dir, 20)) end
		end
		return
	end
	st.face_target = false
	if not st.next_wander then st.next_wander = now + 2 + random() * 3 end
	if not st.moving and now > st.next_wander then
		st.next_wander = now + 2 + random() * 3
		local p = pos + V(random(-120, 120), random(-120, 120), random(-30, 30))
		local tr = util.TraceLine({ start = pos, endpos = p - V(0, 0, 300), filter = e, mask = MASK_NPCSOLID })
		if tr.Hit and p.z - tr.HitPos.z < 40 then p.z = tr.HitPos.z + 50 end
		move_to(st, p, false, 10)
	end
end

BRAINS.scanner = function(st, now)
	local e = st.e
	local pos = e:GetPos()
	play(st, "idle")
	local target = st.enemy
	if not IsValid(target) and (st.thinkn or 99) >= 2 then target = nearest_player(pos, 1200) end
	if IsValid(target) then
		st.pvel = nil
		st.fvel = nil
		local tp = target:EyePos()
		local to = pos - tp
		to.z = 0
		local dir = to:LengthSqr() > 1 and to:GetNormalized() or fwd_of(st.yaw)
		local goal = tp + dir * 150 + V(0, 0, 50)
		if goal:Distance(pos) > 40 then move_to(st, goal, false, 30) end
		st.face_target = true
		face(st, tp)
		st.lookat = target
		if now > (st.next_photo or now + 3) and IsValid(st.enemy) and pos:Distance(tp) < 300 then
			emit(st, "NPC_CScanner.TakePhoto", 80)
		end
		if not st.next_photo or now > st.next_photo then st.next_photo = now + 6 + random() * 4 end
	else
		st.face_target = false
		if not st.moving then
			-- It drifts on the spot. From high up it comes down, and it keeps off the ground.
			if now >= (st.next_drift or 0) then
				local a = random() * 2 * math.pi
				st.next_drift, st.drift = now + 1 + random() * 2, V(cos(a) * 30, sin(a) * 30, random(-10, 10))
			end
			local high = trace_hull(st, pos, pos - V(0, 0, 2048)).Fraction * 2048
			local z = high > 300 and max(300 - high, -110) or high < 80 and min(80 - high, 60) or st.drift.z
			st.fvel, st.fvel_t, st.pvel = V(st.drift.x, st.drift.y, z), now, st.pvel or V(0, 0, 0)
		end
		if not st.next_wander then st.next_wander = now + 4 + random() * 2 end
		if not st.moving and now > st.next_wander then
			st.next_wander = now + 4
			st.pvel = nil
			st.fvel = nil
			move_to(st, pos + V(random(-200, 200), random(-200, 200), random(-20, 20)), false, 20)
		end
	end
end

BRAINS.roller = function(st, now)
	if st.fuse or now < (st.dazed or 0) then return end
	local e = st.e
	local pos = e:GetPos()
	local en = st.enemy
	if IsValid(en) then
		local tp = en:GetPos()
		if st.vphys then
			local ph = e:GetPhysicsObject()
			if IsValid(ph) then
				local d = V(tp.x - pos.x, tp.y - pos.y, 0)
				if d:LengthSqr() > 1 then
					d:Normalize()
					local v = ph:GetVelocity()
					local want = 400 - (v.x * d.x + v.y * d.y)
					if want > 0 then
						ph:Wake()
						ph:AddAngleVelocity(ph:WorldToLocalVector(V(-d.y, d.x, 0)) * min(want, 200))
					end
				end
			end
		else
			move_to(st, tp, true, 10, en)
		end
		if dist2d(tp, pos) < 40 and abs(tp.z - pos.z) < 60 and now >= (st.next_attack or 0) then
			st.next_attack = now + st.melee.cooldown
			local amt = melee_amount(st.melee)
			local dir = (tp - pos):GetNormalized()
			en:TakeDamageInfo(make_dmg(st, amt, DMG_SHOCK, target_pos(en), dir * amt * 100))
			if en:IsPlayer() then en:SetVelocity(dir * (st.melee.knock or 300) + V(0, 0, st.melee.knockup or 150)) end
			emit(st, st.melee.hit, 80)
		end
	else
		if st.moving and not IsValid(st.enemy) and st.goal and st.goal:Distance(pos) < 30 then stop_move(st) end
	end
	play(st, "idle")
end

BRAINS.turret = function(st, now)
	local e = st.e
	local en = st.enemy
	local pos = e:GetPos()
	local can
	if IsValid(en) then
		local ep = en:GetPos()
		local dy = abs(normyaw(yawto(pos, ep) - st.yaw))
		local m = st.mem[en]
		can = dy <= 60 and m and now - m.last < 0.6
	end
	if can then
		st.lookat = en
		if st.turret_state ~= "open" and st.turret_state ~= "opening" then
			st.turret_state = "opening"
			play(st, "open", true)
			st.open_at = now + seq_dur(st)
			emit(st, "NPC_FloorTurret.Deploy", 75)
			emit(st, "NPC_FloorTurret.Alert", 75)
		elseif st.turret_state == "opening" and now >= st.open_at then
			st.turret_state = "open"
		elseif st.turret_state == "open" then
			st.last_target = now
			if not st.firing and now >= (st.next_fire or 0) then
				start_burst(st, en, now)
				play(st, "fire")
			elseif not st.firing then
				play(st, "openidle")
			end
		end
	else
		st.firing = false
		if st.turret_state == "open" and now - (st.last_target or 0) > 3 then
			st.turret_state = "closing"
			play(st, "close", true)
			st.close_at = now + seq_dur(st)
			emit(st, "NPC_FloorTurret.Retire", 75)
		elseif st.turret_state == "closing" and now >= st.close_at then
			st.turret_state = "closed"
		elseif st.turret_state == "closed" or not st.turret_state then
			play(st, "closed")
		end
		if st.turret_state ~= "open" then st.lookat = nil end
	end
end

-- The weapons of an NPC (CBaseCombatCharacter::m_hMyWeapons): the active one is in its hands, the others are hidden.
function E.npc_weps(st)
	local l, n = st.weps or {}, 0
	st.weps = l
	for k = 1, #l do
		local w = l[k]
		l[k] = nil
		if IsValid(w) and w:GetOwner() == st.e then n = n + 1 l[n] = w end
	end
	return l
end
function E.npc_weps_sent(st)
	local l = E.npc_weps(st)
	for k = 1, max(#l, st.weps_sent or 0) do E.setint(st.idx, string.format("handle:m_hMyWeapons.%03d", k - 1), l[k] and IDX[l[k]] or -1) end
	st.weps_sent = #l
end
function E.npc_gun(st, wd)
	if st.maxrange then wd = setmetatable({ range = st.maxrange }, { __index = wd }) end
	st.wdef, st.wtype, st.melee = wd, wd.acts or wd.t, wd.melee or st.def.melee
	-- The model of a soldier has no animation for a rocket launcher: it carries one like an AR2.
	if wd.rocket and st.class == "npc_combine_s" then st.wtype = "ar2" end
end
function E.npc_hold(st, w, wd)
	local old, wi = st.weapon, IDX[w]
	st.put_away = IsValid(old) and old ~= w and old or nil
	if st.put_away then
		setpropi(IDX[old], "m_iState", 1)
		old:AddEffects(32)
	end
	setpropi(wi, "m_iState", 2)
	w:RemoveEffects(32)
	E.setint(st.idx, "handle:m_hActiveWeapon", wi)
	st.weapon = w
	E.npc_gun(st, wd)
	if not st.prof_forced then st.prof = PROF.calc(st, w:GetClass()) end
	st.clip = w:Clip1()
	st.actkey = nil
	st.next_fire, st.burst_left = CurTime() + 0.5, nil
end

local drop_weapon
do
-- Where the hand of an NPC holds the weapon: on the first bone that both have (CBaseCombatCharacter::Weapon_Drop).
-- To call once the weapon no longer follows anybody: it goes to the origin of the world.
local function hand_place(e, w)
	w:SetPos(V(0, 0, 0))
	w:SetAngles(A(0, 0, 0))
	for b = 0, (w:GetBoneCount() or 0) - 1 do
		local name = w:GetBoneName(b)
		local o = name and e:LookupBone(name)
		local hand, root = o and e:GetBoneMatrix(o), o and w:GetBoneMatrix(b)
		if hand and root and root:Invert() then
			hand = hand * root
			return hand:GetTranslation(), hand:GetAngles()
		end
	end
end
drop_weapon = function(st, w, vel, target)
	w = w or st.weapon
	if not IsValid(w) then return end
	local wi, e = IDX[w], st.e
	E.setint(wi, "parent", -1)
	E.setint(wi, "effects", 0)
	E.setint(wi, "handle:m_hOwner", -1)
	w:SetOwner(NULL)
	setpropi(wi, "m_iState", 0)
	E.npc_weps_sent(st)
	local held = w == st.weapon
	if held then
		E.setint(st.idx, "handle:m_hActiveWeapon", -1)
		st.weapon = nil
		st.wdef = st.def.gun
		st.wtype = nil
		st.melee = st.def.melee
		st.actkey = nil
	end
	-- It gives full magazines, but only what kills two like itself with a submachine gun.
	local t = TABLES[w]
	if not t or not t.Primary then
		E.full_clip(w)
		local dmg = w:GetClass() == "weapon_smg1" and cvnum("sk_plr_dmg_smg1", 4) or 0
		if dmg > 0 then w:SetClip1(floor(e:GetMaxHealth() / dmg * 2)) end
	else
		if (tonumber(t.Primary.ClipSize) or -1) >= 0 then w:SetClip1(tonumber(t.Primary.DefaultClip) or 0) end
		if t.Secondary and (tonumber(t.Secondary.ClipSize) or -1) >= 0 then w:SetClip2(tonumber(t.Secondary.DefaultClip) or 0) end
	end
	local pos, ang = hand_place(e, w)
	if not pos then pos, ang = e:GetPos() + V(0, 0, (st.eye or 40) - 20) + fwd_of(st.yaw) * 10, A(0, st.yaw, 0) end
	vel = vel or target and E.toss(e, pos, target) or e:GetForward() * random(64, 128)
	E.drop_weapon(w, e, pos, ang, vel, 0)
	if held and st.scripted then call_ent(e, "OnActiveWeaponChanged", IsValid(w) and w or NULL, NULL) end
end
end

local function weapon_def_for(w, class)
	local nw = NW[class]
	if nw then return nw end
	local t = TABLES[w]
	local hold = t and w:GetHoldType() or "smg"
	local ty = HOLD_TO_T[tostring(hold):lower()] or "smg"
	local d = { t = ty, dmg = (t and t.Primary and t.Primary.Damage) or 5, rate = 0.01, burst = { 1, 1 }, rest = { 0.3, 0.66 }, spread = 0.04, clip = (t and t.Primary and t.Primary.ClipSize and t.Primary.ClipSize > 0 and t.Primary.ClipSize) or 30, range = 1500, minrange = 24, model = t and t.WorldModel }
	if t and t.GetNPCRestTimes then local ok, a, b = pcall(t.GetNPCRestTimes, w) if ok and a then d.rest = { a, b or a } end end
	if t and t.GetNPCBurstSettings then local ok, a, b, r = pcall(t.GetNPCBurstSettings, w) if ok and a then d.burst = { a, b or a } if r then d.rate = r end end end
	if ty == "melee" then d.melee = { range = 48, dmg = d.dmg > 5 and d.dmg or 20, dmgtype = DMG_CLUB, act = "melee", hitfrac = 0.35, cooldown = 0.6 } end
	return d
end

function E.npc_take(st, w)
	local e, class = st.e, w:GetClass()
	local wi, ei, t = IDX[w], st.idx, TABLES[w]
	w:SetOwner(e)
	local wd = weapon_def_for(w, class)
	local wm = wd.model or (t and t.WorldModel)
	if wm and wm ~= "" then
		w:SetModel(wm)
		setpropi(wi, "m_iWorldModelIndex", util.PrecacheModel(wm) or 0)
	end
	E.setint(wi, "physdestroy", 1)
	E.setint(wi, "handle:m_hOwner", ei)
	E.setint(wi, "effects", EF_BONEMERGE + EF_BONEMERGE_FASTCULL)
	w:SetMoveType(0)
	if w:GetSolid() == 0 then w:SetSolid(2) end
	w:SetSolidFlags(132) -- FSOLID_NOT_SOLID and FSOLID_USE_TRIGGER_BOUNDS
	w:SetCollisionGroup(11)
	E.setint(wi, "parent", ei)
	setpropi(wi, "m_iParentAttachment", 0)
	E.first_ammo(w, e)
	if not t or not t.Primary then w:SetClip1(wd.clip or -1) end
	table.insert(E.npc_weps(st), w)
	E.npc_weps_sent(st)
	E.npc_hold(st, w, wd)
	return wd
end
-- It has the weapon in hand: what the weapon may have changed in Equip counts, such as its hold type, its clip or its bursts.
function E.npc_equipped(st, w)
	local e, old = st.e, st.put_away
	call_ent(w, "Equip", e)
	if old and IsValid(old) then call_ent(old, "Holster", NULL) end
	if not IsValid(w) or st.weapon ~= w then return IsValid(w) and w or NULL end
	if SCRIPTED[IDX[w]] then
		local wd = weapon_def_for(w, w:GetClass())
		E.npc_gun(st, wd)
		if w:GetMaxClip1() <= 0 then w:SetClip1(wd.clip) elseif w:Clip1() <= 0 then w:SetClip1(w:GetMaxClip1()) end
	end
	st.clip = w:Clip1()
	if st.scripted then call_ent(e, "OnActiveWeaponChanged", IsValid(old) and old or NULL, w) end
	return IsValid(w) and w or NULL
end
function E.npc_owns(st, class)
	for _, w in ipairs(E.npc_weps(st)) do if w:GetClass() == class then return w end end
end
-- The NPC takes in hand a weapon it already has, if the Holster of the other one lets it.
function E.npc_select(st, w)
	local old = st.weapon
	if IsValid(old) and old ~= w and TABLES[old] and TABLES[old].Holster and not call_ent(old, "Holster", w) then return end
	if old ~= w then
		E.npc_hold(st, w, weapon_def_for(w, w:GetClass()))
		if st.scripted then call_ent(st.e, "OnActiveWeaponChanged", IsValid(old) and old or NULL, w) end
	end
	call_ent(w, "Deploy")
end
-- The weapons of an NPC that has not spawned: it takes them again at its spawn, without telling them a second time.
E.EARLY = setmetatable({}, { __mode = "k" })
function E.npc_arms(e)
	local st = NPCS[IDX[e]]
	return st and st.e == e and st or E.EARLY[e]
end
function E.npc_early(st)
	local before = E.EARLY[st.e]
	E.EARLY[st.e] = nil
	for _, w in ipairs(before and E.npc_weps(before) or {}) do E.npc_take(st, w) end
end
local function npc_give(st, class)
	local e, w = st.e, E.npc_owns(st, class)
	if w then E.npc_select(st, w) return w end
	w = ents.Create(class)
	if not IsValid(w) then return NULL end
	if not w:IsWeapon() then w:Remove() return NULL end
	-- The weapon knows its owner before Initialize, as on stock.
	w:SetOwner(e)
	w:SetPos(e:GetPos())
	call_ent(w, "OwnerChanged")
	if IsValid(w) then w:Spawn() end
	if not IsValid(w) then return NULL end
	E.npc_take(st, w)
	return E.npc_equipped(st, w)
end

local function become_ragdoll(st, e, dmg, electric)
	if st and st.ragdolled then return NULL end
	if st then st.ragdolled = true end
	if not e:GetModel() or e:GetModel() == "" or st and st.def.hidden then e:Remove() return NULL end
	-- Electricity shakes the body, which the blow itself does not push.
	return __lemni_npc_death_ragdoll(e, not electric and dmg or nil, { velocity = st and st.vel or nil, server = electric, collisiongroup = electric and 1 or nil })
end

local function npc_cleanup(st)
	if st.loopsnd then pcall(function() st.loopsnd:Stop() end) st.loopsnd = nil end
	if st.squad and SQUADS[st.squad] then SQUADS[st.squad][st.e] = nil end
end

local function npc_die(st, dmg)
	if st.dead then return end
	st.dead = true
	st.firing = false
	st.attack = nil
	local e = st.e
	local i = st.idx
	if e:Health() > 0 then E.setint(i, "health", 0) end
	setpropi(i, "m_lifeState", 1)
	stop_move(st)
	npc_cleanup(st)
	local attacker = dmg and dmg:GetAttacker() or NULL
	local inflictor = dmg and dmg:GetInflictor() or NULL
	local types = dmg and dmg:GetDamageType() or 0
	-- How its body and its weapon dissolve: type 1 with electricity, which always leaves the body on the server.
	local electric = bit.band(types, DMG_SHOCK) ~= 0
	local dissolve = bit.band(types, 67108864) ~= 0 and not st.def.undissolved and (electric and 1 or 0) or nil -- DMG_DISSOLVE
	if st.class == "npc_combine_s" or st.class == "npc_metropolice" then E.npc_drops(st, attacker) end
	voice(st, "die")
	__lemni_hrun("OnNPCKilled", e, attacker, inflictor)
	for _, o in pairs(SCRIPTED) do
		if o ~= e and o:IsNextBot() and valid(o) then call_ent(o, "OnOtherKilled", e, dmg) end
	end
	if IsValid(st.weapon) then
		local w = st.weapon
		if e:HasSpawnFlags(8192) then w:Remove() else
			local ph = e:GetPhysicsObject()
			drop_weapon(st, w, dmg and E.death_push(e, dmg) / (IsValid(ph) and max(ph:GetMass(), 1) or 85) or V(0, 0, 0))
		end
		if dissolve and IsValid(w) then w:Dissolve(dissolve, 0, V(0, 0, 0)) end
	end
	for _, w in ipairs(E.npc_weps(st)) do w:Remove() end
	if e:HasSpawnFlags(8) then
		local hk = ents.Create(st.def.ally and "item_healthvial" or "item_healthvial")
		if IsValid(hk) then hk:SetPos(e:GetPos() + V(0, 0, 20)) hk:Spawn() end
	end
	if st.def.died and st.def.died(st, dmg) then return end
	setpropi(i, "m_lifeState", 2)
	if bit.band(types, 4194304) ~= 0 then e:Remove() return end -- DMG_REMOVENORAGDOLL
	local body = become_ragdoll(st, e, dmg, dissolve == 1)
	if dissolve then (IsValid(body) and body or e):Dissolve(dissolve, 0, V(0, 0, 0)) end
end

local BLOOD_FX = { [0] = 0, [1] = 1, [2] = 1, [4] = 1, [5] = 0, [6] = 1 }
local function bleed(st, dmg)
	local bc = st.blood or 0
	if bc < 0 or bc == 3 then
		if bc == 3 then
			local ed = EffectData()
			ed:SetOrigin(dmg:GetDamagePosition())
			ed:SetNormal(-dmg:GetDamageForce():GetNormalized())
			ed:SetMagnitude(1)
			ed:SetScale(1)
			util.Effect("MetalSpark", ed)
		end
		return
	end
	local ed = EffectData()
	local p = dmg:GetDamagePosition()
	if p:LengthSqr() < 1 then p = st.e:WorldSpaceCenter() end
	local f = dmg:GetDamageForce()
	local n = f:LengthSqr() > 0 and -f:GetNormalized() or V(0, 0, 1)
	ed:SetOrigin(p)
	ed:SetNormal(n)
	ed:SetScale(4)
	ed:SetMagnitude(1)
	ed:SetColor(bc)
	ed:SetFlags(3)
	util.Effect("BloodImpact", ed, true, true)
	if f:LengthSqr() > 0 then
		local dir = f:GetNormalized()
		util.Decal(BLOOD_FX[bc] == 1 and "YellowBlood" or "Blood", p, p + dir * 96, st.e)
	end
end
-- A scripted NPC takes its damage itself, but the blow of a trace draws its blood.
E.scripted_blood = function(e, dmg)
	local st = NPCS[IDX[e]]
	if st and st.e == e and st.scripted and dmg:GetDamage() >= 1 and bit.band(dmg:GetDamageType(), 256) == 0 then bleed(st, dmg) end -- DMG_SHOCK
end

local function npc_damage(st, dmg)
	if st.dead or st.godmode then return false end
	local e = st.e
	local amt = dmg:GetDamage()
	if amt <= 0 then return false end
	if st.def.resist then
		local took
		amt, took = st.def.resist(st, dmg, amt)
		if amt <= 0 then return took or false end
	end
	if st.def.nohealth then return false end
	local attacker = dmg:GetAttacker()
	bleed(st, dmg)
	local acc = (st.dmgacc or 0) + amt
	local whole = floor(acc)
	st.dmgacc = acc - whole
	if whole <= 0 then return false end
	local hp = E.health_after(e:Health(), whole)
	E.setint(st.idx, "health", hp)
	__lemni_int.add_hint(1, e:GetPos(), 1024, 0.5, e, 5) -- SOUND_COMBAT, SOUNDENT_CHANNEL_INJURY
	if IsValid(attacker) and (attacker:IsNPC() or attacker:IsPlayer()) then st.last_dmg = CurTime() end
	-- A wound shows at once, and AI.gather keeps it for the next think.
	local light, heavy = E.wound(st, dmg, amt)
	if light or heavy then
		st.light, st.heavy = light or st.hurt ~= nil and st.light, heavy or st.hurt ~= nil and st.heavy
		st.hurt = CurTime()
		st.conds.COND_LIGHT_DAMAGE, st.conds.COND_HEAVY_DAMAGE = st.light or nil, st.heavy or nil
	end
	if st.class == "npc_hunter" and st.npcstate ~= 4 then E.hunter_flinch(st, dmg) end
	if IsValid(attacker) and attacker ~= e then
		-- What its enemy did to it lately: the police goes for cover above a limit.
		if attacker == st.enemy then
			local now = CurTime()
			st.enemy_dmg = (now - (st.enemy_dmg_t or -10) <= 3 and st.enemy_dmg or 0) + amt
			st.enemy_dmg_t = now
		end
		st.last_attacker = attacker
		local d = disp(st, attacker)
		if (d == D_HT or d == D_FR) and not attacker:IsFlagSet(65536) then -- FL_NOTARGET
			remember(st, attacker, CurTime()).dmg = CurTime()
			if not IsValid(st.enemy) then set_enemy(st, attacker, CurTime()) end
		end
		if st.brain == "bird" then st.scared_until = CurTime() + 1 end
	end
	if hp > 0 and CurTime() > (st.next_pain or 0) then
		st.next_pain = CurTime() + 1 + random()
		voice(st, "pain")
	end
	if hp <= 0 then npc_die(st, dmg) elseif st.def.hurt then st.def.hurt(st, dmg) end
	return true
end

local function base_npc_state(e, def, class)
	local i = IDX[e]
	local st = ANIM[i]
	if not st or st.e ~= e then st = new_anim(e) end
	st.npc = true
	st.class = class
	st.def = def
	st.brain = def.brain or "static"
	st.cls = def.cls or 0
	st.blood = def.blood or 0
	st.enemy = NULL
	st.mem = setmetatable({}, { __mode = "k" })
	st.entrel = setmetatable({}, { __mode = "k" })
	st.classrel = {}
	st.ignore = setmetatable({}, { __mode = "k" })
	st.yaw = e:GetAngles().y
	st.ideal_yaw = st.yaw
	st.yawspeed = def.yawspeed or def.fly and 36 or nil
	st.npcstate = 0
	st.lookdist = def.lookdist or 2048
	st.fovdot = E.FOV[class] or 0.5
	st.onground = def.fly and true or false
	st.fly = def.fly
	st.step = def.step or 18
	st.eye = def.eye or 64
	st.prof = def.prof or 1
	st.caps = 0
	st.conds = {}
	st.next_think = CurTime() + 0.001
	st.thinkn = 0
	st.sched = nil
	st.vel = V(0, 0, 0)
	st.vz = 0
	NPCS[i] = st
	-- Chosen now, and not when it dies.
	local s = state(e)
	if s.serverrag == nil then s.serverrag = cvnum("ai_serverragdolls", 0) ~= 0 end
	return st
end

local function init_poses(st)
	local m = st.m
	if not m then return end
	for k, p in ipairs(m.pose) do
		local lo, hi = min(p.start, p["end"]), max(p.start, p["end"])
		local v = 0
		if v < lo then v = lo elseif v > hi then v = hi end
		set_pose(st, k - 1, v)
	end
end

local function apply_hull(st, e)
	local def = st.def
	local b = def.bounds or HULLS[def.hull or 0] or HULLS[0]
	local mn, mx = V(b[1], b[2], b[3]), V(b[4], b[5], b[6])
	if def.vphys and e:PhysicsInit(6) then
		st.vphys = true
		e:PhysWake()
		e:SetCollisionGroup(def.collision or 9)
		if def.sflags then e:AddSolidFlags(def.sflags) end
		if def.vbounds then e:SetCollisionBounds(mn, mx) end
		st.mins, st.maxs = e:OBBMins(), e:OBBMaxs()
		st.radius = max(abs(st.mins.x), abs(st.maxs.x))
		E.setint(st.idx, "prop:m_nSurroundType", 0)
		return
	end
	st.mins, st.maxs = mn, mx
	st.radius = max(abs(b[1]), abs(b[4]))
	e:SetCollisionBounds(mn, mx)
	e:SetSolid(2)
	e:SetMoveType(def.movetype or (def.fly and 4 or 3))
	e:SetCollisionGroup(def.collision or 9)
	if def.sflags then e:AddSolidFlags(def.sflags) end
	E.setint(st.idx, "prop:m_takedamage", def.takedamage or 2)
	E.setint(st.idx, "prop:m_nSurroundType", 0)
end

local NPC_CAPS = { npc_alyx = 2141199425, npc_antlion = 1572995, npc_antlionguard = 67633281, npc_barney = 2141199425, npc_breen = 597694529, npc_citizen = 2141199425, npc_clawscanner = 67637380, npc_combine_s = 1822956609, npc_crow = 1, npc_cscanner = 67637380, npc_dog = 41949185, npc_eli = 597694529, npc_fisherman = 2141199425, npc_fastzombie = 67764235, npc_fastzombie_torso = 67764235, npc_gman = 41949185, npc_headcrab = 67239937, npc_headcrab_black = 67239937, npc_headcrab_fast = 67239937, npc_headcrab_poison = 67239937, npc_hunter = 76415105, npc_kleiner = 597694529, npc_magnusson = 597694529, npc_manhack = 67633156, npc_metropolice = 1839209537, npc_monk = 580918337, npc_mossman = 597694529, npc_pigeon = 1, npc_poisonzombie = 68026369, npc_rollermine = 67239937, npc_seagull = 1, npc_stalker = 67239937, npc_vortigaunt = 2122980417, npc_zombie = 67633153, npc_zombie_torso = 67633153, npc_zombine = 67633153 }
-- EFL_NO_DISSOLVE and EFL_NO_MEGAPHYSCANNON_RAGDOLL, which scripts read.
local EFLAGS = {}
for flags, classes in pairs({
	[134217728] = "antlionguard rollermine helicopter turret_floor turret_ceiling",
	[268435456] = "barney breen citizen eli kleiner mossman",
	[402653184] = "alyx clawscanner cscanner gman magnusson manhack strider combinegunship combinedropship",
}) do for class in string.gmatch(classes, "%S+") do EFLAGS["npc_" .. class] = flags end end
local function npc_init(e, class, def)
	if __lemni_precache_chain then __lemni_precache_chain(class) end
	def = def or DEFS[class]
	if not def then
		if SKIP[class] then return end
		local mdl = e:GetModel()
		def = { hull = 0, hp = 100, cls = 0, brain = "static", eye = 64, model = (mdl and mdl ~= "") and mdl or nil }
	end
	local st = base_npc_state(e, def, class)
	local i = st.idx
	st.caps = NPC_CAPS[class] or 0
	local kv = state(e).kv
	local sf = tonumber(kvget(kv, "spawnflags") or "") or e:GetSpawnFlags()
	if sf ~= 0 then E.setint(i, "prop:m_spawnflags", sf) end
	-- SF_NPC_LONG_RANGE: it sees further, and its weapons have no maximum range.
	if bit.band(sf, 256) ~= 0 then st.maxrange, st.lookdist = 1e9, max(st.lookdist, 6000) end
	-- SF_METROPOLICE_MID_RANGE_ATTACK, which wins over the other one.
	if class == "npc_metropolice" and bit.band(sf, 33554432) ~= 0 then st.maxrange, st.lookdist = 3500, 3500 end
	if class == "npc_breen" and bit.band(sf, 131072) ~= 0 then st.cls = 9 end
	if class == "npc_ichthyosaur" then st.cls = 4 end
	if def.idlestart then st.npcstate = 1 end
	if class == "npc_citizen" then
		local hostile = kvget(kv, "Hostile")
		if hostile and hostile ~= "0" then st.hostile = true st.cls = 9 end
	end
	if class == "npc_manhack" and bit.band(sf, 2097152) ~= 0 then st.cls = 2 end
	if class == "npc_rollermine" and bit.band(sf, 262144) ~= 0 then st.cls = 24 end
	if class == "npc_turret_floor" and bit.band(sf, 512) ~= 0 then st.cls = 2 end
	local cur = e:GetModel()
	local mdl = def.model
	if type(mdl) == "function" then mdl = mdl(e, kv, cur) elseif cur and cur ~= "" and class ~= "npc_citizen" then mdl = cur end
	if mdl and def.fallback and not __lemni_model_info(mdl) then mdl = def.fallback end
	if mdl and mdl ~= "" and mdl ~= cur then e:SetModel(mdl) end
	st.m = minfo(e:GetModel() or "")
	st.medic = class == "npc_citizen" and bit.band(sf, 131072) ~= 0
	if class == "npc_combine_s" then
		local lm = (e:GetModel() or ""):lower()
		if lm:find("super_soldier") then
			st.elite = true
			st.prof = 3
		end
		st.grenades = floor(tonumber(kvget(kv, "NumGrenades") or "") or 0)
		st.next_gren = CurTime() + 1
	end
	apply_hull(st, e)
	if EFLAGS[class] then e:AddEFlags(EFLAGS[class]) end
	local fl = ({ npc_turret_floor = 0, npc_barnacle = 131072, npc_turret_ceiling = 131072, npc_combine_camera = 131072, npc_bullseye = 16384, npc_combinegunship = 18432, npc_combinedropship = 18432, npc_helicopter = 149504, npc_strider = 149504, npc_ichthyosaur = 4343808 })[class] or (def.fly and 149504 or 147456)
	if fl ~= 0 then e:AddFlags(fl) end
	st.groundflag = fl ~= 0 and bit.band(fl, 2048) == 0 and (def.movetype or (def.fly and 4 or 3)) == 3
	local sfl = ({ npc_turret_floor = 0, npc_rollermine = 80, npc_helicopter = 3, npc_combinegunship = 3, npc_combinedropship = 3, npc_strider = 19 })[class] or 16
	if sfl ~= 0 then e:AddSolidFlags(sfl) end
	if def.hidden then e:AddEffects(EF_NODRAW) end
	local hp = def.hp
	if type(hp) == "table" then hp = skill(hp[1], hp[2]) end
	if st.elite then hp = skill("sk_combine_guard_health", 70) end
	hp = floor(hp or 100)
	local kvhp = tonumber(kvget(kv, "health") or "")
	if kvhp and kvhp > 0 then hp = kvhp end
	e:SetHealth(hp)
	e:SetMaxHealth(hp)
	setpropi(i, "m_bloodColor", st.blood)
	if not def.fly then E.model_eye(st) end
	if st.class == "npc_combine_s" then st.eye = 66 end -- COMBINE_EYE_STANDING_POSITION in the code of Valve
	setprop(i, "m_vecViewOffset[2]", st.eye)
	st.dropfloor = not def.fly and not def.nodrop and bit.band(sf, 4) == 0
	setpropi(i, "m_lifeState", 0)
	setpropi(i, "m_bFadeCorpse", bit.band(sf, 512) ~= 0 and 1 or 0)
	st.fadecorpse = bit.band(sf, 512) ~= 0
	if def.skins and e:GetSkin() == 0 then e:SetSkin(random(0, def.skins - 1)) end
	if class == "npc_antlionguard" then
		local cb = kvget(kv, "cavernbreed")
		if cb and cb ~= "0" then e:SetSkin(1) setpropi(i, "m_bCavernBreed", 1) end
	end
	if class == "npc_turret_floor" and st.cls == 2 then e:SetSkin(1) end
	if class == "npc_barnacle" then
		local p0 = e:GetPos()
		local alt = 128
		local tr = util.TraceLine({ start = p0, endpos = p0 - V(0, 0, 2048), filter = e, mask = MASK_NPCSOLID })
		if tr.Hit then alt = min(2048, (p0.z - tr.HitPos.z) * 0.5) end
		setprop(i, "m_flAltitude", alt)
		E.setvec(i, "prop:m_vecRoot", p0.x, p0.y, p0.z)
		E.setvec(i, "prop:m_vecTip", p0.x, p0.y, p0.z - alt)
	end
	if def.headcrab then
		for _, g in ipairs(def.headcrab) do e:SetBodygroup(g, 1) end
	end
	if class == "npc_manhack" then
		local bg = e:FindBodygroupByName("blades")
		if bg and bg >= 0 then e:SetBodygroup(bg, 1) end
	end
	local sq = kvget(kv, "squadname")
	if sq and sq ~= "" then e:SetSquad(sq) end
	st.wdef = def.gun
	st.wtype = def.gun and nil
	st.melee = def.melee
	if def.loop and CreateSound then
		local ok, s = pcall(CreateSound, e, def.loop)
		if ok and s then st.loopsnd = s pcall(function() s:PlayEx(0.6, 100) end) end
	end
	local pos = e:GetPos()
	if not def.fly and not def.nogravity then
		local tr = trace_hull(st, pos + V(0, 0, 1), pos - V(0, 0, 2))
		st.onground = tr.Fraction < 1 and not tr.StartSolid
		if tr.StartSolid then
			st.onground = true
			Msg(string.format("NPC %s stuck in wall--level design error at (%.2f %.2f %.2f)\n", class or e:GetClass(), pos.x, pos.y, pos.z))
		end
	end
	if def.brain == "turret" then st.turret_state = "closed" end
	E.npc_early(st)
	local eq = kvget(kv, "additionalequipment")
	if eq and eq ~= "" and eq ~= "none" and eq ~= "0" then npc_give(st, eq) end
	if class == "npc_metropolice" and IsValid(st.weapon) and st.weapon:GetClass() == "weapon_pistol" and (tonumber(kvget(kv, "weapondrawn") or "") or 0) == 0 then
		st.undrawn = st.weapon
		st.weapon:AddEffects(EF_NODRAW)
	end
	init_poses(st)
	play(st, def.brain == "turret" and "closed" or (def.fly and "fly" or "idle"), true)
	if E.FLYERS[class] then E.fly_init(st) end
	if def.spawned then def.spawned(st) end
	return st
end


local function scripted_init(e)
	local pre = STATE[e]
	local st = base_npc_state(e, { brain = "lua", hull = 0, cls = 8, eye = 64 }, CLASSES[e])
	st.scripted = true
	st.caps = pre and pre.caps or 0
	st.hull = pre and pre.hull or 0
	st.brain = "lua"
	local t = TABLES[e]
	st.cls = (t and t.m_iClass) or 8
	st.yawspeed = (t and t.m_fMaxYawSpeed) or 200
	if e:OBBMaxs():LengthSqr() < 1 then e:SetCollisionBounds(V(-13, -13, 0), V(13, 13, 72)) end
	-- It moves with the hull of its kind, whatever its box.
	local hb = HULLS[pre and pre.hull or 0] or HULLS[0]
	st.mins, st.maxs = V(hb[1], hb[2], hb[3]), V(hb[4], hb[5], hb[6])
	st.radius = max(abs(st.mins.x), abs(st.maxs.x))
	-- What the stock server adds after Initialize. The health stays what the script chose, even none.
	e:SetMaxHealth(e:Health())
	e:AddFlags(147456) -- FL_NPC, FL_AIMTARGET
	e:AddSolidFlags(16) -- FSOLID_NOT_STANDABLE
	E.setint(st.idx, "prop:m_takedamage", 2)
	st.groundflag = e:GetMoveType() == 3
	st.blood = e:GetBloodColor()
	st.m = minfo(e:GetModel() or "")
	E.model_eye(st)
	setprop(st.idx, "m_vecViewOffset[2]", st.eye)
	local pos = e:GetPos()
	local tr = trace_hull(st, pos + V(0, 0, 1), pos - V(0, 0, 2))
	st.onground = tr.Fraction < 1 or tr.StartSolid
	local kv = state(e).kv
	E.npc_early(st)
	local eq = kvget(kv, "additionalequipment")
	if eq and eq ~= "" and eq ~= "none" then npc_give(st, eq) end
	init_poses(st)
	play(st, "idle", true)
	return st
end

local TASKNAMES = { "TASK_INVALID", "TASK_RESET_ACTIVITY", "TASK_WAIT", "TASK_ANNOUNCE_ATTACK", "TASK_WAIT_FACE_ENEMY", "TASK_WAIT_FACE_ENEMY_RANDOM", "TASK_WAIT_PVS", "TASK_SUGGEST_STATE", "TASK_TARGET_PLAYER", "TASK_SCRIPT_WALK_TO_TARGET", "TASK_SCRIPT_RUN_TO_TARGET", "TASK_SCRIPT_CUSTOM_MOVE_TO_TARGET", "TASK_MOVE_TO_TARGET_RANGE", "TASK_MOVE_TO_GOAL_RANGE", "TASK_MOVE_AWAY_PATH", "TASK_GET_PATH_AWAY_FROM_BEST_SOUND", "TASK_SET_GOAL", "TASK_GET_PATH_TO_GOAL", "TASK_GET_PATH_TO_ENEMY", "TASK_GET_PATH_TO_ENEMY_LKP", "TASK_GET_CHASE_PATH_TO_ENEMY", "TASK_GET_PATH_TO_ENEMY_LKP_LOS", "TASK_GET_PATH_TO_ENEMY_CORPSE", "TASK_GET_PATH_TO_PLAYER", "TASK_GET_PATH_TO_ENEMY_LOS", "TASK_GET_FLANK_RADIUS_PATH_TO_ENEMY_LOS", "TASK_GET_FLANK_ARC_PATH_TO_ENEMY_LOS", "TASK_GET_PATH_TO_RANGE_ENEMY_LKP_LOS", "TASK_GET_PATH_TO_TARGET", "TASK_GET_PATH_TO_TARGET_WEAPON", "TASK_CREATE_PENDING_WEAPON", "TASK_GET_PATH_TO_HINTNODE", "TASK_STORE_LASTPOSITION", "TASK_CLEAR_LASTPOSITION", "TASK_STORE_POSITION_IN_SAVEPOSITION", "TASK_STORE_BESTSOUND_IN_SAVEPOSITION", "TASK_STORE_BESTSOUND_REACTORIGIN_IN_SAVEPOSITION", "TASK_REACT_TO_COMBAT_SOUND", "TASK_STORE_ENEMY_POSITION_IN_SAVEPOSITION", "TASK_GET_PATH_TO_COMMAND_GOAL", "TASK_MARK_COMMAND_GOAL_POS", "TASK_CLEAR_COMMAND_GOAL", "TASK_GET_PATH_TO_LASTPOSITION", "TASK_GET_PATH_TO_SAVEPOSITION", "TASK_GET_PATH_TO_SAVEPOSITION_LOS", "TASK_GET_PATH_TO_RANDOM_NODE", "TASK_GET_PATH_TO_BESTSOUND", "TASK_GET_PATH_TO_BESTSCENT", "TASK_RUN_PATH", "TASK_WALK_PATH", "TASK_WALK_PATH_TIMED", "TASK_WALK_PATH_WITHIN_DIST", "TASK_WALK_PATH_FOR_UNITS", "TASK_RUN_PATH_FLEE", "TASK_RUN_PATH_TIMED", "TASK_RUN_PATH_FOR_UNITS", "TASK_RUN_PATH_WITHIN_DIST", "TASK_STRAFE_PATH", "TASK_CLEAR_MOVE_WAIT", "TASK_SMALL_FLINCH", "TASK_BIG_FLINCH", "TASK_DEFER_DODGE", "TASK_FACE_IDEAL", "TASK_FACE_REASONABLE", "TASK_FACE_PATH", "TASK_FACE_PLAYER", "TASK_FACE_ENEMY", "TASK_FACE_HINTNODE", "TASK_PLAY_HINT_ACTIVITY", "TASK_FACE_TARGET", "TASK_FACE_LASTPOSITION", "TASK_FACE_SAVEPOSITION", "TASK_FACE_AWAY_FROM_SAVEPOSITION", "TASK_SET_IDEAL_YAW_TO_CURRENT", "TASK_RANGE_ATTACK1", "TASK_RANGE_ATTACK2", "TASK_MELEE_ATTACK1", "TASK_MELEE_ATTACK2", "TASK_RELOAD", "TASK_SPECIAL_ATTACK1", "TASK_SPECIAL_ATTACK2", "TASK_FIND_HINTNODE", "TASK_FIND_LOCK_HINTNODE", "TASK_CLEAR_HINTNODE", "TASK_LOCK_HINTNODE", "TASK_SOUND_ANGRY", "TASK_SOUND_DEATH", "TASK_SOUND_IDLE", "TASK_SOUND_WAKE", "TASK_SOUND_PAIN", "TASK_SOUND_DIE", "TASK_SPEAK_SENTENCE", "TASK_WAIT_FOR_SPEAK_FINISH", "TASK_SET_ACTIVITY", "TASK_RANDOMIZE_FRAMERATE", "TASK_SET_SCHEDULE", "TASK_SET_FAIL_SCHEDULE", "TASK_SET_TOLERANCE_DISTANCE", "TASK_SET_ROUTE_SEARCH_TIME", "TASK_CLEAR_FAIL_SCHEDULE", "TASK_PLAY_SEQUENCE", "TASK_PLAY_PRIVATE_SEQUENCE", "TASK_PLAY_PRIVATE_SEQUENCE_FACE_ENEMY", "TASK_PLAY_SEQUENCE_FACE_ENEMY", "TASK_PLAY_SEQUENCE_FACE_TARGET", "TASK_FIND_COVER_FROM_BEST_SOUND", "TASK_FIND_COVER_FROM_ENEMY", "TASK_FIND_LATERAL_COVER_FROM_ENEMY", "TASK_FIND_BACKAWAY_FROM_SAVEPOSITION", "TASK_FIND_NODE_COVER_FROM_ENEMY", "TASK_FIND_NEAR_NODE_COVER_FROM_ENEMY", "TASK_FIND_FAR_NODE_COVER_FROM_ENEMY", "TASK_FIND_COVER_FROM_ORIGIN", "TASK_DIE", "TASK_WAIT_FOR_SCRIPT", "TASK_PUSH_SCRIPT_ARRIVAL_ACTIVITY", "TASK_PLAY_SCRIPT", "TASK_PLAY_SCRIPT_POST_IDLE", "TASK_ENABLE_SCRIPT", "TASK_PLANT_ON_SCRIPT", "TASK_FACE_SCRIPT", "TASK_PLAY_SCENE", "TASK_WAIT_RANDOM", "TASK_WAIT_INDEFINITE", "TASK_STOP_MOVING", "TASK_TURN_LEFT", "TASK_TURN_RIGHT", "TASK_REMEMBER", "TASK_FORGET", "TASK_WAIT_FOR_MOVEMENT", "TASK_WAIT_FOR_MOVEMENT_STEP", "TASK_WAIT_UNTIL_NO_DANGER_SOUND", "TASK_WEAPON_FIND", "TASK_WEAPON_PICKUP", "TASK_WEAPON_RUN_PATH", "TASK_WEAPON_CREATE", "TASK_ITEM_PICKUP", "TASK_ITEM_RUN_PATH", "TASK_USE_SMALL_HULL", "TASK_FALL_TO_GROUND", "TASK_WANDER", "TASK_FREEZE", "TASK_GATHER_CONDITIONS", "TASK_IGNORE_OLD_ENEMIES", "TASK_DEBUG_BREAK", "TASK_ADD_HEALTH", "TASK_ADD_GESTURE_WAIT", "TASK_ADD_GESTURE", "TASK_GET_PATH_TO_INTERACTION_PARTNER", "TASK_PRE_SCRIPT", "TASK_FACE_INTERACTION_ANGLES" }
local TASKID = {}
for k, n in ipairs(TASKNAMES) do TASKID[n] = k - 1 end

local ACT_NAMES
local function act_name(act)
	if type(act) == "string" then return act end
	if not ACT_NAMES then
		ACT_NAMES = {}
		for k, v in pairs(_G) do
			if type(k) == "string" and k:sub(1, 4) == "ACT_" and type(v) == "number" and ACT_NAMES[v] == nil then ACT_NAMES[v] = k end
		end
	end
	return ACT_NAMES[act]
end
__lemni_act_name = act_name
local function act_num(name) if not name then return -1 end return _G[name] or -1 end

local function task_complete(st)
	if not st.task then return end
	st.task = nil
	call_ent(st.e, "OnTaskComplete")
end
-- `code`: AI_TaskFailureCode_t, or the words of an addon.
local function task_fail(st, code)
	st.task = nil
	if TABLES[st.e] and TABLES[st.e].OnTaskFailed then call_ent(st.e, "OnTaskFailed", tonumber(code) or 0, type(code) == "string" and code or nil) return end
	local t = TABLES[st.e]
	if t and t.ScheduleFinished then
		xpcall(t.ScheduleFinished, __lemni_errhandler, st.e)
	end
end

-- CAI_BaseNPC::TranslateActivity: a model that cannot run walks, and the other way round.
function E.resolve_act(st, act)
	local name = act_name(act)
	if not name then return nil end
	local tr = call_ent(st.e, "TranslateActivity", act)
	local n = type(tr) == "number" and tr > 0 and act_name(tr) or name
	if has_act(st, n) then return n end
	if n ~= name and has_act(st, name) then return name end
	return name == "ACT_RUN" and "ACT_WALK" or name == "ACT_WALK" and "ACT_RUN" or n
end
function E.set_act_num(st, act)
	if st.act_num == act then return end
	st.act_num = act
	call_ent(st.e, "OnChangeActivity", act)
end
local function scripted_play_act(st, act)
	-- An activity that already plays is not translated again (CAI_BaseNPC::SetActivity).
	if st.act_num == act and st.act_seq == st.seq and (st.loops or not st.seqdone) then return true end
	local name = E.resolve_act(st, act)
	if not name then return false end
	E.set_act_num(st, act)
	local ok = play(st, name)
	st.act_seq = st.seq
	return ok
end
-- CAI_BaseNPC::SetIdealActivity: it always translates, and may change of sequence within the same activity.
function E.ideal_act(st, act)
	st.ideal_act = act
	local name = act_name(act)
	if name == "ACT_DO_NOT_DISTURB" then return end
	name = E.resolve_act(st, act)
	local en = name and act_entry(st, name)
	if not en then return end
	E.set_act_num(st, act)
	local q = pick(st.m, en.list)
	if q ~= st.seq or (st.seqdone and not st.loops) then
		st.actkey, st.actname = name, en.name
		set_seq(st, q, true)
		set_rate(st, 1)
	end
	st.act_seq = st.seq
end
function E.move_act(st) return st.move_act or act_num(st.run and "ACT_RUN" or "ACT_WALK") end

local function goal_pos(st, kind)
	local e = st.e
	if kind == "enemy" then return IsValid(st.enemy) and st.enemy:GetPos() or nil end
	if kind == "enemylkp" then local m = IsValid(st.enemy) and st.mem[st.enemy] return m and m.pos or (IsValid(st.enemy) and st.enemy:GetPos()) or nil end
	if kind == "target" then return IsValid(st.target) and st.target:GetPos() or nil end
	if kind == "player" then local p = nearest_player(e:GetPos(), 1e9) return p and p:GetPos() or nil end
	if kind == "last" then return st.lastpos end
	if kind == "save" then return st.savepos or st.lastpos end
	if kind == "goal" then return st.navgoal end
	return nil
end

local function sched_set_move(st, pos, run, tol)
	if pos then return move_to(st, pos, run, tol or 32) ~= false end
	return false
end
local function sched_start(st, id, now)
	local s = { id = id, t0 = now }
	st.sched = s
	st.had_sched, st.rest_until = true, nil
	call_ent(st.e, "StartEngineSchedule", id)
	if id == 1 or id == 9 or id == 5 or id == 8 or id == 15 or id == 12 or id == 14 or id == 20 then
		s.until_t = now + 1 + random() * 2
		if id == 12 or id == 14 or id == 5 then s.face = "enemy" elseif id == 20 then s.face = "target" end
	elseif id == 3 or id == 2 or id == 10 or id == 16 or id == 74 or id == 75 or id == 76 or id == 77 then
		local p = random_point(st, 100, 300)
		if not p then s.done = true elseif sched_set_move(st, p, id == 77 or id == 76, 24) then s.move = true s.until_t = now + 8 else s.id = 81 s.until_t = now + 1 end
	elseif id == 17 or id == 21 then
		s.chase = id == 17 and "enemy" or "target"
		s.until_t = now + 6
		local p = goal_pos(st, s.chase)
		if not p then s.done = true s.fail = true else sched_set_move(st, p, true, 64) s.move = true end
	elseif id == 71 or id == 72 then
		if not sched_set_move(st, st.lastpos, id == 72, 24) then s.done = true else s.move = true s.until_t = now + 20 end
	elseif id == 43 or id == 44 or id == 39 then
		local en = st.enemy
		if not IsValid(en) then s.done = true else
			face(st, en:GetPos())
			scripted_play_act(st, act_num("ACT_RANGE_ATTACK1"))
			if st.actkey ~= "ACT_RANGE_ATTACK1" then play(st, "attack", true) end
			s.attack = true
			s.until_t = now + max(0.3, E.act_dur(st))
			if st.wdef and st.wdef.t ~= "melee" then start_burst(st, en, now) end
		end
	elseif id == 41 or id == 42 then
		local en = st.enemy
		if not IsValid(en) then s.done = true else
			start_melee(st, en, now, st.melee or { range = 50, dmg = 10, dmgtype = DMG_CLUB, act = "melee", hitfrac = 0.4, cooldown = 0.5 })
			s.melee = true
		end
	elseif id == 27 or id == 32 or id == 33 or id == 24 or id == 25 or id == 30 or id == 68 or id == 29 or id == 28 or id == 83 then
		local from = IsValid(st.enemy) and st.enemy:GetPos() or st.e:GetPos() + fwd_of(st.yaw) * 100
		sched_set_move(st, pick_flee_point(st, from), id ~= 24, 32)
		s.move = true
		s.until_t = now + 6
	elseif id == 51 or id == 50 then
		play(st, "reload", true)
		s.until_t = now + E.act_dur(st)
		E.fill_clip(st)
	else
		s.until_t = now + 0.5
	end
end
local function sched_finish(st)
	if not st.sched then return end
	st.sched = nil
	call_ent(st.e, "EngineScheduleFinish")
end
local function sched_tick(st, now)
	local s = st.sched
	if not s then return end
	if s.done then sched_finish(st) return end
	if s.face then local p = goal_pos(st, s.face) if p then face(st, p) end end
	if s.chase then
		local p = goal_pos(st, s.chase)
		if not p then stop_move(st) sched_finish(st) return end
		if p:Distance(st.e:GetPos()) <= 72 then stop_move(st) sched_finish(st) return end
		move_to(st, p, true, 64)
	end
	if s.melee then
		local a = st.attack
		if a and not a.didhit and now >= a.hit then a.didhit = true do_melee_hit(st, a) end
		if not a or now >= a.done then st.attack = nil sched_finish(st) end
		return
	end
	if s.move and (st.arrived or st.failed or not st.moving) then stop_move(st) sched_finish(st) return end
	if s.until_t and now >= s.until_t then
		if s.move then stop_move(st) end
		sched_finish(st)
	end
end

-- The searches for a place that scripted NPCs share with the others (npc_ai.lua).
E.SHARED_TASKS = {}
for _, n in ipairs({ "TASK_GET_PATH_TO_ENEMY_LOS", "TASK_GET_PATH_TO_ENEMY_LKP_LOS", "TASK_GET_PATH_TO_RANGE_ENEMY_LKP_LOS", "TASK_GET_FLANK_RADIUS_PATH_TO_ENEMY_LOS", "TASK_GET_FLANK_ARC_PATH_TO_ENEMY_LOS", "TASK_FIND_COVER_FROM_ENEMY", "TASK_FIND_LATERAL_COVER_FROM_ENEMY", "TASK_FIND_NODE_COVER_FROM_ENEMY", "TASK_FIND_FAR_NODE_COVER_FROM_ENEMY", "TASK_FIND_NEAR_NODE_COVER_FROM_ENEMY", "TASK_FIND_BACKAWAY_FROM_SAVEPOSITION", "TASK_FIND_COVER_FROM_ORIGIN", "TASK_MOVE_AWAY_PATH" }) do E.SHARED_TASKS[n] = true end
local function task_start(st, id, data, now)
	local name = TASKNAMES[id + 1] or ""
	local t = { id = id, name = name, data = data, t0 = now }
	st.task = t
	local n = tonumber(data) or 0
	if name == "TASK_WAIT" or name == "TASK_WAIT_PVS" or name == "TASK_WAIT_FACE_ENEMY" then t.until_t = now + n if name == "TASK_WAIT_FACE_ENEMY" then t.face = "enemy" end
	elseif name == "TASK_WAIT_RANDOM" or name == "TASK_WAIT_FACE_ENEMY_RANDOM" then t.until_t = now + random() * n
	elseif name == "TASK_WAIT_INDEFINITE" then t.forever = true
	elseif name:find("^TASK_FACE_") then
		local k = name == "TASK_FACE_ENEMY" and "enemy" or name == "TASK_FACE_TARGET" and "target" or name == "TASK_FACE_PLAYER" and "player" or (name == "TASK_FACE_LASTPOSITION" and "last") or (name == "TASK_FACE_SAVEPOSITION" and "save") or nil
		local p = k and goal_pos(st, k)
		if p then face(st, p) t.facepos = p else task_complete(st) end
	elseif E.SHARED_TASKS[name] then
		if __lemni_npc_ai.T[name](st, n, now) then task_complete(st) else task_fail(st, name:find("COVER") and 8 or name:find("LOS") and 10 or name:find("BACKAWAY") and 7 or 11) end
	elseif name:find("^TASK_GET_PATH_TO_") or name == "TASK_GET_CHASE_PATH_TO_ENEMY" or name == "TASK_SET_GOAL" then
		local k = "goal"
		if name:find("ENEMY_LKP") then k = "enemylkp" elseif name:find("ENEMY") then k = "enemy" elseif name:find("TARGET") then k = "target" elseif name:find("PLAYER") then k = "player" elseif name:find("LASTPOSITION") then k = "last" elseif name:find("SAVEPOSITION") then k = "save" end
		local p
		if name == "TASK_GET_PATH_TO_RANDOM_NODE" then p = random_point(st, 64, max(128, n)) else p = goal_pos(st, k) end
		local ge
		if k == "enemy" then ge = st.enemy elseif k == "target" then ge = st.target elseif k == "player" then ge = nearest_player(st.e:GetPos(), 1e9) end
		st.navgoal_ent = IsValid(ge) and ge or nil
		if p then st.navgoal = p task_complete(st) else task_fail(st, 11) end
	elseif name == "TASK_WANDER" then
		st.navgoal = random_point(st, 64, max(128, n > 0 and n or 300))
		if st.navgoal then task_complete(st) else task_fail(st, 11) end
	elseif name:find("^TASK_RUN_PATH") or name:find("^TASK_WALK_PATH") or name == "TASK_STRAFE_PATH" then
		st.move_act, st.move_seq = nil, nil
		if st.navgoal then
			local ge = st.navgoal_ent
			if IsValid(ge) then
				local r = (st.maxs and st.maxs.x or 13) + ge:OBBMaxs().x + 12
				move_to(st, ge:GetPos(), name:find("RUN") ~= nil, r, ge)
			else
				move_to(st, st.navgoal, name:find("RUN") ~= nil)
			end
		end
		task_complete(st)
	elseif name == "TASK_WAIT_FOR_MOVEMENT" or name == "TASK_WAIT_FOR_MOVEMENT_STEP" then
		if not st.moving then task_complete(st) end
	elseif name == "TASK_STOP_MOVING" then stop_move(st) task_complete(st)
	elseif name == "TASK_SET_ACTIVITY" or name == "TASK_RESET_ACTIVITY" then
		if name == "TASK_SET_ACTIVITY" then scripted_play_act(st, n) end
		task_complete(st)
	elseif name == "TASK_PLAY_SEQUENCE" or name == "TASK_PLAY_SEQUENCE_FACE_ENEMY" or name == "TASK_PLAY_SEQUENCE_FACE_TARGET" or name == "TASK_PLAY_PRIVATE_SEQUENCE" then
		local an = act_name(n)
		if an then play(st, an, true) end
		t.anim = true
		if name:find("ENEMY") then t.face = "enemy" elseif name:find("TARGET") then t.face = "target" end
	elseif name == "TASK_RANGE_ATTACK1" or name == "TASK_RANGE_ATTACK2" or name == "TASK_SPECIAL_ATTACK1" then
		local en = st.enemy
		if IsValid(en) then face(st, en:GetPos()) end
		scripted_play_act(st, act_num(name == "TASK_RANGE_ATTACK2" and "ACT_RANGE_ATTACK2" or "ACT_RANGE_ATTACK1"))
		if st.actname ~= "ACT_RANGE_ATTACK1" then play(st, "attack", true) end
		if IsValid(en) and st.wdef and st.wdef.t ~= "melee" then start_burst(st, en, now) end
		t.anim = true
		t.face = "enemy"
		t.until_t = now + max(0.3, E.act_dur(st))
	elseif name == "TASK_MELEE_ATTACK1" or name == "TASK_MELEE_ATTACK2" then
		local en = st.enemy
		start_melee(st, en, now, st.melee or { range = 50, dmg = 10, dmgtype = DMG_CLUB, act = "melee", hitfrac = 0.4, cooldown = 0.5 })
		t.melee = true
	elseif name == "TASK_RELOAD" then
		play(st, "reload", true)
		t.until_t = now + E.act_dur(st)
		E.fill_clip(st)
	elseif name == "TASK_TARGET_PLAYER" then
		st.target = nearest_player(st.e:GetPos(), 1e9) or st.target
		task_complete(st)
	elseif name == "TASK_SET_SCHEDULE" then
		task_complete(st)
		sched_start(st, n, now)
	elseif name == "TASK_STORE_LASTPOSITION" then st.lastpos = st.e:GetPos() task_complete(st)
	elseif name == "TASK_CLEAR_LASTPOSITION" then st.lastpos = nil task_complete(st)
	elseif name == "TASK_STORE_ENEMY_POSITION_IN_SAVEPOSITION" then st.savepos = IsValid(st.enemy) and st.enemy:GetPos() or st.savepos task_complete(st)
	elseif name == "TASK_STORE_POSITION_IN_SAVEPOSITION" then st.savepos = st.e:GetPos() task_complete(st)
	elseif name == "TASK_SET_IDEAL_YAW_TO_CURRENT" then st.ideal_yaw = st.yaw task_complete(st)
	elseif name == "TASK_SOUND_IDLE" then voice(st, "idle") task_complete(st)
	elseif name == "TASK_SOUND_ANGRY" or name == "TASK_SOUND_WAKE" then voice(st, "alert") task_complete(st)
	elseif name == "TASK_SOUND_PAIN" then voice(st, "pain") task_complete(st)
	elseif name == "TASK_SOUND_DIE" or name == "TASK_SOUND_DEATH" then voice(st, "die") task_complete(st)
	elseif name == "TASK_DIE" then local d = __lemni_newdmg() d:SetDamage(st.e:Health()) d:SetAttacker(st.e) npc_die(st, d)
	else
		task_complete(st)
	end
end
local function task_tick(st, now)
	local t = st.task
	if not t then return end
	if t.face then local p = goal_pos(st, t.face) if p then face(st, p) end end
	if t.facepos then
		if abs(normyaw(st.ideal_yaw - st.yaw)) < 5 then task_complete(st) end
		return
	end
	if t.melee then
		local a = st.attack
		if a and not a.didhit and now >= a.hit then a.didhit = true do_melee_hit(st, a) end
		if not a or now >= a.done then st.attack = nil task_complete(st) end
		return
	end
	if t.name == "TASK_WAIT_FOR_MOVEMENT" or t.name == "TASK_WAIT_FOR_MOVEMENT_STEP" then
		if st.failed then st.failed = false task_fail(st, 13) call_ent(st.e, "OnMovementFailed") return end
		if not st.moving then task_complete(st) call_ent(st.e, "OnMovementComplete") end
		return
	end
	if t.forever then return end
	if t.anim and not t.until_t then
		if st.seqdone or (st.si and st.si.looping and now - t.t0 >= seq_dur(st)) then task_complete(st) end
		return
	end
	if t.until_t and now >= t.until_t then task_complete(st) end
end

local function lua_npc_think(st, now)
	local e = st.e
	local t = TABLES[e]
	if t and t.m_iClass then st.cls = t.m_iClass end
	if t and t.m_fMaxYawSpeed then st.yawspeed = t.m_fMaxYawSpeed end
	if not state(e).fullhull then
		-- Where there is room, it leaves the box of its model for the hull of its kind.
		local p = e:GetPos()
		local tr = trace_hull(st, p, p + V(0, 0, 1))
		if not tr.StartSolid and tr.Fraction == 1 then NPCMeta.SetHullSizeNormal(e) end
	end
	sense(st, now)
	sched_tick(st, now)
	local f = t and t.RunAI
	if type(f) == "function" then
		xpcall(f, __lemni_errhandler, e)
	elseif not st.sched then
		local sel = t and t.SelectSchedule
		if type(sel) == "function" then
			xpcall(sel, __lemni_errhandler, e)
		end
	end
	if st.task then task_tick(st, now) end
	if st.moving and not st.attack and not st.firing then
		local act = E.move_act(st)
		st.ideal_act = act
		scripted_play_act(st, act)
		st.move_played = act
	elseif not st.moving and st.move_played then
		if st.act_num == st.move_played and st.act_seq == st.seq and not st.sched_lock then
			st.ideal_act = act_num("ACT_IDLE")
			if not scripted_play_act(st, st.ideal_act) then play(st, "idle") end
		end
		st.move_played = nil
	end
end

local function think(st, now)
	st.thinkn = (st.thinkn or 0) + 1
	if st.weapon and not IsValid(st.weapon) then
		st.weapon = nil
		st.wdef, st.melee = st.def.gun, st.def.melee
	end
	if st.npcstate == 0 and not st.def.nostate then st.npcstate = 1 end
	if st.scene_until and now < st.scene_until then
		sense(st, now)
		return
	end
	if st.brain == "lua" then return lua_npc_think(st, now) end
	if st.def.brain == "turret" and E.turret_down(st, now) then return end
	if st.def.heals then E.ally_heal(st, now) end
	if st.def.drowns then
		local p = st.e:GetPos()
		if bit.band(util.PointContents(V(p.x, p.y, p.z + 4)), 32) ~= 0 then
			local q = st.m and st.m.seqbyname and st.m.seqbyname["drown"]
			if q and st.seq ~= q then
				stop_move(st)
				st.actkey = "drown"
				set_seq(st, q, true)
			end
			return
		end
	end
	sense(st, now)
	if st.sched then
		sched_tick(st, now)
		-- A manhack or a scanner under orders leaves its own flight aside.
		if st.sched and st.fly then return end
	end
	local b = BRAINS[st.brain] or BRAINS.static
	b(st, now)
	if not IsValid(st.enemy) and now > (st.next_idle_snd or 0) then
		st.next_idle_snd = now + 8 + random() * 12
		if random() < 0.5 then voice(st, "idle", 70) end
	end
end

-- The fall of an NPC and the speed that it was given, in steps of a tenth of a second.
local function fall_tick(st, now, dt)
	-- A scripted NPC moves each time it thinks, which it can ask to do sooner.
	local soon = st.scripted and I.THINK_NEXT[st.idx]
	if soon and soon ~= st.soon then
		local gap = max(soon * E.TICK - now, E.TICK)
		st.soon = soon
		if st.kick and gap < 0.099 then st.step_at, st.step_last = now, max(st.step_last or 0, now - gap) end
	end
	if now < (st.step_at or 0) - 0.0001 then return end
	local sdt = now - (st.step_last or (now - dt))
	st.step_last = now
	st.step_at = now + 0.1
	if st.vz and st.vz ~= 0 then
		st.vel = V(st.vel and st.vel.x or 0, st.vel and st.vel.y or 0, st.vz)
		st.vz = 0
	end
	if sdt > 0 then step_phys(st, min(sdt, 0.25)) end
end
-- What SetVelocity gave, with half a tick of it added, as the engine does.
local function take_given(st)
	local v = st.given
	st.given = nil
	E.npc_throw(st, v * (1 + 0.5 * E.TICK))
end

local function npc_tick(st, now, dt)
	if st.npcstate == 0 and not st.ticked then st.ticked = true if not st.def.nostate then st.npcstate = 1 end end
	if st.vphys then
		local a = st.e:GetAngles()
		st.yaw, st.ideal_yaw = a.y, a.y
		st.onground = true
		if st.def.brain == "turret" then
			local ph = st.e:GetPhysicsObject()
			local up = st.e:GetUp()
			if IsValid(ph) and up.z >= 0.5 and up.z < 0.99999 and now >= (st.unsteady or 0) and ph:GetVelocity():LengthSqr() < 90000 and ph:GetAngleVelocity():LengthSqr() < 8100 then
				local axis = up:Cross(V(0, 0, 1))
				axis:Normalize()
				local ang = math.deg(math.acos(math.Clamp(up.z, -1, 1)))
				local la = ph:WorldToLocalVector(axis)
				local cur = ph:GetAngleVelocity():Dot(la)
				local want = min(ang / dt, 25)
				if abs(want - cur) > 0.01 then ph:AddAngleVelocity(la * (want - cur)) end
			end
		end
		if st.firing then fire_tick(st, now) end
		st.lookn = ((st.lookn or st.idx) + 1) % 3
		if st.lookn == 0 then look_poses(st, st.lookat) end
		return
	end
	if st.dropfloor then
		st.dropfloor = nil
		local e = st.e
		if IsValid(e) and not IsValid(e:GetParent()) then
			local p = e:GetPos()
			local tr = util.TraceHull({ start = V(p.x, p.y, p.z + 0.1), endpos = V(p.x, p.y, p.z - 2048), mins = st.mins, maxs = st.maxs, filter = e, mask = MASK_NPCSOLID })
			if not tr.StartSolid and tr.Hit then
				set_pos(st, tr.HitPos)
				st.onground = false
				st.vz = 0
				st.vel = V(0, 0, -cvnum("sv_gravity", 600) * engine.TickInterval())
				st.step_last = now
				st.step_at = now + 0.001
			end
		end
	end
	local own = st.scripted and E.override_move(st, now) and st.moving
	if st.given then take_given(st) end
	if st.leap then leap_tick(st, now, dt)
	elseif own then st.macc = nil
	elseif st.kick and not (st.fly and st.moving) or not st.fly and not st.moving and not st.climbing and not st.navjump and not st.def.nogravity then
		fall_tick(st, now, dt)
	else
		st.step_last = now
		if st.glide then E.glide_tick(st)
		else
			st.macc = (st.macc or (st.idx % 3) * dt) + dt
			local need = (st.moving or not st.onground or st.pvel or st.body) and 0 or 0.2
			if st.macc >= need then
				local mdt = min(st.macc, 0.25)
				st.macc = 0
				local n = not st.fly and E.glide_ticks(st, now)
				if st.body then E.fly_body(st, now, mdt, fly_tick) elseif st.fly then fly_tick(st, now, mdt) elseif n then ground_tick(st, now, n * E.TICK, n) else ground_tick(st, now, mdt) end
			end
		end
	end
	local og = (st.onground and st.groundflag) and true or false
	if st.flog ~= og then
		st.flog = og
		if og then st.e:AddFlags(1) else st.e:RemoveFlags(1) end
	end
	if st.face_target and IsValid(st.enemy) and not st.moving then face(st, st.enemy:GetPos()) end
	-- A scripted NPC that turns itself (UpdateYaw) does not turn twice.
	if now >= (st.own_yaw or 0) then face_tick(st, dt) end
	-- A shot only leaves when the NPC thinks, right after it has checked that its line of fire is free.
	if st.firing and st.last_think == now then fire_tick(st, now) end
	-- It aims its body when it thinks, like stock: the clients fill in what is between.
	if st.last_think == now and (st.brain ~= "lua" or st.lookat) then look_poses(st, st.lookat) end
end

local function auto_advance(st, dt)
	local t = TABLES[st.e]
	return st.npc or (t and t.AutomaticFrameAdvance)
end

local CVARS_MADE = false
-- Nothing to do before something happens to it: no enemy, no way to go, no gesture under way.
function E.npc_at_rest(st)
	return st.onground and not (st.moving or st.kick or st.given or st.pvel or st.firing or st.attack or st.vphys or st.fly or st.dropfloor or st.scene_until or IsValid(st.enemy))
end
-- rusty_entity_hibernation and rusty.SetHibernation: whether an NPC at rest can wait for the next interval.
function E.npc_far(st, humans, d2)
	local policy = E.hib_policy[st.e] or E.hib_class[st.class]
	if policy or not d2 then return policy == 2 end
	local o = st.e:GetPos()
	for i = 1, #humans do
		if o:DistToSqr(humans[i]) <= d2 then return false end
	end
	return true
end
local function npc_frame(now)
	if not CVARS_MADE then
		CVARS_MADE = true
		cvnum("ai_disabled", 0)
		cvnum("ai_ignoreplayers", 0)
		cvnum("ai_serverragdolls", 0)
	end
	local dt = engine.TickInterval and engine.TickInterval() or 0.015
	local disabled = cvnum("ai_disabled", 0) ~= 0
	local keys, npcs = {}, 0
	for i, st in pairs(ANIM) do
		keys[#keys + 1] = i
		if st.npc and not st.dead then npcs = npcs + 1 end
	end
	-- NPCs that spawn together would all think in the same tick, ten times per second. Like stock
	-- (ai_rebalance_thinks), each tick takes its share and the others wait for the next one.
	local turns = max(4, math.ceil(npcs * dt / 0.1) + 1)
	local d2, humans = E.hib_d2, nil
	if d2 or next(E.hib_policy) or next(E.hib_class) then
		humans = {}
		for _, p in ipairs(player.GetHumans()) do humans[#humans + 1] = p:GetPos() end
	end
	for _, i in ipairs(keys) do
		local st = ANIM[i]
		local e = st and st.e
		if not st then
		elseif not valid(e) or IDX[e] ~= i then
			if st.npc then npc_cleanup(st) end
			ANIM[i] = nil
			NPCS[i] = nil
		elseif st.npc then
			if humans and now < (st.rest_until or 0) and not st.dead and E.npc_at_rest(st) then
				st.rest_from = st.rest_from or now - dt
			elseif not st.dead then
				local step = dt
				if st.rest_from then step, st.rest_from = now - st.rest_from, nil end
				if now >= st.next_think and turns > 0 then
					turns = turns - 1
					-- Its animation goes on when it thinks, as on stock, and the clients fill in what is between.
					anim_tick(st, st.anim_dt or 0)
					st.anim_dt = 0
					st.next_think = now + 0.1
					st.think_dt, st.last_think = now - (st.last_think or now - 0.1), now
					-- Without its AI, an NPC still moves on the spot.
					E.layers_think(st, st.think_dt)
					if not disabled then
						local ok, err = pcall(think, st, now)
						if not ok then ErrorNoHalt("[npc] " .. tostring(err) .. "\n") end
					end
					if humans and valid(e) and E.npc_at_rest(st) and E.npc_far(st, humans, d2) then st.rest_until = now + (E.hib_iv or 1) end
				end
				if not disabled then
					local ok, err = pcall(npc_tick, st, now, min(step, 0.1))
					if not ok then ErrorNoHalt("[npc] " .. tostring(err) .. "\n") end
				elseif st.body then E.fly_body(st, now, min(step, 0.1))
				elseif st.given or st.kick then
					if st.given then take_given(st) end
					-- Its first step counts for a whole think, as on stock.
					if now - (st.step_last or 0) > 0.11 then st.step_last = now - 0.1 end
					fall_tick(st, now, step)
				end
				st.anim_dt = (st.anim_dt or 0) + step
			end
		elseif auto_advance(st, dt) then
			if st.autoadv then anim_tick(st, dt) else st.autoadv = true end
		end
	end
end

do
local base_think = __lemni_ent_think
function __lemni_ent_think(now)
	base_think(now)
	local ai = __lemni_ai_ctl
	if ai then
		if ai.disabled then return end
		if ai.stepping then
			if (ai.steps or 0) <= 0 then return end
			ai.steps = ai.steps - 1
		end
	end
	local ok, err = pcall(npc_frame, now)
	if not ok then ErrorNoHalt("[npc] " .. tostring(err) .. "\n") end
end

local base_spawn = EntityMeta.Spawn
function EntityMeta:Spawn()
	local i = IDX[self]
	local first = not (STATE[self] and STATE[self].spawned)
	base_spawn(self)
	if i and i > 0 and valid(self) and self:IsFlagSet(67108864) and not self:IsNPC() and not self:IsPlayer() then E.OBJECTS[i] = self end
	if not first or not i or i <= 0 or not valid(self) then return end
	local c = CLASSES[self] or ""
	if SCRIPTED[i] then
		if self:IsNPC() then
			local def = E.npc_def(self)
			local ok, err = pcall(def and npc_init or scripted_init, self, c, def)
			if not ok then ErrorNoHalt("[npc] " .. tostring(err) .. "\n") end
		end
	elseif c:sub(1, 4) == "npc_" and self:IsNPC() then
		local ok, err = pcall(npc_init, self, c)
		if not ok then ErrorNoHalt("[npc] " .. tostring(err) .. "\n") end
	end
end

local base_setmodel = EntityMeta.SetModel
function EntityMeta:SetModel(m)
	base_setmodel(self, m)
	local st = anim_of(self)
	if st then
		st.m = minfo(self:GetModel() or "")
		st.posev = {}
		local key = st.actkey
		st.actkey = nil
		st.seq = -1
		if st.npc then init_poses(st) end
		if key and st.m then play(st, key, true) end
	end
end

local base_tdi = EntityMeta.TakeDamageInfo
function EntityMeta:TakeDamageInfo(dmg)
	local i = IDX[self]
	local st = i and ANIM[i]
	if st and st.e == self and valid(self) then
		if st.npc then
			if st.dead then return false end
			st.rest_until = nil
			-- On the stock server only the script takes the health away and decides of the death.
			if st.scripted then return (tonumber(call_ent(self, "OnTakeDamage", dmg)) or 0) > 0 end
			return npc_damage(st, dmg)
		end
	end
	return base_tdi(self, dmg)
end

local base_remove = EntityMeta.Remove
function EntityMeta:Remove()
	local i = IDX[self]
	local st = i and ANIM[i]
	if st and st.e == self then
		if st.npc then
			npc_cleanup(st)
			for _, w in ipairs(E.npc_weps(st)) do w:Remove() end
		end
		ANIM[i] = nil
		NPCS[i] = nil
	elseif E.EARLY[self] then
		for _, w in ipairs(E.npc_weps(E.EARLY[self])) do w:Remove() end
	end
	return base_remove(self)
end

local base_accept = __lemni_accept_input
function __lemni_accept_input(idx, input, param, activator, caller, direct)
	local st = NPCS[idx]
	if st and st.e and valid(st.e) and not st.dead then
		local li = string.lower(tostring(input or ""))
		local e = st.e
		st.rest_until = nil
		if li == "sethealth" then
			local h = tonumber(param)
			if h then E.setint(idx, "health", floor(h)) if h <= 0 then local d = __lemni_newdmg() d:SetDamage(1) npc_die(st, d) end end
			return true
		elseif li == "setrelationship" then
			e:AddRelationship(tostring(param or ""))
			return true
		elseif li == "setsquad" then
			e:SetSquad(tostring(param or ""))
			return true
		elseif li == "throwgrenadeattarget" and st.class == "npc_combine_s" then
			local x = ents.FindByName(tostring(param or ""))[1] or tostring(param) == "!player" and player.GetAll()[1]
			if IsValid(x) then st.forced_gren, st.next_gren, st.cur = x, 0, nil end
			return true
		elseif st.class == "npc_zombine" and E.zombine_input(st, li) then return true
		elseif li == "startpatrolling" then st.wander = true return true
		elseif li == "stoppatrolling" then st.wander = false return true
		elseif li == "setmaxlookdistance" then st.lookdist = tonumber(param) or st.lookdist return true
		elseif li == "gagenable" then st.gag = true return true
		elseif li == "gagdisable" then st.gag = false return true
		end
	end
	return base_accept(idx, input, param, activator, caller, direct)
end

local base_fire = EntityMeta.Fire
function EntityMeta:Fire(input, param, delay, activator, caller)
	local st = NPCS[IDX[self] or -1]
	if st and st.e == self and not st.dead and tostring(input):lower() == "use" and IsValid(activator) and activator:IsPlayer() then
		if st.def.ally and not st.hostile and disp(st, activator) == D_LI then
			if st.follow == activator then st.follow = nil else st.follow = activator end
		end
		if st.scripted then call_ent(self, "Use", activator, caller or activator, 1, 1) end
	end
	return base_fire(self, input, param, delay, activator, caller)
end

local base_setkv = EntityMeta.SetKeyValue
function EntityMeta:SetKeyValue(k, v)
	base_setkv(self, k, v)
	local st = NPCS[IDX[self] or -1]
	if st and st.e == self then
		local lk = tostring(k):lower()
		if lk == "squadname" then self:SetSquad(tostring(v)) end
		if lk == "numgrenades" then st.grenades = floor(tonumber(v) or 0) end
		if lk == "additionalequipment" and v and v ~= "" and v ~= "none" then npc_give(st, tostring(v)) end
		if lk == "spawnflags" then E.setint(st.idx, "prop:m_spawnflags", tonumber(v) or 0) end
	end
end

end

do
local function npc_st(self) local i = IDX[self] local st = i and NPCS[i] if st and st.e == self then return st end return nil end

function NPCMeta:IsNPC() return true end
function NPCMeta:Classify() local st = npc_st(self) if st then return st.cls end return class_of(self) end
function NPCMeta:GetEnemy() local st = npc_st(self) if st and IsValid(st.enemy) then return st.enemy end end
function NPCMeta:SetEnemy(e, newenemy) local st = npc_st(self) if not st then return end if IsValid(e) then set_enemy(st, e, CurTime()) else st.enemy = NULL end end
function NPCMeta:GetTarget() local st = npc_st(self) if st and IsValid(st.target) then return st.target end end
function NPCMeta:SetTarget(e) local st = npc_st(self) if st then st.target = e end end
function NPCMeta:UpdateEnemyMemory(e, pos) local st = npc_st(self) if st and IsValid(e) then local m = remember(st, e, CurTime()) if pos then m.pos = pos end end end
function NPCMeta:ClearEnemyMemory(e) local st = npc_st(self) if not st then return end if IsValid(e) then st.mem[e] = nil if st.enemy == e then st.enemy = NULL end else st.mem = setmetatable({}, { __mode = "k" }) st.enemy = NULL end end
function NPCMeta:HasEnemyMemory(e) local st = npc_st(self) return st ~= nil and IsValid(e) and st.mem[e] ~= nil end
function NPCMeta:HasEnemyEluded(e) local st = npc_st(self) local m = st and IsValid(e) and st.mem[e] or nil return m ~= nil and m.eluded == true end
function NPCMeta:MarkEnemyAsEluded() local st = npc_st(self) local m = st and IsValid(st.enemy) and st.mem[st.enemy] if m then m.eluded = true end end
function NPCMeta:GetEnemyLastKnownPos(e) local st = npc_st(self) e = e or (st and st.enemy) local m = st and IsValid(e) and st.mem[e] return m and V(m.pos.x, m.pos.y, m.pos.z) or V(0, 0, 0) end
function NPCMeta:GetEnemyLastSeenPos(e) local st = npc_st(self) e = e or (st and st.enemy) local m = st and IsValid(e) and st.mem[e] return m and V(m.seen.x, m.seen.y, m.seen.z) or V(0, 0, 0) end
function NPCMeta:GetEnemyLastTimeSeen(e) local st = npc_st(self) e = e or (st and st.enemy) local m = st and IsValid(e) and st.mem[e] return m and m.last or 0 end
function NPCMeta:GetEnemyFirstTimeSeen(e) local st = npc_st(self) e = e or (st and st.enemy) local m = st and IsValid(e) and st.mem[e] return m and m.first or 0 end
function NPCMeta:GetTimeEnemyLastReacquired(e) return self:GetEnemyLastTimeSeen(e) end
function NPCMeta:GetKnownEnemies() local st = npc_st(self) local out = {} if st then for c in pairs(st.mem) do if IsValid(c) then out[#out + 1] = c end end end return out end
function NPCMeta:GetKnownEnemyCount() return #self:GetKnownEnemies() end
function NPCMeta:IgnoreEnemyUntil(e, t) local st = npc_st(self) if st and IsValid(e) then st.ignore[e] = true timer.Simple(math.max(0, (t or CurTime()) - CurTime()), function() if st.ignore then st.ignore[e] = nil end end) end end
function NPCMeta:IsUnforgettable(e) local st = npc_st(self) local m = st and IsValid(e) and st.mem[e] return m and m.unforgettable == true or false end
function NPCMeta:SetUnforgettable(e, b) local st = npc_st(self) local m = st and IsValid(e) and st.mem[e] if m then m.unforgettable = b ~= false end end
function NPCMeta:MarkTookDamageFromEnemy(e) local st = npc_st(self) e = e or (st and st.enemy) local m = st and IsValid(e) and st.mem[e] if m then m.dmg = CurTime() end end
function NPCMeta:GetLastTimeTookDamageFromEnemy(e) local st = npc_st(self) e = e or (st and st.enemy) local m = st and IsValid(e) and st.mem[e] return m and m.dmg or 0 end
-- Only the damage of an NPC or a player counts (CAI_BaseNPC::OnTakeDamage_Alive).
function NPCMeta:GetLastDamageTime() local st = npc_st(self) return st and st.last_dmg or 0 end

local function parse_disp(s)
	s = tostring(s or ""):upper()
	if s == "D_HT" or s == "1" then return D_HT end
	if s == "D_FR" or s == "2" then return D_FR end
	if s == "D_LI" or s == "3" then return D_LI end
	if s == "D_NU" or s == "4" then return D_NU end
	if s == "D_ER" or s == "0" then return D_ER end
	return tonumber(s)
end
function NPCMeta:AddRelationship(str)
	local st = npc_st(self)
	if not st then return end
	local target, d, pri = tostring(str or ""):match("^%s*(%S+)%s+(%S+)%s*(%S*)")
	if not target then return end
	local dv = parse_disp(d)
	if not dv then return end
	pri = tonumber(pri) or 0
	local found = false
	for _, e in ipairs(ents.FindByName(target)) do st.entrel[e] = { dv, pri } found = true end
	if not found then st.classrel[target] = { dv, pri } end
	if dv == D_LI or dv == D_NU then
		if IsValid(st.enemy) and (st.enemy:GetClass() == target or st.entrel[st.enemy]) then st.enemy = NULL end
	end
end
function NPCMeta:AddEntityRelationship(e, d, pri)
	local st = npc_st(self)
	if not st or not IsValid(e) then return end
	st.entrel[e] = { tonumber(d) or D_NU, tonumber(pri) or 0 }
	if (d == D_LI or d == D_NU) and st.enemy == e then st.enemy = NULL end
end
function NPCMeta:Disposition(e)
	local st = npc_st(self)
	if not st or not IsValid(e) then return D_NU, 0 end
	return disp(st, e)
end

function NPCMeta:GetActiveWeapon() local st = E.npc_arms(self) return st and IsValid(st.weapon) and st.weapon or NULL end
function NPCMeta:GetWeapons() local st = E.npc_arms(self) return st and { unpack(E.npc_weps(st)) } or {} end
function NPCMeta:GetWeapon(class) for _, w in ipairs(self:GetWeapons()) do if w:GetClass() == class then return w end end return NULL end
function NPCMeta:Give(class)
	local st = E.npc_arms(self)
	if not st then
		if not valid(self) then return NULL end
		st = { e = self, idx = IDX[self], class = CLASSES[self], def = {}, scripted = SCRIPTED[IDX[self]] ~= nil and not E.npc_def(self) }
		E.EARLY[self] = st
	end
	return npc_give(st, tostring(class or ""))
end
function NPCMeta:DropWeapon(w, target, vel) local st = npc_st(self) if st then drop_weapon(st, w, vel and V(vel.x, vel.y, vel.z), target) end end
function NPCMeta:PickupWeapon(w)
	local st = npc_st(self)
	if not st or not IsValid(w) or not w:IsWeapon() or w:IsMarkedForDeletion() then return false end
	local o = w:GetOwner()
	if IsValid(o) and w:GetParent() == o or E.npc_owns(st, w:GetClass()) then return false end
	E.npc_take(st, w)
	call_ent(w, "OwnerChanged")
	return IsValid(w) and IsValid(E.npc_equipped(st, w))
end
function NPCMeta:SelectWeapon(class)
	local st = npc_st(self)
	if not st then return end
	for _, w in ipairs(E.npc_weps(st)) do
		if w == class or w:GetClass() == class then return E.npc_select(st, w) end
	end
end
function NPCMeta:GetCurrentWeaponProficiency() local st = npc_st(self) return st and st.prof or 1 end
function NPCMeta:SetCurrentWeaponProficiency(p) local st = npc_st(self) if st then st.prof = math.Clamp(floor(tonumber(p) or 1), 0, 4) st.prof_forced = true end end
function NPCMeta:GetShootPos() local st = npc_st(self) if st then return muzzle_pos(st) end return self:EyePos() end
function NPCMeta:GetAimVector()
	local st = npc_st(self)
	if not st then return self:GetForward() end
	-- With the error of the NPC, another at each call: this is where the shots of scripted weapons go.
	if IsValid(st.enemy) then return E.trajectory(st, st.enemy, muzzle_pos(st), CurTime()) end
	return fwd_of(st.yaw)
end
function NPCMeta:GetEyeDirection() local st = npc_st(self) return st and fwd_of(st.yaw) or self:GetForward() end
function NPCMeta:GetHeadDirection() return self:GetEyeDirection() end

function NPCMeta:SetSchedule(id)
	local st = npc_st(self)
	if not st then return end
	if st.sched then sched_finish(st) end
	sched_start(st, tonumber(id) or 0, CurTime())
end
function NPCMeta:GetCurrentSchedule() local st = npc_st(self) if not st then return 0 end if st.sched then st.had_sched = true return st.sched.id or 0 end if st.scripted and not st.had_sched then return -1 end return (st.npcstate == 1 and not st.moving and not st.def.nostate) and 1 or 0 end
function NPCMeta:ClearSchedule() local st = npc_st(self) if st then if st.sched then sched_finish(st) end st.task = nil end end
function NPCMeta:StartEngineTask(id, data)
	local st = npc_st(self)
	if not st then return end
	local r = call_ent(self, "StartEngineTask", id, data)
	if r == true then return end
	task_start(st, tonumber(id) or 0, data, CurTime())
end
function NPCMeta:RunEngineTask(id, data)
	local st = npc_st(self)
	if not st then return end
	local r = call_ent(self, "RunEngineTask", id, data)
	if r == true then return end
	if st.task then task_tick(st, CurTime()) end
end
function NPCMeta:TaskComplete(ignore)
	local st = npc_st(self)
	if not st then return end
	st.task = nil
	call_ent(self, "OnTaskComplete")
end
function NPCMeta:TaskFail(why) local st = npc_st(self) if st then task_fail(st, why) end end
function NPCMeta:GetTaskStatus() local st = npc_st(self) return st and st.task and 1 or 0 end
function NPCMeta:SetTaskStatus(s) end
function NPCMeta:IsRunningBehavior() return false end
function NPCMeta:GetNPCState() local st = npc_st(self) return st and (st.dead and 7 or st.npcstate) or 0 end
function NPCMeta:SetNPCState(s) local st = npc_st(self) if st then st.npcstate = tonumber(s) or 1 end end
function NPCMeta:GetActivity() local st = npc_st(self) or anim_of(self) if not st then return -1 end return st.act_num and (st.brain == "lua" or st.act_seq == st.seq) and st.act_num or act_num(st.actname) end
function NPCMeta:SetActivity(act)
	local st = npc_st(self)
	if not st then return end
	scripted_play_act(st, act)
end
function NPCMeta:GetIdealActivity() local st = npc_st(self) return st and (st.ideal_act or st.act_num) or -1 end
function NPCMeta:SetIdealActivity(act) local st = npc_st(self) if st then E.ideal_act(st, act) end end
function NPCMeta:ResetIdealActivity(act) self:SetIdealActivity(act) end
function NPCMeta:MaintainActivity()
	local st = npc_st(self)
	if not st then return end
	if st.moving and not st.attack and not st.firing then return end
	if st.ideal_act and st.act_num ~= st.ideal_act then scripted_play_act(st, st.ideal_act) end
	if not st.moving and not st.attack and not st.firing and not st.task and st.seqdone and st.si and not st.si.looping then
		st.ideal_act = nil
		play(st, "idle", true)
	end
end
function NPCMeta:GetMovementActivity() local st = npc_st(self) return st and E.move_act(st) or -1 end
function NPCMeta:SetMovementActivity(act)
	local st = npc_st(self)
	if not st then return end
	st.move_act, st.move_seq = act, nil
	st.run = string.sub(act_name(act) or "", 1, 7) == "ACT_RUN"
end
function NPCMeta:GetIdealSequence() return self:GetSequence() end
function NPCMeta:SetIdealSequence(s) local st = npc_st(self) if st and s ~= st.seq then set_seq(st, s, true) end end
function NPCMeta:GetMovementSequence()
	local st = npc_st(self)
	if not st then return self:GetSequence() end
	if not st.move_seq then
		local name = E.resolve_act(st, E.move_act(st))
		local en = name and act_entry(st, name)
		st.move_seq = en and pick(st.m, en.list) or st.seq
	end
	return st.move_seq
end
function NPCMeta:SetMovementSequence(s) local st = npc_st(self) if st then st.move_seq = s end end
function NPCMeta:SetArrivalActivity() end
function NPCMeta:GetArrivalActivity() return -1 end
function NPCMeta:SetArrivalSequence() end
function NPCMeta:GetArrivalSequence() return -1 end
function NPCMeta:SetArrivalDirection() end
function NPCMeta:GetArrivalDirection() end
function NPCMeta:SetArrivalDistance() end
function NPCMeta:GetArrivalDistance() return 0 end
function NPCMeta:SetArrivalSpeed() end
function NPCMeta:GetArrivalSpeed() return 0 end
function NPCMeta:UpdateTurnActivity() end
function NPCMeta:AutoMovement(interval)
	local st = npc_st(self)
	interval = tonumber(interval) or 0
	if not st or interval <= 0 then return st ~= nil end
	local si = st.si
	if not si or (si.duration or 0) <= 0 then return false end
	local to = st.cycle + interval * (st.rate or 1) / si.duration
	return E.auto_move(st, st.cycle, si.looping and to % 1 or min(to, 1))
end

function NPCMeta:SetLastPosition(p) local st = npc_st(self) if st and p then st.lastpos = V(p.x, p.y, p.z) end end
function NPCMeta:GetLastPosition() local st = npc_st(self) return st and st.lastpos and V(st.lastpos.x, st.lastpos.y, st.lastpos.z) or V(0, 0, 0) end
function NPCMeta:NavSetGoal(p, tol) local st = npc_st(self) if not st or not p then return false end st.navgoal = V(p.x, p.y, p.z) return move_to(st, st.navgoal, st.run, tol or 24) end
function NPCMeta:NavSetGoalPos(p) return self:NavSetGoal(p) end
function NPCMeta:NavSetGoalTarget(e, off) local st = npc_st(self) if not st or not IsValid(e) then return false end local p = e:GetPos() + (off or V(0, 0, 0)) st.navgoal = p return move_to(st, p, st.run, 24, e) end
function NPCMeta:NavSetRandomGoal(minp, dir) local st = npc_st(self) if not st then return false end local p = random_point(st, tonumber(minp) or 64, (tonumber(minp) or 64) * 3) if not p then return false end return self:NavSetGoal(p) end
function NPCMeta:NavSetWanderGoal(mind, maxd) local st = npc_st(self) if not st then return false end local p = random_point(st, tonumber(mind) or 64, tonumber(maxd) or 300) if not p then return false end return self:NavSetGoal(p) end
function NPCMeta:GetGoalPos() local st = npc_st(self) return st and st.goal and V(st.goal.x, st.goal.y, st.goal.z) or V(0, 0, 0) end
function NPCMeta:GetGoalTarget() local st = npc_st(self) return st and IsValid(st.nav_target) and st.nav_target or NULL end
function NPCMeta:ClearGoal() local st = npc_st(self) if st then stop_move(st) st.navgoal = nil end end
function NPCMeta:IsGoalActive() local st = npc_st(self) return st ~= nil and st.moving and st.route ~= nil end
function NPCMeta:GetCurGoalType() local st = npc_st(self) if not st or not st.moving then return 0 end return IsValid(st.nav_target) and 3 or 2 end
function NPCMeta:GetCurWaypointPos() local st = npc_st(self) local w = st and st.route and st.route[1] if w then return V(w.x, w.y, w.z) end return V(0, 0, 0) end
function NPCMeta:GetNextWaypointPos() local st = npc_st(self) local w = st and st.route and (st.route[2] or st.route[1]) if w then return V(w.x, w.y, w.z) end return V(0, 0, 0) end
function NPCMeta:IsCurWaypointGoal() local st = npc_st(self) local r = st and st.route if not r or not r[1] then return false end return #r == 1 and bit.band(r[1].flags, 8) ~= 0 end
function NPCMeta:GetPathDistanceToGoal() local st = npc_st(self) return st and NAV.path_dist(st) or 0 end
function E.path_time(st) return st.route and NAV.path_dist(st) / max(1, move_speed(st)) or 0 end
function NPCMeta:GetPathTimeToGoal() local st = npc_st(self) return st and E.path_time(st) or 0 end
function NPCMeta:IsMoving() local st = npc_st(self) return st ~= nil and st.moving end
function NPCMeta:StopMoving() local st = npc_st(self) if st then stop_move(st) end end
function NPCMeta:MoveOrder(p) local st = npc_st(self) if st and p then st.lastpos = V(p.x, p.y, p.z) move_to(st, st.lastpos, true, 24) end end
function NPCMeta:TargetOrder(e) local st = npc_st(self) if st and IsValid(e) then set_enemy(st, e, CurTime()) end end
function NPCMeta:MoveStart() end
function NPCMeta:MoveStop() local st = npc_st(self) if st then stop_move(st) end end
function NPCMeta:MovePause() local st = npc_st(self) if st then st.moving = false end end
function NPCMeta:ResetMoveCalc() end
function NPCMeta:AdvancePath() local st = npc_st(self) if st and st.route and #st.route > 0 then st.last_node = st.route[1].node table.remove(st.route, 1) if #st.route == 0 then arrive(st) end end end
function NPCMeta:HasObstacles() local st = npc_st(self) return st ~= nil and (st.blocked or 0) > 0 end
function NPCMeta:GetBlockingEntity() local st = npc_st(self) local b = st and st.blocker return IsValid(b) and b or NULL end
function NPCMeta:ClearBlockingEntity() local st = npc_st(self) if st then st.blocker = nil end end
function NPCMeta:IsUnreachable(e) local st = npc_st(self) return st ~= nil and E.unreachable(st, e, CurTime()) end
function NPCMeta:RememberUnreachable(e, t) local st = npc_st(self) if st and IsValid(e) then E.no_way(st, e, t) end end
function NPCMeta:ForgetUnreachable(e) local st = npc_st(self) if st and st.unreachable then st.unreachable[e] = nil end end
function NPCMeta:GetGoalTolerance() local st = npc_st(self) return st and st.goal_tol or 0 end
function NPCMeta:SetGoalTolerance(tol) local st = npc_st(self) if st then st.goal_tol = tol end end
function NPCMeta:CanBuildRoute(pos, from, tol, target, near)
	local st = npc_st(self)
	if not st then return false end
	local p = NAV.p(st, target)
	if from then p.ox, p.oy, p.oz = from.x, from.y, from.z end
	p.tol = tol or p.tol
	p.closeok = near ~= false
	local r = __lemni_ainet.route(p, pos.x, pos.y, pos.z)
	return r ~= nil and #r > 0
end
function NPCMeta:MoveGroundStep(pos, ent, yaw, dist)
	local st = npc_st(self)
	if not st or not pos then return false end
	local cur = self:GetPos()
	local to = pos - cur
	to.z = 0
	local l = to:Length()
	if l < 0.1 then return true end
	local np = step_move(st, cur, to / l, min(l, tonumber(dist) or l))
	if np then set_pos(st, np) return true end
	return false
end
function NPCMeta:MoveClimbStart() end
function NPCMeta:MoveClimbExec() return 0 end
function NPCMeta:MoveClimbStop() end
function NPCMeta:MoveJumpStart(v) local st = npc_st(self) if st and v then st.leap = { vel = V(v.x, v.y, v.z), t0 = CurTime(), hit = true } st.onground = false end end
function NPCMeta:MoveJumpExec() local st = npc_st(self) return (st and st.leap) and 1 or 0 end
function NPCMeta:MoveJumpStop() end
function NPCMeta:GetMoveVelocity() local st = npc_st(self) return st and st.vel and not st.kick and V(st.vel.x, st.vel.y, st.vel.z) or V(0, 0, 0) end
function NPCMeta:SetMoveVelocity(v) local st = npc_st(self) if st and v then st.vel = V(v.x, v.y, v.z) end end
function NPCMeta:GetIdealMoveSpeed() local st = npc_st(self) if not st then return 0 end return st.moving and move_speed(st) or self:GetSequenceGroundSpeed(self:GetSequence()) * (st.rate or 1) end
function NPCMeta:GetIdealMoveAcceleration() return 400 end
function NPCMeta:GetMoveInterval() return 0.1 end
function NPCMeta:SetMoveInterval() end
function NPCMeta:GetMoveDelay() return 0 end
function NPCMeta:SetMoveDelay() end
function NPCMeta:GetMinMoveCheckDist() return 12 end
function NPCMeta:GetMinMoveStopDist() return 10 end
function NPCMeta:IsMoveYawLocked() return false end
function NPCMeta:SetMoveYawLocked() end
function NPCMeta:GetStepHeight() local st = npc_st(self) return st and st.step or 18 end
function NPCMeta:SetStepHeight(h) local st = npc_st(self) if st then st.step = tonumber(h) or 18 end end
function NPCMeta:GetNavType()
	local st = npc_st(self)
	if not st then return NAV_GROUND end
	if st.fly and st.brain ~= "manhack" then return NAV_FLY end
	if st.navjump then return NAV_JUMP end
	if st.climbing then return NAV_CLIMB end
	return NAV_GROUND
end
function NPCMeta:SetNavType(t) local st = npc_st(self) if st then st.fly = t == 2 end end
function NPCMeta:SetMaxRouteRebuildTime() end
function NPCMeta:GetIdealYaw() local st = npc_st(self) return st and st.ideal_yaw or self:GetAngles().y end
function NPCMeta:SetIdealYaw(y) local st = npc_st(self) if st then st.ideal_yaw = tonumber(y) or st.yaw end end
function NPCMeta:UpdateYaw(speed)
	local st = npc_st(self)
	if not st then return end
	speed = tonumber(speed)
	local own = st.yawspeed
	if speed and speed ~= -1 then st.yawspeed = speed end
	face_tick(st, 0.1)
	st.yawspeed = own
	if st.scripted then st.own_yaw = CurTime() + 0.15 end
end
function NPCMeta:SetIdealYawAndUpdate(y, speed) local st = npc_st(self) if st then st.ideal_yaw = tonumber(y) or st.yaw self:UpdateYaw(speed) end end
function NPCMeta:IsFacingIdealYaw() local st = npc_st(self) return st == nil or abs(normyaw(st.ideal_yaw - st.yaw)) < 5 end
function NPCMeta:GetMaxLookDistance() local st = npc_st(self) return st and st.lookdist or 2048 end
function NPCMeta:SetMaxLookDistance(d) local st = npc_st(self) if st then st.lookdist = tonumber(d) or 2048 end end
function NPCMeta:GetFOV() local st = npc_st(self) return st and deg(math.acos(st.fovdot)) * 2 or 120 end
function NPCMeta:SetFOV(f) local st = npc_st(self) if st then st.fovdot = cos(rad((tonumber(f) or 120) * 0.5)) end end
function NPCMeta:IsInViewCone(x)
	local st = npc_st(self)
	if not st then return false end
	local p = isvector(x) and x or (IsValid(x) and x:GetPos())
	if not p then return false end
	local to = p - self:GetPos()
	to.z = 0
	local l = to:Length()
	return l < 1 or (to / l):Dot(fwd_of(st.yaw)) >= st.fovdot
end

function NPCMeta:SetHullType(h) local st = npc_st(self) if st then st.hull = tonumber(h) or 0 else state(self).hull = tonumber(h) or 0 end end
function NPCMeta:GetHullType() local st = npc_st(self) return (st and (st.hull or st.def.hull)) or (STATE[self] and STATE[self].hull) or 0 end
function NPCMeta:SetHullSizeNormal()
	local h = HULLS[self:GetHullType()] or HULLS[0]
	local mn, mx = V(h[1], h[2], h[3]), V(h[4], h[5], h[6])
	local st = npc_st(self)
	if st then st.mins, st.maxs = mn, mx st.radius = max(abs(h[1]), abs(h[4])) end
	-- On stock this only takes a new NPC out of its small hull, once. An NPC of the engine does it when it spawns.
	local s = state(self)
	if s.fullhull or st and not st.scripted then return end
	s.fullhull = true
	-- The scale counts twice, as on stock.
	local k = self:GetModelScale()
	self:SetCollisionBounds(mn * k, mx * k)
end
function NPCMeta:CapabilitiesAdd(c) local st = npc_st(self) local s = st or state(self) s.caps = bit.bor(s.caps or 0, tonumber(c) or 0) end
function NPCMeta:CapabilitiesRemove(c) local st = npc_st(self) local s = st or state(self) s.caps = bit.band(s.caps or 0, bit.bnot(tonumber(c) or 0)) end
function NPCMeta:CapabilitiesClear() local st = npc_st(self) local s = st or state(self) s.caps = 0 end
function NPCMeta:CapabilitiesGet() local st = npc_st(self) local s = st or STATE[self] return s and s.caps or 0 end
function NPCMeta:CapabilitiesHas(c) return bit.band(self:CapabilitiesGet(), tonumber(c) or 0) ~= 0 end

function NPCMeta:SetIgnoreConditions() end
function NPCMeta:RemoveIgnoreConditions() end

function NPCMeta:GetSquad() local st = npc_st(self) return st and st.squad or nil end
function NPCMeta:SetSquad(name)
	local st = npc_st(self)
	if not st then return end
	if st.squad and SQUADS[st.squad] then SQUADS[st.squad][self] = nil end
	if not name or name == "" then st.squad = nil return end
	st.squad = tostring(name)
	SQUADS[st.squad] = SQUADS[st.squad] or setmetatable({}, { __mode = "k" })
	local hostile = false
	-- Like stock, a squad holds 16 members, and a new one takes the place of the last, which is then in no squad.
	local n, last = 0, nil
	for m in pairs(SQUADS[st.squad]) do
		local ms = IsValid(m) and npc_st(m)
		if ms and m ~= self then n = n + 1 if not last or (ms.squad_n or 0) > (last.squad_n or 0) then last = ms end end
	end
	if n >= 16 then SQUADS[st.squad][last.e], last.squad = nil, nil end
	E.squad_n = (E.squad_n or 0) + 1
	st.squad_n = E.squad_n
	for m in pairs(SQUADS[st.squad]) do
		local ms = IsValid(m) and npc_st(m)
		if ms and m ~= self and (disp(st, m) == D_HT or disp(st, m) == D_FR or disp(ms, self) == D_HT or disp(ms, self) == D_FR) then hostile = true break end
	end
	SQUADS[st.squad][self] = true
	if hostile then Msg(string.format("ERROR: Squad '%s' has enemies in it!\n", st.squad)) end
end
function NPCMeta:IsSquadLeader() local st = npc_st(self) if not st or not st.squad then return false end return squad_members(st.squad)[1] == self end
function NPCMeta:GetNearestSquadMember()
	local st = npc_st(self)
	if not st or not st.squad then return end
	local best, bd
	for _, m in ipairs(squad_members(st.squad)) do
		if m ~= self then local d = m:GetPos():DistToSqr(self:GetPos()) if not bd or d < bd then best, bd = m, d end end
	end
	if best then return best end
end

function NPCMeta:IdleSound() local st = npc_st(self) if st then voice(st, "idle") end end
function NPCMeta:AlertSound() local st = npc_st(self) if st then voice(st, "alert") end end
function NPCMeta:FoundEnemySound() self:AlertSound() end
function NPCMeta:LostEnemySound() end
function NPCMeta:FearSound() local st = npc_st(self) if st then voice(st, "pain") end end
function NPCMeta:PlaySentence(name) return -1 end
function NPCMeta:SentenceStop() end
function NPCMeta:GetExpression() return "" end
function NPCMeta:SetExpression(s) return 0 end
function NPCMeta:ClearExpression() end
function NPCMeta:ExitScriptedSequence() end
function NPCMeta:IsCrouching() local st = npc_st(self) return st ~= nil and st.crouching == true end
function NPCMeta:SetForceCrouch(on) local st = npc_st(self) if st then st.force_low = on and true or nil E.posture(st, on) end end
function NPCMeta:GetViewOffset() return V(0, 0, num(self, "viewoffset_z", 64)) end
function NPCMeta:SetViewOffset(v) local i = IDX[self] if i then setprop(i, "m_vecViewOffset[2]", v.z) local st = npc_st(self) if st then st.eye = v.z end end end
function NPCMeta:UseActBusyBehavior() return false end
function NPCMeta:UseAssaultBehavior() return false end
function NPCMeta:UseFollowBehavior() return false end
function NPCMeta:UseFuncTankBehavior() return false end
function NPCMeta:UseLeadBehavior() return false end
function NPCMeta:UseNoBehavior() end
function NPCMeta:BecomeRagdoll(dmg) local st = npc_st(self) if st and not st.dead then st.dead = true npc_cleanup(st) end return become_ragdoll(st, self, dmg) end


function EntityMeta:GetBloodColor() return num(self, "prop:m_bloodColor", 0) end
function EntityMeta:SetBloodColor(c) local i = IDX[self] if i and i >= 0 then setpropi(i, "m_bloodColor", tonumber(c) or 0) local st = npc_st(self) if st then st.blood = tonumber(c) or 0 end end end
function EntityMeta:DropToFloor()
	local i = IDX[self]
	if not i or i <= 0 then return end
	local pos = self:GetPos()
	local mn, mx = self:OBBMins(), self:OBBMaxs()
	if (mx - mn):LengthSqr() < 1 then mn, mx = V(-1, -1, 0), V(1, 1, 1) end
	local tr = util.TraceHull({ start = pos + V(0, 0, 1), endpos = pos - V(0, 0, 256), mins = mn, maxs = mx, filter = self, mask = MASK_NPCSOLID })
	if tr.StartSolid or tr.Fraction >= 1 then return end
	self:SetPos(tr.HitPos)
	local st = npc_st(self)
	if st then st.onground = true st.vz = 0 end
end
do
local VISC, VISCT = {}, -1
-- Players see through what only hides from NPCs (CONTENTS_BLOCKLOS).
local function vis_raw(self, other, a) return E.sees(a or -1, E.eye(self), other, self:IsPlayer() and 64) end
local function combat_char(e)
	return e:IsNPC() or e:IsPlayer() or e:IsNextBot()
end
function EntityMeta:Visible(other)
	if not IsValid(other) then return other == game.GetWorld() and IsValid(self) end
	local a, b = IDX[self], IDX[other]
	if not a or not b or a == b or a < 0 or b < 0 or not combat_char(self) then return vis_raw(self, other, a) end
	local ca, cb = CLASSES[self], CLASSES[other]
	if ca == "npc_bullseye" or cb == "npc_bullseye" then return vis_raw(self, other, a) end
	local tk = engine.TickCount()
	if tk ~= VISCT then VISC = {} VISCT = tk end
	local key = a < b and a * 65536 + b or b * 65536 + a
	local c = VISC[key]
	if c ~= nil then
		local lo, hi = a < b and self or other, a < b and other or self
		if c[2] == lo and c[3] == hi then return c[1] end
	end
	local r = vis_raw(self, other, a)
	VISC[key] = { r, a < b and self or other, a < b and other or self }
	return r
end
end
function EntityMeta:VisibleVec(v)
	return E.sight_block(E.eye(self), v, IDX[self] or -1, -1, self:IsPlayer() and 64) == nil
end
function EntityMeta:SetRenderFX(fx) local i = IDX[self] if i and i >= 0 then setpropi(i, "m_nRenderFX", tonumber(fx) or 0) end end
function EntityMeta:GetRenderFX() return num(self, "prop:m_nRenderFX", 0) end
function EntityMeta:SetShouldServerRagdoll(b) state(self).serverrag = b and true or false end

-- An NPC walks without a velocity, as on stock: only a leap, a fall or a push gives it one. NPC:GetMoveVelocity has that of its walk.
local base_getvel = EntityMeta.GetVelocity
function EntityMeta:GetVelocity()
	local i = IDX[self]
	local st = i and ANIM[i]
	if not st or st.e ~= self or not st.npc or st.body or st.vphys then return base_getvel(self) end
	local v = st.leap and st.leap.vel or (st.fly or st.kick or not st.moving) and st.vel
	return v and V(v.x, v.y, v.z) or V(0, 0, 0)
end
-- The speed at which something goes, whatever moves it (GetSmoothedVelocity in the code of Valve).
function E.speed_of(e)
	local st = ANIM[IDX[e] or -1]
	if st and st.e == e and st.npc and st.vel and st.moving and not (st.kick or st.leap or st.body or st.vphys) then return st.vel end
	return e:GetVelocity()
end
-- SetVelocity counts at the next tick, in place of what an earlier call gave, and SetLocalVelocity at once. Nothing happens to an
-- NPC that is a physics object, nor to one of the engine that flies.
local function walker(e)
	local st = ANIM[IDX[e] or -1]
	return st and st.e == e and st.npc and not (st.fly and not st.scripted or st.body or st.vphys or st.def.nogravity) and st or nil
end
local base_setvel = EntityMeta.SetVelocity
function EntityMeta:SetVelocity(v)
	local st = walker(self)
	if not st then return base_setvel(self, v) end
	st.given = V(v.x, v.y, v.z)
end
-- SetGroundEntity(NULL): its feet brake it no more. Most scripted NPCs leap that way.
function E.npc_lifts(e)
	local st = walker(e)
	if st then st.onground = false end
end
function E.npc_goes(e, v)
	local st = walker(e)
	if not st then return e:IsNPC() end
	if not st.kick then E.npc_throw(st, v) end
	st.vel = V(v.x, v.y, v.z)
	return true
end

local function reset_info(st)
	st.rate = 1
	setprop(st.idx, "m_flPlaybackRate", 1)
	st.loops = st.si and st.si.looping and true or false
	st.seqdone = false
	st.evc = -1
	st.par = (st.par + 1) % 8
	setpropi(st.idx, "m_nNewSequenceParity", st.par)
	setpropi(st.idx, "m_nResetEventsParity", st.par)
end
function EntityMeta:ResetSequence(seq)
	local st = anim_get(self)
	if type(seq) == "string" then seq = self:LookupSequence(seq) end
	seq = floor(tonumber(seq) or -1)
	if seq < 0 then seq = 0 end
	if not st.m then st.m = minfo(self:GetModel() or "") end
	st.actkey = nil
	local loops = st.loops
	if not loops then
		st.cycle, st.anim_dt = 0, 0
		setprop(st.idx, "m_flCycle", 0)
		E.setint(st.idx, "animtime", 0)
	end
	local changed = seq ~= st.seq
	if changed then
		st.seq = seq
		st.si = st.m and st.m.sequences[seq + 1]
		setpropi(st.idx, "m_nSequence", seq)
	end
	if changed or not loops then reset_info(st) end
end
function EntityMeta:SetSequence(seq)
	local st = anim_get(self)
	if type(seq) == "string" then seq = self:LookupSequence(seq) end
	seq = floor(tonumber(seq) or -1)
	if seq < 0 then
		st.seq, st.si = -1, nil
		setpropi(st.idx, "m_nSequence", -1)
		return self:SequenceDuration(-1)
	end
	if not st.m then st.m = minfo(self:GetModel() or "") end
	st.actkey = nil
	set_seq(st, seq, seq ~= st.seq)
	return self:SequenceDuration(seq)
end
function EntityMeta:ResetSequenceInfo()
	local st = anim_get(self)
	if not st.m then st.m = minfo(self:GetModel() or "") end
	if st.seq < 0 then
		local q = num(self, "prop:m_nSequence")
		st.seq = q
		st.si = st.m and st.m.sequences[q + 1]
	end
	reset_info(st)
end
function EntityMeta:SetCycle(c)
	local i = IDX[self]
	if not i or i < 0 then return end
	c = tonumber(c) or 0
	if c - c ~= 0 then c = 0 end -- neither infinite nor NaN
	local st = anim_of(self)
	if st then st.cycle, st.anim_dt, st.seqdone = c, 0, false end
	setprop(i, "m_flCycle", c)
	E.setint(i, "animtime", 0)
end
function EntityMeta:GetCycle() local st = anim_of(self) if st then return st.cycle end return num(self, "prop:m_flCycle") end
function EntityMeta:SetPlaybackRate(r) local i = IDX[self] if not i or i < 0 then return end local st = anim_get(self) st.rate = tonumber(r) or 1 setprop(i, "m_flPlaybackRate", st.rate) end
function EntityMeta:GetPlaybackRate() return num(self, "prop:m_flPlaybackRate", 1) end
function EntityMeta:FrameAdvance(interval)
	local st = anim_get(self)
	if not st.m then st.m = minfo(self:GetModel() or "") end
	if st.seq < 0 then
		local s = num(self, "prop:m_nSequence")
		if st.m and st.m.sequences[s + 1] then st.seq = s st.si = st.m.sequences[s + 1] end
	end
	local now = CurTime()
	local last = st.lastadv
	if not last then st.lastadv = now return 0 end
	local dt = now - last
	if dt <= 0.001 then return 0 end
	st.lastadv = now
	if dt > 0.2 then dt = 0.2 end
	anim_tick(st, dt)
	return dt
end
function EntityMeta:IsSequenceFinished() local st = anim_of(self) return st ~= nil and st.seqdone == true end
function EntityMeta:GetSequenceGroundSpeed(seq) local m = minfo(self:GetModel() or "") local s = m and m.sequences[(tonumber(seq) or self:GetSequence()) + 1] return s and s.speed or 0 end
function EntityMeta:GetSequenceMoveDist(seq) local m = minfo(self:GetModel() or "") local s = m and m.sequences[(tonumber(seq) or self:GetSequence()) + 1] if not s or not s.move then return 0 end return (sqrt(s.move[1] ^ 2 + s.move[2] ^ 2)) end
function EntityMeta:GetSequenceMovement(seq, c0, c1)
	local m = minfo(self:GetModel() or "")
	local s = m and m.sequences[(tonumber(seq) or 0) + 1]
	if not s or not s.move then return false, V(0, 0, 0), A(0, 0, 0) end
	local f = (tonumber(c1) or 1) - (tonumber(c0) or 0)
	return true, V(s.move[1] * f, s.move[2] * f, s.move[3] * f), A(0, 0, 0)
end
function EntityMeta:GetSequenceVelocity(seq, cycle)
	local m = minfo(self:GetModel() or "")
	local s = m and m.sequences[(tonumber(seq) or 0) + 1]
	if not s or not s.move or (s.duration or 0) <= 0 then return V(0, 0, 0) end
	return V(s.move[1] / s.duration, s.move[2] / s.duration, s.move[3] / s.duration)
end
function EntityMeta:SetPoseParameter(name, v)
	local st = anim_get(self)
	if not st.m then st.m = minfo(self:GetModel() or "") end
	set_pose(st, name, tonumber(v) or 0)
end
E.npc_setpose = EntityMeta.SetPoseParameter
E.npc_posenote = function(e, pi, v)
	local st = anim_get(e)
	if not st.m then st.m = minfo(e:GetModel() or "") end
	local m = st.m
	if not m then return end
	local p = m.pose[pi + 1]
	if not p then return end
	local n, g = posecalc(p, v)
	local raw = st.poseraw
	if not raw then raw = {} st.poseraw = raw end
	raw[pi] = g
	st.posev[pi] = n
	return n
end
function EntityMeta:GetPoseParameter(name)
	local st = anim_of(self)
	local m = st and st.m or minfo(self:GetModel() or "")
	local idx = type(name) == "number" and name or (m and pose_index(m, tostring(name)))
	if not idx then return 0 end
	if st and st.poseraw and st.poseraw[idx] then return st.poseraw[idx] end
	local s = STATE[self]
	if s and s.pose and s.pose[idx] then return s.pose[idx] end
	local i = IDX[self]
	local p = m and m.pose and m.pose[idx + 1]
	if i and i > 0 and p then
		local n = E.get(i, string.format("prop:m_flPoseParameter.%03d", idx))
		if type(n) == "number" then return posef32(posef32(n * posef32(p["end"] - p.start)) + p.start) end
	end
	return 0
end
function EntityMeta:ClearPoseParameters()
	local st = anim_of(self)
	local m = minfo(self:GetModel() or "")
	if not m then return end
	for k, p in ipairs(m.pose) do
		local zero = (p.start < 0 and p["end"] > 0) and 0 or p.start
		if st then set_pose(st, k - 1, zero) end
	end
end
function EntityMeta:InvalidateBoneCache() end

end

ai = ai or {}
function ai.GetSquadMemberCount(name) return #squad_members(tostring(name or "")) end
function ai.GetSquadMembers(name) return squad_members(tostring(name or "")) end
function ai.GetSquadLeader(name) return squad_members(tostring(name or ""))[1] or NULL end
function ai.GetTaskID(name) return TASKID[tostring(name or "")] or -1 end
function ai.GetNodeCount() return __lemni_ainet and __lemni_ainet.count() or 0 end

__lemni_npc = { NPCS = NPCS, ANIM = ANIM, DEFS = DEFS, NW = NW, play = play, set_pose = set_pose, give = npc_give, die = npc_die, disp = disp,
	no_way = E.no_way, unreachable = E.unreachable, lose = E.lose,
	BRAINS = BRAINS, SQUADS = SQUADS, NAV = NAV, move_to = move_to, stop_move = stop_move, face = face, facing = facing, has_act = has_act, seq_dur = seq_dur,
	sync_clip = E.sync_clip, npc_line = E.npc_line, shot_block = E.shot_block, gun_at = E.gun_at, attack_spread = E.attack_spread, body_target = E.body_target, start_burst = start_burst, fire_tick = fire_tick, start_melee = start_melee, start_leap = start_leap, leap_think = E.leap_think, skill = skill, do_melee_hit = do_melee_hit, zap_hit = zap_hit,
	sense = sense, path_time = E.path_time, transition = E.transition, unpaced = E.unpaced, whole_shots = E.whole_shots, auto_move = E.auto_move, blows = E.blows, act_dur = E.act_dur, alive = alive, emit = emit, snd_of = snd_of, eye_of = eye_of, center_of = center_of, target_pos = target_pos, muzzle_pos = muzzle_pos, visible_from = visible_from, candidates = candidates,
	squad_members = squad_members, set_enemy = set_enemy, nearest_player = nearest_player, pick_flee_point = pick_flee_point, random_point = random_point,
	idle_behavior = idle_behavior, cvnum = cvnum, trace_hull = trace_hull, apply_hull = apply_hull, move_speed = move_speed, arrive = arrive, act_num = act_num,
	TASKID = TASKID, TASKNAMES = TASKNAMES }

__lemni_npc_api = {
	st = function(e) local i = IDX[e] local st = i and NPCS[i] if st and st.e == e then return st end return nil end,
	face = face, move_to = move_to, stop_move = stop_move, play = play, set_pose = set_pose, look_poses = look_poses,
	disp = function(st, c) return disp(st, c) end, class_of = class_of, all = function() return NPCS end,
}
