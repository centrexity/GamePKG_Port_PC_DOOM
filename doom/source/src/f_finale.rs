// f_finale.c â€” the end-of-episode finale.
//
// Stages: TEXT (the episode text typed onto a tiled flat
// at 3 tics per character, then TEXTWAIT tics) ->
// ARTSCREEN (HELP2 / VICTORY2 / the bunny scroll /
// ENDPIC) -> and, in commercial games only, CAST (the
// monster cast after MAP30). Commercial finales skip
// on any button after 50 tics. The texts are the
// d_englsh.h strings, copied verbatim.

use crate::d_iwad::{GameMode, GameVersion};
use crate::doom::Doom;
use crate::g_game::{GameAction, GameState};
use crate::hu_stuff;
use crate::info::{MobjType, StateNum, MOBJINFO, STATES};
use crate::p_pspr::FF_FRAMEMASK;
use crate::sounds::{MusicId, SfxId};

pub const TEXTSPEED: i32 = 3;
pub const TEXTWAIT: i32 = 250;

// Episode texts (d_englsh.h E1TEXT..E4TEXT).
pub const E1TEXT: &str = "Once you beat the big badasses and\n\
clean out the moon base you're supposed\n\
to win, aren't you? Aren't you? Where's\n\
your fat reward and ticket home? What\n\
the hell is this? It's not supposed to\n\
end this way!\n\
\n\
It stinks like rotten meat, but looks\n\
like the lost Deimos base.  Looks like\n\
you're stuck on The Shores of Hell.\n\
The only way out is through.\n\
\n\
To continue the DOOM experience, play\n\
The Shores of Hell and its amazing\n\
sequel, Inferno!\n";

pub const E2TEXT: &str = "You've done it! The hideous cyber-\n\
demon lord that ruled the lost Deimos\n\
moon base has been slain and you\n\
are triumphant! But ... where are\n\
you? You clamber to the edge of the\n\
moon and look down to see the awful\n\
truth.\n\
\n\
Deimos floats above Hell itself!\n\
You've never heard of anyone escaping\n\
from Hell, but you'll make the bastards\n\
sorry they ever heard of you! Quickly,\n\
you rappel down to  the surface of\n\
Hell.\n\
\n\
Now, it's on to the final chapter of\n\
DOOM! -- Inferno.";

pub const E3TEXT: &str = "The loathsome spiderdemon that\n\
masterminded the invasion of the moon\n\
bases and caused so much death has had\n\
its ass kicked for all time.\n\
\n\
A hidden doorway opens and you enter.\n\
You've proven too tough for Hell to\n\
contain, and now Hell at last plays\n\
fair -- for you emerge from the door\n\
to see the green fields of Earth!\n\
Home at last.\n\
\n\
You wonder what's been happening on\n\
Earth while you were battling evil\n\
unleashed. It's good that no Hell-\n\
spawn could have come through that\n\
door with you ...";

pub const E4TEXT: &str = "the spider mastermind must have sent forth\n\
its legions of hellspawn before your\n\
final confrontation with that terrible\n\
beast from hell.  but you stepped forward\n\
and brought forth eternal damnation and\n\
suffering upon the horde as a true hero\n\
would in the face of something so evil.\n\
\n\
besides, someone was gonna pay for what\n\
happened to daisy, your pet rabbit.\n\
\n\
but now, you see spread before you more\n\
potential pain and gibbitude as a nation\n\
of demons run amok among our cities.\n\
\n\
next stop, hell on earth!";

