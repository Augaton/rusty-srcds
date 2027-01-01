mod bspcol;
mod contacts;
mod kv;
mod phy;
mod shape;
mod surface;
pub mod vehicle;
mod world;

pub use bspcol::{BrushHull, BrushModel, BspCollision, Displacement, BRUSH_SOLID_MASK, DISP_NO_HULL, DISP_NO_PHYSICS, DISP_NO_RAY, DISP_SURFPROP2};
pub use kv::{parse_kv, KvBlock};
pub use phy::{ivp_to_source, parse_physcollide_lump, PhyError, PhyFile, PhySolid, RagdollConstraint, SolidParams};
pub use shape::{CollisionShape, ShapeKind};
pub use surface::{SurfaceData, SurfaceProps};
pub use world::{
    angles_to_quat, quat_to_angles, BodyContact, BodyHit, BodyHull, PlayerCtl, BodyId, BodyParams, BrokenConstraint, ConstraintId, ConstraintInfo, ConstraintKind, ConstraintParams, ContactEvent, Material, MotionType, PhysWorld,
    RagdollJoint, RayHit, Scrape, ShadowParams, SpringParams,
};

pub use rapier3d;

pub const METERS_TO_INCHES: f32 = 39.370_08;
pub const INCHES_TO_METERS: f32 = 0.0254;

/// Which collision groups meet which, as measured on the stock server with every pair: a row for each group, the group 0 on the left.
const GROUPS: usize = 35;
#[rustfmt::skip]
const MEETS: [u64; GROUPS] = [
    0b11111111110101011111111111111111111, // 0 NONE
    0b10000000000000000100000010000000000, // 1 DEBRIS
    0b10000000000000000000000000000000000, // 2 DEBRIS_TRIGGER
    0b10000111110101010111011111111111111, // 3 INTERACTIVE_DEBRIS
    0b10000111110101010111011111111111111, // 4 INTERACTIVE
    0b10011111110001000101011111101111111, // 5 PLAYER
    0b10011101110101010111011111111111111, // 6 BREAKABLE_GLASS
    0b10011111110011010111011111111111111, // 7 VEHICLE
    0b10011111110001000101010111101111111, // 8 PLAYER_MOVEMENT
    0b10011111110001110111011111101111111, // 9 NPC
    0b00000000000000000000000000000000000, // 10 IN_VEHICLE
    0b10011010000100010101011100000000011, // 11 WEAPON
    0b00000001000000000000000000000000000, // 12 VEHICLE_CLIP
    0b10011111110000010111011101111111111, // 13 PROJECTILE
    0b00000000010000010111011111111111111, // 14 DOOR_BLOCKER
    0b10011011010101110111011111111111111, // 15 PASSABLE_DOOR
    0b10000000000000000000000000000000000, // 16 DISSOLVING
    0b11011111110101110111011111111111111, // 17 PUSHAWAY
    0b10011011010001110111011111111111111, // 18 NPC_ACTOR
    0b10011111110101110110011111111111111, // 19 NPC_SCRIPTED
    0b10000000000000000000011111111111111, // 20 WORLD
    0b10011111110101110111111111111111111, // 21 PLASMANODE
    0b10011111010101110111110111111111111, // 22 SPIT
    0b10011111110101110111111011111111111, // 23 HOMING_MISSILE
    0b11011111110000110111111101111111100, // 24 COMBINE_BALL
    0b10011111110001110111111111111111111, // 25 FIRST_NPC
    0b10011111110001110111111111011111111, // 26 HOUNDEYE
    0b10011011000001110111111111101111111, // 27 CROW
    0b10011111110001110111111111110111111, // 28 HEADCRAB
    0b10011111110001110111111111111011111, // 29 STRIDER
    0b10011111110001110111111111111101111, // 30 GUNSHIP
    0b10011111110001110111111111111111111, // 31 ANTLION
    0b10011111110001110111111111111111111, // 32 LAST_NPC
    0b10011111110101110111111101111111111, // 33 COMBINE_BALL_NPC
    0b10011111110101110111111111111111111, // 34 any other
];

/// Whether a trace, somebody who walks or a nextbot of the collision group `a` meets an entity of the group `b`.
pub fn trace_groups_collide(a: i32, b: i32) -> bool {
    let [a, b] = [a, b].map(|g| g.clamp(0, GROUPS as i32 - 1) as usize);
    MEETS[a] >> (GROUPS - 1 - b) & 1 != 0
}

/// Whether two physics bodies of these collision groups touch. COLLISION_GROUP_WORLD only touches the world.
pub fn groups_collide(a: i32, b: i32) -> bool {
    a != 20 && b != 20 && trace_groups_collide(a, b)
}

pub fn hull_triangles(points: &[[f32; 3]]) -> Vec<[[f32; 3]; 3]> {
    let Some(s) = shape::hull_shape(points) else { return Vec::new() };
    let Some(cp) = s.as_convex_polyhedron() else { return Vec::new() };
    let (v, idx) = cp.to_trimesh();
    let p = |i: u32| {
        let q = v[i as usize];
        [q.x * METERS_TO_INCHES, q.y * METERS_TO_INCHES, q.z * METERS_TO_INCHES]
    };
    idx.iter().map(|t| [p(t[0]), p(t[1]), p(t[2])]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quick way through a matrix must give the same box as the shape itself.
    #[test]
    fn the_box_of_a_turned_hull_is_exact() {
        use rapier3d::prelude::*;
        let points: Vec<Vector> = (0..40u32).map(|i| Vector::new((i * 37 % 23) as f32 - 11.0, (i * 53 % 19) as f32 - 4.0, (i * 71 % 29) as f32) * 0.05).collect();
        let hull = SharedShape::convex_hull(&points).unwrap();
        for i in 0..200 {
            let turn = Rotation::from_euler(rapier3d::glamx::EulerRot::XYZ, i as f32 * 0.7, i as f32 * 1.3, i as f32 * 2.1);
            let pose = Pose::from_parts(Vector::new(i as f32 * 3.0 - 300.0, 40.0, -250.0), turn);
            let (quick, exact) = (ColliderBuilder::new(hull.clone()).position(pose).build().compute_aabb(), hull.compute_aabb(&pose));
            assert!((quick.mins - exact.mins).abs().max_element() < 1.0e-4 && (quick.maxs - exact.maxs).abs().max_element() < 1.0e-4, "{quick:?} {exact:?}");
        }
    }

    #[test]
    fn collision_groups_meet_like_on_stock() {
        let who = |f: fn(i32, i32) -> bool, a: i32| (0..=20).map(|b| if f(a, b) { '1' } else { '0' }).collect::<String>();
        for walker in [5, 8] {
            assert_eq!(who(trace_groups_collide, walker), "100111111100010001010", "what stops players and nextbots");
        }
        assert_eq!(who(groups_collide, 9), "100111111100011101110", "what a box of each group does when it flies at an NPC");
        assert!(trace_groups_collide(0, 20) && !groups_collide(0, 20) && !groups_collide(20, 0), "COLLISION_GROUP_WORLD");
        assert!((0..34).all(|a| (0..34).all(|b| trace_groups_collide(a, b) == trace_groups_collide(b, a))));
        assert!(trace_groups_collide(-1, 5) && trace_groups_collide(5, 1000), "a group that does not exist");
    }
}
