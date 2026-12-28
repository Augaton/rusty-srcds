# Chat vocal

[Rusty SRCDS](../README.fr.md) | [English](../voice.md) | [Русский](../ru/voice.md)

## Chat vocal acoustique

Avec `acoustics = true` (dans `[gameplay]`, ou `lemni_acoustics 1`), le chat vocal suit la map. Pour chaque joueur qui parle et chaque auditeur à portée, Rusty SRCDS trace plusieurs chemins entre leurs têtes en Rust, cinq fois par seconde :

- les murs baissent et étouffent la voix selon leur vraie épaisseur,
- les portes fermées et autres entités brush étouffent moins que les murs, les fenêtres et le verre très peu,
- le terrain et les gros props entre les joueurs comptent aussi,
- être dans un bâtiment pendant que l'autre joueur est dehors ajoute l'enveloppe du bâtiment,
- une voix fait aussi le tour : par une porte ouverte, derrière un angle ou par-dessus un mur. Elle perd plus quand le virage est serré ou le trajet plus long, et l'auditeur l'entend par le chemin où elle perd le moins.

Le résultat est appliqué au son de la voix lui-même sur le serveur : Rusty SRCDS décode une fois la voix de chaque joueur, la filtre (moins d'aigus, volume plus bas) à l'un des cinq niveaux pour les auditeurs concernés, la réencode et envoie à chaque auditeur sa version. Les clients n'ont besoin de rien et aucun Lua ne tourne. Les joueurs derrière des murs très épais ne reçoivent pas la voix du tout, ce qui économise aussi de la bande passante. Le travail tourne sur son propre thread en 16 et 8 kHz avec un réglage d'encodeur rapide, environ 0,2 à 0,3 % d'un cœur par joueur qui parle, pour chaque niveau utilisé. `lemni_acoustics_test` affiche les valeurs actuelles entre tous les joueurs.

Les addons peuvent lire le résultat avec `ply:GetAcousticVolume(talker)` et `ply:IsIndoors()`, le remplacer avec `lemni.SetVoiceLevel` et traiter le son de la voix depuis un module binaire, voir [Étendre Rusty SRCDS](addons.md).

## Distance et modification de la voix

Avec `voice_distance = true` (dans `[gameplay]`, ou `lemni_voice_distance 1`), une voix est à plein volume près du joueur, puis baisse jusqu'au bout de sa portée. Les joueurs hors de portée ne reçoivent pas la voix du tout, ce qui économise de la bande passante, et rien n'est calculé pour eux.

Chaque joueur choisit jusqu'où porte sa voix avec la commande console `lemni_voice whisper` (chuchoter), `lemni_voice talk` (parler) ou `lemni_voice shout` (crier). Sans argument, elle passe de l'un à l'autre, donc une seule touche suffit : `bind v lemni_voice`. Un cri revient à la voix normale après 10 secondes de silence (`voice_shout_seconds`), et tous les modes y reviennent quand le joueur apparaît, meurt ou change de métier, ainsi qu'après un changement de map. Le HUD du client peut lire le mode avec `ply:GetNW2String("lemni_voice", "talk")`.

Cela s'ajoute à `acoustics` quand les deux sont activés : les murs étouffent, la distance ne fait que baisser le volume. Avec la voix 3D du gamemode, le jeu de l'auditeur baisse déjà la voix avec la distance : le serveur ne fait donc un fondu que sur le dernier quart de la portée.

`PlayerCanHearPlayersVoice` compte toujours :

- un addon qui renvoie `true`, comme une radio, un téléphone ou un intercom, rend la voix claire à toute distance et à travers les murs,
- un addon qui renvoie `false` la rend muette,
- sinon la distance décide, puis le gamemode. Un gamemode qui a sa propre distance de voix, comme DarkRP, doit l'avoir désactivée pour que les cris portent plus loin.

Retirez les autres addons qui gèrent la distance de la voix : leur `true` serait pris pour une radio.

Les addons peuvent changer le son d'une voix, sur le serveur et pour tout le monde :

```lua
-- Un masque qui cache qui parle.
function ITEM:OnEquip(ply)
    lemni.SetVoiceEffect(ply, "mask")
    lemni.SetVoicePitch(ply, -4)
end

-- Personne ne crie dans la bibliothèque.
hook.Add("LemniVoiceMode", "bibliotheque", function(ply, mode, old)
    if mode == "shout" and ply:InLibrary() then return false end
end)
```

`LemniVoiceMode` se déclenche quand un joueur utilise `lemni_voice`, et `return false` refuse. Quand une voix est modifiée, la vraie n'est jamais envoyée. Le travail tourne sur le thread du chat vocal acoustique, avec au plus 8 versions d'une voix encodées en même temps, quel que soit le nombre d'auditeurs.
