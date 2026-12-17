    use super::*;

    fn keyed_opl() -> Opl {
        let mut opl = Opl::new();
        // Piano-ish instrument on channel 0, note A4
        // (fnum/block from the reference curve for note 69).
        let freq = Opl::curve_freq(64 + 32 * 69);
        let fnum = (freq & 0x3ff) as u32;
        let block = ((freq >> 10) & 0x07) as u32;
        opl.write_reg(0x20, 0x01);
        opl.write_reg(0x23, 0x01);
        opl.write_reg(0x40, 0x00);
        opl.write_reg(0x43, 0x00);
        opl.write_reg(0x60, 0xf0);
        opl.write_reg(0x63, 0xf0);
        opl.write_reg(0x80, 0x00);
        opl.write_reg(0x83, 0x00);
        opl.write_reg(0xe0, 0x00);
        opl.write_reg(0xe3, 0x00);
        opl.write_reg(0xa0, fnum & 0xff);
        opl.write_reg(0xb0, 0x20 | (block << 2) | ((fnum >> 8) & 0x03));
        opl
    }

    #[test]
    fn opl_renders_non_silent_and_deterministic() {
        let mut a = keyed_opl();
        let mut b = keyed_opl();
        let mut sa = [0.0f32; 1024];
        let mut sb = [0.0f32; 1024];
        a.render_opl(&mut sa, 1024);
        b.render_opl(&mut sb, 1024);
        assert_eq!(sa, sb);
        let mut peak: f32 = 0.0;
        let mut i: usize = 0;
        while i < 1024 {
            let v = sa[i];
            if v < 0.0 {
                if -v > peak {
                    peak = -v;
                }
            } else if v > peak {
                peak = v;
            }
            i = i + 1;
        }
        assert!(peak > 0.05, "peak {} too quiet", peak);
    }

    #[test]
    fn opl_keyoff_releases_to_silence() {
        let mut opl = keyed_opl();
        let mut s = [0.0f32; 48000];
        opl.render_opl(&mut s, 4800);
        // Fastest release (rate 15): release rate 0 is the
        // slowest in the chip and would still be sounding
        // after a second, so the release test uses rate 15.
        opl.write_reg(0x80, 0x0f);
        opl.write_reg(0x83, 0x0f);
        opl.write_reg(0xb0, 0x00);
        opl.render_opl(&mut s, 48000);
        let mut tail_peak: f32 = 0.0;
        let mut i: usize = 47000;
        while i < 48000 {
            let v = s[i];
            if v < 0.0 {
                if -v > tail_peak {
                    tail_peak = -v;
                }
            } else if v > tail_peak {
                tail_peak = v;
            }
            i = i + 1;
        }
        assert!(tail_peak < 0.01, "tail peak {}", tail_peak);
    }

    #[test]
    fn opl_freq_formula_sane() {
        // The reference driver maps MIDI note 69 to 880 Hz
        // (one octave above the MIDI name): the curve gives
        // fnum 580, block 5, and f = 580 * 2^4 * 49716 /
        // 524288 = 880 Hz (music_opl.c FrequencyForVoice
        // and opl_synth.c phase math — the sine table is
        // indexed by the low 10 bits of phase, so one cycle
        // is 2^19 phase units).
        let freq = Opl::curve_freq(64 + 32 * 69);
        let f = Opl::opl_freq_hz((freq & 0x3ff) as u32, ((freq >> 10) & 0x07) as u32);
        assert!(f > 830.0 && f < 932.0, "note-69 freq {}", f);
    }

    #[test]
    fn opl_exponential_tl_and_fm_modulation_shape_output() {
        let mut opl_fm = keyed_opl();
        let mut opl_clean = keyed_opl();
        // Silence modulator on opl_clean (TL = 63) so it outputs pure carrier sine.
        opl_clean.write_reg(0x40, 0x3f);
        let mut buf_fm = [0.0f32; 512];
        let mut buf_clean = [0.0f32; 512];
        opl_fm.render_opl(&mut buf_fm, 512);
        opl_clean.render_opl(&mut buf_clean, 512);
        let mut max_diff: f32 = 0.0;
        for i in 0..512 {
            let d = (buf_fm[i] - buf_clean[i]).abs();
            if d > max_diff {
                max_diff = d;
            }
        }
        // True YM3812 FM modulation bends the carrier phase substantially.
        assert!(max_diff > 0.1, "FM modulation too weak: max_diff={}", max_diff);
        // YM3812 exponential Total Level: level 8 = -6 dB = 0.5x amplitude.
        let mut op = OplOperator::new();
        op.level = 0;
        assert!((op.level_gain() - 1.0).abs() < 1e-5);
        op.level = 8;
        assert!((op.level_gain() - 0.5).abs() < 1e-5);
        op.level = 16;
        assert!((op.level_gain() - 0.25).abs() < 1e-5);
    }
