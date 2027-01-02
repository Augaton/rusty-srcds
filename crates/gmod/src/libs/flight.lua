-- Moves what flies without physics: MOVETYPE_FLY, MOVETYPE_FLYGRAVITY, and MOVETYPE_NOCLIP on anything but a player.
-- Speeds, bounces and touches follow what the stock server was measured to do.
do
local I, M = __lemni_int, __lemni_mapapi
local IDX, E, STATE, state, SCRIPTED, TABLES, call_ent = I.IDX, I.E, I.STATE, I.state, I.SCRIPTED, I.TABLES, I.call_ent
local EntityMeta = __lemni_metas.Entity
local floor, min = math.floor, math.min
local V, A = Vector, Angle

local NOCLIP, FLY, FLYGRAVITY, VPHYSICS = 8, 4, 5, 6
local FLIES = { [NOCLIP] = true, [FLY] = true, [FLYGRAVITY] = true }
local FLY_BOUNCE = 1
local FLOOR_Z, REST_SPEED_SQR, MAX_ELASTICITY = 0.7, 30 * 30, 0.9
local TOUCH_START, TOUCH_STAY, TOUCH_END = 0, 1, 2
local FLYING = {}

local function own_movement(e) return e:IsPlayer() or e:IsNPC() or e:IsNextBot() end
local function record(e)
	local s = state(e)
	s.fly = s.fly or { vel = V(0, 0, 0) }
	return s.fly
end
local function flight(e) local s = STATE[e] return s and s.fly end
local function is_world(e) return IDX[e] == 0 end
local function wants_touch(e)
	local t = SCRIPTED[IDX[e] or -1] and TABLES[e]
	return t and (t.StartTouch or t.Touch or t.EndTouch) and true or false
end

-- While it flies, this file reports what a scripted entity hits; otherwise the touch search of the server does.
local function own_touches(e, r, own)
	if r.own == own or not wants_touch(e) then return end
	r.own = own
	E.setint(IDX[e], "wanttouch", own and 0 or 2)
end
local function touch(kind, e, o)
	if is_world(o) then
		if SCRIPTED[IDX[e]] then call_ent(e, kind == TOUCH_START and "StartTouch" or kind == TOUCH_STAY and "Touch" or "EndTouch", o) end
	else
		M.touch_dispatch(kind, e, o)
	end
end
local function end_touch(e, r)
	local o = r.touching
	r.touching = nil
	if o and (is_world(o) or IsValid(o)) then touch(TOUCH_END, e, o) end
end
local function start_touch(e, r, tr)
	local o = tr.HitWorld and game.GetWorld() or tr.Entity
	state(e).touchtrace = tr
	-- The other entity looks for touches itself: the server already reports this one to both.
	if not is_world(o) and wants_touch(o) then return end
	if r.touching ~= o then
		end_touch(e, r)
		r.touching = o
		touch(TOUCH_START, e, o)
	end
	if IsValid(e) and (is_world(o) or IsValid(o)) then touch(TOUCH_STAY, e, o) end
end

local function push(e, r, move)
	local from = e:GetPos()
	-- Hulls meet collision boxes, lines meet hitboxes.
	local tr = (r.line and util.TraceLine or util.TraceHull)({ start = from, endpos = from + move, mins = e:OBBMins(), maxs = e:OBBMaxs(), filter = { e, e:GetOwner() }, mask = r.mask or MASK_SOLID, collisiongroup = e:GetCollisionGroup() })
	if not tr.AllSolid then e:SetPos(tr.HitPos) end
	if tr.Hit and not r.hit then start_touch(e, r, tr) end
	return tr
end
local function halt(e, r)
	r.vel = V(0, 0, 0)
	e:SetLocalAngularVelocity(A(0, 0, 0))
end
local function fall_of(e, dt)
	local g = e:GetGravity()
	return GetConVarNumber("sv_gravity") * (g == 0 and 1 or g) * dt
end
local function collide(e, r, tr, dt)
	local n, surface = tr.HitNormal, util.GetSurfaceData(tr.SurfaceProps or 0) or {}
	local bounces = e:GetMoveCollide() == FLY_BOUNCE
	local vel = r.vel - n * ((bounces and 2 or 1) * r.vel:Dot(n))
	if bounces then vel = vel * min(e:GetElasticity() * (surface.elasticity or 0.2), MAX_ELASTICITY) end
	r.vel = vel
	if n.z <= FLOOR_Z then
		if bounces and vel:LengthSqr() < REST_SPEED_SQR then halt(e, r) end
		return
	end
	if vel.z < fall_of(e, dt) then vel.z = 0 end
	if vel:LengthSqr() < REST_SPEED_SQR then
		halt(e, r)
		e:SetGroundEntity(tr.HitWorld and game.GetWorld() or tr.Entity)
	else
		push(e, r, vel * ((1 - tr.Fraction) * dt * (bounces and 1 or surface.friction or 0.8)))
	end
