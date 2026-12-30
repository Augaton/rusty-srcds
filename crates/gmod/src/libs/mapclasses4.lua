-- Map entities whose behaviour was measured on the stock 64-bit server: cameras, screens, player tools, crates,
-- sensors and shooters.
local M = __lemni_mapapi
local I = __lemni_int
local IDX, E, state, CLASSES, STATE = I.IDX, I.E, I.state, I.CLASSES, I.STATE
local EntityMeta = __lemni_metas.Entity
local MC = M.MC
local band, bor, bnot = bit.band, bit.bor, bit.bnot
local floor, abs, min, max, cos, rad = math.floor, math.abs, math.min, math.max, math.cos, math.rad
local lower = string.lower
local vparse, aparse, cparse, kn, kb, ks, hasf = M.vparse, M.aparse, M.cparse, M.kn, M.kb, M.ks, M.hasf
local lpos, setprop, setfloat, getprop, addfx, remfx, addsf, remsf = M.lpos, M.setprop, M.setfloat, M.getprop, M.addfx, M.remfx, M.addsf, M.remsf
local find_by_name, resolve, fire, set_think, CONT = M.find_by_name, M.resolve, M.fire_output, M.set_think, M.CONT
local esound, estop, isvalid, now = M.esound, M.estop, M.isvalid, M.now

local EF_NOSHADOW, EF_NODRAW = 16, 32
local FSOLID_NOT_SOLID = 4
local TRANSMIT_ALWAYS, TRANSMIT_NEVER = 0, 1

local function inherit(base, t)
	local d = {}
	for k, v in pairs(base) do d[k] = v end
	d.input = {}
	for k, v in pairs(base.input or {}) do d.input[k] = v end
	for k, v in pairs(t or {}) do if k == "input" then for n, f in pairs(v) do d.input[n] = f end else d[k] = v end end
	return d
end
local function sethandle(e, k, o) local i = IDX[e] if i then E.setint(i, "handle:" .. k, isvalid(o) and IDX[o] or -1) end end
local function savefield(e, k, v) local s = state(e) s.save = s.save or {} s.save[k] = v end
local function transmit(e, mode) local i = IDX[e] if i then E.setint(i, "transmit", mode) end end
local function as_player(act) if isvalid(act) and act:IsPlayer() then return act end end
local function player_or_first(act) return as_player(act) or player.GetAll()[1] end
local function named(name, act, e) return resolve(name or "", act, e, e)[1] end
local function approach(target, value, step) if value < target then return min(value + step, target) end return max(value - step, target) end

-- Player tools

-- Jump, duck, use, speed, both attacks, zoom.
local SPEED_BUTTONS = { [4] = 2, [8] = 4, [16] = 32, [32] = 131072, [64] = 1 + 2048, [128] = 524288 }
local HIDEHUD_ALL = 4
MC.player_speedmod = { input = { modifyspeed = function(e, s, p, act)
	act = as_player(act)
	if not act then return end
	local speed, ps, mask = tonumber(p) or 0, state(act), 0
	for flag, buttons in pairs(SPEED_BUTTONS) do if hasf(s, flag) then mask = bor(mask, buttons) end end
	local hud = getprop(act, "m_iHideHUD", 0)
	if speed ~= 1 then
		local w = act:GetActiveWeapon()
		if hasf(s, 1) and isvalid(w) then ps.speedmod_weapon = w act:SetActiveWeapon(NULL) end
		if hasf(s, 2) then ps.speedmod_hud = true setprop(act, "m_iHideHUD", bor(hud, HIDEHUD_ALL)) end
		if act:FlashlightIsOn() then act:Flashlight(false) end
		ps.nolight = true
		ps.btnoff = bor(ps.btnoff or 0, mask)
	else
		if hasf(s, 1) and not isvalid(act:GetActiveWeapon()) and isvalid(ps.speedmod_weapon) and ps.speedmod_weapon:GetOwner() == act then act:SetActiveWeapon(ps.speedmod_weapon) end
		ps.speedmod_weapon = nil
		if hasf(s, 2) then ps.speedmod_hud = nil setprop(act, "m_iHideHUD", band(hud, bnot(HIDEHUD_ALL))) end
		ps.nolight = nil
		ps.btnoff = band(ps.btnoff or 0, bnot(mask))
	end
	savefield(act, "m_afButtonDisabled", ps.btnoff)
	act:SetLaggedMovementValue(speed)
end } }

-- A new life starts without the limits of player_speedmod.
function __lemni_speedmod_reset(p)
	local ps = state(p)
	if ps.speedmod_hud then ps.speedmod_hud = nil setprop(p, "m_iHideHUD", band(getprop(p, "m_iHideHUD", 0), bnot(HIDEHUD_ALL))) end
	if ps.btnoff then ps.btnoff = 0 savefield(p, "m_afButtonDisabled", 0) end
	if isvalid(ps.speedmod_weapon) and ps.speedmod_weapon:GetOwner() == p and not isvalid(p:GetActiveWeapon()) then p:SetActiveWeapon(ps.speedmod_weapon) end
	ps.nolight, ps.speedmod_weapon = nil, nil
	p:SetLaggedMovementValue(1)
end

local function strip_player(act, suit)
	local p = as_player(act)
	if not p then return end
	p:StripWeapons()
	p:RemoveAllAmmo()
	if suit then p:RemoveSuit() end
end
-- A sound for NPCs only, which a map makes with an input.
local function ai_sound(e, s, kind, volume)
	local kv = s.lkv
	local at = find_by_name(ks(kv, "locationproxy", ""))[1]
	I.add_hint(kind, isvalid(at) and at:GetPos() or e:GetPos(), volume, kn(kv, "duration", 0), e)
end
MC.ai_sound = { input = {
	insertsound = function(e, s, p) ai_sound(e, s, kn(s.lkv, "soundtype", 0), tonumber(p) or 0) end,
	emitaisound = function(e, s) ai_sound(e, s, bor(kn(s.lkv, "soundtype", 0), kn(s.lkv, "soundcontext", 0)), kn(s.lkv, "volume", 0)) end,
} }
MC.player_weaponstrip = { input = {
	strip = function(e, s, p, act) strip_player(act) end,
	stripweaponsandsuit = function(e, s, p, act) strip_player(act, true) end,
} }

MC.game_zone_player = { init = function(e) e:SetSolid(0) e:SetMoveType(0) addfx(e, EF_NODRAW) end, input = { countplayersinzone = function(e, s, p, act)
	local inside, outside = 0, 0
	for _, ply in ipairs(player.GetAll()) do
		if E.get(IDX[e], "holds:" .. IDX[ply]) then inside = inside + 1 fire(e, "OnPlayerInZone", ply)
		else outside = outside + 1 fire(e, "OnPlayerOutZone", ply) end
	end
	fire(e, "PlayersInCount", act, inside)
	fire(e, "PlayersOutCount", act, outside)
end } }

