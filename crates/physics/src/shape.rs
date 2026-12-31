use std::sync::{Arc, OnceLock};

use rapier3d::prelude::*;

use crate::phy::PhySolid;
use crate::INCHES_TO_METERS;

#[derive(Debug, Clone)]
pub enum ShapeKind {
    Box { mins: [f32; 3], maxs: [f32; 3] },
    Sphere { radius: f32 },
    Capsule { a: [f32; 3], b: [f32; 3], radius: f32 },
    Convex(Vec<Vec<[f32; 3]>>),
    TriMesh { vertices: Vec<[f32; 3]>, indices: Vec<[u32; 3]> },
}

#[derive(Clone)]
pub struct CollisionShape {
    kind: Arc<ShapeKind>,
    built: Arc<OnceLock<Option<SharedShape>>>,
}

impl std::fmt::Debug for CollisionShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.kind.fmt(f)
    }
}

impl CollisionShape {
    pub fn new(kind: ShapeKind) -> Self {
        Self { kind: Arc::new(kind), built: Arc::new(OnceLock::new()) }
    }

    pub fn cuboid(mins: [f32; 3], maxs: [f32; 3]) -> Self {
        Self::new(ShapeKind::Box { mins, maxs })
    }

    pub fn sphere(radius: f32) -> Self {
        Self::new(ShapeKind::Sphere { radius })
    }

    pub fn capsule(a: [f32; 3], b: [f32; 3], radius: f32) -> Self {
        Self::new(ShapeKind::Capsule { a, b, radius })
    }

    pub fn convex_hulls(hulls: Vec<Vec<[f32; 3]>>) -> Self {
        Self::new(ShapeKind::Convex(hulls))
    }

    pub fn trimesh(vertices: Vec<[f32; 3]>, indices: Vec<[u32; 3]>) -> Self {
        Self::new(ShapeKind::TriMesh { vertices, indices })
    }

    pub fn from_phy_solid(solid: &PhySolid) -> Self {
        Self::convex_hulls(solid.convexes.clone())
    }

    pub fn kind(&self) -> &ShapeKind {
        &self.kind
    }

    pub fn is_valid(&self) -> bool {
        self.shared().is_some()
    }

    /// The inertia that the stock server gives to 1 kg of a box or of convexes, around the axes of the entity: for each
    /// axis, the length of the two other second moments instead of their sum, without the products of inertia.
    /// Computed here because parry loses the axes of a shape as small as a prop.
    pub(crate) fn stock_inertia(&self) -> Option<Vector> {
        let mut second = [0.0f64; 3];
        match &*self.kind {
            ShapeKind::Box { mins, maxs } => second = [0, 1, 2].map(|k| (maxs[k] - mins[k]) as f64).map(|d| d * d / 12.0),
            ShapeKind::Convex(hulls) => {
                let from = *hulls.iter().flatten().next()?;
                let (mut volume, mut first) = (0.0f64, [0.0f64; 3]);
                for t in hulls.iter().flat_map(|h| crate::hull_triangles(h)) {
                    let [a, b, c] = t.map(|p| [0, 1, 2].map(|k| (p[k] - from[k]) as f64));
                    let v = a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
                    volume += v;
                    for k in 0..3 {
                        first[k] += v * (a[k] + b[k] + c[k]) / 4.0;
                        second[k] += v * (a[k] * a[k] + b[k] * b[k] + c[k] * c[k] + a[k] * b[k] + b[k] * c[k] + c[k] * a[k]) / 10.0;
                    }
                }
                if volume <= 0.0 {
                    return None;
                }
                second = [0, 1, 2].map(|k| (second[k] / volume - (first[k] / volume).powi(2)).max(0.0));
            }
            _ => return None,
        }
        let [x, y, z] = second.map(|s| s as f32 * INCHES_TO_METERS * INCHES_TO_METERS);
        Some(Vector::new(y.hypot(z), x.hypot(z), x.hypot(y)))
    }

    /// In cubic Source units.
    pub fn volume(&self) -> f32 {
        self.shared().map_or(0.0, |s| s.mass_properties(1.0).mass() / INCHES_TO_METERS.powi(3))
    }

    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        match &*self.kind {
            ShapeKind::Box { mins, maxs } => (*mins, *maxs),
            ShapeKind::Sphere { radius } => ([-radius; 3], [*radius; 3]),
            ShapeKind::Capsule { a, b, radius } => {
                let mut mn = [0.0; 3];
                let mut mx = [0.0; 3];
                for k in 0..3 {
                    mn[k] = a[k].min(b[k]) - radius;
                    mx[k] = a[k].max(b[k]) + radius;
                }
                (mn, mx)
            }
            ShapeKind::Convex(h) => point_bounds(h.iter().flatten()),
            ShapeKind::TriMesh { vertices, .. } => point_bounds(vertices.iter()),
        }
    }

    pub(crate) fn shared(&self) -> Option<SharedShape> {
        self.built.get_or_init(|| build(&self.kind)).clone()
    }
}

