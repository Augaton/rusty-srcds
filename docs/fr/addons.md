# Pour les développeurs d'addons

[Rusty SRCDS](../README.fr.md) | [English](../addons.md) | [Русский](../ru/addons.md)

Rusty SRCDS peut être étendu sans modifier son code source, en Lua avec la bibliothèque `lemni` et depuis des modules binaires avec l'API native de Rusty SRCDS. Les deux n'existent que sur le serveur, rien n'est envoyé aux clients sauf le petit fichier de la [base de PNJ](#base-de-pnj), et aucune ne donne accès aux mots de passe ni à quoi que ce soit hors du processus du serveur.

## API Lua

| Fonction | Description |
| --- | --- |
| `lemni.Version()` | Version de Rusty SRCDS, par exemple `"1.1.2"`. |
| `lemni.Website()` | `"https://github.com/Augaton/rusty-srcds"`. |
| `lemni.Info()` | Table avec `version`, `map`, `tick`, `tickrate`, `curtime`, `uptime`, `players`, `maxplayers`, `entities` et `lua_memory_kb`. |
| `lemni.Traffic(ply)` | Table avec `out_bytes`, `out_packets`, `in_bytes` et `in_packets` : tout ce qui a été envoyé à ce joueur et reçu de lui depuis sa connexion. |
| `lemni.SetStreaming(ent, distance)` | Distance de streaming d'une entité : une distance en unités ne l'envoie qu'aux joueurs aussi proches (fonctionne même si `lemni_entity_streaming` est désactivé), `-1` l'envoie toujours, `0` revient au réglage du serveur. |
| `lemni.SetHibernation(ent, mode)` | `1` n'hiberne jamais cette entité, `2` fait toujours tourner son Think à l'intervalle d'hibernation, `0` revient au réglage du serveur. |
| `lemni.GetHibernation(ent)` | Mode actuel de l'entité (0, 1 ou 2). |
| `lemni.SetClassHibernation(class, mode)` | Comme `SetHibernation` pour toutes les entités d'une classe, par exemple `lemni.SetClassHibernation("npc_vj_zombie", 2)`. |
| `lemni.SetVoiceLevel(listener, talker, level)` | Force comment `listener` entend `talker` : `0` clair, `1` à `5` de plus en plus étouffé, `6` pas envoyé du tout, `nil` retire le forçage. Fonctionne avec ou sans `acoustics`. |
| `lemni.GetVoiceLevel(listener, talker)` | Niveau actuel (forçage ou résultat acoustique). |
| `lemni.SetVoiceMode(ply, mode)` / `lemni.GetVoiceMode(ply)` | `"whisper"` (chuchoter), `"talk"` (parler) ou `"shout"` (crier) : jusqu'où porte la voix du joueur quand `lemni_voice_distance` est activé. |
| `lemni.SetVoiceRange(ply, units)` | Portée de la voix de ce joueur, quel que soit son mode. `nil` revient au mode. |
| `lemni.SetVoiceEffect(ply, effect)` | Modifie la voix du joueur pour tout le monde : `"radio"`, `"megaphone"`, `"robot"` ou `"mask"` (masque), `nil` pour aucun effet. Fonctionne avec ou sans `lemni_voice_distance`. |
| `lemni.SetVoicePitch(ply, semitones)` | Rend la voix du joueur plus grave (jusqu'à `-12` demi-tons) ou plus aiguë (jusqu'à `12`), `0` pour sa vraie voix. Fonctionne avec ou sans `lemni_voice_distance`. |
| `lemni.AcousticLoss(a, b)` | Perte acoustique en dB entre deux positions, joueurs ou entités. |
| `lemni.IsIndoors(ply)` | `true` quand le joueur est dans un bâtiment (acoustique activée). |
| `lemni.GetSetting(name)` / `lemni.SetSetting(name, value)` / `lemni.Settings()` | Lit et change les options Rusty SRCDS (`backdoor_guard`, `anti_esp`, `net_ratelimit`, `lemni_acoustics` et les autres variables Rusty SRCDS). Les variables stock et les mots de passe sont refusés. |
| `lemni.SetNetLimit(name, limit)` | Ajoute, change ou retire (`nil`) la limite d'un net message dans `net_ratelimit_overrides`. Appliqué au tick suivant. |
| `lemni.ScanBackdoors()` | Lance `check_backdoors`. |
| `lemni.Profile(kind, action)` | Lance un profileur : `kind` vaut `"lua"`, `"net"` ou `"leak"`, `action` vaut `"on"`, `"off"`, `"report"` ou `"reset"`. |

