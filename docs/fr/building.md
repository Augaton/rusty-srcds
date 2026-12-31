# Compiler depuis les sources

[Rusty SRCDS](../README.fr.md) | [English](../building.md) | [Русский](../ru/building.md)

## Windows

1. Installez la [toolchain Rust](https://rustup.rs/) (stable, `x86_64-pc-windows-msvc`) et les Visual Studio Build Tools avec la charge de travail "Développement Desktop en C++".
2. Ouvrez un terminal dans le dossier du dépôt et compilez :

```sh
cargo build --profile dist -p lemni
```

3. Le serveur est `target/dist/lemni.exe`. Copiez-le dans le dossier de votre serveur sous le nom `srcds_win64.exe` (et `srcds.exe` si vous l'utilisez).

Si la compilation de LuaJIT échoue avec une erreur "commande introuvable" dans PowerShell, videz la variable d'environnement `NoDefaultCurrentDirectoryInExePath` pour ce terminal et relancez.

## Linux

1. Installez les outils de compilation et la toolchain Rust :

```sh
sudo apt install build-essential pkg-config git curl
curl https://sh.rustup.rs -sSf | sh
```

2. Compilez dans le dossier du dépôt :

```sh
cargo build --profile dist -p lemni
```

3. Le serveur est `target/dist/lemni`. Copiez-le dans le dossier de votre serveur sous le nom `rusty_srcds`, avec `dist/linux/srcds_run` et `dist/linux/srcds_run_x64`, et rendez-les exécutables (`chmod +x rusty_srcds srcds_run srcds_run_x64`).

## Compiler la version Linux depuis Windows

Le paquet Linux publié est compilé avec `cargo-zigbuild` pour glibc 2.17, il fonctionne donc sur les anciennes comme sur les nouvelles distributions. La même compilation marche depuis Windows :

1. Installez `zig` (par exemple `pip install ziglang`) et `cargo install cargo-zigbuild`.
2. Vérifiez qu'un `make` est dans le `PATH` (MSYS2 `C:/msys64/usr/bin` convient).
3. Compilez :

```sh
rustup target add x86_64-unknown-linux-gnu
set LUAJIT_XCFLAGS=-DLUAJIT_UNWIND_EXTERNAL
cargo zigbuild --profile dist -p lemni --target x86_64-unknown-linux-gnu.2.17
```

## Paquets de version

`python dist/package.py release` compile les deux systèmes et produit `windows.zip`, `linux.zip` et `version.txt` (il fait la compilation Linux ci-dessus à votre place). Définissez `RUSTY_SIGNING_KEY` vers un fichier de clé pour signer les paquets (`windows.zip.sig`, `linux.zip.sig`). L'outil de signature se trouve dans `tools/sign` (`lemni-sign keygen`, `lemni-sign sign`). Les serveurs n'installent que les paquets signés avec la clé dont la partie publique est `RELEASE_PUBLIC_KEY` dans `server/src/updater.rs`.

Le compilateur produit un serveur qui consomme environ 8 % de temps processeur en moins quand il sait ce qu'exécute un serveur chargé. `python dist/pgo.py server.profdata <dossier>` l'enregistre : il compile un serveur qui compte ce qu'il exécute, télécharge le contenu du jeu dans le dossier et joue une scène avec 40 joueurs pendant 90 secondes. Compilez ensuite avec `RUSTY_PGO_PROFILE=server.profdata python dist/package.py release`. Un profil ne vaut que pour les sources avec lesquelles il a été enregistré. Il faut `rustup component add llvm-tools`, et chaque système enregistre le sien.

Les versions sont publiées par GitHub Actions ([release.yml](../../.github/workflows/release.yml)). Changez la version dans `Cargo.toml`, écrivez `patch-notes/X.Y.Z.md`, puis poussez le tag `vX.Y.Z` : les deux systèmes enregistrent un profil, puis ils sont compilés, testés, signés avec le secret `RELEASE_SIGNING_KEY` et publiés. Les serveurs avec `auto_update = true` installent alors la nouvelle version.

Certains tests et exemples ont besoin des fichiers du jeu Garry's Mod. Ils les lisent depuis un dossier `garrysmod` relatif, ou depuis la variable d'environnement `GMOD_DIR` quand elle est prise en charge.

## Organisation du projet

| Chemin | Contenu |
| --- | --- |
| `server/` | L'exécutable du serveur : réseau, boucle de jeu, entités, joueurs, véhicules, liaison avec la physique, configuration, mises à jour. |
| `crates/gmod/` | Runtime Lua et API de Garry's Mod. |
| `crates/glua/` | Traduction de la syntaxe GLua et minifieur du Lua côté client. |
| `crates/physics/` | Monde physique, véhicules, ragdolls et ombres physiques des joueurs. |
| `crates/movement/` | Déplacement des joueurs, identique au game movement de Source. |
| `crates/proto/`, `crates/netchan/`, `crates/bitbuf/` | Protocole réseau Source et net channel. |
| `crates/sendtable/`, `crates/stringtable/`, `crates/world/` | État réseau des entités. |
| `crates/bsp/`, `crates/mdl/`, `crates/vfs/` | Maps, modèles et système de fichiers du jeu. |
| `crates/nav/`, `crates/ainet/` | Navmeshes et graphes de nœuds de l'IA. |
| `crates/steam/`, `crates/steamcontent/` | API serveur Steam et téléchargements Workshop. |
| `crates/a2s/`, `crates/cvar/`, `crates/soundscript/`, `crates/scene/`, `crates/tempent/` | Requêtes serveur, variables console, sons, scènes, entités temporaires. |
| `vendor/` | Copies modifiées de LuaJIT et mlua. |
| `data/` | Données de référence utilisées à la compilation. |
| `dist/` | Scripts de packaging, scripts de lancement Linux, licences tierces. |
| `tools/` | Outils de développement (client de test, proxy de protocole, module de test). |
| `patch-notes/` | Notes de chaque version. |
