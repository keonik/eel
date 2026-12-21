//! The venn solver: areas in, circles and label points out, in the steps venn.js 2.0.0's
//! `VennDiagram` takes for the chart Mermaid 13 draws: a greedy start (and, from eight areas on,
//! a constrained MDS start when it does better), Nelder-Mead on the loss, then orientation and
//! packing of the clusters, scaling into the box, and the text centres. A port of
//! `packages/diagram-venn/src/solver` (itself a port of venn.js, MIT, Copyright (c) 2013 Ben
//! Frederickson, (c) 2021 Samuel Gratzl, and of fmin 0.0.4, BSD 3-Clause, Copyright 2016 Ben
//! Frederickson). The arithmetic and its order are theirs.

use std::collections::HashMap;

const SMALL: f64 = 1e-10;
const MAX_ITERATIONS: usize = 500;
/// the seed of the constrained MDS start's generator (Mermaid's `VENN_SEED`)
const VENN_SEED: u32 = 0x2f6b_5a1d;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

/// A set (one id) or an overlap (two or more) and its size.
#[derive(Clone, Debug)]
pub struct Area {
    pub sets: Vec<String>,
    pub size: f64,
}

/// one arc of an outline, from `p2` to `p1` on `circle`
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub circle: Circle,
    pub width: f64,
    pub p1: Pt,
    pub p2: Pt,
    pub large: bool,
    pub sweep: bool,
}

pub struct AreaStats {
    pub area: f64,
    pub arcs: Vec<Arc>,
}

/// the circles of a solved diagram by set id, in JS key order, and each area's label point
pub struct Solved {
    pub circles: Vec<Circle>,
    pub index: HashMap<String, usize>,
    /// by the sets of the area (ids joined with `\u{0}`)
    pub centres: HashMap<String, Centre>,
}

#[derive(Clone, Copy, Debug)]
pub struct Centre {
    pub x: f64,
    pub y: f64,
    pub disjoint: bool,
}

pub fn key_of(sets: &[String]) -> String {
    sets.join("\u{0}")
}

/// whether `k` is a JS array index (such keys come first in a JS object's key order)
fn array_index(k: &str) -> Option<u32> {
    let b = k.as_bytes();
    if b.is_empty() || b.len() > 10 || !b.iter().all(u8::is_ascii_digit) || (b[0] == b'0' && b.len() > 1) {
        return None;
    }
    k.parse::<u64>().ok().filter(|&v| v < 4_294_967_295).map(|v| v as u32)
}

/// the order `Object.keys` lists keys inserted in the order of `keys`
pub fn js_key_order(keys: &[String]) -> Vec<usize> {
    let mut ints: Vec<(u32, usize)> = Vec::new();
    let mut rest: Vec<usize> = Vec::with_capacity(keys.len());
    for (i, k) in keys.iter().enumerate() {
        match array_index(k) {
            Some(n) => ints.push((n, i)),
            None => rest.push(i),
        }
    }
    if ints.is_empty() {
        return rest;
    }
    ints.sort_by_key(|&(n, _)| n);
    ints.into_iter().map(|(_, i)| i).chain(rest).collect()
}

/// a stable sort that never panics, whatever the comparison returns (JS `sort` with NaN)
fn stable_sort<T: Clone>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> f64) {
    // insertion sort: stable, and v is short or nearly sorted where it is called repeatedly
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && cmp(&v[j - 1], &v[j]) > 0.0 {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}

fn merge_sort<T: Clone>(v: &mut Vec<T>, cmp: &mut impl FnMut(&T, &T) -> f64) {
    if v.len() <= 16 {
        stable_sort(v, cmp);
        return;
    }
    let mut right = v.split_off(v.len() / 2);
    merge_sort(v, cmp);
    merge_sort(&mut right, cmp);
    let left = std::mem::take(v);
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if cmp(&left[i], &right[j]) > 0.0 {
            v.push(right[j].clone());
            j += 1;
        } else {
            v.push(left[i].clone());
            i += 1;
        }
    }
    v.extend_from_slice(&left[i..]);
    v.extend_from_slice(&right[j..]);
}

fn sort_by_diff<T: Clone>(v: &mut Vec<T>, mut cmp: impl FnMut(&T, &T) -> f64) {
    merge_sort(v, &mut cmp);
}

/// mulberry32, as Mermaid's `seededRandom`
fn seeded_random(seed: u32) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

pub fn distance(a: Pt, b: Pt) -> f64 {
    ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt()
}

fn pt(c: &Circle) -> Pt {
    Pt { x: c.x, y: c.y }
}

pub fn circle_area(r: f64, width: f64) -> f64 {
    r * r * (1.0 - width / r).acos() - (r - width) * (width * (2.0 * r - width)).sqrt()
}

pub fn circle_overlap(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        return std::f64::consts::PI * r1.min(r2) * r1.min(r2);
    }
    let w1 = r1 - (d * d - r2 * r2 + r1 * r1) / (2.0 * d);
    let w2 = r2 - (d * d - r1 * r1 + r2 * r2) / (2.0 * d);
    circle_area(r1, w1) + circle_area(r2, w2)
}

pub fn circle_circle_intersection(p1: &Circle, p2: &Circle) -> Vec<Pt> {
    let d = distance(pt(p1), pt(p2));
    let (r1, r2) = (p1.radius, p2.radius);
    if d >= r1 + r2 || d <= (r1 - r2).abs() {
        return Vec::new();
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).sqrt();
    let x0 = p1.x + (a * (p2.x - p1.x)) / d;
    let y0 = p1.y + (a * (p2.y - p1.y)) / d;
    let rx = -(p2.y - p1.y) * (h / d);
    let ry = -(p2.x - p1.x) * (h / d);
    vec![Pt { x: x0 + rx, y: y0 - ry }, Pt { x: x0 - rx, y: y0 + ry }]
}

