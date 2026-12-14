// Deterministic random (m_random.c): RNDTABLE + index.
// Values extracted verbatim from m_random.c; do not hand-edit.

pub static RNDTABLE: [u8; 256] = [
    0,8,109,220,222,241,149,107,
    75,248,254,140,16,66,74,21,
    211,47,80,242,154,27,205,128,
    161,89,77,36,95,110,85,48,
    212,140,211,249,22,79,200,50,
    28,188,52,140,202,120,68,145,
    62,70,184,190,91,197,152,224,
    149,104,25,178,252,182,202,182,
    141,197,4,81,181,242,145,42,
    39,227,156,198,225,193,219,93,
    122,175,249,0,175,143,70,239,
    46,246,163,53,163,109,168,135,
    2,235,25,92,20,145,138,77,
    69,166,78,176,173,212,166,113,
    94,161,41,50,239,49,111,164,
    70,60,2,37,171,75,136,156,
    11,56,42,146,138,229,73,146,
    77,61,98,196,135,106,63,197,
    195,86,96,203,113,101,170,247,
    181,113,80,250,108,7,255,237,
    129,226,79,107,112,166,103,241,
    24,223,239,120,198,58,60,82,
    128,3,184,66,143,224,145,224,
    81,206,163,45,63,90,168,114,
    59,33,159,95,28,139,123,98,
    125,196,15,70,194,253,54,14,
    109,226,71,17,161,93,186,87,
    244,138,20,52,123,251,26,36,
    17,46,52,231,232,76,31,221,
    84,37,216,165,212,106,197,242,
    98,43,39,175,254,145,190,84,
    118,222,187,136,120,163,236,249,
];

pub struct Random {
    pub index: usize,
    pub p_index: usize,
}

impl Random {
    pub fn new() -> Random {
        Random {
            index: 0,
            p_index: 0,
        }
    }

    // M_Random (m_random.c): increment first, then return, so
    // the first call returns RNDTABLE[1]. Both indices start at
    // 0 (M_ClearRandom).
    pub fn next(&mut self) -> u8 {
        self.index = (self.index + 1) & 255;
        RNDTABLE[self.index]
    }

    // P_Random (m_random.c): same rule on its own index.
    pub fn next_p(&mut self) -> u8 {
        self.p_index = (self.p_index + 1) & 255;
        RNDTABLE[self.p_index]
    }

    // M_ClearRandom: reset both indices to 0.
    pub fn clear(&mut self) {
        self.index = 0;
        self.p_index = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_values_match_table() {
        // M_Random increments first: the first call returns
        // RNDTABLE[1], not RNDTABLE[0].
        let mut r = Random::new();
        assert_eq!(r.next(), RNDTABLE[1]);
        assert_eq!(r.next(), RNDTABLE[2]);
        assert_eq!(r.next(), RNDTABLE[3]);
        assert_eq!(r.next(), 222);
        assert_eq!(r.next(), 241);
        assert_eq!(r.next(), 149);
    }

    #[test]
    fn wraps_after_256() {
        // 256 calls consume RNDTABLE[1..=255] then RNDTABLE[0];
        // the next call wraps back to RNDTABLE[1].
        let mut r = Random::new();
        let mut i = 0;
        while i < 256 {
            let expect = RNDTABLE[(i + 1) & 255];
            assert_eq!(r.next(), expect);
            i = i + 1;
        }
        assert_eq!(r.next(), RNDTABLE[1]);
        assert_eq!(r.next(), RNDTABLE[2]);
    }

    #[test]
    fn p_random_uses_own_index() {
        let mut r = Random::new();
        assert_eq!(r.next_p(), RNDTABLE[1]);
        assert_eq!(r.next_p(), RNDTABLE[2]);
        // M_Random's index is untouched by P_Random.
        assert_eq!(r.next(), RNDTABLE[1]);
    }

    #[test]
    fn clear_resets_both() {
        let mut r = Random::new();
        let _ = r.next();
        let _ = r.next_p();
        r.clear();
        assert_eq!(r.next(), RNDTABLE[1]);
        assert_eq!(r.next_p(), RNDTABLE[1]);
    }

    #[test]
    fn table_has_256_entries() {
        assert_eq!(RNDTABLE.len(), 256);
        assert_eq!(RNDTABLE[255], 249);
    }
}
