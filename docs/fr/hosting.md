# Faire tourner un serveur

[Rusty SRCDS](../README.fr.md) | [English](../hosting.md) | [Русский](../ru/hosting.md)

## Connexion rapide

Sur un serveur d'origine, un joueur qui rejoint un serveur DarkRP reçoit environ 670 fichiers Lua côté client un par un. Rusty SRCDS les envoie sous forme de paquets compressés.

- **Mode pack** (utilisé quand `sv_allowdownload` est activé et que `sv_downloadurl` est vide) : tout le Lua côté client est envoyé en deux paquets compressés via le téléchargement normal du jeu. Le client les garde dans `garrysmod/data/rusty/<id du serveur>/`, donc se reconnecter ne télécharge rien quand rien n'a changé. La liste de fichiers côté client tombe à environ 6 fichiers.
- **Mode bundle** (utilisé automatiquement quand `sv_downloadurl` est défini ou que les téléchargements sont désactivés) : le Lua côté client est regroupé en quelques bundles compressés envoyés par le canal Lua.

Le téléchargement en jeu sert aussi le contenu `resource.AddFile` quand aucun FastDL n'est configuré.

Mettez `fast_join = false` pour envoyer les fichiers comme le serveur d'origine.

## Anti-crash

Avec `auto_restart = true` (par défaut), Rusty SRCDS fait tourner le serveur sous un petit superviseur. Si le serveur crashe ou s'arrête de façon inattendue, il est relancé après environ une seconde avec les mêmes options de lancement. Un arrêt volontaire (`quit`, `exit`, Ctrl+C ou le bouton stop de votre panel) l'arrête définitivement.

Si le serveur crashe juste après chaque démarrage (par exemple un addon cassé ou un port déjà utilisé), le délai entre deux tentatives augmente jusqu'à 60 secondes au lieu de redémarrer en boucle.

Mettez `auto_restart = false`, ou ajoutez `-norestart` aux options de lancement, pour le désactiver.

Quand le serveur crashe, la console (et `rusty_crash.log`) affiche le fichier et la ligne Lua qui tournaient, par exemple `addons/monaddon/lua/autorun/server/sv_props.lua:128`, pour savoir quel addon regarder.

Les boucles infinies ne peuvent plus geler le serveur : le code Lua qui tourne `lua_loop_timeout` secondes (10 par défaut) sans que le serveur termine une frame est arrêté avec une erreur Lua normale qui donne le fichier et la ligne, et le serveur continue de tourner. Cela marche aussi dans les boucles compilées par LuaJIT, dans un `string.find` ou un `string.gsub` dont le motif est trop long à chercher, et dans une requête SQL sans fin.

Si rien ne peut arrêter ce qui gèle le serveur (un module binaire, par exemple), le processus est arrêté après 60 secondes sans tick, ou six fois `lua_loop_timeout` si c'est plus long, et le superviseur le relance.

Une erreur interne du serveur coûte le tick où elle se produit, et le serveur continue. Au-delà de 10 en 10 secondes, il redémarre. Un joueur dont les messages en provoquent plusieurs est exclu.

Avec `crash_quarantine = true` (par défaut), le hook ou le timer qui a fait crasher ou geler le serveur est retiré après la reprise (tout de suite pour un gel, après le redémarrage pour un crash) et une ligne dans la console le nomme. Ceux qui ont été retirés sont listés dans `garrysmod/data/rusty_quarantine.txt` : supprimez une ligne pour autoriser de nouveau ce hook ou ce timer, par exemple après une mise à jour de l'addon.

## Mises à jour automatiques

