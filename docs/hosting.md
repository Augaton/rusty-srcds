# Running a server

[Rusty SRCDS](../README.md) | [Français](fr/hosting.md) | [Русский](ru/hosting.md)

## Fast join

On a stock server, a player joining a DarkRP server receives around 670 clientside Lua files one by one. Rusty SRCDS sends them as compressed packs instead.

- **Pack mode** (used when `sv_allowdownload` is on and `sv_downloadurl` is empty): all clientside Lua is shipped as two compressed packs through the normal in-game download. The client keeps them in `garrysmod/data/rusty/<server id>/`, so rejoining downloads nothing when nothing changed. The client file list drops to about 6 files.
- **Bundle mode** (used automatically when `sv_downloadurl` is set or downloads are off): clientside Lua is grouped into a few compressed bundles sent through the Lua channel.

The in-game download also serves `resource.AddFile` content when no FastDL is configured.

Set `fast_join = false` to send files the stock way.

## Anti-crash

With `auto_restart = true` (the default), Rusty SRCDS runs the server under a small supervisor. If the server crashes or stops unexpectedly, it is started again after about a second, with the same launch options. Stopping it on purpose (`quit`, `exit`, Ctrl+C or the stop button of your host panel) stops it for good.

If the server keeps crashing right after starting (for example a broken addon or a port already in use), the delay grows up to 60 seconds between attempts instead of restarting in a loop.

Set `auto_restart = false`, or add `-norestart` to the launch options, to disable it.

When the server crashes, the console (and `rusty_crash.log`) shows the Lua file and line that was running, for example `addons/myaddon/lua/autorun/server/sv_props.lua:128`, so you know which addon to look at.

Infinite loops cannot freeze the server: Lua code that runs `lua_loop_timeout` seconds (10 by default) without the server finishing a frame is stopped with a normal Lua error naming the file and line, and the server keeps running. This also works inside loops compiled by LuaJIT, in a `string.find` or `string.gsub` whose pattern takes too long, and in an SQL query that never ends.

If nothing can stop what freezes the server (a binary module, for example), the process is ended after 60 seconds without a tick, or six times `lua_loop_timeout` if that is longer, and the supervisor starts it again.

An internal error of the server costs the tick it happens in, and the server goes on. After more than 10 in 10 seconds it restarts instead. A player whose messages cause several of them is dropped.

With `crash_quarantine = true` (the default), the hook or timer that crashed or froze the server is removed after recovering (right away for a freeze, after the restart for a crash) and a console line names it. The removed ones are listed in `garrysmod/data/rusty_quarantine.txt`: delete a line to allow that hook or timer again, for example after updating the addon.

## Automatic updates