fn point_bounds<'a>(mut it: impl Iterator<Item = &'a [f32; 3]>) -> ([f32; 3], [f32; 3]) {
    let Some(first) = it.next() else { return ([0.0; 3], [0.0; 3]) };
    let (mut mn, mut mx) = (*first, *first);
    for p in it {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    (mn, mx)
}

/// Largest number given to the solver: its square still fits in an f32.
const MAX_VALUE: f32 = 1.0e12;
/// Largest coordinate of a body, a shape or an anchor, in Source units. A map is at most 65536 wide.
pub(crate) const MAX_COORD: f32 = 262144.0;

/// Scripts may give any number. With one that is huge or not a number, the solver searches forever or panics.
pub(crate) fn bounded(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(-MAX_VALUE, MAX_VALUE) }
}

pub(crate) fn coord_m(v: f32) -> f32 {
    bounded(v).clamp(-MAX_COORD, MAX_COORD) * INCHES_TO_METERS
}

/// For speeds, forces and traces.
pub(crate) fn to_m(v: [f32; 3]) -> Vector {
    Vector::from(v.map(|x| bounded(x) * INCHES_TO_METERS))
}

/// For the places of bodies, shapes and anchors.
pub(crate) fn point_m(v: [f32; 3]) -> Vector {
    Vector::from(v.map(coord_m))
}

pub(crate) fn hull_shape(points: &[[f32; 3]]) -> Option<SharedShape> {
    let pts: Vec<Vector> = points.iter().map(|p| point_m(*p)).collect();
    SharedShape::convex_hull(&pts)
}

fn sphere_like(points: &[[f32; 3]]) -> Option<(Vector, f32)> {
    if points.len() < 24 {
        return None;
    }
    let pts: Vec<Vector> = points.iter().map(|p| point_m(*p)).collect();
    let (mut lo, mut hi) = (pts[0], pts[0]);
    for p in &pts {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let center = (lo + hi) * 0.5;
    let ext = hi - lo;
    let e_max = ext.max_element();
    if e_max <= 0.0 || ext.min_element() < e_max * 0.97 {
        return None;
    }
    let (mut dmin, mut dmax) = (f32::MAX, 0.0f32);
    for p in &pts {
        let d = (*p - center).length();
        dmin = dmin.min(d);
        dmax = dmax.max(d);
    }
    if dmax <= 0.0 || dmin < dmax * 0.97 {
        return None;
    }
    Some((center, e_max * 0.5))
}

fn build(kind: &ShapeKind) -> Option<SharedShape> {
    match kind {
        ShapeKind::Box { mins, maxs } => {
            let half = point_m([(maxs[0] - mins[0]) * 0.5, (maxs[1] - mins[1]) * 0.5, (maxs[2] - mins[2]) * 0.5]);
            if half.x <= 0.0 || half.y <= 0.0 || half.z <= 0.0 {
                return None;
            }
            let center = point_m([(maxs[0] + mins[0]) * 0.5, (maxs[1] + mins[1]) * 0.5, (maxs[2] + mins[2]) * 0.5]);
            let cuboid = SharedShape::cuboid(half.x, half.y, half.z);
            if center.length_squared() < 1e-12 {
                Some(cuboid)
            } else {
                Some(SharedShape::compound(vec![(Pose::from_translation(center), cuboid)]))
            }
        }
        ShapeKind::Sphere { radius } => (*radius > 0.0).then(|| SharedShape::ball(coord_m(*radius))),
        ShapeKind::Capsule { a, b, radius } => (*radius > 0.0).then(|| SharedShape::capsule(point_m(*a), point_m(*b), coord_m(*radius))),
        ShapeKind::Convex(hulls) => {
            if hulls.len() == 1 {
                if let Some((center, radius)) = sphere_like(&hulls[0]) {
                    let ball = SharedShape::ball(radius);
                    return if center.length_squared() < 1e-12 { Some(ball) } else { Some(SharedShape::compound(vec![(Pose::from_translation(center), ball)])) };
                }
            }
            let mut parts: Vec<SharedShape> = hulls.iter().filter_map(|h| hull_shape(h)).collect();
            match parts.len() {
                0 => None,
                1 => parts.pop(),
                _ => Some(SharedShape::compound(parts.into_iter().map(|s| (Pose::IDENTITY, s)).collect())),
            }
        }
        ShapeKind::TriMesh { vertices, indices } => {
            if indices.is_empty() {
                return None;
            }
            SharedShape::trimesh(vertices.iter().map(|v| point_m(*v)).collect(), indices.clone()).ok()
        }
    }
}
