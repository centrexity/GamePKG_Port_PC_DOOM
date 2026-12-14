// Heads-up display: font, text drawing, player messages
// (hu_stuff.c, hu_lib.c text lines).
//
// The HUD font is the STCFN lumps: STCFN033..STCFN095, one
// patch per printable character from '!' (33) to '_' (95),
// 63 glyphs. The font patches are looked up from the WAD by
// name each time they are drawn (the guest holds no borrowed
// slices into the WAD), which is the same lump the C code
// caches in hu_font[].
//
// Phase 2 scope: the message line (players[consoleplayer]
// .message shown for HU_MSGTIMEOUT tics) and the level-title
// line (empty until a level starts in phase 3). Chat input,
// the automap title and the intermission title are phase 3/5.
// HU_Erase is a no-op here: the guest redraws the whole
// framebuffer every tick, so there is no previous frame's HUD
// text to erase from a persistent buffer.

use crate::doom::Doom;
use crate::v_video;
use crate::video::{SCREEN_W, Video};
use crate::wad::Wad;

// The first / last font characters (hu_stuff.h).
pub const HU_FONTSTART: u8 = b'!';
pub const HU_FONTEND: u8 = b'_';
pub const HU_FONTSIZE: usize = (HU_FONTEND - HU_FONTSTART + 1) as usize;

// Message line geometry (hu_stuff.h).
pub const HU_MSGX: i32 = 0;
pub const HU_MSGY: i32 = 0;
pub const HU_MSGWIDTH: usize = 64;
pub const HU_MSGTIMEOUT: i32 = 4 * 35;

// The font glyph for a character: the lump is named
// STCFN%03d where %03d is the character code (33..95).
// Built by hand (no format! macro in the guest).
pub fn font_lump_name(ch: u8) -> [u8; 8] {
    let mut name: [u8; 8] = [0u8; 8];
    name[0] = b'S';
    name[1] = b'T';
    name[2] = b'C';
    name[3] = b'F';
    name[4] = b'N';
    name[5] = b'0' + (ch / 100);
    name[6] = b'0' + ((ch / 10) % 10);
    name[7] = b'0' + (ch % 10);
    name
}

// The font patch for a character, or None when the lump is
// missing (a WAD without that glyph). ch must already be an
// uppercase printable in HU_FONTSTART..=HU_FONTEND.
pub fn font_patch<'a>(wad: &'a Wad, ch: u8) -> Option<&'a [u8]> {
    let name = font_lump_name(ch);
    match wad.find(&name) {
        Some(idx) => Some(wad.data(idx)),
        None => None,
    }
}

// Uppercase a byte the way C toupper does for ASCII letters.
pub fn to_upper(c: u8) -> u8 {
    if c >= b'a' && c <= b'z' {
        c - 32
    } else {
        c
    }
}

// M_WriteText: draw a string with the HUD font, starting at
// (x, y). Characters outside the font advance 4 pixels;
// '\n' starts a new line 12 pixels down; drawing stops at
// the right screen edge. text is raw bytes (the menu and HUD
// strings are ASCII).
pub fn draw_text(video: &mut Video, wad: &Wad, x: i32, y: i32, text: &[u8]) {
    let mut cx = x;
    let mut cy = y;
    let mut i: usize = 0;
    while i < text.len() {
        let c = text[i];
        i = i + 1;
        if c == 0 {
            break;
        }
        if c == b'\n' {
            cx = x;
            cy = cy + 12;
            continue;
        }
        let g = to_upper(c);
        if g < HU_FONTSTART || g > HU_FONTEND {
            cx = cx + 4;
            continue;
        }
        let patch = match font_patch(wad, g) {
            Some(p) => p,
            None => {
                cx = cx + 4;
                continue;
            }
        };
        let w = match v_video::patch_width(patch) {
            Some(w) => w as i32,
            None => {
                cx = cx + 4;
                continue;
            }
        };
        if cx + w > SCREEN_W as i32 {
            break;
        }
        v_video::draw_patch(video, cx, cy, patch);
        cx = cx + w;
    }
}