// Commercial texts (d_englsh.h C1TEXT..C6TEXT).
pub const C1TEXT: &str = "YOU HAVE ENTERED DEEPLY INTO THE INFESTED\n\
STARPORT. BUT SOMETHING IS WRONG. THE\n\
MONSTERS HAVE BROUGHT THEIR OWN REALITY\n\
WITH THEM, AND THE STARPORT'S TECHNOLOGY\n\
IS BEING SUBVERTED BY THEIR PRESENCE.\n\
\n\
AHEAD, YOU SEE AN OUTPOST OF HELL, A\n\
FORTIFIED ZONE. IF YOU CAN GET PAST IT,\n\
YOU CAN PENETRATE INTO THE HAUNTED HEART\n\
OF THE STARBASE AND FIND THE CONTROLLING\n\
SWITCH WHICH HOLDS EARTH'S POPULATION\n\
HOSTAGE.";

pub const C2TEXT: &str = "YOU HAVE WON! YOUR VICTORY HAS ENABLED\n\
HUMANKIND TO EVACUATE EARTH AND ESCAPE\n\
THE NIGHTMARE.  NOW YOU ARE THE ONLY\n\
HUMAN LEFT ON THE FACE OF THE PLANET.\n\
CANNIBAL MUTATIONS, CARNIVOROUS ALIENS,\n\
AND EVIL SPIRITS ARE YOUR ONLY NEIGHBORS.\n\
YOU SIT BACK AND WAIT FOR DEATH, CONTENT\n\
THAT YOU SAVED YOUR SPECIES.\n\
\n\
BUT THEN, EARTH CONTROL BEAMS DOWN A\n\
MESSAGE FROM SPACE: \"SENSORS HAVE LOCATED\n\
THE SOURCE OF THE ALIEN INVASION. IF YOU\n\
GO THERE, YOU MAY BE ABLE TO BLOCK THEIR\n\
ENTRY.  THE ALIEN BASE IS IN THE HEART OF\n\
YOUR OWN HOME CITY, NOT FAR FROM THE\n\
STARPORT.\" SLOWLY AND PAINFULLY YOU GET\n\
UP AND RETURN TO THE FRAY.";

pub const C3TEXT: &str = "YOU ARE AT THE CORRUPT HEART OF THE CITY,\n\
SURROUNDED BY THE CORPSES OF YOUR ENEMIES.\n\
YOU SEE NO WAY TO DESTROY THE CREATURES'\n\
ENTRYWAY ON THIS SIDE, SO YOU CLENCH YOUR\n\
TEETH AND PLUNGE THROUGH IT.\n\
\n\
THERE MUST BE A WAY TO CLOSE IT ON THE\n\
OTHER SIDE. WHAT DO YOU CARE IF YOU'VE\n\
GOT TO GO THROUGH HELL TO GET TO IT?";

pub const C4TEXT: &str = "THE HORRENDOUS VISAGE OF THE BIGGEST\n\
DEMON YOU'VE EVER SEEN CRUMBLES BEFORE\n\
YOU, AFTER YOU PUMP YOUR ROCKETS INTO\n\
HIS EXPOSED BRAIN. THE MONSTER SHRIVELS\n\
UP AND DIES, ITS THRASHING LIMBS\n\
DEVASTATING UNTOLD MILES OF HELL'S\n\
SURFACE.\n\
\n\
YOU'VE DONE IT. THE INVASION IS OVER.\n\
EARTH IS SAVED. HELL IS A WRECK. YOU\n\
WONDER WHERE BAD FOLKS WILL GO WHEN THEY\n\
DIE, NOW. WIPING THE SWEAT FROM YOUR\n\
FOREHEAD YOU BEGIN THE LONG TREK BACK\n\
HOME. REBUILDING EARTH OUGHT TO BE A\n\
LOT MORE FUN THAN RUINING IT WAS.\n";

pub const C5TEXT: &str = "CONGRATULATIONS, YOU'VE FOUND THE SECRET\n\
LEVEL! LOOKS LIKE IT'S BEEN BUILT BY\n\
HUMANS, RATHER THAN DEMONS. YOU WONDER\n\
WHO THE INMATES OF THIS CORNER OF HELL\n\
WILL BE.";

pub const C6TEXT: &str = "CONGRATULATIONS, YOU'VE FOUND THE\n\
SUPER SECRET LEVEL!  YOU'D BETTER\n\
BLAZE THROUGH THIS ONE!\n";

