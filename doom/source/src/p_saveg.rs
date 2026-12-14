// Vanilla save/load (g_game.c / p_saveg.c), as original Rust.
//
// Vanilla writes one file per slot (doomsav0..5) plus a
// default.cfg. The host gives the guest exactly one
// persistence primitive — the single tick-save blob
// (`gamepkg::save_read` / `save_write`, atomic replace,
// 1 MiB limit) — so all six slots plus the config record
// are packed into that one blob (layout below).
//
// What is archived follows vanilla, section by section:
//   header: description, version, skill/episode/map,
//     player-in-game, leveltime (P_WriteSaveGameHeader)
//   players: P_ArchivePlayers (full player_t)
//   world: P_ArchiveWorld (sectors + lines + sides)
//   thinkers: P_ArchiveThinkers (mobjs) + the player
//     thinkers, which vanilla does not archive because
//     P_PlayerThink is not a thinker in C — the guest
//     keeps Thinker::Player in the same list, so the
//     whole thinker list is archived in list order
//     (indices stay valid: mobj.thinker points into it)
//   specials: P_ArchiveSpecials (doors/floors/ceilings/
//     plats/lights, which are thinker entries here)
// Extras vanilla does NOT archive, archived here because
// the round-trip must restore identical sim state rather
// than merely vanilla-compatible state: the two random
// indices (M_Random / P_Random streams), the flat/texture
// animation translations, the item-respawn queue, and the
// respawn/fast flags. Sector thinglists and blockmap links
// are rebuilt from the mobjs on load (P_SetThingPosition),
// as vanilla does.
//
// Load (G_DoLoadGame): read the header, G_InitNew the
// base level, restore leveltime, then unarchive players,
// world, thinkers, specials — in that order.

use crate::d_iwad::Skill;
use crate::doom::Doom;
use crate::g_game::{GamePlayer, PlayerState};
use crate::info::{MobjType, SpriteNum, StateNum, WeaponType};
use crate::m_config::{decode_config, encode_config, Config, CONFIG_RECORD_LEN};
use crate::p_mapdata::MapThing;
use crate::p_mobj::Mobj;
use crate::p_pspr::Psprite;
use crate::p_spec::{Ceiling, CeilingType, Door, DoorType, FireFlicker, Floor, FloorType, Glow, LightFlash, Plat, PlatStatus, PlatType, Strobe};
use crate::p_tick::Thinker;

// ---- blob layout -------------------------------------------------
//   0..8    magic "DOOMSVB1"
//   8..12   version u32 LE (1)
//   12..16  config length u32 LE (64)
//   16..20  config offset u32 LE
//   20..260 six slot entries, 40 bytes each:
//     +0  present u8 (0/1)
//     +1  name[24]
//     +25 len u32 LE (slot payload bytes)
//     +29 off u32 LE (offset into the blob)
//     +33 checksum u32 LE (FNV-1a over the payload)
//     +37..40 padding (zero)
//   260..  config record, then the slot payloads in
//         slot order. Total must stay <= 1 MiB (the host
//         limit); build_blob returns None past it.
pub const BLOB_MAGIC: [u8; 8] = *b"DOOMSVB1";
pub const BLOB_VERSION: u32 = 1;
pub const BLOB_HEADER_LEN: usize = 260;
pub const SLOT_ENTRY_LEN: usize = 40;
pub const MAX_SLOTS: usize = 6;
pub const BLOB_LIMIT: usize = 1024 * 1024;
pub const SAVE_PAYLOAD_VERSION: u32 = 1;

pub fn blob_checksum(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    let mut i: usize = 0;
    while i < data.len() {
        h = (h ^ (data[i] as u32)).wrapping_mul(0x01000193);
        i = i + 1;
    }
    h
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    let b = v.to_le_bytes();
    let mut i: usize = 0;
    while i < 4 {
        out.push(b[i]);
        i = i + 1;
    }
}

fn put_i32(out: &mut Vec<u8>, v: i32) {
    put_u32(out, v as u32);
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    let b = v.to_le_bytes();
    out.push(b[0]);
    out.push(b[1]);
}

fn put_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

fn put_bool(out: &mut Vec<u8>, v: bool) {
    put_i32(out, if v { 1 } else { 0 });
}

fn put_name8(out: &mut Vec<u8>, n: &[u8; 8]) {
    let mut i: usize = 0;
    while i < 8 {
        out.push(n[i]);
        i = i + 1;
    }
}

fn put_opt(out: &mut Vec<u8>, v: Option<usize>) {
    match v {
        Some(i) => put_i32(out, i as i32),
        None => put_i32(out, -1),
    }
}

// One slot's contents inside a blob.
pub struct SlotData {
    pub name: [u8; 24],
    pub name_len: usize,
    pub payload: Vec<u8>,
}

// Build a blob from the slots and the config. None when
// the result would exceed the host's 1 MiB limit.
pub fn build_blob(slots: &[Option<SlotData>; MAX_SLOTS], config: &Config) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < 8 {
        out.push(BLOB_MAGIC[i]);
        i = i + 1;
    }
    put_u32(&mut out, BLOB_VERSION);
    put_u32(&mut out, CONFIG_RECORD_LEN as u32);
    put_u32(&mut out, BLOB_HEADER_LEN as u32);
    // Slot entries, offsets filled in once the payload
    // positions are known.
    let mut offset = BLOB_HEADER_LEN + CONFIG_RECORD_LEN;
    let mut entries: [[u8; SLOT_ENTRY_LEN]; MAX_SLOTS] = [[0u8; SLOT_ENTRY_LEN]; MAX_SLOTS];
    let mut s: usize = 0;
    while s < MAX_SLOTS {
        match &slots[s] {
            Some(slot) => {
                entries[s][0] = 1;
                let mut k: usize = 0;
                while k < 24 {
                    entries[s][1 + k] = slot.name[k];
                    k = k + 1;
                }
                let len = slot.payload.len() as u32;
                let b = len.to_le_bytes();
                entries[s][25] = b[0];
                entries[s][26] = b[1];
                entries[s][27] = b[2];
                entries[s][28] = b[3];
                let b = (offset as u32).to_le_bytes();
                entries[s][29] = b[0];
                entries[s][30] = b[1];
                entries[s][31] = b[2];
                entries[s][32] = b[3];
                let b = blob_checksum(&slot.payload).to_le_bytes();
                entries[s][33] = b[0];
                entries[s][34] = b[1];
                entries[s][35] = b[2];
                entries[s][36] = b[3];
                offset = offset + slot.payload.len();
            }
            None => (),
        }
        s = s + 1;
    }
    if offset > BLOB_LIMIT {
        return None;
    }
    let mut s: usize = 0;
    while s < MAX_SLOTS {
        let mut k: usize = 0;
        while k < SLOT_ENTRY_LEN {
            out.push(entries[s][k]);
            k = k + 1;
        }
        s = s + 1;
    }
    let rec = encode_config(config);
    let mut i: usize = 0;
    while i < CONFIG_RECORD_LEN {
        out.push(rec[i]);
        i = i + 1;
    }
    let mut s: usize = 0;
    while s < MAX_SLOTS {
        if let Some(slot) = &slots[s] {
            let mut k: usize = 0;
            while k < slot.payload.len() {
                out.push(slot.payload[k]);
                k = k + 1;
            }
        }
        s = s + 1;
    }
    Some(out)
}

// A parsed blob: the config record and, per slot, the
// payload range (when present and the checksum matches).
pub struct BlobIndex {
    pub config: Option<Config>,
    pub slots: [Option<(usize, usize)>; MAX_SLOTS],
    pub names: [[u8; 24]; MAX_SLOTS],
    pub name_lens: [usize; MAX_SLOTS],
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 > b.len() {
        return None;
    }
    Some(
        (b[off] as u32)
            | ((b[off + 1] as u32) << 8)
            | ((b[off + 2] as u32) << 16)
            | ((b[off + 3] as u32) << 24),
    )
}

pub fn parse_blob(blob: &[u8]) -> Option<BlobIndex> {
    if blob.len() < BLOB_HEADER_LEN {
        return None;
    }
    let mut i: usize = 0;
    while i < 8 {
        if blob[i] != BLOB_MAGIC[i] {
            return None;
        }
        i = i + 1;
    }
    if read_u32_le(blob, 8)? != BLOB_VERSION {
        return None;
    }
    let cfg_len = read_u32_le(blob, 12)? as usize;
    let cfg_off = read_u32_le(blob, 16)? as usize;
    let mut config: Option<Config> = None;
    if cfg_len == CONFIG_RECORD_LEN && cfg_off + cfg_len <= blob.len() {
        config = decode_config(&blob[cfg_off..cfg_off + cfg_len]);
    }
    let mut slots: [Option<(usize, usize)>; MAX_SLOTS] = [None; MAX_SLOTS];
    let mut names: [[u8; 24]; MAX_SLOTS] = [[0u8; 24]; MAX_SLOTS];
    let mut name_lens: [usize; MAX_SLOTS] = [0; MAX_SLOTS];
    let mut s: usize = 0;
    while s < MAX_SLOTS {
        let e = 20 + s * SLOT_ENTRY_LEN;
        if blob[e] == 1 {
            let mut k: usize = 0;
            while k < 24 {
                names[s][k] = blob[e + 1 + k];
                k = k + 1;
            }
            let mut l: usize = 0;
            while l < 24 && names[s][l] != 0 {
                l = l + 1;
            }
            name_lens[s] = l;
            let len = read_u32_le(blob, e + 25)? as usize;
            let off = read_u32_le(blob, e + 29)? as usize;
            let sum = read_u32_le(blob, e + 33)?;
            if off + len <= blob.len() && blob_checksum(&blob[off..off + len]) == sum {
                slots[s] = Some((off, len));
            }
        }
        s = s + 1;
    }
    Some(BlobIndex {
        config: config,
        slots: slots,
        names: names,
        name_lens: name_lens,
    })
}

