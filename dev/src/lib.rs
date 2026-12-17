#![allow(dead_code, unused_imports)]
pub mod gamepkg;

#[cfg(test)]
pub mod dev_tests {
    pub mod common;
}
pub mod am_map {
    include!("../../doom/source/src/am_map.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/am_map.rs");
    }
}
pub mod d_iwad {
    include!("../../doom/source/src/d_iwad.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/d_iwad.rs");
    }
}
pub mod d_main {
    include!("../../doom/source/src/d_main.rs");
}
pub mod doom {
    include!("../../doom/source/src/doom.rs");
}
pub mod endoom {
    include!("../../doom/source/src/endoom.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/endoom.rs");
    }
}
pub mod f_finale {
    include!("../../doom/source/src/f_finale.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/f_finale.rs");
    }
}
pub mod f_wipe {
    include!("../../doom/source/src/f_wipe.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/f_wipe.rs");
    }
}
pub mod fixed {
    include!("../../doom/source/src/fixed.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/fixed.rs");
    }
}
pub mod g_game {
    include!("../../doom/source/src/g_game.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/g_game.rs");
    }
}
pub mod hu_stuff {
    include!("../../doom/source/src/hu_stuff.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/hu_stuff.rs");
    }
}
pub mod info {
    include!("../../doom/source/src/info.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/info.rs");
    }
}
pub mod input {
    include!("../../doom/source/src/input.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/input.rs");
    }
}
pub mod m_cheat {
    include!("../../doom/source/src/m_cheat.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/m_cheat.rs");
    }
}
pub mod m_config {
    include!("../../doom/source/src/m_config.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/m_config.rs");
    }
}
pub mod m_menu {
    include!("../../doom/source/src/m_menu.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/m_menu.rs");
    }
}
pub mod opl {
    include!("../../doom/source/src/opl.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/opl.rs");
    }
}
pub mod opl_tables {
    include!("../../doom/source/src/opl_tables.rs");
}
pub mod overlay {
    include!("../../doom/source/src/overlay.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/overlay.rs");
    }
}
pub mod p_enemy {
    include!("../../doom/source/src/p_enemy.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_enemy.rs");
    }
}
pub mod p_inter {
    include!("../../doom/source/src/p_inter.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_inter.rs");
    }
}
pub mod p_map {
    include!("../../doom/source/src/p_map.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_map.rs");
    }
}
pub mod p_mapdata {
    include!("../../doom/source/src/p_mapdata.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_mapdata.rs");
    }
}
pub mod p_maputl {
    include!("../../doom/source/src/p_maputl.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_maputl.rs");
    }
}
pub mod p_mobj {
    include!("../../doom/source/src/p_mobj.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_mobj.rs");
    }
}
pub mod p_pspr {
    include!("../../doom/source/src/p_pspr.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_pspr.rs");
    }
}
pub mod p_saveg {
    include!("../../doom/source/src/p_saveg.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_saveg.rs");
    }
}
pub mod p_setup {
    include!("../../doom/source/src/p_setup.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_setup.rs");
    }
}
pub mod p_sight {
    include!("../../doom/source/src/p_sight.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_sight.rs");
    }
}
pub mod p_spec {
    include!("../../doom/source/src/p_spec.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_spec.rs");
    }
}
pub mod p_tick {
    include!("../../doom/source/src/p_tick.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_tick.rs");
    }
}
pub mod p_user {
    include!("../../doom/source/src/p_user.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/p_user.rs");
    }
}
pub mod r_bsp {
    include!("../../doom/source/src/r_bsp.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_bsp.rs");
    }
}
pub mod r_data {
    include!("../../doom/source/src/r_data.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_data.rs");
    }
}
pub mod r_defs {
    include!("../../doom/source/src/r_defs.rs");
}
pub mod r_draw {
    include!("../../doom/source/src/r_draw.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_draw.rs");
    }
}
pub mod r_main {
    include!("../../doom/source/src/r_main.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_main.rs");
    }
}
pub mod r_plane {
    include!("../../doom/source/src/r_plane.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_plane.rs");
    }
}
pub mod r_segs {
    include!("../../doom/source/src/r_segs.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_segs.rs");
    }
}
pub mod r_sky {
    include!("../../doom/source/src/r_sky.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_sky.rs");
    }
}
pub mod r_things {
    include!("../../doom/source/src/r_things.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/r_things.rs");
    }
}
pub mod random {
    include!("../../doom/source/src/random.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/random.rs");
    }
}
pub mod runtime {
    include!("../../doom/source/src/runtime.rs"); #[cfg(test)] mod tests { include!("dev_tests/runtime.rs"); }
}
pub mod s_mus {
    include!("../../doom/source/src/s_mus.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/s_mus.rs");
    }
}
pub mod s_sound {
    include!("../../doom/source/src/s_sound.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/s_sound.rs");
    }
}
pub mod sounds {
    include!("../../doom/source/src/sounds.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/sounds.rs");
    }
}
pub mod st_stuff {
    include!("../../doom/source/src/st_stuff.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/st_stuff.rs");
    }
}
pub mod tables {
    include!("../../doom/source/src/tables.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/tables.rs");
    }
}
pub mod v_video {
    include!("../../doom/source/src/v_video.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/v_video.rs");
    }
}
pub mod video {
    include!("../../doom/source/src/video.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/video.rs");
    }
}
pub mod wad {
    include!("../../doom/source/src/wad.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/wad.rs");
    }
}
pub mod wi_stuff {
    include!("../../doom/source/src/wi_stuff.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/wi_stuff.rs");
    }
}
pub mod zone {
    include!("../../doom/source/src/zone.rs");
    #[cfg(test)]
    mod tests {
        use crate::input; use crate::v_video; use crate::gamepkg; use crate::video; use crate::wad; use crate::zone; use crate::random; use crate::overlay;
        include!("dev_tests/zone.rs");
    }
}

