# Linux benchmark: stock 32-bit, stock 64-bit, Rusty SRCDS

The other pages of this folder were measured on Windows with version 1.2.0. This one was measured on Linux on 27 December 2026, with both branches of the stock server, and adds stress tests: attacks, broken input, scripts that go wrong and system failures.

## Conditions

- AMD Ryzen 5 3600X, 32 GB RAM, Debian 13. For the CPU tests each server had the same 4 threads (2 cores), for the stress tests 2 threads (1 core) and at most 3 GB of memory. The clients ran on another core.
- `gm_construct`, sandbox, 66 ticks per second, no addon, `-insecure +sv_lan 1`, on the loopback interface. All servers used the game files of their own branch, Rusty those of the `x86-64` branch.
- **Stock 32-bit** is the default branch of the dedicated server, **stock 64-bit** the `x86-64` branch. Neither used the `srcds_run` script, which restarts a server that crashed.
- **Before** is Lemni SRCDS 1.2.4, the version that the work of 1.3.2 started from.
- The clients are the headless clients of `tools/botclient`: they join like a player, move, and acknowledge what they receive.
- CPU is the share of one core (100% = one full core) used by the whole server process over 12 seconds. A range gives the two runs of each test.
- The machine also hosts other servers, on its other cores. Differences below about 10% mean nothing.

## CPU, tick rate and memory

### CPU

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 100 players, 2000 frozen props | 105.0 to 105.2% | 108.0 to 108.2% | 122.2 to 124.3% | 48.2 to 50.5% |
| 100 players, 150 props | 104.7 to 105.0% | 107.0 to 107.5% | 82.1 to 82.3% | 44.7% |
| 24 bots | 9.1 to 9.2% | 8.9 to 9.2% | 20.3 to 23.3% | 8.6 to 9.1% |
| 300 props falling | 98.5 to 99.7% | 98.4 to 98.7% | 33.9 to 34.0% | 29.7 to 30.0% |
| 40 NPCs | 3.2 to 3.4% | 4.4 to 4.9% | 2.6 to 3.0% | 2.5 to 3.2% |
| 3000 frozen props, one player | 11.0 to 11.2% | 14.1 to 14.7% | 8.3 to 8.8% | 4.4 to 4.6% |
| Idle with one bot | 1.5 to 1.7% | 2.9 to 3.0% | 1.5 to 1.8% | 1.5 to 1.6% |

A stock server runs almost everything on one thread, so it cannot go much over 100%: with 100 players it is at that limit and its ticks come late, as the next tables show. Rusty spreads the work of each player over several threads.

### Ticks per second (66 is the target)

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 100 players, 2000 frozen props | 66.7 | 66.7 | 66.0 | 66.0 |
| 100 players, 150 props | 66.7 | 66.7 | 66.0 | 66.0 |
| 24 bots | 66.0 | 66.0 | 66.0 | 66.0 |
| 300 props falling | 11.3 to 18.9 | 9.0 to 9.5 | 66.0 | 66.0 |
| 40 NPCs | 66.0 | 66.0 | 66.0 | 66.0 |
| 3000 frozen props, one player | 66.0 | 66.0 | 66.0 | 66.0 |
| Idle with one bot | 66.0 | 66.0 | 66.0 | 66.0 |

### Time between ticks: 99% are under

A regular server gives 15.2 ms.

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 100 players, 2000 frozen props | 159.9 to 167.1 ms | 169.7 to 174.1 ms | 16.4 to 16.8 ms | 16.6 to 17.1 ms |
| 100 players, 150 props | 116.5 to 119.7 ms | 120.0 to 130.4 ms | 16.4 to 16.6 ms | 16.6 to 16.9 ms |
| 24 bots | 15.3 ms | 15.3 ms | 15.2 ms | 15.2 ms |
| 300 props falling | 192.3 to 433.1 ms | 360.9 to 388.0 ms | 15.2 to 15.3 ms | 15.2 ms |
| 40 NPCs | 15.3 to 15.4 ms | 15.3 ms | 15.2 ms | 15.2 ms |
| 3000 frozen props, one player | 15.5 ms | 15.6 to 15.7 ms | 15.7 to 15.8 ms | 15.6 to 15.9 ms |
| Idle with one bot | 15.2 to 15.4 ms | 15.3 ms | 15.2 ms | 15.2 ms |

