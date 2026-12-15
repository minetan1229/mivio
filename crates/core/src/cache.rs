use std::collections::{HashMap, VecDeque};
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
pub struct FrameCache {
    budget_bytes: usize,
    used_bytes: usize,
    entries: HashMap<usize, Arc<DecodedFrame>>,
    lru_order: VecDeque<usize>,
}

impl FrameCache {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            used_bytes: 0,
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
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
        let frame = self.entries.get(&frame_index)?.clone();
        self.touch(frame_index);
        Some(frame)
    }

    pub fn insert(&mut self, frame: Arc<DecodedFrame>) -> bool {
        let frame_bytes = frame.byte_len();
        if frame_bytes > self.budget_bytes {
            return false;
        }
        let key = frame.index;
        if let Some(prev) = self.entries.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(prev.byte_len());
            self.remove_from_order(key);
        }

        while self.used_bytes.saturating_add(frame_bytes) > self.budget_bytes {
            let Some(oldest) = self.lru_order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.used_bytes = self.used_bytes.saturating_sub(evicted.byte_len());
            }
        }

        self.used_bytes = self.used_bytes.saturating_add(frame_bytes);
        self.entries.insert(key, frame);
        self.lru_order.push_back(key);
        true
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
        self.used_bytes = 0;
    }

    fn touch(&mut self, frame_index: usize) {
        self.remove_from_order(frame_index);
        self.lru_order.push_back(frame_index);
    }

    fn remove_from_order(&mut self, frame_index: usize) {
        if let Some(pos) = self.lru_order.iter().position(|&k| k == frame_index) {
            self.lru_order.remove(pos);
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
