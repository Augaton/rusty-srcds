//! An addon may replace any function of the game. On the stock server the engine never sees it, because it is not written
//! in Lua. Ours partly is: it keeps the functions as they were before the first addon ran.
//!
//! The methods of entities are found by name at each call, so our libraries call them by another name, which `iload` puts
//! in their source (`e:SetPos(v)` becomes `e:__lemni_SetPos(v)`) and which `entity.lua` turns into the kept function.

use std::borrow::Cow;

use mlua::{Function, Lua, Table, Value};

const PREFIX: &str = "__lemni_";

/// The methods that addons replace for every entity, as DrGBase does with `SetPos` and `Health`. In order.
const METHODS: &[&str] = &[
    "Activate", "AddEntityRelationship", "Alive", "Armor", "BecomeRagdoll", "CreateRagdoll", "Crouching", "Disposition", "DropToFloor", "DropWeapon", "EmitSound", "EnterVehicle", "ExitVehicle",
    "Extinguish", "EyeAngles", "EyePos", "Fire", "FireBullets", "Freeze", "GetActiveWeapon", "GetAimVector", "GetAmmoCount", "GetAngles", "GetBonePosition", "GetClass", "GetCollisionGroup", "GetEnemy",
    "GetMaxHealth", "GetModel", "GetMoveType", "GetOwner", "GetParent", "GetPhysicsObject", "GetPos", "GetRunSpeed", "GetShootPos", "GetVehicle", "GetVelocity", "GetWalkSpeed", "Give", "GiveAmmo",
    "Health", "Ignite", "InVehicle", "Input", "IsNPC", "IsNextBot", "IsOnGround", "IsPlayer", "IsRagdoll", "IsVehicle", "IsWeapon", "Kill", "LookupBone", "Name", "Nick", "OBBMaxs", "OBBMins", "Remove",
    "RemoveAmmo", "ResetSequence", "ScreenFade", "SelectWeapon", "SetAmmo", "SetAngles", "SetAnimation", "SetArmor", "SetBodygroup", "SetCollisionGroup", "SetColor", "SetCycle", "SetEnemy", "SetEyeAngles",
    "SetHealth", "SetKeyValue", "SetLocalVelocity", "SetMaterial", "SetMaxHealth", "SetModel", "SetMoveType", "SetNoDraw", "SetOwner", "SetParent", "SetPlaybackRate", "SetPos", "SetRunSpeed", "SetSchedule",
    "SetSequence", "SetSkin", "SetSolid", "SetVelocity", "SetWalkSpeed", "Spawn", "StopSound", "StripWeapon", "StripWeapons", "TakeDamage", "TakeDamageInfo", "ViewPunch", "Visible", "VisibleVec", "WaterLevel",
    "WorldSpaceCenter",
];

/// The global functions and the libraries that our code goes on finding as they were.
const GLOBALS: &[&str] = &[
    "Angle", "CurTime", "DamageInfo", "EffectData", "Entity", "FrameTime", "RealTime", "SysTime", "Vector", "assert", "error", "getmetatable", "ipairs", "isangle", "isbool", "isentity", "isfunction", "isnumber",
    "isstring", "istable", "isvector", "next", "pairs", "pcall", "rawequal", "rawget", "rawset", "select", "setmetatable", "tonumber", "tostring", "type", "unpack", "xpcall",
];
const LIBRARIES: &[&str] = &["ents", "game", "math", "sound", "util"];

/// The name that our code uses for each method -> the name of the method.
pub fn names(lua: &Lua) -> mlua::Result<Table> {
    lua.create_table_from(METHODS.iter().map(|m| (format!("{PREFIX}{m}"), *m)))
}