pub fn get_center(points: &[Pt]) -> Pt {
    let (mut x, mut y) = (0.0, 0.0);
    for p in points {
        x += p.x;
        y += p.y;
    }
    Pt { x: x / points.len() as f64, y: y / points.len() as f64 }
}

#[derive(Clone, Copy)]
struct IPoint {
    x: f64,
    y: f64,
    parent: (usize, usize),
    angle: f64,
}

fn contained_in_circles(p: Pt, circles: &[Circle]) -> bool {
    circles.iter().all(|c| distance(p, pt(c)) < c.radius + SMALL)
}

fn smallest_arc(circles: &[Circle], p1: &IPoint, p2: &IPoint, mid: Pt) -> Option<Arc> {
    let mut arc: Option<Arc> = None;
    for parent in [p1.parent.0, p1.parent.1] {
        if p2.parent.0 != parent && p2.parent.1 != parent {
            continue;
        }
        let circle = circles[parent];
        let a1 = (p1.x - circle.x).atan2(p1.y - circle.y);
        let a2 = (p2.x - circle.x).atan2(p2.y - circle.y);
        let mut diff = a2 - a1;
        if diff < 0.0 {
            diff += 2.0 * std::f64::consts::PI;
        }
        let a = a2 - diff / 2.0;
        let mut width = distance(mid, Pt { x: circle.x + circle.radius * a.sin(), y: circle.y + circle.radius * a.cos() });
        if width > circle.radius * 2.0 {
            width = circle.radius * 2.0;
        }
        if arc.is_none_or(|x| x.width > width) {
            arc = Some(Arc { circle, width, p1: Pt { x: p1.x, y: p1.y }, p2: Pt { x: p2.x, y: p2.y }, large: width > circle.radius, sweep: true });
        }
    }
    arc
}

pub fn intersection_stats(circles: &[Circle]) -> AreaStats {
    let mut points: Vec<IPoint> = Vec::new();
    for i in 0..circles.len() {
        for j in i + 1..circles.len() {
            for p in circle_circle_intersection(&circles[i], &circles[j]) {
                if contained_in_circles(p, circles) {
                    points.push(IPoint { x: p.x, y: p.y, parent: (i, j), angle: 0.0 });
                }
            }
        }
    }
    let mut arc_area = 0.0;
    let mut polygon_area = 0.0;
    let mut arcs = Vec::new();
    if points.len() > 1 {
        let c = get_center(&points.iter().map(|p| Pt { x: p.x, y: p.y }).collect::<Vec<_>>());
        for p in points.iter_mut() {
            p.angle = (p.x - c.x).atan2(p.y - c.y);
        }
        sort_by_diff(&mut points, |a, b| b.angle - a.angle);
        let mut p2 = *points.last().unwrap();
        for p1 in &points {
            polygon_area += (p2.x + p1.x) * (p1.y - p2.y);
            let mid = Pt { x: (p1.x + p2.x) / 2.0, y: (p1.y + p2.y) / 2.0 };
            if let Some(arc) = smallest_arc(circles, p1, &p2, mid) {
                arc_area += circle_area(arc.circle.radius, arc.width);
                arcs.push(arc);
                p2 = *p1;
            }
        }
    } else {
        let mut smallest = circles[0];
        for c in &circles[1..] {
            if c.radius < smallest.radius {
                smallest = *c;
            }
        }
        let disjoint = circles.iter().any(|c| distance(pt(c), pt(&smallest)) > (smallest.radius - c.radius).abs());
        if !disjoint {
            arc_area = smallest.radius * smallest.radius * std::f64::consts::PI;
            arcs.push(Arc {
                circle: smallest,
                p1: Pt { x: smallest.x, y: smallest.y + smallest.radius },
                p2: Pt { x: smallest.x - SMALL, y: smallest.y + smallest.radius },
                width: smallest.radius * 2.0,
                large: true,
                sweep: true,
            });
        }
    }
    polygon_area /= 2.0;
    AreaStats { area: arc_area + polygon_area, arcs }
}

pub fn intersection_area(circles: &[Circle]) -> f64 {
    intersection_stats(circles).area
}

fn bisect(f: impl Fn(f64) -> f64, from: f64, b: f64) -> Result<f64, String> {
    let max_iterations = 100;
    let tolerance = 1e-10;
    let mut a = from;
    let (fa, fb) = (f(a), f(b));
    let mut delta = b - a;
    if fa * fb > 0.0 {
        return Err("Initial bisect points must have opposite signs".into());
    }
    if fa == 0.0 {
        return Ok(a);
    }
    if fb == 0.0 {
        return Ok(b);
    }
    for _ in 0..max_iterations {
        delta /= 2.0;
        let mid = a + delta;
        let fm = f(mid);
        if fm * fa >= 0.0 {
            a = mid;
        }
        if delta.abs() < tolerance || fm == 0.0 {
            return Ok(mid);
        }
    }
    Ok(a + delta)
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut r = 0.0;
    for i in 0..a.len() {
        r += a[i] * b[i];
    }
    r
}

