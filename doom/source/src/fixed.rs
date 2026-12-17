// 16.16 fixed point (m_fixed.c).
//
// FixedMul matches upstream exactly. FixedDiv follows upstream's
// saturation rule, not just a divide-by-zero guard: it saturates
// whenever (abs(a) >> 14) >= abs(b), i.e. whenever the quotient
// would not fit in a fixed_t, returning INT_MIN/INT_MAX by the
// sign of a^b. (The scaffold version only guarded b == 0 and
// wrapped on e.g. FixedDiv(INT_MAX, 1).)

pub const FRACBITS: i32 = 16;
pub const FRACUNIT: i32 = 1 << FRACBITS;

pub fn fixed_mul(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) >> FRACBITS) as i32
}

pub fn fixed_div(a: i32, b: i32) -> i32 {
    if ((a as i64).abs() >> 14) >= (b as i64).abs() {
        if (a ^ b) < 0 {
            i32::MIN
        } else {
            i32::MAX
        }
    } else {
        (((a as i64) << FRACBITS) / (b as i64)) as i32
    }
}