end

local function spin(e, s, dt)
	local a = s.angvel
	if a and not a:IsZero() then e:SetAngles(e:GetAngles() + a * dt) end
end
local function step(e, r, dt)
	local s, mt = STATE[e], e:GetMoveType()
	if not FLIES[mt] then FLYING[e] = nil return end
	if IsValid(e:GetParent()) then return end
	if r.base then
		r.vel = r.vel + r.base * (1 + dt * 0.5)
		r.base, s.basevel, r.absvel = nil, nil, nil
	end
	if r.manual then return end -- its class moves it, and only keeps its velocity here
	if mt == NOCLIP then
		spin(e, s, dt)
		local v = r.absvel or r.vel
		if not v:IsZero() then e:SetPos(e:GetPos() + v * dt) end
		return
	end
	r.absvel = nil
	local vel, ground = r.vel, s.ground
	if ground and (vel.z > 0 or not (is_world(ground) or IsValid(ground))) then
		e:SetGroundEntity(NULL)
		ground = nil
	end
	if ground and vel:IsZero() then own_touches(e, r, false) return end
	own_touches(e, r, true)
	end_touch(e, r)
	if not IsValid(e) then return end
	spin(e, s, dt)
	local move = vel * dt
	if mt == FLYGRAVITY and not ground then
		local fall = fall_of(e, dt)
		move.z = (vel.z - fall * 0.5) * dt
		vel.z = vel.z - fall
	end
	if move:IsZero() then return end
	local tr = push(e, r, move)
	if not IsValid(e) then return end
	if tr.Hit and r.hit then r.hit(e, tr, vel) return end
	if tr.AllSolid then halt(e, r) elseif tr.Hit then collide(e, r, tr, dt) end
end

local prev_tick = __lemni_mapents_tick
function __lemni_mapents_tick(t, dt)
	if prev_tick then prev_tick(t, dt) end
	if not next(FLYING) then return end
	-- A touch can make another entity fly: walk a copy of the list.
	local list = {}
	for e in pairs(FLYING) do list[#list + 1] = e end
	for _, e in ipairs(list) do
		local r = IsValid(e) and flight(e)
		if not r then FLYING[e] = nil else
			local ok, err = pcall(step, e, r, dt)
			if not ok then ErrorNoHalt("flight of " .. tostring(e) .. ": " .. tostring(err) .. "\n") FLYING[e] = nil end
		end
	end
end

local base_movetype = EntityMeta.SetMoveType
function EntityMeta:SetMoveType(m)
	base_movetype(self, m)
	local i = IDX[self]
	if not i or i <= 0 or own_movement(self) then return end
	m = floor(tonumber(m) or 0)
	local r = flight(self)
	if FLIES[m] then
		record(self)
		FLYING[self] = true
	elseif r then
		FLYING[self] = nil
		own_touches(self, r, false)
		if m == VPHYSICS then STATE[self].fly = nil end
	end
end
local base_setvel = EntityMeta.SetVelocity
function EntityMeta:SetVelocity(v)
	if not FLYING[self] then return base_setvel(self, v) end
	flight(self).base = V(v.x, v.y, v.z)
	state(self).basevel = V(v.x, v.y, v.z)
end
local base_setlocal = EntityMeta.SetLocalVelocity
function EntityMeta:SetLocalVelocity(v)
	if not IsValid(self) or own_movement(self) or self:GetMoveType() == VPHYSICS then return base_setlocal(self, v) end
	local r = record(self)
	r.vel, r.absvel = V(v.x, v.y, v.z), nil
end
-- On the stock server the next step of a flight starts again from the local velocity: this one is only read back,
-- except by MOVETYPE_NOCLIP, which follows it until the next SetVelocity or SetLocalVelocity.
local base_setabs = EntityMeta.SetAbsVelocity
function EntityMeta:SetAbsVelocity(v)
	if not FLYING[self] then return base_setabs(self, v) end
	flight(self).absvel = V(v.x, v.y, v.z)
end
local base_getabs = EntityMeta.GetAbsVelocity
function EntityMeta:GetAbsVelocity()
	local r = FLYING[self] and flight(self)
	if r and r.absvel then return V(r.absvel.x, r.absvel.y, r.absvel.z) end
	return base_getabs(self)
end
local base_remove = EntityMeta.Remove
function EntityMeta:Remove()
	local r = flight(self)
	if r then
		FLYING[self] = nil
		if IsValid(self) then end_touch(self, r) end
	end
	return base_remove(self)
end
end
