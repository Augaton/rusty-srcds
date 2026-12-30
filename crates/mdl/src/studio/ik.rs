//! The inverse kinematics that the stock server applies to the bones of NPCs, and to nothing else. The animations say when a
//! foot stands on the ground and when a hand holds the weapon in the other hand. The foot then goes to the ground below it
//! and stays there while the animation lasts, and the hand goes to the weapon, however the animations are blended.
use super::*;

const IK_SELF: i32 = 1;
const IK_WORLD: i32 = 2;
const IK_GROUND: i32 = 3;
const IK_RELEASE: i32 = 4;
const IK_ATTACHMENT: i32 = 5;
const IK_UNLATCH: i32 = 6;

const RULE_SIZE: usize = 152;
const MAX_TARGETS: usize = 12;

/// How far a body goes down for a foot below it.
const STEP_HEIGHT: f32 = 18.0;
/// How long the ground below the feet stays known, and how often the stock server moves the body, in seconds.
const CONTACT_TIME: f32 = 0.2;
const THINK_TIME: f32 = 0.1;

/// What the box of a foot meets on its way down.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ground {
    pub startsolid: bool,
    pub endpos: V3,
    pub normal: V3,
    pub world: bool,
}

/// Moves a box from one point to another: start, end, half its width.
pub type GroundTrace<'a> = &'a dyn Fn(V3, V3, f32) -> Ground;

/// Where the feet of an NPC stand, kept from one setup of its bones to the next.
#[derive(Debug, Clone, Default)]
pub struct IkMemory {
    targets: [Target; MAX_TARGETS],
    setups: i32,
    contact: Option<Contact>,
    floor: Option<f32>,
    offset: f32,
    settled: f32,
}

/// The lowest and the highest ground below the feet.
#[derive(Debug, Clone, Copy)]
struct Contact {
    time: f32,
    setup: i32,
    low: f32,
    high: f32,
}

impl IkMemory {
    fn contact(&self, time: f32) -> Option<Contact> {
        self.contact.filter(|c| (0.0..=CONTACT_TIME).contains(&(time - c.time)))
    }

    /// Lowers the body of an NPC over the edge of a step or on a slope, so that its lowest foot reaches the ground, and
    /// returns by how much. `z` is the height of the NPC.
    fn settle(&mut self, z: f32, time: f32, standing: &dyn Fn() -> bool) -> f32 {
        let thinks = ((time - self.settled) / THINK_TIME).max(0.0);
        self.settled = time;
        match self.contact(time).filter(|c| c.low >= z || standing()) {
            Some(c) => {
                let floor = self.floor.map_or(c.low, |f| c.low + (f - c.low) * 0.2f32.powf(thinks));
                let spread = (c.high - c.low - STEP_HEIGHT).clamp(0.0, STEP_HEIGHT);
                self.floor = Some(floor);
                self.offset = (floor - z).clamp(spread - STEP_HEIGHT, 0.0);
            }
            None => {
                self.floor = None;
                self.offset *= 0.5f32.powf(thinks);
            }
        }
        self.offset
    }
}

/// The bones of an NPC. `standing` tells whether it is on the ground, and is only asked when a foot is lower than the NPC.
pub fn setup_npc_bones(st: &Studio, inp: &SetupInput, manipulations: &[BoneManipulation], memory: &mut IkMemory, standing: &dyn Fn() -> bool, ground: GroundTrace) -> Vec<Mat> {
    let z = inp.origin[2];
    let known = memory.contact(inp.time).is_some();
    let setup = |memory: &mut IkMemory| {
        let origin = [inp.origin[0], inp.origin[1], z + memory.settle(z, inp.time, standing)];
        setup_bones_with_manipulations(st, &SetupInput { origin, ..*inp }, manipulations, Some((memory, ground)))
    };
    let bones = setup(memory);
    // Bones that nobody asked for lately: the ground below the feet is only known now.
    if !known && memory.contact(inp.time).is_some_and(|c| c.low < z - 0.1) {
        return setup(memory);
    }
    bones
}