// The cast order (f_finale.c castorder): name + type.
pub const CASTORDER: [(&str, MobjType); 17] = [
    ("ZOMBIEMAN", MobjType::POSSESSED),
    ("SHOTGUN GUY", MobjType::SHOTGUY),
    ("HEAVY WEAPON DUDE", MobjType::CHAINGUY),
    ("IMP", MobjType::TROOP),
    ("DEMON", MobjType::SERGEANT),
    ("LOST SOUL", MobjType::SKULL),
    ("CACODEMON", MobjType::HEAD),
    ("HELL KNIGHT", MobjType::KNIGHT),
    ("BARON OF HELL", MobjType::BRUISER),
    ("ARACHNOTRON", MobjType::BABY),
    ("PAIN ELEMENTAL", MobjType::PAIN),
    ("REVENANT", MobjType::UNDEAD),
    ("MANCUBUS", MobjType::FATSO),
    ("ARCH-VILE", MobjType::VILE),
    ("THE SPIDER MASTERMIND", MobjType::SPIDER),
    ("THE CYBERDEMON", MobjType::CYBORG),
    ("OUR HERO", MobjType::PLAYER),
];

// Manual Clone/Copy/PartialEq/Debug (no #[derive] in
// the guest).
pub enum FinaleStage {
    TEXT,
    ARTSCREEN,
    CAST,
}

impl Clone for FinaleStage {
    fn clone(&self) -> FinaleStage {
        *self
    }
}

impl Copy for FinaleStage {}

impl PartialEq for FinaleStage {
    fn eq(&self, other: &FinaleStage) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for FinaleStage {}

pub struct Finale {
    pub stage: FinaleStage,
    pub count: i32,
    pub text: &'static str,
    pub flat: &'static str,
    pub cast_num: usize,
    pub cast_tics: i32,
    pub cast_state: StateNum,
    pub cast_death: bool,
    pub cast_frames: i32,
    pub cast_on_melee: i32,
    pub cast_attacking: bool,
    pub bunny_last_stage: i32,
}

impl Finale {
    pub fn new() -> Finale {
        Finale {
            stage: FinaleStage::TEXT,
            count: 0,
            text: E1TEXT,
            flat: "FLOOR4_8",
            cast_num: 0,
            cast_tics: 0,
            cast_state: StateNum::NULL,
            cast_death: false,
            cast_frames: 0,
            cast_on_melee: 0,
            cast_attacking: false,
            bunny_last_stage: 0,
        }
    }
}

impl Doom {
    // F_StartFinale (f_finale.c): pick the text screen for
    // this episode/map (Chex Quest: level 5), set the
    // finale state. The victory music starts here too
    // (mus_victor for Doom 1, mus_read_m for commercial),
    // looping â€” the same S_ChangeMusic call as vanilla.
    pub fn start_finale(&mut self) {
        if self.identity.mode == GameMode::COMMERCIAL {
            self.s_change_music(MusicId::READM, true);
        } else {
            self.s_change_music(MusicId::VICTOR, true);
        }
        let commercial = self.identity.mode == GameMode::COMMERCIAL;
        let (text, flat): (&'static str, &'static str) = if commercial {
            match self.game.map {
                6 => (C1TEXT, "SLIME16"),
                11 => (C2TEXT, "RROCK14"),
                20 => (C3TEXT, "RROCK07"),
                30 => (C4TEXT, "RROCK17"),
                15 => (C5TEXT, "RROCK13"),
                31 => (C6TEXT, "RROCK19"),
                _ => (C4TEXT, "RROCK17"),
            }
        } else {
            match self.game.episode {
                1 => (E1TEXT, "FLOOR4_8"),
                2 => (E2TEXT, "SFLR6_1"),
                3 => (E3TEXT, "MFLR8_4"),
                4 => (E4TEXT, "MFLR8_3"),
                _ => (E1TEXT, "FLOOR4_8"),
            }
        };
        // The Chex hack moves the doom text screen to level
        // 5; the text itself is the episode text either way.
        let _ = self.identity.version == GameVersion::EXECHEX;
        self.finale.text = text;
        self.finale.flat = flat;
        self.finale.stage = FinaleStage::TEXT;
        self.finale.count = 0;
        self.finale.bunny_last_stage = 0;
        self.game.state = GameState::FINALE;
        self.game.automap_active = false;
    }

