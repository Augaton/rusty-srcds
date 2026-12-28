# Rusty SRCDS benchmarks

Measured results against the stock Garry's Mod dedicated server, on the same machine, same map (gm_construct), same addons and same tick rate (66). There are two sets:

- **Linux, Rusty SRCDS 1.3.2**, on 27 December 2026, against both branches of the stock server, with 42 stress tests: [linux.md](linux.md). It also holds some measures of 1.3.3 and 1.3.4: traces, hostile players, and [NPCs that fight](linux.md#npcs-that-fight-134) with VJ Base, ZBase and DrGBase.
- **Windows, Lemni SRCDS 1.2.0**, the version Rusty SRCDS is based on: all the other pages. They were not measured again since.

The machine, the system and the version differ, so do not compare a number of one set with a number of the other. CPU is the share of one core used by the server process (100% = one full core).

## Summary: Linux, Rusty SRCDS 1.3.2

AMD Ryzen 5 3600X, 32 GB RAM, Debian 13, 4 threads for each server.

| Test | Stock 32-bit | Stock 64-bit | Rusty 1.3.2 |
|---|---:|---:|---:|
| 100 players, 2000 frozen props | 105.0% to 105.2% | 108.0% to 108.2% | 48.2% to 50.5% |
| 100 players, 150 props | 104.7% to 105.0% | 107.0% to 107.5% | 44.7% |
| 300 props falling | 98.5% to 99.7% | 98.4% to 98.7% | 29.7% to 30.0% |
| 3000 frozen props, one player | 11.0% to 11.2% | 14.1% to 14.7% | 4.4% to 4.6% |
| 24 bots | 9.1% to 9.2% | 8.9% to 9.2% | 8.6% to 9.1% |
| 40 NPCs | 3.2% to 3.4% | 4.4% to 4.9% | 2.5% to 3.2% |
| Idle with one bot | 1.5% to 1.7% | 2.9% to 3.0% | 1.5% to 1.6% |
| Ticks per second, 300 props falling | 11.3 to 18.9 | 9.0 to 9.5 | 66.0 |
| RAM, 100 players, 150 props | 316 MB to 326 MB | 343 MB to 344 MB | 242 MB |
| RAM, idle with one bot | 189 MB to 191 MB | 211 MB | 164 MB |
| `util.TraceLine` | 5.54 us | 4.76 us | 1.23 us |
| `ents.FindByClass` | 5.23 us | 4.24 us | 0.80 us |
| `timer.Simple` | 0.58 us | 0.35 us | 0.25 us |

Stock is still better at some things, such as explosions among hundreds of props: see [the list](linux.md#where-stock-is-still-better).

## Summary: Windows, Lemni SRCDS 1.2.0

Intel Core i5-12400F, 32 GB RAM, Windows 10. Lemni was tested with its release build.

| Test | Stock | Lemni 1.2.0 |
|---|---:|---:|
| 100 real clients, 150 props | 106.2% of a core | 31.2% of a core |
| DarkRP with addons, 100 clients | 103.9% to 105.3% | 28.4% to 29.8% |
| 40 NPCs | 10.2% to 11.2% | 2.2% to 2.6% |
| 300 props falling | 97.3% | 25.2% |
| 300 props settled | 99.9% | 21.0% |
| 3000 frozen props, one player | 15.9% to 17.3% | 6.6% to 6.9% |
| 24 bots | 10.7% to 10.8% | 2.6% to 2.9% |
| Idle with one bot | 12.4% | 2.4% |
| 14 parked LVS vehicles | 11.2% to 12.0% | 5.7% to 6.3% |
| RAM, idle | 188 MB | 160 MB |
| RAM, 100 clients (average) | 311 MB | 292 MB |
| RAM, DarkRP with addons, 100 clients | 331 MB to 333 MB | 271 MB to 313 MB |
| RAM, 40 NPCs | 208 MB | 190 MB to 199 MB |
| `util.TraceLine` | 3.92 us | 0.89 us |
| `ents.FindByClass` | 18.98 us | 2.59 us |
| `timer.Simple` | 0.46 us | 0.27 us |

## Details

- [Linux](linux.md): Rusty SRCDS 1.3.2, everything in one page

Windows, Lemni SRCDS 1.2.0:

- [CPU usage](cpu.md): 100 clients, bots, idle
- [Physics](physics.md): prop piles
- [Vehicles](vehicles.md): parked LVS vehicles and traces
- [DarkRP with addons](darkrp.md): the real case, 100 clients
- [NPCs](npc.md): 40 NPCs
- [Networking](networking.md): 100 clients, bandwidth, joining
- [Lua API timings](lua.md): 28 common calls, stock against Lemni
- [Memory and boot](memory_boot.md)

The Lua test scripts are in [scripts](scripts). Numbers move a few percent from run to run on any server; where it matters, every run is listed.
