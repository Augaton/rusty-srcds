# Sécurité

[Rusty SRCDS](../README.fr.md) | [English](../security.md) | [Русский](../ru/security.md)

## Détection de backdoors

`check_backdoors` tourne en arrière plan (le serveur continue normalement) et cherche partout où du code peut se cacher :

- chaque dossier d'addon et chaque `.gma` de `garrysmod/addons`
- les addons workshop téléchargés (`garrysmod/cache/workshop` et le cache workshop de Steam)
- `garrysmod/lua`, `garrysmod/gamemodes`, `garrysmod/data`, `garrysmod/cfg`
- tous les fichiers de contenu : modèles, matériaux, sons, maps, particules et ressources, en vrac ou dans des `.gma`

Il cherche :

- du code téléchargé depuis internet puis exécuté (`http.Fetch` ou `HTTP` avec `RunString` ou `CompileString`)
- du code reçu des joueurs puis exécuté (`net.Read*` avec `RunString` ou `CompileString`)
- du code décodé, décompressé ou lu depuis un fichier puis exécuté
- les net messages de backdoors connues et les panels de backdoors connus
- l'accès à `rcon_password` ou à `cfg/server.cfg`
- des SteamID écrits en dur qui reçoivent superadmin
- du code obfusqué : chaînes échappées, longues suites `string.char(...)` et accès `_G[...]` encodés, décodés pour montrer ce qu'ils cachent
- du Lua caché dans des fichiers de contenu (un `.vtf`, `.mdl`, `.txt` etc. qui contient du Lua qui exécute des chaînes) et des fichiers `.lua` cachés dans les dossiers de contenu
- des commandes console venant du réseau, des changements de `sv_allowcslua`, des webhooks Discord et des sites de paste
- les modules binaires de `lua/bin`, listés pour que vous vérifiiez que chacun est de confiance
- les noms et le code construits à l'exécution pour échapper aux scanners : `"Run" .. "String"`, `string.char`, `string.reverse`, `("..."):reverse()`, `string.format`, `table.concat`, chaînes échappées, tables de nombres et contenus `util.Base64Decode` / `util.Decompress` sont évalués, et le code décodé est analysé à nouveau comme du Lua
- les globales atteintes via `_G[...]`, `getfenv()[...]` ou `rawget(_G, ...)` avec un nom construit
- le flux de données dans chaque fichier : les valeurs de `net.Read*`, des callbacks `http.Fetch` / `http.Post` / `HTTP` (y compris les fonctions callback nommées), de `sql.Query` et de `file.Read` sont suivies à travers les variables, les alias (`local R = RunString`), les valeurs de retour des fonctions, `pcall` et `xpcall` jusqu'à `RunString`, `CompileString`, `RunStringEx` ou une commande console
- `garrysmod/sv.db` et `garrysmod/cl.db`, où certaines backdoors stockent leur code

La console affiche un résumé et le rapport complet est enregistré dans `garrysmod/data/lemni_backdoor_report.txt`. Les résultats sont classés en high (très probablement malveillant), medium (suspect, à relire) et low (information). Un résultat est une correspondance de motif, pas une preuve : ouvrez le fichier et lisez le code avant de supprimer quoi que ce soit. Les correspondances dans les commentaires Lua sont ignorées.

Le Lua est lu avec un vrai tokenizer Lua et GLua, donc les commentaires (`--`, `--[[ ]]`, `//`, `/* */`) et les chaînes sont distingués exactement : du code placé après une chaîne `"--"` ou dans de faux marqueurs de commentaire est quand même analysé.

## Garde anti backdoor en temps réel

Un scanner ne voit que le code présent sur le disque. Beaucoup de backdoors téléchargent leur vrai code au démarrage du serveur (une première étape récupère une deuxième étape depuis un panel). `backdoor_guard` (`backdoor_guard = 1` dans `lemni.ini`, activé par défaut) surveille cela en temps réel : chaque chaîne qui vient d'un net message (`net.ReadString`, `net.ReadData`, aussi après `util.Decompress` ou `util.Base64Decode`) ou d'une réponse HTTP (`http.Fetch`, `http.Post`, `HTTP`) est mémorisée. Quand une telle chaîne, ou du code qui la contient, atteint `RunString`, `CompileString`, `RunStringEx`, `RunConsoleCommand` ou `game.ConsoleCommand`, le serveur affiche :