pub use doom::Doom;

#[cfg(test)]
mod dev_debug_impls {
    impl std::fmt::Debug for crate::d_iwad::Skill {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::NOITEMS => "NoItems",
                Self::BABY => "Baby",
                Self::EASY => "Easy",
                Self::MEDIUM => "Medium",
                Self::HARD => "Hard",
                Self::NIGHTMARE => "Nightmare",
            })
        }
    }
    impl std::fmt::Debug for crate::f_finale::FinaleStage {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::TEXT => "Text",
                Self::ARTSCREEN => "ArtScreen",
                Self::CAST => "Cast",
            })
        }
    }
    impl std::fmt::Debug for crate::g_game::GameState {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::LEVEL => "Level",
                Self::INTERMISSION => "Intermission",
                Self::FINALE => "Finale",
                Self::DEMOSCREEN => "DemoScreen",
            })
        }
    }
    impl std::fmt::Debug for crate::g_game::GameAction {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::NOTHING => "Nothing",
                Self::LOADLEVEL => "LoadLevel",
                Self::NEWGAME => "NewGame",
                Self::LOADGAME => "LoadGame",
                Self::SAVEGAME => "SaveGame",
                Self::PLAYDEMO => "PlayDemo",
                Self::COMPLETED => "Completed",
                Self::VICTORY => "Victory",
                Self::WORLDDONE => "WorldDone",
                Self::SCREENSHOT => "Screenshot",
            })
        }
    }
    impl std::fmt::Debug for crate::wad::WadError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::TOOSMALL => "TooSmall",
                Self::BADMAGIC => "BadMagic",
                Self::BADDIRECTORY => "BadDirectory",
                Self::BADLUMP => "BadLump",
                Self::UNKNOWNIWAD => "UnknownIwad",
            })
        }
    }
    impl std::fmt::Debug for crate::wi_stuff::WiState {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::STATCOUNT => "StatCount",
                Self::SHOWNEXTLOC => "ShowNextLoc",
                Self::NOSTATE => "NoState",
            })
        }
    }
}