#[derive(Debug, Clone, Copy, Default)]
struct Target {
    chain: usize,
    ground: bool,
    offset: (V3, Quat),
    pos: V3,
    q: Quat,
    height: f32,
    floor: f32,
    radius: f32,
    latched: f32,
    release: f32,
    weight: f32,
    /// The point of the leg nearest to the hip that the foot can reach.
    closest: V3,
    latch: Option<Latch>,
    needs_latch: bool,
    seen: i32,
    /// When the foot was last too far from the leg, and how far it is let go since.
    error: Option<f32>,
    ramp: f32,
    ramp_time: f32,
    in_error: bool,
}

/// A foot that stays in place, and how far it is from where the animation wants it.
#[derive(Debug, Clone, Copy, Default)]
struct Latch {
    pos: V3,
    q: Quat,
    delta_pos: V3,
    delta_q: Quat,
}

/// A rule of an animation, for one setup.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Rule {
    kind: i32,
    chain: usize,
    bone: i32,
    slot: usize,
    height: f32,
    floor: f32,
    radius: f32,
    pos: V3,
    q: Quat,
    latched: f32,
    release: f32,
    weight: f32,
    layer_weight: f32,
}

/// The part of a cycle over which a rule applies.
#[derive(Clone, Copy, Default)]
struct Span {
    start: f32,
    peak: f32,
    tail: f32,
    end: f32,
}

impl Span {
    fn read(r: &R, rule: usize) -> Span {
        Span { start: r.f32(rule + 76), peak: r.f32(rule + 80), tail: r.f32(rule + 84), end: r.f32(rule + 88) }
    }

    fn wrap(&self, cycle: f32) -> f32 {
        if self.end > 1.0 && cycle < self.start {
            cycle + 1.0
        } else {
            cycle
        }
    }

    fn weight(&self, cycle: f32) -> f32 {
        let c = self.wrap(cycle);
        if c < self.start || c >= self.end {
            0.0
        } else if c < self.peak {
            simple_spline((c - self.start) / (self.peak - self.start))
        } else if c < self.tail {
            1.0
        } else {
            simple_spline(1.0 - (c - self.tail) / (self.end - self.tail))
        }
    }

    /// How far the foot is into its way up.
    fn release(&self, cycle: f32) -> f32 {
        let c = self.wrap(cycle);
        if c > self.tail && c < self.end {
            (c - self.tail) / (self.end - self.tail)
        } else {
            0.0
        }
    }

    fn latches(&self, cycle: f32) -> bool {
        let c = self.wrap(cycle);
        c >= self.peak && c < self.end
    }
}

fn rule_at<'a>(hdr: &'a Hdr, ad: &AnimDesc, i: usize) -> Option<(R<'a>, usize)> {
    if i >= ad.numikrules as usize {
        return None;
    }
    let (data, base) = match (ad.ikruleindex, ad.animblockikruleindex) {
        (0, 0) => return None,
        (0, index) => hdr.anim_block(ad, ad.animblock, index)?,
        (index, _) => hdr.anim_block(ad, 0, index)?,
    };
    Some((R(data), base + i * RULE_SIZE))
}

/// Where the foot or the hand is from its target, at this point of the animation.
fn rule_error(r: &R, rule: usize, ad: &AnimDesc, cycle: f32) -> Option<(V3, Quat)> {
    let span = Span::read(r, rule);
    if r.i32(rule + 4) != IK_GROUND && span.weight(cycle) < 0.0001 {
        return None;
    }
    let c = span.wrap(cycle);
    let at = if c < span.start { 0.0 } else { (ad.numframes - 1) as f32 * (c.min(span.end) - span.start) };
    let (frame, s) = (at as i32, at.fract());
    let (errors, packed) = (r.i32(rule + 72), r.i32(rule + 60));
    if errors != 0 {
        // The list starts at the first frame of the rule.
        let e = r.rel(rule, errors) + frame as usize * 28;
        let (p1, q1) = (r.v3(e), r.q(e + 12));
        if s < 0.001 {
            return Some((p1, q1));
        }
        return Some((lerp3(s, p1, r.v3(e + 28)), quaternion_blend(&q1, &r.q(e + 40), s)));
    }
    if packed == 0 {
        return None;
    }
    let e = r.rel(rule, packed);
    let mut v = [(0.0f32, 0.0f32); 6];
    for (k, v) in v.iter_mut().enumerate() {
        *v = extract2(r, valueptr(r, e + 24, k).map(|p| p - 24), frame, r.f32(e + k * 4));
    }
    let (p1, a1) = ([v[0].0, v[1].0, v[2].0], [v[3].0, v[4].0, v[5].0]);
    if s <= 0.0001 {
        return Some((p1, angle_quaternion_radian(a1)));
    }
    let (p2, a2) = ([v[0].1, v[1].1, v[2].1], [v[3].1, v[4].1, v[5].1]);
    Some((lerp3(s, p1, p2), quaternion_blend(&angle_quaternion_radian(a1), &angle_quaternion_radian(a2), s)))
}