// ---- save payload: reader ---------------------------------------
pub struct Reader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data: data, pos: 0 }
    }

    pub fn u8(&mut self) -> Option<u8> {
        if self.pos >= self.data.len() {
            return None;
        }
        let v = self.data[self.pos];
        self.pos = self.pos + 1;
        Some(v)
    }

    pub fn u16(&mut self) -> Option<u16> {
        if self.pos + 2 > self.data.len() {
            return None;
        }
        let v = (self.data[self.pos] as u16) | ((self.data[self.pos + 1] as u16) << 8);
        self.pos = self.pos + 2;
        Some(v)
    }

    pub fn u32(&mut self) -> Option<u32> {
        if self.pos + 4 > self.data.len() {
            return None;
        }
        let v = (self.data[self.pos] as u32)
            | ((self.data[self.pos + 1] as u32) << 8)
            | ((self.data[self.pos + 2] as u32) << 16)
            | ((self.data[self.pos + 3] as u32) << 24);
        self.pos = self.pos + 4;
        Some(v)
    }

    pub fn i32(&mut self) -> Option<i32> {
        match self.u32() {
            Some(v) => Some(v as i32),
            None => None,
        }
    }

    pub fn bool(&mut self) -> Option<bool> {
        match self.i32() {
            Some(v) => Some(v != 0),
            None => None,
        }
    }

    pub fn name8(&mut self) -> Option<[u8; 8]> {
        if self.pos + 8 > self.data.len() {
            return None;
        }
        let mut n = [0u8; 8];
        let mut i: usize = 0;
        while i < 8 {
            n[i] = self.data[self.pos + i];
            i = i + 1;
        }
        self.pos = self.pos + 8;
        Some(n)
    }

    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos + n > self.data.len() {
            return None;
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos = self.pos + n;
        Some(s)
    }

    pub fn opt(&mut self) -> Option<Option<usize>> {
        match self.i32() {
            Some(v) => {
                if v < 0 {
                    Some(None)
                } else {
                    Some(Some(v as usize))
                }
            }
            None => None,
        }
    }
}

// ---- decoded save data -------------------------------------------
// The payload is decoded into these plain structs first
// (bounds-checked); apply() then installs them, so a
// corrupt payload can never half-restore a level.
pub const SAVE_MAGIC: [u8; 8] = *b"DOOMSG01";
pub const SAVE_EOF: u8 = 0x1d;

pub struct SavedPsprite {
    pub state: StateNum,
    pub tics: i32,
    pub sx: i32,
    pub sy: i32,
}

pub struct SavedPlayer {
    pub index: usize,
    pub mo: Option<usize>,
    pub state: PlayerState,
    pub cmd_forward: i8,
    pub cmd_side: i8,
    pub cmd_angle: i16,
    pub cmd_chatchar: u8,
    pub cmd_buttons: u8,
    pub cmd_consistancy: u8,
    pub message: [u8; 128],
    pub message_len: usize,
    pub viewz: i32,
    pub viewheight: i32,
    pub deltaviewheight: i32,
    pub bob: i32,
    pub swingx: i32,
    pub swingy: i32,
    pub health: i32,
    pub armorpoints: i32,
    pub armortype: i32,
    pub powers: [i32; 6],
    pub cards: [bool; 6],
    pub backpack: bool,
    pub frags: [i32; 4],
    pub readyweapon: WeaponType,
    pub pendingweapon: WeaponType,
    pub weaponowned: [bool; 9],
    pub ammo: [i32; 4],
    pub maxammo: [i32; 4],
    pub attackdown: bool,
    pub usedown: bool,
    pub cheats: i32,
    pub refire: i32,
    pub killcount: i32,
    pub itemcount: i32,
    pub secretcount: i32,
    pub damagecount: i32,
    pub bonuscount: i32,
    pub attacker: Option<usize>,
    pub extralight: i32,
    pub fixedcolormap: i32,
    pub colormap: i32,
    pub psprites: [SavedPsprite; 2],
    pub didsecret: bool,
}

pub struct SavedSector {
    pub floorheight: i32,
    pub ceilingheight: i32,
    pub floorpic: [u8; 8],
    pub floorpic_num: i32,
    pub ceilingpic: [u8; 8],
    pub ceilingpic_num: i32,
    pub lightlevel: i32,
    pub special: i32,
    pub tag: i32,
}

pub struct SavedLine {
    pub flags: i32,
    pub special: i32,
    pub tag: i32,
}

pub struct SavedSide {
    pub textureoffset: i32,
    pub rowoffset: i32,
    pub toptexture: [u8; 8],
    pub toptexture_num: i32,
    pub bottomtexture: [u8; 8],
    pub bottomtexture_num: i32,
    pub midtexture: [u8; 8],
    pub midtexture_num: i32,
    pub sector: usize,
}

pub struct SavedMobj {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub momx: i32,
    pub momy: i32,
    pub momz: i32,
    pub angle: u32,
    pub sprite: SpriteNum,
    pub frame: i32,
    pub floorz: i32,
    pub ceilingz: i32,
    pub radius: i32,
    pub height: i32,
    pub validcount: i32,
    pub mobj_type: MobjType,
    pub tics: i32,
    pub state: StateNum,
    pub flags: i32,
    pub health: i32,
    pub movedir: i32,
    pub movecount: i32,
    pub target: Option<usize>,
    pub reactiontime: i32,
    pub threshold: i32,
    pub player: Option<usize>,
    pub lastlook: i32,
    pub spawnpoint: MapThing,
    pub tracer: Option<usize>,
    pub removed: bool,
}

