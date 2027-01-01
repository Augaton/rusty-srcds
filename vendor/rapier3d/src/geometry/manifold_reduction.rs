use crate::geometry::{Contact, ContactManifold};
use crate::math::Real;

/// What the height of a corner above the deepest one costs, in the choice of the two points on the sides of a slow
/// body. Without it, a corner in the air takes the place of one that the body rests on: that side falls, is pushed
/// back up, and the body rocks for good. More than half of the weapons of the game never slept. Any cost from 40 to
/// 100 does as well.
const SIDE_HEIGHT_COST: Real = 60.0;
/// The speed along the contact under which a body is slow, in meters per second. The law of rolling needs the corners
/// that come next, even in the air: with this cost, a wheel lost half of its way.
pub(crate) const SLOW: Real = 0.15;

pub(crate) fn reduce_manifold_naive(
    manifold: &ContactManifold,
    selected: &mut [usize; 4],
    num_selected: &mut usize,
    slow: bool,
    keep: impl Fn(&Contact) -> bool,
) {
    if manifold.points.len() <= 4 {
        return;
    }

    let cost = if slow { SIDE_HEIGHT_COST } else { 0.0 };

    // 1. Find the deepest contact.
    *selected = [usize::MAX; 4];
    let kept = |i: usize| keep(&manifold.points[i]);

    let mut deepest_dist = Real::MAX;
    for (i, pt) in manifold.points.iter().enumerate() {
        if pt.dist < deepest_dist && kept(i) {
            deepest_dist = pt.dist;
            selected[0] = i;
        }
    }

    if selected[0] == usize::MAX {
        *num_selected = 0;
        return;
    }

    // 2. Find the point that is the furthest from the deepest point. Its height above that one counts
    // against it: else the other end of the edge that a long prism rolls on gives its place to a corner
    // in the air, and that end falls.
    let selected_a = manifold.points[selected[0]].local_p1;
    let mut furthest_dist = -Real::MAX;
    for (i, pt) in manifold.points.iter().enumerate() {
        let dist = (pt.local_p1 - selected_a).length() - (pt.dist - deepest_dist);
        if i != selected[0] && dist > furthest_dist && kept(i) {
            furthest_dist = dist;
            selected[1] = i;
        }
    }

    if selected[1] == usize::MAX {
        *num_selected = 1;
        return;
    }

    // 3. Now find the two points furthest from the segment we built so far.
    let selected_b = manifold.points[selected[1]].local_p1;

    if selected_a == selected_b {
        *num_selected = 1;
        return;
    }

    let selected_ab = selected_b - selected_a;
    let tangent = selected_ab.cross(manifold.local_n1);

    // Find the points that minimize and maximize the dot product with the tangent.
    let mut min_dot = Real::MAX;
    let mut max_dot = -Real::MAX;
    for (i, pt) in manifold.points.iter().enumerate() {
        if i == selected[0] || i == selected[1] || !kept(i) {
            continue;
        }

        let dot = (pt.local_p1 - selected_a).dot(tangent);
        let high = (pt.dist - deepest_dist) * cost * tangent.length();
        if dot + high < min_dot {
            min_dot = dot + high;
            selected[2] = i;
        }

        if dot - high > max_dot {
            max_dot = dot - high;
            selected[3] = i;
        }
    }

    // Two of the points on the other side can be as far from the segment, on a face with six corners or
    // more: keep the one opposite to the point found. A body that lands flat hits with a corner, then
    // with the opposite one.
    if min_dot < 0.0 && max_dot > 0.0 {
        let selected_d = manifold.points[selected[3]].local_p1;
        let mut furthest_dist = -Real::MAX;
        for (i, pt) in manifold.points.iter().enumerate() {
            let high = (pt.dist - deepest_dist) * cost;
            let dist = (pt.local_p1 - selected_d).length() - high;
            let dot = (pt.local_p1 - selected_a).dot(tangent) + high * tangent.length();
            if kept(i) && i != selected[0] && i != selected[1] && dot < 0.9 * min_dot && dist > furthest_dist {
                furthest_dist = dist;
                selected[2] = i;
            }
        }
    }

    if selected[2] == usize::MAX {
        *num_selected = 2;
    } else if selected[2] == selected[3] {
        *num_selected = 3;
    } else {
        *num_selected = 4;
    }
}
