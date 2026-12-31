# Для разработчиков аддонов

[Rusty SRCDS](../README.ru.md) | [English](../addons.md) | [Français](../fr/addons.md)

Rusty SRCDS можно расширять без изменения исходного кода: из Lua через библиотеку `rusty` и из бинарных модулей через нативный API Rusty SRCDS. Оба существуют только на сервере, клиентам ничего не отправляется, кроме маленького файла [базы NPC](#база-npc), и ни один не дает доступа к паролям или к чему-либо вне процесса сервера.

## Lua API

| Функция | Описание |
| --- | --- |
| `rusty.Version()` | Версия Rusty SRCDS, например `"1.1.2"`. |
| `rusty.Website()` | `"https://github.com/Augaton/rusty-srcds"`. |
| `rusty.Info()` | Таблица с `version`, `map`, `tick`, `tickrate`, `curtime`, `uptime`, `players`, `maxplayers`, `entities` и `lua_memory_kb`. |
| `rusty.Traffic(ply)` | Таблица с `out_bytes`, `out_packets`, `in_bytes` и `in_packets`: все, что отправлено игроку и получено от него с момента подключения. |
| `rusty.SetStreaming(ent, distance)` | Дистанция стриминга для одной сущности: расстояние в юнитах отправляет ее только игрокам ближе этого (работает даже при выключенном `rusty_entity_streaming`), `-1` отправляет всегда, `0` возвращает настройку сервера. |
| `rusty.SetHibernation(ent, mode)` | `1` никогда не усыплять сущность, `2` всегда выполнять ее Think с интервалом гибернации, `0` вернуть настройку сервера. |
| `rusty.GetHibernation(ent)` | Текущий режим сущности (0, 1 или 2). |
| `rusty.SetClassHibernation(class, mode)` | То же, что `SetHibernation`, для всех сущностей класса, например `rusty.SetClassHibernation("npc_vj_zombie", 2)`. |
| `rusty.SetVoiceLevel(listener, talker, level)` | Задает, как `listener` слышит `talker`: `0` чисто, `1`-`5` все глуше, `6` не отправлять совсем, `nil` убирает переопределение. Работает с `acoustics` и без. |
| `rusty.GetVoiceLevel(listener, talker)` | Текущий уровень (переопределение или акустический результат). |
| `rusty.SetVoiceMode(ply, mode)` / `rusty.GetVoiceMode(ply)` | `"whisper"` (шепот), `"talk"` (речь) или `"shout"` (крик): как далеко слышен голос игрока, когда включен `rusty_voice_distance`. |
| `rusty.SetVoiceRange(ply, units)` | Дальность голоса этого игрока независимо от режима. `nil` возвращает дальность режима. |
| `rusty.SetVoiceEffect(ply, effect)` | Меняет голос игрока для всех: `"radio"`, `"megaphone"`, `"robot"` или `"mask"` (маска), `nil` убирает эффект. Работает с `rusty_voice_distance` и без. |
| `rusty.SetVoicePitch(ply, semitones)` | Делает голос игрока ниже (до `-12` полутонов) или выше (до `12`), `0` возвращает его собственный. Работает с `rusty_voice_distance` и без. |
| `rusty.AcousticLoss(a, b)` | Акустические потери в dB между двумя позициями, игроками или сущностями. |
| `rusty.IsIndoors(ply)` | `true`, когда игрок внутри здания (при включенной акустике). |
| `rusty.GetSetting(name)` / `rusty.SetSetting(name, value)` / `rusty.Settings()` | Чтение и изменение опций Rusty SRCDS (`backdoor_guard`, `anti_esp`, `net_ratelimit`, `rusty_acoustics` и другие переменные Rusty SRCDS). Стоковые переменные и пароли запрещены. |
| `rusty.SetNetLimit(name, limit)` | Добавляет, меняет или убирает (`nil`) лимит одного net сообщения в `net_ratelimit_overrides`. Применяется на следующем тике. |
| `rusty.ScanBackdoors()` | Запускает `check_backdoors`. |
| `rusty.Profile(kind, action)` | Запускает профайлер: `kind` это `"lua"`, `"net"` или `"leak"`, `action` это `"on"`, `"off"`, `"report"` или `"reset"`. |

```lua
hook.Add("PlayerSay", "radio", function(ply, text)
    if text == "/radio" then
        for _, other in ipairs(player.GetHumans()) do
            if other ~= ply then rusty.SetVoiceLevel(other, ply, 0) end
        end
    end
end)
```

## База NPC

`rusty_npc` — база для NPC ваших аддонов вместо VJ Base или `base_ai`. Аддон описывает NPC, а остальное делает сервер кодом NPC из Half-Life 2: видит, ходит, атакует и проигрывает анимации. Код Lua аддона выполняется только по событиям, поэтому NPC обходится намного дешевле: 120 сражающихся существ занимают 9% ядра процессора, а с VJ Base на том же сервере — 32% ([измерение](../../benchmark/linux.md#npc-base-134)).

```lua
-- lua/entities/npc_my_zombie.lua
AddCSLuaFile()
ENT.Base = "rusty_npc"
ENT.PrintName = "My zombie"
ENT.Model = "models/zombie/classic.mdl"
ENT.HP = 200
ENT.Melee = { Range = 60, Damage = 20, Cooldown = 1, HitSound = "Zombie.AttackHit" }
ENT.Ranged = { Class = "hunter_flechette", Range = 1200, Burst = 8, Speed = 2000 }
ENT.Sounds = { Idle = "Zombie.Idle", Alert = "Zombie.Alert", Pain = "Zombie.Pain", Death = "Zombie.Die" }

function ENT:OnAttack(enemy, ranged)
    if not ranged then enemy:Ignite(3) end
end

list.Set("NPC", "npc_my_zombie", { Name = ENT.PrintName, Class = "npc_my_zombie", Category = "My addon" })
```

| Поле | По умолчанию | Описание |
| --- | --- | --- |
| `Model`, `HP`, `Hull` | обычный зомби, `100`, `HULL_HUMAN` | Тело. |
| `NPCClass` | `CLASS_ZOMBIE` | Определяет, кто его враги. `AddRelationship` и `AddEntityRelationship` тоже работают. |
| `SightDistance`, `BloodColor` | `2048`, `BLOOD_COLOR_RED` | |
| `Melee` | нет | `Range` (расстояние между телами, `50`, не меньше `25`), `Damage` (`10`), `Cooldown` (`0.5`), `DamageType` (`DMG_SLASH`), `HitTime` (момент удара в анимации, от 0 до 1, `0.4`), `Act`, `Sound`, `HitSound`, `MissSound`. |
| `Ranged` | нет | `Class` (создаваемый снаряд; без него NPC стреляет пулями с уроном `Damage`, `10`), `Range` (`1000`), `Burst` (`1`), `Delay` между выстрелами (`0.1`), `Cooldown` между очередями (`2`), `Speed` снаряда (`1000`), `Spread` в градусах (`2`), `Act`, `Sound`. |
| `Sounds` | нет | `Idle`, `Alert`, `Pain`, `Death`. Звук — это имя или список имен для выбора. |

| Событие | Когда |
| --- | --- |
| `ENT:OnNewEnemy(enemy)` | Появился новый враг. |
| `ENT:OnAttack(enemy, ranged)` | Удар достигает цели или вылетает выстрел. `return true` заменяет его вашим кодом. |
| `ENT:OnTakeDamage(dmg)` | Перед потерей здоровья. Измените `dmg` или верните `true`, чтобы не получить урон. |
| `ENT:OnDeath(dmg)` | Он умирает. `return true` не оставляет тела. |

NPC без атак убегает от врагов. Устанавливать ничего не нужно: игроки получают базу с сервера. Аддон, который ее использует, не работает на обычном сервере.

## Нативный API для бинарных модулей

Бинарный модуль (`gmsv_<имя>_win64.dll` или `gmsv_<имя>_linux64.dll`), который экспортирует `rusty_open`, получает таблицу API Rusty SRCDS при загрузке, до `gmod13_open`. Тот же модуль продолжает работать на стоковом сервере, где `rusty_open` просто никогда не вызывается. Подключите [`sdk/rusty_api.h`](../../sdk/rusty_api.h):

```c
#include "rusty_api.h"

static const RustyApi *L;
static unsigned long long ticks;

static void on_tick(void *user) { ticks++; }

static void on_status(int argc, const char *const *argv, void *user) {
    RustyServerInfo info;
    char text[128];
    if (L->server_info(&info) == RUSTY_OK) {
        snprintf(text, sizeof text, "tick %llu, %d/%d players, %d entities\n", info.tick, info.players, info.max_players, info.entities);
        L->print(text);
    }
}

static void on_voice(int talker, float *pcm, int samples, int rate, void *user) {
    for (int i = 0; i < samples; i++) pcm[i] *= 0.8f;
}

RUSTY_EXPORT int rusty_open(const RustyApi *api) {
    if (api->version < RUSTY_API_VERSION || api->size < sizeof(RustyApi)) return -1;
    L = api;
    L->register_tick(on_tick, 0);
    L->register_command("mymodule_status", "Prints server status", on_status, 0);
    L->voice_set_hook(on_voice, 0);
    return 0;
}
```

| Функция | Описание |
| --- | --- |
| `version_string()` | Версия Rusty SRCDS. |
| `print(text)` | Печать в консоль сервера. |
| `server_info(out)` | Тик, curtime, интервал тика, число игроков и сущностей. |
| `cvar_get(name, buf, len)` / `cvar_set(name, value)` | Чтение и запись консольных переменных. `rcon_password`, `sv_password` и токен аккаунта Steam запрещены (`RUSTY_ERR_DENIED`). |
| `ent_exists(index)`, `ent_serial(index)`, `ent_class(index, buf, len)` | Проверки сущностей. Храните serial вместе с индексом, чтобы заметить повторное использование слота. |
| `ent_count()`, `ent_list(out, max)` | Число и индексы сущностей. |
| `ent_get(index, key, out)` / `ent_set(index, key, value)` | Чтение и запись любого значения движка у сущности через типизированный `RustyValue`. Ключи: `origin`, `angles`, `velocity`, `health`, `model`, любая сетевая переменная как `prop:<имя>` (например `prop:m_iHealth`), физика (`phys_vel`, `phys_angvel`, `phys_mass`, `phys_motion`, `phys_collide`, `phys_gravity`, `phys_damping`, `phys_inertia`, `phys_material`, `phys_asleep`, `phys_wake`, `phys_sleep`, `phys_impulse`, `phys_torque` и другие) и транспорт (`veh_speed`, `veh_throttle`, `veh_steering`, `veh_engine`, `veh_gear`, `veh_rpm` и другие). Для строкового результата передайте свой буфер в `s` и `s_len`. |
| `trace(start, end, mask, ignore_entity, out)` | Трассировка по миру и сущностям (`mask 0` = твердое). |
| `player_traffic(player_index, out4)` | Байты и пакеты, отправленные и полученные для игрока. |
| `register_tick(fn, user)` / `unregister_tick(fn, user)` | Вызывается раз в тик сервера в главном потоке, после Lua. Пока пустой сервер спит (`sv_hibernate_think 0`), тиков нет. |
| `register_command(name, help, fn, user)` | Добавляет консольную команду (буквы, цифры и `_`; существующие имена запрещены). |
| `set_stream_policy(index, distance)` | То же, что `rusty.SetStreaming`. |
| `set_hibernation(index, mode)` | То же, что `rusty.SetHibernation`. |
| `acoustic_loss(a, b, out_db)` | Акустические потери в dB между двумя позициями. |
| `voice_set_level(listener, talker, level)` / `voice_get_level(listener, talker)` | То же, что функции Lua (`level -1` убирает переопределение). |
| `voice_set_hook(fn, user)` | Получает декодированный звук каждого говорящего (моно float 16 кГц, кадры по 20 мс) и может изменять его на месте перед отправкой. Работает в голосовом потоке: должен быть быстрым и не должен вызывать другие функции API. `NULL` убирает хук. |

Правила:

- Каждая функция возвращает `RUSTY_OK` (0) или отрицательную ошибку: `RUSTY_ERR_ARG` (неверный аргумент), `RUSTY_ERR_THREAD` (вызов не из главного потока), `RUSTY_ERR_NOT_FOUND`, `RUSTY_ERR_DENIED`, `RUSTY_ERR_BUFFER` (строка обрезана по размеру буфера), `RUSTY_ERR_UNAVAILABLE`. Функции, читающие текст, при успехе возвращают длину.
- Вызывайте API только из главного потока: из `rusty_open`, из своих функций Lua, из колбэков тика и команд. Голосовой хук единственный колбэк в другом потоке.
- Каждый переданный указатель и индекс проверяется, внутренние указатели никогда не возвращаются, поэтому неверный вызов возвращает ошибку, а не портит сервер. Таблица `RustyApi` действительна все время работы процесса.
- Новые функции добавляются только в конец `RustyApi`, а `version` увеличивается. Проверяйте `version` и `size` в `rusty_open` перед использованием новых функций.