// M_StringWidth: the pixel width of a string in the HUD font.
// Unknown characters count 4 pixels.
pub fn text_width(wad: &Wad, text: &[u8]) -> i32 {
    let mut w: i32 = 0;
    let mut i: usize = 0;
    while i < text.len() {
        let c = text[i];
        i = i + 1;
        if c == 0 {
            break;
        }
        let g = to_upper(c);
        if g < HU_FONTSTART || g > HU_FONTEND {
            w = w + 4;
            continue;
        }
        match font_patch(wad, g) {
            Some(p) => match v_video::patch_width(p) {
                Some(pw) => w = w + pw as i32,
                None => w = w + 4,
            },
            None => w = w + 4,
        }
    }
    w
}

// M_StringHeight: the height of the first font glyph, plus
// one glyph height per newline in the string.
pub fn text_height(wad: &Wad, text: &[u8]) -> i32 {
    let h: i32 = match font_patch(wad, HU_FONTSTART) {
        Some(p) => match v_video::patch_height(p) {
            Some(ph) => ph as i32,
            None => 0,
        },
        None => 0,
    };
    let mut height = h;
    let mut i: usize = 0;
    while i < text.len() {
        if text[i] == b'\n' {
            height = height + h;
        }
        i = i + 1;
    }
    height
}

// HUD state (hu_stuff.c statics). The message is the one-line
// w_message text line; the title is the w_title line shown
// under the view when a level starts (empty in phase 2).
pub struct Hu {
    pub message_on: bool,
    pub message_dontfuckwithme: bool,
    pub message_nottobefuckedwith: bool,
    pub message_counter: i32,
    pub message: [u8; HU_MSGWIDTH],
    pub message_len: usize,
    pub chat_on: bool,
    pub title: [u8; HU_MSGWIDTH],
    pub title_len: usize,
    pub font_ok: bool,
}

impl Hu {
    pub fn new() -> Hu {
        Hu {
            message_on: false,
            message_dontfuckwithme: false,
            message_nottobefuckedwith: false,
            message_counter: 0,
            message: [0u8; HU_MSGWIDTH],
            message_len: 0,
            chat_on: false,
            title: [0u8; HU_MSGWIDTH],
            title_len: 0,
            font_ok: false,
        }
    }
}

impl Doom {
    // HU_Init: the font is the STCFN lumps; verify all 63
    // glyphs are present (the C code caches them in hu_font[]).
    pub fn hu_init(&mut self) {
        let mut ok = true;
        let mut c: u8 = HU_FONTSTART;
        while c <= HU_FONTEND {
            if font_patch(&self.wad, c).is_none() {
                ok = false;
            }
            c = c + 1;
        }
        self.hu.font_ok = ok;
    }

    // HU_Start: called when a level starts (G_DoLoadLevel).
    // Resets the message state; the title line is set from the
    // level name in phase 3 (empty until then).
    pub fn hu_start(&mut self) {
        self.hu.message_on = false;
        self.hu.message_dontfuckwithme = false;
        self.hu.message_nottobefuckedwith = false;
        self.hu.chat_on = false;
        self.hu.message_len = 0;
        self.hu.title_len = 0;
    }

    // HU_Ticker: count the message down, then show a new player
    // message if one is waiting. A message shown with
    // message_dontfuckwithme ("must show", e.g. Messages OFF)
    // cannot be replaced by a normal message until it times out.
    pub fn hu_ticker(&mut self) {
        if self.hu.message_counter != 0 {
            self.hu.message_counter = self.hu.message_counter - 1;
            if self.hu.message_counter == 0 {
                self.hu.message_on = false;
                self.hu.message_nottobefuckedwith = false;
            }
        }
        if self.menu.show_messages || self.hu.message_dontfuckwithme {
            let plr = self.game.console_player;
            let has_message = self.game.players[plr].message_len > 0;
            if has_message
                && (!self.hu.message_nottobefuckedwith || self.hu.message_dontfuckwithme)
            {
                let mut i: usize = 0;
                while i < self.game.players[plr].message_len && i < HU_MSGWIDTH {
                    self.hu.message[i] = self.game.players[plr].message[i];
                    i = i + 1;
                }
                self.hu.message_len = i;
                self.game.players[plr].message_len = 0;
                self.hu.message_on = true;
                self.hu.message_counter = HU_MSGTIMEOUT;
                self.hu.message_nottobefuckedwith = self.hu.message_dontfuckwithme;
                self.hu.message_dontfuckwithme = false;
            }
        }
    }