With `auto_update = true`, the server checks the [latest release](https://github.com/Augaton/rusty-srcds/releases/latest) at startup and every `check_minutes`. A new version is downloaded in the background and installed the next time the server is empty (`restart_when_empty`) or on the next restart. Your `rusty.ini` is kept and new options are added to it.

Every release is signed. Before installing an update, the server checks its Ed25519 signature, which covers the version number and the SHA-256 hash of the package. An update that is not signed by Rusty SRCDS, or that was modified in any way, is refused.

### Coming from Lemni SRCDS

Install the first Rusty SRCDS version by hand: extract the zip over your server folder. The automatic update of Lemni SRCDS does not install it, because the releases are signed with a different key.

Your settings are kept, and their update address is replaced if it still points to Lemni SRCDS. Everything with a name in `lemni` goes on as described below.

### Names that began with `lemni`

Since 1.3.12, the names of the server begin with `rusty`. There is nothing to change in your configuration, your addons or your binary modules:

- `lemni.ini`, `cfg/lemni_permissions.txt`, `data/lemni` (the bans) and the other files of the server are renamed at the first start. If `rusty.ini` and `lemni.ini` are both there, only `rusty.ini` is read.
- The old names of the console variables and commands still work, in the console, over rcon, in the cfg files, in Lua and in the key binds of the players: `lemni_perf` is `rusty_perf`. As before, the values of the ini file win over `cfg/server.cfg`.
- For addons, the `lemni` library is the `rusty` library, `lemni_npc` is based on `rusty_npc`, and the `LemniVoiceMode` hook and the `lemni_voice` network variable go on.
- Binary modules that export `lemni_open` still load. The new header is `sdk/rusty_api.h`.
- On Linux the program is `rusty_srcds`. `lemni_srcds` is now a small script that starts it.

A version older than 1.3.12 does not know the new names: before going back to one, rename `rusty.ini`, `data/rusty` and `cfg/rusty_permissions.txt` by hand.

## Running several servers on one machine

Give each server its own CPU cores with `cpu_cores`:

```ini
[performance]
cpu_cores = 2,3
```

The first core listed runs the main game thread, the others run the network and helper threads. Ranges work too: `cpu_cores = 4-7`.

## Peer to peer (P2P)

Like the stock dedicated server, Rusty SRCDS can accept players through Steam's peer to peer network. Players then connect to the server's Steam ID instead of its IP address, so the server works behind a router or a firewall without opening any port.

Turn it on with the `-p2p` launch option, or with `p2p = true` in the `[general]` section of `rusty.ini`. Once the server is logged on to Steam, the console shows the command players need:

```
------------------------ Steam P2P ------------------------
Run the following command in a client's console to connect:
         `connect p2p:90298587634253825`
-----------------------------------------------------------
```

- P2P needs Steam, so it does not work with `sv_lan 1`.
- Normal IP connections keep working at the same time.
- An anonymous login gives the server a new Steam ID at every start. Use `sv_setsteamaccount` with a game server token to keep the same `p2p:` address.
- `status` shows `address : p2p:<steam id>` and P2P players show `p2p:<steam id>` as their address.
- `p2p_enabled 0` refuses new P2P players. `p2p_force_reliable 1` sends every packet through the reliable P2P channel (it can help on a bad connection, at the cost of a little latency).

## Superadmins as host

On a dedicated server nobody is the listen server host, so `IsListenServerHost()` is always false and the host only options of the NPCs menu (Disable Thinking, Ignore Players, Keep Corpses, and so on) stay greyed out. This is the same on the stock server.

With `superadmin_host = true` in the `[gameplay]` section of `rusty.ini`, every superadmin counts as the host: `IsListenServerHost()` returns true for them on the server and on their game, and those menu options work for them. The changes they make are applied to the server, except protected settings such as `rcon_password` and `sv_password`. Other players are not affected. It is off by default, which keeps the stock behaviour. The `rusty_superadmin_host` console variable changes it while the server runs.

## Smooth vehicles

With `smooth_vehicles = true` (the default), vehicles keep the speeds and scripts of the stock game but feel smoother:

- Steering is quicker than stock, and the steering angle narrows smoothly as speed rises.
- The tires hold more and lose grip progressively when they start to slide, instead of letting go all at once.
- A stability control stops spins without limiting how hard the car can turn: turning comes from the tires, so the car leans into corners naturally.
- Handbrake slides are easy to catch, and the car stays straight when you are not steering.
- Throttle builds up over a quarter of a second, so launches are less jerky.

Vehicle scripts, `Vehicle:SetVehicleParams`, `SetMaxThrottle`, `SetSteering` and addons that use them keep working: the smoothing is applied on top of their values.

Set `smooth_vehicles = false` for the exact stock handling.

## Binary modules

Binary modules (`lua/bin/gmsv_<name>_win64.dll` on Windows, `lua/bin/gmsv_<name>_linux64.dll` on Linux) load with `require` as on the stock server. Rusty SRCDS provides the `lua_shared` and `tier0` functions these modules use, on both systems. 32-bit modules cannot load in the 64-bit server, so use the 64-bit builds of your modules (for example `gmsv_mysqloo_linux64.dll`, not `gmsv_mysqloo_linux.dll`).

On Linux, modules that look up `lua_shared.so` by path themselves (for example the wOS crypt module) find it too. If a binary module crashes the server, the console prints the module and the function that caused it.

## Steam authentication

Players are validated by Steam like on the stock server. A player whose Steam ticket is rejected, or whom Steam reports as banned, logged in elsewhere or no longer owning the game, is disconnected. A player is never kicked just because Steam is slow to answer, but waits on the loading screen: nobody enters the game under a Steam ID that is not confirmed.

Players are refused until the server is logged on to Steam, so nobody can join with a fake Steam ID during startup or while Steam is down. If Steam cannot be loaded at startup, the server retries every 60 seconds. Start the server with `-insecure` to let players in without a working Steam connection (tickets are still checked when Steam is available, VAC is off), or use `sv_lan 1` for a LAN server.

## Web requests

Like on the stock server, `http.Fetch`, `http.Post` and `HTTP` cannot reach the server itself or its local network (`127.0.0.1`, `192.168.x.x`...). If an addon needs a program on the same machine, a bot or a web panel for example, add the launch option `-allowlocalhttp`.
