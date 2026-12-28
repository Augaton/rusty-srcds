# Для разработчиков аддонов

[Rusty SRCDS](../README.ru.md) | [English](../addons.md) | [Français](../fr/addons.md)

Rusty SRCDS можно расширять без изменения исходного кода: из Lua через библиотеку `lemni` и из бинарных модулей через нативный API Rusty SRCDS. Оба существуют только на сервере, клиентам ничего не отправляется, кроме маленького файла [базы NPC](#база-npc), и ни один не дает доступа к паролям или к чему-либо вне процесса сервера.

## Lua API

| Функция | Описание |
| --- | --- |
| `lemni.Version()` | Версия Rusty SRCDS, например `"1.1.2"`. |
| `lemni.Website()` | `"https://github.com/Augaton/rusty-srcds"`. |
| `lemni.Info()` | Таблица с `version`, `map`, `tick`, `tickrate`, `curtime`, `uptime`, `players`, `maxplayers`, `entities` и `lua_memory_kb`. |
| `lemni.Traffic(ply)` | Таблица с `out_bytes`, `out_packets`, `in_bytes` и `in_packets`: все, что отправлено игроку и получено от него с момента подключения. |
| `lemni.SetStreaming(ent, distance)` | Дистанция стриминга для одной сущности: расстояние в юнитах отправляет ее только игрокам ближе этого (работает даже при выключенном `lemni_entity_streaming`), `-1` отправляет всегда, `0` возвращает настройку сервера. |
| `lemni.SetHibernation(ent, mode)` | `1` никогда не усыплять сущность, `2` всегда выполнять ее Think с интервалом гибернации, `0` вернуть настройку сервера. |
| `lemni.GetHibernation(ent)` | Текущий режим сущности (0, 1 или 2). |
| `lemni.SetClassHibernation(class, mode)` | То же, что `SetHibernation`, для всех сущностей класса, например `lemni.SetClassHibernation("npc_vj_zombie", 2)`. |
| `lemni.SetVoiceLevel(listener, talker, level)` | Задает, как `listener` слышит `talker`: `0` чисто, `1`-`5` все глуше, `6` не отправлять совсем, `nil` убирает переопределение. Работает с `acoustics` и без. |
| `lemni.GetVoiceLevel(listener, talker)` | Текущий уровень (переопределение или акустический результат). |
| `lemni.SetVoiceMode(ply, mode)` / `lemni.GetVoiceMode(ply)` | `"whisper"` (шепот), `"talk"` (речь) или `"shout"` (крик): как далеко слышен голос игрока, когда включен `lemni_voice_distance`. |
| `lemni.SetVoiceRange(ply, units)` | Дальность голоса этого игрока независимо от режима. `nil` возвращает дальность режима. |
| `lemni.SetVoiceEffect(ply, effect)` | Меняет голос игрока для всех: `"radio"`, `"megaphone"`, `"robot"` или `"mask"` (маска), `nil` убирает эффект. Работает с `lemni_voice_distance` и без. |
| `lemni.SetVoicePitch(ply, semitones)` | Делает голос игрока ниже (до `-12` полутонов) или выше (до `12`), `0` возвращает его собственный. Работает с `lemni_voice_distance` и без. |
| `lemni.AcousticLoss(a, b)` | Акустические потери в dB между двумя позициями, игроками или сущностями. |
| `lemni.IsIndoors(ply)` | `true`, когда игрок внутри здания (при включенной акустике). |
| `lemni.GetSetting(name)` / `lemni.SetSetting(name, value)` / `lemni.Settings()` | Чтение и изменение опций Rusty SRCDS (`backdoor_guard`, `anti_esp`, `net_ratelimit`, `lemni_acoustics` и другие переменные Rusty SRCDS). Стоковые переменные и пароли запрещены. |
| `lemni.SetNetLimit(name, limit)` | Добавляет, меняет или убирает (`nil`) лимит одного net сообщения в `net_ratelimit_overrides`. Применяется на следующем тике. |
| `lemni.ScanBackdoors()` | Запускает `check_backdoors`. |
| `lemni.Profile(kind, action)` | Запускает профайлер: `kind` это `"lua"`, `"net"` или `"leak"`, `action` это `"on"`, `"off"`, `"report"` или `"reset"`. |

```lua
hook.Add("PlayerSay", "radio", function(ply, text)
    if text == "/radio" then
        for _, other in ipairs(player.GetHumans()) do
            if other ~= ply then lemni.SetVoiceLevel(other, ply, 0) end
        end
    end
end)
```

## База NPC

`lemni_npc` — база для NPC ваших аддонов вместо VJ Base или `base_ai`. Аддон описывает NPC, а остальное делает сервер кодом NPC из Half-Life 2: видит, ходит, атакует и проигрывает анимации. Код Lua аддона выполняется только по событиям, поэтому NPC обходится намного дешевле: 120 сражающихся существ занимают 14% ядра процессора, а с VJ Base на том же сервере — 47% ([измерение](../../benchmark/linux.md#npc-base-134)).

```lua
-- lua/entities/npc_my_zombie.lua
AddCSLuaFile()
ENT.Base = "lemni_npc"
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

Бинарный модуль (`gmsv_<имя>_win64.dll` или `gmsv_<имя>_linux64.dll`), который экспортирует `lemni_open`, получает таблицу API Rusty SRCDS при загрузке, до `gmod13_open`. Тот же модуль продолжает работать на стоковом сервере, где `lemni_open` просто никогда не вызывается. Подключите [`sdk/lemni_api.h`](../../sdk/lemni_api.h):

```c
#include "lemni_api.h"

static const LemniApi *L;
static unsigned long long ticks;

static void on_tick(void *user) { ticks++; }

static void on_status(int argc, const char *const *argv, void *user) {
    LemniServerInfo info;
    char text[128];
    if (L->server_info(&info) == LEMNI_OK) {
        snprintf(text, sizeof text, "tick %llu, %d/%d players, %d entities\n", info.tick, info.players, info.max_players, info.entities);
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
| `cvar_get(name, buf, len)` / `cvar_set(name, value)` | Чтение и запись консольных переменных. `rcon_password`, `sv_password` и токен аккаунта Steam запрещены (`LEMNI_ERR_DENIED`). |
| `ent_exists(index)`, `ent_serial(index)`, `ent_class(index, buf, len)` | Проверки сущностей. Храните serial вместе с индексом, чтобы заметить повторное использование слота. |
| `ent_count()`, `ent_list(out, max)` | Число и индексы сущностей. |
| `ent_get(index, key, out)` / `ent_set(index, key, value)` | Чтение и запись любого значения движка у сущности через типизированный `LemniValue`. Ключи: `origin`, `angles`, `velocity`, `health`, `model`, любая сетевая переменная как `prop:<имя>` (например `prop:m_iHealth`), физика (`phys_vel`, `phys_angvel`, `phys_mass`, `phys_motion`, `phys_collide`, `phys_gravity`, `phys_damping`, `phys_inertia`, `phys_material`, `phys_asleep`, `phys_wake`, `phys_sleep`, `phys_impulse`, `phys_torque` и другие) и транспорт (`veh_speed`, `veh_throttle`, `veh_steering`, `veh_engine`, `veh_gear`, `veh_rpm` и другие). Для строкового результата передайте свой буфер в `s` и `s_len`. |
| `trace(start, end, mask, ignore_entity, out)` | Трассировка по миру и сущностям (`mask 0` = твердое). |
| `player_traffic(player_index, out4)` | Байты и пакеты, отправленные и полученные для игрока. |
| `register_tick(fn, user)` / `unregister_tick(fn, user)` | Вызывается раз в тик сервера в главном потоке, после Lua. Пока пустой сервер спит (`sv_hibernate_think 0`), тиков нет. |
| `register_command(name, help, fn, user)` | Добавляет консольную команду (буквы, цифры и `_`; существующие имена запрещены). |
| `set_stream_policy(index, distance)` | То же, что `lemni.SetStreaming`. |
| `set_hibernation(index, mode)` | То же, что `lemni.SetHibernation`. |
| `acoustic_loss(a, b, out_db)` | Акустические потери в dB между двумя позициями. |
| `voice_set_level(listener, talker, level)` / `voice_get_level(listener, talker)` | То же, что функции Lua (`level -1` убирает переопределение). |
| `voice_set_hook(fn, user)` | Получает декодированный звук каждого говорящего (моно float 16 кГц, кадры по 20 мс) и может изменять его на месте перед отправкой. Работает в голосовом потоке: должен быть быстрым и не должен вызывать другие функции API. `NULL` убирает хук. |

Правила:

- Каждая функция возвращает `LEMNI_OK` (0) или отрицательную ошибку: `LEMNI_ERR_ARG` (неверный аргумент), `LEMNI_ERR_THREAD` (вызов не из главного потока), `LEMNI_ERR_NOT_FOUND`, `LEMNI_ERR_DENIED`, `LEMNI_ERR_BUFFER` (строка обрезана по размеру буфера), `LEMNI_ERR_UNAVAILABLE`. Функции, читающие текст, при успехе возвращают длину.
- Вызывайте API только из главного потока: из `lemni_open`, из своих функций Lua, из колбэков тика и команд. Голосовой хук единственный колбэк в другом потоке.
- Каждый переданный указатель и индекс проверяется, внутренние указатели никогда не возвращаются, поэтому неверный вызов возвращает ошибку, а не портит сервер. Таблица `LemniApi` действительна все время работы процесса.
- Новые функции добавляются только в конец `LemniApi`, а `version` увеличивается. Проверяйте `version` и `size` в `lemni_open` перед использованием новых функций.
