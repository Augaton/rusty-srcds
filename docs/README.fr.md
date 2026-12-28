<h1 align="center">Rusty SRCDS</h1>

<p align="center">Un serveur dédié Garry's Mod haute performance, réécrit en Rust.</p>

<p align="center">Rusty SRCDS est une version modifiée et indépendante de <a href="https://github.com/oracleidt/lemni-srcds">Lemni SRCDS</a>, créé par Oracle. Elle n'est ni publiée ni prise en charge par l'auteur de Lemni SRCDS.</p>

<p align="center">
  <a href="https://github.com/Augaton/rusty-srcds/releases/latest">Téléchargements</a> |
  <a href="../patch-notes/">Notes de mise à jour</a> |
  <a href="#documentation">Documentation</a> |
  <a href="../benchmark/">Benchmarks</a> |
  <a href="../README.md">English</a> |
  <a href="README.ru.md">Русский</a>
</p>

---

Rusty SRCDS remplace le programme du serveur dédié Garry's Mod (`srcds`). Les joueurs se connectent avec le jeu normal, sans modification. Vos gamemodes, addons, maps, `server.cfg` et contenus Workshop restent en place et continuent de fonctionner. Il est testé avec DarkRP, Sandbox, ULX et ULib.

Mesures sous Linux, sur la même machine, face aux deux versions du serveur d'origine :

| | Origine 32 bits | Origine 64 bits | Rusty SRCDS 1.3.2 |
| --- | ---: | ---: | ---: |
| CPU, 100 joueurs et 150 props | 105 % d'un cœur | 107 % | **45 %** |
| Mémoire, 100 joueurs et 150 props | 316 à 326 Mo | 343 à 344 Mo | **242 Mo** |
| Ticks par seconde, 300 props qui tombent (objectif : 66) | 11 à 19 | 9 à 10 | **66** |
| Un `util.TraceLine` | 5,5 µs | 4,8 µs | **1,2 µs** |

Tous les tests, y compris ceux où le serveur d'origine reste meilleur, sont dans [benchmark](../benchmark/) (en anglais).

## Installation

Il vous faut un serveur dédié Garry's Mod qui fonctionne, installé avec SteamCMD (app 4020). Rusty SRCDS est uniquement en 64 bits.

