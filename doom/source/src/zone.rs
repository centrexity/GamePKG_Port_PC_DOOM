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
        let mut mem: Vec<u8> = Vec::new();
        mem.resize(capacity, 0u8);
        Zone {
            mem: mem,
            used_bytes: 0,
            blocks: blocks,
        }
    }

    fn align_up(size: usize) -> usize {
        (size + ALIGN - 1) & !(ALIGN - 1)
    }

    // Index of the live block whose payload starts at zptr, if any.
    fn block_at(&self, zptr: ZonePtr) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.blocks.len() {
            if self.blocks[i].offset == zptr.0 && !self.blocks[i].free {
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

    pub fn z_alloc(&mut self, size: usize, tag: u32) -> Option<ZonePtr> {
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

    pub fn z_free(&mut self, zptr: ZonePtr) {
        let i = match self.block_at(zptr) {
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
            self.z_free(ZonePtr(targets[j]));
            j = j + 1;
        }
    }

    pub fn change_tag(&mut self, zptr: ZonePtr, tag: u32) {
        let i = match self.block_at(zptr) {
            Some(i) => i,
            None => return,
        };
        self.blocks[i].tag = tag;
    }

    pub fn z_bytes(&self, zptr: ZonePtr, len: usize) -> &[u8] {
        let i = match self.block_at(zptr) {
            Some(i) => i,
            None => return &[],
        };
        let avail = self.blocks[i].size;
        let n = if len < avail { len } else { avail };
        &self.mem[zptr.0..zptr.0 + n]
    }

    pub fn bytes_mut(&mut self, zptr: ZonePtr, len: usize) -> &mut [u8] {
        let i = match self.block_at(zptr) {
            Some(i) => i,
            None => return &mut [],
        };
        let avail = self.blocks[i].size;
        let n = if len < avail { len } else { avail };
        let start = zptr.0;
        &mut self.mem[start..start + n]
    }

    pub fn used(&self) -> usize {
        self.used_bytes
    }

    pub fn z_capacity(&self) -> usize {
        self.mem.len()
    }
}