### Longest time between two ticks

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 100 players, 2000 frozen props | 374 to 395 ms | 440 to 525 ms | 24 to 50 ms | 23 to 51 ms |
| 100 players, 150 props | 346 to 392 ms | 437 to 508 ms | 23 to 24 ms | 22 to 28 ms |
| 24 bots | 16 ms | 16 ms | 17 to 24 ms | 16 to 17 ms |
| 300 props falling | 201 to 433 ms | 361 to 388 ms | 16 to 17 ms | 16 to 17 ms |
| 40 NPCs | 16 ms | 16 ms | 38 to 42 ms | 16 to 41 ms |
| 3000 frozen props, one player | 16 ms | 16 to 17 ms | 16 ms | 16 to 21 ms |
| Idle with one bot | 15 to 16 ms | 16 ms | 16 ms | 16 ms |

### Memory

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 100 players, 2000 frozen props | 345 to 349 MB | 404 to 410 MB | 271 MB | 267 MB |
| 100 players, 150 props | 316 to 326 MB | 343 to 344 MB | 241 to 243 MB | 242 MB |
| 24 bots | 210 to 212 MB | 230 to 234 MB | 178 to 182 MB | 179 to 184 MB |
| 300 props falling | 197 to 199 MB | 237 MB | 180 to 181 MB | 183 to 185 MB |
| 40 NPCs | 212 MB | 231 MB | 180 to 183 MB | 184 to 186 MB |
| 3000 frozen props, one player | 228 to 230 MB | 255 to 257 MB | 200 to 203 MB | 201 MB |
| Idle with one bot | 189 to 191 MB | 211 MB | 163 to 168 MB | 164 MB |

## NPCs that fight, 1.3.3

Script: [bench_npc_fight.lua](scripts/bench_npc_fight.lua), 28 December 2026. Two camps fight in front of 8 players, and nobody dies. Each server had 2 threads (1 core), both ran at the same time on different cores. One run of 10 seconds each. Stock 32-bit was not measured.

