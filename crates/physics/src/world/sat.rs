use rapier3d::parry::shape::Shape;
use rapier3d::prelude::*;

/// Where a ray, of a direction of length 1 or 0, enters a shape. `Shape::cast_ray_and_get_normal` gets close to a convex hull
/// step by step; the planes of its faces give the exact answer in one pass, which costs much less. A ray that starts inside
/// has no normal, as on stock.
pub(crate) fn cast_ray(shape: &dyn Shape, pose: &Pose, ray: &Ray, len: f32) -> Option<RayIntersection> {
    let inside = RayIntersection::new(0.0, Vector::ZERO, rapier3d::parry::shape::FeatureId::Unknown);
    let Some(hull) = shape.as_convex_polyhedron() else {
        if shape.contains_point(pose, ray.origin) {
            return Some(inside);
        }
        return if len > 0.0 { shape.cast_ray_and_get_normal(pose, ray, len, true) } else { None };
    };
    let (o, d) = (pose.inverse_transform_point(ray.origin), pose.rotation.inverse() * ray.dir);
    let (points, corners) = (hull.points(), hull.vertices_adj_to_face());
    let (mut enter, mut exit) = (f32::NEG_INFINITY, len);
    let mut normal = Vector::ZERO;
    for f in hull.faces() {
        // How far the origin is outside of this face, and how fast the ray goes away from it.
        let out = f.normal.dot(o - points[corners[f.first_vertex_or_edge as usize] as usize]);
        let away = f.normal.dot(d);
        if away.abs() < 1e-9 {
            if out > 0.0 {
                return None;
            }
            continue;
        }
        let t = -out / away;
        if away > 0.0 {
            exit = exit.min(t);
        } else if t > enter {
            (enter, normal) = (t, f.normal);
        }
        if enter > exit || exit < 0.0 {
            return None;
        }
    }
    if enter <= 0.0 {
        return Some(inside);
    }
    Some(RayIntersection::new(enter, pose.rotation * normal, rapier3d::parry::shape::FeatureId::Unknown))
}

pub(crate) struct Hull {
    pts: Vec<Vector>,
    normals: Vec<Vector>,
    edges: Vec<Vector>,
}

pub(crate) enum SatHit {
    Start { depth: f32, normal: Vector },
    Hit { t: f32, normal: Vector },
}

fn sat_local(pts: &[Vector], normals: &dyn Fn(&mut dyn FnMut(Vector) -> bool) -> bool, edges: &dyn Fn(&mut dyn FnMut(Vector) -> bool) -> bool, ctr: Vector, half: Vector, axes: [Vector; 3], d: Vector) -> Option<(bool, f32, Vector)> {
    let mut t_enter = f32::NEG_INFINITY;
    let mut t_exit = f32::INFINITY;
    let mut n_enter = Vector::Z;
    let mut min_overlap = f32::INFINITY;
    let mut n_min = Vector::Z;
    let mut test = |a: Vector| -> bool {
        let l = a.length();
        if l < 1e-6 {
            return true;
        }
        let a = a / l;
        let r = half.x * a.dot(axes[0]).abs() + half.y * a.dot(axes[1]).abs() + half.z * a.dot(axes[2]).abs();
        let c = a.dot(ctr);
        let (mut hmin, mut hmax) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in pts {
            let s = a.dot(*p);
            hmin = hmin.min(s);
            hmax = hmax.max(s);
        }
        let (bmin, bmax) = (c - r, c + r);
        let o1 = hmax - bmin;
        let o2 = bmax - hmin;
        if o1 < o2 {
            if o1 < min_overlap {
                min_overlap = o1;
                n_min = a;
            }
        } else if o2 < min_overlap {
            min_overlap = o2;
            n_min = -a;
        }
        let v = a.dot(d);
        if v.abs() < 1e-12 {
            return o1 > 0.0 && o2 > 0.0;
        }
        let (te, tx) = if v > 0.0 { ((hmin - bmax) / v, (hmax - bmin) / v) } else { ((hmax - bmin) / v, (hmin - bmax) / v) };
        if te > t_enter {
            t_enter = te;
            n_enter = if v > 0.0 { -a } else { a };
        }
        if tx < t_exit {
            t_exit = tx;
        }
        t_enter <= t_exit && t_enter <= 1.0 && t_exit >= 0.0
    };
    for a in axes {
        if !test(a) {
            return None;
        }
    }
    if !normals(&mut test) {
        return None;
    }
    // The twelve edges of a crate have three directions: each one is only tested once.
    let mut dirs = [Vector::ZERO; 8];
    let mut known = 0;
    if !edges(&mut |e: Vector| {
        if dirs[..known].iter().any(|k| k.cross(e).length_squared() < 1e-10) {
            return true;
        }
        if known < dirs.len() {
            dirs[known] = e;
            known += 1;
        }
        for b in axes {
            if !test(e.cross(b)) {
                return false;
            }
        }
        true
    }) {
        return None;
    }
    if min_overlap > 0.0 {
        return Some((true, min_overlap, n_min));
    }
    if t_enter <= t_exit && t_enter >= 0.0 && t_enter <= 1.0 {
        return Some((false, t_enter, n_enter));
    }
    None
}

