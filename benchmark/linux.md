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

Version 1.3.14 takes about 9% less than 1.3.13 with 80 players and 150 props: 36.1 to 43.9% against 42.0 to 50.2%, on 1 January 2027. Both ran at the same moment, each on one thread, in four runs with the threads swapped. Stock 64-bit, measured alone on the same day with 100 players on 2 threads, was at 103.8% and its ticks came late.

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

### An idle server, 1.3.14

31 December 2026, each server on one thread, both at the same time. Two runs. Stock 32-bit was not measured.

| CPU | Stock 64-bit | Rusty 1.3.14 |
|---|---:|---:|
| Nobody | 1.8 to 2.0% | 0.5 to 0.6% |
| One bot | 2.4 to 2.7% | 0.8% |
| 300 props at rest | 3.4 to 3.7% | 2.5% |

<a id="npcs-that-fight-134"></a>
## NPCs that fight, 1.3.7

Script: [bench_npc_fight.lua](scripts/bench_npc_fight.lua), 29 December 2026. Two camps fight in front of 8 players, and nobody dies. Each server had 2 threads (1 core), both on the same computer. Each number is the average of two runs of 10 seconds. Other programs ran on that computer, so differences of a few percent mean nothing. Stock 32-bit was not measured. The two lines of DrGBase come from version 1.3.4, on 28 December: each number is the middle one of three runs.