fn norm2(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn weighted_sum(ret: &mut [f64], w1: f64, v1: &[f64], w2: f64, v2: &[f64]) {
    for j in 0..ret.len() {
        ret[j] = w1 * v1[j] + w2 * v2[j];
    }
}

/// fmin's `nelderMead`: `(x, fx)` of the best point
fn nelder_mead(f: &mut dyn FnMut(&[f64]) -> f64, x0: &[f64], max_iterations: usize, min_error_delta: Option<f64>) -> (Vec<f64>, f64) {
    let non_zero_delta = 1.05;
    let zero_delta = 0.001;
    let min_error_delta_v = min_error_delta.unwrap_or(1e-6);
    let min_tolerance = min_error_delta.unwrap_or(1e-5);
    let (rho, chi, psi, sigma) = (1.0, 2.0, -0.5, 0.5);
    let n = x0.len();
    let mut simplex: Vec<(Vec<f64>, f64)> = Vec::with_capacity(n + 1);
    simplex.push((x0.to_vec(), f(x0)));
    for i in 0..n {
        let mut p = x0.to_vec();
        p[i] = if p[i] != 0.0 { p[i] * non_zero_delta } else { zero_delta };
        let fx = f(&p);
        simplex.push((p, fx));
    }
    let mut centroid = x0.to_vec();
    let mut reflected = x0.to_vec();
    let mut contracted = x0.to_vec();
    let mut expanded = x0.to_vec();
    let order = |a: &(Vec<f64>, f64), b: &(Vec<f64>, f64)| a.1 - b.1;
    for _ in 0..max_iterations {
        sort_by_diff(&mut simplex, order);
        let mut max_diff: f64 = 0.0;
        for i in 0..n {
            max_diff = max_diff.max((simplex[0].0[i] - simplex[1].0[i]).abs());
        }
        if (simplex[0].1 - simplex[n].1).abs() < min_error_delta_v && max_diff < min_tolerance {
            break;
        }
        for i in 0..n {
            centroid[i] = 0.0;
            for j in 0..n {
                centroid[i] += simplex[j].0[i];
            }
            centroid[i] /= n as f64;
        }
        let worst_fx = simplex[n].1;
        weighted_sum(&mut reflected, 1.0 + rho, &centroid, -rho, &simplex[n].0);
        let reflected_fx = f(&reflected);
        let update = |simplex: &mut Vec<(Vec<f64>, f64)>, v: &[f64], fx: f64| {
            simplex[n].0.copy_from_slice(v);
            simplex[n].1 = fx;
        };
        if reflected_fx < simplex[0].1 {
            weighted_sum(&mut expanded, 1.0 + chi, &centroid, -chi, &simplex[n].0);
            let expanded_fx = f(&expanded);
            if expanded_fx < reflected_fx {
                update(&mut simplex, &expanded, expanded_fx);
            } else {
                update(&mut simplex, &reflected, reflected_fx);
            }
        } else if reflected_fx >= simplex[n - 1].1 {
            let mut should_reduce = false;
            if reflected_fx > worst_fx {
                weighted_sum(&mut contracted, 1.0 + psi, &centroid, -psi, &simplex[n].0);
                let cfx = f(&contracted);
                if cfx < worst_fx {
                    update(&mut simplex, &contracted, cfx);
                } else {
                    should_reduce = true;
                }
            } else {
                weighted_sum(&mut contracted, 1.0 - psi * rho, &centroid, psi * rho, &simplex[n].0);
                let cfx = f(&contracted);
                if cfx < reflected_fx {
                    update(&mut simplex, &contracted, cfx);
                } else {
                    should_reduce = true;
                }
            }
            if should_reduce {
                for i in 1..simplex.len() {
                    let best = simplex[0].0.clone();
                    let mut p = std::mem::take(&mut simplex[i].0);
                    let old = p.clone();
                    weighted_sum(&mut p, 1.0 - sigma, &best, sigma, &old);
                    let fx = f(&p);
                    simplex[i] = (p, fx);
                }
            }
        } else {
            update(&mut simplex, &reflected, reflected_fx);
        }
    }
    sort_by_diff(&mut simplex, order);
    let best = simplex.swap_remove(0);
    (best.0, best.1)
}

struct Gp {
    x: Vec<f64>,
    fx: f64,
    fxprime: Vec<f64>,
}

type GradLoss<'a> = dyn FnMut(&[f64], &mut [f64]) -> f64 + 'a;

fn wolfe_line_search(f: &mut GradLoss, pk: &[f64], current: &Gp, next: &mut Gp, a0: f64) -> f64 {
    let phi0 = current.fx;
    let phi_prime0 = dot(&current.fxprime, pk);
    let mut phi;
    let mut phi_old = phi0;
    let mut phi_prime;
    let mut a_prev = 0.0;
    let mut a = if a0 != 0.0 { a0 } else { 1.0 };
    let (c1, c2) = (1e-6, 0.1);

    fn zoom(f: &mut GradLoss, pk: &[f64], current: &Gp, next: &mut Gp, lo: f64, high: f64, phi_at_lo: f64, phi0: f64, phi_prime0: f64, c1: f64, c2: f64) -> f64 {
        let (mut a_lo, mut a_high, mut phi_lo) = (lo, high, phi_at_lo);
        for _ in 0..16 {
            let a = (a_lo + a_high) / 2.0;
            weighted_sum(&mut next.x, 1.0, &current.x, a, pk);
            let phi = f(&next.x, &mut next.fxprime);
            next.fx = phi;
            let phi_prime = dot(&next.fxprime, pk);
            if phi > phi0 + c1 * a * phi_prime0 || phi >= phi_lo {
                a_high = a;
            } else {
                if phi_prime.abs() <= -c2 * phi_prime0 {
                    return a;
                }
                if phi_prime * (a_high - a_lo) >= 0.0 {
                    a_high = a_lo;
                }
                a_lo = a;
                phi_lo = phi;
            }
        }
        0.0
    }

    for iteration in 0..10 {
        weighted_sum(&mut next.x, 1.0, &current.x, a, pk);
        phi = f(&next.x, &mut next.fxprime);
        next.fx = phi;
        phi_prime = dot(&next.fxprime, pk);
        if phi > phi0 + c1 * a * phi_prime0 || (iteration > 0 && phi >= phi_old) {
            return zoom(f, pk, current, next, a_prev, a, phi_old, phi0, phi_prime0, c1, c2);
        }
        if phi_prime.abs() <= -c2 * phi_prime0 {
            return a;
        }
        if phi_prime >= 0.0 {
            return zoom(f, pk, current, next, a, a_prev, phi, phi0, phi_prime0, c1, c2);
        }
        phi_old = phi;
        a_prev = a;
        a *= 2.0;
    }
    a
}

fn conjugate_gradient(f: &mut GradLoss, initial: &[f64], max_iterations: usize) -> (Vec<f64>, f64) {
    let mut current = Gp { x: initial.to_vec(), fx: 0.0, fxprime: initial.to_vec() };
    let mut next = Gp { x: initial.to_vec(), fx: 0.0, fxprime: initial.to_vec() };
    let mut yk = initial.to_vec();
    let mut a = 1.0;
    current.fx = f(&current.x, &mut current.fxprime);
    let mut pk: Vec<f64> = current.fxprime.iter().map(|v| v * -1.0).collect();
    for _ in 0..max_iterations {
        a = wolfe_line_search(f, &pk, &current, &mut next, a);
        if a == 0.0 {
            for i in 0..pk.len() {
                pk[i] = current.fxprime[i] * -1.0;
            }
        } else {
            weighted_sum(&mut yk, 1.0, &next.fxprime, -1.0, &current.fxprime);
            let delta_k = dot(&current.fxprime, &current.fxprime);
            let beta_k = (dot(&yk, &next.fxprime) / delta_k).max(0.0);
            let old = pk.clone();
            weighted_sum(&mut pk, beta_k, &old, -1.0, &next.fxprime);
            std::mem::swap(&mut current, &mut next);
        }
        if norm2(&current.fxprime) <= 1e-5 {
            break;
        }
    }
    (current.x, current.fx)
}

/// an area with its sets as indexes into the solve's ids
#[derive(Clone)]
struct IArea {
    sets: Vec<usize>,
    size: f64,
}

struct Prob {
    ids: Vec<String>,
    /// `Object.keys` order of the ids
    order: Vec<usize>,
}

fn distance_from_intersect_area(r1: f64, r2: f64, overlap: f64) -> Result<f64, String> {
    if r1.min(r2) * r1.min(r2) * std::f64::consts::PI <= overlap + SMALL {
        return Ok((r1 - r2).abs());
    }
    bisect(|d| circle_overlap(r1, r2, d) - overlap, 0.0, r1 + r2)
}

/// one pair's term of the loss
fn pair_term(circles: &[Circle], area: &IArea) -> f64 {
    let (l, r) = (&circles[area.sets[0]], &circles[area.sets[1]]);
    let overlap = circle_overlap(l.radius, r.radius, distance(pt(l), pt(r)));
    (overlap - area.size) * (overlap - area.size)
}

fn loss_function(circles: &[Circle], overlaps: &[IArea]) -> f64 {
    let mut output = 0.0;
    for area in overlaps {
        if area.sets.len() == 1 {
            continue;
        }
        let overlap = if area.sets.len() == 2 {
            let (l, r) = (&circles[area.sets[0]], &circles[area.sets[1]]);
            circle_overlap(l.radius, r.radius, distance(pt(l), pt(r)))
        } else {
            let cs: Vec<Circle> = area.sets.iter().map(|&d| circles[d]).collect();
            intersection_area(&cs)
        };
        output += (overlap - area.size) * (overlap - area.size);
    }
    output
}

/// `areas` and every pair of sets with no overlap of its own at size 0
fn add_missing_areas(areas: &[Area]) -> Vec<Area> {
    let mut r: Vec<Area> = areas.to_vec();
    let mut ids: Vec<&str> = Vec::new();
    let mut pairs = std::collections::HashSet::new();
    for a in areas {
        if a.sets.len() == 1 {
            ids.push(&a.sets[0]);
        } else if a.sets.len() == 2 {
            pairs.insert((a.sets[0].as_str(), a.sets[1].as_str()));
            pairs.insert((a.sets[1].as_str(), a.sets[0].as_str()));
        }
    }
    ids.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    for i in 0..ids.len() {
        for j in i + 1..ids.len() {
            if !pairs.contains(&(ids[i], ids[j])) {
                r.push(Area { sets: vec![ids[i].to_string(), ids[j].to_string()], size: 0.0 });
            }
        }
    }
    r
}

fn greedy_layout(p: &Prob, areas: &[IArea]) -> Result<Vec<Circle>, String> {
    let n = p.ids.len();
    let mut circles = vec![Circle { x: 1e10, y: 1e10, radius: 0.0 }; n];
    let mut sizes = vec![0.0; n];
    struct Ov {
        set: usize,
        size: f64,
        weight: f64,
    }
    let mut set_overlaps: Vec<Vec<Ov>> = (0..n).map(|_| Vec::new()).collect();
    for a in areas {
        if a.sets.len() == 1 {
            let s = a.sets[0];
            circles[s] = Circle { x: 1e10, y: 1e10, radius: (a.size / std::f64::consts::PI).sqrt() };
            sizes[s] = a.size;
            set_overlaps[s] = Vec::new();
        }
    }
    let pairs: Vec<IArea> = areas.iter().filter(|a| a.sets.len() == 2).cloned().collect();
    for cur in &pairs {
        let (l, r) = (cur.sets[0], cur.sets[1]);
        let mut weight = 1.0;
        if cur.size + SMALL >= sizes[l].min(sizes[r]) {
            weight = 0.0;
        }
        set_overlaps[l].push(Ov { set: r, size: cur.size, weight });
        set_overlaps[r].push(Ov { set: l, size: cur.size, weight });
    }
    let mut most: Vec<(usize, f64)> = Vec::new();
    for &s in &p.order {
        let mut size = 0.0;
        for o in &set_overlaps[s] {
            size += o.size * o.weight;
        }
        most.push((s, size));
    }
    sort_by_diff(&mut most, |a, b| b.1 - a.1);
    let mut positioned = vec![false; n];
    // the loss over `pairs`, term by term (`terms`), and the pairs each set is in
    let mut involving: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, a) in pairs.iter().enumerate() {
        involving[a.sets[0]].push(k);
        if a.sets[1] != a.sets[0] {
            involving[a.sets[1]].push(k);
        }
    }
    let mut terms: Vec<f64> = pairs.iter().map(|a| pair_term(&circles, a)).collect();
    let first = most[0].0;
    circles[first].x = 0.0;
    circles[first].y = 0.0;
    for &k in &involving[first] {
        terms[k] = pair_term(&circles, &pairs[k]);
    }
    positioned[first] = true;
    for &(set_index, _) in most.iter().skip(1) {
        let mut overlap: Vec<(usize, f64)> = set_overlaps[set_index].iter().filter(|o| positioned[o.set]).map(|o| (o.set, o.size)).collect();
        let set_radius = circles[set_index].radius;
        sort_by_diff(&mut overlap, |a, b| b.1 - a.1);
        if overlap.is_empty() {
            return Err("missing pairwise overlap information".into());
        }
        let mut points: Vec<Pt> = Vec::new();
        for j in 0..overlap.len() {
            let p1 = circles[overlap[j].0];
            let d1 = distance_from_intersect_area(set_radius, p1.radius, overlap[j].1)?;
            points.push(Pt { x: p1.x + d1, y: p1.y });
            points.push(Pt { x: p1.x - d1, y: p1.y });
            points.push(Pt { y: p1.y + d1, x: p1.x });
            points.push(Pt { y: p1.y - d1, x: p1.x });
            for k in j + 1..overlap.len() {
                let p2 = circles[overlap[k].0];
                let d2 = distance_from_intersect_area(set_radius, p2.radius, overlap[k].1)?;
                points.extend(circle_circle_intersection(&Circle { x: p1.x, y: p1.y, radius: d1 }, &Circle { x: p2.x, y: p2.y, radius: d2 }));
            }
        }
        let mut best_loss = 1e50;
        let mut best_point = points[0];
        for point in &points {
            circles[set_index].x = point.x;
            circles[set_index].y = point.y;
            // only the pairs this set is in change; the loss is still summed in pair order
            for &k in &involving[set_index] {
                terms[k] = pair_term(&circles, &pairs[k]);
            }
            let mut local = 0.0;
            for t in &terms {
                local += *t;
            }
            if local < best_loss {
                best_loss = local;
                best_point = *point;
            }
        }
        circles[set_index].x = best_point.x;
        circles[set_index].y = best_point.y;
        for &k in &involving[set_index] {
            terms[k] = pair_term(&circles, &pairs[k]);
        }
        positioned[set_index] = true;
    }
    Ok(circles)
}

