use crate::game::{Game, EHANDLE_INVALID, TABLE_MODELPRECACHE};
use crate::weapons::EF_NODRAW;
use sendtable::Value;
use std::sync::Arc;
use world::EntSet;

pub const TRANSMIT_ALWAYS: u8 = 0;
pub const TRANSMIT_NEVER: u8 = 1;
pub const TRANSMIT_PVS: u8 = 2;
pub const TRANSMIT_OWNER: u8 = 3;
const MAX_CLUSTERS: usize = 32;

/// What `transmit_info` remembers of each entity, with its `World::changes` of that time.
#[derive(Clone, Default)]
pub struct ClusterCache {
    entries: Vec<Option<(u32, Vec<i32>)>>,
    facts: Vec<(u32, TxFact)>,
}

/// How an entity is sent, as far as it alone can tell.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TxFact {
    mode: u8,
    /// Not sent unless another entity is attached to it.
    needs_child: bool,
    owner: u16,
    /// The entity it is attached to, `u16::MAX` without one.
    parent: u16,
    /// It is sent like the entity it is attached to.
    follows: bool,
}

impl Default for TxFact {
    fn default() -> Self {
        Self { mode: TRANSMIT_NEVER, needs_child: false, owner: 0, parent: u16::MAX, follows: false }
    }
}

#[derive(Default)]
pub struct Transmit {
    pub mode: Vec<u8>,
    pub owner: Vec<u16>,
    pub root: Vec<u16>,
    /// Range of each entity in `cluster_ids`; empty when the entity is not limited to clusters.
    cluster_at: Vec<(u32, u32)>,
    cluster_ids: Vec<i32>,
    /// Entities that exist and are sent at all.
    present: EntSet,
    index: ViewIndex,
    pub vis: Option<Arc<bsp::Visibility>>,
    pub collision: Option<Arc<bsp::CollisionModel>>,
    pub sky_cluster: i32,
    pub prevent: rustc_hash::FxHashMap<usize, Vec<usize>>,
    transmit_children: rustc_hash::FxHashMap<usize, Vec<usize>>,
    pub eyes: Vec<[f32; 3]>,
    pub spec: Vec<u16>,
    pub stream_box: Vec<Option<([f32; 3], [f32; 3], f32)>>,
    pub esp_np: usize,
    pub esp_hidden: Vec<bool>,
}

/// The answers of `Transmit::visible` arranged by what they depend on, so that the view of a player is put together
/// from a few sets instead of one question per entity.
#[derive(Default)]
struct ViewIndex {
    everywhere: EntSet,
    /// Cluster lists, as ranges of `cluster_ids`, each shared by many entities.
    groups: Vec<(u32, u32)>,
    /// (group, word of the set, bits): the entities seen from the clusters of that group.
    members: Vec<(u32, u32, u64)>,
    /// (player, entity) seen by that player from anywhere: what it owns or carries. Sorted, like the next two.
    own: Vec<(u16, u16)>,
    /// (owner, entity) of the entities only their owner and its spectators see.
    private: Vec<(u16, u16)>,
    /// (root, entity) of the attached entities.
    attached: Vec<(u16, u16)>,
    /// Entities with a rule of their own: `visible` decides.
    special: Vec<u16>,
}

fn of_player(list: &[(u16, u16)], player: usize) -> impl Iterator<Item = usize> + '_ {
    let from = list.partition_point(|e| (e.0 as usize) < player);
    list[from..].iter().take_while(move |e| e.0 as usize == player).map(|e| e.1 as usize)
}

/// Sorts pairs whose second numbers are already in order. With 100 players there are thousands of them at each tick, and one pass
/// by the first number is enough.
fn sort_by_first(list: &mut Vec<(u16, u16)>) {
    let Some(last) = list.iter().map(|e| e.0 as usize).max() else { return };
    let mut next = vec![0u32; last + 2];
    list.iter().for_each(|e| next[e.0 as usize + 1] += 1);
    for i in 1..next.len() {
        next[i] += next[i - 1];
    }
    let mut sorted = vec![(0, 0); list.len()];
    for &e in list.iter() {
        let at = &mut next[e.0 as usize];
        sorted[*at as usize] = e;
        *at += 1;
    }
    *list = sorted;
    debug_assert!(list.is_sorted());
}

