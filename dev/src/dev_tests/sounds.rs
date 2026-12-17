    use super::*;

    #[test]
    fn sfx_table_shape() {
        assert_eq!(SFX_INFO.len(), NUMSFX);
        assert_eq!(SFX_INFO[SfxId::PISTOL.as_usize()].name, "pistol");
        assert_eq!(SFX_INFO[SfxId::PISTOL.as_usize()].priority, 64);
        assert_eq!(SFX_INFO[SfxId::SAWIDL.as_usize()].priority, 118);
        assert_eq!(SFX_INFO[SfxId::STNMOV.as_usize()].priority, 119);
        assert_eq!(SFX_INFO[SfxId::POSACT.as_usize()].priority, 120);
        assert_eq!(SFX_INFO[SfxId::TELEPT.as_usize()].priority, 32);
        let chgun = &SFX_INFO[SfxId::CHGUN.as_usize()];
        assert_eq!(chgun.link.map(|l| l.as_usize()), Some(SfxId::PISTOL.as_usize()));
        assert_eq!(chgun.link_pitch, 150);
        assert_eq!(SFX_INFO[SfxId::NONE.as_usize()].priority, 0);
        assert_eq!(SfxId::from_i32(0).as_usize(), SfxId::NONE.as_usize());
        assert_eq!(SfxId::from_i32(1).as_usize(), SfxId::PISTOL.as_usize());
        assert_eq!(SfxId::from_i32(108).as_usize(), SfxId::RADIO.as_usize());
        assert_eq!(SfxId::from_i32(109).as_usize(), SfxId::NONE.as_usize());
        assert_eq!(SfxId::from_i32(-5).as_usize(), SfxId::NONE.as_usize());
    }

    #[test]
    fn music_table_shape() {
        assert_eq!(MUSIC_NAMES.len(), NUMMUSIC);
        assert_eq!(MUSIC_NAMES[MusicId::E1M1.as_usize()], "e1m1");
        assert_eq!(MUSIC_NAMES[MusicId::INTRO.as_usize()], "intro");
        assert_eq!(MUSIC_NAMES[MusicId::INTROA.as_usize()], "introa");
        assert_eq!(MUSIC_NAMES[MusicId::DM2INT.as_usize()], "dm2int");
        assert_eq!(MusicId::from_usize(29).as_usize(), MusicId::INTRO.as_usize());
        assert_eq!(MusicId::from_usize(68).as_usize(), MusicId::NONE.as_usize());
        assert_eq!(QUIT_SOUNDS[0].as_usize(), SfxId::PLDETH.as_usize());
        assert_eq!(QUIT_SOUNDS_COMMERCIAL[1].as_usize(), SfxId::GETPOW.as_usize());
    }
