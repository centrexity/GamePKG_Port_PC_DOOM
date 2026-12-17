// DOOM native-services guest package (GamePKG 0.4.x `game_main`).
//
// A dependency-free 100% Rust native port of DOOM (1993) using only
// GamePKG compatibility-layer services. GamePKG injects `mod gamepkg`
// at build time and calls `game_main()`.

pub mod doom;
pub mod wad;
pub mod runtime;

pub use doom::Doom;
pub mod zone;
pub mod fixed;
pub mod random;
pub mod tables;
pub mod video;
pub mod v_video;
pub mod input;
pub mod overlay;
pub mod d_iwad;
pub mod d_main;
pub mod g_game;
pub mod hu_stuff;
pub mod m_menu;
pub mod m_config;
pub mod p_saveg;
pub mod st_stuff;
pub mod wi_stuff;
pub mod f_finale;
pub mod f_wipe;
pub mod am_map;
pub mod m_cheat;
pub mod endoom;
pub mod info;
pub mod p_mapdata;
pub mod p_mobj;
pub mod p_tick;
pub mod p_map;
pub mod p_maputl;
pub mod p_sight;
pub mod p_enemy;
pub mod p_inter;
pub mod p_user;
pub mod p_pspr;
pub mod p_spec;
pub mod p_setup;
pub mod r_defs;
pub mod r_main;
pub mod r_data;
pub mod r_draw;
pub mod r_bsp;
pub mod r_segs;
pub mod r_plane;
pub mod r_things;
pub mod r_sky;
pub mod sounds;
pub mod opl_tables;
pub mod opl;
pub mod s_mus;
pub mod s_sound;

pub fn game_main() {
    runtime::game_main();
}
