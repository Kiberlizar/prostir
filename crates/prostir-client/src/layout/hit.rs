//! Where a ray meets a monitor, flat or curved, and the point on its image.

use glam::{Quat, Vec2, Vec3};
use prostir_layout::m;

use super::Placement;

#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

/// Distance along the ray to the monitor surface and the hit point in monitor-local
/// coordinates, if the ray goes through it.
pub fn hit(ray: Ray, p: &Placement, height: f32) -> Option<(f32, Vec2)> {
    let normal = p.rotation * Vec3::Z;
    let denom = ray.dir.dot(normal);
    if denom.abs() < 1e-4 {
        return None;
    }
    let t = (p.position - ray.origin).dot(normal) / denom;
    if t <= 0.0 {
        return None;
    }
    let local = p.rotation.inverse() * (ray.origin + ray.dir * t - p.position);
    (local.x.abs() <= p.width / 2.0 && local.y.abs() <= height / 2.0)
        .then_some((t, Vec2::new(local.x, local.y)))
}

/// A curved monitor: the part of a cylinder (axis along the monitor's up) whose
/// chord is the flat monitor, so curved neighbours still meet edge to edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylinder {
    /// Centre of the cylinder; the visible arc lies along its rotation's -Z.
    pub center: Vec3,
    pub radius: f32,
    pub central_angle: f32,
}

impl Cylinder {
    pub fn new(p: &Placement, radius: f32) -> Self {
        let half = p.width / 2.0;
        let radius = prostir_layout::space::arc_radius(p.width, radius);
        let normal = p.rotation * Vec3::Z;
        Self {
            center: p.position + normal * (radius * radius - half * half).sqrt(),
            radius,
            central_angle: 2.0 * m::asin(half / radius),
        }
    }

    /// Arc length, i.e. how wide the image is laid out on the cylinder.
    pub fn arc_length(&self) -> f32 {
        self.radius * self.central_angle
    }
}

/// A ray hit on a monitor (flat or curved): distance, the hit point in flat-monitor
/// coordinates (x right, y up, metres from the centre), the world point and the
/// surface normal facing the viewer.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub t: f32,
    pub local: Vec2,
    pub point: Vec3,
    pub normal: Vec3,
}

pub fn hit_surface(ray: Ray, p: &Placement, height: f32, curve_radius: Option<f32>) -> Option<Hit> {
    let Some(radius) = curve_radius else {
        let (t, local) = hit(ray, p, height)?;
        return Some(Hit {
            t,
            local,
            point: ray.origin + ray.dir * t,
            normal: p.rotation * Vec3::Z,
        });
    };
    let c = Cylinder::new(p, radius);
    let inv = p.rotation.inverse();
    let o = inv * (ray.origin - c.center);
    let d = inv * ray.dir;
    // (o.x + t d.x)² + (o.z + t d.z)² = r²
    let a = d.x * d.x + d.z * d.z;
    if a < 1e-8 {
        return None;
    }
    let b = 2.0 * (o.x * d.x + o.z * d.z);
    let cc = o.x * o.x + o.z * o.z - c.radius * c.radius;
    let disc = b * b - 4.0 * a * cc;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let mut roots = [(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)];
    roots.sort_by(f32::total_cmp);
    roots.into_iter().filter(|t| *t > 0.0).find_map(|t| {
        let q = o + d * t;
        let angle = m::atan2(q.x, -q.z);
        if angle.abs() > c.central_angle / 2.0 || q.y.abs() > height / 2.0 {
            return None;
        }
        let point = ray.origin + ray.dir * t;
        let normal = p.rotation * Vec3::new(-q.x, 0.0, -q.z).normalize();
        // Flat-equivalent coordinate: position along the chord.
        let local = Vec2::new(c.radius * m::sin(angle), q.y);
        Some(Hit {
            t,
            local,
            point,
            normal,
        })
    })
}

/// A point near a monitor (a fingertip): where it is against its surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Against {
    /// The flat-equivalent point on it, as [`Hit::local`].
    pub local: Vec2,
    /// How far in front of the surface (negative: behind it).
    pub z: f32,
    /// The point of the surface it is over, and the surface's normal there.
    pub point: Vec3,
    pub normal: Vec3,
}

