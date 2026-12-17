// Thinkers (p_tick.c / d_think.h).
//
// The single ordered thinker list lives in `Level.thinkers`.
// Entries are tombstoned (`Thinker::DEAD`) on removal and
// never compacted during a level, so indices stay valid.
// New thinkers appended during a tic run in the same tic
// (the ticker loop re-checks `thinkers.len()` each iteration,
// like the C linked list).

use crate::doom::Doom;
use crate::p_spec::{Ceiling, Door, FireFlicker, Floor, Glow, LightFlash, Plat, Strobe};

pub enum Thinker {
    DEAD,
    Mobj(usize),
    Player(usize),
    Door(Door),
    Floor(Floor),
    Ceiling(Ceiling),
    Plat(Plat),
    LightFlash(LightFlash),
    Strobe(Strobe),
    Glow(Glow),
    FireFlicker(FireFlicker),
}

pub fn add_thinker(doom: &mut Doom, thinker: Thinker) -> usize {
    doom.level.thinkers.push(thinker);
    doom.level.thinkers.len() - 1
}

// P_Ticker (p_tick.c): run every thinker once, then the
// level specials (P_UpdateSpecials), then the deathmatch
// item respawn (P_RespawnSpecials, a no-op unless
// deathmatch == 2), then leveltime++.
//
// Vanilla P_Ticker runs P_PlayerThink for ALL players
// FIRST, then P_RunThinkers (the thinker list). The
// guest keeps Thinker::Player entries in the same list
// as Thinker::Mobj, and spawn_player adds the player's
// Mobj thinker (via spawn_mobj) BEFORE the Player
// thinker â€” so a single in-order pass runs the player's
// mobj thinker first: friction + move with last tic's
// momentum, then thrust. The position update then lags
// vanilla by one tic (the Phase 4 D2 demo desync, root
// cause 1). The ticker therefore runs in two passes:
// pass 1 runs every Thinker::Player in list order
// (thrust, then P_CalcHeight / bob), pass 2 runs every
// other thinker in list order (mobj friction + movement,
// specials). Thinkers appended during pass 1 (a door
// opened by P_UseLines, a missile fired by a psprite)
// run in pass 2, as in C â€” P_RunThinkers runs after all
// P_PlayerThink calls and reaches list additions made
// during them.
//
// Run protocol (see the Phase 3 contract): the ticker
// takes each thinker out (`mem::replace` with
// `Thinker::DEAD`), calls its handler, then restores it
// unless the handler says done. A mobj thinker is restored
// unless its mobj was removed; a player thinker is always
// restored; a spec thinker is restored only when its
// handler returns `Some` (the handler clears the sector's
// `specialdata` itself when it returns `None`).
pub fn p_ticker(doom: &mut Doom) {
    // Pass 1: all player thinkers, in list order.
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        let is_player = match doom.level.thinkers[i] {
            Thinker::Player(_) => true,
            _ => false,
        };
        if is_player {
            run_thinker(doom, i);
        }
        i = i + 1;
    }
    // Pass 2: every other thinker, in list order.
    // Player thinkers are skipped (already run above).
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        let is_player = match doom.level.thinkers[i] {
            Thinker::Player(_) => true,
            _ => false,
        };
        if !is_player {
            run_thinker(doom, i);
        }
        i = i + 1;
    }
    crate::p_spec::update_specials(doom);
    crate::p_mobj::respawn_specials(doom);
    doom.level.leveltime = doom.level.leveltime.wrapping_add(1);
}

// Run the thinker at list index `i` once, restoring it
// per the protocol above. The caller decides which
// entries run (pass 1: players only; pass 2: the rest).
fn run_thinker(doom: &mut Doom, i: usize) {
    let thinker = std::mem::replace(&mut doom.level.thinkers[i], Thinker::DEAD);
    match thinker {
        Thinker::DEAD => (),
        Thinker::Mobj(idx) => {
            crate::p_mobj::mobj_thinker(doom, idx);
            if idx < doom.level.mobjs.len() && !doom.level.mobjs[idx].removed {
                doom.level.thinkers[i] = Thinker::Mobj(idx);
            }
        }
        Thinker::Player(p) => {
            crate::p_user::player_think(doom, p);
            doom.level.thinkers[i] = Thinker::Player(p);
        }
        Thinker::Door(d) => {
            if let Some(d) = crate::p_spec::think_door(doom, d) {
                doom.level.thinkers[i] = Thinker::Door(d);
            }
        }
        Thinker::Floor(f) => {
            if let Some(f) = crate::p_spec::think_floor(doom, f) {
                doom.level.thinkers[i] = Thinker::Floor(f);
            }
        }
        Thinker::Ceiling(c) => {
            if let Some(c) = crate::p_spec::think_ceiling(doom, c) {
                doom.level.thinkers[i] = Thinker::Ceiling(c);
            }
        }
        Thinker::Plat(p) => {
            if let Some(p) = crate::p_spec::think_plat(doom, p) {
                doom.level.thinkers[i] = Thinker::Plat(p);
            }
        }
        Thinker::LightFlash(f) => {
            if let Some(f) = crate::p_spec::think_light_flash(doom, f) {
                doom.level.thinkers[i] = Thinker::LightFlash(f);
            }
        }
        Thinker::Strobe(s) => {
            if let Some(s) = crate::p_spec::think_strobe(doom, s) {
                doom.level.thinkers[i] = Thinker::Strobe(s);
            }
        }
        Thinker::Glow(g) => {
            if let Some(g) = crate::p_spec::think_glow(doom, g) {
                doom.level.thinkers[i] = Thinker::Glow(g);
            }
        }
        Thinker::FireFlicker(f) => {
            if let Some(f) = crate::p_spec::think_fire_flicker(doom, f) {
                doom.level.thinkers[i] = Thinker::FireFlicker(f);
            }
        }
    }
}
