//! Uniform spatial grid (counting sort) for neighbour lookups.

use bevy::prelude::*;

pub struct Grid {
    origin: Vec3,
    inv_cell: f32,
    /// Cells in use this rebuild (the y extent shrinks to the highest bean).
    dims: [usize; 3],
    max_dims: [usize; 3],
    /// `start[c]..start[c + 1]` indexes `sorted` for cell `c`.
    start: Vec<u32>,
    sorted: Vec<u32>,
    cell_of: Vec<u32>,
    cursor: Vec<u32>,
}

impl Grid {
    /// A grid covering `min..max` with cubic cells of side `cell`. Points
    /// outside are clamped into the border cells.
    pub fn new(min: Vec3, max: Vec3, cell: f32) -> Self {
        let size = ((max - min) / cell).ceil().max(Vec3::ONE);
        let dims = [size.x as usize, size.y as usize, size.z as usize];
        Self {
            origin: min,
            inv_cell: 1.0 / cell,
            dims,
            max_dims: dims,
            start: vec![0; dims[0] * dims[1] * dims[2] + 1],
            sorted: Vec::new(),
            cell_of: Vec::new(),
            cursor: Vec::new(),
        }
    }

    pub fn cell_coords(&self, p: Vec3) -> [usize; 3] {
        let c = ((p - self.origin) * self.inv_cell).floor();
        [
            (c.x.max(0.0) as usize).min(self.dims[0] - 1),
            (c.y.max(0.0) as usize).min(self.dims[1] - 1),
            (c.z.max(0.0) as usize).min(self.dims[2] - 1),
        ]
    }

    fn cell_index(&self, c: [usize; 3]) -> usize {
        // z-major, so a run of z planes is one contiguous run of slots.
        (c[2] * self.dims[1] + c[1]) * self.dims[0] + c[0]
    }

    /// Rebuilds from `points` (indexed by id); only ids for which `active`
    /// is true are stored.
    pub fn rebuild(&mut self, points: &[Vec3], active: impl Fn(usize) -> bool) {
        // Only as many layers of cells as the highest bean needs: a settled
        // pile fills the bottom of a tall box, and the empty cells above it
        // would cost a prefix sum and a scan every sub-step.
        let top = points
            .iter()
            .enumerate()
            .filter(|&(i, _)| active(i))
            .fold(f32::MIN, |m, (_, p)| m.max(p.y));
        let layers = ((top - self.origin.y) * self.inv_cell).floor().max(0.0) as usize;
        let layers = layers.saturating_add(1);
        self.dims[1] = layers.min(self.max_dims[1]);
        let cells = self.dims[0] * self.dims[1] * self.dims[2];
        self.start[..=cells].fill(0);
        self.cell_of.clear();
        self.cell_of.resize(points.len(), u32::MAX);
        let mut n = 0;
        for (i, p) in points.iter().enumerate() {
            if active(i) {
                let c = self.cell_index(self.cell_coords(*p)) as u32;
                self.cell_of[i] = c;
                self.start[c as usize + 1] += 1;
                n += 1;
            }
        }
        for c in 0..cells {
            self.start[c + 1] += self.start[c];
        }
        self.sorted.clear();
        self.sorted.resize(n, 0);
        // Second pass: place ids at a moving cursor per cell.
        self.cursor.clear();
        self.cursor.extend_from_slice(&self.start[..=cells]);
        for (i, &c) in self.cell_of.iter().enumerate() {
            if c != u32::MAX {
                let at = &mut self.cursor[c as usize];
                self.sorted[*at as usize] = i as u32;
                *at += 1;
            }
        }
    }

    /// The stored ids in cell order. A "slot" is an index into this slice.
    pub fn ids(&self) -> &[u32] {
        &self.sorted
    }

    /// Number of z planes (the unit the pair search is split into).
    pub fn planes(&self) -> usize {
        self.dims[2]
    }

    /// First slot of z plane `z` (`z == planes()` gives the slot count).
    pub fn plane_start(&self, z: usize) -> usize {
        self.start[z * self.dims[1] * self.dims[0]] as usize
    }

    /// Calls `f(a, b)` once for every pair of stored ids that share a cell or
    /// sit in neighbouring cells (so every pair closer than one cell size is
    /// included). Visits each cell and its 13 "forward" neighbours only.
    #[cfg(test)]
    pub fn for_each_pair(&self, mut f: impl FnMut(u32, u32)) {
        self.for_each_slot_pair(0, self.dims[2], |a, b| {
            f(self.sorted[a as usize], self.sorted[b as usize])
        });
    }