fn handle_idx(h: i32) -> Option<usize> {
    let h = h as i64 & EHANDLE_INVALID;
    if h == EHANDLE_INVALID {
        None
    } else {
        Some((h & 0x1fff) as usize)
    }
}

fn base_transmit_class(name: &str) -> bool {
    matches!(
        name,
        "CBaseEntity"
            | "CBaseToggle"
            | "CBaseDoor"
            | "CBaseTrigger"
            | "CTriggerPlayerMovement"
            | "CFuncRotating"
            | "CInfoLadderDismount"
            | "CBaseAnimating"
            | "CDynamicProp"
            | "CPhysicsProp"
            | "CPhysicsPropMultiplayer"
            | "CBreakableProp"
            | "CFuncConveyor"
            | "CFuncTrackTrain"
            | "CPhysBox"
            | "CPhysBoxMultiplayer"
            | "CBreakableSurface"
            | "CPropDoorRotating"
            | "CBoneFollower"
            | "CFuncReflectiveGlass"
            | "CPropScalable"
    )
}

fn always_class(name: &str) -> bool {
    matches!(
        name,
        "CWorld"
            | "CPlayerResource"
            | "CGMODGameRulesProxy"
            | "CGameRulesProxy"
            | "CTeam"
            | "CFogController"
            | "CEnvTonemapController"
            | "CShadowControl"
            | "CSun"
            | "CWaterLODControl"
            | "CEnvDetailController"
            | "CColorCorrection"
            | "CEnvWind"
            | "CPrecipitation"
            | "CEnvScreenOverlay"
            | "CEnvScreenEffect"
            | "CFuncAreaPortalWindow"
            | "CFuncLadder"
            | "CPointCamera"
            | "CParticlePerformanceMonitor"
            | "CRagdollManager"
    )
}

/// What `transmit_info` needs to know about a network class, looked up by name once instead of for every
/// entity and every tick.
struct TxClass {
    parent: usize,
    effects: usize,
    model: usize,
    owner: usize,
    always: bool,
    base: bool,
    viewmodel: bool,
}

fn tx_classes(g: &Game) -> &'static [TxClass] {
    static CLASSES: std::sync::OnceLock<Vec<TxClass>> = std::sync::OnceLock::new();
    CLASSES.get_or_init(|| {
        g.world
            .reg
            .classes
            .iter()
            .map(|c| {
                let f = |n: &str| c.index.get(n).copied().unwrap_or(usize::MAX);
                TxClass {
                    parent: f("moveparent"),
                    effects: f("m_fEffects"),
                    model: f("m_nModelIndex"),
                    owner: f("m_hOwner"),
                    always: always_class(&c.name),
                    base: base_transmit_class(&c.name) && !c.index.contains_key("m_hOwner"),
                    viewmodel: c.name == "CPredictedViewModel",
                }
            })
            .collect()
    })
}

impl Game {
    fn entity_world_box(&self, idx: usize, np: usize) -> ([f32; 3], [f32; 3]) {
        let getv = |n: &str| match self.world.get(idx, n) {
            Some(Value::Vector(v)) => *v,
            _ => [0.0; 3],
        };
        let o = crate::vehicle::abs_origin(&self.world, idx);
        let (a, b) = if idx >= 1 && idx <= np { ([-16.0, -16.0, 0.0], [16.0, 16.0, 72.0]) } else { (getv("m_vecMins"), getv("m_vecMaxs")) };
        let r = a.iter().chain(b.iter()).fold(0.0f32, |m, v| m.max(v.abs())) * 1.7321;
        ([o[0] - r, o[1] - r, o[2] - r], [o[0] + r, o[1] + r, o[2] + r])
    }