fn constrained_mds_layout(p: &Prob, areas: &[IArea], rng: &mut dyn FnMut() -> f64) -> Result<Vec<Circle>, String> {
    let restarts = 10;
    let mut sets: Vec<&IArea> = Vec::new();
    let mut setids = vec![usize::MAX; p.ids.len()];
    for a in areas {
        if a.sets.len() == 1 {
            setids[a.sets[0]] = sets.len();
            sets.push(a);
        }
    }
    let m = sets.len();
    let mut dists = vec![vec![0.0; m]; m];
    let mut constraints = vec![vec![0.0; m]; m];
    for cur in areas.iter().filter(|x| x.sets.len() == 2) {
        let (l, r) = (setids[cur.sets[0]], setids[cur.sets[1]]);
        let r1 = (sets[l].size / std::f64::consts::PI).sqrt();
        let r2 = (sets[r].size / std::f64::consts::PI).sqrt();
        let d = distance_from_intersect_area(r1, r2, cur.size)?;
        dists[l][r] = d;
        dists[r][l] = d;
        let mut c = 0.0;
        if cur.size + 1e-10 >= sets[l].size.min(sets[r].size) {
            c = 1.0;
        } else if cur.size <= 1e-10 {
            c = -1.0;
        }
        constraints[l][r] = c;
        constraints[r][l] = c;
    }
    let row_norms: Vec<f64> = dists.iter().map(|r| norm2(r)).collect();
    let norm = norm2(&row_norms) / m as f64;
    let distances: Vec<Vec<f64>> = dists.iter().map(|row| row.iter().map(|v| v / norm).collect()).collect();
    let mut obj = |x: &[f64], fxprime: &mut [f64]| -> f64 {
        for v in fxprime.iter_mut() {
            *v = 0.0;
        }
        let mut loss = 0.0;
        for i in 0..distances.len() {
            let (xi, yi) = (x[2 * i], x[2 * i + 1]);
            for j in i + 1..distances.len() {
                let (xj, yj) = (x[2 * j], x[2 * j + 1]);
                let dij = distances[i][j];
                let constraint = constraints[i][j];
                let sq = (xj - xi) * (xj - xi) + (yj - yi) * (yj - yi);
                let d = sq.sqrt();
                let delta = sq - dij * dij;
                if (constraint > 0.0 && d <= dij) || (constraint < 0.0 && d >= dij) {
                    continue;
                }
                loss += 2.0 * delta * delta;
                fxprime[2 * i] += 4.0 * delta * (xi - xj);
                fxprime[2 * i + 1] += 4.0 * delta * (yi - yj);
                fxprime[2 * j] += 4.0 * delta * (xj - xi);
                fxprime[2 * j + 1] += 4.0 * delta * (yj - yi);
            }
        }
        loss
    };
    let mut best: Option<(Vec<f64>, f64)> = None;
    for _ in 0..restarts {
        let initial: Vec<f64> = (0..distances.len() * 2).map(|_| rng()).collect();
        let cur = conjugate_gradient(&mut obj, &initial, MAX_ITERATIONS);
        if best.as_ref().is_none_or(|b| cur.1 < b.1) {
            best = Some(cur);
        }
    }
    let positions = best.unwrap().0;
    let mut circles = vec![Circle { x: 0.0, y: 0.0, radius: 0.0 }; p.ids.len()];
    for (i, set) in sets.iter().enumerate() {
        circles[set.sets[0]] = Circle { x: positions[2 * i] * norm, y: positions[2 * i + 1] * norm, radius: (set.size / std::f64::consts::PI).sqrt() };
    }
    Ok(circles)
}

