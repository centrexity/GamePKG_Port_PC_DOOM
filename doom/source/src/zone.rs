// Zone allocator (z_zone.c/h).
//
// Tag values exactly as the enum in z_zone.h defines them:
//   PU_STATIC=1, PU_SOUND=2, PU_MUSIC=3, PU_FREE=4, PU_LEVEL=5,
//   PU_LEVSPEC=6, PU_PURGELEVEL=7, PU_CACHE=8, PU_NUM_TAGS=9.
// (The scaffold stub's 0/50/51/100 values do not match z_zone.h.)
//
// This is a first-fit allocator over the fixed buffer in Zone.mem,
// with the upstream semantics that matter here: allocations are
// 8-byte aligned, a split leaves a free fragment only when the
// remainder exceeds MINFRAGMENT (64) bytes, freeing merges with
// adjacent free blocks, and free_tags frees an inclusive tag range
// (Z_FreeTags). Unlike upstream Z_Malloc it never purges and never
// aborts: a full zone returns None. There is no per-block header
// stored in mem; block metadata lives in the blocks list, and a
// ZonePtr is the byte offset of the block's payload in mem.

pub const PU_STATIC: u32 = 1;
pub const PU_SOUND: u32 = 2;
pub const PU_MUSIC: u32 = 3;
pub const PU_FREE: u32 = 4;
pub const PU_LEVEL: u32 = 5;
pub const PU_LEVSPEC: u32 = 6;
pub const PU_PURGELEVEL: u32 = 7;
pub const PU_CACHE: u32 = 8;
pub const PU_NUM_TAGS: u32 = 9;

const ALIGN: usize = 8;
const MINFRAGMENT: usize = 64;

struct ZoneBlock {
    offset: usize,
    size: usize,
    tag: u32,
    free: bool,
}

pub struct Zone {
    pub mem: Vec<u8>,
    pub used_bytes: usize,
    blocks: Vec<ZoneBlock>,
}

pub struct ZonePtr(pub usize);

// Manual Copy/Clone (no derives in the guest): a ZonePtr is just
// an offset, and the by-value API (free/bytes/change_tag) must
// stay usable after the pointer is passed in.
impl Clone for ZonePtr {
    fn clone(&self) -> ZonePtr {
        ZonePtr(self.0)
    }
}

impl Copy for ZonePtr {}

impl Zone {
    pub fn new(capacity: usize) -> Zone {
        let mut blocks: Vec<ZoneBlock> = Vec::new();
        if capacity > 0 {
            blocks.push(ZoneBlock {
                offset: 0,
                size: capacity,
                tag: PU_FREE,
                free: true,
            });
        }
        Zone {
            mem: vec![0u8; capacity],
            used_bytes: 0,
            blocks: blocks,
        }
    }

    fn align_up(size: usize) -> usize {
        (size + ALIGN - 1) & !(ALIGN - 1)
    }

