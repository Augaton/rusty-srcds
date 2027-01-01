//! Contact points of convex hulls whose faces have more than four corners.
//!
//! Parry describes a face by four corners at most, and takes the first four: neighbours. The bottom of a can (six
//! corners) had contact points on one half only and that of a barrel (sixteen) on one quarter, so that they fell to
//! the side that nothing held. Here the four corners are spread around the face.

use rapier3d::math::{Pose, Real, Vector};
use rapier3d::parry::query::details::*;
use rapier3d::parry::query::{
    ClosestPoints, Contact, ContactManifold, ContactManifoldsWorkspace, DefaultQueryDispatcher, NonlinearRigidMotion, PersistentQueryDispatcher,
    QueryDispatcher, ShapeCastHit, ShapeCastOptions, ShapeDistance, ShapeIntersection, Unsupported,
};
use rapier3d::parry::shape::{ConvexPolyhedron, PackedFeatureId, PolygonalFeature, PolygonalFeatureMap, Shape, ShapeType, SupportMap};

/// A hull whose faces are described by corners spread around them.
struct Hull<'a>(&'a ConvexPolyhedron);

impl SupportMap for Hull<'_> {
    fn local_support_point(&self, dir: Vector) -> Vector {
        self.0.local_support_point(dir)
    }
}

impl PolygonalFeatureMap for Hull<'_> {
    fn local_support_feature(&self, dir: Vector, out: &mut PolygonalFeature) {
        self.local_support_feature_toward(dir, Vector::ZERO, out);
    }

    /// `hint` is the point of the hull that touches: the corner nearest to it is always kept.
    fn local_support_feature_toward(&self, dir: Vector, hint: Vector, out: &mut PolygonalFeature) {
        self.0.local_support_feature(dir, out);
        let face = &self.0.faces()[out.fid.unpack().unwrap_face() as usize];
        let count = face.num_vertices_or_edges as usize;
        if count <= 4 {
            return;
        }
        let range = face.first_vertex_or_edge as usize..face.first_vertex_or_edge as usize + count;
        let (corners, edges) = (&self.0.vertices_adj_to_face()[range.clone()], &self.0.edges_adj_to_face()[range]);
        let points = self.0.points();
        let far = |i: usize| (points[corners[i] as usize] - hint).length_squared();
        // Rounded: the two neighbours of the first corner are kept on a face with five corners.
        let spread = |i: usize| (i * count + 2) / 4;
        let nearest = (0..count).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0);
        // A body at rest keeps the same corners, wherever the touching point is found under it.
        let first = if (0..4).any(|i| spread(i) == nearest) { 0 } else { nearest };
        for i in 0..4 {
            let k = (first + spread(i)) % count;
            out.vertices[i] = points[corners[k] as usize];
            out.vids[i] = PackedFeatureId::vertex(corners[k]);
            out.eids[i] = PackedFeatureId::edge(edges[k]);
        }
    }

    fn is_convex_polyhedron(&self) -> bool {
        true
    }
}

fn wide_hull(shape: &dyn Shape) -> Option<Hull<'_>> {
    shape.as_convex_polyhedron().filter(|hull| hull.faces().iter().any(|face| face.num_vertices_or_edges > 4)).map(Hull)
}

/// Parry's queries, but for the contact points of these hulls.
pub(crate) struct HullContacts;

impl QueryDispatcher for HullContacts {
    fn intersection_test(&self, pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape) -> Result<ShapeIntersection, Unsupported> {
        DefaultQueryDispatcher.intersection_test(pos12, g1, g2)
    }

    fn distance(&self, pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape) -> Result<ShapeDistance, Unsupported> {
        DefaultQueryDispatcher.distance(pos12, g1, g2)
    }

    fn contact(&self, pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape, prediction: Real) -> Result<Option<Contact>, Unsupported> {
        DefaultQueryDispatcher.contact(pos12, g1, g2, prediction)
    }

    fn closest_points(&self, pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape, max_dist: Real) -> Result<ClosestPoints, Unsupported> {
        DefaultQueryDispatcher.closest_points(pos12, g1, g2, max_dist)
    }