    // F_StartCast (f_finale.c).
    pub fn start_cast(&mut self) {
        self.game.wipe_state = None;
        self.finale.cast_num = 0;
        let ty = CASTORDER[0].1;
        let st = MOBJINFO[ty.as_usize()].seestate;
        self.finale.cast_state = st;
        self.finale.cast_tics = STATES[st.as_usize()].tics;
        self.finale.cast_death = false;
        self.finale.stage = FinaleStage::CAST;
        self.finale.cast_frames = 0;
        self.finale.cast_on_melee = 0;
        self.finale.cast_attacking = false;
    }

    // F_CastResponder (f_finale.c): any key goes into the
    // death frame (once).
    pub fn f_cast_responder(&mut self) -> bool {
        if self.finale.cast_death {
            return true;
        }
        self.finale.cast_death = true;
        let ty = CASTORDER[self.finale.cast_num].1;
        let info = &MOBJINFO[ty.as_usize()];
        let st = info.deathstate;
        let deathsound = SfxId::from_i32(info.deathsound);
        self.finale.cast_state = st;
        self.finale.cast_tics = STATES[st.as_usize()].tics;
        self.finale.cast_frames = 0;
        self.finale.cast_attacking = false;
        if deathsound != SfxId::NONE {
            self.s_start_sound(None, deathsound);
        }
        true
    }