MC.env_viewpunch = { input = { viewpunch = function(e, s)
	local a, radius = aparse(s.lkv.punchangle), kn(s.lkv, "radius", 0)
	local all = hasf(s, 1) or radius <= 0
	for _, p in ipairs(player.GetAll()) do
		local k = all and 1 or 1 - p:GetPos():Distance(e:GetPos()) / radius
		if k > 0 and (hasf(s, 2) or p:OnGround()) then p:ViewPunch(a * k) end
	end
end } }

MC.env_zoom = { input = {
	zoom = function(e, s, p, act) local ply = player_or_first(act) if ply then ply:SetFOV(kn(s.lkv, "fov", 75), kn(s.lkv, "rate", 1), e) end end,
	unzoom = function(e, s, p, act) local ply = player_or_first(act) if ply then ply:SetFOV(0, kn(s.lkv, "rate", 1)) end end,
} }

-- point_viewcontrol: takes the view of one player, turns towards a target and follows a path of corners.

local CAMERA = { input = {} }
CAMERA.init = function(e, s, kv)
	e:SetMoveType(MOVETYPE_NOCLIP)
	e:SetSolid(0)
	e:SetRenderMode(2)
	local c = e:GetColor() c.a = 0 e:SetColor(c)
	s.speed0 = kn(kv, "speed", 0)
	s.accel, s.decel = kn(kv, "acceleration", 500), kn(kv, "deceleration", 500)
	if s.accel == 0 then s.accel = 500 end
	if s.decel == 0 then s.decel = 500 end
	transmit(e, TRANSMIT_NEVER)
end
local function camera_release(e, s)
	local p = s.player
	s.player = nil
	s.on = false
	CONT[e] = nil
	transmit(e, TRANSMIT_NEVER)
	if not isvalid(p) then return end
	if p:GetViewEntity() == e then p:SetViewEntity(NULL) end
	local w = p:GetActiveWeapon()
	if isvalid(w) then remfx(w, EF_NODRAW) end
	if hasf(s, 32) then remsf(p, FSOLID_NOT_SOLID) end
	if s.froze then
		s.froze = nil
		p:Freeze(false)
		setprop(p, "m_takedamage", s.oldtake)
	end
end
local function camera_disable(e, s)
	camera_release(e, s)
	fire(e, "OnEndFollow", e)
end
local function camera_next_corner(e, s, corner)
	s.path = isvalid(corner) and corner or nil
	if not s.path then s.vel = Vector(0, 0, 0) return end
	local ckv = STATE[corner] and STATE[corner].lkv or {}
	if kn(ckv, "speed", 0) ~= 0 then s.goalspeed = kn(ckv, "speed", 0) end
	s.dir = lpos(corner) - lpos(e)
	s.left = s.dir:Length()
	s.dir:Normalize()
	s.stopuntil = now() + kn(ckv, "wait", 0)
end
local function camera_move(e, s, dt, first)
	if hasf(s, 64) and isvalid(s.player) then
		local b = E.get(IDX[s.player], "buttons") or 0
		if b ~= s.buttons and b ~= 0 then camera_disable(e, s) return end
		s.buttons = b
	end
	if not s.path then return end
	s.left = s.left - s.speed * dt
	if first or s.left <= 0 then
		local corner = s.path
		fire(corner, "OnPass", e, nil, e)
		camera_next_corner(e, s, find_by_name(ks(STATE[corner].lkv, "target", ""))[1])
	end
	if not first then
		if s.stopuntil > now() then s.speed = approach(0, s.speed, s.decel * dt) else s.speed = approach(s.goalspeed, s.speed, s.accel * dt) end
	end
	if s.path then s.vel = s.dir * (s.speed * 2 * dt) + s.vel * (1 - 2 * dt) end
end
local function camera_enable(e, s, act)
	local p = player_or_first(act)
	if not p then return end
	local cur = p:GetViewEntity()
	if cur == e and s.on then return end
	if s.on then camera_release(e, s) end
	local other = STATE[cur]
	if cur ~= p and other and other.def == CAMERA and other.on then camera_disable(cur, other) end
	s.on, s.player = true, p
	s.buttons = E.get(IDX[p], "buttons") or 0
	if hasf(s, 32) then addsf(p, FSOLID_NOT_SOLID) end
	if hasf(s, 4) then
		s.froze, s.oldtake = true, getprop(p, "m_takedamage", 2)
		setprop(p, "m_takedamage", 0)
		p:Freeze(true)
	end
	s.goal = hasf(s, 2) and p or named(s.lkv.target, act, e)
	s.vel = Vector(0, 0, 0)
	if hasf(s, 1) then
		e:SetPos(p:EyePos())
		local a = p:EyeAngles()
		e:SetAngles(Angle(a.p, a.y, 0))
		s.vel = p:GetVelocity()
	end
	s.speed, s.goalspeed, s.stopuntil = s.speed0, s.speed0, now()
	s.path = find_by_name(ks(s.lkv, "moveto", ""))[1]
	if not isvalid(s.path) then s.path = nil else
		local speed = kn(STATE[s.path].lkv or {}, "speed", 0)
		if speed ~= 0 then s.goalspeed = speed end
	end
	s.left = 0
	transmit(e, TRANSMIT_ALWAYS)
	p:SetViewEntity(e)
	local w = p:GetActiveWeapon()
	if isvalid(w) then addfx(w, EF_NODRAW) end
	s.endat = now() + kn(s.lkv, "wait", 10)
	s.follows = isvalid(s.goal)
	camera_move(e, s, engine.TickInterval(), true)
	if s.on then CONT[e] = true end
end
CAMERA.cont = function(e, s, t, dt)
	if not isvalid(s.player) then camera_disable(e, s) return end
	if s.follows then
		if not isvalid(s.goal) or (not hasf(s, 8) and s.endat < t) then camera_disable(e, s) return end
		local att = s.lkv.targetattachment and s.goal:GetAttachment(s.goal:LookupAttachment(s.lkv.targetattachment))
		local at = att and att.Pos or s.goal:GetPos()
		local want, a = (at - e:GetPos()):Angle(), e:GetAngles()
		if hasf(s, 16) then e:SetAngles(want) else
			local turn = 40 * dt * dt
			e:SetAngles(Angle(a.p + math.AngleDifference(want.p, a.p) * turn, a.y + math.AngleDifference(want.y, a.y) * turn, a.r))
		end
		if not hasf(s, 4) then
			s.vel = s.vel * 0.8
			if s.vel:LengthSqr() < 100 then s.vel = Vector(0, 0, 0) end
		end
		camera_move(e, s, dt)
		if not s.on then return end
	end
	if s.vel:LengthSqr() > 0 then e:SetPos(e:GetPos() + s.vel * dt) end