    // Index of the live block whose payload starts at ptr, if any.
    fn block_at(&self, ptr: ZonePtr) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.blocks.len() {
            if self.blocks[i].offset == ptr.0 && !self.blocks[i].free {
                return Some(i);
            }
            i = i + 1;
        }
        None
    }

    // Merge free block i with adjacent free blocks (by offset).
    fn coalesce(&mut self, i: usize) {
        // Merge with the next block if it is free and adjacent.
        if i + 1 < self.blocks.len() {
            let next_free = self.blocks[i + 1].free;
            let next_off = self.blocks[i + 1].offset;
            if next_free && next_off == self.blocks[i].offset + self.blocks[i].size {
                self.blocks[i].size = self.blocks[i].size + self.blocks[i + 1].size;
                self.blocks.remove(i + 1);
            }
        }
        // Merge with the previous block if it is free and adjacent.
        if i > 0 {
            let prev_free = self.blocks[i - 1].free;
            let prev_end = self.blocks[i - 1].offset + self.blocks[i - 1].size;
            if prev_free && prev_end == self.blocks[i].offset {
                self.blocks[i - 1].size = self.blocks[i - 1].size + self.blocks[i].size;
                self.blocks.remove(i);
            }
        }
    }

    pub fn alloc(&mut self, size: usize, tag: u32) -> Option<ZonePtr> {
        let need = Zone::align_up(if size == 0 { 1 } else { size });
        let mut i: usize = 0;
        while i < self.blocks.len() {
            if self.blocks[i].free && self.blocks[i].size >= need {
                let offset = self.blocks[i].offset;
                let rest = self.blocks[i].size - need;
                if rest > MINFRAGMENT {
                    // Split: live block of `need`, free remainder.
                    self.blocks[i].size = need;
                    self.blocks[i].tag = tag;
                    self.blocks[i].free = false;
                    self.blocks.insert(
                        i + 1,
                        ZoneBlock {
                            offset: offset + need,
                            size: rest,
                            tag: PU_FREE,
                            free: true,
                        },
                    );
                } else {
                    // Remainder too small to split; take the whole block.
                    self.blocks[i].tag = tag;
                    self.blocks[i].free = false;
                }
                self.used_bytes = self.used_bytes + self.blocks[i].size;
                return Some(ZonePtr(offset));
            }
            i = i + 1;
        }
        None
    }

    pub fn free(&mut self, ptr: ZonePtr) {
        let i = match self.block_at(ptr) {
            Some(i) => i,
            None => return,
        };
        self.used_bytes = self.used_bytes - self.blocks[i].size;
        self.blocks[i].tag = PU_FREE;
        self.blocks[i].free = true;
        self.coalesce(i);
    }

    pub fn free_tag(&mut self, tag: u32) {
        self.free_tags(tag, tag);
    }

    pub fn free_tags(&mut self, low: u32, high: u32) {
        // Collect offsets first: freeing mutates the block list.
        let mut targets: Vec<usize> = Vec::new();
        let mut i: usize = 0;
        while i < self.blocks.len() {
            let b = &self.blocks[i];
            if !b.free && b.tag >= low && b.tag <= high {
                targets.push(b.offset);
            }
            i = i + 1;
        }
        let mut j: usize = 0;
        while j < targets.len() {
            self.free(ZonePtr(targets[j]));
            j = j + 1;
        }
    }

    pub fn change_tag(&mut self, ptr: ZonePtr, tag: u32) {
        let i = match self.block_at(ptr) {
            Some(i) => i,
            None => return,
        };
        self.blocks[i].tag = tag;
    }

    pub fn bytes(&self, ptr: ZonePtr, len: usize) -> &[u8] {
        let i = match self.block_at(ptr) {
            Some(i) => i,
            None => return &[],
        };
        let avail = self.blocks[i].size;
        let n = if len < avail { len } else { avail };
        &self.mem[ptr.0..ptr.0 + n]
    }

    pub fn bytes_mut(&mut self, ptr: ZonePtr, len: usize) -> &mut [u8] {
        let i = match self.block_at(ptr) {
            Some(i) => i,
            None => return &mut [],
        };
        let avail = self.blocks[i].size;
        let n = if len < avail { len } else { avail };
        let start = ptr.0;
        &mut self.mem[start..start + n]
    }

    pub fn used(&self) -> usize {
        self.used_bytes
    }

    pub fn capacity(&self) -> usize {
        self.mem.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_values_match_z_zone_h() {
        assert_eq!(PU_STATIC, 1);
        assert_eq!(PU_SOUND, 2);
        assert_eq!(PU_MUSIC, 3);
        assert_eq!(PU_FREE, 4);
        assert_eq!(PU_LEVEL, 5);
        assert_eq!(PU_LEVSPEC, 6);
        assert_eq!(PU_PURGELEVEL, 7);
        assert_eq!(PU_CACHE, 8);
        assert_eq!(PU_NUM_TAGS, 9);
    }

    #[test]
    fn alloc_free_round_trip() {
        let mut z = Zone::new(1024);
        assert_eq!(z.capacity(), 1024);
        assert_eq!(z.used(), 0);
        let p = z.alloc(100, PU_STATIC).expect("alloc");
        assert_eq!(p.0, 0);
        assert!(z.used() >= 100);
        z.free(p);
        assert_eq!(z.used(), 0);
        // The whole zone is usable again after the free.
        let q = z.alloc(1024, PU_STATIC).expect("alloc after free");
        assert_eq!(q.0, 0);
        z.free(q);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn out_of_memory_returns_none() {
        let mut z = Zone::new(64);
        let p = z.alloc(64, PU_STATIC).expect("fits exactly");
        assert!(z.alloc(8, PU_STATIC).is_none());
        z.free(p);
        assert!(z.alloc(8, PU_STATIC).is_some());
    }

    #[test]
    fn free_tag_frees_only_that_tag() {
        let mut z = Zone::new(1024);
        let a = z.alloc(64, PU_LEVEL).expect("a");
        let b = z.alloc(64, PU_STATIC).expect("b");
        let c = z.alloc(64, PU_LEVEL).expect("c");
        z.free_tag(PU_LEVEL);
        // a and c are gone; b still holds its bytes.
        z.bytes_mut(b, 4)[0] = 0xaa;
        assert_eq!(z.bytes(b, 4)[0], 0xaa);
        assert_eq!(z.used(), 64);
        // Freed space is reusable.
        let d = z.alloc(64, PU_CACHE).expect("reuse freed level space");
        assert_eq!(d.0, a.0);
        z.free(b);
        z.free(c);
        z.free(d);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn free_tags_frees_inclusive_range() {
        let mut z = Zone::new(1024);
        let a = z.alloc(64, PU_LEVEL).expect("a");
        let b = z.alloc(64, PU_LEVSPEC).expect("b");
        let c = z.alloc(64, PU_STATIC).expect("c");
        z.free_tags(PU_LEVEL, PU_LEVSPEC);
        assert_eq!(z.used(), 64);
        z.free(a);
        z.free(b);
        z.free(c);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn bytes_written_through_bytes_mut_read_back() {
        let mut z = Zone::new(256);
        let p = z.alloc(16, PU_STATIC).expect("alloc");
        let w = z.bytes_mut(p, 16);
        let mut i: usize = 0;
        while i < 16 {
            w[i] = (i as u8) + 1;
            i = i + 1;
        }
        let r = z.bytes(p, 16);
        let mut j: usize = 0;
        while j < 16 {
            assert_eq!(r[j], (j as u8) + 1);
            j = j + 1;
        }
    }

    #[test]
    fn change_tag_moves_block_between_ranges() {
        let mut z = Zone::new(256);
        let p = z.alloc(64, PU_LEVEL).expect("alloc");
        z.change_tag(p, PU_STATIC);
        z.free_tag(PU_LEVEL);
        assert_eq!(z.used(), 64);
        z.free_tag(PU_STATIC);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn adjacent_frees_coalesce() {
        let mut z = Zone::new(256);
        let a = z.alloc(64, PU_STATIC).expect("a");
        let b = z.alloc(64, PU_STATIC).expect("b");
        z.free(a);
        z.free(b);
        // One 256-byte block again after coalescing.
        assert!(z.alloc(256, PU_STATIC).is_some());
    }
}