    // F_CastTicker (f_finale.c).
    fn f_cast_ticker(&mut self) {
        self.finale.cast_tics = self.finale.cast_tics - 1;
        if self.finale.cast_tics > 0 {
            return;
        }
        let st = self.finale.cast_state;
        let state = &STATES[st.as_usize()];
        if state.tics == -1 || state.next == StateNum::NULL {
            // switch from deathstate to next monster
            self.finale.cast_num = self.finale.cast_num + 1;
            self.finale.cast_death = false;
            if self.finale.cast_num >= CASTORDER.len() {
                self.finale.cast_num = 0;
            }
            let ty = CASTORDER[self.finale.cast_num].1;
            let info = &MOBJINFO[ty.as_usize()];
            let seesound = SfxId::from_i32(info.seesound);
            if seesound != SfxId::NONE {
                self.s_start_sound(None, seesound);
            }
            let nst = info.seestate;
            self.finale.cast_state = nst;
            self.finale.cast_frames = 0;
        } else {
            // just advance to next state in animation
            if st == StateNum::PLAYATK1 {
                // Oh, gross hack! (stopattack)
                self.finale.cast_attacking = false;
                self.finale.cast_frames = 0;
                let ty = CASTORDER[self.finale.cast_num].1;
                let nst = MOBJINFO[ty.as_usize()].seestate;
                self.finale.cast_state = nst;
            } else {
                let nst = state.next;
                self.finale.cast_state = nst;
                self.finale.cast_frames = self.finale.cast_frames + 1;
                // Vanilla cast attack sound effects (f_finale.c).
                let sfx = match nst {
                    StateNum::PLAYATK1 => SfxId::DSHTGN,
                    StateNum::POSSATK2 => SfxId::PISTOL,
                    StateNum::SPOSATK2 => SfxId::SHOTGN,
                    StateNum::VILEATK2 => SfxId::VILATK,
                    StateNum::SKELFIST2 => SfxId::SKESWG,
                    StateNum::SKELFIST4 => SfxId::PUNCH,
                    StateNum::SKELMISS2 => SfxId::FIRSHT,
                    StateNum::FATTATK8 | StateNum::FATTATK5 | StateNum::FATTATK2 => SfxId::FIRSHT,
                    StateNum::CPOSATK2 | StateNum::CPOSATK3 | StateNum::CPOSATK4 => SfxId::SHOTGN,
                    StateNum::TROOATK3 => SfxId::CLAW,
                    StateNum::SARGATK2 => SfxId::SGTATK,
                    StateNum::BOSSATK2 | StateNum::BOS2ATK2 | StateNum::HEADATK2 => SfxId::FIRSHT,
                    StateNum::SKULLATK2 => SfxId::SKLATK,
                    StateNum::SPIDATK2 | StateNum::SPIDATK3 => SfxId::SHOTGN,
                    StateNum::BSPIATK2 => SfxId::PLASMA,
                    StateNum::CYBERATK2 | StateNum::CYBERATK4 | StateNum::CYBERATK6 => SfxId::RLAUNC,
                    StateNum::PAINATK3 => SfxId::SKLATK,
                    _ => SfxId::NONE,
                };
                if sfx != SfxId::NONE {
                    self.s_start_sound(None, sfx);
                }
            }
        }
        if self.finale.cast_frames == 12 {
            // go into attack frame
            self.finale.cast_attacking = true;
            let ty = CASTORDER[self.finale.cast_num].1;
            let info = &MOBJINFO[ty.as_usize()];
            let nst = if self.finale.cast_on_melee != 0 {
                info.meleestate
            } else {
                info.missilestate
            };
            self.finale.cast_on_melee = self.finale.cast_on_melee ^ 1;
            let nst = if nst == StateNum::NULL {
                if self.finale.cast_on_melee != 0 {
                    info.meleestate
                } else {
                    info.missilestate
                }
            } else {
                nst
            };
            self.finale.cast_state = nst;
        }
        if self.finale.cast_attacking {
            let ty = CASTORDER[self.finale.cast_num].1;
            let see = MOBJINFO[ty.as_usize()].seestate;
            if self.finale.cast_frames == 24 || self.finale.cast_state == see {
                self.finale.cast_attacking = false;
                self.finale.cast_frames = 0;
                self.finale.cast_state = see;
            }
        }
        let st = self.finale.cast_state;
        let mut tics = STATES[st.as_usize()].tics;
        if tics == -1 {
            tics = 15;
        }
        self.finale.cast_tics = tics;
    }

    // F_Ticker (f_finale.c).
    pub fn f_ticker(&mut self) {
        // check for skipping (commercial only)
        if self.identity.mode == GameMode::COMMERCIAL && self.finale.count > 50 {
            let mut i: usize = 0;
            while i < 4 {
                if self.game.players[i].cmd.buttons != 0 {
                    break;
                }
                i = i + 1;
            }
            if i < 4 {
                if self.game.map == 30 {
                    self.start_cast();
                } else {
                    self.game.action = GameAction::WORLDDONE;
                }
            }
        }
        // advance animation
        self.finale.count = self.finale.count + 1;
        if self.finale.stage == FinaleStage::CAST {
            self.f_cast_ticker();
            return;
        }
        if self.identity.mode == GameMode::COMMERCIAL {
            return;
        }
        if self.finale.stage == FinaleStage::TEXT
            && self.finale.count
                > (self.finale.text.len() as i32) * TEXTSPEED + TEXTWAIT
        {
            self.finale.count = 0;
            self.finale.stage = FinaleStage::ARTSCREEN;
            self.game.wipe_state = None;
            // Episode 3 plays mus_bunny here (S_StartMusic,
            // i.e. not looping â€” the same call as vanilla).
            if self.game.episode == 3 {
                self.s_start_music(MusicId::BUNNY);
            }
        }
    }