end
CAMERA.use = function(e, s, act) if s.on then camera_disable(e, s) else camera_enable(e, s, act) end end
CAMERA.remove = function(e, s) if s.on then camera_release(e, s) end fire(e, "OnEndFollow", NULL, nil, NULL) end
CAMERA.input.enable = function(e, s, p, act) camera_enable(e, s, act) end
CAMERA.input.disable = function(e, s) camera_disable(e, s) end
MC.point_viewcontrol = CAMERA

-- Cameras shown on monitors

local LINKS = {}
local PCAM = { input = {} }
local function pcam_on(e, s, on) s.ison = on savefield(e, "m_bIsOn", on) if not on then setprop(e, "m_bActive", 0) end end
local function pcam_fov(e, s, v) s.fov = v setfloat(e, "m_FOV", v) savefield(e, "FOV", v) end
PCAM.init = function(e, s, kv)
	pcam_fov(e, s, kn(kv, "fov", 64))
	setfloat(e, "m_Resolution", kn(kv, "resolution", 0))
	setprop(e, "m_bUseScreenAspectRatio", kb(kv, "usescreenaspectratio", false))
	setprop(e, "m_bFogEnable", kb(kv, "fogenable", false))
	if kv.fogcolor then local r, g, b = cparse(kv.fogcolor) local v = r + g * 256 + b * 65536 setprop(e, "m_FogColor", v) end
	setfloat(e, "m_flFogStart", kn(kv, "fogstart", 0))
	setfloat(e, "m_flFogEnd", kn(kv, "fogend", 0))
	setfloat(e, "m_flFogMaxDensity", kn(kv, "fogmaxdensity", 0))
	setprop(e, "m_bActive", 0)
	pcam_on(e, s, not hasf(s, 1))
end
-- The field of view changes in steps of 0.05 s, three ticks apart.
PCAM.think = function(e, s, t)
	if not s.goalfov then return end
	pcam_fov(e, s, approach(s.goalfov, s.fov, s.fovrate * 0.05))
	if s.fov ~= s.goalfov then set_think(e, s, t + 0.044) end
end
PCAM.input.seton = function(e, s) pcam_on(e, s, true) end
PCAM.input.setoff = function(e, s) pcam_on(e, s, false) end
PCAM.input.setonandturnothersoff = function(e, s)
	for _, o in ipairs(ents.FindByClass("point_camera")) do if o ~= e and STATE[o] then pcam_on(o, STATE[o], false) end end
	pcam_on(e, s, true)
end
PCAM.input.changefov = function(e, s, p)
	local goal, time = string.match(p, "(%S+)%s*(%S*)")
	s.goalfov = tonumber(goal)
	if not s.goalfov then return end
	time = tonumber(time) or 0
	if time <= 0 then pcam_fov(e, s, s.goalfov) return end
	s.fovrate = abs(s.goalfov - s.fov) / time
	savefield(e, "m_TargetFOV", s.goalfov)
	savefield(e, "m_DegreesPerSecond", (s.goalfov - s.fov) / time)
	set_think(e, s, now())
end
MC.point_camera = PCAM

local function link_set(l, camera, screen)
	savefield(l, "m_hCamera", camera or NULL)
	savefield(l, "m_hTargetEntity", screen or NULL)
	LINKS[l] = { camera = camera, screen = screen }
end
MC.info_camera_link = {
	activate = function(e, s, kv) if not LINKS[e] then link_set(e, find_by_name(ks(kv, "pointcamera", ""))[1], find_by_name(ks(kv, "target", ""))[1]) end end,
	remove = function(e) LINKS[e] = nil end,
	input = { setcamera = function(e, s, p) link_set(e, find_by_name(p)[1], LINKS[e] and LINKS[e].screen) end },
}
local function monitor_camera(e, s, name)
	s.lkv.target = name
	s.kv.target = name
	local cam = find_by_name(name)[1]
	if not cam then return end
	if not isvalid(s.link) then
		s.link = ents.Create("info_camera_link")
		if not isvalid(s.link) then return end
		LINKS[s.link] = {}
		s.link:Spawn()
	end
	link_set(s.link, cam, e)
	savefield(e, "m_hInfoCameraLink", s.link)
end
MC.func_monitor = inherit(MC.func_brush, {
	activate = function(e, s, kv) if ks(kv, "target", nil) then monitor_camera(e, s, kv.target) end end,
	remove = function(e, s) if isvalid(s.link) then s.link:Remove() end end,
	input = { setcamera = function(e, s, p) monitor_camera(e, s, p) end },
})

-- The client only gets what its camera films if the server also sends what is around that camera.
local prev_extras = __lemni_pvs_extras
function __lemni_pvs_extras(receivers)
	local out = prev_extras(receivers)
	if not next(LINKS) then return out end
	local seen = {}
	for l, k in pairs(LINKS) do
		if not isvalid(l) then LINKS[l] = nil
		elseif isvalid(k.camera) and isvalid(k.screen) and STATE[k.camera] and STATE[k.camera].ison then
			local at = k.camera:GetPos()
			for _, i in ipairs(receivers or E.players()) do
				local p = Entity(i)
				if isvalid(p) and p:TestPVS(k.screen:WorldSpaceCenter()) then
					seen[k.camera] = true
					out = out or {}
					out[i] = out[i] or {}
					table.insert(out[i], { at.x, at.y, at.z })
				end
			end
		end
	end
	for _, k in pairs(LINKS) do if isvalid(k.camera) then setprop(k.camera, "m_bActive", seen[k.camera] == true) end end
	return out
end

-- Screen effects

local OVERLAY = { input = {} }
OVERLAY.init = function(e, s, kv)
	local names, times = {}, {}
	for n = 1, 10 do
		names[n] = string.gsub(ks(kv, "overlayname" .. n, ""), ",", "")
		times[n] = kn(kv, "overlaytime" .. n, 0)
	end
	E.setstr(IDX[e], "arr:m_iszOverlayNames", table.concat(names, ","))
	E.setstr(IDX[e], "arr:m_flOverlayTimes", table.concat(times, ","))
	setprop(e, "m_bIsActive", 0)
	setprop(e, "m_iDesiredOverlay", 0)