fn fit_circles(p: &Prob, areas: &[Area], rng: &mut dyn FnMut() -> f64) -> Result<Vec<Circle>, String> {
    let all = add_missing_areas(areas);
    let idx: HashMap<&str, usize> = p.ids.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let iall: Vec<IArea> = all.iter().map(|a| IArea { sets: a.sets.iter().map(|s| idx[s.as_str()]).collect(), size: a.size }).collect();
    let mut circles = greedy_layout(p, &iall)?;
    if iall.len() >= 8 {
        let constrained = constrained_mds_layout(p, &iall, rng)?;
        let cl = loss_function(&constrained, &iall);
        let gl = loss_function(&circles, &iall);
        if cl + 1e-8 < gl {
            circles = constrained;
        }
    }
    let mut initial = Vec::with_capacity(2 * p.ids.len());
    for &s in &p.order {
        initial.push(circles[s].x);
        initial.push(circles[s].y);
    }
    let radii: Vec<f64> = p.order.iter().map(|&s| circles[s].radius).collect();
    let n = p.order.len();
    let mut current = circles.clone();
    let (positions, _) = nelder_mead(
        &mut |values: &[f64]| {
            for i in 0..n {
                let s = p.order[i];
                current[s] = Circle { x: values[2 * i], y: values[2 * i + 1], radius: radii[i] };
            }
            loss_function(&current, &iall)
        },
        &initial,
        MAX_ITERATIONS,
        None,
    );
    for i in 0..n {
        let s = p.order[i];
        circles[s].x = positions[2 * i];
        circles[s].y = positions[2 * i + 1];
    }
    Ok(circles)
}

