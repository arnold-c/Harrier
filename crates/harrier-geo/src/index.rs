//! An R-tree of activity bounding boxes, so segment matching only looks at
//! activities that could pass through a segment.

use rstar::primitives::{GeomWithData, Rectangle};
use rstar::{AABB, RTree};

use crate::Bounds;

type Entry = GeomWithData<Rectangle<[f64; 2]>, i64>;

pub struct BoundsIndex {
    tree: RTree<Entry>,
}

fn rect(b: &Bounds) -> Rectangle<[f64; 2]> {
    Rectangle::from_corners([b.min_lon, b.min_lat], [b.max_lon, b.max_lat])
}

impl BoundsIndex {
    pub fn new(items: impl IntoIterator<Item = (i64, Bounds)>) -> Self {
        Self {
            tree: RTree::bulk_load(
                items
                    .into_iter()
                    .map(|(id, b)| Entry::new(rect(&b), id))
                    .collect(),
            ),
        }
    }

    pub fn insert(&mut self, id: i64, b: &Bounds) {
        self.tree.insert(Entry::new(rect(b), id));
    }

    /// Ids whose box intersects `b`, sorted.
    pub fn intersecting(&self, b: &Bounds) -> Vec<i64> {
        let env = AABB::from_corners([b.min_lon, b.min_lat], [b.max_lon, b.max_lat]);
        let mut ids: Vec<i64> = self
            .tree
            .locate_in_envelope_intersecting(env)
            .map(|e| e.data)
            .collect();
        ids.sort_unstable();
        ids
    }

    pub fn len(&self) -> usize {
        self.tree.size()
    }

    pub fn is_empty(&self) -> bool {
        self.tree.size() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_overlapping_boxes() {
        let b = |a: f64| Bounds {
            min_lat: a,
            min_lon: a,
            max_lat: a + 1.0,
            max_lon: a + 1.0,
        };
        let mut idx = BoundsIndex::new([(1, b(0.0)), (2, b(5.0))]);
        idx.insert(3, &b(0.5));
        assert_eq!(idx.intersecting(&b(0.8)), vec![1, 3]);
        assert_eq!(idx.len(), 3);
    }
}