1. Téléchargez `windows.zip` ou `linux.zip` depuis la [dernière version publiée](https://github.com/Augaton/rusty-srcds/releases/latest).
2. Extrayez-le à la racine de votre serveur, le dossier qui contient `garrysmod`.
   - Windows : `srcds_win64.exe` et `srcds.exe` remplacent ceux d'origine.
   - Linux : `lemni_srcds`, `srcds_run` et `srcds_run_x64` remplacent les scripts d'origine.
3. Lancez le serveur comme avant.

Sous Linux, installez les fichiers du jeu depuis la branche `x86-64` : `app_update 4020 -beta x86-64`. Avec la branche 32 bits par défaut, Rusty SRCDS télécharge les bibliothèques Steam 64 bits nécessaires au premier démarrage, mais passer en `x86-64` reste recommandé.

Pour revenir au serveur d'origine, vérifiez les fichiers du jeu avec SteamCMD : `app_update 4020 validate`.

Vous venez de Lemni SRCDS ? Voir [Venir de Lemni SRCDS](fr/hosting.md#venir-de-lemni-srcds).

## Lancer le serveur

Les options de lancement habituelles de srcds marchent, ainsi que celles qu'ajoutent les panels d'hébergement (`-autoupdate`, `-debug`, `-pidfile` et similaires).

Windows :

```bat
srcds_win64.exe -console -game garrysmod -port 27015 +maxplayers 32 +gamemode darkrp +map gm_construct
```

Linux :

```sh
./srcds_run -game garrysmod -port 27015 +maxplayers 32 +gamemode darkrp +map gm_construct
```

`srcds_run` relance le serveur quand il s'arrête, comme le script d'origine. Ajoutez `-norestart` pour désactiver ce comportement.

`server.cfg`, `autoexec.cfg`, `sv_password`, `rcon_password`, `host_workshop_collection`, `sv_downloadurl` et les autres variables console fonctionnent comme sur le serveur d'origine.

## Configuration

Tout ce qui est propre à Rusty SRCDS se trouve dans un seul fichier, `lemni.ini`, créé à côté du programme au premier démarrage. Les valeurs par défaut conviennent à la plupart des serveurs. Voici les options à connaître :

| Option | Défaut | Effet |
| --- | --- | --- |
| `auto_update` | `true` | Installe les nouvelles versions quand le serveur est vide. |
| `auto_restart` | `true` | Relance le serveur après un crash. |
| `smooth_vehicles` | `true` | Véhicules plus fluides que ceux d'origine. `false` redonne la conduite d'origine. |
| `p2p` | `false` | Les joueurs passent par Steam pour se connecter, sans ouvrir de port. |
| `anti_esp` | `false` | Cache aux wallhacks les joueurs derrière les murs. |
| `net_ratelimit` | `0` | Limite les net messages de chaque joueur par seconde. |
| `voice_distance` | `false` | Les joueurs chuchotent, parlent ou crient. |

Toutes les options et les commandes sont dans [Configuration et commandes console](fr/configuration.md).

## Fonctionnalités

**Rapide pour les joueurs**

- [Connexion rapide](fr/hosting.md#connexion-rapide) : le Lua côté client est envoyé en quelques paquets compressés au lieu de centaines de fichiers.
- Des ticks réguliers, même avec 100 joueurs : leur calcul est réparti sur plusieurs threads.
- [Véhicules fluides](fr/hosting.md#véhicules-fluides) : la physique des véhicules fait plusieurs pas par tick pendant la conduite.

**Reste en ligne**

- [Anti-crash](fr/hosting.md#anti-crash) : le serveur redémarre après un crash, arrête les boucles Lua sans fin, et donne le fichier et la ligne en cause.
- [Mises à jour automatiques](fr/hosting.md#mises-à-jour-automatiques), signées et installées quand le serveur est vide.
- Hébergement en [pair à pair](fr/hosting.md#pair-à-pair-p2p), et [cœurs CPU réservés](fr/hosting.md#plusieurs-serveurs-sur-une-même-machine) à chaque serveur d'une machine.

**Protège votre serveur**

- [Détection de backdoors](fr/security.md#détection-de-backdoors) dans tous vos fichiers, et une [garde](fr/security.md#garde-anti-backdoor-en-temps-réel) qui surveille le code reçu pendant que le serveur tourne.
- [Limites de net messages](fr/security.md#limites-de-net-messages) et [permissions des addons](fr/security.md#permissions-des-addons).
- [Lua côté client difficile à réutiliser](fr/security.md#vol-du-lua-côté-client-expérimental) une fois volé (expérimental).

**Voix**

- [Chat vocal acoustique](fr/voice.md#chat-vocal-acoustique) : les murs et les portes étouffent les voix.
- [Distance et modification de la voix](fr/voice.md#distance-et-modification-de-la-voix) : chuchoter, parler, crier, radio, masque.

**Outils et addons**

- [Profileurs](fr/configuration.md#commandes-console) pour le Lua, le réseau et les fuites de mémoire.
- Une [bibliothèque Lua](fr/addons.md#api-lua), une [base de PNJ](fr/addons.md#base-de-pnj) rapide et une [API native](fr/addons.md#api-native-pour-les-modules-binaires) pour les modules binaires.

## Différences avec le serveur d'origine

Le but est de se comporter comme le serveur d'origine, pour que les addons et les maps marchent sans changement. Certaines choses manquent encore. Voici l'état de la version 1.3.4 : ce qui a été trouvé en jouant les mêmes scènes sur les deux serveurs. La liste n'est pas complète.

**Modules binaires**

- Les modules 32 bits ne se chargent pas. Prenez la [version 64 bits](fr/hosting.md#modules-binaires) de chaque module.

**PNJ**

- Le strider ne marche pas et n'a pas de canon, le hunter ne charge pas, et l'hélicoptère d'attaque ne lâche pas de bombes. Les grandes unités ne fument pas quand elles sont endommagées.
- Les zombies prennent tous les dégâts de la chevrotine, contre 62,5 % sur l'original.
- Le vortigaunt prend tous les dégâts des balles, des coups tranchants et des explosions au torse et au ventre, contre la moitié sur l'original.
- Les dégâts d'écrasement (`DMG_CRUSH`) blessent les hunters et les gardes fourmilions. Sur l'original, ils ne leur font rien.

**Armes**

- Un tir chargé à fond du canon de la jeep fait 150 dégâts, contre 250 sur l'original.

**Entités de map**

Celles-ci existent dans certaines maps et ne font encore rien :

- canons et trains : `func_tank` et ses variantes, `func_trackchange`, `func_trackautochange` ;
- scènes scriptées : `scripted_sequence`, `scripted_sentence`, `aiscripted_schedule` ;
- PNJ : `npc_sniper`, `npc_turret_ground`, `npc_enemyfinder`, `npc_apcdriver`, `npc_vehicledriver`, et les créatures de Half-Life: Source (`monster_*`) ;
- autres : `multi_manager`, `env_headcrabcanister`, `env_microphone`, `env_gunfire`, `env_bubbles`.

**Lua**

- `Entity:DispatchTraceAttack` travaille sur une copie des dégâts. Sur l'original, l'objet que vous passez garde les changements faits par les hooks comme `ScalePlayerDamage`.
- `Player:FireBullets` utilise toujours le `Damage` de la balle. Sur l'original, contre les joueurs, une arme de Half-Life 2 en main le remplace par ses propres dégâts.
- `Entity:TranslateBoneToPhysBone` renvoie 0 pour un PNJ.

**Vitesse**

- L'original reste plus rapide sur quelques points, comme les explosions au milieu de centaines de props. Voir [la liste](../benchmark/linux.md#where-stock-is-still-better) (en anglais).

## Documentation

| Page | Contenu |
| --- | --- |
| [Configuration et commandes console](fr/configuration.md) | Chaque option de `lemni.ini`, sa variable console, et les commandes. |
| [Faire tourner un serveur](fr/hosting.md) | Connexion, crashs, mises à jour, plusieurs serveurs, P2P, véhicules, modules binaires, Steam, requêtes web. |
| [Sécurité](fr/security.md) | Backdoors, limites de net messages, permissions des addons, Lua volé. |
| [Chat vocal](fr/voice.md) | Murs, distance, modification de la voix. |
| [Pour les développeurs d'addons](fr/addons.md) | Bibliothèque Lua, base de PNJ, API native. |
| [Compiler depuis les sources](fr/building.md) | Windows, Linux, paquets de version, organisation du projet. |

## Licence

Copyright (c) 2026 Oracle.

Rusty SRCDS est une version modifiée de Lemni SRCDS. Il est publié en source disponible sous la [PolyForm Noncommercial License 1.0.0](../LICENSE.md) avec une permission supplémentaire :

- **Autorisé :** faire tourner Rusty SRCDS pour vos propres serveurs de jeu et le modifier dans ce but, y compris pour des serveurs qui acceptent des dons ou vendent des grades, des objets ou des avantages.
- **Interdit sans autorisation écrite d'Oracle :** les hébergeurs de serveurs de jeu qui proposent, préinstallent, intègrent ou revendent Rusty SRCDS à leurs clients.

Les composants tiers gardent leurs propres licences, voir [dist/THIRD_PARTY_LICENSES.txt](../dist/THIRD_PARTY_LICENSES.txt) et [NOTICE](../NOTICE).

Garry's Mod est une marque de Facepunch Studios. Rusty SRCDS n'est affilié ni à Facepunch Studios ni à Valve Corporation.
