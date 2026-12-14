// m_cheat.c + the cheat half of ST_Responder (st_stuff.c).
//
// Vanilla cheat sequences, checked against the character
// (ev->data2) of each key-down event while the game is in
// a level and the menu is closed:
//   iddqd god, idkfa all weapons/ammo/keys/armor, idfa
//   same without keys, idmus + 2 digits (music), idspispopd
//   (Doom 1) / idclip (commercial) noclip, idbehold + a
//   letter (powerups; bare idbehold shows the menu),
//   idchoppers chainsaw + invulnerability, idmypos prints
//   the position, idclev + 2 digits warps to a level.
//   iddt (automap full map / things) is checked here too
//   when the automap is up, cycling am.cheating 0/1/2.
//
// The sequence matcher is cht_CheckCheat exactly: a wrong
// key resets the read count; parameters are read after
// the sequence. God/ammo/mus/noclip/behold/choppers/mypos
// are gated on !netgame and skill != Nightmare; clev on
// !netgame only. Cheats are disabled during demo playback
// (a deviation: vanilla would let a typed cheat desync
// the demo; the guest keeps demos deterministic).
//
// Music changes (idmus) change the music via the
// mixer (S_ChangeMusic, looping) when the selection is
// valid, and set the message either way — the same as
// ST_Responder in vanilla. Doom 1 v1.9 bug fixed in
// Ultimate: the commercial formula is used when gamemode
// is commercial or the version is pre-Ultimate.

use crate::d_iwad::{GameMode, GameVersion, Skill};
use crate::doom::Doom;
use crate::g_game::GameState;
use crate::info::{PowerType, WeaponType};
use crate::p_user::{CF_GODMODE, CF_NOCLIP};
use crate::sounds::MusicId;

// cht_CheckCheat state (m_cheat.h cheatseq_t).
pub struct CheatSeq {
    pub sequence: &'static [u8],
    pub parameter_chars: usize,
    pub chars_read: usize,
    pub param_chars_read: usize,
    pub parameter_buf: [u8; 2],
}

impl CheatSeq {
    pub fn new(sequence: &'static [u8], parameter_chars: usize) -> CheatSeq {
        CheatSeq {
            sequence: sequence,
            parameter_chars: parameter_chars,
            chars_read: 0,
            param_chars_read: 0,
            parameter_buf: [0; 2],
        }
    }

    // cht_CheckCheat (m_cheat.c): true when the sequence
    // (and its parameters) just completed.
    pub fn check(&mut self, key: u8) -> bool {
        if self.chars_read < self.sequence.len() {
            if key == self.sequence[self.chars_read] {
                self.chars_read = self.chars_read + 1;
            } else {
                self.chars_read = 0;
            }
            self.param_chars_read = 0;
        } else if self.param_chars_read < self.parameter_chars {
            self.parameter_buf[self.param_chars_read] = key;
            self.param_chars_read = self.param_chars_read + 1;
        }
        if self.chars_read >= self.sequence.len()
            && self.param_chars_read >= self.parameter_chars
        {
            self.chars_read = 0;
            self.param_chars_read = 0;
            return true;
        }
        false
    }
}

pub struct Cheats {
    pub god: CheatSeq,
    pub ammo: CheatSeq,
    pub ammonokey: CheatSeq,
    pub mus: CheatSeq,
    pub noclip: CheatSeq,
    pub commercial_noclip: CheatSeq,
    pub powerup: [CheatSeq; 7],
    pub choppers: CheatSeq,
    pub clev: CheatSeq,
    pub mypos: CheatSeq,
    pub amap: CheatSeq,
}

impl Cheats {
    pub fn new() -> Cheats {
        Cheats {
            god: CheatSeq::new(b"iddqd", 0),
            ammo: CheatSeq::new(b"idkfa", 0),
            ammonokey: CheatSeq::new(b"idfa", 0),
            mus: CheatSeq::new(b"idmus", 2),
            noclip: CheatSeq::new(b"idspispopd", 0),
            commercial_noclip: CheatSeq::new(b"idclip", 0),
            powerup: [
                CheatSeq::new(b"idbeholdv", 0),
                CheatSeq::new(b"idbeholds", 0),
                CheatSeq::new(b"idbeholdi", 0),
                CheatSeq::new(b"idbeholdr", 0),
                CheatSeq::new(b"idbeholda", 0),
                CheatSeq::new(b"idbeholdl", 0),
                CheatSeq::new(b"idbehold", 0),
            ],
            choppers: CheatSeq::new(b"idchoppers", 0),
            clev: CheatSeq::new(b"idclev", 2),
            mypos: CheatSeq::new(b"idmypos", 0),
            amap: CheatSeq::new(b"iddt", 0),
        }
    }
}