```lua
hook.Add("PlayerSay", "radio", function(ply, text)
    if text == "/radio" then
        for _, other in ipairs(player.GetHumans()) do
            if other ~= ply then lemni.SetVoiceLevel(other, ply, 0) end
        end
    end
end)
```

## Base de PNJ

`lemni_npc` est une base pour les PNJ de vos addons, à la place de VJ Base ou de `base_ai`. L'addon décrit le PNJ et le serveur fait le reste, avec le code des PNJ de Half-Life 2 : il voit, se déplace, attaque et joue les animations. Le code Lua de l'addon ne tourne que sur des événements, donc le PNJ coûte beaucoup moins cher : 120 créatures qui se battent prennent 14 % d'un cœur, et 47 % avec VJ Base sur le même serveur ([mesure](../../benchmark/linux.md#npc-base-134)).

```lua
-- lua/entities/npc_my_zombie.lua
AddCSLuaFile()
ENT.Base = "lemni_npc"
ENT.PrintName = "Mon zombie"
ENT.Model = "models/zombie/classic.mdl"
ENT.HP = 200
ENT.Melee = { Range = 60, Damage = 20, Cooldown = 1, HitSound = "Zombie.AttackHit" }
ENT.Ranged = { Class = "hunter_flechette", Range = 1200, Burst = 8, Speed = 2000 }
ENT.Sounds = { Idle = "Zombie.Idle", Alert = "Zombie.Alert", Pain = "Zombie.Pain", Death = "Zombie.Die" }

function ENT:OnAttack(enemy, ranged)
    if not ranged then enemy:Ignite(3) end
end

list.Set("NPC", "npc_my_zombie", { Name = ENT.PrintName, Class = "npc_my_zombie", Category = "Mon addon" })
```