    // F_TextWrite (f_finale.c): tile the flat over the
    // screen, then type the text from (10,10) with the HU
    // font, uppercased, one char per TEXTSPEED tics.
    fn f_text_write(&mut self) {
        // Tile the 64x64 flat.
        let flat_idx = self.wad.find_str(self.finale.flat);
        if let Some(idx) = flat_idx {
            let flat = self.wad.lump_data(idx);
            if flat.len() >= 4096 {
                let s = if self.video.scale >= 1 { self.video.scale } else { 1 };
                let w = self.video.width;
                let h = self.video.height;
                let mut y: usize = 0;
                while y < h {
                    let row = ((y / s) & 63) * 64;
                    let dst_row = y * w;
                    let mut x: usize = 0;
                    while x < w {
                        self.video.frame[dst_row + x] = flat[row + ((x / s) & 63)];
                        x = x + 1;
                    }
                    y = y + 1;
                }
            }
        }
        let mut count = (self.finale.count - 10) / TEXTSPEED;
        if count < 0 {
            count = 0;
        }
        let text = self.finale.text.as_bytes();
        let mut cx: i32 = 10;
        let mut cy: i32 = 10;
        let mut i: usize = 0;
        while count > 0 && i < text.len() {
            let c = text[i];
            i = i + 1;
            count = count - 1;
            if c == 0 {
                break;
            }
            if c == b'\n' {
                cx = 10;
                cy = cy + 11;
                continue;
            }
            let up = if c >= b'a' && c <= b'z' { c - 32 } else { c };
            if up < hu_stuff::HU_FONTSTART || up > hu_stuff::HU_FONTEND {
                cx = cx + 4;
                continue;
            }
            if let Some(patch) = hu_stuff::font_patch(&self.wad, up) {
                let w = crate::v_video::patch_width(patch).unwrap_or(0) as i32;
                if cx + w > 320 {
                    break;
                }
                crate::v_video::draw_patch(&mut self.video, cx, cy, patch);
                cx = cx + w;
            }
        }
    }

    // F_CastPrint (f_finale.c): the cast name, centred at
    // y=180 in the HU font.
    fn f_cast_print(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let mut width: i32 = 0;
        let mut i: usize = 0;
        while i < bytes.len() {
            let c = bytes[i];
            i = i + 1;
            let up = if c >= b'a' && c <= b'z' { c - 32 } else { c };
            if up < hu_stuff::HU_FONTSTART || up > hu_stuff::HU_FONTEND {
                width = width + 4;
                continue;
            }
            if let Some(patch) = hu_stuff::font_patch(&self.wad, up) {
                width = width + crate::v_video::patch_width(patch).unwrap_or(0) as i32;
            }
        }
        let mut cx: i32 = 160 - width / 2;
        let mut j: usize = 0;
        while j < bytes.len() {
            let c = bytes[j];
            j = j + 1;
            let up = if c >= b'a' && c <= b'z' { c - 32 } else { c };
            if up < hu_stuff::HU_FONTSTART || up > hu_stuff::HU_FONTEND {
                cx = cx + 4;
                continue;
            }
            if let Some(patch) = hu_stuff::font_patch(&self.wad, up) {
                let w = crate::v_video::patch_width(patch).unwrap_or(0) as i32;
                crate::v_video::draw_patch(&mut self.video, cx, 180, patch);
                cx = cx + w;
            }
        }
    }