- **VJ Base** ([workshop](https://steamcommunity.com/sharedfiles/filedetails/?id=131759821)), **ZBase** ([workshop](https://steamcommunity.com/sharedfiles/filedetails/?id=3146473253)) and **DrGBase** ([workshop](https://steamcommunity.com/sharedfiles/filedetails/?id=1560118657)) are the versions of December 2026 from their GitHub repositories.
- VJ Base and ZBase humans carry weapons and look for cover, creatures only bite. The AI of VJ Base is written in Lua. ZBase adds Lua code to the NPCs of the engine. DrGBase uses NextBots, with its own zombies, antlions and headcrabs.

| | Stock 64-bit CPU | Rusty CPU | Stock 64-bit, 99% of ticks under | Rusty, 99% of ticks under | Stock 64-bit, longest tick | Rusty, longest tick |
|---|---:|---:|---:|---:|---:|---:|
| 40 HL2 soldiers and citizens | 48% | 29% | 15.1 ms | 16.0 ms | 16 ms | 17 ms |
| 120 HL2 soldiers and citizens | 117% | 49% | 26.6 ms | 15.5 ms | 34 ms | 17 ms |
| 40 HL2 zombies and citizens | 43% | 28% | 15.1 ms | 16.0 ms | 17 ms | 19 ms |
| 120 HL2 zombies and citizens | 118% | 55% | 24.1 ms | 15.6 ms | 28 ms | 19 ms |
| 40 VJ Base humans | 69% | 45% | 20.8 ms | 17.6 ms | 34 ms | 35 ms |
| 120 VJ Base humans | 107% | 99% | 64.0 ms | 24.5 ms | 70 ms | 29 ms |
| 40 VJ Base creatures | 38% | 20% | 15.2 ms | 15.9 ms | 18 ms | 17 ms |
| 120 VJ Base creatures | 97% | 41% | 29.5 ms | 15.4 ms | 35 ms | 16 ms |
| 40 ZBase humans | 69% | 42% | 18.4 ms | 22.4 ms | 20 ms | 28 ms |
| 120 ZBase humans | 108% | 81% | 58.6 ms | 28.2 ms | 69 ms | 37 ms |
| 40 ZBase creatures | 36% | 24% | 16.4 ms | 19.0 ms | 17 ms | 23 ms |
| 120 ZBase creatures | 93% | 41% | 16.9 ms | 17.9 ms | 19 ms | 21 ms |
| 40 DrGBase NextBots, 1.3.4 | 34% | 21% | 35.2 ms | 16.1 ms | 43 ms | 17 ms |
| 120 DrGBase NextBots, 1.3.4 | 89% | 46% | 152.9 ms | 15.6 ms | 220 ms | 18 ms |

The two servers do not do exactly the same work. This is what the NPCs did on Rusty compared with stock:

| | 40 NPCs | 120 NPCs |
|---|---:|---:|
| HL2 soldiers and citizens, shots | -8% | +3% |
| HL2 zombies and citizens, shots | -23% | +5% |
| VJ Base humans, shots | -1% | -4% |
| VJ Base creatures, blows | +57% | +60% |
| ZBase humans, shots | -10% | +20% |
| ZBase creatures, blows | +3% | -8% |
| DrGBase NextBots, blows, 1.3.4 | -15% | -15% |

Two runs of the same fight differ by up to 50%, so only the large and repeated differences mean something: the VJ Base creatures struck more often than on stock in both runs.

NPCs cost more CPU than on Rusty 1.3.4, where the same lines gave 18%, 35%, 33%, 71%, 19%, 39%, 25%, 52%, 15% and 23% (without the zombies and DrGBase). They did less there: they fired and struck less often, and chose their enemies, reloaded and took cover in a simpler way than on stock.

Version 1.3.8 takes less, thanks to its Lua compiler. In a simpler fight of 120 NPCs in front of one player, on one core, 1.3.7 and 1.3.8 in turn, the VJ Base humans take 65% to 75% instead of 93% (three runs and two), and the soldiers and citizens 19% to 22% instead of 24% to 25% (two runs of each). Stock was not measured again.

DrGBase updates the AI of all its NextBots in the same tick, once per second, on the stock server: these are its long ticks. Rusty spreads this work over the second.

**Correction.** This section gave 16% and 28% for the VJ Base humans on Rusty 1.3.3. These numbers were wrong: on that version they stood still instead of fighting, so they cost almost nothing. Version 1.3.4 makes them fight.

### Soldiers and citizens, 1.3.14

20 soldiers against 20 citizens, who never die, in front of one bot, 1 January 2027. Each server on one thread, all at the same time, then again on other threads. Lowest and highest of the runs: two for stock and 1.3.13, four for 1.3.14.

| CPU | Stock 64-bit | Rusty 1.3.13 | Rusty 1.3.14 |
|---|---:|---:|---:|
| 5 to 35 s after the start | 13.3 to 15.2% | 24.2 to 27.0% | 14.3 to 16.8% |
| 60 to 90 s after the start | 11.1 to 11.8% | 13.7 to 14.1% | 10.0 to 12.0% |

### Ticks when a fight begins, 1.3.14

The fight of 40 NPCs of the script above, 1 January 2027, each server on one core. The first seconds of a fight are the worst on Rusty: its Lua compiler meets hundreds of functions at once. Since 1.3.14 a tick starts at most 1 ms of this work. Lowest and highest of all runs (1 to 4).

| | Stock 64-bit | Rusty 1.3.13 | Rusty 1.3.14 |
|---|---:|---:|---:|
| VJ Base humans, first 10 s, 99% of ticks under | 15.4 to 16.4 ms | 22.3 ms | 16.4 to 17.0 ms |
| VJ Base humans, first 10 s, longest tick | 16.8 to 25.9 ms | 39.8 ms | 17.9 to 21.8 ms |
| VJ Base humans, 20 s later, 99% of ticks under | 15.4 to 15.7 ms | 16.3 ms | 15.4 ms |
| ZBase humans, first 10 s, 99% of ticks under | 16.4 to 16.7 ms | 29.9 ms | 17.4 to 17.9 ms |
| ZBase humans, first 10 s, longest tick | 17.1 to 17.6 ms | 58.4 ms | 18.3 to 33.6 ms |
| ZBase humans, 20 s later, 99% of ticks under | 16.4 ms | 18.2 ms | 17.2 to 17.3 ms |

On that day other programs ran on the same computer, and they made the gap of ZBase with stock: see the next table.

### Ticks in a fight, 1.3.15

The same fight of 40 NPCs, 1 January 2027, from 5 to 35 seconds after it begins, 1997 ticks. The servers run in turn on the same core, on a quiet moment of the same computer. Rusty 1.3.14 and 1.3.15 are built the same way for this test, without the profile that releases use. Lowest and highest of 4 or 5 runs for ZBase, 3 for VJ Base. A tick is late when it comes after 16.2 ms instead of 15.

| | Stock 64-bit | Rusty 1.3.14 | Rusty 1.3.15 |
|---|---:|---:|---:|
| ZBase humans, 99% of ticks under | 15.3 to 15.4 ms | 15.1 ms | 15.0 ms |
| ZBase humans, late ticks | 2 to 8 | 2 to 4 | 1 to 3 |
| ZBase humans, ticks with more than 12 ms of work | not measured | 4 to 5 | 0 to 1 |
| ZBase humans, CPU | 26 to 29% | 21 to 23% | 20 to 23% |
| ZBase humans, memory | 260 to 264 MB | 223 to 239 MB | 211 to 229 MB |
| VJ Base humans, 99% of ticks under | 15.4 ms | 15.2 to 15.6 ms | 15.2 to 15.6 ms |
| VJ Base humans, late ticks | 5 to 9 | 3 | 1 to 4 |
| VJ Base humans, CPU | 24 to 25% | 24 to 25% | 24 to 28% |
| VJ Base humans, memory | 272 to 284 MB | 249 to 258 MB | 238 to 242 MB |

- The ticks with more than 12 ms of work leave out the first second, when the compiled Lua code is thrown away once to be made again from what really runs. They were counted in other runs: 3 of 1.3.14, without a fourth that another program disturbed, and 9 of 1.3.15, where one fight had one and the others none.
- The late ticks that remain on 1.3.15 are mostly those where Linux wakes the server up to 5 ms after the time it asked for.

### Ticks next to a busy program, 1.3.14

Another program works for 4 ms then sleeps for 9 ms, on the same thread as the server, 1 January 2027, Linux 6.12. 99% of the ticks are under:

| | Stock 64-bit | Rusty 1.3.13 | Rusty 1.3.14 |
|---|---:|---:|---:|
| 10 bots | 19.0 ms | 18.9 to 19.0 ms | 17.0 ms |
| 40 NPCs that fight | 18.6 ms | 18.8 to 18.9 ms | 16.9 ms |
| 150 props falling | 18.8 ms | 18.8 to 18.9 ms | 16.9 ms |
| 300 scripted entities | 18.4 ms | 18.7 to 19.0 ms | 16.7 ms |

Rusty sleeps until its next tick, and Linux let the other program end its turn first. Since 1.3.14 it asks for short turns on the processor, which Linux 6.12 and later take into account.

## NPC base, 1.3.4

Script: [bench_npc_fight.lua](scripts/bench_npc_fight.lua), 28 December 2026. The same zombie, with a melee attack and sounds, on [`rusty_npc`](../docs/addons.md#npc-base) and on `npc_vj_creature_base`. Nobody dies. The 8 players are bots made with `player.CreateNextBot`, so the cost of the network is not included. Both servers are Rusty SRCDS and ran at the same time, each on 1 thread. Average of two runs of 10 seconds, with the threads swapped.

| | VJ Base CPU | `rusty_npc` CPU | VJ Base, blows | `rusty_npc`, blows |
|---|---:|---:|---:|---:|
| 1 creature | 4% | 3% | 6 | 6 |
| 40 creatures | 14% | 6% | 99 | 200 |
| 120 creatures | 32% | 9% | 183 | 643 |

The work is not the same: the VJ Base creatures only strike the players, on the stock server too, while those of `rusty_npc` also fight each other. So the cheaper base is the one that strikes more often.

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

### Explosions in 1.3.8

Script: [bench_blast_still.lua](scripts/bench_blast_still.lua), lowest of 11 runs of each version of Rusty and of 6 of stock 64-bit, in turn on the same cores, 30 December 2026. Other servers of the computer disturbed some runs. The props cannot move, so every server hurts the same ones each time: 206, then 88 (89 on stock). Lines and hulls now find where they enter a convex prop from the planes of its faces, instead of getting closer step by step.

| | Stock 64-bit | Rusty 1.3.7 | Rusty 1.3.8 |
|---|---:|---:|---:|
| `util.BlastDamage`, 300 props side by side | 2502 | 3227 | 2781 |
| `util.BlastDamage`, 400 props inside each other | 3673 | 6509 | 5220 |

### Explosions in 1.3.14

Same script, lowest of 6 runs of each server, both at the same time on the same cores, 1 January 2027. The computer was busier than for the table above: compare the two columns, not the two tables. The median of the 6 runs gives a tie side by side (2861 against 2897) and 10% less than stock inside each other.

| | Stock 64-bit | Rusty 1.3.14 |
|---|---:|---:|
| `util.BlastDamage`, 300 props side by side | 2801 | 2599 |
| `util.BlastDamage`, 400 props inside each other | 3861 | 3423 |

The tables above use 600 props inside each other. Stock forgets the entities past the 512th around an explosion, so it does less work there than Rusty, which hurts them all.

### Searches for entities, 1.3.14

1000 props that do not move, except one of them, which moves just before each search. Microseconds per search, lowest of 15, 1 January 2027, all at the same time on different threads. Rusty 1.3.13 went through all the entities again after each move.

| | Stock 64-bit | Rusty 1.3.13 | Rusty 1.3.14 |
|---|---:|---:|---:|
| `ents.FindInSphere`, 70 found | 25 | 88 | 11 |
| `ents.FindInBox`, 130 found | 7 | 88 | 8 |
| `ents.FindInCone`, 17 found | 7 | 91 | 8 |
| `ents.FindInPVS`, 1118 found | 135 | 987 | 47 |

### Searches after an arrival, 1.3.15

Script: [bench_find.lua](scripts/bench_find.lua), 1 January 2027, on one core: 400 props at rest, 60 of which carry another one, among 880 entities. Microseconds, lowest of 15. Rusty 1.3.14 went through all the entities again when one came or went, and through all those attached to another one after any move.

| | Stock 64-bit | Rusty 1.3.14 | Rusty 1.3.15 |
|---|---:|---:|---:|
| `ents.FindInBox`, 9 found, nothing moves | 0.7 | 1.3 | 1.1 |
| after the move of a prop, which is included | 4.6 | 20 | 3.0 |
| after an entity has come and gone, which is included | 12 | 165 | 15 |
| `ents.FindInSphere`, 37 found, nothing moves | 26 | 2.4 | 2.7 |
| after the move of a prop | 31 | 22 | 4.4 |
| after an entity has come and gone | 53 | 222 | 16 |
| `ents.FindAlongRay`, 2 found, nothing moves | 0.5 | 3.1 | 2.1 |
| after the move of a prop | 4.7 | 23 | 3.9 |
| after an entity has come and gone | 26 | 323 | 16 |

### Writes to the SQL database, 1.3.14

Script: [bench_sql.lua](scripts/bench_sql.lua), 1 January 2027, two runs of each server in turn on one core, on a disk that other programs use. Each write replaces a row, as `Player:SetPData` does. Rusty 1.3.13 waited for the disk at each write. Rusty 1.3.14 waits once, at the end of the tick, when the players have their update.

| | Stock 64-bit | Rusty 1.3.13 | Rusty 1.3.14 |
|---|---:|---:|---:|
| 100 writes in one tick, time in the script | 19 to 20 ms | 109 to 117 ms | 1.5 ms |
| Time until the next tick (15 ms is on time) | 19 to 20 ms | 109 to 117 ms | 15 ms |
| The same, worst of 20 | 25 to 28 ms | 160 to 205 ms | 15 to 17 ms |
| 400 writes in every tick, each, all included | 174 to 181 us | 1159 to 1253 us | 43 to 47 us |

The server was also killed 5 times while it moved money between 50 rows 20 times per tick, with one start of the stock server on the same folder in between: the sum never changed, and the database was intact each time.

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
- 25 starts with damaged files (`sv.db`, `rusty.ini`, `server.cfg`, map, navigation mesh, addons, models, binary module) or without disk space, file descriptors or memory: the server started and ran each time.
- Four hostile players at once, 4 to 8 seconds for each kind of message (random messages, net messages, real console commands of the server, file requests, names, chat, voice): 67 ticks per second each time, no packet lost, longest tick 47 ms.
- **Correction.** The net messages of that test were all empty, because of a mistake in the test client. Done again on 1.3.4 with random contents: 4 hostile players sent 2.6 million net messages in 40 seconds, under 400 names, to the 27 receivers of the sandbox gamemode, VJ Base, ZBase and DrGBase. The server kept 66 to 67 ticks per second, with a longest tick of 48 ms, and did not crash.
- 24 clients that stop reading while they join, during a script that sends 1.3 MB per second to everybody: 67 ticks per second, longest tick 124 ms. The memory went up to 657 MB, the clients were dropped, and it came back to 176 MB.
- 1.6 million calls to 2097 native Lua functions with absurd arguments: no crash and no freeze.

## Where stock is still better

- **Writing to the disk.** `file.Write` takes 111 us against 80, because it replaces the whole file safely. A tick that writes a single row to the SQL database (`Player:SetPData`, `sql.Query`) waits about 1.1 ms for the disk once the players have their update, to survive a power cut. Stock takes about 0.2 ms and does not wait. From about 10 writes in a tick, Rusty is faster ([measures](#writes-to-the-sql-database-1314)).
- **Players who join.** While 4 players join at once, the longest tick was 48 and 57 ms for the first ones after a start (two runs), against 35 ms on stock 64-bit, and 28 to 58 ms for the next ones, against 36 to 37 ms. The other ticks of that moment are more regular on Rusty: 99% are under 16 to 18 ms, against 19 to 20 ms. Since 1.3.15, only one player enters per tick. On one core, with 12 players at once, the longest time between two ticks is 17 to 21 ms in seven waves out of nine, and 35 and 38 ms in the two others; it was 35 to 70 ms. With 4 players, it is 20 to 39 ms in four waves, and it was 26 to 45 ms. Stock was not measured again.
- **Many HTTP requests that fail at once.** 3000 of them in one tick give a tick of 64 ms, against 21 to 24 ms. Measured again before 1.3.15, on one processor: 33 to 48 ms, against 22 to 25 ms.
- **CPU during a flood**, as explained above: Rusty reads all the packets, stock does not.