    fn entity_clusters(&self, idx: usize, cm: &bsp::CollisionModel, np: usize) -> Vec<i32> {
        let getv = |n: &str| match self.world.get(idx, n) {
            Some(Value::Vector(v)) => *v,
            _ => [0.0; 3],
        };
        let o = crate::vehicle::abs_origin(&self.world, idx);
        let (mut mins, mut maxs) = if idx >= 1 && idx <= np {
            ([-16.0, -16.0, 0.0], [16.0, 16.0, 72.0])
        } else {
            let a = getv("m_vecMins");
            let b = getv("m_vecMaxs");
            let ang = getv("m_angRotation");
            if a == b {
                ([-1.0; 3], [1.0; 3])
            } else if ang == [0.0; 3] {
                (a, b)
            } else {
                let mut lo = [f32::MAX; 3];
                let mut hi = [f32::MIN; 3];
                for i in 0..8 {
                    let c = [if i & 1 == 0 { a[0] } else { b[0] }, if i & 2 == 0 { a[1] } else { b[1] }, if i & 4 == 0 { a[2] } else { b[2] }];
                    let w = crate::game::local_to_world(c, [0.0; 3], ang);
                    for k in 0..3 {
                        lo[k] = lo[k].min(w[k]);
                        hi[k] = hi[k].max(w[k]);
                    }
                }
                (lo, hi)
            }
        };
        for k in 0..3 {
            mins[k] += o[k];
            maxs[k] += o[k];
        }
        let mut out = Vec::new();
        if !cm.clusters_in_box(mins, maxs, &mut out, MAX_CLUSTERS) || out.is_empty() {
            return Vec::new();
        }
        out
    }

    fn tx_fact(&self, idx: usize) -> TxFact {
        let mut fact = TxFact::default();
        let Some(e) = self.world.ents[idx].as_ref().filter(|e| !e.dontsend) else { return fact };
        let class = &tx_classes(self)[e.class];
        let geti = |p: usize| match e.values.get(p) {
            Some(Value::Int(v)) => *v,
            _ => 0,
        };
        let np = self.players.len();
        let player = |h: i32| handle_idx(h).filter(|o| (1..=np).contains(o)).map(|o| o as u16);
        // A class without this variable counts as attached to the map, which is always sent.
        fact.parent = handle_idx(geti(class.parent)).map_or(u16::MAX, |p| p as u16);
        if (1..=np).contains(&idx) {
            return TxFact { mode: TRANSMIT_PVS, ..fact };
        }
        let hidden = geti(class.effects) & EF_NODRAW != 0;
        let mut mode = TRANSMIT_PVS;
        if let Some(&m) = self.transmit_override.get(&idx) {
            mode = m;
        } else if class.always || matches!(self.classnames.get(&idx).map(|s| s.as_str()), Some("env_soundscape" | "env_soundscape_proxy" | "env_soundscape_triggerable")) {
            mode = TRANSMIT_ALWAYS;
        } else if class.base {
            if geti(class.model) == 0 {
                return fact;
            }
            fact.needs_child = hidden;
        }
        if class.viewmodel {
            return match player(geti(class.owner)) {
                Some(owner) if !hidden => TxFact { mode: TRANSMIT_OWNER, owner, ..fact },
                _ => fact,
            };
        }
        if class.owner != usize::MAX {
            if let Some(owner) = player(geti(class.owner)) {
                fact.owner = owner;
                if hidden {
                    return TxFact { mode: TRANSMIT_OWNER, ..fact };
                }
            }
        }
        TxFact { mode, follows: true, ..fact }
    }