pub enum SavedThinker {
    Dead,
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

pub struct SavedGame {
    pub description: [u8; 24],
    pub skill: Skill,
    pub episode: i32,
    pub map: i32,
    pub player_in_game: [bool; 4],
    pub leveltime: i32,
    pub totalkills: i32,
    pub totalitems: i32,
    pub totalsecret: i32,
    pub random_index: u8,
    pub random_p_index: u8,
    pub respawn_monsters: bool,
    pub fast_parm: bool,
    pub respawn_parm: bool,
    pub nomonsters: bool,
    pub console_player: usize,
    pub display_player: usize,
    pub players: Vec<SavedPlayer>,
    pub sectors: Vec<SavedSector>,
    pub lines: Vec<SavedLine>,
    pub sides: Vec<SavedSide>,
    pub mobjs: Vec<SavedMobj>,
    pub thinkers: Vec<SavedThinker>,
    pub itemrespawnque: [MapThing; 128],
    pub itemrespawntime: [i32; 128],
    pub iquehead: usize,
    pub iquetail: usize,
    pub flattranslation: Vec<i32>,
    pub texturetranslation: Vec<i32>,
}

fn player_state_from_u8(v: u8) -> Option<PlayerState> {
    match v {
        0 => Some(PlayerState::Live),
        1 => Some(PlayerState::Dead),
        2 => Some(PlayerState::Reborn),
        _ => None,
    }
}

fn door_type_from_u8(v: u8) -> Option<DoorType> {
    match v {
        0 => Some(DoorType::Normal),
        1 => Some(DoorType::Close30ThenOpen),
        2 => Some(DoorType::Close),
        3 => Some(DoorType::Open),
        4 => Some(DoorType::RaiseIn5Mins),
        5 => Some(DoorType::BlazeRaise),
        6 => Some(DoorType::BlazeOpen),
        7 => Some(DoorType::BlazeClose),
        _ => None,
    }
}

fn floor_type_from_u8(v: u8) -> Option<FloorType> {
    match v {
        0 => Some(FloorType::LowerFloor),
        1 => Some(FloorType::LowerFloorToLowest),
        2 => Some(FloorType::TurboLower),
        3 => Some(FloorType::RaiseFloor),
        4 => Some(FloorType::RaiseFloorToNearest),
        5 => Some(FloorType::RaiseToTexture),
        6 => Some(FloorType::LowerAndChange),
        7 => Some(FloorType::RaiseFloor24),
        8 => Some(FloorType::RaiseFloor24AndChange),
        9 => Some(FloorType::RaiseFloorCrush),
        10 => Some(FloorType::RaiseFloorTurbo),
        11 => Some(FloorType::DonutRaise),
        12 => Some(FloorType::RaiseFloor512),
        _ => None,
    }
}

fn ceiling_type_from_u8(v: u8) -> Option<CeilingType> {
    match v {
        0 => Some(CeilingType::LowerToFloor),
        1 => Some(CeilingType::RaiseToHighest),
        2 => Some(CeilingType::LowerAndCrush),
        3 => Some(CeilingType::CrushAndRaise),
        4 => Some(CeilingType::FastCrushAndRaise),
        5 => Some(CeilingType::SilentCrushAndRaise),
        _ => None,
    }
}

fn plat_status_from_u8(v: u8) -> Option<PlatStatus> {
    match v {
        0 => Some(PlatStatus::Up),
        1 => Some(PlatStatus::Down),
        2 => Some(PlatStatus::Waiting),
        3 => Some(PlatStatus::InStasis),
        _ => None,
    }
}

fn plat_type_from_u8(v: u8) -> Option<PlatType> {
    match v {
        0 => Some(PlatType::PerpetualRaise),
        1 => Some(PlatType::DownWaitUpStay),
        2 => Some(PlatType::RaiseAndChange),
        3 => Some(PlatType::RaiseToNearestAndChange),
        4 => Some(PlatType::BlazeDwus),
        _ => None,
    }
}

// ---- archive (encode) --------------------------------------------
// Encode the live sim state into one slot payload. The
// description is the 24-byte save name from the menu.
pub fn encode_save(doom: &Doom, description: &[u8; 24]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < 8 {
        out.push(SAVE_MAGIC[i]);
        i = i + 1;
    }
    put_u32(&mut out, SAVE_PAYLOAD_VERSION);
    let mut i: usize = 0;
    while i < 24 {
        out.push(description[i]);
        i = i + 1;
    }
    put_i32(&mut out, doom.game.skill.rank());
    put_i32(&mut out, doom.game.episode);
    put_i32(&mut out, doom.game.map);
    let mut i: usize = 0;
    while i < 4 {
        put_u8(&mut out, if doom.game.player_in_game[i] { 1 } else { 0 });
        i = i + 1;
    }
    put_i32(&mut out, doom.level.leveltime);
    put_i32(&mut out, doom.level.totalkills);
    put_i32(&mut out, doom.level.totalitems);
    put_i32(&mut out, doom.level.totalsecret);
    put_u8(&mut out, doom.random.index as u8);
    put_u8(&mut out, doom.random.p_index as u8);
    put_bool(&mut out, doom.game.respawn_monsters);
    put_bool(&mut out, doom.game.fast_parm);
    put_bool(&mut out, doom.game.respawn_parm);
    put_bool(&mut out, doom.game.nomonsters);
    put_u8(&mut out, doom.game.console_player as u8);
    put_u8(&mut out, doom.game.display_player as u8);
    // Players (only those in the game).
    let mut count: u32 = 0;
    let mut i: usize = 0;
    while i < 4 {
        if doom.game.player_in_game[i] {
            count = count + 1;
        }
        i = i + 1;
    }
    put_u32(&mut out, count);
    let mut i: usize = 0;
    while i < 4 {
        if !doom.game.player_in_game[i] {
            i = i + 1;
            continue;
        }
        let p = &doom.game.players[i];
        put_u8(&mut out, i as u8);
        put_opt(&mut out, p.mo);
        put_u8(&mut out, p.state as u8);
        put_u8(&mut out, p.cmd.forwardmove as u8);
        put_u8(&mut out, p.cmd.sidemove as u8);
        put_u16(&mut out, p.cmd.angleturn as u16);
        put_u8(&mut out, p.cmd.chatchar);
        put_u8(&mut out, p.cmd.buttons);
        put_u8(&mut out, p.cmd.consistancy);
        put_u8(&mut out, p.message_len as u8);
        let mut k: usize = 0;
        while k < 128 {
            out.push(p.message[k]);
            k = k + 1;
        }
        put_i32(&mut out, p.viewz);
        put_i32(&mut out, p.viewheight);
        put_i32(&mut out, p.deltaviewheight);
        put_i32(&mut out, p.bob);
        put_i32(&mut out, p.swingx);
        put_i32(&mut out, p.swingy);
        put_i32(&mut out, p.health);
        put_i32(&mut out, p.armorpoints);
        put_i32(&mut out, p.armortype);
        let mut k: usize = 0;
        while k < 6 {
            put_i32(&mut out, p.powers[k]);
            k = k + 1;
        }
        let mut k: usize = 0;
        while k < 6 {
            put_bool(&mut out, p.cards[k]);
            k = k + 1;
        }
        put_bool(&mut out, p.backpack);
        let mut k: usize = 0;
        while k < 4 {
            put_i32(&mut out, p.frags[k]);
            k = k + 1;
        }
        put_u32(&mut out, p.readyweapon.as_usize() as u32);
        put_u32(&mut out, p.pendingweapon.as_usize() as u32);
        let mut k: usize = 0;
        while k < 9 {
            put_bool(&mut out, p.weaponowned[k]);
            k = k + 1;
        }
        let mut k: usize = 0;
        while k < 4 {
            put_i32(&mut out, p.ammo[k]);
            k = k + 1;
        }
        let mut k: usize = 0;
        while k < 4 {
            put_i32(&mut out, p.maxammo[k]);
            k = k + 1;
        }
        put_bool(&mut out, p.attackdown);
        put_bool(&mut out, p.usedown);
        put_i32(&mut out, p.cheats);
        put_i32(&mut out, p.refire);
        put_i32(&mut out, p.killcount);
        put_i32(&mut out, p.itemcount);
        put_i32(&mut out, p.secretcount);
        put_i32(&mut out, p.damagecount);
        put_i32(&mut out, p.bonuscount);
        put_opt(&mut out, p.attacker);
        put_i32(&mut out, p.extralight);
        put_i32(&mut out, p.fixedcolormap);
        put_i32(&mut out, p.colormap);
        let mut k: usize = 0;
        while k < 2 {
            put_u32(&mut out, p.psprites[k].state.as_usize() as u32);
            put_i32(&mut out, p.psprites[k].tics);
            put_i32(&mut out, p.psprites[k].sx);
            put_i32(&mut out, p.psprites[k].sy);
            k = k + 1;
        }
        put_bool(&mut out, p.didsecret);
        i = i + 1;
    }
    // World: sectors, lines, sides.
    put_u32(&mut out, doom.level.sectors.len() as u32);
    let mut i: usize = 0;
    while i < doom.level.sectors.len() {
        let s = &doom.level.sectors[i];
        put_i32(&mut out, s.floorheight);
        put_i32(&mut out, s.ceilingheight);
        put_name8(&mut out, &s.floorpic);
        put_i32(&mut out, s.floorpic_num);
        put_name8(&mut out, &s.ceilingpic);
        put_i32(&mut out, s.ceilingpic_num);
        put_i32(&mut out, s.lightlevel);
        put_i32(&mut out, s.special);
        put_i32(&mut out, s.tag);
        i = i + 1;
    }
    put_u32(&mut out, doom.level.lines.len() as u32);
    let mut i: usize = 0;
    while i < doom.level.lines.len() {
        let l = &doom.level.lines[i];
        put_i32(&mut out, l.flags);
        put_i32(&mut out, l.special);
        put_i32(&mut out, l.tag);
        i = i + 1;
    }
    put_u32(&mut out, doom.level.sides.len() as u32);
    let mut i: usize = 0;
    while i < doom.level.sides.len() {
        let s = &doom.level.sides[i];
        put_i32(&mut out, s.textureoffset);
        put_i32(&mut out, s.rowoffset);
        put_name8(&mut out, &s.toptexture);
        put_i32(&mut out, s.toptexture_num);
        put_name8(&mut out, &s.bottomtexture);
        put_i32(&mut out, s.bottomtexture_num);
        put_name8(&mut out, &s.midtexture);
        put_i32(&mut out, s.midtexture_num);
        put_i32(&mut out, s.sector as i32);
        i = i + 1;
    }
    // Mobjs (the whole Vec, tombstones included, so
    // indices stay valid).
    put_u32(&mut out, doom.level.mobjs.len() as u32);
    let mut i: usize = 0;
    while i < doom.level.mobjs.len() {
        let m = &doom.level.mobjs[i];
        put_i32(&mut out, m.x);
        put_i32(&mut out, m.y);
        put_i32(&mut out, m.z);
        put_i32(&mut out, m.momx);
        put_i32(&mut out, m.momy);
        put_i32(&mut out, m.momz);
        put_u32(&mut out, m.angle);
        put_u32(&mut out, m.sprite.as_usize() as u32);
        put_i32(&mut out, m.frame);
        put_i32(&mut out, m.floorz);
        put_i32(&mut out, m.ceilingz);
        put_i32(&mut out, m.radius);
        put_i32(&mut out, m.height);
        put_i32(&mut out, m.validcount);
        put_u32(&mut out, m.mobj_type.as_usize() as u32);
        put_i32(&mut out, m.tics);
        put_u32(&mut out, m.state.as_usize() as u32);
        put_i32(&mut out, m.flags);
        put_i32(&mut out, m.health);
        put_i32(&mut out, m.movedir);
        put_i32(&mut out, m.movecount);
        put_opt(&mut out, m.target);
        put_i32(&mut out, m.reactiontime);
        put_i32(&mut out, m.threshold);
        put_opt(&mut out, m.player);
        put_i32(&mut out, m.lastlook);
        put_i32(&mut out, m.spawnpoint.x);
        put_i32(&mut out, m.spawnpoint.y);
        put_i32(&mut out, m.spawnpoint.angle);
        put_i32(&mut out, m.spawnpoint.doomednum);
        put_i32(&mut out, m.spawnpoint.options);
        put_opt(&mut out, m.tracer);
        put_bool(&mut out, m.removed);
        i = i + 1;
    }
    // Thinkers, in list order.
    put_u32(&mut out, doom.level.thinkers.len() as u32);
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        match &doom.level.thinkers[i] {
            Thinker::Dead => put_u8(&mut out, 0),
            Thinker::Mobj(idx) => {
                put_u8(&mut out, 1);
                put_u32(&mut out, *idx as u32);
            }
            Thinker::Player(p) => {
                put_u8(&mut out, 2);
                put_u32(&mut out, *p as u32);
            }
            Thinker::Door(d) => {
                put_u8(&mut out, 3);
                put_u8(&mut out, d.kind as u8);
                put_u32(&mut out, d.sector as u32);
                put_i32(&mut out, d.topheight);
                put_i32(&mut out, d.speed);
                put_i32(&mut out, d.direction);
                put_i32(&mut out, d.topwait);
                put_i32(&mut out, d.topcountdown);
            }
            Thinker::Floor(f) => {
                put_u8(&mut out, 4);
                put_u8(&mut out, f.kind as u8);
                put_bool(&mut out, f.crush);
                put_u32(&mut out, f.sector as u32);
                put_i32(&mut out, f.direction);
                put_i32(&mut out, f.newspecial);
                put_name8(&mut out, &f.texture);
                put_i32(&mut out, f.floordestheight);
                put_i32(&mut out, f.speed);
            }
            Thinker::Ceiling(c) => {
                put_u8(&mut out, 5);
                put_u8(&mut out, c.kind as u8);
                put_u32(&mut out, c.sector as u32);
                put_i32(&mut out, c.bottomheight);
                put_i32(&mut out, c.topheight);
                put_i32(&mut out, c.speed);
                put_bool(&mut out, c.crush);
                put_i32(&mut out, c.direction);
                put_i32(&mut out, c.tag);
                put_i32(&mut out, c.olddirection);
            }
            Thinker::Plat(p) => {
                put_u8(&mut out, 6);
                put_u32(&mut out, p.sector as u32);
                put_i32(&mut out, p.speed);
                put_i32(&mut out, p.low);
                put_i32(&mut out, p.high);
                put_i32(&mut out, p.wait);
                put_i32(&mut out, p.count);
                put_u8(&mut out, p.status as u8);
                put_u8(&mut out, p.oldstatus as u8);
                put_bool(&mut out, p.crush);
                put_i32(&mut out, p.tag);
                put_u8(&mut out, p.kind as u8);
            }
            Thinker::LightFlash(f) => {
                put_u8(&mut out, 7);
                put_u32(&mut out, f.sector as u32);
                put_i32(&mut out, f.count);
                put_i32(&mut out, f.maxlight);
                put_i32(&mut out, f.minlight);
                put_i32(&mut out, f.maxtime);
                put_i32(&mut out, f.mintime);
            }
            Thinker::Strobe(s) => {
                put_u8(&mut out, 8);
                put_u32(&mut out, s.sector as u32);
                put_i32(&mut out, s.count);
                put_i32(&mut out, s.minlight);
                put_i32(&mut out, s.maxlight);
                put_i32(&mut out, s.darktime);
                put_i32(&mut out, s.brighttime);
            }
            Thinker::Glow(g) => {
                put_u8(&mut out, 9);
                put_u32(&mut out, g.sector as u32);
                put_i32(&mut out, g.minlight);
                put_i32(&mut out, g.maxlight);
                put_i32(&mut out, g.direction);
            }
            Thinker::FireFlicker(f) => {
                put_u8(&mut out, 10);
                put_u32(&mut out, f.sector as u32);
                put_i32(&mut out, f.count);
                put_i32(&mut out, f.maxlight);
                put_i32(&mut out, f.minlight);
            }
        }
        i = i + 1;
    }
    // Extras: item-respawn queue, animation translations.
    let mut i: usize = 0;
    while i < 128 {
        put_i32(&mut out, doom.level.itemrespawnque[i].x);
        put_i32(&mut out, doom.level.itemrespawnque[i].y);
        put_i32(&mut out, doom.level.itemrespawnque[i].angle);
        put_i32(&mut out, doom.level.itemrespawnque[i].doomednum);
        put_i32(&mut out, doom.level.itemrespawnque[i].options);
        i = i + 1;
    }
    let mut i: usize = 0;
    while i < 128 {
        put_i32(&mut out, doom.level.itemrespawntime[i]);
        i = i + 1;
    }
    put_u32(&mut out, doom.level.iquehead as u32);
    put_u32(&mut out, doom.level.iquetail as u32);
    put_u32(&mut out, doom.rdata.flattranslation.len() as u32);
    let mut i: usize = 0;
    while i < doom.rdata.flattranslation.len() {
        put_i32(&mut out, doom.rdata.flattranslation[i]);
        i = i + 1;
    }
    put_u32(&mut out, doom.rdata.texturetranslation.len() as u32);
    let mut i: usize = 0;
    while i < doom.rdata.texturetranslation.len() {
        put_i32(&mut out, doom.rdata.texturetranslation[i]);
        i = i + 1;
    }
    put_u8(&mut out, SAVE_EOF);
    out
}