    // HU_Drawer: the message line at the top of the screen,
    // and the level title under the view when one is set.
    pub fn hu_drawer(&mut self) {
        if self.hu.message_on && self.hu.message_len > 0 {
            let text: [u8; HU_MSGWIDTH] = self.hu.message;
            let len = self.hu.message_len;
            let wad = &self.wad;
            draw_text(&mut self.video, wad, HU_MSGX, HU_MSGY, &text[..len]);
        }
        if self.hu.title_len > 0 {
            let text: [u8; HU_MSGWIDTH] = self.hu.title;
            let len = self.hu.title_len;
            let h: i32 = match font_patch(&self.wad, HU_FONTSTART) {
                Some(p) => match v_video::patch_height(p) {
                    Some(ph) => ph as i32,
                    None => 0,
                },
                None => 0,
            };
            let wad = &self.wad;
            draw_text(&mut self.video, wad, 0, 167 - h, &text[..len]);
        }
    }

    // HU_Responder: chat input is phase 5; nothing eats an
    // event here yet.
    pub fn hu_responder(&mut self, _key: u8) -> bool {
        false
    }

    // HU_dequeueChatChar: no chat characters are ever queued
    // in phase 2 (chat is phase 5).
    pub fn hu_dequeue_chat_char(&mut self) -> u8 {
        0
    }

    // HU_Erase: no-op in the guest. The C code erases the
    // previous frame's HUD text from a persistent buffer; the
    // guest redraws the whole framebuffer every tick.
    pub fn hu_erase(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_wad() -> Option<Wad> {
        let bytes = read_test_wad()?;
        Some(test_wad_from_bytes(bytes))
    }

    #[test]
    fn font_lump_names_are_stcfn_ddd() {
        assert_eq!(font_lump_name(b'!'), [b'S', b'T', b'C', b'F', b'N', b'0', b'3', b'3']);
        assert_eq!(font_lump_name(b'A'), [b'S', b'T', b'C', b'F', b'N', b'0', b'6', b'5']);
        assert_eq!(font_lump_name(b'_'), [b'S', b'T', b'C', b'F', b'N', b'0', b'9', b'5']);
    }

    #[test]
    fn all_63_font_glyphs_exist_in_registered_wad() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        let mut c: u8 = HU_FONTSTART;
        while c <= HU_FONTEND {
            assert!(font_patch(&wad, c).is_some(), "missing glyph {}", c);
            c = c + 1;
        }
        // STCFN121 ('y') is an extra lump, not part of the font.
        assert!(wad.find_str("STCFN121").is_some());
    }

    #[test]
    fn text_width_and_height_match_glyph_sizes() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        // '!' is the first glyph; its width is the width of "!" and
        // its height is the string height of a one-line string.
        let w1 = text_width(&wad, b"!");
        assert!(w1 > 0);
        let h1 = text_height(&wad, b"!");
        assert!(h1 > 0);
        // Two lines are two glyph heights; unknown chars cost 4.
        assert_eq!(text_height(&wad, b"a\nb"), h1 * 2);
        let w_ab = text_width(&wad, b"AB");
        let w_a = text_width(&wad, b"A");
        let w_b = text_width(&wad, b"B");
        assert_eq!(w_ab, w_a + w_b);
        // Lowercase maps to the uppercase glyph.
        assert_eq!(text_width(&wad, b"a"), text_width(&wad, b"A"));
    }

    #[test]
    fn draw_text_writes_glyph_pixels() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        let mut video = Video::new();
        video.load_palette(&wad);
        draw_text(&mut video, &wad, 0, 0, b"A");
        let mut n: usize = 0;
        let mut i: usize = 0;
        while i < video.frame.len() {
            if video.frame[i] != 0 {
                n = n + 1;
            }
            i = i + 1;
        }
        assert!(n > 0);
    }
}
