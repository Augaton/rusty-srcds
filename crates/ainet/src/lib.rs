pub mod build;
pub mod hull;
pub mod net;
pub mod path;
pub mod probe;

pub use build::{build, collect, create_nodes, is_node_class, BuildReport, MapEnt};
pub use hull::*;
pub use net::*;
pub use path::*;
pub use probe::*;

pub fn compare(a: &Network, b: &Network) -> String {
    let mut out = String::new();
    out.push_str(&format!("nodes {} vs {}, links {} vs {}\n", a.nodes.len(), b.nodes.len(), a.links.len(), b.links.len()));
    let n = a.nodes.len().min(b.nodes.len());
    let mut off_diff = 0;
    let mut type_diff = 0;
    let mut info_diff = 0;
    let mut zone_diff = 0;
    let mut maxd = 0.0f32;
    for i in 0..n {
        let (x, y) = (&a.nodes[i], &b.nodes[i]);
        let mut d = false;
        for h in 0..NUM_HULLS {
            let e = (x.voffset[h] - y.voffset[h]).abs();
            if e > 0.01 {
                d = true;
                maxd = maxd.max(e);
            }
        }
        if d {
            off_diff += 1;
        }
        if x.ntype != y.ntype {
            type_diff += 1;
        }
        if (x.info & 0xffff) != (y.info & 0xffff) {
            info_diff += 1;
        }
        if (x.zone == ZONE_SOLO) != (y.zone == ZONE_SOLO) {
            zone_diff += 1;
        }
    }
    out.push_str(&format!("voffset differs on {off_diff} nodes (max {maxd:.3}), type {type_diff}, info {info_diff}, solo-zone {zone_diff}\n"));
    let key = |net: &Network| -> std::collections::HashMap<(u16, u16), [u8; NUM_HULLS]> {
        net.links.iter().map(|l| ((l.src.min(l.dst), l.src.max(l.dst)), l.moves)).collect()
    };
    let ka = key(a);
    let kb = key(b);
    let only_a = ka.keys().filter(|k| !kb.contains_key(k)).count();
    let only_b = kb.keys().filter(|k| !ka.contains_key(k)).count();
    let mut move_diff = 0;
    let mut per_hull = [0usize; NUM_HULLS];
    for (k, m) in &ka {
        if let Some(m2) = kb.get(k) {
            if m != m2 {
                move_diff += 1;
                for h in 0..NUM_HULLS {
                    if m[h] != m2[h] {
                        per_hull[h] += 1;
                    }
                }
            }
        }
    }
    out.push_str(&format!("links only in first {only_a}, only in second {only_b}, shared with different moves {move_diff} (per hull {per_hull:?})\n"));
    let mut samples = Vec::new();
    for k in ka.keys().filter(|k| !kb.contains_key(k)).take(6) {
        samples.push(format!("+{}-{}", k.0, k.1));
    }
    for k in kb.keys().filter(|k| !ka.contains_key(k)).take(6) {
        samples.push(format!("-{}-{}", k.0, k.1));
    }
    out.push_str(&samples.join(" "));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map without anything in it: every trace goes through.
    struct Empty;
    impl AiWorld for Empty {
        fn trace(&self, _: [f32; 3], end: [f32; 3], _: [f32; 3], _: [f32; 3], _: i32, _: &[i32]) -> Trace {
            Trace { fraction: 1.0, endpos: end, ent: -1, ..Default::default() }
        }
    }

    fn network(nodes: &[[f32; 3]], links: &[(usize, usize, u32)]) -> Network {
        let mut net = Network::default();
        for (i, &p) in nodes.iter().enumerate() {
            net.add_node(p, 0.0);
            net.wc_ids[i] = 10 + i as i32;
        }
        for &(a, b, moves) in links {
            let l = net.create_link(a, b).unwrap();
            net.links[l].moves = [moves as u8; NUM_HULLS];
        }
        net
    }

    fn npc(caps: u32) -> NpcInfo {
        NpcInfo {
            hull: HULL_HUMAN,
            caps,
            probe: ProbeCfg { jump_rise: 80.0, ..ProbeCfg::test_hull(HULL_HUMAN, 600.0) },
            view_offset: [0.0; 3],
            node_view_offset: [0.0; 3],
            nav_type: NAV_GROUND,
            now: 0.0,
            efficient: false,
            hint_group: String::new(),
            hint_group_limit: false,
            name: "guard".into(),
            class: "npc_citizen".into(),
        }
    }

    fn path(net: &Network, npc: &NpcInfo, from: usize, to: usize) -> Option<Vec<(i32, i32)>> {
        let mut f = Pathfinder { net, w: &Empty, npc, cache: None, ignore_stale: false, giveway_ok: &|_| false, stale_checks: Vec::new() };
        Some(f.find_best_path(from, to)?.iter().map(|w| (w.node, w.nav)).collect())
    }

    const FLAT: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [200.0, 0.0, 0.0], [100.0, 300.0, 0.0]];

    #[test]
    fn a_search_offers_the_nearest_nodes_first() {
        let nodes = [[0.0, 0.0, 0.0], [300.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.0, 100.0, 0.0], [200.0, 0.0, 0.0], [900.0, 0.0, 0.0]];
        let g = CAP_MOVE_GROUND;
        let mut net = network(&nodes, &[(0, 1, g), (0, 2, g), (0, 3, g), (2, 4, g)]);
        let npc = npc(g);
        let order = |net: &Network, threat, turn, stop: Option<usize>| {
            let mut f = Pathfinder { net, w: &Empty, npc: &npc, cache: None, ignore_stale: false, giveway_ok: &|_| false, stale_checks: Vec::new() };
            let mut seen = Vec::new();
            let r = f.search_nodes(0, nodes[0], threat, turn, |n, _| {
                seen.push(n);
                Some(n) == stop
            });
            (seen, r)
        };
        // Node 5 has no link. Nodes 2 and 3 are at the same distance: the turn decides.
        assert_eq!(order(&net, None, 0, None), (vec![2, 3, 4, 1], None));
        assert_eq!(order(&net, None, 2, None), (vec![3, 2, 4, 1], None));
        assert_eq!(order(&net, None, 0, Some(3)), (vec![2, 3], Some(3)));
        // Away from a threat at node 1, the search does not go near it.
        assert_eq!(order(&net, Some(nodes[1]), 0, None), (vec![0, 2, 3], None));
        // Another NPC has taken node 2: it is not offered, and not a way to node 4 when looking for cover.
        net.nodes[2].next_use = 1.0;
        assert_eq!(order(&net, None, 0, None), (vec![3, 4, 1], None));
        assert_eq!(order(&net, Some(nodes[5]), 0, None), (vec![0, 3, 1], None));
    }

    #[test]
    fn a_saved_network_loads_the_same() {
        let mut net = network(&FLAT, &[(0, 1, CAP_MOVE_GROUND), (1, 2, CAP_MOVE_JUMP)]);
        net.map_version = 7;
        net.nodes[1].ntype = NODE_CLIMB;
        net.nodes[1].info = NODE_CLIMB_EXIT;
        net.nodes[2].voffset[HULL_LARGE] = -4.5;
        net.init_zones();
        let data = net.save();
        let back = Network::load(&data, 7).unwrap();
        assert_eq!(back.save(), data);
        assert_eq!((back.nodes[1].ntype, back.nodes[1].info, back.nodes[2].voffset[HULL_LARGE]), (NODE_CLIMB, NODE_CLIMB_EXIT, -4.5));
        assert_eq!((back.links.len(), back.links[1].moves[0], back.wc_ids), (2, CAP_MOVE_JUMP as u8, net.wc_ids));

        assert!(matches!(Network::load(&data, 8), Err(AinError::MapVersion(7))));
        assert!(matches!(Network::load(b"Version 36", 7), Err(AinError::OutOfDate)));
        for n in 4..data.len() {
            assert!(matches!(Network::load(&data[..n], 7), Err(AinError::Corrupt)), "cut at {n}");
        }
    }

    #[test]
    fn a_damaged_network_does_not_panic() {
        let data = network(&FLAT, &[(0, 1, CAP_MOVE_GROUND), (1, 2, CAP_MOVE_GROUND)]).save();
        for i in 4..data.len() {
            for v in [0, 1, 0x7f, 0x80, 0xff] {
                let mut d = data.clone();
                d[i] = v;
                if let Ok(mut net) = Network::load(&d, 0) {
                    net.init_zones();
                    path(&net, &npc(CAP_MOVE_GROUND), 0, 2);
                }
            }
        }
    }

    #[test]
    fn zones_are_the_groups_of_linked_nodes() {
        let mut net = network(&[[0.0; 3]; 6], &[(0, 1, 1), (1, 2, 1), (3, 4, 1)]);
        net.init_zones();
        let to = |a: usize| (0..7).map(|b| net.is_connected(a, b)).collect::<Vec<_>>();
        assert_eq!(to(0), [true, true, true, false, false, false, false]);
        assert_eq!(to(4), [false, false, false, true, true, false, false]);
        assert_eq!(to(5), [false, false, false, false, false, true, false], "alone, and node 6 does not exist");
    }

    #[test]
    fn a_node_has_a_limited_number_of_links() {
        let mut net = network(&[[0.0; 3]; AI_MAX_NODE_LINKS + 2], &[]);
        assert!(net.create_link(0, 0).is_none() && net.create_link(0, 99).is_none());
        for i in 1..=AI_MAX_NODE_LINKS {
            assert_eq!(net.create_link(0, i), Some(i - 1));
        }
        assert!(net.create_link(0, AI_MAX_NODE_LINKS + 1).is_none());
        assert_eq!((net.has_link(5, 0), net.has_link(5, 6)), (Some(4), None));
    }

    #[test]
    fn the_path_is_the_shortest_that_the_npc_can_take() {
        // Straight through node 1 with a jump, or around through node 3 on foot.
        let net = network(&FLAT, &[(0, 1, CAP_MOVE_GROUND), (1, 2, CAP_MOVE_JUMP), (0, 3, CAP_MOVE_GROUND), (3, 2, CAP_MOVE_GROUND)]);
        let straight = path(&net, &npc(CAP_MOVE_GROUND | CAP_MOVE_JUMP), 0, 2).unwrap();
        assert_eq!(straight.iter().map(|w| w.0).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(straight.iter().any(|w| w.1 == NAV_JUMP));
        assert_eq!(path(&net, &npc(CAP_MOVE_GROUND), 0, 2).unwrap(), [(0, NAV_GROUND), (3, NAV_GROUND), (2, NAV_GROUND)]);
        assert!(path(&net, &npc(CAP_MOVE_FLY), 0, 2).is_none());

        // The jump becomes too high.
        let mut high = net.clone();
        high.nodes[2].origin[2] = 200.0;
        assert_eq!(path(&high, &npc(CAP_MOVE_GROUND | CAP_MOVE_JUMP), 0, 2).unwrap()[1].0, 3);
    }

    #[test]
    fn a_link_turned_off_is_only_for_those_allowed() {
        let mut net = network(&FLAT, &[(0, 1, CAP_MOVE_GROUND)]);
        net.dynlinks.push(DynLink { start_wc: 10, end_wc: 11, ..Default::default() });
        net.attach_dynlinks();
        let open = |net: &Network| path(net, &npc(CAP_MOVE_GROUND), 0, 1).is_some();
        assert!(!open(&net));
        net.dynlinks[0].allow_use = "NPC_Citizen".into();
        assert!(open(&net));
        net.dynlinks[0].invert_allow = true;
        assert!(!open(&net));
        net.set_dynlink(0, true);
        assert!(open(&net));
    }

    #[test]
    fn a_link_that_failed_is_tried_again_later() {
        let mut net = network(&FLAT, &[(0, 1, CAP_MOVE_FLY)]);
        net.links[0].info |= LINK_STALE_SUGGESTED;
        net.links[0].stale_expires = 5.0;
        let mut n = npc(CAP_MOVE_FLY);
        assert!(path(&net, &n, 0, 1).is_none());
        n.now = 5.0;
        assert!(path(&net, &n, 0, 1).is_some());
    }
}
