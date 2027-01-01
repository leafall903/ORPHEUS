//! CASC `0x12` AI tactical volume navigation graph (`data/navigation/<XXXX>.json.gz`).

use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap},
    io,
};

use serde::Deserialize;

use crate::static_ray::Vec3;

#[derive(Clone, Debug, Deserialize)]
struct RawTacticalFile {
    map: String,
    volumes: Vec<TacticalVolume>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TacticalVolume {
    pub origin: [i32; 3],
    pub size: [i32; 3],
    pub floor: [f64; 3],
    pub neighbours: Vec<usize>,
    pub walkable: [u32; 4],
}

impl TacticalVolume {
    fn contains_xz(&self, x: f64, z: f64) -> bool {
        let ox = f64::from(self.origin[0]);
        let oz = f64::from(self.origin[2]);
        let sx = f64::from(self.size[0].max(0));
        let sz = f64::from(self.size[2].max(0));
        x >= ox && x <= ox + sx && z >= oz && z <= oz + sz
    }

    fn contains_point(&self, [x, y, z]: Vec3) -> bool {
        let oy = f64::from(self.origin[1]);
        let sy = f64::from(self.size[1].max(0));
        self.contains_xz(x, z) && y >= oy - 0.5 && y <= oy + sy + 1.5
    }

    fn is_walkable(&self) -> bool {
        self.walkable.iter().any(|&word| word != 0)
    }
}

/// Directed/undirected navigation graph loaded from CASC map chunk `0x12` document 1.
#[derive(Clone, Debug)]
pub struct TacticalVolumeGraph {
    pub map: String,
    volumes: Vec<TacticalVolume>,
}

impl TacticalVolumeGraph {
    pub fn from_json_bytes(bytes: &[u8]) -> io::Result<Self> {
        let raw: RawTacticalFile = serde_json::from_slice(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        Ok(Self {
            map: raw.map,
            volumes: raw.volumes,
        })
    }

    pub fn volumes(&self) -> &[TacticalVolume] {
        &self.volumes
    }

    /// Locate the best walkable tactical volume containing `point`, or the nearest
    /// walkable volume floor within horizontal and vertical tolerance.
    pub fn volume_at(&self, point: Vec3) -> Option<usize> {
        if !point.into_iter().all(f64::is_finite) {
            return None;
        }
        let containing = self
            .volumes
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_walkable() && v.contains_point(point))
            .min_by(|(_, a), (_, b)| dist_sq(a.floor, point).total_cmp(&dist_sq(b.floor, point)))
            .map(|(idx, _)| idx);
        if containing.is_some() {
            return containing;
        }
        self.volumes
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_walkable())
            .min_by(|(_, a), (_, b)| dist_sq(a.floor, point).total_cmp(&dist_sq(b.floor, point)))
            .filter(|(_, v)| dist_sq(v.floor, point) <= 16.0 * 16.0)
            .map(|(idx, _)| idx)
    }

    /// Plan a bounded A* path over the CASC `0x12` tactical volume graph.
    pub fn find_path(&self, start: Vec3, goal: Vec3, max_visited: usize) -> Option<Vec<Vec3>> {
        if max_visited == 0
            || !start.into_iter().all(f64::is_finite)
            || !goal.into_iter().all(f64::is_finite)
        {
            return None;
        }
        let start_idx = self.volume_at(start)?;
        let goal_idx = self.volume_at(goal)?;
        if start_idx == goal_idx {
            return Some(vec![start, goal]);
        }

        let mut open = BinaryHeap::new();
        let mut g_score: HashMap<usize, f64> = HashMap::new();
        let mut came_from: HashMap<usize, usize> = HashMap::new();
        g_score.insert(start_idx, 0.0);
        open.push(OpenNode {
            index: start_idx,
            score: dist(self.volumes[start_idx].floor, self.volumes[goal_idx].floor),
            cost: 0.0,
        });

        let mut visited = 0usize;
        while let Some(current) = open.pop() {
            if current.index == goal_idx {
                let mut chain = vec![goal];
                let mut cursor = goal_idx;
                while let Some(&prev) = came_from.get(&cursor) {
                    if prev == start_idx {
                        break;
                    }
                    chain.push(self.volumes[prev].floor);
                    cursor = prev;
                }
                chain.push(start);
                chain.reverse();
                return Some(chain);
            }
            if g_score
                .get(&current.index)
                .is_some_and(|&best| current.cost > best + 1.0e-9)
            {
                continue;
            }
            visited += 1;
            if visited >= max_visited {
                return None;
            }
            let curr_floor = self.volumes[current.index].floor;
            for &next in &self.volumes[current.index].neighbours {
                if next >= self.volumes.len() || !self.volumes[next].is_walkable() {
                    continue;
                }
                let next_floor = self.volumes[next].floor;
                let tentative = current.cost + dist(curr_floor, next_floor);
                if g_score
                    .get(&next)
                    .is_some_and(|&best| tentative >= best - 1.0e-9)
                {
                    continue;
                }
                g_score.insert(next, tentative);
                came_from.insert(next, current.index);
                open.push(OpenNode {
                    index: next,
                    cost: tentative,
                    score: tentative + dist(next_floor, self.volumes[goal_idx].floor),
                });
            }
        }
        None
    }
}

fn dist_sq(a: Vec3, b: Vec3) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn dist(a: Vec3, b: Vec3) -> f64 {
    dist_sq(a, b).sqrt()
}

#[derive(PartialEq)]
struct OpenNode {
    index: usize,
    score: f64,
    cost: f64,
}

impl Eq for OpenNode {}

impl PartialOrd for OpenNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OpenNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| other.cost.total_cmp(&self.cost))
            .then_with(|| other.index.cmp(&self.index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_shortest_path_across_tactical_volume_neighbours() {
        let json = r#"{
            "map": "0x080000000000005B",
            "chunk": "0x0BC000120000005B",
            "volumes": [
                {"origin": [0, 0, 0], "size": [4, 2, 4], "floor": [2.0, 0.0, 2.0], "neighbours": [1], "walkable": [1, 0, 0, 0]},
                {"origin": [4, 0, 0], "size": [4, 2, 4], "floor": [6.0, 0.0, 2.0], "neighbours": [0, 2], "walkable": [1, 0, 0, 0]},
                {"origin": [8, 0, 0], "size": [4, 2, 4], "floor": [10.0, 0.0, 2.0], "neighbours": [1], "walkable": [1, 0, 0, 0]}
            ]
        }"#;
        let graph = TacticalVolumeGraph::from_json_bytes(json.as_bytes()).unwrap();
        let path = graph
            .find_path([1.0, 0.0, 2.0], [11.0, 0.0, 2.0], 64)
            .unwrap();
        assert_eq!(path.len(), 3);
        assert_eq!(path[0], [1.0, 0.0, 2.0]);
        assert_eq!(path[1], [6.0, 0.0, 2.0]);
        assert_eq!(path[2], [11.0, 0.0, 2.0]);
    }
}