| Champ | Défaut | Description |
| --- | --- | --- |
| `Model`, `HP`, `Hull` | zombie classique, `100`, `HULL_HUMAN` | Le corps. |
| `NPCClass` | `CLASS_ZOMBIE` | Décide de ses ennemis. `AddRelationship` et `AddEntityRelationship` marchent aussi. |
| `SightDistance`, `BloodColor` | `2048`, `BLOOD_COLOR_RED` | |
| `Melee` | aucune | `Range` (espace entre les deux corps, `50`, au moins `25`), `Damage` (`10`), `Cooldown` (`0.5`), `DamageType` (`DMG_SLASH`), `HitTime` (moment du coup dans l'animation, de 0 à 1, `0.4`), `Act`, `Sound`, `HitSound`, `MissSound`. |
| `Ranged` | aucune | `Class` (projectile à créer ; sans lui, le PNJ tire des balles de `Damage`, `10`), `Range` (`1000`), `Burst` (`1`), `Delay` entre deux tirs (`0.1`), `Cooldown` entre deux rafales (`2`), `Speed` du projectile (`1000`), `Spread` en degrés (`2`), `Act`, `Sound`. |
| `Sounds` | aucun | `Idle`, `Alert`, `Pain`, `Death`. Un son est un nom, ou une liste de noms où choisir. |

| Événement | Quand |
| --- | --- |
| `ENT:OnNewEnemy(enemy)` | Il a un nouvel ennemi. |
| `ENT:OnAttack(enemy, ranged)` | Un coup porte ou un tir part. `return true` le remplace par votre propre code. |
| `ENT:OnTakeDamage(dmg)` | Avant qu'il perde de la vie. Modifiez `dmg`, ou `return true` pour ne rien subir. |
| `ENT:OnDeath(dmg)` | Il meurt. `return true` ne laisse pas de corps. |

Un PNJ sans aucune attaque fuit ses ennemis. Il n'y a rien à installer : les joueurs reçoivent la base du serveur. Un addon qui l'utilise ne marche pas sur le serveur d'origine.

## API native pour les modules binaires

Un module binaire (`gmsv_<nom>_win64.dll` ou `gmsv_<nom>_linux64.dll`) qui exporte `lemni_open` reçoit la table de l'API Rusty SRCDS à son chargement, avant `gmod13_open`. Le même module fonctionne toujours sur un serveur stock, où `lemni_open` n'est simplement jamais appelé. Incluez [`sdk/lemni_api.h`](../../sdk/lemni_api.h) :

```c
#include "lemni_api.h"

static const LemniApi *L;
static unsigned long long ticks;

static void on_tick(void *user) { ticks++; }

static void on_status(int argc, const char *const *argv, void *user) {
    LemniServerInfo info;
    char text[128];
    if (L->server_info(&info) == LEMNI_OK) {
        snprintf(text, sizeof text, "tick %llu, %d/%d joueurs, %d entités\n", info.tick, info.players, info.max_players, info.entities);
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
    L->register_command("monmodule_status", "Affiche l'état du serveur", on_status, 0);
    L->voice_set_hook(on_voice, 0);
    return 0;
}
```

| Fonction | Description |
| --- | --- |
| `version_string()` | Version de Rusty SRCDS. |
| `print(text)` | Écrit dans la console du serveur. |
| `server_info(out)` | Tick, curtime, intervalle de tick, nombre de joueurs et d'entités. |
| `cvar_get(name, buf, len)` / `cvar_set(name, value)` | Lit et change des variables console. `rcon_password`, `sv_password` et le token du compte Steam sont refusés avec `LEMNI_ERR_DENIED`. |
| `ent_exists(index)`, `ent_serial(index)`, `ent_class(index, buf, len)` | Vérifications d'entités. Gardez le serial avec un index pour détecter qu'un slot a été réutilisé. |
| `ent_count()`, `ent_list(out, max)` | Nombre et index des entités. |
| `ent_get(index, key, out)` / `ent_set(index, key, value)` | Lit et écrit n'importe quelle valeur moteur d'une entité via un `LemniValue` typé. Clés : `origin`, `angles`, `velocity`, `health`, `model`, toute variable réseau en `prop:<nom>` (par exemple `prop:m_iHealth`), les valeurs physiques (`phys_vel`, `phys_angvel`, `phys_mass`, `phys_motion`, `phys_collide`, `phys_gravity`, `phys_damping`, `phys_inertia`, `phys_material`, `phys_asleep`, `phys_wake`, `phys_sleep`, `phys_impulse`, `phys_torque` et d'autres) et les valeurs de véhicule (`veh_speed`, `veh_throttle`, `veh_steering`, `veh_engine`, `veh_gear`, `veh_rpm` et d'autres). Pour un résultat texte, mettez votre buffer dans `s` et `s_len`. |
| `trace(start, end, mask, ignore_entity, out)` | Trace contre le monde et les entités (`mask 0` = solide). |
| `player_traffic(player_index, out4)` | Octets et paquets envoyés et reçus pour un joueur. |
| `register_tick(fn, user)` / `unregister_tick(fn, user)` | Appelé une fois par tick serveur sur le thread principal, après le Lua. Un serveur vide qui hiberne (`sv_hibernate_think 0`) n'a pas de ticks. |
| `register_command(name, help, fn, user)` | Ajoute une commande console (lettres, chiffres et `_` ; les noms qui existent déjà sont refusés). |
| `set_stream_policy(index, distance)` | Comme `lemni.SetStreaming`. |
| `set_hibernation(index, mode)` | Comme `lemni.SetHibernation`. |
| `acoustic_loss(a, b, out_db)` | Perte acoustique en dB entre deux positions. |
| `voice_set_level(listener, talker, level)` / `voice_get_level(listener, talker)` | Comme les fonctions Lua (`level -1` retire le forçage). |
| `voice_set_hook(fn, user)` | Reçoit le son décodé de chaque joueur qui parle (floats mono 16 kHz, trames de 20 ms) et peut le modifier sur place avant l'envoi. Tourne sur le thread voix : doit être rapide et ne doit pas appeler d'autres fonctions de l'API. `NULL` retire le hook. |

Règles :

- Chaque fonction renvoie `LEMNI_OK` (0) ou une erreur négative : `LEMNI_ERR_ARG` (mauvais argument), `LEMNI_ERR_THREAD` (appel hors du thread principal), `LEMNI_ERR_NOT_FOUND`, `LEMNI_ERR_DENIED`, `LEMNI_ERR_BUFFER` (texte coupé pour tenir dans votre buffer), `LEMNI_ERR_UNAVAILABLE`. Les fonctions qui lisent du texte renvoient la longueur en cas de succès.
- Appelez l'API uniquement depuis le thread principal : depuis `lemni_open`, vos fonctions Lua, les callbacks de tick et de commande. Le hook voix est le seul callback sur un autre thread.
- Chaque pointeur et index passé est vérifié et aucun pointeur interne n'est jamais renvoyé : un mauvais appel renvoie une erreur au lieu de corrompre le serveur. La table `LemniApi` reste valide pendant toute la vie du processus.
- Les nouvelles fonctions sont toujours ajoutées à la fin de `LemniApi` et `version` augmente. Vérifiez `version` et `size` dans `lemni_open` avant d'utiliser des fonctions plus récentes.