/// Where `at` is against the monitor at `p`, `height` high, on a cylinder of
/// `curve_radius` (none: flat); `None` beside it (not over its surface).
pub fn against(p: &Placement, height: f32, curve_radius: Option<f32>, at: Vec3) -> Option<Against> {
    let inv = p.rotation.inverse();
    match curve_radius {
        None => {
            let l = inv * (at - p.position);
            let normal = p.rotation * Vec3::Z;
            (l.x.abs() <= p.width / 2.0 && l.y.abs() <= height / 2.0).then(|| Against {
                local: Vec2::new(l.x, l.y),
                z: l.z,
                point: at - normal * l.z,
                normal,
            })
        }
        Some(radius) => {
            let c = Cylinder::new(p, radius);
            let q = inv * (at - c.center);
            let r = m::hypot(q.x, q.z).max(1e-4);
            let angle = m::atan2(q.x, -q.z);
            if angle.abs() > c.central_angle / 2.0 || q.y.abs() > height / 2.0 {
                return None;
            }
            Some(Against {
                local: Vec2::new(c.radius * m::sin(angle), q.y),
                z: c.radius - r,
                point: c.center
                    + p.rotation * Vec3::new(q.x / r * c.radius, q.y, q.z / r * c.radius),
                normal: p.rotation * Vec3::new(-q.x / r, 0.0, -q.z / r),
            })
        }
    }
}

/// Where `local` (a hit's flat-equivalent point) lies across the image: 0..=1 from
/// the top left. On a curve the image is laid out along the arc.
pub fn image_uv(p: &Placement, height: f32, curve_radius: Option<f32>, local: Vec2) -> Vec2 {
    let v = 0.5 - local.y / height;
    let u = match curve_radius {
        None => local.x / p.width + 0.5,
        Some(radius) => {
            let c = Cylinder::new(p, radius);
            m::asin((local.x / c.radius).clamp(-1.0, 1.0)) / c.central_angle + 0.5
        }
    };
    Vec2::new(u.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
}

/// The world point at `uv` (0..=1 from the top left) of a monitor's image, on its
/// surface (the reverse of [`image_uv`]), and how the surface turns there: its
/// rotation's Z out of the surface, Y up the monitor. On a curve, the plane that
/// touches the cylinder there.
pub fn image_frame(
    p: &Placement,
    height: f32,
    curve_radius: Option<f32>,
    uv: Vec2,
) -> (Vec3, Quat) {
    let y = (0.5 - uv.y) * height;
    match curve_radius {
        None => (
            p.position + p.rotation * Vec3::new((uv.x - 0.5) * p.width, y, 0.0),
            p.rotation,
        ),
        Some(radius) => {
            let c = Cylinder::new(p, radius);
            let angle = (uv.x - 0.5) * c.central_angle;
            let q = Vec3::new(c.radius * m::sin(angle), y, -c.radius * m::cos(angle));
            // The normal there is the monitor's turned about its up by -angle.
            (
                c.center + p.rotation * q,
                p.rotation * Quat::from_rotation_y(-angle),
            )
        }
    }
}

/// How wide a monitor's image is laid out, in metres: across, or along its arc.
pub fn image_width(p: &Placement, curve_radius: Option<f32>) -> f32 {
    match curve_radius {
        None => p.width,
        Some(radius) => Cylinder::new(p, radius).arc_length(),
    }
}

/// The world point at `uv` (0..=1 from the top left) of a monitor's image, just in
/// front of it, and the surface normal there.
pub fn image_point(
    p: &Placement,
    height: f32,
    curve_radius: Option<f32>,
    uv: Vec2,
) -> (Vec3, Vec3) {
    let y = (0.5 - uv.y) * height;
    match curve_radius {
        None => {
            let normal = p.rotation * Vec3::Z;
            let point = p.position + p.rotation * Vec3::new((uv.x - 0.5) * p.width, y, 0.0);
            (point + normal * 0.004, normal)
        }
        Some(radius) => {
            let c = Cylinder::new(p, radius);
            let angle = (uv.x - 0.5) * c.central_angle;
            let q = Vec3::new(c.radius * m::sin(angle), y, -c.radius * m::cos(angle));
            let normal = p.rotation * Vec3::new(-q.x, 0.0, -q.z).normalize();
            (c.center + p.rotation * q + normal * 0.004, normal)
        }
    }
}
