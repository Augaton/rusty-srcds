-- lemni_npc: a base for NPCs that cost little. The server itself sees, moves, attacks and animates, as for the NPCs of
-- Half-Life 2, and the Lua code of the NPC only runs on the four events at the end of this file.
-- This file is part of Rusty SRCDS: the base does not exist on the stock server.
AddCSLuaFile()

ENT.Base = "base_entity"
ENT.Type = "ai"
ENT.PrintName = "NPC"

ENT.Model = "models/zombie/classic.mdl"
ENT.HP = 100
ENT.NPCClass = CLASS_ZOMBIE -- decides who its enemies are
ENT.Hull = HULL_HUMAN
ENT.SightDistance = 2048
ENT.BloodColor = BLOOD_COLOR_RED

-- What is left out of the tables below has the value shown. An NPC without any attack runs away from its enemies.

-- { Range = 50, Damage = 10, Cooldown = 0.5, DamageType = DMG_SLASH, HitTime = 0.4, Act = ACT_MELEE_ATTACK1,
--   Sound = nil, HitSound = nil, MissSound = nil }
-- Range is the gap between the two bodies, 25 at least. HitTime is when the blow lands: 0 at the start of the animation, 1 at its end.
ENT.Melee = false

-- { Class = nil, Damage = 10, Range = 1000, Burst = 1, Delay = 0.1, Cooldown = 2, Speed = 1000, Spread = 2,
--   Act = ACT_RANGE_ATTACK1, Sound = nil }
-- Class is the projectile to create, which does its own damage. Without it, the NPC fires bullets of this Damage.
-- Delay separates the shots of a burst, and Cooldown the bursts. A burst lasts 5 seconds at most. Spread is in degrees.
ENT.Ranged = false

-- { Idle = nil, Alert = nil, Pain = nil, Death = nil }
-- Every sound here and above is a name, or a list of names to choose from.
ENT.Sounds = {}

if CLIENT then
	function ENT:Draw(flags) self:DrawModel(flags) end
end

-- The events, all on the server and all optional:
--
-- function ENT:OnNewEnemy(enemy) end
-- function ENT:OnAttack(enemy, ranged) end -- a blow lands or a shot leaves; return true to do it yourself
-- function ENT:OnTakeDamage(dmg) end       -- change dmg, or return true to take nothing
-- function ENT:OnDeath(dmg) end            -- return true to leave no corpse