// ---- unarchive (decode) ------------------------------------------
// Decode a payload into SavedGame; None on any bad magic,
// version, EOF marker, truncation, out-of-range enum or
// index. Counts are capped so a corrupt payload cannot
// force a huge allocation.
pub fn decode_save(data: &[u8]) -> Option<SavedGame> {
    let mut r = Reader::new(data);
    let magic = r.bytes(8)?;
    let mut i: usize = 0;
    while i < 8 {
        if magic[i] != SAVE_MAGIC[i] {
            return None;
        }
        i = i + 1;
    }
    if r.u32()? != SAVE_PAYLOAD_VERSION {
        return None;
    }
    let mut description = [0u8; 24];
    let desc = r.bytes(24)?;
    let mut i: usize = 0;
    while i < 24 {
        description[i] = desc[i];
        i = i + 1;
    }
    let skill = Skill::from_raw(r.i32()?);
    let episode = r.i32()?;
    let map = r.i32()?;
    let mut player_in_game = [false; 4];
    let mut i: usize = 0;
    while i < 4 {
        player_in_game[i] = r.u8()? != 0;
        i = i + 1;
    }
    let leveltime = r.i32()?;
    let totalkills = r.i32()?;
    let totalitems = r.i32()?;
    let totalsecret = r.i32()?;
    let random_index = r.u8()?;
    let random_p_index = r.u8()?;
    let respawn_monsters = r.bool()?;
    let fast_parm = r.bool()?;
    let respawn_parm = r.bool()?;
    let nomonsters = r.bool()?;
    let console_player = r.u8()? as usize;
    let display_player = r.u8()? as usize;
    if console_player > 3 || display_player > 3 {
        return None;
    }
    let nplayers = r.u32()? as usize;
    if nplayers > 4 {
        return None;
    }
    let mut players: Vec<SavedPlayer> = Vec::new();
    let mut i: usize = 0;
    while i < nplayers {
        let index = r.u8()? as usize;
        if index > 3 {
            return None;
        }
        let mo = r.opt()?;
        let state = player_state_from_u8(r.u8()?)?;
        let cmd_forward = r.u8()? as i8;
        let cmd_side = r.u8()? as i8;
        let cmd_angle = r.u16()? as i16;
        let cmd_chatchar = r.u8()?;
        let cmd_buttons = r.u8()?;
        let cmd_consistancy = r.u8()?;
        let message_len = r.u8()? as usize;
        if message_len > 128 {
            return None;
        }
        let mut message = [0u8; 128];
        let mb = r.bytes(128)?;
        let mut k: usize = 0;
        while k < 128 {
            message[k] = mb[k];
            k = k + 1;
        }
        let viewz = r.i32()?;
        let viewheight = r.i32()?;
        let deltaviewheight = r.i32()?;
        let bob = r.i32()?;
        let swingx = r.i32()?;
        let swingy = r.i32()?;
        let health = r.i32()?;
        let armorpoints = r.i32()?;
        let armortype = r.i32()?;
        let mut powers = [0i32; 6];
        let mut k: usize = 0;
        while k < 6 {
            powers[k] = r.i32()?;
            k = k + 1;
        }
        let mut cards = [false; 6];
        let mut k: usize = 0;
        while k < 6 {
            cards[k] = r.bool()?;
            k = k + 1;
        }
        let backpack = r.bool()?;
        let mut frags = [0i32; 4];
        let mut k: usize = 0;
        while k < 4 {
            frags[k] = r.i32()?;
            k = k + 1;
        }
        let readyweapon = WeaponType::from_usize(r.u32()? as usize);
        let pendingweapon = WeaponType::from_usize(r.u32()? as usize);
        let mut weaponowned = [false; 9];
        let mut k: usize = 0;
        while k < 9 {
            weaponowned[k] = r.bool()?;
            k = k + 1;
        }
        let mut ammo = [0i32; 4];
        let mut k: usize = 0;
        while k < 4 {
            ammo[k] = r.i32()?;
            k = k + 1;
        }
        let mut maxammo = [0i32; 4];
        let mut k: usize = 0;
        while k < 4 {
            maxammo[k] = r.i32()?;
            k = k + 1;
        }
        let attackdown = r.bool()?;
        let usedown = r.bool()?;
        let cheats = r.i32()?;
        let refire = r.i32()?;
        let killcount = r.i32()?;
        let itemcount = r.i32()?;
        let secretcount = r.i32()?;
        let damagecount = r.i32()?;
        let bonuscount = r.i32()?;
        let attacker = r.opt()?;
        let extralight = r.i32()?;
        let fixedcolormap = r.i32()?;
        let colormap = r.i32()?;
        let mut psprites: [SavedPsprite; 2] = [
            SavedPsprite {
                state: StateNum::Null,
                tics: 0,
                sx: 0,
                sy: 0,
            },
            SavedPsprite {
                state: StateNum::Null,
                tics: 0,
                sx: 0,
                sy: 0,
            },
        ];
        let mut k: usize = 0;
        while k < 2 {
            psprites[k] = SavedPsprite {
                state: StateNum::from_usize(r.u32()? as usize),
                tics: r.i32()?,
                sx: r.i32()?,
                sy: r.i32()?,
            };
            k = k + 1;
        }
        let didsecret = r.bool()?;
        players.push(SavedPlayer {
            index: index,
            mo: mo,
            state: state,
            cmd_forward: cmd_forward,
            cmd_side: cmd_side,
            cmd_angle: cmd_angle,
            cmd_chatchar: cmd_chatchar,
            cmd_buttons: cmd_buttons,
            cmd_consistancy: cmd_consistancy,
            message: message,
            message_len: message_len,
            viewz: viewz,
            viewheight: viewheight,
            deltaviewheight: deltaviewheight,
            bob: bob,
            swingx: swingx,
            swingy: swingy,
            health: health,
            armorpoints: armorpoints,
            armortype: armortype,
            powers: powers,
            cards: cards,
            backpack: backpack,
            frags: frags,
            readyweapon: readyweapon,
            pendingweapon: pendingweapon,
            weaponowned: weaponowned,
            ammo: ammo,
            maxammo: maxammo,
            attackdown: attackdown,
            usedown: usedown,
            cheats: cheats,
            refire: refire,
            killcount: killcount,
            itemcount: itemcount,
            secretcount: secretcount,
            damagecount: damagecount,
            bonuscount: bonuscount,
            attacker: attacker,
            extralight: extralight,
            fixedcolormap: fixedcolormap,
            colormap: colormap,
            psprites: psprites,
            didsecret: didsecret,
        });
        i = i + 1;
    }
    let nsectors = r.u32()? as usize;
    if nsectors > 100000 {
        return None;
    }
    let mut sectors: Vec<SavedSector> = Vec::new();
    let mut i: usize = 0;
    while i < nsectors {
        sectors.push(SavedSector {
            floorheight: r.i32()?,
            ceilingheight: r.i32()?,
            floorpic: r.name8()?,
            floorpic_num: r.i32()?,
            ceilingpic: r.name8()?,
            ceilingpic_num: r.i32()?,
            lightlevel: r.i32()?,
            special: r.i32()?,
            tag: r.i32()?,
        });
        i = i + 1;
    }
    let nlines = r.u32()? as usize;
    if nlines > 100000 {
        return None;
    }
    let mut lines: Vec<SavedLine> = Vec::new();
    let mut i: usize = 0;
    while i < nlines {
        lines.push(SavedLine {
            flags: r.i32()?,
            special: r.i32()?,
            tag: r.i32()?,
        });
        i = i + 1;
    }
    let nsides = r.u32()? as usize;
    if nsides > 100000 {
        return None;
    }
    let mut sides: Vec<SavedSide> = Vec::new();
    let mut i: usize = 0;
    while i < nsides {
        sides.push(SavedSide {
            textureoffset: r.i32()?,
            rowoffset: r.i32()?,
            toptexture: r.name8()?,
            toptexture_num: r.i32()?,
            bottomtexture: r.name8()?,
            bottomtexture_num: r.i32()?,
            midtexture: r.name8()?,
            midtexture_num: r.i32()?,
            sector: r.i32()? as usize,
        });
        i = i + 1;
    }
    let nmobjs = r.u32()? as usize;
    if nmobjs > 1000000 {
        return None;
    }
    let mut mobjs: Vec<SavedMobj> = Vec::new();
    let mut i: usize = 0;
    while i < nmobjs {
        let mut spawnpoint = MapThing::new();
        let m = SavedMobj {
            x: r.i32()?,
            y: r.i32()?,
            z: r.i32()?,
            momx: r.i32()?,
            momy: r.i32()?,
            momz: r.i32()?,
            angle: r.u32()?,
            sprite: SpriteNum::from_usize(r.u32()? as usize),
            frame: r.i32()?,
            floorz: r.i32()?,
            ceilingz: r.i32()?,
            radius: r.i32()?,
            height: r.i32()?,
            validcount: r.i32()?,
            mobj_type: MobjType::from_usize(r.u32()? as usize),
            tics: r.i32()?,
            state: StateNum::from_usize(r.u32()? as usize),
            flags: r.i32()?,
            health: r.i32()?,
            movedir: r.i32()?,
            movecount: r.i32()?,
            target: r.opt()?,
            reactiontime: r.i32()?,
            threshold: r.i32()?,
            player: r.opt()?,
            lastlook: r.i32()?,
            spawnpoint: {
                spawnpoint.x = r.i32()?;
                spawnpoint.y = r.i32()?;
                spawnpoint.angle = r.i32()?;
                spawnpoint.doomednum = r.i32()?;
                spawnpoint.options = r.i32()?;
                spawnpoint
            },
            tracer: r.opt()?,
            removed: r.bool()?,
        };
        // Index fields must point inside the mobj list
        // (or be absent); anything else is corrupt.
        if let Some(t) = m.target {
            if t >= nmobjs {
                return None;
            }
        }
        if let Some(t) = m.tracer {
            if t >= nmobjs {
                return None;
            }
        }
        if let Some(p) = m.player {
            if p > 3 {
                return None;
            }
        }
        mobjs.push(m);
        i = i + 1;
    }
    let nth = r.u32()? as usize;
    if nth > 1000000 {
        return None;
    }
    let mut thinkers: Vec<SavedThinker> = Vec::new();
    let mut i: usize = 0;
    while i < nth {
        let tag = r.u8()?;
        match tag {
            0 => thinkers.push(SavedThinker::Dead),
            1 => {
                let idx = r.u32()? as usize;
                if idx >= nmobjs {
                    return None;
                }
                thinkers.push(SavedThinker::Mobj(idx));
            }
            2 => {
                let p = r.u32()? as usize;
                if p > 3 {
                    return None;
                }
                thinkers.push(SavedThinker::Player(p));
            }
            3 => {
                let mut d = Door::new();
                d.kind = door_type_from_u8(r.u8()?)?;
                d.sector = r.u32()? as usize;
                if d.sector >= nsectors {
                    return None;
                }
                d.topheight = r.i32()?;
                d.speed = r.i32()?;
                d.direction = r.i32()?;
                d.topwait = r.i32()?;
                d.topcountdown = r.i32()?;
                thinkers.push(SavedThinker::Door(d));
            }
            4 => {
                let mut f = Floor::new();
                f.kind = floor_type_from_u8(r.u8()?)?;
                f.crush = r.bool()?;
                f.sector = r.u32()? as usize;
                if f.sector >= nsectors {
                    return None;
                }
                f.direction = r.i32()?;
                f.newspecial = r.i32()?;
                f.texture = r.name8()?;
                f.floordestheight = r.i32()?;
                f.speed = r.i32()?;
                thinkers.push(SavedThinker::Floor(f));
            }
            5 => {
                let mut c = Ceiling::new();
                c.kind = ceiling_type_from_u8(r.u8()?)?;
                c.sector = r.u32()? as usize;
                if c.sector >= nsectors {
                    return None;
                }
                c.bottomheight = r.i32()?;
                c.topheight = r.i32()?;
                c.speed = r.i32()?;
                c.crush = r.bool()?;
                c.direction = r.i32()?;
                c.tag = r.i32()?;
                c.olddirection = r.i32()?;
                thinkers.push(SavedThinker::Ceiling(c));
            }
            6 => {
                let mut p = Plat::new();
                p.sector = r.u32()? as usize;
                if p.sector >= nsectors {
                    return None;
                }
                p.speed = r.i32()?;
                p.low = r.i32()?;
                p.high = r.i32()?;
                p.wait = r.i32()?;
                p.count = r.i32()?;
                p.status = plat_status_from_u8(r.u8()?)?;
                p.oldstatus = plat_status_from_u8(r.u8()?)?;
                p.crush = r.bool()?;
                p.tag = r.i32()?;
                p.kind = plat_type_from_u8(r.u8()?)?;
                thinkers.push(SavedThinker::Plat(p));
            }
            7 => {
                let mut f = LightFlash::new();
                f.sector = r.u32()? as usize;
                if f.sector >= nsectors {
                    return None;
                }
                f.count = r.i32()?;
                f.maxlight = r.i32()?;
                f.minlight = r.i32()?;
                f.maxtime = r.i32()?;
                f.mintime = r.i32()?;
                thinkers.push(SavedThinker::LightFlash(f));
            }
            8 => {
                let mut s = Strobe::new();
                s.sector = r.u32()? as usize;
                if s.sector >= nsectors {
                    return None;
                }
                s.count = r.i32()?;
                s.minlight = r.i32()?;
                s.maxlight = r.i32()?;
                s.darktime = r.i32()?;
                s.brighttime = r.i32()?;
                thinkers.push(SavedThinker::Strobe(s));
            }
            9 => {
                let mut g = Glow::new();
                g.sector = r.u32()? as usize;
                if g.sector >= nsectors {
                    return None;
                }
                g.minlight = r.i32()?;
                g.maxlight = r.i32()?;
                g.direction = r.i32()?;
                thinkers.push(SavedThinker::Glow(g));
            }
            10 => {
                let mut f = FireFlicker::new();
                f.sector = r.u32()? as usize;
                if f.sector >= nsectors {
                    return None;
                }
                f.count = r.i32()?;
                f.maxlight = r.i32()?;
                f.minlight = r.i32()?;
                thinkers.push(SavedThinker::FireFlicker(f));
            }
            _ => return None,
        }
        i = i + 1;
    }
    let mut itemrespawnque: [MapThing; 128] = [MapThing::new(); 128];
    let mut i: usize = 0;
    while i < 128 {
        itemrespawnque[i].x = r.i32()?;
        itemrespawnque[i].y = r.i32()?;
        itemrespawnque[i].angle = r.i32()?;
        itemrespawnque[i].doomednum = r.i32()?;
        itemrespawnque[i].options = r.i32()?;
        i = i + 1;
    }
    let mut itemrespawntime = [0i32; 128];
    let mut i: usize = 0;
    while i < 128 {
        itemrespawntime[i] = r.i32()?;
        i = i + 1;
    }
    let iquehead = r.u32()? as usize;
    let iquetail = r.u32()? as usize;
    if iquehead >= 128 || iquetail >= 128 {
        return None;
    }
    let nflat = r.u32()? as usize;
    if nflat > 100000 {
        return None;
    }
    let mut flattranslation: Vec<i32> = Vec::new();
    let mut i: usize = 0;
    while i < nflat {
        flattranslation.push(r.i32()?);
        i = i + 1;
    }
    let ntex = r.u32()? as usize;
    if ntex > 100000 {
        return None;
    }
    let mut texturetranslation: Vec<i32> = Vec::new();
    let mut i: usize = 0;
    while i < ntex {
        texturetranslation.push(r.i32()?);
        i = i + 1;
    }
    if r.u8()? != SAVE_EOF {
        return None;
    }
    Some(SavedGame {
        description: description,
        skill: skill,
        episode: episode,
        map: map,
        player_in_game: player_in_game,
        leveltime: leveltime,
        totalkills: totalkills,
        totalitems: totalitems,
        totalsecret: totalsecret,
        random_index: random_index,
        random_p_index: random_p_index,
        respawn_monsters: respawn_monsters,
        fast_parm: fast_parm,
        respawn_parm: respawn_parm,
        nomonsters: nomonsters,
        console_player: console_player,
        display_player: display_player,
        players: players,
        sectors: sectors,
        lines: lines,
        sides: sides,
        mobjs: mobjs,
        thinkers: thinkers,
        itemrespawnque: itemrespawnque,
        itemrespawntime: itemrespawntime,
        iquehead: iquehead,
        iquetail: iquetail,
        flattranslation: flattranslation,
        texturetranslation: texturetranslation,
    })
}