    pub fn transmit_info(&mut self) -> Transmit {
        let hw = self.world.net_limit();
        let np = self.players.len();
        let mut mode = vec![TRANSMIT_PVS; hw];
        let mut owner = vec![0u16; hw];
        let mut root: Vec<u16> = (0..hw as u16).collect();
        let mut parent = vec![u16::MAX; hw];
        let mut has_child = vec![false; hw];
        let mut facts = std::mem::take(&mut self.cluster_cache.facts);
        facts.resize(hw.max(facts.len()), Default::default());
        for idx in 0..hw {
            let changes = self.world.changes[idx];
            if facts[idx].0 != changes {
                facts[idx] = (changes, self.tx_fact(idx));
            }
            debug_assert_eq!(facts[idx].1, self.tx_fact(idx), "entity {idx} changed without a call to World::touch");
            let p = facts[idx].1.parent as usize;
            if p < hw && p != idx {
                has_child[p] = true;
            }
        }
        let mut attached = Vec::new();
        for (idx, (_, f)) in facts[..hw].iter().enumerate() {
            if f.needs_child && !has_child[idx] {
                mode[idx] = TRANSMIT_NEVER;
                continue;
            }
            mode[idx] = f.mode;
            owner[idx] = f.owner;
            if f.follows && (f.parent as usize) < hw && f.parent as usize != idx {
                parent[idx] = f.parent;
                attached.push(idx);
            }
        }
        self.cluster_cache.facts = facts;
        for _ in 0..4 {
            let mut changed = false;
            for &idx in &attached {
                let p = parent[idx] as usize;
                if root[idx] != root[p] {
                    root[idx] = root[p];
                    changed = true;
                }
                if (mode[p] == TRANSMIT_OWNER || mode[p] == TRANSMIT_NEVER) && mode[idx] != mode[p] && !self.transmit_override.contains_key(&idx) {
                    mode[idx] = mode[p];
                    owner[idx] = owner[p];
                    changed = true;
                }
                if owner[idx] == 0 && owner[p] != 0 {
                    owner[idx] = owner[p];
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut cluster_at = vec![(0u32, 0u32); hw];
        let mut cluster_ids: Vec<i32> = Vec::with_capacity(hw * 2);
        let collision = self.collision.clone();
        if let (Some(cm), Some(_)) = (collision.as_ref(), self.vis.as_ref()) {
            let mut cache = std::mem::take(&mut self.cluster_cache);
            cache.entries.resize(hw.max(cache.entries.len()), None);
            for idx in 0..hw {
                if mode[idx] != TRANSMIT_PVS || root[idx] as usize != idx {
                    continue;
                }
                let changes = self.world.changes[idx];
                if !matches!(&cache.entries[idx], Some((c, _)) if *c == changes) {
                    cache.entries[idx] = Some((changes, self.entity_clusters(idx, cm, np)));
                }
                if let Some((_, c)) = &cache.entries[idx] {
                    let from = cluster_ids.len() as u32;
                    cluster_ids.extend_from_slice(c);
                    cluster_at[idx] = (from, cluster_ids.len() as u32);
                }
            }
            self.cluster_cache = cache;
        }
        let _ = TABLE_MODELPRECACHE;
        let mut eyes = vec![[0.0f32; 3]; np + 1];
        let mut spec = vec![0u16; np + 1];
        for idx in 1..=np {
            if self.players[idx - 1].is_none() || self.world.ents.get(idx).map(|e| e.is_none()).unwrap_or(true) {
                continue;
            }
            eyes[idx] = self.viewer_eye(idx);
            let m = match self.world.get(idx, "m_iObserverMode") {
                Some(Value::Int(v)) => *v,
                _ => 0,
            };
            if m == crate::mapsim::OBS_MODE_IN_EYE || m == crate::mapsim::OBS_MODE_CHASE {
                if let Some(t) = self.obs_target_of(idx) {
                    spec[idx] = t as u16;
                }
            }
        }
        let mut stream_box: Vec<Option<([f32; 3], [f32; 3], f32)>> = Vec::new();
        let sd = self.stream_distance;
        let policy = crate::napi_host::STREAM_POLICY.lock().clone().filter(|m| !m.is_empty());
        if sd > 0.0 || policy.is_some() {
            stream_box = vec![None; hw];
            let mut player_root = vec![false; hw];
            for p in 1..=np.min(hw.saturating_sub(1)) {
                player_root[root[p] as usize] = true;
            }
            for idx in (np + 1)..hw {
                if mode[idx] != TRANSMIT_PVS || root[idx] as usize != idx || player_root[idx] {
                    continue;
                }
                let Some(e) = self.world.ents[idx].as_ref() else { continue };
                let def = &self.world.reg.classes[e.class];
                let mi = match def.index.get("m_nModelIndex").map(|&pi| &e.values[pi]) {
                    Some(Value::Int(v)) => *v,
                    _ => 0,
                };
                if mi > 0 && self.tables.tables.get(TABLE_MODELPRECACHE).and_then(|t| t.get(mi as usize)).is_some_and(|m| m.string.starts_with('*')) {
                    continue;
                }
                let dist = match policy.as_ref().and_then(|m| m.get(&idx)) {
                    Some(&(d, ser)) if ser == e.serial => d,
                    _ => sd,
                };
                if dist <= 0.0 {
                    continue;
                }
                let (lo, hi) = self.entity_world_box(idx, np);
                stream_box[idx] = Some((lo, hi, dist * dist));
            }
        }
        let (esp_np, esp_hidden) = if self.anti_esp { self.esp_visibility(np, &eyes, &spec) } else { (0, Vec::new()) };
        let mut transmit_children = rustc_hash::FxHashMap::<usize, Vec<usize>>::default();
        if !self.prevent_transmit.is_empty() {
            let mut seen = vec![usize::MAX; hw];
            for idx in 0..hw {
                if mode[idx] == TRANSMIT_NEVER {
                    continue;
                }
                seen[idx] = idx;
                let mut ancestor = parent[idx] as usize;
                while ancestor < hw && seen[ancestor] != idx {
                    seen[ancestor] = idx;
                    if self.prevent_transmit.contains_key(&ancestor) {
                        transmit_children.entry(ancestor).or_default().push(idx);
                    }
                    ancestor = parent[ancestor] as usize;
                }
            }
        }
        let mut present = EntSet::new(hw);
        self.world.sent_at[..hw].iter().enumerate().filter(|(_, &at)| at != 0).for_each(|(idx, _)| present.insert(idx));
        let mut tx = Transmit { mode, owner, root, cluster_at, cluster_ids, present, index: ViewIndex::default(), vis: self.vis.clone(), collision, sky_cluster: self.sky_cluster, eyes, spec, prevent: self.prevent_transmit.clone(), transmit_children, stream_box, esp_np, esp_hidden };
        tx.index = tx.view_index();
        tx
    }
}

impl Transmit {
    pub fn viewer_row_extra(&self, eye: [f32; 3], extra: Option<&Vec<[f32; 3]>>) -> Option<Vec<u8>> {
        let mut row = self.viewer_row(eye)?;
        if let (Some(list), Some(vis), Some(cm)) = (extra, self.vis.as_ref(), self.collision.as_ref()) {
            for p in list {
                let Some(leaf) = cm.leaf_at(*p) else { continue };
                if leaf.cluster < 0 {
                    continue;
                }
                if let Some(r) = vis.pvs_row(leaf.cluster as usize) {
                    for (a, b) in row.iter_mut().zip(r.iter()) {
                        *a |= *b;
                    }
                }
            }
        }
        Some(row)
    }

    pub fn viewer_row(&self, eye: [f32; 3]) -> Option<Vec<u8>> {
        let vis = self.vis.as_ref()?;
        let cm = self.collision.as_ref()?;
        let leaf = cm.leaf_at(eye)?;
        let mut row = if leaf.cluster < 0 {
            vec![0u8; vis.pvs_row(0).map(|r| r.len()).unwrap_or(0)]
        } else {
            vis.pvs_row(leaf.cluster as usize)?.to_vec()
        };
        if self.sky_cluster >= 0 {
            if let Some(sky) = vis.pvs_row(self.sky_cluster as usize) {
                for (a, b) in row.iter_mut().zip(sky.iter()) {
                    *a |= *b;
                }
            }
        }
        Some(row)
    }

    fn view_index(&self) -> ViewIndex {
        let limit = self.mode.len();
        let mut ix = ViewIndex { everywhere: EntSet::new(limit), ..Default::default() };
        let mut group_of: rustc_hash::FxHashMap<&[i32], u32> = Default::default();
        // Entry of `members` that each group filled last: neighbours in index are often in the same place.
        let mut last: Vec<usize> = Vec::new();
        let mut previous: (&[i32], u32) = (&[], 0);
        for idx in self.present.iter() {
            if self.prevent.contains_key(&idx) {
                ix.special.push(idx as u16);
                continue;
            }
            let (owner, root) = (self.owner[idx], self.root[idx] as usize);
            match self.mode[idx] {
                TRANSMIT_ALWAYS => ix.everywhere.insert(idx),
                TRANSMIT_NEVER => {}
                TRANSMIT_OWNER => {
                    ix.own.push((owner, idx as u16));
                    if owner != 0 {
                        ix.private.push((owner, idx as u16));
                    }
                }
                _ => {
                    let esp = self.esp_np > 0 && root >= 1 && root < self.esp_np;
                    if esp || self.stream_box.get(root).is_some_and(|b| b.is_some()) || root != idx && self.mode[root] != TRANSMIT_PVS {
                        ix.special.push(idx as u16);
                        continue;
                    }
                    if owner != 0 {
                        ix.own.push((owner, idx as u16));
                    }
                    if root != idx {
                        ix.own.push((root as u16, idx as u16));
                        ix.attached.push((root as u16, idx as u16));
                    }
                    let (from, to) = self.cluster_at[root];
                    let clusters = &self.cluster_ids[from as usize..to as usize];
                    if clusters.is_empty() {
                        ix.everywhere.insert(idx);
                        continue;
                    }
                    if previous.0 != clusters {
                        let next = ix.groups.len() as u32;
                        let group = *group_of.entry(clusters).or_insert(next);
                        if group == next {
                            ix.groups.push((from, to));
                            last.push(usize::MAX);
                        }
                        previous = (clusters, group);
                    }
                    let (group, word, bit) = (previous.1, (idx / 64) as u32, 1u64 << (idx % 64));
                    match ix.members.get_mut(last[group as usize]) {
                        Some(m) if m.1 == word => m.2 |= bit,
                        _ => {
                            last[group as usize] = ix.members.len();
                            ix.members.push((group, word, bit));
                        }
                    }
                }
            }
        }
        for list in [&mut ix.own, &mut ix.private, &mut ix.attached] {
            sort_by_first(list);
        }
        ix
    }

    /// Everything `visible` accepts for this viewer.
    pub fn view(&self, viewer: usize, row: Option<&[u8]>) -> EntSet {
        let ix = &self.index;
        let seen: Vec<bool> = ix
            .groups
            .iter()
            .map(|&(from, to)| row.is_none_or(|row| self.cluster_ids[from as usize..to as usize].iter().any(|&c| row.get((c / 8) as usize).is_some_and(|b| b & (1 << (c % 8)) != 0))))
            .collect();
        let mut set = ix.everywhere.clone();
        let words = set.words_mut();
        for &(group, word, bits) in &ix.members {
            if seen[group as usize] {
                words[word as usize] |= bits;
            }
        }
        of_player(&ix.own, viewer).for_each(|i| set.insert(i));
        let watched = self.spec.get(viewer).map_or(0, |&t| t as usize);
        if watched != 0 {
            of_player(&ix.private, watched).chain(of_player(&ix.attached, watched)).for_each(|i| set.insert(i));
            if self.mode.get(watched) == Some(&TRANSMIT_PVS) {
                set.insert(watched);
            }
        }
        for &i in &ix.special {
            if self.visible(i as usize, viewer, row) {
                set.insert(i as usize);
            } else {
                set.remove(i as usize);
            }
        }
        set.insert(viewer);
        for (k, w) in set.words_mut().iter_mut().enumerate() {
            *w &= self.present.word(k);
        }
        set
    }

    pub fn visible(&self, idx: usize, viewer: usize, row: Option<&[u8]>) -> bool {
        if idx == viewer {
            return true;
        }
        if self.prevented(idx, viewer) {
            return self.transmit_children.get(&idx).is_some_and(|children| {
                children.iter().any(|&child| {
                    !self.prevented(child, viewer) && self.visible_without_prevent(child, viewer, row)
                })
            });
        }
        self.visible_without_prevent(idx, viewer, row)
    }

    fn prevented(&self, idx: usize, viewer: usize) -> bool {
        !self.prevent.is_empty() && self.prevent.get(&idx).is_some_and(|l| l.contains(&viewer))
    }

    fn visible_without_prevent(&self, idx: usize, viewer: usize, row: Option<&[u8]>) -> bool {
        if idx == viewer {
            return true;
        }
        let Some(&m) = self.mode.get(idx) else { return true };
        match m {
            TRANSMIT_ALWAYS => true,
            TRANSMIT_NEVER => false,
            TRANSMIT_OWNER => self.owner[idx] as usize == viewer || (self.owner[idx] != 0 && self.spec.get(viewer).copied().unwrap_or(0) == self.owner[idx]),
            _ => {
                if self.owner[idx] as usize == viewer {
                    return true;
                }
                if self.spec.get(viewer).is_some_and(|&t| t != 0 && (t as usize == idx || t as usize == self.root[idx] as usize)) {
                    return true;
                }
                let r = self.root[idx] as usize;
                if r == viewer {
                    return true;
                }
                if self.esp_np > 0 && r >= 1 && r < self.esp_np && viewer < self.esp_np && self.esp_hidden.get(viewer * self.esp_np + r).copied().unwrap_or(false) {
                    return false;
                }
                if r != idx && self.mode.get(r).is_some_and(|&rm| rm != TRANSMIT_PVS) {
                    return self.visible_without_prevent(r, viewer, row);
                }
                if !self.stream_box.is_empty() {
                    if let Some(Some((lo, hi, max2))) = self.stream_box.get(r) {
                        let eye = self.eyes.get(viewer).copied().unwrap_or([0.0; 3]);
                        let mut d2 = 0.0f32;
                        for k in 0..3 {
                            let c = eye[k].clamp(lo[k], hi[k]);
                            d2 += (eye[k] - c) * (eye[k] - c);
                        }
                        if d2 > *max2 {
                            return false;
                        }
                    }
                }
                let Some(row) = row else { return true };
                let (from, to) = self.cluster_at[r];
                let cl = &self.cluster_ids[from as usize..to as usize];
                if cl.is_empty() {
                    return true;
                }
                cl.iter().any(|&c| row.get((c / 8) as usize).is_some_and(|b| b & (1 << (c % 8)) != 0))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_is_what_visible_accepts() {
        let mut seed = 11u32;
        let mut random = move |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % n
        };
        let (limit, players) = (300, 12);
        for round in 0..60 {
            let mut tx = Transmit { mode: vec![TRANSMIT_PVS; limit], owner: vec![0; limit], root: (0..limit as u16).collect(), cluster_at: vec![(0, 0); limit], present: EntSet::new(limit), eyes: vec![[0.0; 3]; players + 1], spec: vec![0; players + 1], ..Default::default() };
            for idx in 0..limit {
                if idx > players {
                    tx.mode[idx] = [TRANSMIT_PVS, TRANSMIT_PVS, TRANSMIT_PVS, TRANSMIT_ALWAYS, TRANSMIT_NEVER, TRANSMIT_OWNER][random(6)];
                    tx.owner[idx] = if random(4) == 0 { random(players + 1) as u16 } else { 0 };
                    if random(4) == 0 {
                        tx.root[idx] = tx.root[random(idx)];
                    }
                }
                if tx.root[idx] as usize == idx && random(10) != 0 {
                    let from = tx.cluster_ids.len() as u32;
                    let first = random(20) as i32;
                    tx.cluster_ids.extend(first..first + 1 + random(3) as i32);
                    tx.cluster_at[idx] = (from, tx.cluster_ids.len() as u32);
                }
                if random(15) != 0 {
                    tx.present.insert(idx);
                }
            }
            for p in 1..=players {
                tx.spec[p] = if random(3) == 0 { random(limit) as u16 } else { 0 };
            }
            if round % 3 == 0 {
                tx.prevent = (0..10).map(|_| (random(limit), (0..4).map(|_| 1 + random(players)).collect())).collect();
                tx.transmit_children = tx.prevent.keys().map(|&k| (k, vec![(k * 7 + 1) % limit])).collect();
            }
            if round % 4 == 1 {
                tx.esp_np = players + 1;
                tx.esp_hidden = (0..tx.esp_np * tx.esp_np).map(|_| random(2) == 0).collect();
            }
            if round % 5 == 2 {
                tx.stream_box = (0..limit).map(|_| (random(2) == 0).then(|| ([random(900) as f32; 3], [1000.0; 3], 250_000.0))).collect();
            }
            tx.index = tx.view_index();
            for viewer in 1..=players {
                let row: Vec<u8> = (0..3).map(|_| random(256) as u8).collect();
                for row in [Some(row.as_slice()), None] {
                    let expected: Vec<usize> = (0..limit).filter(|&i| tx.present.contains(i) && tx.visible(i, viewer, row)).collect();
                    assert_eq!(tx.view(viewer, row).iter().collect::<Vec<_>>(), expected, "round {round} viewer {viewer}");
                }
            }
        }
    }

    #[test]
    fn what_is_remembered_follows_every_change() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 4);
        let classes = ["CPhysicsProp", "CPredictedViewModel", "CBaseEntity", "CWeaponPistol", "CTeam", "CGMOD_Player"].map(|c| g.world.class_index(c).unwrap());
        let mut seed = 5u32;
        let mut random = move |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % n
        };
        g.world.spawn_at(0, g.world.class_index("CWorld").unwrap(), None);
        let (mut kinds, mut attached) = ([0; 4], 0);
        for step in 0..1500 {
            g.world.tick += 1;
            for _ in 0..random(8) {
                let idx = 1 + random(119);
                let class = classes[if (1..=4).contains(&idx) { 5 } else { random(5) }];
                match random(9) {
                    0 if g.world.ents[idx].is_some() => {
                        g.world.remove(idx);
                        g.transmit_override.remove(&idx);
                    }
                    1 | 2 if g.world.ents[idx].is_none() => { g.world.spawn_at(idx, class, None); }
                    3 => g.world.set_dontsend(idx, random(2) == 0),
                    4 => { g.world.set(idx, "m_fEffects", Value::Int([0, EF_NODRAW][random(2)])); }
                    5 => { g.world.set(idx, "m_nModelIndex", Value::Int(random(3) as i32)); }
                    6 => { g.world.set(idx, "m_hOwner", Value::Int([random(6) as i32, 0x7f_ffff][random(2)])); }
                    7 => { g.world.set(idx, "moveparent", Value::Int([random(130) as i32, 0x7f_ffff][random(2)])); }
                    8 if g.world.ents[idx].is_some() => {
                        g.transmit_override.insert(idx, random(3) as u8);
                        g.world.touch(idx);
                    }
                    _ => {}
                }
            }
            let kept = g.transmit_info();
            g.cluster_cache = Default::default();
            let fresh = g.transmit_info();
            assert_eq!((&kept.mode, &kept.owner, &kept.root, &kept.present), (&fresh.mode, &fresh.owner, &fresh.root, &fresh.present), "step {step}");
            for idx in 0..kept.mode.len() {
                let there = g.world.ents[idx].as_ref().is_some_and(|e| !e.dontsend);
                assert_eq!(kept.present.contains(idx), there, "step {step}, entity {idx}");
                assert!(there || kept.mode[idx] == TRANSMIT_NEVER, "step {step}, entity {idx}");
                kinds[kept.mode[idx] as usize] += there as usize;
                attached += (kept.root[idx] as usize != idx) as usize;
            }
        }
        assert!(kinds.iter().all(|&n| n > 1000) && attached > 1000, "{kinds:?} {attached}");
    }
}