// normalising and scaling (venn.js layout.js)

#[derive(Clone)]
struct SetCircle {
    id: usize,
    c: Circle,
}

#[derive(Clone)]
struct Cluster {
    circles: Vec<SetCircle>,
    size: f64,
    bounds: Bounds,
}

#[derive(Clone, Copy)]
struct Bounds {
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
}

fn bounding_box(circles: &[SetCircle]) -> Bounds {
    let mut b = Bounds { x_min: f64::INFINITY, x_max: f64::NEG_INFINITY, y_min: f64::INFINITY, y_max: f64::NEG_INFINITY };
    for s in circles {
        b.x_max = b.x_max.max(s.c.x + s.c.radius);
        b.x_min = b.x_min.min(s.c.x - s.c.radius);
        b.y_max = b.y_max.max(s.c.y + s.c.radius);
        b.y_min = b.y_min.min(s.c.y - s.c.radius);
    }
    b
}

fn orientate_circles(circles: &mut [SetCircle], orientation: f64) {
    sort_by_diff_slice(circles, |a, b| b.c.radius - a.c.radius);
    if !circles.is_empty() {
        let (lx, ly) = (circles[0].c.x, circles[0].c.y);
        for c in circles.iter_mut() {
            c.c.x -= lx;
            c.c.y -= ly;
        }
    }
    if circles.len() == 2 {
        let d = distance(pt(&circles[0].c), pt(&circles[1].c));
        if d < (circles[1].c.radius - circles[0].c.radius).abs() {
            circles[1].c.x = circles[0].c.x + circles[0].c.radius - circles[1].c.radius - 1e-10;
            circles[1].c.y = circles[0].c.y;
        }
    }
    if circles.len() > 1 {
        let rotation = circles[1].c.x.atan2(circles[1].c.y) - orientation;
        let (c, s) = (rotation.cos(), rotation.sin());
        for circle in circles.iter_mut() {
            let (x, y) = (circle.c.x, circle.c.y);
            circle.c.x = c * x - s * y;
            circle.c.y = s * x + c * y;
        }
    }
    if circles.len() > 2 {
        let mut angle = circles[2].c.x.atan2(circles[2].c.y) - orientation;
        while angle < 0.0 {
            angle += 2.0 * std::f64::consts::PI;
        }
        while angle > 2.0 * std::f64::consts::PI {
            angle -= 2.0 * std::f64::consts::PI;
        }
        if angle > std::f64::consts::PI {
            let slope = circles[1].c.y / (1e-10 + circles[1].c.x);
            for circle in circles.iter_mut() {
                let d = (circle.c.x + slope * circle.c.y) / (1.0 + slope * slope);
                circle.c.x = 2.0 * d - circle.c.x;
                circle.c.y = 2.0 * d * slope - circle.c.y;
            }
        }
    }
}

fn sort_by_diff_slice<T: Clone>(v: &mut [T], cmp: impl FnMut(&T, &T) -> f64) {
    let mut owned = v.to_vec();
    sort_by_diff(&mut owned, cmp);
    v.clone_from_slice(&owned);
}