pub fn decode_save_header(data: &[u8]) -> Option<(Skill, i32, i32, i32)> {
    let s = decode_save(data)?;
    Some((s.skill, s.episode, s.map, s.leveltime))
}

// ---- install a decoded save --------------------------------------
// G_DoLoadGame order: the base level is loaded fresh
// (init_new), then players, world, thinkers and specials
// are installed over it. Returns false when the saved
// geometry does not match the freshly loaded level (the
// level stays freshly loaded and playable).
pub fn apply_saved(doom: &mut Doom, saved: SavedGame) -> bool {
    let skill = saved.skill;
    let episode = saved.episode;
    let map = saved.map;
    doom.game.respawn_parm = saved.respawn_parm;
    doom.init_new(skill, episode, map);
    if doom.level.sectors.len() != saved.sectors.len()
        || doom.level.lines.len() != saved.lines.len()
        || doom.level.sides.len() != saved.sides.len()
    {
        return false;
    }
    doom.game.player_in_game = saved.player_in_game;
    doom.game.console_player = saved.console_player;
    doom.game.display_player = saved.display_player;
    doom.game.fast_parm = saved.fast_parm;
    doom.game.nomonsters = saved.nomonsters;
    doom.game.respawn_monsters = saved.respawn_monsters;
    doom.game.usergame = true;
    doom.game.demo_playback = false;
    doom.game.automap_active = false;
    doom.game.view_active = true;
    doom.game.paused = false;
    doom.game.secretexit = false;
    doom.level.leveltime = saved.leveltime;
    doom.level.totalkills = saved.totalkills;
    doom.level.totalitems = saved.totalitems;
    doom.level.totalsecret = saved.totalsecret;
    // Players.
    let mut i: usize = 0;
    while i < saved.players.len() {
        let sp = &saved.players[i];
        let idx = sp.index;
        let mut p = GamePlayer::new();
        p.mo = sp.mo;
        p.state = sp.state;
        p.cmd.forwardmove = sp.cmd_forward;
        p.cmd.sidemove = sp.cmd_side;
        p.cmd.angleturn = sp.cmd_angle;
        p.cmd.chatchar = sp.cmd_chatchar;
        p.cmd.buttons = sp.cmd_buttons;
        p.cmd.consistancy = sp.cmd_consistancy;
        p.message = sp.message;
        p.message_len = sp.message_len;
        p.viewz = sp.viewz;
        p.viewheight = sp.viewheight;
        p.deltaviewheight = sp.deltaviewheight;
        p.bob = sp.bob;
        p.swingx = sp.swingx;
        p.swingy = sp.swingy;
        p.health = sp.health;
        p.armorpoints = sp.armorpoints;
        p.armortype = sp.armortype;
        p.powers = sp.powers;
        p.cards = sp.cards;
        p.backpack = sp.backpack;
        p.frags = sp.frags;
        p.readyweapon = sp.readyweapon;
        p.pendingweapon = sp.pendingweapon;
        p.weaponowned = sp.weaponowned;
        p.ammo = sp.ammo;
        p.maxammo = sp.maxammo;
        p.attackdown = sp.attackdown;
        p.usedown = sp.usedown;
        p.cheats = sp.cheats;
        p.refire = sp.refire;
        p.killcount = sp.killcount;
        p.itemcount = sp.itemcount;
        p.secretcount = sp.secretcount;
        p.damagecount = sp.damagecount;
        p.bonuscount = sp.bonuscount;
        p.attacker = sp.attacker;
        p.extralight = sp.extralight;
        p.fixedcolormap = sp.fixedcolormap;
        p.colormap = sp.colormap;
        let mut k: usize = 0;
        while k < 2 {
            p.psprites[k] = Psprite {
                state: sp.psprites[k].state,
                tics: sp.psprites[k].tics,
                sx: sp.psprites[k].sx,
                sy: sp.psprites[k].sy,
            };
            k = k + 1;
        }
        p.didsecret = sp.didsecret;
        doom.game.players[idx] = p;
        i = i + 1;
    }
    // World: sectors, lines, sides (dynamic fields only;
    // geometry is the fresh load's).
    let mut i: usize = 0;
    while i < saved.sectors.len() {
        let s = &saved.sectors[i];
        let sec = &mut doom.level.sectors[i];
        sec.floorheight = s.floorheight;
        sec.ceilingheight = s.ceilingheight;
        sec.floorpic = s.floorpic;
        sec.floorpic_num = s.floorpic_num;
        sec.ceilingpic = s.ceilingpic;
        sec.ceilingpic_num = s.ceilingpic_num;
        sec.lightlevel = s.lightlevel;
        sec.special = s.special;
        sec.tag = s.tag;
        sec.specialdata = None;
        sec.soundtarget = None;
        i = i + 1;
    }
    let mut i: usize = 0;
    while i < saved.lines.len() {
        doom.level.lines[i].flags = saved.lines[i].flags;
        doom.level.lines[i].special = saved.lines[i].special;
        doom.level.lines[i].tag = saved.lines[i].tag;
        i = i + 1;
    }
    let mut i: usize = 0;
    while i < saved.sides.len() {
        let s = &saved.sides[i];
        let side = &mut doom.level.sides[i];
        side.textureoffset = s.textureoffset;
        side.rowoffset = s.rowoffset;
        side.toptexture = s.toptexture;
        side.toptexture_num = s.toptexture_num;
        side.bottomtexture = s.bottomtexture;
        side.bottomtexture_num = s.bottomtexture_num;
        side.midtexture = s.midtexture;
        side.midtexture_num = s.midtexture_num;
        side.sector = s.sector;
        i = i + 1;
    }
    // Mobjs: replace the whole Vec (indices preserved),
    // then re-link sector thinglists and blockmap links
    // for the live ones, in index order (P_SetThingPosition
    // inserts at the head, so ascending order reproduces
    // the spawn-time list order).
    let mut mobjs: Vec<Mobj> = Vec::new();
    let mut i: usize = 0;
    while i < saved.mobjs.len() {
        let sm = &saved.mobjs[i];
        let mut m = Mobj::new();
        m.x = sm.x;
        m.y = sm.y;
        m.z = sm.z;
        m.momx = sm.momx;
        m.momy = sm.momy;
        m.momz = sm.momz;
        m.angle = sm.angle;
        m.sprite = sm.sprite;
        m.frame = sm.frame;
        m.floorz = sm.floorz;
        m.ceilingz = sm.ceilingz;
        m.radius = sm.radius;
        m.height = sm.height;
        m.validcount = sm.validcount;
        m.mobj_type = sm.mobj_type;
        m.tics = sm.tics;
        m.state = sm.state;
        m.flags = sm.flags;
        m.health = sm.health;
        m.movedir = sm.movedir;
        m.movecount = sm.movecount;
        m.target = sm.target;
        m.reactiontime = sm.reactiontime;
        m.threshold = sm.threshold;
        m.player = sm.player;
        m.lastlook = sm.lastlook;
        m.spawnpoint = sm.spawnpoint;
        m.tracer = sm.tracer;
        m.removed = sm.removed;
        m.thinker = usize::MAX;
        mobjs.push(m);
        i = i + 1;
    }
    doom.level.mobjs = mobjs;
    let mut i: usize = 0;
    while i < doom.level.mobjs.len() {
        if !doom.level.mobjs[i].removed {
            crate::p_maputl::set_thing_position(doom, i);
            let sub = doom.level.mobjs[i].subsector;
            if sub < doom.level.subsectors.len() {
                let sec = doom.level.subsectors[sub].sector;
                if sec < doom.level.sectors.len() {
                    doom.level.mobjs[i].floorz = doom.level.sectors[sec].floorheight;
                    doom.level.mobjs[i].ceilingz = doom.level.sectors[sec].ceilingheight;
                }
            }
            // The player's mobj link (vanilla restores it
            // from the mobj's player field on unarchive).
            if let Some(p) = doom.level.mobjs[i].player {
                if p < 4 {
                    doom.game.players[p].mo = Some(i);
                }
            }
        } else {
            let (x, y) = (doom.level.mobjs[i].x, doom.level.mobjs[i].y);
            doom.level.mobjs[i].subsector = crate::p_mapdata::point_in_subsector(&doom.level, x, y);
        }
        i = i + 1;
    }
    // Thinkers, in list order; re-link mobj thinkers and
    // sector specialdata.
    let mut thinkers: Vec<Thinker> = Vec::new();
    let mut i: usize = 0;
    while i < saved.thinkers.len() {
        match &saved.thinkers[i] {
            SavedThinker::Dead => thinkers.push(Thinker::Dead),
            SavedThinker::Mobj(idx) => {
                if *idx < doom.level.mobjs.len() && !doom.level.mobjs[*idx].removed {
                    doom.level.mobjs[*idx].thinker = thinkers.len();
                    thinkers.push(Thinker::Mobj(*idx));
                } else {
                    thinkers.push(Thinker::Dead);
                }
            }
            SavedThinker::Player(p) => thinkers.push(Thinker::Player(*p)),
            SavedThinker::Door(d) => {
                doom.level.sectors[d.sector].specialdata = Some(thinkers.len());
                thinkers.push(Thinker::Door(*d));
            }
            SavedThinker::Floor(f) => {
                doom.level.sectors[f.sector].specialdata = Some(thinkers.len());
                thinkers.push(Thinker::Floor(*f));
            }
            SavedThinker::Ceiling(c) => {
                doom.level.sectors[c.sector].specialdata = Some(thinkers.len());
                thinkers.push(Thinker::Ceiling(*c));
            }
            SavedThinker::Plat(p) => {
                doom.level.sectors[p.sector].specialdata = Some(thinkers.len());
                thinkers.push(Thinker::Plat(*p));
            }
            SavedThinker::LightFlash(f) => thinkers.push(Thinker::LightFlash(*f)),
            SavedThinker::Strobe(s) => thinkers.push(Thinker::Strobe(*s)),
            SavedThinker::Glow(g) => thinkers.push(Thinker::Glow(*g)),
            SavedThinker::FireFlicker(f) => thinkers.push(Thinker::FireFlicker(*f)),
        }
        i = i + 1;
    }
    doom.level.thinkers = thinkers;
    // Extras.
    doom.random.index = (saved.random_index as usize) & 255;
    doom.random.p_index = (saved.random_p_index as usize) & 255;
    doom.level.itemrespawnque = saved.itemrespawnque;
    doom.level.itemrespawntime = saved.itemrespawntime;
    doom.level.iquehead = saved.iquehead;
    doom.level.iquetail = saved.iquetail;
    if saved.flattranslation.len() == doom.rdata.flattranslation.len() {
        doom.rdata.flattranslation = saved.flattranslation;
    }
    if saved.texturetranslation.len() == doom.rdata.texturetranslation.len() {
        doom.rdata.texturetranslation = saved.texturetranslation;
    }
    doom.game.action = crate::g_game::GameAction::Nothing;
    true
}