end
local function overlay_show(e, n)
	setprop(e, "m_iDesiredOverlay", n)
	setfloat(e, "m_flStartTime", now())
	setprop(e, "m_bIsActive", 1)
end
OVERLAY.input.startoverlays = function(e) overlay_show(e, 0) end
OVERLAY.input.stopoverlays = function(e) setprop(e, "m_bIsActive", 0) end
OVERLAY.input.switchoverlay = function(e, s, p) overlay_show(e, math.Clamp(floor(tonumber(p) or 1) - 1, 0, 9)) end
MC.env_screenoverlay = OVERLAY

local function screeneffect(e, p, what)
	setfloat(e, "m_flDuration", tonumber(p) or 0)
	E.entmsg(IDX[e], string.char(what))
end
MC.env_screeneffect = { init = function(e, s, kv) setprop(e, "m_nType", kn(kv, "type", 0)) end, input = {
	starteffect = function(e, s, p) screeneffect(e, p, 0) end,
	stopeffect = function(e, s, p) screeneffect(e, p, 1) end,
} }

local COLOR = { input = {} }
local function color_weight(e, s, w) s.weight = w setfloat(e, "m_flCurWeight", w) end
local function color_enable(e, s, on)
	s.on = on
	setprop(e, "m_bEnabled", on)
	savefield(e, "enabled", on)
	CONT[e] = true
end
COLOR.init = function(e, s, kv)
	s.maxweight = kn(kv, "maxweight", 1)
	s.fadein, s.fadeout = kn(kv, "fadeinduration", 0), kn(kv, "fadeoutduration", 0)
	setfloat(e, "m_flMaxWeight", s.maxweight)
	setfloat(e, "m_flFadeInDuration", s.fadein)
	setfloat(e, "m_flFadeOutDuration", s.fadeout)
	setfloat(e, "m_MinFalloff", kn(kv, "minfalloff", 0))
	setfloat(e, "m_MaxFalloff", kn(kv, "maxfalloff", 1000))
	setprop(e, "m_netlookupFilename", ks(kv, "filename", ""))
	setprop(e, "m_bExclusive", kb(kv, "exclusive", false))
	s.on = not kb(kv, "startdisabled", false)
	setprop(e, "m_bEnabled", s.on)
	savefield(e, "enabled", s.on)
	color_weight(e, s, s.on and s.maxweight or 0)
end
COLOR.cont = function(e, s, t, dt)
	local goal, time = s.on and s.maxweight or 0, s.on and s.fadein or s.fadeout
	color_weight(e, s, time > 0 and approach(goal, s.weight, s.maxweight / time * dt) or goal)
	if s.weight == goal then CONT[e] = nil end
end
COLOR.input.enable = function(e, s) color_enable(e, s, true) end
COLOR.input.disable = function(e, s) color_enable(e, s, false) end
COLOR.input.setfadeinduration = function(e, s, p) s.fadein = tonumber(p) or 0 setfloat(e, "m_flFadeInDuration", s.fadein) end
COLOR.input.setfadeoutduration = function(e, s, p) s.fadeout = tonumber(p) or 0 setfloat(e, "m_flFadeOutDuration", s.fadeout) end
MC.color_correction = COLOR

local PROJ = { input = {} }
local function proj_color(e, text)
	local r, g, b, a = cparse(text)
	local function lin(c) return (max(c, 0) / 255) ^ 2.2 * a / 255 end
	setprop(e, "m_LinearFloatLightColor", Vector(lin(r), lin(g), lin(b)))
end
local PROJ_BOOLS = { enableshadows = "m_bEnableShadows", lightonlytarget = "m_bLightOnlyTarget", lightworld = "m_bLightWorld", cameraspace = "m_bCameraSpace" }
PROJ.init = function(e, s, kv)
	setprop(e, "m_bState", 1)
	setfloat(e, "m_flLightFOV", kn(kv, "lightfov", 45))
	setfloat(e, "m_flNearZ", kn(kv, "nearz", 4))
	setfloat(e, "m_flFarZ", kn(kv, "farz", 750))
	setprop(e, "m_nShadowQuality", kn(kv, "shadowquality", 0))
	setprop(e, "m_iStyle", kn(kv, "style", 0))
	setprop(e, "m_SpotlightTextureName", ks(kv, "texturename", "effects/flashlight001"))
	setprop(e, "m_nSpotlightTextureFrame", kn(kv, "textureframe", 0))
	for k, prop in pairs(PROJ_BOOLS) do setprop(e, prop, kb(kv, k, k == "lightworld")) end
	if kv.lightcolor then proj_color(e, kv.lightcolor) else setprop(e, "m_LinearFloatLightColor", Vector(1, 1, 1)) end
end
PROJ.activate = function(e, s, kv) if ks(kv, "target", nil) then sethandle(e, "m_hTargetEntity", named(kv.target, nil, e)) end end
PROJ.input.turnon = function(e) setprop(e, "m_bState", 1) end
PROJ.input.turnoff = function(e) setprop(e, "m_bState", 0) end
PROJ.input.fov = function(e, s, p) setfloat(e, "m_flLightFOV", tonumber(p) or 0) end
PROJ.input.target = function(e, s, p, act) sethandle(e, "m_hTargetEntity", named(p, act, e)) end
PROJ.input.spotlighttexture = function(e, s, p) setprop(e, "m_SpotlightTextureName", p) end
PROJ.input.lightcolor = function(e, s, p) proj_color(e, p) end
PROJ.input.alwaysupdateon = function() end
PROJ.input.alwaysupdateoff = function() end
for k, prop in pairs(PROJ_BOOLS) do PROJ.input[k] = function(e, s, p) setprop(e, prop, (tonumber(p) or 0) ~= 0) end end
MC.env_projectedtexture = PROJ

-- Crates

local AMMO_CRATES = {
	[0] = { "pistol", "Pistol", 300 }, { "smg1", "SMG1", 300 }, { "ar2", "AR2", 300 }, { "rockets", "RPG_Round", 3 }, { "buckshot", "Buckshot", 120 },
	{ "grenade", "Grenade", 5 }, { "smg1", "357", 50 }, { "smg1", "XBowBolt", 50 }, { "ar2", "AR2AltFire", 3 }, { "smg2", "SMG1_Grenade", 5 },
}
-- An animation counts as finished when the blend to the next one starts.
local CRATE_CLOSE_DELAY, CRATE_GIVE_AT, SEQUENCE_BLEND = 1.5, 0.9, 0.2
local ACRATE = { input = {} }
local function acrate_play(e, name) e:ResetSequence(e:LookupSequence(name)) end
ACRATE.init = function(e, s, kv)
	s.ammo = AMMO_CRATES[floor(kn(kv, "ammotype", 0))] or AMMO_CRATES[0]
	e:SetModel("models/items/ammocrate_" .. s.ammo[1] .. ".mdl")
	e:PhysicsInitStatic(6)
	e:SetMoveType(0)
	e:SetCollisionGroup(0)
	acrate_play(e, "Idle")
	e:SetBodygroup(1, 1)
