//! Draws the logo: a disc golf basket with rusty chains, as a screen print in a
//! few flat colours. The shapes and shadows come from a model in 3D.
//!
//! rustc -O render.rs -o /tmp/render && /tmp/render logo.png 1024 48
//! Add "small" at the end for fewer and thicker chains, for the browser tab, or
//! "square" for home screens, which round the corners themselves.
//!
//! The pictures in the folder above: logo.png is 256 pixels, favicon.png 64 (small)
//! and icon-192.png 192 (square). They are rendered larger and scaled down.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default)]
struct V(f32, f32, f32);
impl Add for V { type Output = V; fn add(self, o: V) -> V { V(self.0 + o.0, self.1 + o.1, self.2 + o.2) } }
impl Sub for V { type Output = V; fn sub(self, o: V) -> V { V(self.0 - o.0, self.1 - o.1, self.2 - o.2) } }
impl Mul<f32> for V { type Output = V; fn mul(self, k: f32) -> V { V(self.0 * k, self.1 * k, self.2 * k) } }
impl Mul for V { type Output = V; fn mul(self, o: V) -> V { V(self.0 * o.0, self.1 * o.1, self.2 * o.2) } }
impl Neg for V { type Output = V; fn neg(self) -> V { self * -1.0 } }
impl V {
    fn dot(self, o: V) -> f32 { self.0 * o.0 + self.1 * o.1 + self.2 * o.2 }
    fn cross(self, o: V) -> V { V(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0) }
    fn len(self) -> f32 { self.dot(self).sqrt() }
    fn unit(self) -> V { self * (1.0 / self.len().max(1e-9)) }
    fn mix(self, o: V, t: f32) -> V { self * (1.0 - t) + o * t }
    fn min(self, o: V) -> V { V(self.0.min(o.0), self.1.min(o.1), self.2.min(o.2)) }
    fn max(self, o: V) -> V { V(self.0.max(o.0), self.1.max(o.1), self.2.max(o.2)) }
    fn axis(self, i: usize) -> f32 { [self.0, self.1, self.2][i] }
    /// Two directions across this one.
    fn across(self) -> (V, V) {
        let other = if self.1.abs() < 0.9 { V(0.0, 1.0, 0.0) } else { V(1.0, 0.0, 0.0) };
        let u = other.cross(self).unit();
        (u, self.cross(u))
    }
}

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ z.wrapping_mul(2147483647)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffffff) as f32 / 16777215.0
}
fn noise(p: V) -> f32 {
    let (x, y, z) = (p.0.floor(), p.1.floor(), p.2.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v, w) = (s(p.0 - x), s(p.1 - y), s(p.2 - z));
    let (x, y, z) = (x as i32, y as i32, z as i32);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |y, z| l(hash(x, y, z), hash(x + 1, y, z), u);
    l(l(row(y, z), row(y + 1, z), v), l(row(y, z + 1), row(y + 1, z + 1), v), w)
}
#[derive(Clone, Copy, PartialEq)]
enum Kind { Steel, Rust, Pole }

/// A piece of wire. The directions at its ends make bends look round.
#[derive(Clone, Copy)]
struct Wire { a: V, b: V, r: f32, ta: V, tb: V, kind: Kind, seed: f32, worn: f32 }
impl Wire {
    fn hit(&self, o: V, d: V) -> Option<(f32, f32)> {
        let (ba, oa) = (self.b - self.a, o - self.a);
        let (baba, bard, baoa, rdoa, oaoa) = (ba.dot(ba), ba.dot(d), ba.dot(oa), d.dot(oa), oa.dot(oa));
        let a = baba - bard * bard;
        let b = baba * rdoa - baoa * bard;
        let c = baba * oaoa - baoa * baoa - self.r * self.r * baba;
        let h = b * b - a * c;
        if h < 0.0 { return None; }
        let t = (-b - h.sqrt()) / a.max(1e-9);
        let y = baoa + t * bard;
        if y > 0.0 && y < baba { return (t > 1e-3).then_some((t, y / baba)); }
        let end = y > 0.0;
        let oc = if end { o - self.b } else { oa };
        let (b, c) = (d.dot(oc), oc.dot(oc) - self.r * self.r);
        let h = b * b - c;
        if h <= 0.0 { return None; }
        let t = -b - h.sqrt();
        (t > 1e-3).then_some((t, if end { 1.0 } else { 0.0 }))
    }
    fn bounds(&self) -> (V, V) {
        let r = V(self.r, self.r, self.r);
        (self.a.min(self.b) - r, self.a.max(self.b) + r)
    }
}