// The behold letters in powerup[] order: v/s/i/r/a/l.
const BEHOLD_POWERS: [PowerType; 6] = [
    PowerType::Invulnerability,
    PowerType::Strength,
    PowerType::Invisibility,
    PowerType::Ironfeet,
    PowerType::Allmap,
    PowerType::Infrared,
];

fn hex_u32(buf: &mut [u8; 128], mut k: usize, v: u32) -> usize {
    // %x: lowercase hex, no leading zeros.
    let mut digits = [0u8; 8];
    let mut n: usize = 0;
    if v == 0 {
        digits[0] = b'0';
        n = 1;
    } else {
        let mut t = v;
        while t != 0 {
            let d = (t & 0xf) as u8;
            digits[n] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
            n = n + 1;
            t = t >> 4;
        }
    }
    let mut i = n;
    while i > 0 {
        i = i - 1;
        if k < 128 {
            buf[k] = digits[i];
            k = k + 1;
        }
    }
    k
}

impl Doom {
    // ST_Responder's cheat half (st_stuff.c). `ch` is the
    // character of the key-down event (ev->data2). Returns
    // true when a cheat consumed the key (cheats never
    // consume keys in vanilla — ST_Responder returns false
    // — so this returns false; the effects are the point).
    // Vanilla's ST_Responder has NO demoplayback guard:
    // cheats are blocked during non-singledemo demos only
    // because G_Responder's menu-popup branch (g_game.c)
    // consumes any key first, which the port mirrors in
    // g_responder. In singledemo (-playdemo) that branch
    // is skipped and cheats work, as in vanilla — so there
    // is no demo guard here either. (An earlier draft of
    // this port blocked cheats whenever demo_playback was
    // set; that was stricter than vanilla and is removed.)
    pub fn cheat_responder(&mut self, ch: u8) -> bool {
        if self.game.state != GameState::Level {
            return false;
        }
        let cp = self.game.console_player;
        // The automap cheat (iddt) is checked in
        // AM_Responder, i.e. only while the map is up.
        if self.game.automap_active && self.cheats.amap.check(ch) {
            self.am.cheating = (self.am.cheating + 1) % 3;
        }
        if self.game.netgame {
            return false;
        }
        let nightmare = self.game.skill == Skill::Nightmare;
        if !nightmare {
            // 'dqd' god mode.
            if self.cheats.god.check(ch) {
                self.game.players[cp].cheats = self.game.players[cp].cheats ^ CF_GODMODE;
                if (self.game.players[cp].cheats & CF_GODMODE) != 0 {
                    if let Some(mo) = self.game.players[cp].mo {
                        if mo < self.level.mobjs.len() {
                            self.level.mobjs[mo].health = 100;
                        }
                    }
                    self.game.players[cp].health = 100;
                    self.set_player_message(cp, "Degreelessness Mode On");
                } else {
                    self.set_player_message(cp, "Degreelessness Mode Off");
                }
            }
            // 'fa' arsenal without keys.
            else if self.cheats.ammonokey.check(ch) {
                self.game.players[cp].armorpoints = 200;
                self.game.players[cp].armortype = 2;
                let mut i: usize = 0;
                while i < 9 {
                    self.game.players[cp].weaponowned[i] = true;
                    i = i + 1;
                }
                let mut j: usize = 0;
                while j < 4 {
                    let max = self.game.players[cp].maxammo[j];
                    self.game.players[cp].ammo[j] = max;
                    j = j + 1;
                }
                self.set_player_message(cp, "Ammo (no keys) Added");
            }
            // 'kfa' arsenal with keys.
            else if self.cheats.ammo.check(ch) {
                self.game.players[cp].armorpoints = 200;
                self.game.players[cp].armortype = 2;
                let mut i: usize = 0;
                while i < 9 {
                    self.game.players[cp].weaponowned[i] = true;
                    i = i + 1;
                }
                let mut j: usize = 0;
                while j < 4 {
                    let max = self.game.players[cp].maxammo[j];
                    self.game.players[cp].ammo[j] = max;
                    j = j + 1;
                }
                let mut k: usize = 0;
                while k < 6 {
                    self.game.players[cp].cards[k] = true;
                    k = k + 1;
                }
                self.set_player_message(cp, "Very Happy Ammo Added");
            }
            // 'mus' music change (S_ChangeMusic, looping,
            // when the selection is valid). Doom 1 v1.9 bug
            // fixed in Ultimate: the commercial formula is
            // used when gamemode is commercial or the
            // version is pre-Ultimate. mus_runnin is
            // MusicId 33, mus_e1m1 is MusicId 1.
            else if self.cheats.mus.check(ch) {
                let buf = self.cheats.mus.parameter_buf;
                let commercial = self.identity.mode == GameMode::Commercial
                    || (self.identity.version as u8) < (GameVersion::ExeUltimate as u8);
                if commercial {
                    let num = (buf[0] as i32 - b'0' as i32) * 10 + (buf[1] as i32 - b'0' as i32);
                    if num > 35 {
                        self.set_player_message(cp, "IMPOSSIBLE SELECTION");
                    } else {
                        self.s_change_music(
                            MusicId::from_usize((33 + num - 1) as usize),
                            true,
                        );
                        self.set_player_message(cp, "Music Change");
                    }
                } else {
                    let num = (buf[0] as i32 - b'1' as i32) * 9 + (buf[1] as i32 - b'1' as i32);
                    if num > 31 {
                        self.set_player_message(cp, "IMPOSSIBLE SELECTION");
                    } else {
                        self.s_change_music(MusicId::from_usize((1 + num) as usize), true);
                        self.set_player_message(cp, "Music Change");
                    }
                }
            }
            // Noclip: idspispopd for Doom 1, idclip for
            // commercial.
            else if (self.identity.mode != GameMode::Commercial
                && self.cheats.noclip.check(ch))
                || (self.identity.mode == GameMode::Commercial
                    && self.cheats.commercial_noclip.check(ch))
            {
                self.game.players[cp].cheats = self.game.players[cp].cheats ^ CF_NOCLIP;
                if (self.game.players[cp].cheats & CF_NOCLIP) != 0 {
                    self.set_player_message(cp, "No Clipping Mode ON");
                } else {
                    self.set_player_message(cp, "No Clipping Mode OFF");
                }
            }
            // 'behold?' power-up cheats (each fed the key).
            let mut i: usize = 0;
            while i < 6 {
                if self.cheats.powerup[i].check(ch) {
                    let pw = BEHOLD_POWERS[i];
                    let pi = pw.as_usize();
                    if self.game.players[cp].powers[pi] == 0 {
                        crate::p_inter::give_power(self, cp, pw);
                    } else if pw != PowerType::Strength {
                        self.game.players[cp].powers[pi] = 1;
                    } else {
                        self.game.players[cp].powers[pi] = 0;
                    }
                    self.set_player_message(cp, "Power-up Toggled");
                }
                i = i + 1;
            }
            // 'behold' (bare) shows the power-up menu.
            if self.cheats.powerup[6].check(ch) {
                self.set_player_message(cp, "inVuln, Str, Inviso, Rad, Allmap, or Lite-amp");
            }
            // 'choppers' chainsaw + invulnerability.
            else if self.cheats.choppers.check(ch) {
                self.game.players[cp].weaponowned[WeaponType::Chainsaw.as_usize()] = true;
                self.game.players[cp].powers[PowerType::Invulnerability.as_usize()] = 1;
                self.set_player_message(cp, "... doesn't suck - GM");
            }
            // 'mypos' prints the position.
            else if self.cheats.mypos.check(ch) {
                if let Some(mo) = self.game.players[cp].mo {
                    if mo < self.level.mobjs.len() {
                        let (angle, x, y) = (
                            self.level.mobjs[mo].angle,
                            self.level.mobjs[mo].x as u32,
                            self.level.mobjs[mo].y as u32,
                        );
                        let mut buf = [0u8; 128];
                        let head = b"ang=0x";
                        let mut k: usize = 0;
                        while k < head.len() {
                            buf[k] = head[k];
                            k = k + 1;
                        }
                        k = hex_u32(&mut buf, k, angle);
                        let mid = b";x,y=(0x";
                        let mut m: usize = 0;
                        while m < mid.len() {
                            buf[k] = mid[m];
                            k = k + 1;
                            m = m + 1;
                        }
                        k = hex_u32(&mut buf, k, x);
                        buf[k] = b',';
                        k = k + 1;
                        buf[k] = b'0';
                        k = k + 1;
                        buf[k] = b'x';
                        k = k + 1;
                        k = hex_u32(&mut buf, k, y);
                        buf[k] = b')';
                        k = k + 1;
                        self.set_player_message_buf(cp, &buf, k);
                    }
                }
            }
        }
        // 'clev' change-level cheat (not gated on skill).
        if self.cheats.clev.check(ch) {
            let buf = self.cheats.clev.parameter_buf;
            let (mut epsd, map): (i32, i32) = if self.identity.mode == GameMode::Commercial
            {
                (1, (buf[0] - b'0') as i32 * 10 + (buf[1] - b'0') as i32)
            } else {
                ((buf[0] - b'0') as i32, (buf[1] - b'0') as i32)
            };
            // Chex.exe always warps to episode 1.
            if self.identity.version == GameVersion::ExeChex {
                epsd = 1;
            }
            let valid = epsd >= 1
                && map >= 1
                && !((self.identity.mode == GameMode::Retail) && (epsd > 4 || map > 9))
                && !((self.identity.mode == GameMode::Registered) && (epsd > 3 || map > 9))
                && !((self.identity.mode == GameMode::Shareware) && (epsd > 1 || map > 9))
                && !((self.identity.mode == GameMode::Commercial) && (epsd > 1 || map > 40));
            if valid {
                self.set_player_message(cp, "Changing Level...");
                let skill = self.game.skill;
                self.defer_init_new(skill, epsd, map);
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input;
    use crate::video::read_test_wad;
    use crate::video::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    fn type_cheat(doom: &mut Doom, text: &str) {
        let mut i: usize = 0;
        while i < text.len() {
            doom.cheat_responder(text.as_bytes()[i]);
            i = i + 1;
        }
    }

    #[test]
    fn cheat_seq_matches_and_resets() {
        let mut c = CheatSeq::new(b"iddqd", 0);
        assert!(!c.check(b'i'));
        assert!(!c.check(b'd'));
        assert!(!c.check(b'x')); // wrong key resets
        assert!(!c.check(b'i'));
        assert!(!c.check(b'd'));
        assert!(!c.check(b'd'));
        assert!(!c.check(b'q'));
        assert!(c.check(b'd'));
        // Parameters are read after the sequence.
        let mut m = CheatSeq::new(b"idmus", 2);
        for &b in b"idmus11" {
            let _ = m.check(b);
        }
        assert_eq!(m.parameter_buf, [b'1', b'1']);
    }

    #[test]
    fn idmus_changes_music() {
        // Gap 8: idmus + 2 digits changes the music
        // (S_ChangeMusic, looping) when the selection is
        // valid; an invalid selection only sets the
        // message. This WAD is registered v1.9, so the
        // v1.9 bug applies: the commercial formula is
        // used (version < ExeUltimate), and idmus12 asks
        // for DOOM II track 12 (Theda2) — whose lump is
        // not in this WAD, so typing it aborts with
        // vanilla's W_GetNumForName I_Error (see
        // crate::doom::i_error). That path cannot be
        // exercised in-process — cargo test --release
        // builds with panic=abort, so it would abort the
        // whole test binary — so the test pins the
        // decision instead: the lump lookup for the DOOM
        // II track is None, while a Doom 1 track resolves.
        // With the version set to Ultimate, the Doom 1
        // formula applies and idmus12 is E1M2, which does
        // exist.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        assert!(doom.sound.music_id == MusicId::E1m1);
        // v1.9 path: valid selection, missing lump.
        assert_eq!(doom.music_lump("theda2"), None);
        assert_eq!(doom.music_lump("e1m1"), doom.wad.find_str("D_E1M1"));
        assert!(doom.sound.music_has_song);
        // Ultimate path: the Doom 1 formula, E1M2.
        doom.identity.version = GameVersion::ExeUltimate;
        type_cheat(&mut doom, "idmus12");
        assert!(doom.sound.music_id == MusicId::E1m2);
        assert!(doom.sound.music_has_song);
        assert_eq!(
            doom.game.players[0].message_len,
            "Music Change".len()
        );
        // idmus99 is out of range for Doom 1 (num 80 >
        // 31): the music stays and the message is the
        // impossible-selection one.
        type_cheat(&mut doom, "idmus99");
        assert!(doom.sound.music_id == MusicId::E1m2);
        assert_eq!(
            doom.game.players[0].message_len,
            "IMPOSSIBLE SELECTION".len()
        );
    }

    #[test]
    fn iddqd_toggles_god_mode() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
        type_cheat(&mut doom, "iddqd");
        assert_ne!(doom.game.players[0].cheats & CF_GODMODE, 0);
        assert_eq!(doom.game.players[0].health, 100);
        type_cheat(&mut doom, "iddqd");
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
    }

    // Type text through the full responder chain (g_responder),
    // as process_events does: key and character are the same
    // lowercase byte for letter keys.
    fn type_via_responder(doom: &mut Doom, text: &str) {
        let mut i: usize = 0;
        while i < text.len() {
            let c = text.as_bytes()[i];
            let _ = doom.g_responder(c, c);
            i = i + 1;
        }
    }

    #[test]
    fn cheats_work_in_single_demo() {
        // Vanilla's ST_Responder has no demoplayback guard
        // (st_stuff.c): cheats are blocked during
        // non-singledemo demos only by G_Responder's
        // menu-popup branch (g_game.c), which the port
        // mirrors. In singledemo (-playdemo) that branch
        // is skipped and cheats work, as in vanilla — so
        // the blanket demo_playback guard in
        // cheat_responder was stricter than vanilla and
        // is removed. Typing iddqd through the responder
        // during singledemo playback toggles god mode.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.game.demo_playback = true;
        doom.game.single_demo = true;
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
        type_via_responder(&mut doom, "iddqd");
        assert_ne!(doom.game.players[0].cheats & CF_GODMODE, 0);
        assert_eq!(doom.game.players[0].health, 100);
    }

    #[test]
    fn cheats_blocked_in_attract_demo() {
        // The other half: during a non-singledemo demo
        // (attract loop), any key pops up the menu first
        // (g_game.c menu-popup branch), so the cheat
        // responder never sees the keystrokes and god
        // mode stays off.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.game.demo_playback = true;
        doom.game.single_demo = false;
        type_via_responder(&mut doom, "iddqd");
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
        assert!(doom.menu.active);
    }

    #[test]
    fn idkfa_gives_everything() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        type_cheat(&mut doom, "idkfa");
        let p = &doom.game.players[0];
        assert!(p.weaponowned.iter().all(|&w| w));
        assert!(p.cards.iter().all(|&c| c));
        assert_eq!(p.armorpoints, 200);
        assert_eq!(p.armortype, 2);
        let mut i: usize = 0;
        while i < 4 {
            assert_eq!(p.ammo[i], p.maxammo[i]);
            i = i + 1;
        }
    }

    #[test]
    fn idfa_gives_ammo_but_no_keys() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        type_cheat(&mut doom, "idfa");
        let p = &doom.game.players[0];
        assert!(p.weaponowned.iter().all(|&w| w));
        assert!(p.cards.iter().all(|&c| !c));
    }

    #[test]
    fn idclip_toggles_noclip_and_iddt_cycles_map() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        // idspispopd is the Doom 1 noclip cheat.
        type_cheat(&mut doom, "idspispopd");
        assert_ne!(doom.game.players[0].cheats & CF_NOCLIP, 0);
        type_cheat(&mut doom, "idspispopd");
        assert_eq!(doom.game.players[0].cheats & CF_NOCLIP, 0);
        // iddt cycles the automap cheat level (map up).
        doom.am_responder(input::KEY_TAB);
        assert_eq!(doom.am.cheating, 0);
        type_cheat(&mut doom, "iddt");
        assert_eq!(doom.am.cheating, 1);
        type_cheat(&mut doom, "iddt");
        assert_eq!(doom.am.cheating, 2);
        type_cheat(&mut doom, "iddt");
        assert_eq!(doom.am.cheating, 0);
    }

    #[test]
    fn idclev_warps_to_e1m2() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        assert_eq!(doom.game.map, 1);
        type_cheat(&mut doom, "idclev12");
        assert_eq!(doom.game.d_episode, 1);
        assert_eq!(doom.game.d_map, 2);
        assert_eq!(doom.game.action, crate::g_game::GameAction::NewGame);
    }
}
