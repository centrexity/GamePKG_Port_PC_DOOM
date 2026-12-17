    use super::*;
    use crate::doom::Doom;
    use crate::fixed::FRACBITS;
    use crate::r_data::{init_data, texture_num_for_name};
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    fn name8(s: &str) -> [u8; 8] {
        let mut n = [0u8; 8];
        let b = s.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < b.len() {
            n[i] = b[i];
            i = i + 1;
        }
        n
    }

    #[test]
    fn init_sky_map_sets_texturemid() {
        let mut render = Render::new();
        render.skytexturemid = 0;
        init_sky_map(&mut render);
        assert_eq!(render.skytexturemid, 100 * FRACUNIT);
    }

    #[test]
    fn draw_sky_plane_writes_and_is_deterministic() {
        let mut doom = load_doom();
        init_data(&mut doom);
        doom.render.skytexture = texture_num_for_name(&doom.rdata, &name8("SKY1"));
        assert!(doom.render.skytexture >= 0);
        init_sky_map(&mut doom.render);
        doom.render.pspriteiscale = FRACUNIT;
        doom.render.viewangle = 0;
        doom.render.centery = 84;
        doom.render.centeryfrac = 84 << FRACBITS;
        // One sky plane covering columns 100..110, rows 50..60.
        doom.render.num_visplanes = 1;
        doom.render.visplanes[0].minx = 100;
        doom.render.visplanes[0].maxx = 110;
        let mut x: usize = 100;
        while x <= 110 {
            doom.render.visplanes[0].top[x] = 50;
            doom.render.visplanes[0].bottom[x] = 60;
            x = x + 1;
        }
        // Two runs on fresh videos must be byte-identical.
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut pass = 0;
        while pass < 2 {
            let mut video = Video::new();
            video.load_colormap(&doom.wad);
            draw_sky_plane(
                &mut doom.render,
                &mut video,
                &doom.wad,
                &mut doom.rdata,
                0,
            );
            frames.push(video.frame);
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // Something was actually drawn in the plane's rows.
        let mut drawn = false;
        let mut y: usize = 50;
        while y <= 60 {
            let mut x: usize = 100;
            while x <= 110 {
                if frames[0][y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // Nothing was drawn outside the plane's columns.
        assert_eq!(frames[0][55 * 320 + 99], 0);
        assert_eq!(frames[0][55 * 320 + 111], 0);
        assert_eq!(frames[0][49 * 320 + 105], 0);
        assert_eq!(frames[0][61 * 320 + 105], 0);
    }

    #[test]
    fn draw_sky_plane_skips_bad_planes() {
        let mut doom = load_doom();
        init_data(&mut doom);
        doom.render.skytexture = texture_num_for_name(&doom.rdata, &name8("SKY1"));
        init_sky_map(&mut doom.render);
        doom.render.pspriteiscale = FRACUNIT;
        // No planes at all: index 0 is out of range.
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        let before = video.frame.clone();
        draw_sky_plane(&mut doom.render, &mut video, &doom.wad, &mut doom.rdata, 0);
        assert_eq!(video.frame, before);
        // An empty plane (minx > maxx) draws nothing.
        doom.render.num_visplanes = 1;
        doom.render.visplanes[0].minx = 10;
        doom.render.visplanes[0].maxx = 9;
        draw_sky_plane(&mut doom.render, &mut video, &doom.wad, &mut doom.rdata, 0);
        assert_eq!(video.frame, before);
    }
