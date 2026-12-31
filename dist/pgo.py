"""Trains the release build: runs a server that counts what it executes, with players, props, vehicles and NPCs,
and writes the profile that package.py gives to the compiler (LEMNI_PGO_PROFILE).

usage: pgo.py <profile to write> <server folder>

A profile only fits the sources and the compiler it was made with, so each release makes its own. What the scene does
not run is taken for code that never matters: add to the scene what gets a new system. The game content is downloaded
from Steam into the folder on the first start. Needs `rustup component add llvm-tools`.
"""
import glob, os, shutil, subprocess, sys

# Both read the same two arguments.
import live_check, package

PLAYERS, SECONDS = 40, 90
SCENE = r'''
local spots, made = nil, {}
-- The places around the spawn point where an NPC can stand, nearest first.
local function look_around()
	local start = ents.FindByClass("info_player_start")[1]:GetPos()
	spots = {}
	for x = -20, 20 do for y = -20, 20 do
		local from = start + Vector(x, y, 1) * 100
		local t = util.TraceHull({ start = from, endpos = from - Vector(0, 0, 600), mins = Vector(-24, -24, 0), maxs = Vector(24, 24, 80), mask = MASK_NPCSOLID })
		if not t.StartSolid and t.Hit and t.HitNormal.z > 0.9 then spots[#spots + 1] = t.HitPos + Vector(0, 0, 4) end
	end end
	table.sort(spots, function(a, b) return a:DistToSqr(start) < b:DistToSqr(start) end)
end
local function at(i, up) return spots[i % #spots + 1] + Vector(0, 0, up or 0) end
local function make(class, pos, setup)
	local e = ents.Create(class)
	if not IsValid(e) then return end
	e:SetPos(pos)
	if setup then setup(e) end
	e:Spawn()
	e:Activate()
	made[#made + 1] = e
	return e
end
local function prop(model, pos) return make("prop_physics", pos, function(e) e:SetModel(model) end) end
local CRATE, DRUM = "models/props_junk/wood_crate001a.mdl", "models/props_c17/oildrum001.mdl"

scripted_ents.Register({ Base = "base_nextbot", Type = "nextbot", RunBehaviour = function(self)
	while true do
		self:StartActivity(ACT_WALK)
		self.loco:SetDesiredSpeed(150)
		self:MoveToPos(self:GetPos() + Vector(math.Rand(-1, 1), math.Rand(-1, 1), 0) * 500, { maxage = 5 })
		coroutine.wait(0.5)
	end
end, Initialize = function(self) self:SetModel("models/Kleiner.mdl") end }, "pgo_nextbot")
scripted_ents.Register({ Base = "base_anim", Type = "anim", Initialize = function(self)
	self:SetModel(CRATE)
	self:PhysicsInit(SOLID_VPHYSICS)
	self:SetMoveType(MOVETYPE_VPHYSICS)
	self:SetSolid(SOLID_VPHYSICS)
	self:SetUseType(SIMPLE_USE)
end, Think = function(self)
	self:SetNWInt("n", CurTime())
	self:NextThink(CurTime() + 0.1)
	return true
end }, "pgo_entity")

local function build()
	for i = 1, 600 do
		local e = prop(i % 2 == 0 and CRATE or DRUM, at(100 + i, 30 + i % 3 * 50))
		local p = IsValid(e) and e:GetPhysicsObject()
		if IsValid(p) and i % 6 ~= 0 then p:EnableMotion(false) end
	end
	for i = 1, 40 do make("pgo_entity", at(i * 7, 200)):PhysWake() end
	for i = 1, 6 do make("pgo_nextbot", at(i * 5)) end
	for i = 1, 4 do
		make("prop_vehicle_jeep", at(i * 41, 60), function(e)
			e:SetModel("models/buggy.mdl")
			e:SetKeyValue("vehiclescript", "scripts/vehicles/jeep_test.txt")
		end)
	end
	for i = 1, 10 do make("prop_ragdoll", at(i * 13, 150), function(e) e:SetModel("models/Humans/Group01/male_07.mdl") end) end
	for i = 1, 10 do
		local a, b = prop(CRATE, at(i * 17, 250)), prop(DRUM, at(i * 17, 160))
		constraint.Rope(a, b, 0, 0, Vector(), Vector(), 120, 0, 0, 2, "cable/rope", false)
		constraint.Weld(b, prop(CRATE, at(i * 17, 205)), 0, 0, 0, true)
	end
end
local function fight()
	for i = 1, 12 do
		make("npc_combine_s", at(math.random(100)), function(e) e:SetKeyValue("additionalequipment", "weapon_smg1") end)
		make(i % 3 == 0 and "npc_fastzombie" or "npc_zombie", at(math.random(100)))
	end
end
timer.Create("pgo", 1, 0, function()
	if player.GetCount() == 0 then return end
	if not spots then
		look_around()
		build()
		fight()
		print("PGO scene")
		return
	end
	local n = math.floor(CurTime())
	for i = 1, 40 do
		local e = made[math.random(#made)]
		local p = IsValid(e) and e:GetPhysicsObject()
		if IsValid(p) then p:SetVelocity(VectorRand() * 300) end
	end
	if n % 5 == 0 then util.BlastDamage(game.GetWorld(), game.GetWorld(), at(math.random(400), 20), 250, 60) end
	if n % 20 == 0 then
		fight()
		local still = 0
		for _, e in ipairs(ents.FindByClass("npc_*")) do if e:GetVelocity():LengthSqr() < 1 then still = still + 1 end end
		print("PGO", #spots .. " places", player.GetCount() .. " players", ents.GetCount() .. " entities", #ents.FindByClass("npc_*") .. " NPCs", still .. " still")
	end
	RunConsoleCommand("anti_esp", n % 30 < 8 and "1" or "0")
	RunConsoleCommand("lemni_entity_streaming", n % 30 > 22 and "1" or "0")
	for _, p in ipairs(player.GetAll()) do
		if p:Alive() then p:Give(({ "weapon_smg1", "weapon_shotgun", "weapon_physgun", "weapon_frag" })[p:EntIndex() % 4 + 1]) else p:Spawn() end
	end
end)
hook.Add("Think", "pgo", function()
	for _, p in ipairs(player.GetAll()) do
		util.TraceLine({ start = p:EyePos(), endpos = p:EyePos() + p:GetAimVector() * 4000, filter = p })
	end
end)
'''