fn disjoint_clusters(circles: &[SetCircle], ids: &[String]) -> Vec<Vec<SetCircle>> {
    let n = circles.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], x: usize) -> usize {
        let mut root = x;
        while parent[root] != root {
            root = parent[root];
        }
        let mut c = x;
        while parent[c] != root {
            let next = parent[c];
            parent[c] = root;
            c = next;
        }
        root
    }
    for i in 0..n {
        for j in i + 1..n {
            let max_distance = circles[i].c.radius + circles[j].c.radius;
            if distance(pt(&circles[i].c), pt(&circles[j].c)) + 1e-10 < max_distance {
                let (a, b) = (find(&mut parent, j), find(&mut parent, i));
                parent[a] = b;
            }
        }
    }
    // clusters keyed by the root's set id, in order of first appearance
    let mut keyed: Vec<(usize, Vec<SetCircle>)> = Vec::new();
    let mut at: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        let root = find(&mut parent, i);
        let k = circles[root].id;
        let slot = *at.entry(k).or_insert_with(|| {
            keyed.push((k, Vec::new()));
            keyed.len() - 1
        });
        keyed[slot].1.push(circles[i].clone());
    }
    // `Map` iterates in insertion order (not JS object order)
    let _ = ids;
    keyed.into_iter().map(|(_, c)| c).collect()
}

fn normalize_solution(circles_in: &[SetCircle], ids: &[String]) -> Vec<SetCircle> {
    let orientation = std::f64::consts::PI / 2.0;
    let mut clusters: Vec<Cluster> = disjoint_clusters(circles_in, ids)
        .into_iter()
        .map(|mut c| {
            orientate_circles(&mut c, orientation);
            let b = bounding_box(&c);
            Cluster { size: (b.x_max - b.x_min) * (b.y_max - b.y_min), bounds: b, circles: c }
        })
        .collect();
    sort_by_diff(&mut clusters, |a, b| b.size - a.size);
    let mut circles: Vec<SetCircle> = clusters[0].circles.clone();
    let mut return_bounds = clusters[0].bounds;
    let spacing = (return_bounds.x_max - return_bounds.x_min) / 50.0;
    let add_cluster = |cluster: Option<&Cluster>, right: bool, bottom: bool, rb: Bounds, circles: &mut Vec<SetCircle>| {
        let Some(cluster) = cluster else { return };
        let b = cluster.bounds;
        let x_offset;
        let y_offset;
        if right {
            x_offset = rb.x_max - b.x_min + spacing;
        } else {
            let mut xo = rb.x_max - b.x_max;
            let centreing = (b.x_max - b.x_min) / 2.0 - (rb.x_max - rb.x_min) / 2.0;
            if centreing < 0.0 {
                xo += centreing;
            }
            x_offset = xo;
        }
        if bottom {
            y_offset = rb.y_max - b.y_min + spacing;
        } else {
            let mut yo = rb.y_max - b.y_max;
            let centreing = (b.y_max - b.y_min) / 2.0 - (rb.y_max - rb.y_min) / 2.0;
            if centreing < 0.0 {
                yo += centreing;
            }
            y_offset = yo;
        }
        for c in &cluster.circles {
            let mut c = c.clone();
            c.c.x += x_offset;
            c.c.y += y_offset;
            circles.push(c);
        }
    };
    let mut index = 1;
    while index < clusters.len() {
        add_cluster(clusters.get(index), true, false, return_bounds, &mut circles);
        add_cluster(clusters.get(index + 1), false, true, return_bounds, &mut circles);
        add_cluster(clusters.get(index + 2), true, true, return_bounds, &mut circles);
        index += 3;
        return_bounds = bounding_box(&circles);
    }
    circles
}

fn scale_solution(circles: &[SetCircle], box_w: f64, box_h: f64, padding: f64) -> Vec<SetCircle> {
    let width = box_w - 2.0 * padding;
    let height = box_h - 2.0 * padding;
    let b = bounding_box(circles);
    if b.x_max == b.x_min || b.y_max == b.y_min {
        return circles.to_vec();
    }
    let xs = width / (b.x_max - b.x_min);
    let ys = height / (b.y_max - b.y_min);
    let scaling = ys.min(xs);
    let x_offset = (width - (b.x_max - b.x_min) * scaling) / 2.0;
    let y_offset = (height - (b.y_max - b.y_min) * scaling) / 2.0;
    circles
        .iter()
        .map(|c| SetCircle {
            id: c.id,
            c: Circle { radius: scaling * c.c.radius, x: padding + x_offset + (c.c.x - b.x_min) * scaling, y: padding + y_offset + (c.c.y - b.y_min) * scaling },
        })
        .collect()
}

fn circle_margin(current: Pt, interior: &[Circle], exterior: &[Circle]) -> f64 {
    let mut margin = interior[0].radius - distance(pt(&interior[0]), current);
    for c in &interior[1..] {
        let m = c.radius - distance(pt(c), current);
        if m <= margin {
            margin = m;
        }
    }
    for e in exterior {
        let m = distance(pt(e), current) - e.radius;
        if m <= margin {
            margin = m;
        }
    }
    margin
}

