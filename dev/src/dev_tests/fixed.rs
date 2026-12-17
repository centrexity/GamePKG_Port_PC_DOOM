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
        assert_eq!(fixed_div(FRACUNIT, 0), i32::MAX);
        assert_eq!(fixed_div(-FRACUNIT, 0), i32::MIN);
        assert_eq!(fixed_div(0, 0), i32::MAX);
        // Quotient too large for fixed_t saturates (scaffold wrapped).
        assert_eq!(fixed_div(i32::MAX, 1), i32::MAX);
        assert_eq!(fixed_div(i32::MIN, 1), i32::MIN);
        assert_eq!(fixed_div(i32::MAX, -1), i32::MIN);
        // b == 1 is 1/65536 in fixed point, so the quotient overflows.
        assert_eq!(fixed_div(-FRACUNIT, 1), i32::MIN);
        assert_eq!(fixed_div(FRACUNIT, 1), i32::MAX);
    }
