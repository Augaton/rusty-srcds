# Configuration and console commands

[Rusty SRCDS](../README.md) | [Français](fr/configuration.md) | [Русский](ru/configuration.md)

`rusty.ini` lives next to the server executable. The server creates it on the first start, with every option, its default value and a comment. Restart the server after editing it.

An update adds the new options to your file with their default value. Your own values are never changed.

The tables below give the console variable of each option, when it has one. It changes the option live, in the console or over rcon, until the next restart. There, `true` is `1` and `false` is `0`. The values of `rusty.ini` win over `cfg/server.cfg`: setting one of these variables in `server.cfg` does nothing.

## [general]

| `rusty.ini` | Console variable | Default | Description |
| --- | --- | --- | --- |
| `fast_join` | `sv_lua_bundle` | `true` | Send clientside Lua as a few compressed packs instead of hundreds of files. See [Fast join](hosting.md#fast-join). |
| `workshop_auto_download` | `rusty_workshop_auto_download` | `true` | Players automatically download the `host_workshop_collection` addons the server mounts when they contain models, materials, sounds or maps, so no `resource.AddWorkshop` file is needed. Lua only addons are skipped. |
| `auto_restart` | none | `true` | Restart the server automatically when it crashes. See [Anti-crash](hosting.md#anti-crash). |
| `lua_loop_timeout` | none | `10` | Stop Lua code that runs this many seconds without returning (an infinite loop) with a normal Lua error naming the file and line, instead of freezing the server. `0` turns it off. See [Anti-crash](hosting.md#anti-crash). |
| `crash_quarantine` | none | `true` | Remove a hook or timer that crashed or froze the server, so it cannot take it down again. See [Anti-crash](hosting.md#anti-crash). |
| `p2p` | none | `false` | Let players join through Steam peer to peer, without port forwarding. Same as the `-p2p` launch option. See [Peer to peer (P2P)](hosting.md#peer-to-peer-p2p). |

## [updates]

| `rusty.ini` | Console variable | Default | Description |
| --- | --- | --- | --- |
| `auto_update` | none | `true` | Download and install new versions automatically. |
| `check_minutes` | none | `30` | How often a running server checks for a new version, in minutes. `0` checks only at startup. |
| `restart_when_empty` | none | `true` | Restart into a downloaded update as soon as the server is empty. |
| `url` | none | `https://github.com/Augaton/rusty-srcds/releases/latest/download` | Where `version.txt`, `windows.zip`, `linux.zip` and their signatures are downloaded from. |

## [console]

| `rusty.ini` | Console variable | Default | Description |
| --- | --- | --- | --- |
| `banner` | none | `true` | Show the Rusty SRCDS banner at startup. |
| `colors` | none | `true` | Colored console output. Turn it off if your host panel shows odd characters. |
| `verbose` | none | `false` | Show detailed technical logs (performance stats, loading details, connection steps). Off keeps the console like a normal server: warnings, errors, Lua output, joins and leaves. |
| `show_ip` | none | `false` | Show the IP address of players when they connect. |
| `clock` | none | `auto` | Clock of the console timestamps (server local time): `auto` follows the regional settings of the machine, `12` uses a 12 hour clock with AM/PM, `24` a 24 hour clock. |
| `prompt` | none | `auto` | Interactive command prompt with line editing and history. `auto` turns it on in a real terminal and off on host panels, whose web console would show a stray `>` after every line. `true` is always on, `false` always off. |

## [gameplay]

| `rusty.ini` | Console variable | Default | Description |
| --- | --- | --- | --- |
| `smooth_vehicles` | none | `true` | Smoother vehicle handling than stock. See [Smooth vehicles](hosting.md#smooth-vehicles). `false` gives the stock Source handling. |
| `bot_wander` | `rusty_bot_wander` | `true` | Bots added with the `bot` command walk around on their own and turn at walls, like on a stock server. `false` keeps them standing still. |
| `superadmin_host` | `rusty_superadmin_host` | `false` | Superadmins count as the listen server host. See [Superadmins as host](hosting.md#superadmins-as-host). |
| `acoustics` | `rusty_acoustics` | `false` | Acoustic voice chat: walls, doors and buildings muffle and lower voices, see [Acoustic voice chat](voice.md#acoustic-voice-chat). |
| `acoustics_range` | `rusty_acoustics_range` | `2000` | Distance in units up to which doors, props and ways around walls count for voices. Beyond it, only the walls in a straight line do. |
| `voice_distance` | `rusty_voice_distance` | `false` | Voices get quieter with the distance, and players whisper, talk or shout, see [Voice distance and voice changes](voice.md#voice-distance-and-voice-changes). |
| `voice_whisper` / `voice_talk` / `voice_shout` | `rusty_voice_whisper` / `rusty_voice_talk` / `rusty_voice_shout` | `100` / `500` / `750` | How far the voice of a player goes in each mode, in units. |
| `voice_shout_seconds` | `rusty_voice_shout_seconds` | `10` | A shout goes back to talk after this many seconds of silence, `0` for never. |

## [performance]

| `rusty.ini` | Console variable | Default | Description |
| --- | --- | --- | --- |
| `perf_report` | `rusty_perf` | `false` | `1` prints a frame time breakdown per subsystem every 10 seconds. |
| `trim_memory` | `rusty_trim_memory` | `true` | Gives unused memory back to the system every 30 seconds. |
| `lua_gc_pause` | `rusty_lua_gc_pause` | `130` | Lua garbage collector pause in percent (50 to 1000). Lower uses less memory and more CPU. Applied live. |
| `auto_purge_minutes` | `rusty_auto_purge` | `0` | Runs `rusty_purge` every N minutes. `0` turns it off. |
| `entity_streaming` | `rusty_entity_streaming` | `false` | `1` stops sending entities that are farther than `rusty_entity_streaming_distance` from a player. Players, their vehicles and map brushes are always sent. Far entities go dormant on the client exactly like entities outside the PVS. |
| `entity_streaming_distance` | `rusty_entity_streaming_distance` | `6000` | Distance in units used by `rusty_entity_streaming` (minimum 256). |
| `entity_hibernation` | `rusty_entity_hibernation` | `false` | `1` slows down scripted entities that are far from every player: their Lua Think runs only every `rusty_entity_hibernation_interval` seconds. They keep their state and physics is not affected. With no player on the server, every scripted entity is far. An NPC that far away and with nothing to do (no enemy, not moving) also thinks and moves its animation only at this interval; damage, an enemy, a schedule or a map input wakes it at once. |
| `entity_hibernation_distance` | `rusty_entity_hibernation_distance` | `4000` | Distance in units from the nearest player used by `rusty_entity_hibernation`. |
| `entity_hibernation_interval` | `rusty_entity_hibernation_interval` | `1` | Seconds between two Think calls of a hibernated entity. |
| `cpu_cores` | none | empty | CPU cores reserved for this server. Empty lets the system decide. See [Running several servers on one machine](hosting.md#running-several-servers-on-one-machine). |

## [security]

| `rusty.ini` | Console variable | Default | Description |
| --- | --- | --- | --- |
| `anti_decompress_crash` | `anti_decompress_crash` | `true` | Protects `util.Decompress` against decompression bombs (the "decompress crash" where a client sends a tiny compressed net message that expands to gigabytes and crashes the server). Output is limited to 64 MB unless the addon asks for more, the decoder memory is limited and nothing is allocated from the size the data claims. `0` = stock behaviour. |
| `anti_esp` | `anti_esp` | `false` | `1` sends another player to a client only when that player is actually visible from the client's eyes. Visibility is tested in Rust against world brushes, terrain, closed doors and opaque props anyone placed (glass, fences and translucent props do not hide anyone). If any part of the player shows, even a hand, a foot or the weapon they hold, they are visible, at any distance. Movement is predicted so players do not pop in late when they come around a corner. Wallhacks and ESP cheats get nothing to draw for players behind walls. |
| `anti_esp_bypass` | `anti_esp_bypass` | `superadmin` | Usergroups that always see every player even with `anti_esp` on, so staff tools (spectate, admin modes) keep working. Comma separated; groups that inherit one of them count too. |
| `anti_bhop` | `anti_bhop` | `false` | `1` stops bunny hopping from building speed: when a player jumps from the ground, their horizontal speed is capped to their current maximum speed. The same rule runs on the client, so movement stays smooth. Speed given by addons (slides, dashes) is not affected. |
| `lua_rename_locals` | `sv_lua_rename_locals` | `false` | **Experimental.** `1` sends the clientside Lua of addons and custom gamemodes without comments and with its local variables renamed. Applies at map start. See [Stolen clientside Lua](security.md#stolen-clientside-lua-experimental). |
| `backdoor_guard` | `backdoor_guard` | `1` | Watches strings that arrive from net messages and HTTP bodies. When one of them reaches `RunString`, `CompileString`, `RunStringEx`, `RunConsoleCommand` or `game.ConsoleCommand`, `1` prints a warning with the source (net message name and the player who sent it, or the URL) and the file and line of the call, and appends it to `garrysmod/data/rusty_backdoor_guard.txt`. `2` does the same and blocks the call. `0` = off. |
| `net_ratelimit` | `net_ratelimit` | `0` | Maximum net messages a player may send each second. Extra messages are dropped before any Lua receiver runs and the console names the player (once every 5 seconds per player). `0` = off. |
| `net_ratelimit_bytes` | `net_ratelimit_bytes` | `0` | Maximum net message bytes a player may send each second. `0` = off. |
| `net_ratelimit_overrides` | `net_ratelimit_overrides` | empty | Limits for single messages per player and second, for example `DarkRP_spawnProp:5, ulx_cmd:10`. Used even when `net_ratelimit` is `0`; a message listed here uses only its own limit. |
| `addon_permissions` | `addon_permissions` | `0` | `1` logs every web request and file write each addon makes to `garrysmod/data/rusty_permissions_log.txt`, with a ready to paste line for the allowlist. `2` blocks what `cfg/rusty_permissions.txt` does not allow. `0` = off. |

## Other variables

These two have no key in `rusty.ini`. Set them in `cfg/server.cfg`.

| Variable | Default | Description |
| --- | --- | --- |
| `net_reliable_pipeline` | `8` | Reliable chunks in flight per stream (1 = stock behaviour). Makes joining and large downloads faster. |
| `net_reliable_burst` | `8` | Extra reliable packets per tick while a client has data waiting (0 = stock behaviour). |

## Console commands

These commands work in the server console and over rcon. All the commands and console variables of stock srcds are available as usual.

| Command | Description |
| --- | --- |
| `check_backdoors` | Scans the whole server for backdoors and prints what it finds. See [Backdoor scan](security.md#backdoor-scan). |
| `rusty_profile on` | Starts the Lua profiler. It times every hook, timer, entity Think and net receiver, and groups the time per addon. |
| `rusty_profile off` | Stops the profiler, prints the report and saves it to `garrysmod/data/rusty_profile.txt`. |
| `rusty_profile report` | Prints and saves the report without stopping. |
| `rusty_profile reset` | Clears the counters and keeps profiling. |
| `rusty_purge` | Frees memory that is no longer used without a restart: Lua garbage, data of removed entities, models and physics shapes that nothing uses anymore. Prints what was freed. |
| `rusty_stringtables` | Shows how full every string table is (model, sound and decal precache, network strings, downloads) with a warning when one is almost full. |
| `rusty_stringtables <table> [filter]` | Lists the entries of one table, for example `rusty_stringtables modelprecache weapons`. |
| `rusty -v` | Shows the Rusty SRCDS version and build. |
| `rusty help` | Lists every Rusty SRCDS command and option with its current value. |
| `tps` | Shows the real tick rate over the last 1, 10 and 60 seconds, the average and worst tick time over 10 seconds, and the CPU use of the server. |
| `rusty website` | Shows the Rusty SRCDS website. |
| `rusty_netprofile on` / `off` / `report` / `reset` | Network profiler: bandwidth per net message (with the addon and the file and line that sends or receives it), per addon and per player, `SendLua` and usermessages, plus all traffic per player (snapshots, sounds, voice, files). `off` prints the report and saves it to `garrysmod/data/rusty_netprofile.txt`. Nothing is measured while it is off. |
| `rusty_leakprofile on [seconds]` / `off` / `report` / `reset` | Leak profiler: samples entities alive per creating addon, hooks, named timers, net receivers, global tables and Lua memory every N seconds (30 by default) and reports what keeps growing, to `garrysmod/data/rusty_leakprofile.txt`. Let it run an hour or more with players for useful results. |
| `rusty_acoustics_test` | Prints the acoustic loss in dB and the resulting voice volume between every pair of players in range, and who is indoors. |