pub(crate) fn sweep_box_shape(shape: &dyn Shape, pose: &Pose, ctr: Vector, half: Vector, d: Vector) -> Option<Option<SatHit>> {
    let inv = pose.inverse();
    let lc = inv * ctr;
    let ld = inv.rotation * d;
    let axes = [inv.rotation * Vector::X, inv.rotation * Vector::Y, inv.rotation * Vector::Z];
    let r = pose.rotation;
    let res = if let Some(cp) = shape.as_convex_polyhedron() {
        let faces = cp.faces();
        let es = cp.edges();
        sat_local(
            cp.points(),
            &|f: &mut dyn FnMut(Vector) -> bool| faces.iter().all(|fc| f(fc.normal)),
            &|f: &mut dyn FnMut(Vector) -> bool| es.iter().all(|e| f(e.dir)),
            lc,
            half,
            axes,
            ld,
        )
    } else if let Some(c) = shape.as_cuboid() {
        let h = c.half_extents;
        let mut pts = [Vector::ZERO; 8];
        for (i, p) in pts.iter_mut().enumerate() {
            *p = Vector::new(if i & 1 == 0 { -h.x } else { h.x }, if i & 2 == 0 { -h.y } else { h.y }, if i & 4 == 0 { -h.z } else { h.z });
        }
        let unit = |f: &mut dyn FnMut(Vector) -> bool| f(Vector::X) && f(Vector::Y) && f(Vector::Z);
        sat_local(&pts, &unit, &unit, lc, half, axes, ld)
    } else {
        return None;
    };
    Some(res.map(|(start, v, n)| {
        let wn = r * n;
        if start {
            SatHit::Start { depth: v, normal: wn }
        } else {
            SatHit::Hit { t: v, normal: wn }
        }
    }))
}

impl Hull {
    pub(crate) fn from_shape(shape: &dyn Shape, pose: &Pose) -> Option<Hull> {
        if let Some(cp) = shape.as_convex_polyhedron() {
            let pts = cp.points().iter().map(|p| *pose * *p).collect();
            let normals = cp.faces().iter().map(|f| pose.rotation * f.normal).collect();
            let edges = cp.edges().iter().map(|e| pose.rotation * e.dir).collect();
            return Some(Hull { pts, normals, edges });
        }
        if let Some(c) = shape.as_cuboid() {
            let h = c.half_extents;
            let mut pts = Vec::with_capacity(8);
            for i in 0..8 {
                let l = Vector::new(if i & 1 == 0 { -h.x } else { h.x }, if i & 2 == 0 { -h.y } else { h.y }, if i & 4 == 0 { -h.z } else { h.z });
                pts.push(*pose * l);
            }
            let axes = vec![pose.rotation * Vector::X, pose.rotation * Vector::Y, pose.rotation * Vector::Z];
            return Some(Hull { pts, normals: axes.clone(), edges: axes });
        }
        None
    }

