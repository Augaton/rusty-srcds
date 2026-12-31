# Security

[Rusty SRCDS](../README.md) | [Français](fr/security.md) | [Русский](ru/security.md)

## Backdoor scan

`check_backdoors` runs in the background (the server keeps running normally) and looks everywhere code can hide:

- every addon folder and `.gma` in `garrysmod/addons`
- downloaded workshop addons (`garrysmod/cache/workshop` and the Steam workshop cache)
- `garrysmod/lua`, `garrysmod/gamemodes`, `garrysmod/data`, `garrysmod/cfg`
- every content file: models, materials, sounds, maps, particles and resources, loose or inside `.gma`

It looks for:

- code downloaded from the internet and run (`http.Fetch` or `HTTP` with `RunString` or `CompileString`)
- code received from players and run (`net.Read*` with `RunString` or `CompileString`)
- decoded, decompressed or file based code that gets run
- known backdoor net messages and known backdoor panels
- access to `rcon_password` or `cfg/server.cfg`
- hard coded SteamIDs that get superadmin
- obfuscated code: escaped strings, long `string.char(...)` sequences and encoded `_G[...]` lookups, decoded to show what they hide
- Lua hidden in content files (a `.vtf`, `.mdl`, `.txt` and so on that contains Lua that runs strings) and `.lua` files hidden in content folders
- console commands taken from the network, `sv_allowcslua` changes, Discord webhooks and paste sites
- binary modules in `lua/bin`, listed so you can check that you trust each one
- names and code built at runtime to hide from scanners: `"Run" .. "String"`, `string.char`, `string.reverse`, `("..."):reverse()`, `string.format`, `table.concat`, escaped strings, number tables and `util.Base64Decode` / `util.Decompress` payloads are evaluated, and decoded payloads are scanned again as Lua
- globals reached through `_G[...]`, `getfenv()[...]` or `rawget(_G, ...)` with a built name
- data flow inside each file: values from `net.Read*`, `http.Fetch` / `http.Post` / `HTTP` callbacks (also named callback functions), `sql.Query` and `file.Read` followed through variables, aliases (`local R = RunString`), function return values, `pcall` and `xpcall` until they reach `RunString`, `CompileString`, `RunStringEx` or a console command
- `garrysmod/sv.db` and `garrysmod/cl.db`, where some backdoors store their code

The console shows a summary and the full report is saved to `garrysmod/data/rusty_backdoor_report.txt`. Findings are sorted as high (very likely malicious), medium (suspicious, review the code) and low (information). A finding is a pattern match, not proof: open the file and read the code before you delete anything. Matches inside Lua comments are ignored.

Lua is read with a real Lua and GLua tokenizer, so comments (`--`, `--[[ ]]`, `//`, `/* */`) and strings are told apart exactly: code placed after a `"--"` string or inside fake comment markers is still scanned.

## Runtime backdoor guard

A scanner only sees code that is on disk. Many backdoors download their real code when the server starts (a first stage fetches a second stage from a panel). `backdoor_guard` (`backdoor_guard = 1` in `rusty.ini`, on by default) watches this at runtime: every string that comes from a net message (`net.ReadString`, `net.ReadData`, also after `util.Decompress` or `util.Base64Decode`) or from an HTTP body (`http.Fetch`, `http.Post`, `HTTP`) is remembered. When such a string, or code containing it, reaches `RunString`, `CompileString`, `RunStringEx`, `RunConsoleCommand` or `game.ConsoleCommand`, the server prints:

```
[backdoor_guard] detected RunString with code from HTTP https://example.com/stage2.php at addons/someaddon/lua/autorun/server/init.lua:12: <first characters of the code>
```

For net messages it shows the message name and the player who sent it. Each warning is also appended to `garrysmod/data/rusty_backdoor_guard.txt`. With `backdoor_guard 2` the call is blocked as well (`RunString` and `CompileString` act as if the code failed to compile, console commands are not run). Some paid addons load their code over HTTP on purpose (DRM loaders): check the log for those before you switch to `2`. The guard costs nothing measurable and can be changed live.

## Net message rate limits

Clients can flood a server with net messages, either to crash it or to abuse an addon that does heavy work per message. `net_ratelimit` limits how many net messages each player may send per second and `net_ratelimit_bytes` how many bytes. The check runs in Rust when the message arrives, before `net.Receive` callbacks, so dropped messages cost almost nothing. Single messages can get their own limit with `net_ratelimit_overrides`, which works even with the global limits off:

```ini
[security]
net_ratelimit = 200
net_ratelimit_bytes = 65536
net_ratelimit_overrides = DarkRP_spawnProp:5, ulx_cmd:10
```

When a player goes over, the console prints the player, the message and how many were dropped. All three are off by default.

## Addon permissions

`addon_permissions` controls which addons may make web requests (`http.Fetch`, `http.Post`, `HTTP`) and write or delete files (`file.Write`, `file.Append`, `file.Delete`, `file.Rename`, `file.CreateDir` and `file.Open` in a write mode). Each call is attributed to the addon whose code made it, folder addons and workshop `.gma` addons alike. Loose Lua files, gamemodes and the base game are always allowed.

1. Set `addon_permissions = 1` and play normally for a while. Every access is written once to `garrysmod/data/rusty_permissions_log.txt` with a suggested line.
2. Copy the lines you agree with into `garrysmod/cfg/rusty_permissions.txt`.
3. Set `addon_permissions = 2`. Anything else is blocked: web requests fail with the error `blocked by addon_permissions` and file writes return nothing.

```
; <addon> http=<hosts> file=<write|none>
; hosts are separated by commas, * allows every host, .example.com allows example.com and its subdomains
lvs_base http=raw.githubusercontent.com
darkrpmodification http=none file=write
myaddon http=api.example.com,.steampowered.com file=write
* http=none file=none
```

The `*` line applies to addons that have no line of their own. The file is reloaded automatically when it changes.

## Stolen clientside Lua (experimental)

Players can copy the clientside and shared Lua that a server sends them. With `lua_rename_locals = true`, the files of addons and custom gamemodes are sent without comments and with their local variables renamed. This makes them hard to read and to reuse. **It does not prevent the theft**: a client must receive the code to run it, so keep prices, checks, API keys and webhooks in serverside files.

This option is experimental and off by default:

- Each renamed file is compiled and must give the same bytecode as the original. A file that does not is sent as it is, and the console says how many there are. `verbose = true` in `[console]` gives their names.
- Names of functions, parameters, globals and table fields do not change, nor do strings. Line numbers in errors stay right, but an error such as `attempt to index local 'x'` shows the new name.
- An addon that looks for local variables by their name on the client, with `debug.getlocal` or `debug.getupvalue`, does not find them. If an addon misbehaves on clients, turn this option off first.
- Files placed directly in `garrysmod/lua` and the files of the game are not changed.

It applies at map start.
