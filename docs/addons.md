# For addon developers

[Rusty SRCDS](../README.md) | [Français](fr/addons.md) | [Русский](ru/addons.md)

Rusty SRCDS can be extended without changing its source code, from Lua with the `lemni` library and from binary modules with the Rusty SRCDS native API. Both only exist on the server, nothing is sent to clients except the small file of the [NPC base](#npc-base), and neither gives access to passwords or to anything outside the server process.

## Lua API

| Function | Description |
| --- | --- |
| `lemni.Version()` | Rusty SRCDS version, for example `"1.1.2"`. |
| `lemni.Website()` | `"https://github.com/Augaton/rusty-srcds"`. |
| `lemni.Info()` | Table with `version`, `map`, `tick`, `tickrate`, `curtime`, `uptime`, `players`, `maxplayers`, `entities` and `lua_memory_kb`. |
| `lemni.Traffic(ply)` | Table with `out_bytes`, `out_packets`, `in_bytes` and `in_packets`: everything sent to and received from that player since they connected. |
| `lemni.SetStreaming(ent, distance)` | Streaming distance for one entity: a distance in units sends it only to players that close (works even when `lemni_entity_streaming` is off), `-1` always sends it, `0` goes back to the server setting. |
| `lemni.SetHibernation(ent, mode)` | `1` never hibernates this entity, `2` always runs its Think at the hibernation interval, `0` goes back to the server setting. |
| `lemni.GetHibernation(ent)` | Current mode of the entity (0, 1 or 2). |
| `lemni.SetClassHibernation(class, mode)` | Same as `SetHibernation` for every entity of a class, for example `lemni.SetClassHibernation("npc_vj_zombie", 2)`. |
| `lemni.SetVoiceLevel(listener, talker, level)` | Forces how `listener` hears `talker`: `0` clear, `1` to `5` more and more muffled, `6` not sent at all, `nil` removes the override. Works with or without `acoustics`. |
| `lemni.GetVoiceLevel(listener, talker)` | Current level (override or acoustic result). |
| `lemni.SetVoiceMode(ply, mode)` / `lemni.GetVoiceMode(ply)` | `"whisper"`, `"talk"` or `"shout"`: how far the voice of the player goes when `lemni_voice_distance` is on. |
| `lemni.SetVoiceRange(ply, units)` | Range of the voice of this player, whatever their mode. `nil` goes back to the mode. |
| `lemni.SetVoiceEffect(ply, effect)` | Changes the voice of the player for everybody: `"radio"`, `"megaphone"`, `"robot"` or `"mask"`, `nil` for none. Works with or without `lemni_voice_distance`. |
| `lemni.SetVoicePitch(ply, semitones)` | Lowers (down to `-12`) or raises (up to `12`) the voice of the player, `0` for their own. Works with or without `lemni_voice_distance`. |
| `lemni.AcousticLoss(a, b)` | Acoustic loss in dB between two positions, players or entities. |
| `lemni.IsIndoors(ply)` | `true` when the player is inside a building (acoustics on). |
| `lemni.GetSetting(name)` / `lemni.SetSetting(name, value)` / `lemni.Settings()` | Read and change Rusty SRCDS options (`backdoor_guard`, `anti_esp`, `net_ratelimit`, `lemni_acoustics` and the other Rusty SRCDS variables). Stock and password variables are refused. |
| `lemni.SetNetLimit(name, limit)` | Adds, changes or removes (`nil`) the limit of one net message in `net_ratelimit_overrides`. Applied on the next tick. |
| `lemni.ScanBackdoors()` | Starts `check_backdoors`. |
| `lemni.Profile(kind, action)` | Runs a profiler: `kind` is `"lua"`, `"net"` or `"leak"`, `action` is `"on"`, `"off"`, `"report"` or `"reset"`. |

```lua
hook.Add("PlayerSay", "radio", function(ply, text)
    if text == "/radio" then
        for _, other in ipairs(player.GetHumans()) do
            if other ~= ply then lemni.SetVoiceLevel(other, ply, 0) end
        end
    end
end)
```

## NPC base

`lemni_npc` is a base for the NPCs of your addons, in place of VJ Base or `base_ai`. The addon describes the NPC and the server does the rest, with the code of the Half-Life 2 NPCs: it sees, moves, attacks and plays the animations. The Lua code of the addon only runs on events, so the NPC costs much less: 120 creatures that fight take 14% of a CPU core, and 47% with VJ Base on the same server ([measurement](../benchmark/linux.md#npc-base-134)).

```lua
-- lua/entities/npc_my_zombie.lua
AddCSLuaFile()
ENT.Base = "lemni_npc"
ENT.PrintName = "My zombie"
ENT.Model = "models/zombie/classic.mdl"
ENT.HP = 200
ENT.Melee = { Range = 60, Damage = 20, Cooldown = 1, HitSound = "Zombie.AttackHit" }
ENT.Ranged = { Class = "hunter_flechette", Range = 1200, Burst = 8, Speed = 2000 }
ENT.Sounds = { Idle = "Zombie.Idle", Alert = "Zombie.Alert", Pain = "Zombie.Pain", Death = "Zombie.Die" }

function ENT:OnAttack(enemy, ranged)
    if not ranged then enemy:Ignite(3) end
end

list.Set("NPC", "npc_my_zombie", { Name = ENT.PrintName, Class = "npc_my_zombie", Category = "My addon" })
```

| Field | Default | Description |
| --- | --- | --- |
| `Model`, `HP`, `Hull` | classic zombie, `100`, `HULL_HUMAN` | Body. |
| `NPCClass` | `CLASS_ZOMBIE` | Decides who its enemies are. `AddRelationship` and `AddEntityRelationship` work too. |
| `SightDistance`, `BloodColor` | `2048`, `BLOOD_COLOR_RED` | |
| `Melee` | none | `Range` (gap between the two bodies, `50`, at least `25`), `Damage` (`10`), `Cooldown` (`0.5`), `DamageType` (`DMG_SLASH`), `HitTime` (moment of the blow in the animation, from 0 to 1, `0.4`), `Act`, `Sound`, `HitSound`, `MissSound`. |
| `Ranged` | none | `Class` (projectile to create; without it the NPC fires bullets of `Damage`, `10`), `Range` (`1000`), `Burst` (`1`), `Delay` between two shots (`0.1`), `Cooldown` between two bursts (`2`), `Speed` of the projectile (`1000`), `Spread` in degrees (`2`), `Act`, `Sound`. |
| `Sounds` | none | `Idle`, `Alert`, `Pain`, `Death`. A sound is a name, or a list of names to choose from. |

| Event | When |
| --- | --- |
| `ENT:OnNewEnemy(enemy)` | It has a new enemy. |
| `ENT:OnAttack(enemy, ranged)` | A blow lands or a shot leaves. `return true` replaces it with your own code. |
| `ENT:OnTakeDamage(dmg)` | Before it loses health. Change `dmg`, or `return true` to take nothing. |
| `ENT:OnDeath(dmg)` | It dies. `return true` leaves no corpse. |

An NPC without any attack runs away from its enemies. There is nothing to install: players get the base from the server. An addon that uses it does not work on the stock server.

## Native API for binary modules

A binary module (`gmsv_<name>_win64.dll` or `gmsv_<name>_linux64.dll`) that exports `lemni_open` receives the Rusty SRCDS API table when it is loaded, before `gmod13_open`. The same module still works on a stock server, where `lemni_open` is simply never called. Include [`sdk/lemni_api.h`](../sdk/lemni_api.h):

```c
#include "lemni_api.h"

static const LemniApi *L;
static unsigned long long ticks;

static void on_tick(void *user) { ticks++; }

static void on_status(int argc, const char *const *argv, void *user) {
    LemniServerInfo info;
    char text[128];
    if (L->server_info(&info) == LEMNI_OK) {
        snprintf(text, sizeof text, "tick %llu, %d/%d players, %d entities\n", info.tick, info.players, info.max_players, info.entities);
        L->print(text);
    }
}

static void on_voice(int talker, float *pcm, int samples, int rate, void *user) {
    for (int i = 0; i < samples; i++) pcm[i] *= 0.8f;
}

LEMNI_EXPORT int lemni_open(const LemniApi *api) {
    if (api->version < LEMNI_API_VERSION || api->size < sizeof(LemniApi)) return -1;
    L = api;
    L->register_tick(on_tick, 0);
    L->register_command("mymodule_status", "Prints server status", on_status, 0);
    L->voice_set_hook(on_voice, 0);
    return 0;
}
```

| Function | Description |
| --- | --- |
| `version_string()` | Rusty SRCDS version. |
| `print(text)` | Prints to the server console. |
| `server_info(out)` | Tick, curtime, tick interval, player and entity counts. |
| `cvar_get(name, buf, len)` / `cvar_set(name, value)` | Reads and sets console variables. `rcon_password`, `sv_password` and the Steam account token are refused with `LEMNI_ERR_DENIED`. |
| `ent_exists(index)`, `ent_serial(index)`, `ent_class(index, buf, len)` | Entity checks. Keep the serial with an index to detect that a slot was reused. |
| `ent_count()`, `ent_list(out, max)` | Entity count and indexes. |
| `ent_get(index, key, out)` / `ent_set(index, key, value)` | Reads and writes any engine value of an entity through a typed `LemniValue`. Keys: `origin`, `angles`, `velocity`, `health`, `model`, any network variable as `prop:<name>` (for example `prop:m_iHealth`), physics values (`phys_vel`, `phys_angvel`, `phys_mass`, `phys_motion`, `phys_collide`, `phys_gravity`, `phys_damping`, `phys_inertia`, `phys_material`, `phys_asleep`, `phys_wake`, `phys_sleep`, `phys_impulse`, `phys_torque` and more) and vehicle values (`veh_speed`, `veh_throttle`, `veh_steering`, `veh_engine`, `veh_gear`, `veh_rpm` and more). For string results set `s` and `s_len` to your buffer. |
| `trace(start, end, mask, ignore_entity, out)` | World and entity trace (`mask 0` = solid). |
| `player_traffic(player_index, out4)` | Bytes and packets sent and received for a player. |
| `register_tick(fn, user)` / `unregister_tick(fn, user)` | Called once per server tick on the main thread, after Lua. There are no ticks while an empty server hibernates (`sv_hibernate_think 0`). |
| `register_command(name, help, fn, user)` | Adds a console command (letters, digits and `_`; names that already exist are refused). |
| `set_stream_policy(index, distance)` | Same as `lemni.SetStreaming`. |
| `set_hibernation(index, mode)` | Same as `lemni.SetHibernation`. |
| `acoustic_loss(a, b, out_db)` | Acoustic loss in dB between two positions. |
| `voice_set_level(listener, talker, level)` / `voice_get_level(listener, talker)` | Same as the Lua functions (`level -1` removes the override). |
| `voice_set_hook(fn, user)` | Receives the decoded audio of every talker (16 kHz mono floats, 20 ms frames) and can change it in place before it is sent. Runs on the voice thread, so it must be fast and must not call other API functions. `NULL` removes the hook. |

Rules:

- Every function returns `LEMNI_OK` (0) or a negative error: `LEMNI_ERR_ARG` (bad argument), `LEMNI_ERR_THREAD` (called outside the main thread), `LEMNI_ERR_NOT_FOUND`, `LEMNI_ERR_DENIED`, `LEMNI_ERR_BUFFER` (string cut to fit your buffer), `LEMNI_ERR_UNAVAILABLE`. Functions that read text return the length on success.
- Call the API from the main thread only: from `lemni_open`, from your Lua functions, from tick and command callbacks. The voice hook is the only callback on another thread.
- Every pointer and index you pass is checked and no internal pointer is ever returned, so a wrong call returns an error instead of corrupting the server. The `LemniApi` table stays valid for the whole life of the process.
- New functions are only ever added at the end of `LemniApi` and `version` goes up. Check `version` and `size` in `lemni_open` before using newer functions.