    // F_CastDrawer (f_finale.c): BOSSBACK, the name, and
    // the current frame in the middle of the screen.
    fn f_cast_drawer(&mut self) {
        if let Some(idx) = self.wad.find_str("BOSSBACK") {
            let patch = self.wad.lump_data(idx);
            crate::v_video::draw_patch(&mut self.video, 0, 0, patch);
        }
        let name = CASTORDER[self.finale.cast_num].0;
        self.f_cast_print(name);
        let st = self.finale.cast_state;
        let state = &STATES[st.as_usize()];
        let spr_idx = state.sprite.as_usize();
        if spr_idx < self.rdata.sprites.len() {
            let sprdef = &self.rdata.sprites[spr_idx];
            let frame_idx = (state.frame & FF_FRAMEMASK) as usize;
            if frame_idx < sprdef.frames.len() {
                let sprframe = sprdef.frames[frame_idx];
                let lump = sprframe.lump[0];
                let flip = sprframe.flip[0];
                if lump >= 0 {
                    let widx = (self.rdata.firstspritelump as i32 + lump) as usize;
                    let patch = self.wad.lump_data(widx);
                    if flip {
                        crate::v_video::draw_patch_flipped(&mut self.video, 160, 170, patch);
                    } else {
                        crate::v_video::draw_patch(&mut self.video, 160, 170, patch);
                    }
                }
            }
        }
    }

    // F_BunnyScroll (f_finale.c): the episode-3 scroll.
    fn f_bunny_scroll(&mut self) {
        let p1 = self.wad.find_str("PFUB2");
        let p2 = self.wad.find_str("PFUB1");
        let mut scrolled = 320 - (self.finale.count - 230) / 2;
        if scrolled > 320 {
            scrolled = 320;
        }
        if scrolled < 0 {
            scrolled = 0;
        }
        let mut x: i32 = 0;
        while x < 320 {
            if x + scrolled < 320 {
                if let Some(idx) = p1 {
                    let patch = self.wad.lump_data(idx);
                    crate::v_video::draw_patch_col(&mut self.video, patch, (x + scrolled) as usize, x);
                }
            } else if let Some(idx) = p2 {
                let patch = self.wad.lump_data(idx);
                crate::v_video::draw_patch_col(
                    &mut self.video,
                    patch,
                    (x + scrolled - 320) as usize,
                    x,
                );
            }
            x = x + 1;
        }
        if self.finale.count < 1130 {
            return;
        }
        if self.finale.count < 1180 {
            if let Some(idx) = self.wad.find_str("END0") {
                let patch = self.wad.lump_data(idx);
                crate::v_video::draw_patch(&mut self.video, (320 - 13 * 8) / 2, (200 - 8 * 8) / 2, patch);
            }
            self.finale.bunny_last_stage = 0;
            return;
        }
        let mut stage = (self.finale.count - 1180) / 5;
        if stage > 6 {
            stage = 6;
        }
        if stage > self.finale.bunny_last_stage {
            self.s_start_sound(None, SfxId::PISTOL);
            self.finale.bunny_last_stage = stage;
        }
        let mut name = [0u8; 8];
        name[0] = b'E';
        name[1] = b'N';
        name[2] = b'D';
        name[3] = b'0' + stage as u8;
        if let Some(idx) = self.wad.find(&name) {
            let patch = self.wad.lump_data(idx);
            crate::v_video::draw_patch(&mut self.video, (320 - 13 * 8) / 2, (200 - 8 * 8) / 2, patch);
        }
    }

    // F_ArtScreenDrawer (f_finale.c).
    fn f_art_screen_drawer(&mut self) {
        if self.game.episode == 3 {
            self.f_bunny_scroll();
            return;
        }
        let lumpname: &str = match self.game.episode {
            1 => {
                if self.identity.mode == GameMode::RETAIL {
                    "CREDIT"
                } else {
                    "HELP2"
                }
            }
            2 => "VICTORY2",
            4 => "ENDPIC",
            _ => return,
        };
        if let Some(idx) = self.wad.find_str(lumpname) {
            let patch = self.wad.lump_data(idx);
            crate::v_video::draw_patch(&mut self.video, 0, 0, patch);
        }
    }

    // F_Drawer (f_finale.c).
    pub fn f_drawer(&mut self) {
        match self.finale.stage {
            FinaleStage::CAST => self.f_cast_drawer(),
            FinaleStage::TEXT => self.f_text_write(),
            FinaleStage::ARTSCREEN => self.f_art_screen_drawer(),
        }
    }
}