```
[backdoor_guard] detected RunString with code from HTTP https://example.com/stage2.php at addons/someaddon/lua/autorun/server/init.lua:12: <premiers caractères du code>
```

Pour les net messages il affiche le nom du message et le joueur qui l'a envoyé. Chaque avertissement est aussi ajouté à `garrysmod/data/lemni_backdoor_guard.txt`. Avec `backdoor_guard 2` l'appel est en plus bloqué (`RunString` et `CompileString` font comme si le code ne compilait pas, les commandes console ne sont pas exécutées). Certains addons payants chargent leur code par HTTP volontairement (loaders DRM) : vérifiez le journal avant de passer à `2`. La garde ne coûte rien de mesurable et peut être changée en direct.

## Limites de net messages

Un client peut inonder un serveur de net messages, pour le faire planter ou pour abuser d'un addon qui fait beaucoup de travail par message. `net_ratelimit` limite le nombre de net messages que chaque joueur peut envoyer par seconde et `net_ratelimit_bytes` le nombre d'octets. La vérification se fait en Rust à l'arrivée du message, avant les callbacks `net.Receive`, donc un message ignoré ne coûte presque rien. Un message peut avoir sa propre limite avec `net_ratelimit_overrides`, même si les limites globales sont désactivées :

```ini
[security]
net_ratelimit = 200
net_ratelimit_bytes = 65536
net_ratelimit_overrides = DarkRP_spawnProp:5, ulx_cmd:10
```

Quand un joueur dépasse, la console affiche le joueur, le message et combien ont été ignorés. Les trois options sont désactivées par défaut.

## Permissions des addons

`addon_permissions` contrôle quels addons peuvent faire des requêtes web (`http.Fetch`, `http.Post`, `HTTP`) et écrire ou supprimer des fichiers (`file.Write`, `file.Append`, `file.Delete`, `file.Rename`, `file.CreateDir` et `file.Open` en écriture). Chaque appel est attribué à l'addon dont le code l'a fait, addons en dossier comme addons workshop `.gma`. Les fichiers Lua isolés, les gamemodes et le jeu de base sont toujours autorisés.

1. Mettez `addon_permissions = 1` et jouez normalement un moment. Chaque accès est écrit une fois dans `garrysmod/data/lemni_permissions_log.txt` avec une ligne suggérée.
2. Copiez les lignes que vous acceptez dans `garrysmod/cfg/lemni_permissions.txt`.
3. Mettez `addon_permissions = 2`. Tout le reste est bloqué : les requêtes web échouent avec l'erreur `blocked by addon_permissions` et les écritures de fichiers ne renvoient rien.

```
; <addon> http=<hôtes> file=<write|none>
; hôtes séparés par des virgules, * autorise tous les hôtes, .exemple.com autorise exemple.com et ses sous-domaines
lvs_base http=raw.githubusercontent.com
darkrpmodification http=none file=write
monaddon http=api.exemple.com,.steampowered.com file=write
* http=none file=none
```

La ligne `*` s'applique aux addons qui n'ont pas leur propre ligne. Le fichier est rechargé automatiquement quand il change.

## Vol du Lua côté client (expérimental)

Les joueurs peuvent copier le Lua client et partagé que le serveur leur envoie. Avec `lua_rename_locals = true`, les fichiers des addons et des gamemodes personnalisés sont envoyés sans commentaires et avec leurs variables locales renommées. Ils deviennent difficiles à lire et à réutiliser. **Cela n'empêche pas le vol** : un client doit recevoir le code pour l'exécuter, donc gardez les prix, les vérifications, les clés d'API et les webhooks dans des fichiers côté serveur.

Cette option est expérimentale et désactivée par défaut :

- Chaque fichier renommé est compilé et doit donner le même bytecode que l'original. Sinon, il est envoyé tel quel, et la console dit combien il y en a. `verbose = true` dans `[console]` donne leurs noms.
- Les noms des fonctions, des paramètres, des variables globales et des champs de tables ne changent pas, les chaînes non plus. Les numéros de ligne des erreurs restent justes, mais une erreur comme `attempt to index local 'x'` affiche le nouveau nom.
- Un addon qui cherche des variables locales par leur nom côté client, avec `debug.getlocal` ou `debug.getupvalue`, ne les trouve pas. Si un addon se comporte mal chez les joueurs, désactivez d'abord cette option.
- Les fichiers placés directement dans `garrysmod/lua` et ceux du jeu ne sont pas modifiés.

Elle s'applique au démarrage de la map.
