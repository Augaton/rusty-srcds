# Voice chat

[Rusty SRCDS](../README.md) | [Français](fr/voice.md) | [Русский](ru/voice.md)

## Acoustic voice chat

With `acoustics = true` (in `[gameplay]`, or `rusty_acoustics 1`), voice chat follows the map. For each talker and each listener in range, Rusty SRCDS traces several paths between their heads in Rust, five times per second:

- walls lower and muffle the voice according to their real thickness,
- closed doors and other brush entities muffle less than walls, windows and glass very little,
- terrain and large props between the players count too,
- being inside a building while the other player is outside adds the building envelope,
- a voice also goes around: through an open door, past a corner or over a wall. It loses more when it turns sharply or has farther to go, and the listener hears it by the way where it loses the least.

The result is applied to the voice audio itself on the server: Rusty SRCDS decodes each talker's voice once, filters it (less treble, lower volume) at one of five levels for the listeners who need it, re-encodes it and sends each listener their version. Clients need nothing and no Lua runs. Players behind very thick walls are not sent the voice at all, which also saves bandwidth. The work runs on its own thread at 16 and 8 kHz with a fast encoder setting, about 0.2 to 0.3 % of one core per player who is talking, for each level in use. `rusty_acoustics_test` prints the current values between all players.

Addons can read the result with `ply:GetAcousticVolume(talker)` and `ply:IsIndoors()`, override it with `rusty.SetVoiceLevel` and process the voice audio from a binary module, see [Extending Rusty SRCDS](addons.md).

## Voice distance and voice changes

With `voice_distance = true` (in `[gameplay]`, or `rusty_voice_distance 1`), a voice is at its full volume close to the player, then gets quieter down to the end of its range. Players out of reach are not sent the voice at all, which saves bandwidth, and nothing is worked out for them.

Each player chooses how far their voice goes with the console command `rusty_voice whisper`, `rusty_voice talk` or `rusty_voice shout`. Without argument it goes from one to the next, so one key is enough: `bind v rusty_voice`. A shout goes back to talk after 10 seconds of silence (`voice_shout_seconds`), and so does every mode when the player spawns, dies or changes job, and after a map change. The HUD of the client can read the mode with `ply:GetNW2String("rusty_voice", "talk")`.

It adds to `acoustics` when both are on: walls muffle, distance only lowers. With the 3D voice of the gamemode, the game of the listener already lowers the voice with the distance, so the server only fades it over the last quarter of the range.

`PlayerCanHearPlayersVoice` still counts:

- an addon that returns `true`, like a radio, a phone or an intercom, makes the voice clear at any distance and through walls,
- an addon that returns `false` makes it silent,
- otherwise the distance decides, then the gamemode. A gamemode with its own voice distance, like DarkRP, must have it turned off for shouts to go farther.

Remove other addons that handle voice distance: their `true` would be taken for a radio.

Addons can change how a voice sounds, on the server and for everybody:

```lua
-- A mask that hides who is talking.
function ITEM:OnEquip(ply)
    rusty.SetVoiceEffect(ply, "mask")
    rusty.SetVoicePitch(ply, -4)
end

-- Nobody shouts in the library.
hook.Add("RustyVoiceMode", "library", function(ply, mode, old)
    if mode == "shout" and ply:InLibrary() then return false end
end)
```

`RustyVoiceMode` runs when a player uses `rusty_voice`, and `return false` refuses. When a voice is changed, the real one is never sent. The work runs on the thread of the acoustic voice chat, with at most 8 versions of a voice encoded at the same time, however many players listen.