struct Node { low: V, high: V, from: usize, count: usize, right: usize }
struct Scene { wires: Vec<Wire>, nodes: Vec<Node> }
impl Scene {
    fn new(wires: Vec<Wire>) -> Self {
        let mut s = Scene { wires, nodes: vec![] };
        let n = s.wires.len();
        s.build(0, n);
        s
    }
    fn build(&mut self, from: usize, to: usize) -> usize {
        let (mut low, mut high) = (V(1e9, 1e9, 1e9), V(-1e9, -1e9, -1e9));
        for w in &self.wires[from..to] {
            let (a, b) = w.bounds();
            low = low.min(a);
            high = high.max(b);
        }
        let me = self.nodes.len();
        self.nodes.push(Node { low, high, from, count: to - from, right: 0 });
        if to - from > 4 {
            let e = high - low;
            let axis = if e.0 > e.1 && e.0 > e.2 { 0 } else if e.1 > e.2 { 1 } else { 2 };
            let key = |w: &Wire| (w.a + w.b).axis(axis);
            self.wires[from..to].sort_by(|a, b| key(a).total_cmp(&key(b)));
            let mid = (from + to) / 2;
            self.build(from, mid);
            let right = self.build(mid, to);
            self.nodes[me].right = right;
            self.nodes[me].count = 0;
        }
        me
    }
    fn hit(&self, o: V, d: V) -> Option<(f32, f32, &Wire)> {
        let inv = V(1.0 / d.0, 1.0 / d.1, 1.0 / d.2);
        let (mut stack, mut top) = ([0usize; 64], 1);
        let mut best: Option<(f32, f32, &Wire)> = None;
        while top > 0 {
            top -= 1;
            let i = stack[top];
            let n = &self.nodes[i];
            let (a, b) = ((n.low - o) * inv, (n.high - o) * inv);
            let (near, far) = (a.min(b), a.max(b));
            let t0 = near.0.max(near.1).max(near.2).max(0.0);
            let t1 = far.0.min(far.1).min(far.2);
            if t0 > t1 || best.is_some_and(|b| t0 > b.0) { continue; }
            if n.count > 0 {
                for w in &self.wires[n.from..n.from + n.count] {
                    if let Some((t, y)) = w.hit(o, d) {
                        if best.is_none_or(|b| t < b.0) { best = Some((t, y, w)); }
                    }
                }
            } else {
                stack[top] = i + 1;
                stack[top + 1] = n.right;
                top += 2;
            }
        }
        best
    }
}

fn path(out: &mut Vec<Wire>, points: &[V], r: f32, kind: Kind, closed: bool, seed: f32) {
    let n = points.len();
    let dir = |i: usize| {
        let (p, q) = if closed { ((i + n - 1) % n, (i + 1) % n) } else { (i.saturating_sub(1), (i + 1).min(n - 1)) };
        (points[q] - points[p]).unit()
    };
    for i in 0..if closed { n } else { n - 1 } {
        let j = (i + 1) % n;
        out.push(Wire { a: points[i], b: points[j], r, ta: dir(i), tb: dir(j), kind, seed, worn: 1.0 });
    }
}
fn ring(out: &mut Vec<Wire>, radius: f32, y: f32, r: f32, kind: Kind) {
    let all: Vec<V> = (0..96).map(|i| at(radius, y, TAU * i as f32 / 96.0)).collect();
    path(out, &all, r, kind, true, y);
}
fn at(radius: f32, y: f32, angle: f32) -> V { V(radius * angle.sin(), y, radius * angle.cos()) }