end
ACRATE.use = function(e, s, act)
	act = as_player(act)
	if not act then return end
	fire(e, "OnUsed", act)
	if not s.opened or s.closing then
		s.opened, s.closing, s.taker = now(), nil, act
		acrate_play(e, "Open")
		esound(e, "AmmoCrate.Open")
		set_think(e, s, now() + 0.1)
	end
	s.closeat = now() + CRATE_CLOSE_DELAY
end
ACRATE.think = function(e, s, t)
	if not s.opened then return end
	local p = s.taker
	if p and t >= s.opened + CRATE_GIVE_AT then
		s.taker = nil
		if isvalid(p) then
			e:SetBodygroup(1, 0)
			if s.ammo[2] == "Grenade" and not p:HasWeapon("weapon_frag") then p:Give("weapon_frag") end
			p:GiveAmmo(s.ammo[3], s.ammo[2])
		end
	end
	if s.closing and t >= s.closing then
		s.opened, s.closing = nil, nil
		acrate_play(e, "Idle")
		e:SetBodygroup(1, 1)
		return
	end
	if not s.closing and t >= s.closeat then
		acrate_play(e, "Close")
		esound(e, "AmmoCrate.Close")
		s.closing = t + e:SequenceDuration() - SEQUENCE_BLEND
	end
	set_think(e, s, t + 0.1)
end
MC.item_ammo_crate = ACRATE

local ICRATE = inherit(MC.prop_physics)
ICRATE.init = function(e, s, kv)
	if not ks(kv, "itemclass", nil) then timer.Simple(0, function() if isvalid(e) then e:Remove() end end) return end
	e:SetModel(kn(kv, "crateappearance", 0) == 1 and "models/items/item_beacon_crate.mdl" or "models/items/item_item_crate.mdl")
	e:PhysicsInit(6)
	e:SetCollisionGroup(0)
end
ICRATE.broken = function(e, s, attacker)
	fire(e, "OnCacheInteraction", attacker)
	local r = math.Rand
	for _ = 1, kn(s.lkv, "itemcount", 0) do
		local mn, mx = e:OBBMins(), e:OBBMaxs()
		local it = ents.Create(s.lkv.itemclass)
		if not isvalid(it) then return end
		it:SetPos(e:LocalToWorld(Vector(Lerp(r(0.25, 0.75), mn.x, mx.x), Lerp(r(0.25, 0.75), mn.y, mx.y), Lerp(r(0.25, 0.75), mn.z, mx.z))))
		it:SetAngles(Angle(r(-20, 20), r(0, 360), r(-20, 20)))
		it:Spawn()
		it:Activate()
		local ph = it:GetPhysicsObject()
		if IsValid(ph) then ph:SetVelocity(Vector(r(-10, 10), r(-10, 10), r(-10, 10))) end
	end
end
MC.item_item_crate = ICRATE

-- Key value, default share of the maximum the player should have, what is given, ammo type.
local SUPPLY_AMMO = {
	{ "desiredammopistol", 0.5, "item_ammo_pistol", "Pistol" }, { "desiredammosmg1", 0.5, "item_ammo_smg1", "SMG1" }, { "desiredammosmg1_grenade", 0.1, "item_ammo_smg1_grenade", "SMG1_Grenade" },
	{ "desiredammoar2", 0.4, "item_ammo_ar2", "AR2" }, { "desiredammobuckshot", 0.5, "item_box_buckshot", "Buckshot" }, { "desiredammorpg_round", 0, "item_rpg_round", "RPG_Round" },
	{ "desiredammo357", 0, "item_ammo_357", "357" }, { "desiredammocrossbow", 0, "item_ammo_crossbow", "XBowBolt" }, { "desiredammoar2_altfire", 0, "item_ammo_ar2_altfire", "AR2AltFire" },
}
local function supply_best(list)
	local best, need = nil, 0
	for _, o in ipairs(list) do if o[2] - o[1] > need then best, need = o[3], o[2] - o[1] end end
	return best