- **VJ Base** ([workshop](https://steamcommunity.com/sharedfiles/filedetails/?id=131759821)) and **DrGBase** ([workshop](https://steamcommunity.com/sharedfiles/filedetails/?id=1560118657)) are the versions of December 2026 from their GitHub repositories. Their AI is written in Lua, and runs for each NPC.
- VJ humans carry weapons and look for cover, VJ creatures only bite. DrGBase uses NextBots, with its own zombies, antlions and headcrabs.

| | Stock 64-bit CPU | Rusty CPU | Stock 64-bit, 99% of ticks under | Rusty, 99% of ticks under | Stock 64-bit, longest tick | Rusty, longest tick |
|---|---:|---:|---:|---:|---:|---:|
| 40 HL2 soldiers and citizens | 44% | 20% | 15.2 ms | 16.3 ms | 16 ms | 25 ms |
| 120 HL2 soldiers and citizens | 118% | 36% | 25.1 ms | 15.7 ms | 27 ms | 27 ms |
| 40 VJ Base humans | 70% | 16% | 22.4 ms | 16.2 ms | 26 ms | 55 ms |
| 120 VJ Base humans | 107% | 28% | 61.8 ms | 15.7 ms | 70 ms | 46 ms |
| 40 VJ Base creatures | 36% | 20% | 15.2 ms | 16.3 ms | 17 ms | 22 ms |
| 120 VJ Base creatures | 93% | 66% | 28.9 ms | 20.0 ms | 35 ms | 31 ms |
| 40 DrGBase NextBots | 33% | 22% | 33.8 ms | 35.4 ms | 55 ms | 146 ms |
| 120 DrGBase NextBots | 80% | 54% | 151.8 ms | 120.7 ms | 210 ms | 146 ms |

DrGBase updates the AI of all its NextBots in the same tick, once per second, on both servers: these are the long ticks. On Rusty the first two or three are the longest, about 130, 65 and 45 ms with 40 NextBots, because the Lua code is not compiled yet. With 120 of them neither server keeps a regular pace.

## NPC base, 1.3.4

Script: [bench_npc_fight.lua](scripts/bench_npc_fight.lua), 28 December 2026. The same zombie, with a melee attack and sounds, on [`lemni_npc`](../docs/addons.md#npc-base) and on `npc_vj_creature_base`. Two camps fight, nobody dies, and no player is connected, so the cost of the network is not included. Both servers are Rusty SRCDS and ran at the same time, each on 1 thread. Average of two runs of 10 seconds, with the threads swapped.

| | VJ Base CPU | `lemni_npc` CPU | VJ Base, blows | `lemni_npc`, blows |
|---|---:|---:|---:|---:|
| 1 creature | 5% | 5% | 6 | 12 |
| 40 creatures | 21% | 8% | 57 | 213 |
| 120 creatures | 47% | 14% | 171 | 636 |

The creatures of `lemni_npc` struck almost four times as often, so they do more work in this test, not less. The line with 1 creature was measured once.

## Lua timings

Microseconds per call, best of three starts, without load.

### Hooks

Script: [bench_hooks.lua](scripts/bench_hooks.lua), empty hooks.

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| `hook.Run` with 1 hook | 0.091 | 0.090 | 0.149 | 0.001 |
| `hook.Run` with 4 hooks | 0.194 | 0.217 | 0.330 | 0.016 |
| `hook.Run` with 16 hooks | 0.619 | 0.701 | 0.702 | 0.029 |
| `hook.Run` with 40 hooks | 1.49 | 1.84 | 1.81 | 0.044 |

The version before did not recognize the `hook.lua` of the `x86-64` branch, the one used here, and ran it unchanged.

### Common calls

Script: [bench_lua.lua](scripts/bench_lua.lua).

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| `util.TraceLine 800 units` | 5.54 | 4.76 | 1.19 | 1.23 |
| `util.TraceHull 800 units (player hull)` | 5.07 | 4.45 | 1.35 | 1.34 |
| `util.PointContents` | 0.244 | 0.172 | 0.006 | 0.006 |
| `ents.FindInSphere r=512` | 4.99 | 4.28 | 2.02 | 1.82 |
| `ents.FindByClass` | 5.23 | 4.24 | 0.804 | 0.798 |
| `ents.GetAll` | 13.9 | 11.5 | 2.68 | 2.90 |
| `player.GetAll` | 1.17 | 0.865 | 0.002 | 0.002 |
| `hook.Run with 3 hooks` | 0.165 | 0.181 | 0.008 | 0.001 |
| `Entity:GetPos` | 0.127 | 0.116 | 0.001 | 0.001 |
| `Entity:SetPos` | 3.34 | 2.44 | 0.373 | 0.355 |
| `Entity:GetNWInt` | 0.167 | 0.148 | 0.000 | 0.000 |
| `Entity:SetNWInt` | 0.293 | 0.367 | 0.102 | 0.102 |
| `Entity:GetPhysicsObject` | 0.135 | 0.114 | 0.019 | 0.019 |
| `PhysObj:GetVelocity` | 0.261 | 0.247 | 0.044 | 0.042 |
| `Entity:LocalToWorld` | 0.253 | 0.234 | 0.002 | 0.002 |
| `Entity:GetTable` | 0.087 | 0.069 | 0.000 | 0.000 |
| `IsValid` | 0.083 | 0.048 | 0.000 | 0.000 |
| `Vector math (add, mul, length)` | 0.449 | 0.491 | 0.001 | 0.003 |
| `Angle:Forward` | 0.272 | 0.328 | 0.023 | 0.023 |
| `string.format` | 0.533 | 0.001 | 0.000 | 0.000 |
| `string.Explode` | 0.834 | 0.379 | 0.001 | 0.001 |
| `util.TableToJSON (small)` | 5.50 | 2.62 | 2.88 | 2.86 |
| `util.JSONToTable (small)` | 6.72 | 3.06 | 3.35 | 3.08 |
| `util.CRC` | 0.161 | 0.136 | 0.009 | 0.008 |
| `net.Start/WriteUInt/Broadcast` | 0.145 | 0.132 | 0.056 | 0.058 |
| `timer.Simple create` | 0.576 | 0.351 | 0.314 | 0.245 |
| `sql.Query SELECT 1` | 1.69 | 1.67 | 0.555 | 0.533 |
| `CurTime` | 0.025 | 0.019 | 0.000 | 0.000 |

### Entities and explosions

Scripts: [bench_entities.lua](scripts/bench_entities.lua) and [bench_blast.lua](scripts/bench_blast.lua), second pass. An explosion is the time for all the props together.

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| `ents.Create`, `prop_dynamic` | 18.8 | 17.9 | 18.7 | 9.81 |
| `Entity:Spawn`, `prop_dynamic` | 95.8 | 74.5 | 102 | 15.4 |
| `Entity:Remove`, `prop_dynamic` | 4.83 | 6.14 | 0.680 | 0.710 |
| `ents.Create`, `SetModel` and `SetPos`, `prop_physics` | 29.4 | 25.5 | 22.6 | 15.2 |
| `Entity:Spawn`, `prop_physics` | 54.5 | 42.9 | 15.2 | 14.2 |
| `Entity:TakeDamageInfo`, `prop_physics` | 1.54 | 1.87 | 3.89 | 3.55 |
| `util.BlastDamage`, 300 props side by side | 1991 | 1784 | 6260 | 3543 |
| `util.BlastDamage`, 600 props inside each other | 4075 | 3567 | 20269 | 11001 |

### Traces between moves

Script: [bench_trace_move.lua](scripts/bench_trace_move.lua), median of three runs, 28 December 2026. Version 1.3.3 moves an entity inside the trace grid instead of building the whole grid again. Stock was not measured.

| | Rusty 1.3.2 | Rusty 1.3.3 |
|---|---:|---:|
| `SetPos` then `TraceLine`, 100 props | 22.6 | 1.83 |
| `SetPos` then `TraceLine`, 1000 props | 60.0 | 2.58 |
| `SetPos` then `TraceLine`, 3000 props | 159 | 2.62 |
| Create, `TraceLine` and `Remove`, 100 props | 117 | 87.9 |
| Create, `TraceLine` and `Remove`, 1000 props | 175 | 82.0 |
| Create, `TraceLine` and `Remove`, 3000 props | 301 | 84.4 |
| `TraceLine`, nothing moves, 1000 props | 1.04 | 1.03 |
| `TraceHull`, nothing moves, 1000 props | 1.21 | 1.16 |

When nothing moves, a trace costs about 0.06 us more in 1.3.3 than in 1.3.2: five pairs of longer runs on one core, both versions built the same way, gave 1.08 and 1.14 us for the best `TraceLine`.

### Explosions in 1.3.4

Script: [bench_entities.lua](scripts/bench_entities.lua), median of five runs of each version in turn on one core, 28 December 2026. A trace now tests the entities on its way from the nearest to the farthest, and stops at the first hit. Other servers were running on the other cores and stock was not measured, so compare these two columns with each other, not with the tables above.

| | Rusty 1.3.3 | Rusty 1.3.4 |
|---|---:|---:|
| `util.BlastDamage`, 300 props side by side | 5370 | 3570 |
| `util.BlastDamage`, 600 props inside each other | 11974 | 8058 |

## Stress tests

Each test starts a new server, applies one fault for about 6 seconds, then checks that the server still runs at full speed and that 4 new players can join. Cells give the tick rate during the fault and the longest time without a tick. One run each, so read them as an order of magnitude.

- **crashed**: the process ended, or was killed when it reached the memory limit.
- **restarted**: it ended, and the server came back by itself. Stock needs `srcds_run` for that.
- **hung**: the process is there but does not answer any more.

### Network

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| Random packets | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 17 ms | 66 tps, 16 ms |
| Packets with valid headers and random contents | 64 tps, 722 ms | 66 tps, 550 ms | 66 tps, 17 ms | 66 tps, 16 ms |
| Endless first parts of split packets | 66 tps, 23 ms | 66 tps, 20 ms | 66 tps, 17 ms | 66 tps, 17 ms |
| Compressed packets that claim 2 GB | 66 tps, 16 ms | 66 tps, 18 ms | 66 tps, 17 ms | 66 tps, 16 ms |
| Server queries | 66 tps, 359 ms | 66 tps, 263 ms | 66 tps, 18 ms | 66 tps, 15 ms |
| Connection requests from 500 addresses | 3 tps, 5952 ms | 4 tps, 5891 ms | 66 tps, 19 ms | 66 tps, 21 ms |
| Broken RCON connections | 66 tps, 17 ms | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 16 ms |
| 30 players, packets lost and repeated | 60 tps, 164 ms | 61 tps, 166 ms | 66 tps, 93 ms | 65 tps, 157 ms |
| 30 players, damaged packets | 62 tps, 173 ms | 62 tps, 165 ms | 66 tps, 84 ms | 66 tps, 89 ms |
| 30 players, random messages | 62 tps, 198 ms | 63 tps, 172 ms | 66 tps, 93 ms | 66 tps, 96 ms |
| 30 players, console command spam | 62 tps, 195 ms | 62 tps, 303 ms | 66 tps, 115 ms | 66 tps, 86 ms |
| 30 players, bursts of movement commands | 62 tps, 162 ms | 62 tps, 165 ms | 66 tps, 86 ms | 66 tps, 107 ms |
| 30 players, invalid numbers in movement | 62 tps, 178 ms | 62 tps, 183 ms | 66 tps, 72 ms | 66 tps, 97 ms |
| 40 players who join and leave, five times | 60 tps, 386 ms | 60 tps, 307 ms | 64 tps, 188 ms | 65 tps, 130 ms |

CPU used during the floods:

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| Random packets | 2% | 3% | 53% | 24% |
| Packets with valid headers and random contents | 20% | 16% | 77% | 35% |
| Endless first parts of split packets | 3% | 4% | 66% | 35% |
| Compressed packets that claim 2 GB | 2% | 3% | 59% | 29% |
| Server queries | 10% | 9% | 63% | 27% |
| Connection requests from 500 addresses | 119% | 115% | 155% | 121% |

The stock server looks cheaper in some of these floods because it leaves most of the packets unread, and the system then drops them. In a flood of about 240,000 queries per second, the stock 64-bit server lost 91% of the packets sent to it, and a normal client that asked at the same time got 90 answers in 6 seconds. Rusty lost none, and the same client got 179. Lost packets are lost for the players too.

### Lua

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 200 hooks that fail on each tick | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 15 ms | 66 tps, 16 ms |
| A hook that never returns | **hung** | **hung** | 1 tps, 11203 ms | 30 tps, 11107 ms |
| Endless recursion | 66 tps, 17 ms | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 15 ms |
| Lua that fills the memory | **crashed** | **crashed** | **restarted** | **restarted** |
| Tables that contain themselves, to JSON | 66 tps, 16 ms | 66 tps, 17 ms | 66 tps, 15 ms | 66 tps, 17 ms |
| Entities with invalid positions and models | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 18 ms | 66 tps, 16 ms |
| Physics with invalid numbers | 66 tps, 27 ms | 66 tps, 24 ms | 66 tps, 17 ms | 66 tps, 18 ms |
| Entities removed inside `EntityRemoved` | 66 tps, 21 ms | 66 tps, 19 ms | 66 tps, 22 ms | 66 tps, 19 ms |
| 9000 entities at once | 59 tps, 1077 ms | 61 tps, 891 ms | 52 tps, 1161 ms | 62 tps, 286 ms |
| 5000 network strings | 66 tps, 22 ms | 66 tps, 19 ms | 66 tps, 15 ms | 66 tps, 16 ms |
| 9000 models precached | 65 tps, 590 ms | 66 tps, 355 ms | 62 tps, 240 ms | 62 tps, 223 ms |
| 1.2 MB of net messages per tick, to all | 65 tps, 66 ms | 65 tps, 73 ms | **restarted** | 66 tps, 84 ms |

### Load

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 1000 props falling | 10 tps, 1052 ms | 10 tps, 594 ms | 66 tps, 69 ms | 66 tps, 47 ms |
| 100 explosions per second among 300 props | 66 tps, 49 ms | 66 tps, 51 ms | 66 tps, 72 ms | 66 tps, 56 ms |
| 20,000 timers | 66 tps, 46 ms | 66 tps, 35 ms | 66 tps, 29 ms | 66 tps, 22 ms |
| 3000 HTTP requests that fail | 66 tps, 24 ms | 66 tps, 21 ms | 66 tps, 65 ms | 66 tps, 64 ms |
| 5000 SQL inserts | 66 tps, 26 ms | 66 tps, 24 ms | 66 tps, 18 ms | 66 tps, 16 ms |
| 20 players, processor taken by other programs | 66 tps, 49 ms | 66 tps, 39 ms | 66 tps, 31 ms | 66 tps, 49 ms |

### System and maps

| | Stock 32-bit | Stock 64-bit | Before (1.2.4) | Rusty 1.3.2 |
|---|---:|---:|---:|---:|
| 600 open RCON connections | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 15 ms | 66 tps, 16 ms |
| Read-only `data` folder | 66 tps, 17 ms | 66 tps, 16 ms | 66 tps, 20 ms | 66 tps, 18 ms |
| No file descriptor left | 66 tps, 16 ms | 66 tps, 17 ms | 66 tps, 15 ms | 66 tps, 16 ms |
| Process killed | **crashed** | **crashed** | **restarted** | **restarted** |
| Process frozen for 5 s | 18 tps, 5006 ms | 18 tps, 5005 ms | 13 tps, 5005 ms | 13 tps, 5005 ms |
| Missing map | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 16 ms | 66 tps, 15 ms |
| Cut map | **crashed** | **crashed** | 66 tps, 15 ms | 66 tps, 16 ms |
| Damaged map | **crashed** | **crashed** | 66 tps, 15 ms | 66 tps, 18 ms |
| Empty map | 66 tps, 15 ms | 66 tps, 17 ms | 66 tps, 15 ms | 66 tps, 15 ms |
| Six map changes with 20 players | 54 tps, 114 ms | 54 tps, 119 ms | 66 tps, 120 ms | 66 tps, 96 ms |

### Hostile player and faults, 1.3.3

One player is in the game and sends as much as it can, with 4 normal players connected. Stock was not measured here. "Before" is 1.3.2 with a part of the work of 1.3.3.

| | Before | Rusty 1.3.3 |
|---|---:|---:|
| Asks for the same files again and again | 25 tps, 878 ms | 67 tps, 22 ms |
| Announces transfers of 256 MB | **hung** | 67 tps, 28 ms |
| 60,000 net messages per packet | **hung** | 67 tps, 25 ms |
| 60,000 unknown commands per packet | **hung** | 67 tps, 22 ms |
| 60,000 empty voice messages per packet | **hung** for 21 s | 67 tps, 24 ms |
| Connection requests from one address | 5 tps, 870 ms | 67 tps, 21 ms |

Other checks on 1.3.3:

- 64 faults in Lua, one after the other in the same server: errors in all kinds of hooks, endless recursion, endless loops, engine limits, removed objects. The server survived all of them. With `lua_loop_timeout = 2`, the longest stop was 5.3 seconds.
- The process ended by a signal (6, 4, 7, 8, 11) or by a module that calls `exit`: it came back by itself each time. A server that had run for more than 30 seconds was without a tick for 2.0 seconds.
- 25 starts with damaged files (`sv.db`, `lemni.ini`, `server.cfg`, map, navigation mesh, addons, models, binary module) or without disk space, file descriptors or memory: the server started and ran each time.
- Four hostile players at once, 4 to 8 seconds for each kind of message (random messages, net messages, real console commands of the server, file requests, names, chat, voice): 67 ticks per second each time, no packet lost, longest tick 47 ms.
- 24 clients that stop reading while they join, during a script that sends 1.3 MB per second to everybody: 67 ticks per second, longest tick 124 ms. The memory went up to 657 MB, the clients were dropped, and it came back to 176 MB.
- 1.6 million calls to 2097 native Lua functions with absurd arguments: no crash and no freeze.

## Where stock is still better

- **Explosions.** One `util.BlastDamage` among hundreds of props takes about twice as long as on stock, and three times when the props are inside each other. It was 3.5 and 5.7 times in 1.2.4. Version 1.3.4 takes [a third less time](#explosions-in-134) than 1.3.3; stock was not measured again.
- **Players who join.** While 4 players join at once, the longest tick was 48 and 57 ms for the first ones after a start (two runs), against 35 ms on stock 64-bit, and 28 to 58 ms for the next ones, against 36 to 37 ms. The other ticks of that moment are more regular on Rusty: 99% are under 16 to 18 ms, against 19 to 20 ms.
- **Many HTTP requests that fail at once.** 3000 of them in one tick give a tick of 64 ms, against 21 to 24 ms.
- **CPU during a flood**, as explained above: Rusty reads all the packets, stock does not.
- **An idle server** costs the same as stock 32-bit. The gain comes with players and props.
