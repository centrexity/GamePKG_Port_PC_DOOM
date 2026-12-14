// 16.16 fixed point (m_fixed.c).
//
// FixedMul matches upstream exactly. FixedDiv follows upstream's
// saturation rule, not just a divide-by-zero guard: it saturates
// whenever (abs(a) >> 14) >= abs(b), i.e. whenever the quotient
// would not fit in a fixed_t, returning INT_MIN/INT_MAX by the
// sign of a^b. (The scaffold version only guarded b == 0 and
// wrapped on e.g. FixedDiv(INT_MAX, 1).)

pub type Fixed = i32;

pub const FRACBITS: i32 = 16;
pub const FRACUNIT: Fixed = 1 << FRACBITS;

pub fn fixed_mul(a: Fixed, b: Fixed) -> Fixed {
    ((a as i64 * b as i64) >> FRACBITS) as Fixed
}

pub fn fixed_div(a: Fixed, b: Fixed) -> Fixed {
    if ((a as i64).abs() >> 14) >= (b as i64).abs() {
        if (a ^ b) < 0 {
            Fixed::MIN
        } else {
            Fixed::MAX
        }
    } else {
        (((a as i64) << FRACBITS) / (b as i64)) as Fixed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul_and_div_basics() {
        assert_eq!(fixed_mul(2 * FRACUNIT, 3 * FRACUNIT), 6 * FRACUNIT);
        assert_eq!(fixed_mul(FRACUNIT / 2, 2 * FRACUNIT), FRACUNIT);
        assert_eq!(fixed_div(6 * FRACUNIT, 3 * FRACUNIT), 2 * FRACUNIT);
        assert_eq!(fixed_div(FRACUNIT, 2 * FRACUNIT), FRACUNIT / 2);
        assert_eq!(fixed_div(-6 * FRACUNIT, 3 * FRACUNIT), -2 * FRACUNIT);
    }

    #[test]
    fn div_saturates_like_m_fixed_c() {
        // Divide by zero saturates by sign of a.
        assert_eq!(fixed_div(FRACUNIT, 0), Fixed::MAX);
        assert_eq!(fixed_div(-FRACUNIT, 0), Fixed::MIN);
        assert_eq!(fixed_div(0, 0), Fixed::MAX);
        // Quotient too large for fixed_t saturates (scaffold wrapped).
        assert_eq!(fixed_div(Fixed::MAX, 1), Fixed::MAX);
        assert_eq!(fixed_div(Fixed::MIN, 1), Fixed::MIN);
        assert_eq!(fixed_div(Fixed::MAX, -1), Fixed::MIN);
        // b == 1 is 1/65536 in fixed point, so the quotient overflows.
        assert_eq!(fixed_div(-FRACUNIT, 1), Fixed::MIN);
        assert_eq!(fixed_div(FRACUNIT, 1), Fixed::MAX);
    }
}
