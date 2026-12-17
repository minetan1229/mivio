use std::collections::HashMap;
use std::sync::Arc;

use crate::index::PictureType;

pub const DEFAULT_CACHE_BUDGET_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    pub index: usize,
    pub pts: i64,
    pub width: u32,
    pub height: u32,
    pub picture_type: PictureType,
    pub rgba: Vec<u8>,
}

impl DecodedFrame {
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }

    pub fn opaque_rgba(&self) -> Vec<u8> {
        let mut out = self.rgba.clone();
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        out
    }
}

#[derive(Debug)]
struct CacheNode {
    frame: Arc<DecodedFrame>,
    prev: Option<usize>,
    next: Option<usize>,
}

#[derive(Debug)]
pub struct FrameCache {
    budget_bytes: usize,
    used_bytes: usize,
    entries: HashMap<usize, CacheNode>,
    head: Option<usize>,
    tail: Option<usize>,
    revision: u64,
}

impl FrameCache {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            used_bytes: 0,
            entries: HashMap::new(),
            head: None,
            tail: None,
            revision: 0,
        }
    }

    pub fn with_default_budget() -> Self {
        Self::new(DEFAULT_CACHE_BUDGET_BYTES)
    }

    pub const fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    pub const fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, frame_index: usize) -> bool {
        self.entries.contains_key(&frame_index)
    }

    pub fn cached_indices(&self) -> Vec<usize> {
        let mut keys: Vec<usize> = self.entries.keys().copied().collect();
        keys.sort_unstable();
        keys
    }

    pub fn get(&mut self, frame_index: usize) -> Option<Arc<DecodedFrame>> {
        let frame = self.entries.get(&frame_index)?.frame.clone();
        self.move_to_tail(frame_index);
        Some(frame)
    }

    pub fn insert(&mut self, frame: Arc<DecodedFrame>) -> bool {
        let frame_bytes = frame.byte_len();
        if frame_bytes > self.budget_bytes {
            return false;
        }
        let key = frame.index;
        if self.entries.contains_key(&key) {
            self.remove_entry(key);
        }

        while self.used_bytes.saturating_add(frame_bytes) > self.budget_bytes {
            let Some(oldest) = self.head else {
                break;
            };
            self.remove_entry(oldest);
        }

        let prev_tail = self.tail;
        if let Some(t) = prev_tail {
            if let Some(node) = self.entries.get_mut(&t) {
                node.next = Some(key);
            }
        } else {
            self.head = Some(key);
        }
        self.tail = Some(key);
        self.used_bytes = self.used_bytes.saturating_add(frame_bytes);
        self.entries.insert(
            key,
            CacheNode {
                frame,
                prev: prev_tail,
                next: None,
            },
        );
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.head = None;
        self.tail = None;
        self.used_bytes = 0;
        self.revision = self.revision.wrapping_add(1);
    }

    fn move_to_tail(&mut self, key: usize) {
        if self.tail == Some(key) {
            return;
        }
        let Some((prev, next)) = self.entries.get(&key).map(|n| (n.prev, n.next)) else {
            return;
        };
        if let Some(p) = prev {
            if let Some(node) = self.entries.get_mut(&p) {
                node.next = next;
            }
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(node) = self.entries.get_mut(&n) {
                node.prev = prev;
            }
        }
        let old_tail = self.tail;
        if let Some(t) = old_tail {
            if let Some(node) = self.entries.get_mut(&t) {
                node.next = Some(key);
            }
        } else {
            self.head = Some(key);
        }
        if let Some(node) = self.entries.get_mut(&key) {
            node.prev = old_tail;
            node.next = None;
        }
        self.tail = Some(key);
    }

    fn remove_entry(&mut self, key: usize) {
        let Some(node) = self.entries.remove(&key) else {
            return;
        };
        self.used_bytes = self.used_bytes.saturating_sub(node.frame.byte_len());
        if let Some(p) = node.prev {
            if let Some(prev_node) = self.entries.get_mut(&p) {
                prev_node.next = node.next;
            }
        } else {
            self.head = node.next;
        }
        if let Some(n) = node.next {
            if let Some(next_node) = self.entries.get_mut(&n) {
                next_node.prev = node.prev;
            }
        } else {
            self.tail = node.prev;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_frame(index: usize, bytes: usize) -> Arc<DecodedFrame> {
        Arc::new(DecodedFrame {
            index,
            pts: index as i64 * 1000,
            width: 2,
            height: 2,
            picture_type: PictureType::I,
            rgba: vec![0u8; bytes],
        })
    }

    #[test]
    fn evicts_least_recently_used_within_strict_budget() {
        let mut cache = FrameCache::new(100);
        assert!(cache.insert(fake_frame(0, 40)));
        assert!(cache.insert(fake_frame(1, 40)));
        assert_eq!(cache.used_bytes(), 80);

        assert!(cache.get(0).is_some());
        assert!(cache.insert(fake_frame(2, 40)));

        assert!(cache.contains(0));
        assert!(!cache.contains(1));
        assert!(cache.contains(2));
        assert!(cache.used_bytes() <= 100);
    }

    #[test]
    fn skips_single_frame_exceeding_budget_without_exceeding_cap() {
        let mut cache = FrameCache::new(64);
        assert!(cache.insert(fake_frame(0, 32)));
        assert!(!cache.insert(fake_frame(1, 128)));
        assert!(cache.contains(0));
        assert!(!cache.contains(1));
        assert_eq!(cache.used_bytes(), 32);
    }

    #[test]
    fn overwrite_and_repeated_touch_preserve_o1_lru_links() {
        let mut cache = FrameCache::new(120);
        assert!(cache.insert(fake_frame(0, 40)));
        assert!(cache.insert(fake_frame(1, 40)));
        assert!(cache.insert(fake_frame(2, 40)));
        assert!(cache.insert(fake_frame(0, 40)));
        assert!(cache.get(1).is_some());
        assert!(cache.insert(fake_frame(3, 40)));
        assert!(!cache.contains(2));
        assert!(cache.contains(0));
        assert!(cache.contains(1));
        assert!(cache.contains(3));
        assert_eq!(cache.used_bytes(), 120);
    }

    #[test]
    fn opaque_rgba_forces_alpha_channel_to_255() {
        let frame = DecodedFrame {
            index: 0,
            pts: 0,
            width: 1,
            height: 1,
            picture_type: PictureType::I,
            rgba: vec![10, 20, 30, 0],
        };
        assert_eq!(frame.opaque_rgba(), vec![10, 20, 30, 255]);
    }
}