    fn cast_shapes(&self, pos12: &Pose, local_vel12: Vector, g1: &dyn Shape, g2: &dyn Shape, options: ShapeCastOptions) -> Result<Option<ShapeCastHit>, Unsupported> {
        DefaultQueryDispatcher.cast_shapes(pos12, local_vel12, g1, g2, options)
    }

    fn cast_shapes_nonlinear(
        &self,
        motion1: &NonlinearRigidMotion,
        g1: &dyn Shape,
        motion2: &NonlinearRigidMotion,
        g2: &dyn Shape,
        start_time: Real,
        end_time: Real,
        stop_at_penetration: bool,
    ) -> Result<Option<ShapeCastHit>, Unsupported> {
        DefaultQueryDispatcher.cast_shapes_nonlinear(motion1, g1, motion2, g2, start_time, end_time, stop_at_penetration)
    }
}

impl<M, C> PersistentQueryDispatcher<M, C> for HullContacts
where
    M: Default + Clone + Send + Sync,
    C: Default + Copy + Send + Sync,
{
    /// As parry does, but the parts of a shape come back here. The server makes no height field and no voxels.
    fn contact_manifolds(
        &self,
        pos12: &Pose,
        shape1: &dyn Shape,
        shape2: &dyn Shape,
        prediction: Real,
        manifolds: &mut Vec<ContactManifold<M, C>>,
        workspace: &mut Option<ContactManifoldsWorkspace>,
    ) -> Result<(), Unsupported> {
        let mesh = |shape: &dyn Shape| shape.shape_type() == ShapeType::TriMesh;
        match (shape1.as_composite_shape(), shape2.as_composite_shape()) {
            (Some(parts1), Some(parts2)) => contact_manifolds_composite_shape_composite_shape(self, pos12, parts1, parts2, prediction, manifolds, workspace),
            _ if mesh(shape1) || mesh(shape2) => contact_manifolds_trimesh_shape_shapes(self, pos12, shape1, shape2, prediction, manifolds, workspace),
            (Some(parts1), None) => contact_manifolds_composite_shape_shape(self, pos12, parts1, shape2, prediction, manifolds, workspace, false),
            (None, Some(parts2)) => contact_manifolds_composite_shape_shape(self, &pos12.inverse(), parts2, shape1, prediction, manifolds, workspace, true),
            (None, None) => {
                if manifolds.is_empty() {
                    manifolds.push(ContactManifold::new());
                }
                return self.contact_manifold_convex_convex(pos12, shape1, shape2, None, None, prediction, &mut manifolds[0]);
            }
        }
        Ok(())
    }

    fn contact_manifold_convex_convex(
        &self,
        pos12: &Pose,
        shape1: &dyn Shape,
        shape2: &dyn Shape,
        normal_constraints1: Option<&dyn NormalConstraints>,
        normal_constraints2: Option<&dyn NormalConstraints>,
        prediction: Real,
        manifold: &mut ContactManifold<M, C>,
    ) -> Result<(), Unsupported> {
        let (hull1, hull2) = (wide_hull(shape1), wide_hull(shape2));
        let ball = |shape: &dyn Shape| shape.shape_type() == ShapeType::Ball;
        if (hull1.is_some() || hull2.is_some()) && !ball(shape1) && !ball(shape2) {
            let part1 = hull1.as_ref().map(|hull| (hull as &dyn PolygonalFeatureMap, 0.0)).or_else(|| shape1.as_polygonal_feature_map());
            let part2 = hull2.as_ref().map(|hull| (hull as &dyn PolygonalFeatureMap, 0.0)).or_else(|| shape2.as_polygonal_feature_map());
            if let (Some((part1, border1)), Some((part2, border2))) = (part1, part2) {
                contact_manifold_pfm_pfm(pos12, part1, border1, normal_constraints1, part2, border2, normal_constraints2, prediction, manifold);
                // Parry adds the nearest point, often in the middle of the face. The solver keeps four points: it took the place of a corner.
                if manifold.points.len() > 4 && manifold.points.last().is_some_and(|point| point.fid1 == PackedFeatureId::UNKNOWN) {
                    manifold.points.pop();
                }
                return Ok(());
            }
        }
        DefaultQueryDispatcher.contact_manifold_convex_convex(pos12, shape1, shape2, normal_constraints1, normal_constraints2, prediction, manifold)
    }
}