impl BoneSetup<'_> {
    /// Notes the rules of a sequence that plays at this weight.
    pub(super) fn add_rules(&self, sd: &SeqDesc, seq: i32, cycle: f32, weight: f32, time: f32) {
        let mut rules = self.rules.borrow_mut();
        let Some(rules) = rules.as_mut() else { return };
        let st = self.st;
        let mut cycle = cycle;
        if sd.flags & STUDIO_REALTIME != 0 {
            cycle = (time * st.cps(seq, self.pose)).fract();
        } else if !(0.0..1.0).contains(&cycle) {
            cycle = if sd.flags & STUDIO_LOOPING != 0 { cycle.rem_euclid(1.0) } else { cycle.clamp(0.0, 0.9999) };
        }
        let (anims, weights) = st.seq_anims(seq, self.pose);
        for i in 0..sd.numikrules as usize {
            let Some(mut rule) = self.rule(seq, &anims, &weights, cycle, i) else { continue };
            let Some(chain) = rules.get_mut(rule.chain) else { continue };
            let Some(end) = st.ikchains[rule.chain].links.get(2) else { continue };
            if !self.used(end.0 as usize) || rule.bone >= 0 && !self.used(rule.bone as usize) {
                continue;
            }
            rule.layer_weight = weight;
            if weight * rule.weight > 0.999 && rule.kind != IK_UNLATCH {
                chain.clear();
                if rule.kind == IK_RELEASE {
                    continue;
                }
            }
            chain.push(rule);
        }
    }

    /// One rule of a sequence, blended over the animations that play.
    fn rule(&self, seq: i32, anims: &[i32; 4], weights: &[f32; 4], cycle: f32, i: usize) -> Option<Rule> {
        let st = self.st;
        let playing: Vec<(f32, &AnimDesc, R, usize)> = anims
            .iter()
            .zip(weights)
            .filter(|(_, w)| **w != 0.0)
            .map(|(a, w)| {
                let (hdr, ad, _) = st.animdesc(*a);
                rule_at(hdr, ad, i).map(|(r, o)| (*w, ad, r, o))
            })
            .collect::<Option<_>>()?;
        let first = playing.first()?;
        let mut span = Span::default();
        for (w, _, r, o) in &playing {
            let s = Span::read(r, *o);
            let far = s.start - r_start(&first.2, first.3);
            let dt = if far > 0.5 { -1.0 } else if far < -0.5 { 1.0 } else { 0.0 };
            span.start += w * (s.start + dt);
            span.peak += w * (s.peak + dt);
            span.tail += w * (s.tail + dt);
            span.end += w * (s.end + dt);
        }
        let turn = if span.start > 1.0 { -1.0 } else if span.start < 0.0 { 1.0 } else { 0.0 };
        for v in [&mut span.start, &mut span.peak, &mut span.tail, &mut span.end] {
            *v += turn;
        }
        let mut cycle = cycle;
        let mut rule = Rule { weight: span.weight(cycle), ..Default::default() };
        if rule.weight <= 0.001 {
            // A foot on the ground for most of a loop holds on for the rest of it.
            if first.1.flags & STUDIO_LOOPING == 0 || first.2.i32(first.3 + 4) != IK_GROUND || span.end - span.start <= 0.75 {
                return None;
            }
            rule.weight = 0.001;
            cycle = span.end - 0.001;
        }
        let mut total = 0.0f32;
        for (w, ad, r, o) in &playing {
            rule.kind = r.i32(o + 4);
            rule.chain = r.i32(o + 8).max(0) as usize;
            rule.bone = r.i32(o + 12);
            rule.slot = r.i32(o + 16).max(0) as usize;
            rule.height += w * r.f32(o + 20);
            rule.radius += w * r.f32(o + 24);
            rule.floor += w * r.f32(o + 28);
            if [IK_SELF, IK_WORLD, IK_GROUND, IK_ATTACHMENT].contains(&rule.kind) {
                let Some((pos, q)) = rule_error(r, *o, ad, cycle) else { continue };
                let q = quaternion_align(&rule.q, &q);
                for k in 0..3 {
                    rule.pos[k] += w * pos[k];
                }
                for k in 0..4 {
                    rule.q[k] += w * q[k];
                }
            }
            total += w;
        }
        if total <= 0.0001 || rule.slot >= MAX_TARGETS {
            return None;
        }
        if total < 0.999 {
            rule.pos = scale(rule.pos, 1.0 / total);
        }
        quaternion_normalize(&mut rule.q);
        rule.latched = if span.latches(cycle) { rule.weight } else { 0.0 };
        rule.release = span.release(cycle);
        if rule.kind != IK_SELF {
            rule.bone = -1;
        } else if rule.bone != -1 {
            if st.is_virtual {
                rule.bone = st.seq_group(seq).master_bone.get(rule.bone.max(0) as usize).copied().unwrap_or(-1);
            }
            if rule.bone < 0 || rule.bone as usize >= st.num_bones() {
                return None;
            }
        }
        Some(rule)
    }

    /// Moves the feet and the hands where the rules want them.
    pub(super) fn solve_rules(&self, mut rules: Vec<Vec<Rule>>, memory: &mut IkMemory, ground: GroundTrace, root: &Mat, time: f32, pos: &mut [V3], q: &mut [Quat]) {
        let st = self.st;
        let n = st.num_bones();
        let mut b2w = vec![IDENTITY; n];
        let mut computed = vec![false; n];
        memory.setups += 1;
        self.release_lost_feet(&mut rules, memory, time);
        self.update_targets(&rules, memory, root, time, pos, q, &mut b2w, &mut computed);
        let up = [root[0][2], root[1][2], root[2][2]];
        let mut origin = matrix_position(root);
        origin[2] -= memory.offset;
        for t in memory.targets.iter_mut().filter(|t| t.weight > 0.0 && t.ground) {
            if t.find_ground(root, origin, up, ground) && t.release < 0.1 {
                let height = dot(t.pos, up);
                let c = memory.contact.filter(|c| c.time == time && c.setup == memory.setups);
                memory.contact = Some(c.map_or(Contact { time, setup: memory.setups, low: height, high: height }, |c| Contact { low: c.low.min(height), high: c.high.max(height), ..c }));
            }
        }
        let legs: Vec<Option<[usize; 3]>> = st.ikchains.iter().map(|c| self.leg(c)).collect();
        let mut result = vec![(0.0f32, [0.0f32; 3], [0.0f32, 0.0, 0.0, 1.0]); legs.len()];
        for (leg, r) in legs.iter().zip(&mut result) {
            let Some(leg) = leg else { continue };
            build_bone_chain(st, root, pos, q, leg[2], &mut b2w, &mut computed);
            let (qq, pp) = matrix_quaternion_pos(&b2w[leg[2]]);
            *r = (0.0, pp, qq);
        }
        let blend = |r: &mut (f32, V3, Quat), w: f32, p: V3, qq: &Quat| {
            r.1 = lerp3(w, r.1, p);
            r.2 = quaternion_slerp(&r.2, qq, w);
        };
        for (c, list) in rules.iter().enumerate() {
            let Some(leg) = legs[c] else { continue };
            for rule in list {
                let w = rule.weight * rule.layer_weight;
                match rule.kind {
                    IK_SELF => {
                        let from = if rule.bone >= 0 {
                            build_bone_chain(st, root, pos, q, rule.bone as usize, &mut b2w, &mut computed);
                            b2w[rule.bone as usize]
                        } else {
                            *root
                        };
                        let (q2, p2) = matrix_quaternion_pos(&concat_transforms(&from, &quaternion_matrix(&rule.q, rule.pos)));
                        result[c].0 = result[c].0 * (1.0 - w) + w;
                        blend(&mut result[c], w, p2, &q2);
                    }
                    IK_RELEASE => {
                        let (q2, p2) = matrix_quaternion_pos(&b2w[leg[2]]);
                        blend(&mut result[c], w, p2, &q2);
                    }
                    _ => {}
                }
            }
        }
        for t in &mut memory.targets {
            if t.weight > 0.0 {
                let world = concat_transforms(&quaternion_matrix(&t.q, t.pos), &quaternion_matrix(&t.offset.1, t.offset.0));
                let (q2, p2) = matrix_quaternion_pos(&world);
                let w = t.weight.min(1.0);
                if let Some(r) = result.get_mut(t.chain) {
                    r.0 = r.0 * (1.0 - w) + w;
                    blend(r, w, p2, &q2);
                }
            }
            if t.needs_latch {
                let l = t.latch.unwrap_or_default();
                t.latch = Some(Latch { pos: t.pos, q: t.q, ..l });
            }
        }
        for (c, leg) in legs.iter().enumerate() {
            let (w, p, qq) = result[c];
            let Some(leg) = leg.filter(|_| w > 0.0) else { continue };
            if studio_solve_ik_chain(&st.ikchains[c], p, &mut b2w) {
                b2w[leg[2]] = quaternion_matrix(&qq, matrix_position(&b2w[leg[2]]));
                for bone in [leg[2], leg[1], leg[0]] {
                    solve_bone(st, bone, &b2w, pos, q);
                }
            }
        }
    }

    /// The three bones of a leg or of an arm, when they are computed.
    fn leg(&self, chain: &IkChain) -> Option<[usize; 3]> {
        let b = [chain.links.first()?.0 as usize, chain.links.get(1)?.0 as usize, chain.links.get(2)?.0 as usize];
        self.used(b[2]).then_some(b)
    }

    /// A foot that got too far from its leg lets go of the ground for half a second.
    fn release_lost_feet(&self, rules: &mut [Vec<Rule>], memory: &mut IkMemory, time: f32) {
        for (slot, t) in memory.targets.iter_mut().enumerate() {
            let since = t.error.map_or(f32::MAX, |e| time - e);
            if !t.in_error && since >= 0.5 {
                continue;
            }
            if !t.in_error {
                t.ramp = 0.0;
                t.ramp_time = t.error.unwrap_or(time);
                t.in_error = true;
            }
            let step = (time - t.ramp_time) * 4.0;
            t.ramp = if since < 0.25 { (t.ramp + step).min(1.0) } else { (t.ramp - step).max(0.0) };
            t.ramp_time = time;
            if t.ramp <= 0.0 {
                t.in_error = false;
                continue;
            }
            let weight = simple_spline(t.ramp);
            if let (Some(list), Some(_)) = (rules.get_mut(t.chain), self.st.ikchains.get(t.chain).and_then(|c| self.leg(c))) {
                list.push(Rule { kind: IK_RELEASE, chain: t.chain, bone: -1, slot, weight, layer_weight: 1.0, latched: if since < 0.25 { 0.0 } else { weight }, ..Default::default() });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_targets(&self, rules: &[Vec<Rule>], memory: &mut IkMemory, root: &Mat, time: f32, pos: &[V3], q: &[Quat], b2w: &mut [Mat], computed: &mut [bool]) {
        let setups = memory.setups;
        for t in &mut memory.targets {
            (t.weight, t.latched, t.height, t.floor, t.radius) = (0.0, 1.0, 0.0, 0.0, 0.0);
            t.offset = ([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
            t.needs_latch = false;
        }
        for r in rules.iter().flatten() {
            let t = &mut memory.targets[r.slot];
            match r.kind {
                IK_GROUND | IK_ATTACHMENT => {
                    t.chain = r.chain;
                    t.ground = r.kind == IK_GROUND;
                    if r.layer_weight == 1.0 || t.weight == 0.0 {
                        t.offset = (r.pos, r.q);
                        (t.height, t.floor, t.radius) = (r.height, r.floor, r.radius);
                        t.latched = r.latched * r.layer_weight;
                        t.release = r.release;
                        t.weight = r.weight * r.layer_weight;
                    } else {
                        let mix = |a: f32, b: f32| a + (b - a) * r.layer_weight;
                        t.offset = (lerp3(r.layer_weight, t.offset.0, r.pos), quaternion_slerp(&t.offset.1, &r.q, r.layer_weight));
                        (t.height, t.floor, t.radius) = (mix(t.height, r.height), mix(t.floor, r.floor), t.radius.max(r.radius));
                        t.latched = t.latched.min(r.latched);
                        t.release = mix(t.release, r.release);
                        t.weight = mix(t.weight, r.weight);
                    }
                }
                IK_UNLATCH | IK_RELEASE => {
                    t.latched = if r.latched > 0.0 { 0.0 } else { t.latched.min(1.0 - r.weight) };
                    if r.kind == IK_RELEASE {
                        t.weight *= 1.0 - r.weight * r.layer_weight;
                    }
                }
                _ => {}
            }
        }
        for t in memory.targets.iter_mut().filter(|t| t.weight > 0.0) {
            let Some(leg) = self.st.ikchains.get(t.chain).and_then(|c| self.leg(c)) else {
                t.weight = 0.0;
                continue;
            };
            build_bone_chain(self.st, root, pos, q, leg[2], b2w, computed);
            (t.q, t.pos) = matrix_quaternion_pos(&concat_transforms(&b2w[leg[2]], &matrix_invert(&quaternion_matrix(&t.offset.1, t.offset.0))));
            t.needs_latch = t.latched == 1.0;
            // A foot that was not on the ground the last time does not remember where it stood.
            if t.seen != setups - 1 {
                t.latch = None;
            }
            t.seen = setups;
            let [hip, knee, foot] = leg.map(|b| matrix_position(&b2w[b]));
            let (d1, d2) = (length(sub(knee, hip)), length(sub(foot, knee)));
            if let Some(l) = &mut t.latch {
                if t.latched == 1.0 {
                    l.delta_pos = sub(l.pos, t.pos);
                    l.delta_q = quaternion_sm(-1.0, &t.q, &l.q);
                    (t.pos, t.q) = (l.pos, l.q);
                    let d4 = length(sub(add(foot, l.delta_pos), hip));
                    if d4 < (d1 - d2).abs() || d4 * 0.95 > d1 + d2 || l.delta_q[3].abs() * 2.0 - 1.0 < 0.707 {
                        t.error = Some(time);
                    }
                } else if t.latched > 0.0 {
                    t.pos = add(t.pos, scale(l.delta_pos, t.latched));
                    t.q = quaternion_ma(&t.q, t.latched, &l.delta_q);
                } else {
                    t.latch = None;
                }
            }
            let mut dt = sub(t.pos, hip);
            normalize(&mut dt);
            t.closest = add(hip, scale(dt, (d1 - d2).abs() * 1.01));
        }
    }
}

fn r_start(r: &R, rule: usize) -> f32 {
    r.f32(rule + 76)
}

impl Target {
    /// Puts the target on the ground, when there is some.
    fn find_ground(&mut self, root: &Mat, origin: V3, up: V3, trace: GroundTrace) -> bool {
        let from = sub(self.pos, origin);
        let flat = sub(from, scale(up, dot(from, up)));
        let ground = add(add(origin, flat), scale(up, self.floor));
        let reach = scale(up, self.height);
        let r = self.radius.max(1.0);
        let mut hit = trace(add(ground, reach), sub(ground, reach), r);
        if hit.startsolid {
            // From inside a slope or a step: first look back towards the hip.
            let mut back = sub(ground, self.closest);
            normalize(&mut back);
            hit = trace(sub(ground, scale(back, self.height)), ground, r);
            if !hit.startsolid {
                hit = trace(hit.endpos, sub(hit.endpos, reach), r);
            }
        }
        if hit.startsolid {
            return false;
        }
        self.pos = hit.endpos;
        if !hit.world {
            let flat = [[root[0][0], root[0][1], root[0][2], 0.0], [root[1][0], root[1][1], root[1][2], 0.0], [root[2][0], root[2][1], root[2][2], 0.0]];
            self.q = matrix_quaternion_pos(&flat).0;
            return true;
        }
        let nz = hit.normal[2];
        if nz <= 0.707 {
            self.pos[2] -= self.radius;
        } else if nz <= 0.9999 {
            self.pos[2] -= self.radius * (1.0 - nz * nz).sqrt() / nz;
        }
        let m = quaternion_matrix(&self.q, [0.0; 3]);
        let forward = cross([m[0][1], m[1][1], m[2][1]], hit.normal);
        let right = cross(hit.normal, forward);
        let turned: [[f32; 4]; 3] = std::array::from_fn(|k| [forward[k], right[k], hit.normal[k], 0.0]);
        self.q = matrix_quaternion_pos(&turned).0;
        true
    }
}
