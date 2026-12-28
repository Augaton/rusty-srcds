local E = __lemni_int and __lemni_int.E
if not E or not lemni then return end

local MODES = { "whisper", "talk", "shout" }
local EFFECTS = { "radio", "megaphone", "robot", "mask" }
local function index(list, name)
	for i, v in ipairs(list) do if v == name then return i end end
end

-- How each player speaks. range 0: as far as the mode says.
local styles = setmetatable({}, { __mode = "k" })

local function change(ply, key, value)
	if not value or not isentity(ply) or not IsValid(ply) or not ply:IsPlayer() then return false end
	local s = styles[ply] or { mode = 2, range = 0, effect = 0, pitch = 0 }
	s[key], styles[ply] = value, s
	E.lemni_voice_style(ply:EntIndex(), s.mode - 1, s.range, s.effect, s.pitch)
	return true
end

-- A number between two others, or nil for anything else.
local function between(v, lo, hi)
	v = tonumber(v)
	return v and v == v and math.Clamp(v, lo, hi) or nil
end

-- A shout ends by itself after some seconds of silence.
local function watch_shout(ply)
	local name, last = "lemni_voice_" .. ply:EntIndex(), CurTime()
	timer.Create(name, 1, 0, function()
		if not IsValid(ply) or lemni.GetVoiceMode(ply) ~= "shout" then timer.Remove(name) return end
		if ply:IsSpeaking() then last = CurTime() end
		local seconds = GetConVarNumber("lemni_voice_shout_seconds")
		if seconds > 0 and CurTime() - last >= seconds then
			lemni.SetVoiceMode(ply, "talk")
			ply:PrintMessage(HUD_PRINTCENTER, "Voice: talk")
		end
	end)
end

function lemni.SetVoiceMode(ply, mode)
	if not change(ply, "mode", index(MODES, mode)) then return false end
	-- For the HUD of the client.
	if ply:GetNW2String("lemni_voice", "talk") ~= mode then ply:SetNW2String("lemni_voice", mode) end
	if mode == "shout" then watch_shout(ply) end
	return true
end
function lemni.GetVoiceMode(ply) return MODES[styles[ply] and styles[ply].mode or 2] end
function lemni.SetVoiceRange(ply, range) return change(ply, "range", between(range or 0, 0, 100000)) end
function lemni.SetVoiceEffect(ply, effect) return change(ply, "effect", effect == nil and 0 or index(EFFECTS, effect)) end
function lemni.SetVoicePitch(ply, semitones) return change(ply, "pitch", between(semitones or 0, -12, 12)) end

local boot = __lemni_post_boot
function __lemni_post_boot(...)
	if boot then boot(...) end
	if not concommand or not concommand.Add then return end
	-- Another life or another job starts with an ordinary voice.
	local function calm(ply)
		if styles[ply] and styles[ply].mode ~= 2 then lemni.SetVoiceMode(ply, "talk") end
	end
	for _, event in ipairs({ "PlayerSpawn", "PlayerDeath", "OnPlayerChangedTeam" }) do hook.Add(event, "lemni_voice", calm) end
	-- Without argument: from one mode to the next, for a single key.
	concommand.Add("lemni_voice", function(ply, _, args)
		if not IsValid(ply) then return end
		if GetConVarNumber("lemni_voice_distance") == 0 then
			ply:PrintMessage(HUD_PRINTCONSOLE, "The distance of voices does not count on this server.\n")
			return
		end
		local old = lemni.GetVoiceMode(ply)
		local mode = args[1] and string.lower(args[1]) or MODES[index(MODES, old) % #MODES + 1]
		if not index(MODES, mode) then
			ply:PrintMessage(HUD_PRINTCONSOLE, "Usage: lemni_voice [whisper | talk | shout]\n")
			return
		end
		if hook.Run("LemniVoiceMode", ply, mode, old) == false then return end
		lemni.SetVoiceMode(ply, mode)
		ply:PrintMessage(HUD_PRINTCENTER, "Voice: " .. mode)
	end)
end
