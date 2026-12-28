<h1 align="center">Rusty SRCDS</h1>

<p align="center">A high performance Garry's Mod dedicated server, rewritten in Rust.</p>

<p align="center">Rusty SRCDS is an independent, modified version of <a href="https://github.com/oracleidt/lemni-srcds">Lemni SRCDS</a>, created by Oracle. It is not published or supported by the author of Lemni SRCDS.</p>

<p align="center">
  <a href="https://github.com/Augaton/rusty-srcds/releases/latest">Downloads</a> |
  <a href="patch-notes/">Patch notes</a> |
  <a href="#documentation">Documentation</a> |
  <a href="benchmark/">Benchmarks</a> |
  <a href="docs/README.fr.md">Français</a> |
  <a href="docs/README.ru.md">Русский</a>
</p>

---

Rusty SRCDS replaces the program of the Garry's Mod dedicated server (`srcds`). Players join with the normal, unmodified game. Your gamemodes, addons, maps, `server.cfg` and Workshop content stay where they are and keep working. It is tested with DarkRP, Sandbox, ULX and ULib.

Measured on Linux, on the same machine, against both versions of the stock server:

| | Stock 32-bit | Stock 64-bit | Rusty SRCDS 1.3.2 |
| --- | ---: | ---: | ---: |
| CPU, 100 players and 150 props | 105% of a core | 107% | **45%** |
| Memory, 100 players and 150 props | 316 to 326 MB | 343 to 344 MB | **242 MB** |
| Ticks per second, 300 props falling (target: 66) | 11 to 19 | 9 to 10 | **66** |
| One `util.TraceLine` | 5.5 µs | 4.8 µs | **1.2 µs** |

All the tests, including those where stock is still better, are in [benchmark](benchmark/).

## Installation

You need a working Garry's Mod dedicated server, installed with SteamCMD (app 4020). Rusty SRCDS is 64-bit only.