    pub(crate) fn sweep_box(&self, ctr: Vector, half: Vector, d: Vector) -> Option<SatHit> {
        let mut t_enter = f32::NEG_INFINITY;
        let mut t_exit = f32::INFINITY;
        let mut n_enter = Vector::Z;
        let mut min_overlap = f32::INFINITY;
        let mut n_min = Vector::Z;
        let mut test = |a: Vector| -> bool {
            let l = a.length();
            if l < 1e-6 {
                return true;
            }
            let a = a / l;
            let r = half.x * a.x.abs() + half.y * a.y.abs() + half.z * a.z.abs();
            let c = a.dot(ctr);
            let (mut hmin, mut hmax) = (f32::INFINITY, f32::NEG_INFINITY);
            for p in &self.pts {
                let s = a.dot(*p);
                hmin = hmin.min(s);
                hmax = hmax.max(s);
            }
            let (bmin, bmax) = (c - r, c + r);
            let o1 = hmax - bmin;
            let o2 = bmax - hmin;
            if o1 < o2 {
                if o1 < min_overlap {
                    min_overlap = o1;
                    n_min = a;
                }
            } else if o2 < min_overlap {
                min_overlap = o2;
                n_min = -a;
            }
            let v = a.dot(d);
            if v.abs() < 1e-12 {
                return o1 > 0.0 && o2 > 0.0;
            }
            let (te, tx) = if v > 0.0 { ((hmin - bmax) / v, (hmax - bmin) / v) } else { ((hmax - bmin) / v, (hmin - bmax) / v) };
            if te > t_enter {
                t_enter = te;
                n_enter = if v > 0.0 { -a } else { a };
            }
            if tx < t_exit {
                t_exit = tx;
            }
            true
        };
        for a in [Vector::X, Vector::Y, Vector::Z] {
            if !test(a) {
                return None;
            }
        }
        for n in &self.normals {
            if !test(*n) {
                return None;
            }
        }
        for e in &self.edges {
            for b in [Vector::X, Vector::Y, Vector::Z] {
                if !test(e.cross(b)) {
                    return None;
                }
            }
        }
        if min_overlap > 0.0 {
            return Some(SatHit::Start { depth: min_overlap, normal: n_min });
        }
        if t_enter <= t_exit && t_enter >= 0.0 && t_enter <= 1.0 {
            return Some(SatHit::Hit { t: t_enter, normal: n_enter });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_enters_a_hull_where_its_faces_say() {
        // A barrel of 12 sides, turned and moved.
        let points: Vec<Vector> = (0..24).map(|i| { let a = (i % 12) as f32 * std::f32::consts::TAU / 12.0; Vector::new(0.35 * a.cos(), 0.35 * a.sin(), if i < 12 { -0.55 } else { 0.55 }) }).collect();
        let shape = SharedShape::convex_hull(&points).unwrap();
        let pose = Pose::new(Vector::new(3.0, -2.0, 1.0), Vector::new(0.4, 1.1, -0.7));
        let (mut hits, mut misses) = (0, 0);
        for i in 0..2000 {
            let r = |k: u32| ((i * 7919 + k * 104729) % 1000) as f32 / 500.0 - 1.0;
            let origin = Vector::new(3.0 + 3.0 * r(1), -2.0 + 3.0 * r(2), 1.0 + 3.0 * r(3));
            let to = Vector::new(3.0 + 0.6 * r(4), -2.0 + 0.6 * r(5), 1.0 + 0.6 * r(6));
            let ray = Ray::new(origin, (to - origin).normalize());
            let slow = shape.cast_ray_and_get_normal(&pose, &ray, 10.0, true);
            let fast = cast_ray(&*shape, &pose, &ray, 10.0);
            match (slow, fast) {
                (Some(a), Some(b)) => {
                    hits += 1;
                    assert!((a.time_of_impact - b.time_of_impact).abs() < 1e-3, "ray {i}: {} and {}", a.time_of_impact, b.time_of_impact);
                }
                (None, None) => misses += 1,
                // Only a ray that brushes past an edge may differ.
                (a, b) => assert!([a, b].iter().flatten().all(|h| { let p = ray.point_at(h.time_of_impact + 1e-2); !shape.contains_point(&pose, p) }), "ray {i}"),
            }
        }
        assert!(hits > 500 && misses > 100, "{hits} hits, {misses} misses");
    }
}