// ---- host blob plumbing (Doom methods) ---------------------------
// Read the whole tick-save blob from the host (chunks of
// 8 KiB; the dev shim returns None immediately, so this
// is an empty blob there).
pub fn read_host_blob() -> Vec<u8> {
    let mut blob: Vec<u8> = Vec::new();
    let mut offset: u32 = 0;
    while (blob.len() as u32) < BLOB_LIMIT as u32 {
        let mut chunk = [0u8; 8192];
        match crate::gamepkg::save_read(offset, &mut chunk) {
            Some(n) => {
                if n == 0 {
                    break;
                }
                let n = n as usize;
                let mut i: usize = 0;
                while i < n {
                    blob.push(chunk[i]);
                    i = i + 1;
                }
                offset = offset + n as u32;
                if n < chunk.len() {
                    break;
                }
            }
            None => break,
        }
    }
    blob
}

impl Doom {
    // Refresh the cached blob from the host and apply the
    // stored config (called once at startup; a missing or
    // corrupt blob leaves the defaults in place).
    pub fn load_persisted_config(&mut self) {
        let blob = read_host_blob();
        self.save_blob = Some(blob.clone());
        if let Some(index) = parse_blob(&blob) {
            if let Some(cfg) = index.config {
                self.config = cfg;
                self.apply_config_to_menu();
            }
            // Slot names for the menu.
            let mut s: usize = 0;
            while s < MAX_SLOTS {
                if index.slots[s].is_some() {
                    let mut k: usize = 0;
                    while k < 24 {
                        self.menu.savegame_strings[s][k] = index.names[s][k];
                        k = k + 1;
                    }
                    self.menu.savegame_lens[s] = index.name_lens[s];
                    self.menu.load_status[s] = 1;
                }
                s = s + 1;
            }
        }
    }

