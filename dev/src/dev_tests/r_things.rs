    use super::*;
    use crate::doom::Doom;
    use crate::info::MobjType;
    use crate::p_mapdata::{Sector, Subsector};
    use crate::p_mobj::{spawn_mobj, ONFLOORZ};
    use crate::r_data::init_data;
    use crate::tables::{fine_cosine, fine_sine};
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // A hand-built minimal level: one sector, one
    // subsector. Mirrors the p_mobj test helper.
    fn minimal_level(doom: &mut Doom) {
        doom.level.sectors.push(Sector {
            floorheight: 0,
            ceilingheight: 128 * FRACUNIT,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 160,
            special: 0,
            tag: 0,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0; 4],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        });
        doom.level.subsectors.push(Subsector {
            sector: 0,
            firstseg: 0,
            numsegs: 0,
        });
    }

    // A view looking east (+x) from the origin, 320x168.
    fn setup_view(doom: &mut Doom) {
        let r = &mut doom.render;
        r.viewx = 0;
        r.viewy = 0;
        r.viewz = 0;
        r.viewangle = 0;
        r.viewsin = fine_sine(0);
        r.viewcos = fine_cosine(0);
        r.viewwidth = 320;
        r.viewheight = 168;
        r.centerx = 160;
        r.centery = 84;
        r.centerxfrac = 160 << FRACBITS;
        r.centeryfrac = 84 << FRACBITS;
        r.projection = 160 << FRACBITS;
        r.detailshift = 0;
        r.viewangleoffset = 0;
    }

    fn init_all(doom: &mut Doom) {
        init_data(doom);
        setup_view(doom);
        init_sprites(doom);
    }

    #[test]
    fn init_sprites_builds_all_sprite_defs() {
        let mut doom = load_doom();
        init_data(&mut doom);
        init_sprites(&mut doom);
        assert_eq!(doom.rdata.numsprites, 138);
        assert_eq!(doom.rdata.sprites.len(), NUMSPRITES);
        // TROO (index 0) and PLAY (index 28) both have
        // frames, and their first frame has a real lump.
        assert!(doom.rdata.sprites[0].numframes > 0);
        assert!(doom.rdata.sprites[0].frames[0].lump[0] >= 0);
        assert!(doom.rdata.sprites[28].numframes > 0);
        assert!(doom.rdata.sprites[28].frames[0].lump[0] >= 0);
        // The first TROO lump is a TROO patch: its width
        // matches the spritewidth table entry.
        let lump = doom.rdata.sprites[0].frames[0].lump[0] as usize;
        let data = doom.wad.lump_data((doom.rdata.firstspritelump + lump as i32) as usize);
        assert!(data.len() >= 8);
        let w = read_u16(data, 0) as i32;
        assert_eq!(doom.rdata.spritewidth[lump], w << FRACBITS);
        // negonearray is filled; screenheightarray follows
        // the view height when it is set.
        doom.render.viewheight = 168;
        init_sprites(&mut doom);
        assert_eq!(doom.render.negonearray[0], -1);
        assert_eq!(doom.render.negonearray[319], -1);
        assert_eq!(doom.render.screenheightarray[0], 168);
        assert_eq!(doom.render.screenheightarray[319], 168);
    }

    #[test]
    fn project_sprite_on_screen_and_off_screen() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        // A trooper 64 units east of the viewer, facing
        // the viewer, is on screen.
        let idx = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::TROOP);
        let vis = project_sprite(&mut doom, idx);
        assert!(vis.is_some());
        let v = vis.unwrap();
        let vs = doom.render.vissprites[v];
        assert_eq!(doom.render.num_vissprites, 1);
        assert!(vs.x1 >= 0 && vs.x2 < 320 && vs.x1 <= vs.x2);
        assert!(vs.scale > 0);
        assert!(vs.patch >= 0);
        // Behind the viewer: no vissprite.
        let behind = spawn_mobj(&mut doom, -64 * FRACUNIT, 0, ONFLOORZ, MobjType::TROOP);
        assert_eq!(project_sprite(&mut doom, behind), None);
        // Far to the side: no vissprite.
        let side = spawn_mobj(&mut doom, 64 * FRACUNIT, 512 * FRACUNIT, ONFLOORZ, MobjType::TROOP);
        assert_eq!(project_sprite(&mut doom, side), None);
        // A bad mobj index: no vissprite, no panic.
        assert_eq!(project_sprite(&mut doom, usize::MAX), None);
        assert_eq!(doom.render.num_vissprites, 1);
    }

    #[test]
    fn add_sprites_projects_sector_things_once() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        doom.level.validcount = 1;
        let _a = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::TROOP);
        let _b = spawn_mobj(&mut doom, 96 * FRACUNIT, 32 * FRACUNIT, ONFLOORZ, MobjType::CLIP);
        assert_eq!(doom.level.sectors[0].thinglist.len(), 2);
        add_sprites(&mut doom, 0);
        assert_eq!(doom.render.num_vissprites, 2);
        // Sector light 160 -> row (160>>4) = 10.
        assert_eq!(doom.render.spritelights_light, 10);
        // A second call this frame adds nothing.
        add_sprites(&mut doom, 0);
        assert_eq!(doom.render.num_vissprites, 2);
        // A bad sector index is a no-op.
        add_sprites(&mut doom, 99);
        assert_eq!(doom.render.num_vissprites, 2);
        clear_sprites(&mut doom.render);
        assert_eq!(doom.render.num_vissprites, 0);
        assert_eq!(doom.render.sorted_head, -1);
    }

    #[test]
    fn sort_vis_sprites_orders_by_scale() {
        let mut render = Render::new();
        render.num_vissprites = 4;
        let scales: [i32; 4] = [
            3 * FRACUNIT,
            1 * FRACUNIT,
            2 * FRACUNIT,
            1 * FRACUNIT,
        ];
        let mut i: usize = 0;
        while i < 4 {
            render.vissprites[i].scale = scales[i];
            i = i + 1;
        }
        sort_vis_sprites(&mut render);
        // Ascending scale, stable for the two 1*FRACUNIT
        // entries (index 1 before index 3).
        let mut order: Vec<i32> = Vec::new();
        let mut cur = render.sorted_head;
        while cur != -1 {
            order.push(cur);
            cur = render.vissprites[cur as usize].next;
        }
        assert_eq!(order, [1, 3, 2, 0]);
        // The prev links walk back the same way.
        assert_eq!(render.vissprites[0].prev, 2);
        assert_eq!(render.vissprites[1].prev, -1);
        assert_eq!(render.vissprites[1].next, 3);
        assert_eq!(render.vissprites[0].next, -1);
        // Empty list sorts to an empty head.
        render.num_vissprites = 0;
        sort_vis_sprites(&mut render);
        assert_eq!(render.sorted_head, -1);
    }

    #[test]
    fn draw_masked_draws_projected_sprite() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        let _idx = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::TROOP);
        doom.level.validcount = 1;
        add_sprites(&mut doom, 0);
        assert_eq!(doom.render.num_vissprites, 1);
        // No weapon sprite: psprite states are Null.
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        draw_masked(&mut doom);
        let mut drawn = false;
        let mut i: usize = 0;
        while i < 64000 {
            if doom.video.frame[i] != 0 {
                drawn = true;
            }
            i = i + 1;
        }
        assert!(drawn);
        doom.video.frame = saved;
    }

    #[test]
    fn draw_player_sprites_draws_weapon() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        // The console player, standing in the sector.
        let mo = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::PLAYER);
        doom.game.players[0].mo = Some(mo);
        doom.render.viewplayer = 0;
        doom.render.pspritescale = FRACUNIT;
        doom.render.pspriteiscale = FRACUNIT;
        // A raised fist (Punch1): PUNG sprite, frame 1.
        // sx/sy are the in-play values (A_WeaponReady:
        // sx = FRACUNIT + bob, sy = WEAPONTOP + bob, so
        // with no bob sx is 1*FRACUNIT, not 160*FRACUNIT
        // — the -160*FRACUNIT in R_DrawPSprite centres it).
        doom.game.players[0].psprites[0].state = StateNum::PUNCH1;
        doom.game.players[0].psprites[0].sx = FRACUNIT;
        doom.game.players[0].psprites[0].sy = 32 * FRACUNIT;
        // Two runs on fresh videos must be byte-identical.
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut pass = 0;
        while pass < 2 {
            let mut video = Video::new();
            video.load_colormap(&doom.wad);
            let saved = doom.video.frame.clone();
            doom.video = video;
            draw_player_sprites(&mut doom);
            frames.push(doom.video.frame.clone());
            doom.video.frame = saved;
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // The weapon is drawn in the lower centre of the
        // screen (PUNGB0 lands around x 68..147, rows
        // ~142..167 at WEAPONTOP).
        let mut drawn = false;
        let mut y: usize = 100;
        while y < 168 {
            let mut x: usize = 50;
            while x < 170 {
                if frames[0][y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // The light row came from the player's sector.
        assert_eq!(doom.render.spritelights_light, 10);
    }

    #[test]
    fn add_psprites_sets_light_row() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        let mo = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::PLAYER);
        doom.game.players[0].mo = Some(mo);
        doom.render.viewplayer = 0;
        doom.render.spritelights_light = 0;
        add_psprites(&mut doom);
        assert_eq!(doom.render.spritelights_light, 10);
        // No player mobj: the row falls back to 0.
        doom.game.players[0].mo = None;
        doom.render.spritelights_light = 7;
        add_psprites(&mut doom);
        assert_eq!(doom.render.spritelights_light, 0);
    }
