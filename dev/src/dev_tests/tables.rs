    use super::*;

    #[test]
    fn table_lengths_match_tables_h() {
        assert_eq!(FINESINE.len(), 10240);
        assert_eq!(FINECOSINE.len(), 8192);
        assert_eq!(FINETANGENT.len(), 4096);
        assert_eq!(TANTOANGLE.len(), 2049);
        assert_eq!(GAMMATABLE.len(), 5);
        assert_eq!(GAMMATABLE[0].len(), 256);
    }

    #[test]
    fn spot_values_match_tables_c() {
        // Verbatim values from tables.c (finesine[0] is 25,
        // not 0; finesine[2048] is 65535, not FRACUNIT).
        assert_eq!(FINESINE[0], 25);
        assert_eq!(FINESINE[2048], 65535);
        assert_eq!(FINESINE[4096], -25);
        assert_eq!(FINECOSINE[0], 65535);
        assert_eq!(FINECOSINE[2048], -25);
        assert_eq!(FINETANGENT[0], -170910304);
        assert_eq!(FINETANGENT[2048], 25);
        assert_eq!(TANTOANGLE[0], 0);
        assert_eq!(TANTOANGLE[2048], 536870912);
        assert_eq!(GAMMATABLE[0][0], 1);
        assert_eq!(GAMMATABLE[0][255], 255);
        assert_eq!(GAMMATABLE[4][0], 16);
    }

    #[test]
    fn finecosine_is_finesine_shifted() {
        assert_eq!(FINECOSINE[0], FINESINE[2048]);
        assert_eq!(FINECOSINE[8191], FINESINE[10239]);
    }

    #[test]
    fn slope_div_matches_tables_c() {
        assert_eq!(slope_div(0, 1024), 0);
        assert_eq!(slope_div(1, 100), SLOPERANGE);
        assert_eq!(slope_div(512, 512), SLOPERANGE);
        assert_eq!(slope_div(256, 1024), 512);
    }