def main():
    profile, work, exe = live_check.package, live_check.work, live_check.exe
    windows = os.name == 'nt'
    counts, scene = os.path.join(work, 'pgo'), os.path.join(work, 'garrysmod_content', 'garrysmod', 'lua', 'autorun', 'server', 'pgo.lua')
    os.environ.pop('LEMNI_PGO_PROFILE', None)
    # On Windows the build scripts count too: their numbers go to a folder that is not used.
    os.environ['RUSTFLAGS'] = '-Cprofile-generate=' + os.path.join(work, 'pgo-build').replace('\\', '/')
    package.build({'linux' if windows else 'windows'})
    del os.environ['RUSTFLAGS']
    package.run(['cargo', 'build', '--release', '-p', 'botclient'])
    os.makedirs(os.path.dirname(scene), exist_ok=True)
    shutil.copy(os.path.join(package.TARGET_DIR, 'dist', 'lemni.exe') if windows else os.path.join(package.TARGET_DIR, 'x86_64-unknown-linux-gnu', 'dist', 'lemni'), exe)
    with open(scene, 'w') as f:
        f.write(SCENE)
    address = f'127.0.0.1:{live_check.PORT}'
    args = [exe, '-console', '-ip', '127.0.0.1', '-port', str(live_check.PORT), '-insecure', '-nodetect', '+sv_lan', '1', '+rcon_password', 'test', '+maxplayers', '64', '+gamemode', 'sandbox', '+map', 'gm_construct']
    env = dict(os.environ, LEMNI_NO_UPDATE='1', LLVM_PROFILE_FILE=os.path.join(counts, '%p.profraw'))
    with open(live_check.log_path, 'wb') as out:
        server = subprocess.Popen(args, cwd=work, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT, env=env)
    try:
        live_check.wait('content installed and server started', lambda: b'gm_construct' in live_check.info(), 1500, server)
        bots = os.path.join(package.TARGET_DIR, 'release', 'botclient' + ('.exe' if windows else ''))
        subprocess.run([bots, address, str(PLAYERS), str(SECONDS)], cwd=work, env=dict(os.environ, BOT_SPREAD='1', BOT_ATTACK='1'), stdout=subprocess.DEVNULL, timeout=SECONDS + 60)
        log = live_check.log()
        if log.count('has joined the game') < PLAYERS or 'PGO scene' not in log:
            sys.exit('FAILED: the players or the scene are missing\n' + log[-4000:])
        live_check.rcon('quit')
        live_check.wait('clean stop', lambda: server.poll() == 0, 60)
    finally:
        os.remove(scene)
        if server.poll() is None:
            server.kill()
    rustc = lambda *a: subprocess.run(['rustc', *a], capture_output=True, text=True, check=True).stdout
    host = next(l.split()[1] for l in rustc('-vV').splitlines() if l.startswith('host:'))
    tool = os.path.join(rustc('--print', 'sysroot').strip(), 'lib', 'rustlib', host, 'bin', 'llvm-profdata')
    subprocess.run([tool, 'merge', '-o', profile, *glob.glob(os.path.join(counts, '*.profraw'))], check=True)
    print('profile', profile, os.path.getsize(profile) >> 10, 'KB')


if __name__ == '__main__':
    main()
