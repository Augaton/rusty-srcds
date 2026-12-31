# Сборка из исходников

[Rusty SRCDS](../README.ru.md) | [English](../building.md) | [Français](../fr/building.md)

## Windows

1. Установите [Rust](https://rustup.rs/) (stable, `x86_64-pc-windows-msvc`) и Visual Studio Build Tools с набором "Разработка классических приложений на C++".
2. Откройте терминал в папке репозитория и соберите:

```sh
cargo build --profile dist -p lemni
```

3. Сервер находится в `target/dist/lemni.exe`. Скопируйте его в папку сервера как `srcds_win64.exe` (и `srcds.exe`, если вы его используете).

Если сборка LuaJIT в PowerShell падает с ошибкой "команда не найдена", очистите переменную окружения `NoDefaultCurrentDirectoryInExePath` в этом терминале и соберите снова.

## Linux

1. Установите инструменты сборки и Rust:

```sh
sudo apt install build-essential pkg-config git curl
curl https://sh.rustup.rs -sSf | sh
```

2. Соберите в папке репозитория:

```sh
cargo build --profile dist -p lemni
```

3. Сервер находится в `target/dist/lemni`. Скопируйте его в папку сервера как `rusty_srcds` вместе с `dist/linux/srcds_run` и `dist/linux/srcds_run_x64` и сделайте их исполняемыми (`chmod +x rusty_srcds srcds_run srcds_run_x64`).

## Сборка версии для Linux из Windows

Опубликованный пакет для Linux собирается с помощью `cargo-zigbuild` под glibc 2.17, поэтому работает и на старых, и на новых дистрибутивах. Из Windows можно собрать так же:

1. Установите `zig` (например, `pip install ziglang`) и `cargo install cargo-zigbuild`.
2. Убедитесь, что `make` есть в `PATH` (подойдёт MSYS2 `C:/msys64/usr/bin`).
3. Соберите:

```sh
rustup target add x86_64-unknown-linux-gnu
set LUAJIT_XCFLAGS=-DLUAJIT_UNWIND_EXTERNAL
cargo zigbuild --profile dist -p lemni --target x86_64-unknown-linux-gnu.2.17
```

## Пакеты релиза

`python dist/package.py release` собирает обе системы и создаёт `windows.zip`, `linux.zip` и `version.txt` (сборку для Linux, описанную выше, он делает сам). Укажите в `RUSTY_SIGNING_KEY` путь к файлу ключа, чтобы подписать пакеты (`windows.zip.sig`, `linux.zip.sig`). Инструмент подписи находится в `tools/sign` (`lemni-sign keygen`, `lemni-sign sign`). Серверы устанавливают только пакеты, подписанные ключом, открытая часть которого указана как `RELEASE_PUBLIC_KEY` в `server/src/updater.rs`.

Компилятор создаёт сервер, который тратит примерно на 8 % меньше процессорного времени, если знает, что выполняет загруженный сервер. `python dist/pgo.py server.profdata <папка>` записывает это: он собирает сервер, который считает выполняемый код, скачивает содержимое игры в папку и 90 секунд проигрывает сцену с 40 игроками. Затем соберите сервер командой `RUSTY_PGO_PROFILE=server.profdata python dist/package.py release`. Профиль подходит только к тем исходникам, с которыми он записан. Нужен `rustup component add llvm-tools`, и каждая система записывает свой профиль.

Версии публикует GitHub Actions ([release.yml](../../.github/workflows/release.yml)). Измените версию в `Cargo.toml`, напишите `patch-notes/X.Y.Z.md` и отправьте тег `vX.Y.Z`: обе системы записывают профиль, затем собираются, тестируются, подписываются секретом `RELEASE_SIGNING_KEY` и публикуются. Серверы с `auto_update = true` устанавливают новую версию оттуда.

Некоторым тестам и примерам нужны файлы игры Garry's Mod. Они берут их из относительной папки `garrysmod` или из переменной окружения `GMOD_DIR`, где это поддерживается.

## Структура проекта

| Путь | Содержимое |
| --- | --- |
| `server/` | Исполняемый файл сервера: сеть, игровой цикл, сущности, игроки, машины, связка с физикой, настройки, обновления. |
| `crates/gmod/` | Lua-среда и API Garry's Mod. |
| `crates/glua/` | Преобразование синтаксиса GLua и минификатор клиентского Lua. |
| `crates/physics/` | Физический мир, машины, рэгдоллы и физические тени игроков. |
| `crates/movement/` | Движение игроков, идентичное game movement в Source. |
| `crates/proto/`, `crates/netchan/`, `crates/bitbuf/` | Сетевой протокол Source и net channel. |
| `crates/sendtable/`, `crates/stringtable/`, `crates/world/` | Сетевое состояние сущностей. |
| `crates/bsp/`, `crates/mdl/`, `crates/vfs/` | Карты, модели и файловая система игры. |
| `crates/nav/`, `crates/ainet/` | Навигационные сетки и графы узлов ИИ. |
| `crates/steam/`, `crates/steamcontent/` | Серверный API Steam и загрузки из Workshop. |
| `crates/a2s/`, `crates/cvar/`, `crates/soundscript/`, `crates/scene/`, `crates/tempent/` | Запросы к серверу, консольные переменные, звуки, сцены, временные сущности. |
| `vendor/` | Изменённые копии LuaJIT и mlua. |
| `data/` | Справочные данные, используемые при сборке. |
| `dist/` | Скрипты упаковки, скрипты запуска для Linux, сторонние лицензии. |
| `tools/` | Инструменты разработки (тестовый клиент, прокси протокола, тестовый модуль). |
| `patch-notes/` | Список изменений каждой версии. |