    /// Like `for_each_pair`, but passes slots (indices into [`Grid::ids`]),
    /// and only for pairs whose first cell lies in z planes `z0..z1`. The
    /// second slot of a pair is always greater than the first, and lies in
    /// plane `z1` at most.
    pub fn for_each_slot_pair(&self, z0: usize, z1: usize, mut f: impl FnMut(u32, u32)) {
        let [dx, dy, dz] = self.dims;
        for z in z0..z1 {
            for y in 0..dy {
                for x in 0..dx {
                    let c = self.cell_index([x, y, z]);
                    let (a0, a1) = (self.start[c], self.start[c + 1]);
                    if a0 == a1 {
                        continue;
                    }
                    for a in a0..a1 {
                        for b in a + 1..a1 {
                            f(a, b);
                        }
                    }
                    // Forward half of the 26 neighbours: the next cell in x,
                    // the row y+1, then the nine of plane z+1, each as a
                    // contiguous x-run.
                    let mut run = |y2: usize, z2: usize, x0: usize, x1: usize| {
                        let row = self.cell_index([0, y2, z2]);
                        let (b0, b1) = (self.start[row + x0], self.start[row + x1 + 1]);
                        for a in a0..a1 {
                            for b in b0..b1 {
                                f(a, b);
                            }
                        }
                    };
                    let (xl, xh) = (x.saturating_sub(1), (x + 1).min(dx - 1));
                    if x + 1 < dx {
                        run(y, z, x + 1, x + 1);
                    }
                    if y + 1 < dy {
                        run(y + 1, z, xl, xh);
                    }
                    if z + 1 < dz {
                        for y2 in y.saturating_sub(1)..=(y + 1).min(dy - 1) {
                            run(y2, z + 1, xl, xh);
                        }
                    }
                }
            }
        }
    }

    /// Ids stored in the 3x3x3 cells around `p`, passed to `f`.
    #[cfg(test)]
    pub fn for_each_near(&self, p: Vec3, mut f: impl FnMut(u32)) {
        let [cx, cy, cz] = self.cell_coords(p);
        for y in cy.saturating_sub(1)..=(cy + 1).min(self.dims[1] - 1) {
            for z in cz.saturating_sub(1)..=(cz + 1).min(self.dims[2] - 1) {
                let row = self.cell_index([0, y, z]);
                let lo = row + cx.saturating_sub(1);
                let hi = row + (cx + 1).min(self.dims[0] - 1);
                // Cells along x are contiguous, so one range covers three.
                let (a, b) = (self.start[lo] as usize, self.start[hi + 1] as usize);
                for &id in &self.sorted[a..b] {
                    f(id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    }

    #[test]
    fn neighbours_match_brute_force() {
        let cell = 0.02;
        let mut g = Grid::new(Vec3::splat(-0.5), Vec3::splat(0.5), cell);
        let mut seed = 7;
        let pts: Vec<Vec3> = (0..500)
            .map(|_| Vec3::new(lcg(&mut seed), lcg(&mut seed), lcg(&mut seed)) - Vec3::splat(0.5))
            .collect();
        g.rebuild(&pts, |_| true);
        for (i, p) in pts.iter().enumerate() {
            let mut found = Vec::new();
            g.for_each_near(*p, |j| found.push(j as usize));
            // Anything within one cell size must be found.
            for (j, q) in pts.iter().enumerate() {
                if p.distance(*q) < cell {
                    assert!(found.contains(&j), "{i} misses {j}");
                }
            }
            // No duplicates and itself is present.
            let mut s = found.clone();
            s.sort_unstable();
            s.dedup();
            assert_eq!(s.len(), found.len());
            assert!(found.contains(&i));
        }
    }

    #[test]
    fn pairs_match_brute_force_and_are_unique() {
        let cell = 0.05;
        let mut g = Grid::new(Vec3::splat(-0.5), Vec3::splat(0.5), cell);
        let mut seed = 11;
        let pts: Vec<Vec3> = (0..400)
            .map(|_| Vec3::new(lcg(&mut seed), lcg(&mut seed), lcg(&mut seed)) - Vec3::splat(0.5))
            .collect();
        g.rebuild(&pts, |_| true);
        let mut got = std::collections::HashSet::new();
        g.for_each_pair(|a, b| {
            let key = (a.min(b), a.max(b));
            assert_ne!(a, b);
            assert!(got.insert(key), "pair {key:?} twice");
        });
        for i in 0..pts.len() {
            for j in i + 1..pts.len() {
                if pts[i].distance(pts[j]) < cell {
                    assert!(got.contains(&(i as u32, j as u32)), "{i} {j} missing");
                }
            }
        }
    }

    #[test]
    fn inactive_points_are_skipped_and_outsiders_clamped() {
        let mut g = Grid::new(Vec3::ZERO, Vec3::splat(1.0), 0.1);
        let pts = [Vec3::splat(0.5), Vec3::splat(0.5), Vec3::splat(9.0)];
        g.rebuild(&pts, |i| i != 1);
        let mut found = Vec::new();
        g.for_each_near(Vec3::splat(0.5), |j| found.push(j));
        assert_eq!(found, [0]);
        let mut far = Vec::new();
        g.for_each_near(Vec3::splat(1.0), |j| far.push(j));
        assert_eq!(far, [2], "out-of-range points live in the border cell");
    }
}