1. Download `windows.zip` or `linux.zip` from the [latest release](https://github.com/Augaton/rusty-srcds/releases/latest).
2. Extract it into the root folder of your server, the one that contains `garrysmod`.
   - Windows: `srcds_win64.exe` and `srcds.exe` replace the stock ones.
   - Linux: `lemni_srcds`, `srcds_run` and `srcds_run_x64` replace the stock scripts.
3. Start the server the same way as before.

On Linux, install the game files from the `x86-64` branch: `app_update 4020 -beta x86-64`. On the default 32-bit branch, Rusty SRCDS downloads the 64-bit Steam libraries it needs on the first start, but switching to `x86-64` is still recommended.

To go back to the stock server, verify the game files with SteamCMD: `app_update 4020 validate`.

Do you come from Lemni SRCDS? See [Coming from Lemni SRCDS](docs/hosting.md#coming-from-lemni-srcds).

## Starting the server

The usual launch options of srcds work, and so do those that host panels add (`-autoupdate`, `-debug`, `-pidfile` and similar).

Windows:

```bat
srcds_win64.exe -console -game garrysmod -port 27015 +maxplayers 32 +gamemode darkrp +map gm_construct
```

Linux:

```sh
./srcds_run -game garrysmod -port 27015 +maxplayers 32 +gamemode darkrp +map gm_construct
```

`srcds_run` restarts the server when it stops, like the stock script. Add `-norestart` to disable that.

`server.cfg`, `autoexec.cfg`, `sv_password`, `rcon_password`, `host_workshop_collection`, `sv_downloadurl` and the other console variables work as on the stock server.

## Configuration

Everything that is specific to Rusty SRCDS is in one file, `lemni.ini`, created next to the program on the first start. The default values suit most servers. These are the ones to know:

| Option | Default | What it does |
| --- | --- | --- |
| `auto_update` | `true` | Installs new versions when the server is empty. |
| `auto_restart` | `true` | Starts the server again after a crash. |
| `smooth_vehicles` | `true` | Smoother vehicles than stock. `false` gives the stock handling. |
| `p2p` | `false` | Players join through Steam, without opening a port. |
| `anti_esp` | `false` | Hides the players behind walls from wallhacks. |
| `net_ratelimit` | `0` | Limits the net messages of each player per second. |
| `voice_distance` | `false` | Players whisper, talk or shout. |

All the options and console commands are in [Configuration and console commands](docs/configuration.md).

## Features

**Fast for players**

- [Fast join](docs/hosting.md#fast-join): clientside Lua is sent as a few compressed packs instead of hundreds of files.
- Regular ticks, even with 100 players: their work is spread over several threads.
- [Smooth vehicles](docs/hosting.md#smooth-vehicles): the physics of vehicles runs several steps per tick while driving.

**Stays up**

- [Anti-crash](docs/hosting.md#anti-crash): the server restarts after a crash, stops endless Lua loops, and names the file and line at fault.
- [Automatic updates](docs/hosting.md#automatic-updates), signed and installed when the server is empty.
- [Peer to peer](docs/hosting.md#peer-to-peer-p2p) hosting, and [CPU cores reserved](docs/hosting.md#running-several-servers-on-one-machine) for each server of a machine.

**Protects your server**

- [Backdoor scan](docs/security.md#backdoor-scan) of all your files, and a [guard](docs/security.md#runtime-backdoor-guard) that watches the code received while the server runs.
- [Limits on net messages](docs/security.md#net-message-rate-limits) and [permissions for addons](docs/security.md#addon-permissions).
- [Clientside Lua that is hard to reuse](docs/security.md#stolen-clientside-lua-experimental) once stolen (experimental).

**Voice**

- [Acoustic voice chat](docs/voice.md#acoustic-voice-chat): walls and doors muffle voices.
- [Voice distance and voice changes](docs/voice.md#voice-distance-and-voice-changes): whisper, talk, shout, radio, mask.

**Tools and addons**

- [Profilers](docs/configuration.md#console-commands) for Lua, the network and memory leaks.
- A [Lua library](docs/addons.md#lua-api), a fast [base for NPCs](docs/addons.md#npc-base) and a [native API](docs/addons.md#native-api-for-binary-modules) for binary modules.

## Differences with the stock server

The goal is to behave like the stock server, so that addons and maps need no change. Some things are not there yet. This is the state of version 1.3.4: what was found by playing the same scenes on both servers. It is not a complete list.

**Binary modules**

- 32-bit modules do not load. Use the [64-bit build](docs/hosting.md#binary-modules) of each module.

**NPCs**

- The strider does not walk and has no cannon, the hunter does not charge, and the attack helicopter drops no bombs. The large units leave no smoke when they are damaged.
- Zombies take all the damage of buckshot, against 62.5% on stock.
- The vortigaunt takes all the damage of bullets, slashes and explosions in the chest and stomach, against half on stock.
- Crush damage (`DMG_CRUSH`) hurts hunters and antlion guards. On stock it does nothing to them.

**Weapons**

- A fully charged shot of the jeep gun does 150 damage, against 250 on stock.

**Map entities**

These appear in some maps and do nothing yet:

- guns and trains: `func_tank` and its variants, `func_trackchange`, `func_trackautochange`;
- scripted scenes: `scripted_sequence`, `scripted_sentence`, `aiscripted_schedule`;
- NPCs: `npc_sniper`, `npc_turret_ground`, `npc_enemyfinder`, `npc_apcdriver`, `npc_vehicledriver`, and the creatures of Half-Life: Source (`monster_*`);
- others: `multi_manager`, `env_headcrabcanister`, `env_microphone`, `env_gunfire`, `env_bubbles`.

**Lua**

- `Entity:DispatchTraceAttack` works on a copy of the damage. On stock, the object you pass keeps the changes made by hooks such as `ScalePlayerDamage`.
- `Player:FireBullets` always uses the `Damage` of the bullet. On stock, against players, a Half-Life 2 weapon in hand replaces it with its own damage.
- `Entity:TranslateBoneToPhysBone` returns 0 for an NPC.

**Speed**

- Stock is still faster at a few things, such as explosions among hundreds of props. See [the list](benchmark/linux.md#where-stock-is-still-better).

## Documentation

| Page | Contents |
| --- | --- |
| [Configuration and console commands](docs/configuration.md) | Every option of `lemni.ini`, its console variable, and the commands. |
| [Running a server](docs/hosting.md) | Joining, crashes, updates, several servers, P2P, vehicles, binary modules, Steam, web requests. |
| [Security](docs/security.md) | Backdoors, net message limits, addon permissions, stolen Lua. |
| [Voice chat](docs/voice.md) | Walls, distance, voice changes. |
| [For addon developers](docs/addons.md) | Lua library, NPC base, native API. |
| [Building from source](docs/building.md) | Windows, Linux, release packages, project layout. |

## License

Copyright (c) 2026 Oracle.

Rusty SRCDS is a modified version of Lemni SRCDS. It is source-available under the [PolyForm Noncommercial License 1.0.0](LICENSE.md) with an additional permission:

- **Allowed:** running Rusty SRCDS for your own game servers and modifying it for that purpose, including servers that accept donations or sell ranks, items or perks.
- **Not allowed without written permission from Oracle:** game server hosting providers offering, preinstalling, bundling or reselling Rusty SRCDS to customers.

Third-party components keep their own licenses, see [dist/THIRD_PARTY_LICENSES.txt](dist/THIRD_PARTY_LICENSES.txt) and [NOTICE](NOTICE).

Garry's Mod is a trademark of Facepunch Studios. Rusty SRCDS is not affiliated with Facepunch Studios or Valve Corporation.