end
MC.item_dynamic_resupply = { input = {}, think = function(e, s, t)
	local at, ply = e:GetPos(), nil
	for _, p in ipairs(player.GetAll()) do if p:Alive() and p:TestPVS(at) then ply = p break end end
	if not ply then set_think(e, s, t + 1) return end
	local kv, ammo = s.lkv, {}
	if hasf(s, 1) then
		for _, o in ipairs(ents.FindByClass("item_dynamic_resupply")) do
			local os = STATE[o]
			if os and hasf(os, 2) and (not kv.dynamicresupplymaster or lower(os.name or "") == lower(kv.dynamicresupplymaster)) then kv = os.lkv break end
		end
	end
	for _, a in ipairs(SUPPLY_AMMO) do ammo[#ammo + 1] = { ply:GetAmmoCount(a[4]) / max(game.GetAmmoMax(game.GetAmmoID(a[4])), 1), kn(kv, a[1], a[2]), a[3] } end
	local body = supply_best({ { ply:Health() / max(ply:GetMaxHealth(), 1), kn(kv, "desiredhealth", 1), "item_healthkit" }, { ply:Armor() / 100, kn(kv, "desiredarmor", 0.3), "item_battery" } })
	if hasf(s, 2) then return end
	for _, cls in ipairs({ body or false, supply_best(ammo) or false }) do
		local it = cls and ents.Create(cls)
		if it and isvalid(it) then it:SetPos(at) it:SetAngles(e:GetAngles()) it:Spawn() it:Activate() end
	end
	e:Remove()
end }

-- Sensors

local function sensor_toggle(d)
	d.input = d.input or {}
	d.input.enable = function(e, s) CONT[e] = true end
	d.input.disable = function(e, s) CONT[e] = nil end
	d.input.toggle = function(e, s) CONT[e] = not CONT[e] or nil end
	return d
end

local function facing(s)
	local t, l = s.watched, s.lookat
	return t:GetForward():Dot((l:GetPos() - t:GetPos()):GetNormalized())
end
MC.point_anglesensor = sensor_toggle({
	activate = function(e, s, kv)
		s.watched, s.lookat = named(kv.target, nil, e), named(kv.lookatname, nil, e)
		s.tolerance = cos(rad(kn(kv, "tolerance", 0)))
		if not kb(kv, "startdisabled", false) then CONT[e] = true end
	end,
	cont = function(e, s, t)
		if not isvalid(s.watched) then return end
		fire(e, "TargetDir", e, s.watched:GetForward())
		if not isvalid(s.lookat) then return end
		local d = facing(s)
		if d < s.tolerance then s.since, s.fired = nil, nil else
			s.since = s.since or t
			if not s.fired and t - s.since > kn(s.lkv, "duration", 0) - 0.001 then s.fired = true fire(e, "OnFacingLookat", e) end
		end
		fire(e, "FacingPercentage", e, s.tolerance < 1 and math.Clamp((d - s.tolerance) / (1 - s.tolerance), 0, 1) or 0)
	end,
	input = { test = function(e, s, p, act)
		if not isvalid(s.watched) or not isvalid(s.lookat) then return end
		fire(e, facing(s) >= s.tolerance and "OnFacingLookat" or "OnNotFacingLookat", act)
	end },
})

local function spin_of(e, s)
	local t = s.watched
	local ph = t:GetPhysicsObject()
	local v = IsValid(ph) and ph:LocalToWorldVector(ph:GetAngleVelocity()) or Vector(0, 0, 0)
	return s.axis and v:Dot(s.axis) or v:Length()
end
local function compare_outputs(e, result, act)
	if result == 0 then fire(e, "OnEqualTo", act) end
	if result < 0 then fire(e, "OnLessThan", act) elseif result > 0 then fire(e, "OnGreaterThan", act) end
	if result <= 0 then fire(e, "OnLessThanOrEqualTo", act) end
	if result >= 0 then fire(e, "OnGreaterThanOrEqualTo", act) end
end
local function against(v, threshold) return v < threshold and -1 or v > threshold and 1 or 0 end
MC.point_angularvelocitysensor = {
	activate = function(e, s, kv)
		s.watched = named(kv.target, nil, e)
		s.threshold = abs(kn(kv, "threshold", 0))
		if kn(kv, "usehelper", 0) ~= 0 then s.axis = (vparse(kv.axis) - e:GetPos()):GetNormalized() end
		s.speed, s.result = 0, 0
		if isvalid(s.watched) then s.reported = against(spin_of(e, s), s.threshold) s.result = s.reported s.speed = spin_of(e, s) CONT[e] = true end
	end,
	cont = function(e, s, t)
		if not isvalid(s.watched) then CONT[e] = nil return end
		local v = spin_of(e, s)
		if abs(v - s.speed) > 0.01 then s.speed = v fire(e, "AngularVelocity", s.watched, v) end
		local r = against(v, s.threshold)
		if r ~= s.result then s.result, s.changed = r, t end
		if s.result ~= s.reported and t >= (s.changed or t) + kn(s.lkv, "fireinterval", 0.2) then s.reported = s.result compare_outputs(e, s.result, e) end
	end,
	input = { test = function(e, s) if isvalid(s.watched) then compare_outputs(e, against(spin_of(e, s), s.threshold), NULL) end end },
}

MC.point_velocitysensor = sensor_toggle({
	activate = function(e, s, kv)
		s.watched = named(kv.target, nil, e)
		s.axis = (vparse(kv.axis) - e:GetPos()):GetNormalized()
		s.speed = 0
		if kb(kv, "enabled", true) then CONT[e] = true end
	end,
	cont = function(e, s)
		if not isvalid(s.watched) then return end
		local v = s.watched:GetVelocity():Dot(s.axis)
		if abs(v - s.speed) > 0.01 then s.speed = v fire(e, "Velocity", NULL, v, NULL) end
	end,
})

MC.point_proximity_sensor = sensor_toggle({
	activate = function(e, s, kv)
		s.watched = named(kv.target, nil, e)
		if not kb(kv, "startdisabled", false) then CONT[e] = true end
	end,
	cont = function(e, s)
		if not isvalid(s.watched) then return end
		local d = s.watched:GetPos() - e:GetPos()
		fire(e, "Distance", e, hasf(s, 1) and d:Dot(vparse(s.lkv.axis)) or d:Length())
	end,
	input = { settarget = function(e, s, p, act) s.watched = named(p, act, e) end },
})

local MEASURE_NAMES = { "measuretarget", "measurereference", "target", "targetreference" }
local MEASURE = sensor_toggle({
	activate = function(e, s, kv)
		for _, k in ipairs(MEASURE_NAMES) do s[k] = named(kv[k], nil, e) end
		s.scale = kn(kv, "targetscale", 1)
		CONT[e] = true
	end,
	cont = function(e, s)
		for _, k in ipairs(MEASURE_NAMES) do if not isvalid(s[k]) then return end end
		local m, eyes = s.measuretarget, kn(s.lkv, "measuretype", 0) == 1
		local ref, out = s.measurereference, s.targetreference
		local p, a = WorldToLocal(eyes and m:EyePos() or m:GetPos(), eyes and m:EyeAngles() or m:GetAngles(), ref:GetPos(), ref:GetAngles())
		if s.scale ~= 0 then p = p / s.scale end
		p, a = LocalToWorld(p, a, out:GetPos(), out:GetAngles())
		s.target:SetPos(p)
		s.target:SetAngles(a)
	end,
	input = { settargetscale = function(e, s, p) s.scale = tonumber(p) or 1 end },
})
for _, k in ipairs(MEASURE_NAMES) do MEASURE.input["set" .. k] = function(e, s, p, act) s[k] = named(p, act, e) end end
MC.logic_measure_movement = MEASURE

MC.math_colorblend = { input = { invalue = function(e, s, p, act)
	local kv, v = s.lkv, tonumber(p) or 0
	local lo, hi = kn(kv, "inmin", 0), kn(kv, "inmax", 1)
	if hasf(s, 1) and (v < lo or v > hi) then return end
	local k = hi ~= lo and math.Clamp((v - lo) / (hi - lo), 0, 1) or 0
	local r0, g0, b0 = cparse(kv.colormin)
	local r1, g1, b1 = cparse(kv.colormax)
	fire(e, "OutColor", NULL, Vector(floor(Lerp(k, r0, r1)), floor(Lerp(k, g0, g1)), floor(Lerp(k, b0, b1))))
end } }

-- Shooters

-- Bounces until it rests on the ground.
local function launch(e, vel)
	e:SetMoveType(MOVETYPE_FLYGRAVITY)
	e:SetMoveCollide(MOVECOLLIDE_FLY_BOUNCE)
	e:SetLocalVelocity(vel)
end
local function die_think(e, s, t) if s.dieat and t >= s.dieat then e:Remove() end end
MC.gib = { think = die_think }

local SHOOTER = { input = {} }
SHOOTER.init = function(e, s, kv)
	e:SetSolid(0)
	addfx(e, EF_NODRAW)
	s.model = CLASSES[e] == "env_shooter" and ks(kv, "shootmodel", nil) or "models/gibs/hgibs.mdl"
	s.count = kn(kv, "m_igibs", 0)
	util.PrecacheModel(s.model)
end
local function shoot_gib(e, s)
	local kv, r = s.lkv, math.Rand
	local g = ents.Create("gib")
	if not isvalid(g) then return end
	local a, spread = e:GetAngles(), kn(kv, "m_flvariance", 0)
	local dir = a:Forward() * (1 + r(-1, 1) * spread) + a:Right() * (r(-1, 1) * spread) + a:Up() * (r(-1, 1) * spread)
	dir:Normalize()
	local vel, turn = dir * kn(kv, "m_flvelocity", 0), kn(kv, "gibanglevelocity", 0)
	g:SetModel(s.model)
	g:SetPos(e:GetPos())
	g:SetAngles(aparse(kv.gibangles))
	g:SetSkin(kn(kv, "skin", 0))
	g:Spawn()
	g:SetRenderMode(e:GetRenderMode())
	g:SetRenderFX(e:GetRenderFX())
	g:SetColor(e:GetColor())
	if kb(kv, "nogibshadows", false) then addfx(g, EF_NOSHADOW) end
	g:SetCollisionGroup(1)
	local gs = state(g)
	if kn(kv, "simulation", 0) ~= 0 then
		g:PhysicsInit(6)
		local ph = g:GetPhysicsObject()
		if IsValid(ph) then ph:SetVelocity(vel) ph:AddAngleVelocity(Vector(r(-turn, turn), r(-turn, turn), r(-turn, turn))) end
	else
		g:SetSolid(2)
		g:SetLocalAngularVelocity(Angle(r(100, 200), r(100, 300), 0))
		launch(g, vel)
	end
	g:SetGravity(kn(kv, "gibgravityscale", 1))
	if hasf(s, 2) then g:Ignite(kn(kv, "m_flgiblife", 5)) end
	if hasf(s, 4) then
		gs.dieat = now() + kn(kv, "m_flgiblife", 25) * r(0.95, 1.05)
		set_think(g, gs, gs.dieat)
	end
end
SHOOTER.think = function(e, s, t)
	if not s.left then return end
	shoot_gib(e, s)
	s.left = s.left - 1
	if s.left > 0 then set_think(e, s, t + kn(s.lkv, "delay", 0)) return end
	s.left = nil
	if not hasf(s, 1) then e:Remove() end
end
SHOOTER.input.shoot = function(e, s) s.left = max(s.count, 1) set_think(e, s, now()) end
SHOOTER.use = function(e, s) SHOOTER.input.shoot(e, s) end
MC.env_shooter = SHOOTER
MC.gibshooter = SHOOTER

-- Small tools that act on named targets

MC.env_render = { input = { activate = function(e, s, p, act)
	local from = e:GetColor()
	for _, o in ipairs(resolve(s.lkv.target or "", act, e, e)) do
		if not hasf(s, 1) then o:SetRenderFX(e:GetRenderFX()) end
		if not hasf(s, 4) then o:SetRenderMode(e:GetRenderMode()) end
		if not hasf(s, 8) then o:SetColor(from)
		elseif not hasf(s, 2) then local c = o:GetColor() c.a = from.a o:SetColor(c) end
	end
end } }

local function set_texture(s, act, e, f) for _, o in ipairs(resolve(s.lkv.target or "", act, e, e)) do setprop(o, "m_iTextureFrameIndex", f(getprop(o, "m_iTextureFrameIndex", 0))) end end
MC.env_texturetoggle = { input = {
	incrementtextureindex = function(e, s, p, act) set_texture(s, act, e, function(n) return n + 1 end) end,
	settextureindex = function(e, s, p, act) set_texture(s, act, e, function() return floor(tonumber(p) or 0) end) end,
} }

-- Only a character stops burning after the lifetime: the stock server leaves the flame on anything else.
MC.env_entity_igniter = { input = { ignite = function(e, s, p, act)
	for _, o in ipairs(resolve(s.lkv.target or "", act, e, e)) do
		if not o:IsPlayer() then o:Ignite(o:IsNPC() and kn(s.lkv, "lifetime", 10) or 1e6) end
	end
end } }

MC.env_entity_dissolver = { init = function(e) transmit(e, TRANSMIT_NEVER) end, input = { dissolve = function(e, s, p, act)
	for _, o in ipairs(resolve(p ~= "" and p or s.lkv.target or "", act, e, e)) do
		if o ~= e then o:Dissolve(kn(s.lkv, "dissolvetype", 0), kn(s.lkv, "magnitude", 250), e:GetPos()) end
	end
end } }

MC.env_physimpact = { input = { impact = function(e, s, p, act)
	local kv, dir = s.lkv, e:GetForward()
	local toward = named(kv.directionentityname, act, e)
	if isvalid(toward) then dir = (toward:GetPos() - e:GetPos()):GetNormalized() end
	local from, endless = e:GetPos(), hasf(s, 2)
	local tr = util.TraceLine({ start = from, endpos = from + dir * (endless and 56755 or kn(kv, "distance", 0)), filter = e, mask = MASK_SHOT })
	local ph = tr.Hit and isvalid(tr.Entity) and tr.Entity:GetPhysicsObject()
	if not ph or not IsValid(ph) then return end
	local force = kn(kv, "magnitude", 0)
	if not hasf(s, 1) and not endless then force = force * (1 - tr.Fraction) end
	if hasf(s, 4) then force = force * ph:GetMass() end
	ph:ApplyForceOffset((hasf(s, 8) and dir or -tr.HitNormal) * force, tr.HitPos)
end } }

MC.env_splash = { input = { splash = function(e, s)
	local d, at = EffectData(), e:GetPos()
	if hasf(s, 1) then
		local tr = util.TraceLine({ start = at, endpos = at - Vector(0, 0, 4096), mask = MASK_WATER })
		if tr.Hit then at = tr.HitPos end
	end
	d:SetOrigin(at)
	d:SetNormal(Vector(0, 0, 1))
	d:SetScale(kn(s.lkv, "scale", 8))
	util.Effect("watersplash", d)
end } }

-- Trails, flare and arcs: the client draws them from the network fields.

local function trail(fields, color, silent)
	return { init = function(e, s, kv)
		for prop, f in pairs(fields) do setfloat(e, prop, kn(kv, f[1], f[2])) end
		for prop, c in pairs(color or {}) do
			local r, g, b = cparse(kv[c[1]] or c[2])
			setprop(e, prop, Vector(r / 255, g / 255, b / 255))
		end
		setprop(e, "m_bEmit", not silent)
		local time = kn(kv, "emittime", 0)
		setfloat(e, "m_StopEmitTime", time > 0 and now() + time or 0)
	end }
end
local GREY = "127.5 127.5 127.5"
local SMOKE_FIELDS = {
	m_Opacity = { "opacity", 0.5 }, m_SpawnRate = { "spawnrate", 10 }, m_ParticleLifetime = { "lifetime", 5 }, m_MinSpeed = { "minspeed", 2 }, m_MaxSpeed = { "maxspeed", 4 },
	m_MinDirectedSpeed = { "mindirectedspeed", 0 }, m_MaxDirectedSpeed = { "maxdirectedspeed", 0 }, m_StartSize = { "startsize", 35 }, m_EndSize = { "endsize", 55 }, m_SpawnRadius = { "spawnradius", 2 },
}
MC.env_smoketrail = trail(SMOKE_FIELDS, { m_StartColor = { "startcolor", GREY }, m_EndColor = { "endcolor", "0 0 0" } })
local ROCKET_FIELDS = { m_flFlareScale = { "flarescale", 1.5 } }
for k, v in pairs(SMOKE_FIELDS) do ROCKET_FIELDS[k] = v end
MC.env_rockettrail = trail(ROCKET_FIELDS, { m_StartColor = { "startcolor", GREY }, m_EndColor = { "endcolor", "0 0 0" } })
MC.env_dusttrail = trail(SMOKE_FIELDS, { m_Color = { "color", GREY } })
MC.env_sporetrail = trail({
	m_flSpawnRate = { "spawnrate", 100 }, m_flParticleLifetime = { "lifetime", 1 }, m_flStartSize = { "startsize", 1 }, m_flEndSize = { "endsize", 0 }, m_flSpawnRadius = { "spawnradius", 16 },
}, { m_vecEndColor = { "endcolor", "0 0 0" } }, true)

local FLARE = { input = {} }
local function flare_until(e, s, t) s.dieat = t setfloat(e, "m_flTimeBurnOut", t) if t >= 0 then set_think(e, s, t) end end
FLARE.init = function(e, s, kv)
	e:SetModel("models/weapons/flare.mdl")
	e:SetGravity(400 / 600)
	e:SetMoveType(0)
	e:SetSolid(2)
	addfx(e, 80)
	setfloat(e, "m_flScale", kn(kv, "scale", 1))
	setprop(e, "m_bLight", not hasf(s, 1))
	setprop(e, "m_bSmoke", not hasf(s, 2))
	setfloat(e, "m_flTimeBurnOut", hasf(s, 4) and -1 or now() + 30)
	if hasf(s, 8) then addfx(e, EF_NODRAW) else esound(e, "Weapon_FlareGun.Burn") end
end
FLARE.think = die_think
FLARE.remove = function(e) estop(e, "Weapon_FlareGun.Burn") end
FLARE.input.start = function(e, s, p)
	remfx(e, EF_NODRAW)
	esound(e, "Weapon_FlareGun.Burn")
	local time = tonumber(p) or 0
	flare_until(e, s, time > 0 and now() + time or -1)
end
FLARE.input.die = function(e, s, p) flare_until(e, s, now() + (tonumber(p) or 0)) end
FLARE.input.launch = function(e, s, p)
	local speed = tonumber(p) or 0
	remfx(e, EF_NODRAW)
	esound(e, "Weapon_FlareGun.Burn")
	launch(e, e:GetForward() * (speed == 0 and 1500 or speed))
	e:SetGravity(1)
	flare_until(e, s, now() + 8)
end
MC.env_flare = FLARE

-- The server traces the arcs and sends them as beams.
local TESLA = { input = {} }
local function tesla_range(s, k, lo, hi) return math.Rand(kn(s.lkv, k .. "_min", lo), kn(s.lkv, k .. "_max", hi)) end
TESLA.init = function(e, s, kv)
	s.sprite = ks(kv, "texture", "sprites/physbeam.vmt")
	s.model = util.PrecacheModel(s.sprite)
	setprop(e, "m_iszSpriteName", s.sprite)
	setprop(e, "m_SoundName", ks(kv, "m_soundname", ""))
	savefield(e, "m_bOn", false)
end
TESLA.input.dospark = function(e, s)
	local at, radius, count = e:GetPos(), kn(s.lkv, "m_flradius", 200), floor(tesla_range(s, "beamcount", 6, 6) + 0.5)
	local r, g, b = cparse(s.lkv.m_color or "0 0 0")
	local around, yaw = floor(count * 2 / 3), math.Rand(0, 360)
	for i = 0, count - 1 do
		local dir, tr
		for _ = 1, 4 do
			if i < around then dir = Angle(0, yaw + 360 / count * i, 0):Forward() dir.z = math.Rand(-1, 1) else dir = VectorRand() end
			dir:Normalize()
			tr = util.TraceLine({ start = at, endpos = at + dir * radius, filter = e, mask = MASK_SHOT })
			if tr.Hit then break end
		end
		local to = tr.HitPos - dir * 8
		E.tempent("CTEBeamPoints", {
			m_vecStartPoint = { at.x, at.y, at.z }, m_vecEndPoint = { to.x, to.y, to.z }, m_nModelIndex = s.model, m_nHaloIndex = 0, m_nStartFrame = 0, m_nFrameRate = 1,
			m_fLife = tesla_range(s, "lifetime", 0.3, 0.55), m_fWidth = tesla_range(s, "thick", 5, 5), m_fEndWidth = 1, m_nFadeLength = 0, m_fAmplitude = 16, m_nSpeed = 0, r = r, g = g, b = b, a = 200, m_nFlags = 0,
		}, { at.x, at.y, at.z })
	end
	esound(e, ks(s.lkv, "m_soundname", nil))
end
TESLA.think = function(e, s, t)
	if not s.on then return end
	TESLA.input.dospark(e, s)
	set_think(e, s, t + tesla_range(s, "interval", 0.5, 0.5))
end
TESLA.input.turnon = function(e, s) s.on = true savefield(e, "m_bOn", true) set_think(e, s, now()) end
TESLA.input.turnoff = function(e, s) s.on = false savefield(e, "m_bOn", false) end
MC.point_tesla = TESLA

MC.momentary_door = MC.func_movelinear
MC.func_tanktrain = MC.func_tracktrain

-- Brushes without inputs of their own: a class listed here gets its solidity and move type when a script creates it.
for _, class in ipairs({ "func_wall", "func_vehicleclip", "func_guntarget" }) do MC[class] = MC[class] or {} end