/// Links along a curve of (distance from the pole, height). Every link is
/// as rusty as chance has it: some new, some spotted and some far gone.
fn chain(out: &mut Vec<Wire>, rng: &mut Rng, angle: f32, curve: &[(f32, f32)], size: f32) {
    let fine: Vec<V> = (0..=300)
        .map(|i| {
            // Catmull-Rom through the points
            let t = i as f32 / 300.0 * (curve.len() - 1) as f32;
            let k = (t as usize).min(curve.len() - 2);
            let f = t - k as f32;
            let g = |i: usize| curve[i.min(curve.len() - 1)];
            let (p, q, r, s) = (g(k.saturating_sub(1)), g(k), g(k + 1), g(k + 2));
            let c = |p: f32, q: f32, r: f32, s: f32| {
                q + 0.5 * f * (r - p + f * (2.0 * p - 5.0 * q + 4.0 * r - s + f * (3.0 * (q - r) + s - p)))
            };
            at(c(p.0, q.0, r.0, s.0), c(p.1, q.1, r.1, s.1), angle)
        })
        .collect();
    let (long, wide, wire) = (0.54 * size, 0.33 * size, 0.062 * size);
    let pitch = long - 4.0 * wire + 0.01;
    let (mut walked, mut next, mut turn) = (0.0, pitch * 0.5, rng.f() * 0.8);
    for p in fine.windows(2) {
        walked += (p[1] - p[0]).len();
        if walked < next { continue; }
        next += pitch;
        let shake = V(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 0.16;
        let along = ((p[1] - p[0]).unit() + shake).unit();
        let (u, v) = along.across();
        turn += PI / 2.0 + (rng.f() - 0.5) * 0.45;
        let side = u * turn.cos() + v * turn.sin();
        let (bend, straight) = (wide / 2.0 - wire, (long - wide) / 2.0);
        let points: Vec<V> = (0..24)
            .map(|i| {
                let a = TAU * (i as f32 + 0.5) / 24.0;
                let up = if a < PI { straight } else { -straight };
                p[0] + side * (bend * a.cos()) + along * (up + bend * a.sin())
            })
            .collect();
        let seed = rng.f();
        let first = out.len();
        path(out, &points, wire, Kind::Rust, true, seed);
        let worn = smooth(0.25, 0.75, rng.f());
        for w in &mut out[first..] {
            w.worn = worn;
        }
    }
}

fn basket(small: bool) -> Vec<Wire> {
    let mut out = vec![];
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let thick = if small { 2.6 } else { 1.75 };
    let (thin, bold) = (0.05 * thick, 0.065 * thick);
    use Kind::*;
    let line = |out: &mut Vec<Wire>, p: &[V], r, kind| path(out, p, r, kind, false, 0.3);
    line(&mut out, &[V(0.0, 0.55, 0.0), V(0.0, -13.0, 0.0)], if small { 0.46 } else { 0.33 }, Pole);
    // The rack: a ring on spokes, with a hook outside it for every chain
    ring(&mut out, 2.75, 0.0, bold, Steel);
    ring(&mut out, 1.5, -0.22, thin, Steel);
    let outer = if small { 6 } else { 9 };
    for i in 0..outer {
        let a = TAU * (i as f32 + 0.5) / outer as f32;
        let hook = [(0.3, -0.62), (1.5, -0.3), (2.75, -0.1), (3.2, -0.06), (3.36, -0.14), (3.38, -0.3), (3.26, -0.42), (3.1, -0.38)];
        line(&mut out, &hook.map(|(r, y)| at(r, y, a)), thin, Steel);
    }
    // The chains bow outwards and gather at the pole, down in the basket
    let size = if small { 2.9 } else { 2.0 };
    let rows: &[(usize, &[(f32, f32)])] = &[
        (outer, &[(3.26, -0.36), (3.08, -2.0), (2.68, -3.9), (2.05, -5.7), (1.2, -7.2), (0.4, -8.1)]),
        (if small { 0 } else { 4 }, &[(1.5, -0.3), (1.38, -2.2), (1.2, -4.2), (0.9, -6.0), (0.4, -7.5)]),
    ];
    for (row, (count, curve)) in rows.iter().enumerate() {
        for i in 0..*count {
            let wobble = if row == 0 { 0.0 } else { 0.1 };
            let a = TAU * (i as f32 + 0.5) / *count as f32 + (rng.f() - 0.5) * wobble;
            chain(&mut out, &mut rng, a, curve, size);
        }
    }
    if !small { ring(&mut out, 0.38, -8.05, 0.06, Rust); }
    // The basket
    for (radius, y) in [(4.05, -6.3), (3.92, -7.6), (3.4, -8.95)] {
        ring(&mut out, radius, y, bold, Steel);
    }
    let ribs = if small { 7 } else { 11 };
    for i in 0..ribs {
        let a = TAU * (i as f32 + 0.5) / ribs as f32 + 0.1;
        // Hooked over the rim, and in to the pole below
        let mut rib: Vec<V> = (0..=8)
            .map(|k| {
                let t = PI * k as f32 / 8.0;
                at(4.05 - 0.14 * t.cos(), -6.27 + 0.16 * t.sin(), a)
            })
            .collect();
        rib.insert(0, at(3.91, -6.53, a));
        rib.extend([at(4.05, -7.15, a), at(3.87, -8.0, a), at(3.5, -8.85, a), at(3.4, -9.0, a), at(3.15, -9.05, a)]);
        if i % 2 == 0 { rib.push(at(0.3, -9.1, a)); }
        line(&mut out, &rib, thin, Steel);
    }
    out
}

const GROUND: V = V(27.0, 46.0, 38.0);
/// From light to shade.
const STEEL: [V; 3] = [V(244.0, 234.0, 211.0), V(203.0, 196.0, 174.0), V(134.0, 143.0, 129.0)];
const RUST: [V; 3] = [V(232.0, 132.0, 58.0), V(205.0, 88.0, 36.0), V(138.0, 58.0, 32.0)];
const STEEL_BEHIND: [V; 2] = [V(112.0, 128.0, 115.0), V(72.0, 91.0, 80.0)];
const RUST_BEHIND: [V; 2] = [V(130.0, 63.0, 35.0), V(88.0, 48.0, 32.0)];

fn rusty(w: &Wire, p: V) -> bool {
    match w.kind {
        // A link is mostly one or the other, and some are half of each
        Kind::Rust => noise(p * 2.2 + V(w.seed * 31.0, 0.0, 0.0)) * 0.5 + w.worn > 0.75,
        Kind::Steel => noise(p * 1.5 + V(2.0, 5.0, 3.0)) > 0.60,
        Kind::Pole => false,
    }
}

/// The colour of a spot: one of the inks, or the ground where it is in shadow.
fn ink(scene: &Scene, eye: V, d: V, small: bool) -> V {
    let Some((t, y, w)) = scene.hit(eye, d) else { return GROUND };
    let p = eye + d * t;
    let tangent = w.ta.mix(w.tb, y).unit();
    let raw = (p - w.a.mix(w.b, y)).unit();
    let n = (raw - tangent * raw.dot(tangent)).unit();
    // A gap around every shape keeps those in front apart from those behind
    // (measured across the wire, as those that lead away from the eye have no edge)
    let across = (d - tangent * d.dot(tangent)).unit();
    if -across.dot(n) < if small { 0.30 } else { 0.36 } { return GROUND; }
    let light = V(-0.62, 0.42, 0.66).unit();
    let uneven = (noise(p * 2.6) - 0.5) * 0.22;
    let mut tone = n.dot(light) + uneven;
    if tone < -0.22 { return GROUND; }
    if let Some((far, _, _)) = scene.hit(p + raw * 0.02, light) {
        if far < 0.7 && !small && w.kind != Kind::Pole { tone = tone.min(0.1); }
    }
    let rust = rusty(w, p);
    if p.2 < -0.45 {
        return if rust { RUST_BEHIND } else { STEEL_BEHIND }[usize::from(tone < 0.3)];
    }
    let step = if tone > 0.66 { 0 } else if tone > 0.2 { 1 } else { 2 };
    if rust { RUST[step] } else { STEEL[step] }
}

/// An uncompressed PNG.
fn png(size: usize, rgba: &[u8]) -> Vec<u8> {
    let crc = |data: &[u8]| {
        !data.iter().fold(!0u32, |mut c, b| {
            c ^= u32::from(*b);
            for _ in 0..8 { c = if c & 1 == 1 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }; }
            c
        })
    };
    let mut raw = vec![];
    for row in rgba.chunks(size * 4) {
        raw.push(0);
        raw.extend(row);
    }
    let mut z = vec![0x78, 1];
    let blocks = raw.chunks(65535).count();
    for (i, b) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == blocks) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(b);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), x| {
        let a = (a + u32::from(*x)) % 65521;
        (a, (b + a) % 65521)
    });
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = vec![];
    head.extend((size as u32).to_be_bytes());
    head.extend((size as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    for (name, data) in [(b"IHDR", head), (b"IDAT", z), (b"IEND", vec![])] {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [&name[..], &data].concat();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (size, samples): (usize, usize) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let small = args.get(4).is_some_and(|a| a == "small");
    let square = args.get(4).is_some_and(|a| a == "square");
    let wires = basket(small);
    // The camera is a little above
    let middle = V(0.0, -4.75, 0.0);
    let back = V(0.0, 0.17, 1.0).unit();
    let (right, up) = (V(1.0, 0.0, 0.0), back.cross(V(1.0, 0.0, 0.0)));
    let (far, reach) = (38.0, 6.2);
    let scene = Scene::new(wires);
    let eye = middle + back * far;
    let half = reach + 0.03;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![vec![0u8; size * 4]; size]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let y = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if y >= size { break; }
                let mut row = vec![0u8; size * 4];
                for x in 0..size {
                    let mut rng = Rng(((y * size + x) as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15) | 1);
                    let (mut sum, mut seen) = (V::default(), 0.0);
                    for _ in 0..samples {
                        let px = ((x as f32 + rng.f()) / size as f32 * 2.0 - 1.0) * half;
                        let py = (1.0 - (y as f32 + rng.f()) / size as f32 * 2.0) * half;
                        if !square && (px * px + py * py).sqrt() > reach { continue; }
                        sum = sum + ink(&scene, eye, (right * px + up * py - back * far).unit(), small);
                        seen += 1.0;
                    }
                    if seen > 0.0 {
                        let c = sum * (1.0 / seen);
                        for (k, v) in [c.0, c.1, c.2, seen / samples as f32 * 255.0].into_iter().enumerate() {
                            row[x * 4 + k] = (v + 0.5) as u8;
                        }
                    }
                }
                rows.lock().unwrap()[y] = row;
            });
        }
    });
    let all = rows.into_inner().unwrap().concat();
    std::fs::write(&args[1], png(size, &all)).unwrap();
}