    // The payload bytes for one slot, if present and the
    // checksum matches. Reads the host blob when the cache
    // is empty.
    pub fn slot_payload(&mut self, slot: usize) -> Option<Vec<u8>> {
        if slot >= MAX_SLOTS {
            return None;
        }
        if self.save_blob.is_none() {
            let blob = read_host_blob();
            self.save_blob = Some(blob);
        }
        let blob = match &self.save_blob {
            Some(b) => b.clone(),
            None => return None,
        };
        let index = parse_blob(&blob)?;
        let (off, len) = index.slots[slot]?;
        Some(blob[off..off + len].to_vec())
    }

    // G_DoSaveGame: encode the live state into the slot
    // and persist the whole blob (atomic replace on the
    // host). The name comes from the menu's save string.
    pub fn save_game(&mut self, slot: usize) -> bool {
        if slot >= MAX_SLOTS || self.game.state != crate::g_game::GameState::Level {
            return false;
        }
        let mut name = [0u8; 24];
        let len = self.menu.savegame_lens[slot];
        let mut i: usize = 0;
        while i < 24 && i < len {
            name[i] = self.menu.savegame_strings[slot][i];
            i = i + 1;
        }
        let payload = encode_save(self, &name);
        let blob = match &self.save_blob {
            Some(b) => b.clone(),
            None => read_host_blob(),
        };
        let mut slots: [Option<SlotData>; MAX_SLOTS] = [
            None, None, None, None, None, None,
        ];
        if let Some(index) = parse_blob(&blob) {
            let mut s: usize = 0;
            while s < MAX_SLOTS {
                if let Some((off, len)) = index.slots[s] {
                    slots[s] = Some(SlotData {
                        name: index.names[s],
                        name_len: index.name_lens[s],
                        payload: blob[off..off + len].to_vec(),
                    });
                }
                s = s + 1;
            }
        }
        slots[slot] = Some(SlotData {
            name: name,
            name_len: len,
            payload: payload,
        });
        let mut cfg = self.config;
        self.collect_menu_to_config(&mut cfg);
        let new_blob = match build_blob(&slots, &cfg) {
            Some(b) => b,
            None => return false,
        };
        if !crate::gamepkg::save_write(&new_blob) {
            // The dev shim has no host save (save_write
            // returns false); keep the blob in the cache
            // anyway so save/load round-trips work in the
            // dev harness and in tests.
            self.save_blob = Some(new_blob);
            self.menu.load_status[slot] = 1;
            return true;
        }
        self.save_blob = Some(new_blob);
        self.menu.load_status[slot] = 1;
        true
    }