/// To call once our libraries are loaded, before the first file of the game or of an addon.
pub fn keep(lua: &Lua) -> mlua::Result<()> {
    let (env, g) = (crate::ienv(lua), lua.globals());
    for name in GLOBALS {
        if let f @ Value::Function(_) = g.raw_get(*name)? {
            env.raw_set(*name, f)?;
        }
    }
    for name in LIBRARIES {
        let Value::Table(public) = g.raw_get(*name)? else { continue };
        let kept = lua.create_table()?;
        for pair in public.pairs::<Value, Value>() {
            let (k, v) = pair?;
            kept.raw_set(k, v)?;
        }
        // What the files of the game add later is found too.
        let mt = lua.create_table()?;
        mt.raw_set("__index", public)?;
        kept.set_metatable(Some(mt));
        env.raw_set(*name, kept)?;
    }
    env.get::<Function>("__lemni_keep_methods")?.call(())
}

/// The source of one of our libraries, with the methods of `METHODS` called by the name that addons do not reach.
pub fn own_calls(src: &str) -> Cow<'_, str> {
    let b = src.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let end_of_word = |mut i: usize| {
        while i < b.len() && word(b[i]) {
            i += 1;
        }
        i
    };
    let (mut out, mut done, mut i) = (String::new(), 0, 0);
    while i < b.len() {
        match b[i] {
            b'-' if b.get(i + 1) == Some(&b'-') => {
                i = long_end(b, i + 2).unwrap_or_else(|| b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |n| i + n));
            }
            b'[' => i = long_end(b, i).unwrap_or(i + 1),
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += 1 + (b[i] == b'\\') as usize;
                }
                i += 1;
            }
            b':' => {
                let end = end_of_word(i + 1);
                let called = b[end..].iter().find(|c| !c.is_ascii_whitespace()).is_some_and(|c| b"({\"'[".contains(c));
                if called && METHODS.binary_search(&&src[i + 1..end]).is_ok() {
                    out.push_str(&src[done..=i]);
                    out.push_str(PREFIX);
                    done = i + 1;
                }
                i = end.max(i + 1);
            }
            c if word(c) => {
                let end = end_of_word(i);
                // The name of a function that is being defined stays as it is.
                i = if &src[i..end] == "function" { b[end..].iter().position(|&c| c == b'(').map_or(b.len(), |n| end + n) } else { end };
            }
            _ => i += 1,
        }
    }
    if done == 0 {
        return Cow::Borrowed(src);
    }
    out.push_str(&src[done..]);
    Cow::Owned(out)
}

/// The end of the long string or comment that starts here, if one does.
fn long_end(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let level = b[i + 1..].iter().take_while(|&&c| c == b'=').count();
    if b.get(i + 1 + level) != Some(&b'[') {
        return None;
    }
    let close: Vec<u8> = [&b"]"[..], &vec![b'='; level], b"]"].concat();
    Some(b[i..].windows(close.len()).position(|w| w == close).map_or(b.len(), |n| i + n + close.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_methods_are_in_order() {
        assert!(METHODS.windows(2).all(|w| w[0] < w[1]), "{:?}", METHODS.windows(2).find(|w| w[0] >= w[1]));
    }

    #[test]
    fn only_calls_of_methods_get_our_name() {
        let same = |s: &str| assert_eq!(own_calls(s), s);
        assert_eq!(own_calls("e:SetPos(v) e:GetPos():Length() ply:Nick ()"), "e:__lemni_SetPos(v) e:__lemni_GetPos():Length() ply:__lemni_Nick ()");
        assert_eq!(own_calls("e:EmitSound\"a\" -- e:SetPos(v)\ne:Kill()"), "e:__lemni_EmitSound\"a\" -- e:SetPos(v)\ne:__lemni_Kill()");
        assert_eq!(own_calls("f([==[ e:Kill() ]] ]==], e:Kill())"), "f([==[ e:Kill() ]] ]==], e:__lemni_Kill())");
        same("function EntityMeta:SetPos(v) end");
        same("local f = e.SetPos f(e) e:SetPosition(v) t[e:Other()] = 1");
        same("print('e:SetPos(v)', \"\\\" e:SetPos(v)\") --[[ e:SetPos(v) ]]");
    }
}