Avec `auto_update = true`, le serveur vérifie la [dernière version publiée](https://github.com/Augaton/rusty-srcds/releases/latest) au démarrage et toutes les `check_minutes`. Une nouvelle version est téléchargée en arrière-plan puis installée dès que le serveur est vide (`restart_when_empty`) ou au prochain redémarrage. Votre `rusty.ini` est conservé et les nouvelles options y sont ajoutées.

Chaque version est signée. Avant d'installer une mise à jour, le serveur vérifie sa signature Ed25519, qui couvre le numéro de version et l'empreinte SHA-256 du paquet. Une mise à jour qui n'est pas signée par Rusty SRCDS, ou qui a été modifiée, est refusée.

### Venir de Lemni SRCDS

Installez la première version de Rusty SRCDS à la main : extrayez le zip dans le dossier de votre serveur. La mise à jour automatique de Lemni SRCDS ne l'installe pas, car les versions sont signées avec une autre clé.

Vos réglages sont conservés, et leur adresse de mise à jour est remplacée si elle pointe encore vers Lemni SRCDS. Tout ce qui porte un nom en `lemni` continue comme décrit ci-dessous.

### Les noms qui commençaient par `lemni`

Depuis la 1.3.12, les noms du serveur commencent par `rusty`. Il n'y a rien à changer dans votre configuration, vos addons ou vos modules binaires :

- `lemni.ini`, `cfg/lemni_permissions.txt`, `data/lemni` (les bans) et les autres fichiers du serveur sont renommés au premier démarrage. Si `rusty.ini` et `lemni.ini` sont tous les deux là, seul `rusty.ini` est lu.
- Les anciens noms des variables et des commandes de la console marchent toujours, dans la console, par rcon, dans les fichiers cfg, en Lua et dans les touches des joueurs : `lemni_perf` est `rusty_perf`. Comme avant, les valeurs du fichier ini l'emportent sur `cfg/server.cfg`.
- Pour les addons, la bibliothèque `lemni` est la bibliothèque `rusty`, `lemni_npc` est basée sur `rusty_npc`, et le hook `LemniVoiceMode` et la variable réseau `lemni_voice` continuent.
- Les modules binaires qui exportent `lemni_open` se chargent toujours. Le nouvel en-tête est `sdk/rusty_api.h`.
- Sous Linux, le programme est `rusty_srcds`. `lemni_srcds` est maintenant un petit script qui le lance.

Une version plus ancienne que la 1.3.12 ne connaît pas les nouveaux noms : avant d'y revenir, renommez `rusty.ini`, `data/rusty` et `cfg/rusty_permissions.txt` à la main.

## Plusieurs serveurs sur une même machine

Donnez à chaque serveur ses propres cœurs CPU avec `cpu_cores` :

```ini
[performance]
cpu_cores = 2,3
```

Le premier cœur de la liste fait tourner le thread principal du jeu, les autres font tourner le réseau et les threads auxiliaires. Les plages fonctionnent aussi : `cpu_cores = 4-7`.

## Pair à pair (P2P)

Comme le serveur dédié d'origine, Rusty SRCDS peut accueillir les joueurs via le réseau pair à pair de Steam. Les joueurs se connectent alors au Steam ID du serveur au lieu de son adresse IP, donc le serveur fonctionne derrière une box ou un pare-feu sans ouvrir de port.

Activez-le avec l'option de lancement `-p2p`, ou avec `p2p = true` dans la section `[general]` de `rusty.ini`. Une fois le serveur connecté à Steam, la console affiche la commande à utiliser :

```
------------------------ Steam P2P ------------------------
Run the following command in a client's console to connect:
         `connect p2p:90298587634253825`
-----------------------------------------------------------
```

- Le P2P a besoin de Steam, il ne fonctionne donc pas avec `sv_lan 1`.
- Les connexions par IP continuent de fonctionner en même temps.
- Une connexion anonyme donne un nouveau Steam ID au serveur à chaque démarrage. Utilisez `sv_setsteamaccount` avec un jeton de serveur de jeu pour garder la même adresse `p2p:`.
- `status` affiche `address : p2p:<steam id>` et les joueurs P2P ont `p2p:<steam id>` comme adresse.
- `p2p_enabled 0` refuse les nouveaux joueurs P2P. `p2p_force_reliable 1` envoie chaque paquet par le canal P2P fiable (utile sur une mauvaise connexion, au prix d'un peu de latence).

## Superadmins comme hôte

Sur un serveur dédié personne n'est l'hôte, donc `IsListenServerHost()` renvoie toujours false et les options réservées à l'hôte du menu NPCs (Disable Thinking, Ignore Players, Keep Corpses, etc.) restent grisées. C'est pareil sur le serveur d'origine.

Avec `superadmin_host = true` dans la section `[gameplay]` de `rusty.ini`, chaque superadmin compte comme l'hôte : `IsListenServerHost()` renvoie true pour lui sur le serveur et dans son jeu, et ces options du menu fonctionnent pour lui. Ses changements sont appliqués au serveur, sauf les réglages protégés comme `rcon_password` et `sv_password`. Les autres joueurs ne sont pas concernés. C'est désactivé par défaut, ce qui garde le comportement d'origine. La variable console `rusty_superadmin_host` le change pendant que le serveur tourne.

## Véhicules fluides

Avec `smooth_vehicles = true` (par défaut), les véhicules gardent les vitesses et les scripts du jeu d'origine mais sont plus agréables à conduire :

- La direction est plus réactive que celle d'origine, et l'angle de braquage diminue progressivement avec la vitesse.
- Les pneus accrochent davantage et perdent l'adhérence progressivement quand ils commencent à glisser, au lieu de décrocher d'un coup.
- Un contrôle de stabilité empêche les têtes-à-queue sans limiter le virage : le virage vient des pneus, la voiture s'inscrit naturellement dans les courbes.
- Les glissades au frein à main se rattrapent facilement, et la voiture reste droite quand vous ne tournez pas.
- L'accélérateur monte en un quart de seconde, les démarrages sont moins brusques.

Les scripts de véhicules, `Vehicle:SetVehicleParams`, `SetMaxThrottle`, `SetSteering` et les addons qui les utilisent continuent de fonctionner : le lissage s'applique par-dessus leurs valeurs.

Mettez `smooth_vehicles = false` pour la conduite exacte d'origine.

## Modules binaires

Les modules binaires (`lua/bin/gmsv_<nom>_win64.dll` sous Windows, `lua/bin/gmsv_<nom>_linux64.dll` sous Linux) se chargent avec `require` comme sur le serveur d'origine. Rusty SRCDS fournit les fonctions `lua_shared` et `tier0` utilisées par ces modules, sur les deux systèmes. Les modules 32 bits ne peuvent pas se charger dans le serveur 64 bits, utilisez donc les versions 64 bits de vos modules (par exemple `gmsv_mysqloo_linux64.dll`, pas `gmsv_mysqloo_linux.dll`).

Sous Linux, les modules qui cherchent eux-mêmes `lua_shared.so` par son chemin (par exemple le module wOS crypt) le trouvent aussi. Si un module binaire fait crasher le serveur, la console affiche le module et la fonction responsables.

## Authentification Steam

Les joueurs sont validés par Steam comme sur le serveur d'origine. Un joueur dont le ticket Steam est refusé, ou que Steam signale comme banni, connecté ailleurs ou ne possédant plus le jeu, est déconnecté. Un joueur n'est jamais expulsé simplement parce que Steam tarde à répondre, mais il attend sur l'écran de chargement : personne n'entre en jeu sous un Steam ID qui n'est pas confirmé.

Les joueurs sont refusés tant que le serveur n'est pas connecté à Steam, pour que personne ne puisse entrer avec un faux Steam ID pendant le démarrage ou quand Steam est en panne. Si Steam ne peut pas être chargé au démarrage, le serveur réessaie toutes les 60 secondes. Lancez le serveur avec `-insecure` pour laisser entrer les joueurs sans connexion Steam fonctionnelle (les tickets restent vérifiés quand Steam est disponible, VAC est désactivé), ou utilisez `sv_lan 1` pour un serveur LAN.

## Requêtes web

Comme sur le serveur officiel, `http.Fetch`, `http.Post` et `HTTP` ne peuvent pas joindre le serveur lui-même ni son réseau local (`127.0.0.1`, `192.168.x.x`...). Si un addon a besoin d'un programme de la même machine, un bot ou un panneau web par exemple, ajoutez l'option de lancement `-allowlocalhttp`.
