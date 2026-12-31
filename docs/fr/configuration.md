# Configuration et commandes console

[Rusty SRCDS](../README.fr.md) | [English](../configuration.md) | [Русский](../ru/configuration.md)

`rusty.ini` se trouve à côté de l'exécutable du serveur. Le serveur le crée au premier démarrage, avec chaque option, sa valeur par défaut et un commentaire. Redémarrez le serveur après l'avoir modifié.

Une mise à jour ajoute les nouvelles options à votre fichier avec leur valeur par défaut. Vos propres valeurs ne sont jamais modifiées.

Les tableaux ci-dessous donnent la variable console de chaque option, quand elle en a une. Elle change l'option en direct, dans la console ou en rcon, jusqu'au prochain redémarrage. `true` s'y écrit `1` et `false` s'y écrit `0`. Les valeurs de `rusty.ini` passent avant `cfg/server.cfg` : régler une de ces variables dans `server.cfg` n'a aucun effet.

## [general]

| `rusty.ini` | Variable console | Défaut | Description |
| --- | --- | --- | --- |
| `fast_join` | `sv_lua_bundle` | `true` | Envoie le Lua côté client en quelques paquets compressés au lieu de centaines de fichiers. Voir [Connexion rapide](hosting.md#connexion-rapide). |
| `workshop_auto_download` | `rusty_workshop_auto_download` | `true` | Les joueurs téléchargent automatiquement les addons de `host_workshop_collection` montés par le serveur quand ils contiennent des modèles, matériaux, sons ou maps, plus besoin de fichier `resource.AddWorkshop`. Les addons uniquement Lua sont ignorés. |
| `auto_restart` | aucune | `true` | Redémarre automatiquement le serveur quand il crashe. Voir [Anti-crash](hosting.md#anti-crash). |
| `lua_loop_timeout` | aucune | `10` | Arrête le code Lua qui tourne ce nombre de secondes sans rendre la main (une boucle infinie) avec une erreur Lua normale qui donne le fichier et la ligne, au lieu de geler le serveur. `0` le désactive. Voir [Anti-crash](hosting.md#anti-crash). |
| `crash_quarantine` | aucune | `true` | Retire un hook ou un timer qui a fait crasher ou geler le serveur, pour qu'il ne puisse plus le faire tomber. Voir [Anti-crash](hosting.md#anti-crash). |
| `p2p` | aucune | `false` | Permet aux joueurs de rejoindre via le pair à pair de Steam, sans ouvrir de port. Identique à l'option de lancement `-p2p`. Voir [Pair à pair (P2P)](hosting.md#pair-à-pair-p2p). |

## [updates]

| `rusty.ini` | Variable console | Défaut | Description |
| --- | --- | --- | --- |
| `auto_update` | aucune | `true` | Télécharge et installe automatiquement les nouvelles versions. |
| `check_minutes` | aucune | `30` | Fréquence de vérification des nouvelles versions pendant que le serveur tourne, en minutes. `0` vérifie uniquement au démarrage. |
| `restart_when_empty` | aucune | `true` | Redémarre sur la mise à jour téléchargée dès que le serveur est vide. |
| `url` | aucune | `https://github.com/Augaton/rusty-srcds/releases/latest/download` | Adresse d'où `version.txt`, `windows.zip`, `linux.zip` et leurs signatures sont téléchargés. |

## [console]

| `rusty.ini` | Variable console | Défaut | Description |
| --- | --- | --- | --- |
| `banner` | aucune | `true` | Affiche la bannière Rusty SRCDS au démarrage. |
| `colors` | aucune | `true` | Console en couleur. Désactivez-la si votre panel affiche des caractères bizarres. |
| `verbose` | aucune | `false` | Affiche les logs techniques détaillés (statistiques de performance, détails de chargement, étapes de connexion). Désactivé, la console ressemble à celle d'un serveur normal : avertissements, erreurs, sortie Lua, connexions et déconnexions. |
| `show_ip` | aucune | `false` | Affiche l'adresse IP des joueurs à leur connexion. |
| `clock` | aucune | `auto` | Horloge des horodatages de la console (heure locale du serveur) : `auto` suit les paramètres régionaux de la machine, `12` utilise une horloge 12 heures avec AM/PM, `24` une horloge 24 heures. |
| `prompt` | aucune | `auto` | Invite de commande interactive, avec édition de la ligne et historique. `auto` l'active dans un vrai terminal et la désactive sur les panels d'hébergement, dont la console web afficherait un `>` après chaque ligne. `true` l'active toujours, `false` la désactive toujours. |

## [gameplay]

| `rusty.ini` | Variable console | Défaut | Description |
| --- | --- | --- | --- |
| `smooth_vehicles` | aucune | `true` | Conduite plus fluide que celle d'origine. Voir [Véhicules fluides](hosting.md#véhicules-fluides). `false` redonne la conduite Source d'origine. |
| `bot_wander` | `rusty_bot_wander` | `true` | Les bots ajoutés avec la commande `bot` se déplacent seuls et tournent devant les murs, comme sur le serveur d'origine. `false` les laisse immobiles. |
| `superadmin_host` | `rusty_superadmin_host` | `false` | Les superadmins comptent comme l'hôte du serveur. Voir [Superadmins comme hôte](hosting.md#superadmins-comme-hôte). |
| `acoustics` | `rusty_acoustics` | `false` | Chat vocal acoustique : les murs, portes et bâtiments étouffent et baissent les voix, voir [Chat vocal acoustique](voice.md#chat-vocal-acoustique). |
| `acoustics_range` | `rusty_acoustics_range` | `2000` | Distance en unités jusqu'à laquelle les portes, les props et les détours comptent pour les voix. Au-delà, seuls les murs en ligne droite comptent. |
| `voice_distance` | `rusty_voice_distance` | `false` | Les voix baissent avec la distance, et les joueurs chuchotent, parlent ou crient, voir [Distance et modification de la voix](voice.md#distance-et-modification-de-la-voix). |
| `voice_whisper` / `voice_talk` / `voice_shout` | `rusty_voice_whisper` / `rusty_voice_talk` / `rusty_voice_shout` | `100` / `500` / `750` | Portée de la voix d'un joueur dans chaque mode (chuchoter, parler, crier), en unités. |
| `voice_shout_seconds` | `rusty_voice_shout_seconds` | `10` | Un cri revient à la voix normale après ce nombre de secondes de silence, `0` pour jamais. |

## [performance]

| `rusty.ini` | Variable console | Défaut | Description |
| --- | --- | --- | --- |
| `perf_report` | `rusty_perf` | `false` | `1` affiche le détail du temps par frame, par sous-système, toutes les 10 secondes. |
| `trim_memory` | `rusty_trim_memory` | `true` | Rend la mémoire inutilisée au système toutes les 30 secondes. |
| `lua_gc_pause` | `rusty_lua_gc_pause` | `130` | Pause du ramasse miettes Lua en pourcentage (50 à 1000). Plus bas utilise moins de mémoire et plus de CPU. Appliqué en direct. |
| `auto_purge_minutes` | `rusty_auto_purge` | `0` | Lance `rusty_purge` toutes les N minutes. `0` le désactive. |
| `entity_streaming` | `rusty_entity_streaming` | `false` | `1` arrête d'envoyer les entités plus loin que `rusty_entity_streaming_distance` d'un joueur. Les joueurs, leurs véhicules et les brushes de la map sont toujours envoyés. Les entités lointaines deviennent dormantes côté client, exactement comme les entités hors du PVS. |
| `entity_streaming_distance` | `rusty_entity_streaming_distance` | `6000` | Distance en unités utilisée par `rusty_entity_streaming` (minimum 256). |
| `entity_hibernation` | `rusty_entity_hibernation` | `false` | `1` ralentit les entités scriptées loin de tous les joueurs : leur Think Lua ne tourne que toutes les `rusty_entity_hibernation_interval` secondes. Elles gardent leur état et la physique n'est pas touchée. Sans joueur sur le serveur, toutes les entités scriptées sont loin. Un PNJ aussi loin et qui n'a rien à faire (pas d'ennemi, pas de déplacement) ne réfléchit et n'avance son animation qu'à cet intervalle ; un dégât, un ennemi, un schedule ou une entrée de la carte le réveille aussitôt. |
| `entity_hibernation_distance` | `rusty_entity_hibernation_distance` | `4000` | Distance en unités au joueur le plus proche utilisée par `rusty_entity_hibernation`. |
| `entity_hibernation_interval` | `rusty_entity_hibernation_interval` | `1` | Secondes entre deux Think d'une entité en hibernation. |
| `cpu_cores` | aucune | vide | Cœurs CPU réservés à ce serveur. Vide laisse le système décider. Voir [Plusieurs serveurs sur une même machine](hosting.md#plusieurs-serveurs-sur-une-même-machine). |

## [security]

| `rusty.ini` | Variable console | Défaut | Description |
| --- | --- | --- | --- |
| `anti_decompress_crash` | `anti_decompress_crash` | `true` | Protège `util.Decompress` contre les bombes de décompression (le "decompress crash" où un client envoie un petit net message compressé qui se décompresse en plusieurs gigaoctets et fait crasher le serveur). La sortie est limitée à 64 Mo sauf si l'addon demande plus, la mémoire du décodeur est limitée et rien n'est alloué d'après la taille annoncée par les données. `0` = comportement stock. |
| `anti_esp` | `anti_esp` | `false` | `1` n'envoie un autre joueur à un client que si ce joueur est vraiment visible depuis ses yeux. La visibilité est testée en Rust contre les brushes de la map, le terrain, les portes fermées et les props opaques posés par n'importe qui (vitres, grillages et props transparents ne cachent personne). Si une partie du joueur dépasse, même une main, un pied ou l'arme qu'il tient, il est visible, à n'importe quelle distance. Les mouvements sont anticipés pour que les joueurs n'apparaissent pas en retard au coin d'un mur. Les wallhacks et ESP n'ont rien à afficher pour les joueurs derrière les murs. |
| `anti_esp_bypass` | `anti_esp_bypass` | `superadmin` | Usergroups qui voient toujours tous les joueurs même avec `anti_esp`, pour que les outils staff (spectate, modes admin) continuent de marcher. Séparés par des virgules ; les groupes qui en héritent comptent aussi. |
| `anti_bhop` | `anti_bhop` | `false` | `1` empêche le bunny hop de faire gagner de la vitesse : quand un joueur saute depuis le sol, sa vitesse horizontale est limitée à sa vitesse maximale actuelle. La même règle tourne côté client, donc le mouvement reste fluide. La vitesse donnée par les addons (glissades, dash) n'est pas touchée. |
| `lua_rename_locals` | `sv_lua_rename_locals` | `false` | **Expérimental.** `1` envoie le Lua côté client des addons et des gamemodes personnalisés sans commentaires et avec ses variables locales renommées. S'applique au démarrage de la map. Voir [Vol du Lua côté client](security.md#vol-du-lua-côté-client-expérimental). |
| `backdoor_guard` | `backdoor_guard` | `1` | Surveille les chaînes qui arrivent par net message et par réponse HTTP. Quand l'une d'elles atteint `RunString`, `CompileString`, `RunStringEx`, `RunConsoleCommand` ou `game.ConsoleCommand`, `1` affiche un avertissement avec la source (nom du net message et joueur qui l'a envoyé, ou l'URL) et le fichier et la ligne de l'appel, et l'ajoute à `garrysmod/data/rusty_backdoor_guard.txt`. `2` fait la même chose et bloque l'appel. `0` = désactivée. |
| `net_ratelimit` | `net_ratelimit` | `0` | Nombre maximal de net messages qu'un joueur peut envoyer par seconde. Les messages en trop sont ignorés avant tout receiver Lua et la console nomme le joueur (une fois toutes les 5 secondes par joueur). `0` = désactivé. |
| `net_ratelimit_bytes` | `net_ratelimit_bytes` | `0` | Nombre maximal d'octets de net messages qu'un joueur peut envoyer par seconde. `0` = désactivé. |
| `net_ratelimit_overrides` | `net_ratelimit_overrides` | vide | Limites par message, par joueur et par seconde, par exemple `DarkRP_spawnProp:5, ulx_cmd:10`. Utilisé même quand `net_ratelimit` vaut `0` ; un message listé ici n'utilise que sa propre limite. |
| `addon_permissions` | `addon_permissions` | `0` | `1` enregistre chaque requête web et écriture de fichier de chaque addon dans `garrysmod/data/rusty_permissions_log.txt`, avec une ligne prête à copier dans la liste d'autorisation. `2` bloque ce que `cfg/rusty_permissions.txt` n'autorise pas. `0` = désactivé. |

## Autres variables

Ces deux variables n'ont pas de clé dans `rusty.ini`. Réglez-les dans `cfg/server.cfg`.

| Variable | Défaut | Description |
| --- | --- | --- |
| `net_reliable_pipeline` | `8` | Morceaux fiables en vol par flux (1 = comportement stock). Accélère la connexion et les gros téléchargements. |
| `net_reliable_burst` | `8` | Paquets fiables en plus par tick quand un client a des données en attente (0 = comportement stock). |

## Commandes console

Ces commandes marchent dans la console du serveur et en rcon. Toutes les commandes et variables console du srcds d'origine sont disponibles comme d'habitude.

| Commande | Description |
| --- | --- |
| `check_backdoors` | Analyse tout le serveur à la recherche de backdoors et affiche ce qu'il trouve. Voir [Détection de backdoors](security.md#détection-de-backdoors). |
| `rusty_profile on` | Démarre le profileur Lua. Il mesure chaque hook, timer, Think d'entité et réception net, et regroupe le temps par addon. |
| `rusty_profile off` | Arrête le profileur, affiche le rapport et l'enregistre dans `garrysmod/data/rusty_profile.txt`. |
| `rusty_profile report` | Affiche et enregistre le rapport sans arrêter. |
| `rusty_profile reset` | Remet les compteurs à zéro et continue. |
| `rusty_purge` | Libère la mémoire qui ne sert plus sans redémarrer : déchets Lua, données des entités supprimées, modèles et formes physiques que plus rien n'utilise. Affiche ce qui a été libéré. |
| `rusty_stringtables` | Montre le remplissage de chaque string table (précache des modèles, sons et décals, network strings, téléchargements) avec un avertissement quand une table est presque pleine. |
| `rusty_stringtables <table> [filtre]` | Liste les entrées d'une table, par exemple `rusty_stringtables modelprecache weapons`. |
| `rusty -v` | Affiche la version et le build de Rusty SRCDS. |
| `rusty help` | Liste toutes les commandes et options de Rusty SRCDS avec leur valeur actuelle. |
| `tps` | Affiche le vrai nombre de ticks par seconde sur les 1, 10 et 60 dernières secondes, le temps moyen et le pire temps d'un tick sur 10 secondes, et l'utilisation CPU du serveur. |
| `rusty website` | Affiche le site de Rusty SRCDS. |
| `rusty_netprofile on` / `off` / `report` / `reset` | Profileur réseau : bande passante par net message (avec l'addon et le fichier et la ligne qui l'envoie ou le reçoit), par addon et par joueur, `SendLua` et usermessages, plus tout le trafic par joueur (snapshots, sons, voix, fichiers). `off` affiche le rapport et l'enregistre dans `garrysmod/data/rusty_netprofile.txt`. Rien n'est mesuré quand il est arrêté. |
| `rusty_leakprofile on [secondes]` / `off` / `report` / `reset` | Profileur de fuites : échantillonne les entités vivantes par addon créateur, les hooks, timers nommés, net receivers, tables globales et la mémoire Lua toutes les N secondes (30 par défaut) et signale ce qui ne fait que grossir, dans `garrysmod/data/rusty_leakprofile.txt`. Laissez-le tourner une heure ou plus avec des joueurs. |
| `rusty_acoustics_test` | Affiche la perte acoustique en dB et le volume de voix obtenu entre chaque paire de joueurs à portée, et qui est à l'intérieur. |