    // G_DoLoadGame: decode the slot and install it. False
    // when the slot is empty or the payload is bad.
    pub fn load_game(&mut self, slot: usize) -> bool {
        let payload = match self.slot_payload(slot) {
            Some(p) => p,
            None => return false,
        };
        let saved = match decode_save(&payload) {
            Some(s) => s,
            None => return false,
        };
        apply_saved(self, saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d_iwad::Skill;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn e1m1_played() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        // Play a bit: move, open the courtyard door, fire.
        let script = "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,RIGHT:29,UP:30,USE:2,UP:50,FIRE:60,UP:30,FIRE:60,FIRE:90";
        let mut si: usize = 0;
        while si < script.len() {
            let mut comma: usize = si;
            while comma < script.len() && script.as_bytes()[comma] != b',' {
                comma = comma + 1;
            }
            let seg = &script[si..comma];
            let mut colon: usize = 0;
            while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                colon = colon + 1;
            }
            let keys = &seg[..colon];
            let mut count: u32 = 0;
            let mut ci: usize = colon + 1;
            while ci < seg.len() {
                count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                ci = ci + 1;
            }
            let mut ki: usize = 0;
            while ki < keys.len() {
                let mut plus: usize = ki;
                while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                    plus = plus + 1;
                }
                let k = match &keys[ki..plus] {
                    "UP" => Some(crate::input::KEY_UPARROW),
                    "DOWN" => Some(crate::input::KEY_DOWNARROW),
                    "LEFT" => Some(crate::input::KEY_LEFTARROW),
                    "RIGHT" => Some(crate::input::KEY_RIGHTARROW),
                    "FIRE" => Some(crate::input::KEY_FIRE),
                    "USE" => Some(crate::input::KEY_USE),
                    _ => None,
                };
                if let Some(k) = k {
                    doom.keys.set(k, true);
                }
                ki = plus + 1;
            }
            let mut t: u32 = 0;
            while t < count {
                doom.tick();
                t = t + 1;
            }
            let mut ki: usize = 0;
            while ki < keys.len() {
                let mut plus: usize = ki;
                while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                    plus = plus + 1;
                }
                let k = match &keys[ki..plus] {
                    "UP" => Some(crate::input::KEY_UPARROW),
                    "DOWN" => Some(crate::input::KEY_DOWNARROW),
                    "LEFT" => Some(crate::input::KEY_LEFTARROW),
                    "RIGHT" => Some(crate::input::KEY_RIGHTARROW),
                    "FIRE" => Some(crate::input::KEY_FIRE),
                    "USE" => Some(crate::input::KEY_USE),
                    _ => None,
                };
                if let Some(k) = k {
                    doom.keys.set(k, false);
                }
                ki = plus + 1;
            }
            doom.tick();
            si = comma + 1;
        }
        let mut t: u32 = 0;
        while t < 5 {
            doom.tick();
            t = t + 1;
        }
        Some(doom)
    }

    #[test]
    fn save_load_round_trip_restores_sim_hash() {
        let mut doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let before = doom.sim_hash();
        let leveltime = doom.level.leveltime;
        let thinkers = doom.level.thinkers.len();
        let mobjs = doom.level.mobjs.len();
        let rnd = doom.random.index;
        let prnd = doom.random.p_index;
        let flat0 = doom.rdata.flattranslation[0];
        let name: [u8; 24] = *b"E1M1 TEST SAVE\0\0\0\0\0\0\0\0\0\0";
        let payload = encode_save(&doom, &name);
        // Measure the payload (reported in the Phase 5B
        // notes): it must fit six times over in 1 MiB.
        println!(
            "save payload E1M1 played: {} bytes (6 slots = {}, limit {})",
            payload.len(),
            payload.len() * 6,
            BLOB_LIMIT
        );
        assert!(payload.len() * 6 + BLOB_HEADER_LEN + CONFIG_RECORD_LEN < BLOB_LIMIT);
        let saved = decode_save(&payload).expect("payload decodes");
        assert_eq!(saved.leveltime, leveltime);
        assert_eq!(saved.skill, Skill::Medium);
        assert_eq!((saved.episode, saved.map), (1, 1));
        assert!(apply_saved(&mut doom, saved));
        assert_eq!(doom.sim_hash(), before);
        assert_eq!(doom.level.leveltime, leveltime);
        assert_eq!(doom.level.thinkers.len(), thinkers);
        assert_eq!(doom.level.mobjs.len(), mobjs);
        assert_eq!(doom.random.index, rnd);
        assert_eq!(doom.random.p_index, prnd);
        assert_eq!(doom.rdata.flattranslation[0], flat0);
        // And the restored state keeps playing identically:
        // 35 idle tics after the load match 35 idle tics
        // after the save point in a fresh copy.
        let mut doom2 = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let payload2 = encode_save(&doom2, &name);
        let saved2 = decode_save(&payload2).expect("payload2 decodes");
        assert!(apply_saved(&mut doom2, saved2));
        let mut i: u32 = 0;
        while i < 35 {
            doom.tick();
            doom2.tick();
            i = i + 1;
        }
        assert_eq!(doom.sim_hash(), doom2.sim_hash());
    }

    #[test]
    fn blob_layout_round_trip_and_limits() {
        let doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let name: [u8; 24] = *b"SLOT0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let payload = encode_save(&doom, &name);
        let mut slots: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        slots[0] = Some(SlotData {
            name: name,
            name_len: 5,
            payload: payload.clone(),
        });
        slots[5] = Some(SlotData {
            name: name,
            name_len: 5,
            payload: payload.clone(),
        });
        let cfg = Config::defaults();
        let blob = build_blob(&slots, &cfg).expect("blob fits");
        assert!(blob.len() < BLOB_LIMIT);
        let index = parse_blob(&blob).expect("blob parses");
        assert!(index.config.is_some());
        assert_eq!(index.slots[0], Some((BLOB_HEADER_LEN + CONFIG_RECORD_LEN, payload.len())));
        assert!(index.slots[1].is_none());
        assert!(index.slots[5].is_some());
        assert_eq!(index.name_lens[0], 5);
        // Corrupt one payload byte: the checksum must
        // reject the slot.
        let mut bad = blob.clone();
        let off = BLOB_HEADER_LEN + CONFIG_RECORD_LEN;
        bad[off] = bad[off].wrapping_add(1);
        let index = parse_blob(&bad).expect("blob still parses");
        assert!(index.slots[0].is_none());
        assert!(index.slots[5].is_some());
        // Six full slots fit.
        let mut all: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        let mut s: usize = 0;
        while s < MAX_SLOTS {
            all[s] = Some(SlotData {
                name: name,
                name_len: 5,
                payload: payload.clone(),
            });
            s = s + 1;
        }
        let blob = build_blob(&all, &cfg).expect("six slots fit in 1 MiB");
        println!(
            "blob with 6 E1M1 saves + config: {} bytes of {}",
            blob.len(),
            BLOB_LIMIT
        );
        assert!(blob.len() < BLOB_LIMIT);
        // A payload that alone exceeds the limit is refused.
        let mut huge: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        huge[0] = Some(SlotData {
            name: name,
            name_len: 5,
            payload: vec![0u8; BLOB_LIMIT],
        });
        assert!(build_blob(&huge, &cfg).is_none());
    }

    #[test]
    fn decode_rejects_corrupt_payloads() {
        let doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let name: [u8; 24] = *b"X\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let payload = encode_save(&doom, &name);
        assert!(decode_save(&payload).is_some());
        // Bad magic.
        let mut bad = payload.clone();
        bad[0] = b'Z';
        assert!(decode_save(&bad).is_none());
        // Truncated.
        assert!(decode_save(&payload[..payload.len() / 2]).is_none());
        // Bad EOF.
        let mut bad = payload.clone();
        let n = bad.len();
        bad[n - 1] = 0;
        assert!(decode_save(&bad).is_none());
        // Empty.
        assert!(decode_save(&[]).is_none());
    }

    #[test]
    fn save_game_and_load_game_via_blob_cache() {
        let mut doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        // Name the slot as the menu would.
        let nm = b"TESTSAVE";
        let mut i: usize = 0;
        while i < nm.len() {
            doom.menu.savegame_strings[0][i] = nm[i];
            i = i + 1;
        }
        doom.menu.savegame_lens[0] = nm.len();
        let before = doom.sim_hash();
        assert!(doom.save_game(0));
        // Play on: 70 more tics of firing.
        doom.keys.set(crate::input::KEY_FIRE, true);
        let mut t: u32 = 0;
        while t < 70 {
            doom.tick();
            t = t + 1;
        }
        doom.keys.set(crate::input::KEY_FIRE, false);
        assert_ne!(doom.sim_hash(), before);
        assert!(doom.load_game(0));
        assert_eq!(doom.sim_hash(), before);
        assert!(!doom.load_game(1));
        assert!(!doom.load_game(6));
    }
}

// ---- config persistence ------------------------------------------
// Rebuild the blob with the current slots and the current
// config, and persist it. Used when a setting changes in
// the menu (the slots are untouched).
impl Doom {
    pub fn persist_config(&mut self) -> bool {
        let blob = match &self.save_blob {
            Some(b) => b.clone(),
            None => read_host_blob(),
        };
        let mut slots: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        if let Some(index) = parse_blob(&blob) {
            let mut s: usize = 0;
            while s < MAX_SLOTS {
                if let Some((off, len)) = index.slots[s] {
                    slots[s] = Some(SlotData {
                        name: index.names[s],
                        name_len: index.name_lens[s],
                        payload: blob[off..off + len].to_vec(),
                    });
                }
                s = s + 1;
            }
        }
        let mut cfg = self.config;
        self.collect_menu_to_config(&mut cfg);
        let new_blob = match build_blob(&slots, &cfg) {
            Some(b) => b,
            None => return false,
        };
        // The dev shim has no host save; the cache still
        // holds the blob so the change is visible in the
        // dev harness and in tests.
        let _ = crate::gamepkg::save_write(&new_blob);
        self.save_blob = Some(new_blob);
        true
    }
}