fn compute_text_centre(interior: &[Circle], exterior: &[Circle]) -> Centre {
    let mut points: Vec<Pt> = Vec::with_capacity(interior.len() * 5);
    for c in interior {
        points.push(Pt { x: c.x, y: c.y });
        points.push(Pt { x: c.x + c.radius / 2.0, y: c.y });
        points.push(Pt { x: c.x - c.radius / 2.0, y: c.y });
        points.push(Pt { x: c.x, y: c.y + c.radius / 2.0 });
        points.push(Pt { x: c.x, y: c.y - c.radius / 2.0 });
    }
    let mut initial = points[0];
    let mut margin = circle_margin(points[0], interior, exterior);
    for p in &points[1..] {
        let m = circle_margin(*p, interior, exterior);
        if m >= margin {
            initial = *p;
            margin = m;
        }
    }
    let (sol, _) = nelder_mead(&mut |p: &[f64]| -1.0 * circle_margin(Pt { x: p[0], y: p[1] }, interior, exterior), &[initial.x, initial.y], 500, Some(1e-10));
    let ret = Pt { x: sol[0], y: sol[1] };
    let mut valid = true;
    for i in interior {
        if distance(ret, pt(i)) > i.radius {
            valid = false;
            break;
        }
    }
    for e in exterior {
        if distance(ret, pt(e)) < e.radius {
            valid = false;
            break;
        }
    }
    if valid {
        return Centre { x: ret.x, y: ret.y, disjoint: false };
    }
    if interior.len() == 1 {
        return Centre { x: interior[0].x, y: interior[0].y, disjoint: false };
    }
    let stats = intersection_stats(interior);
    if stats.arcs.is_empty() {
        return Centre { x: 0.0, y: -1000.0, disjoint: true };
    }
    if stats.arcs.len() == 1 {
        return Centre { x: stats.arcs[0].circle.x, y: stats.arcs[0].circle.y, disjoint: false };
    }
    if !exterior.is_empty() {
        return compute_text_centre(interior, &[]);
    }
    let c = get_center(&stats.arcs.iter().map(|a| a.p1).collect::<Vec<_>>());
    Centre { x: c.x, y: c.y, disjoint: false }
}

fn overlapping_circles(ids: &[String], circles: &[Circle]) -> Vec<Vec<usize>> {
    let n = ids.len();
    let mut ret: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&circles[i], &circles[j]);
            let d = distance(pt(a), pt(b));
            if d + b.radius <= a.radius + 1e-10 {
                ret[j].push(i);
            } else if d + a.radius <= b.radius + 1e-10 {
                ret[i].push(j);
            }
        }
    }
    ret
}

/// the box a solution is scaled into
pub struct SolveBox {
    pub width: f64,
    pub height: f64,
    pub padding: f64,
}

/// Lay out `areas` in `bx`. Every set an overlap names must be one of `areas` with a size above
/// 0; no areas give no circles.
pub fn solve_venn(areas: &[Area], bx: &SolveBox) -> Result<Solved, String> {
    let mut ids: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for a in areas {
        if a.sets.len() == 1 && !index.contains_key(&a.sets[0]) {
            index.insert(a.sets[0].clone(), ids.len());
            ids.push(a.sets[0].clone());
        }
    }
    if areas.is_empty() || ids.is_empty() {
        return Ok(Solved { circles: Vec::new(), index: HashMap::new(), centres: HashMap::new() });
    }
    let order = js_key_order(&ids);
    let prob = Prob { ids, order };
    let mut rng = seeded_random(VENN_SEED);
    let fit = fit_circles(&prob, areas, &mut rng)?;
    // `fromObjectNotation`: the circles in key order, then normalised, then scaled
    let listed: Vec<SetCircle> = prob.order.iter().map(|&i| SetCircle { id: i, c: fit[i] }).collect();
    let normalized = normalize_solution(&listed, &prob.ids);
    // `toObjectNotation` then `Object.keys`: JS key order of the clusters' order
    let keys: Vec<String> = normalized.iter().map(|c| prob.ids[c.id].clone()).collect();
    let ord = js_key_order(&keys);
    let ordered: Vec<SetCircle> = ord.iter().map(|&i| normalized[i].clone()).collect();
    let scaled = scale_solution(&ordered, bx.width, bx.height, bx.padding);
    // the scaled circles, in the JS key order of what `scale_solution` returns (its own
    // `toObjectNotation`), which is `scaled`'s order re-sorted the same way
    let skeys: Vec<String> = scaled.iter().map(|c| prob.ids[c.id].clone()).collect();
    let sord = js_key_order(&skeys);
    let final_list: Vec<SetCircle> = sord.iter().map(|&i| scaled[i].clone()).collect();
    let out_ids: Vec<String> = final_list.iter().map(|c| prob.ids[c.id].clone()).collect();
    let out_circles: Vec<Circle> = final_list.iter().map(|c| c.c).collect();
    let out_index: HashMap<String, usize> = out_ids.iter().cloned().enumerate().map(|(i, s)| (s, i)).collect();

    let overlapped = overlapping_circles(&out_ids, &out_circles);
    let mut centres = HashMap::new();
    for area in areas {
        let key = key_of(&area.sets);
        if centres.contains_key(&key) {
            // the later of two areas with the same sets computes the same point
            continue;
        }
        let mut in_area = vec![false; out_ids.len()];
        let mut exclude = vec![false; out_ids.len()];
        for id in &area.sets {
            let i = out_index[id];
            in_area[i] = true;
            for &o in &overlapped[i] {
                exclude[o] = true;
            }
        }
        let mut interior = Vec::new();
        let mut exterior = Vec::new();
        for i in 0..out_ids.len() {
            if in_area[i] {
                interior.push(out_circles[i]);
            } else if !exclude[i] {
                exterior.push(out_circles[i]);
            }
        }
        centres.insert(key, compute_text_centre(&interior, &exterior));
    }
    Ok(Solved { circles: out_circles, index: out_index, centres })
}

/// the outline of the area inside every circle of `circles`; `None` when they share no area
pub fn intersection_area_path(circles: &[Circle]) -> Option<(Pt, Vec<(f64, bool, bool, Pt)>)> {
    if circles.is_empty() {
        return None;
    }
    let stats = intersection_stats(circles);
    if stats.arcs.is_empty() {
        return None;
    }
    if stats.arcs.len() == 1 {
        let c = stats.arcs[0].circle;
        let r = c.radius;
        return Some((Pt { x: c.x - r, y: c.y }, vec![(r, true, false, Pt { x: c.x - r + r * 2.0, y: c.y }), (r, true, false, Pt { x: c.x - r, y: c.y })]));
    }
    Some((stats.arcs[0].p2, stats.arcs.iter().map(|a| (a.circle.radius, a.large, a.sweep, a.p1)).collect()))
}
