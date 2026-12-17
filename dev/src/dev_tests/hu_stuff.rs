    use super::*;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_wad() -> Option<Wad> {
        let bytes = read_test_wad()?;
        Some(test_wad_from_bytes(bytes))
    }

    #[test]
    fn font_lump_names_are_stcfn_ddd() {
        assert_eq!(font_lump_name(b'!'), [b'S', b'T', b'C', b'F', b'N', b'0', b'3', b'3']);
        assert_eq!(font_lump_name(b'A'), [b'S', b'T', b'C', b'F', b'N', b'0', b'6', b'5']);
        assert_eq!(font_lump_name(b'_'), [b'S', b'T', b'C', b'F', b'N', b'0', b'9', b'5']);
    }

    #[test]
    fn all_63_font_glyphs_exist_in_registered_wad() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        let mut c: u8 = HU_FONTSTART;
        while c <= HU_FONTEND {
            assert!(font_patch(&wad, c).is_some(), "missing glyph {}", c);
            c = c + 1;
        }
        // STCFN121 ('y') is an extra lump, not part of the font.
        assert!(wad.find_str("STCFN121").is_some());
    }

    #[test]
    fn text_width_and_height_match_glyph_sizes() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        // '!' is the first glyph; its width is the width of "!" and
        // its height is the string height of a one-line string.
        let w1 = text_width(&wad, b"!");
        assert!(w1 > 0);
        let h1 = text_height(&wad, b"!");
        assert!(h1 > 0);
        // Two lines are two glyph heights; unknown chars cost 4.
        assert_eq!(text_height(&wad, b"a\nb"), h1 * 2);
        let w_ab = text_width(&wad, b"AB");
        let w_a = text_width(&wad, b"A");
        let w_b = text_width(&wad, b"B");
        assert_eq!(w_ab, w_a + w_b);
        // Lowercase maps to the uppercase glyph.
        assert_eq!(text_width(&wad, b"a"), text_width(&wad, b"A"));
    }

    #[test]
    fn draw_text_writes_glyph_pixels() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        let mut video = Video::new();
        video.load_palette(&wad);
        draw_text(&mut video, &wad, 0, 0, b"A");
        let mut n: usize = 0;
        let mut i: usize = 0;
        while i < video.frame.len() {
            if video.frame[i] != 0 {
                n = n + 1;
            }
            i = i + 1;
        }
        assert!(n > 0);
    }
