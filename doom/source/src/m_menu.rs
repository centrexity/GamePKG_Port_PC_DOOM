// The DOOM menu (m_menu.c).
//
// Menu definitions, the responder, the drawer, and the
// routines (new game, episode, skill, options, sound,
// load/save, read-this, quit). The menu is an overlay on
// the running game: opening it does NOT pause (vanilla
// Chocolate behaviour — the pause key is the only pause).
//
// Sounds (sfx_swtchx / sfx_pstop / sfx_stnmnt / sfx_oof /
// sfx_pistol) and the palette gamma are phase 5; the menu
// works without them. Saves persist through the tick-save
// blob (p_saveg.rs): the load slots show the stored names
// and load restores the saved state; the save-name string
// input names the slot. The Controls menu (m_controls) lets
// the player rebind the keyboard keys; a binding takes
// effect as soon as it is captured, and the config is
// persisted with the blob.

use crate::d_iwad::{logical_mission, GameMission, GameMode, GameVersion, Skill};
use crate::doom::Doom;
use crate::g_game::{GameAction, GameState};
use crate::hu_stuff;
use crate::input;
use crate::m_config::{binding_from_index, key_name, BINDING_LABELS, NUM_BINDINGS};
use crate::sounds::{SfxId, QUIT_SOUNDS, QUIT_SOUNDS_COMMERCIAL};
use crate::v_video;

pub const LINEHEIGHT: i32 = 16;
pub const SKULLXOFF: i32 = -32;
pub const SAVESTRINGSIZE: usize = 24;

// Menu key bindings (m_controls.c defaults).
pub const KEY_MENU_ACTIVATE: u8 = input::KEY_ESCAPE;
pub const KEY_MENU_UP: u8 = input::KEY_UPARROW;
pub const KEY_MENU_DOWN: u8 = input::KEY_DOWNARROW;
pub const KEY_MENU_LEFT: u8 = input::KEY_LEFTARROW;
pub const KEY_MENU_RIGHT: u8 = input::KEY_RIGHTARROW;
pub const KEY_MENU_BACK: u8 = input::KEY_BACKSPACE;
pub const KEY_MENU_FORWARD: u8 = input::KEY_ENTER;
pub const KEY_MENU_CONFIRM: u8 = b'y';
pub const KEY_MENU_ABORT: u8 = b'n';
pub const KEY_MENU_HELP: u8 = input::KEY_F1;
pub const KEY_MENU_SAVE: u8 = input::KEY_F2;
pub const KEY_MENU_LOAD: u8 = input::KEY_F3;
pub const KEY_MENU_VOLUME: u8 = input::KEY_F4;
pub const KEY_MENU_DETAIL: u8 = input::KEY_F5;
pub const KEY_MENU_QSAVE: u8 = input::KEY_F6;
pub const KEY_MENU_ENDGAME: u8 = input::KEY_F7;
pub const KEY_MENU_MESSAGES: u8 = input::KEY_F8;
pub const KEY_MENU_QLOAD: u8 = input::KEY_F9;
pub const KEY_MENU_QUIT: u8 = input::KEY_F10;
pub const KEY_MENU_GAMMA: u8 = input::KEY_F11;
pub const KEY_MENU_INCSCREEN: u8 = input::KEY_EQUALS;
pub const KEY_MENU_DECSCREEN: u8 = input::KEY_MINUS;
// Screenshot is unbound (0) in the default bindings.
pub const KEY_MENU_SCREENSHOT: u8 = 0;

// Message strings (d_englsh.h, exact).
pub const PRESSKEY: &str = "press a key.";
pub const PRESSYN: &str = "press y or n.";
pub const NEWGAME: &str = "you can't start a new game\nwhile in a network game.\n\npress a key.";
pub const NIGHTMARE: &str = "are you sure? this skill level\nisn't even remotely fair.\n\npress y or n.";
pub const SWSTRING: &str = "this is the shareware version of doom.\n\nyou need to order the entire trilogy.\n\npress a key.";
pub const MSGOFF: &str = "Messages OFF";
pub const MSGON: &str = "Messages ON";
pub const NETEND: &str = "you can't end a netgame!\n\npress a key.";
pub const ENDGAME: &str = "are you sure you want to end the game?\n\npress y or n.";
pub const DOSY: &str = "(press y to quit to dos.)";
pub const DETAILHI: &str = "High detail";
pub const DETAILLO: &str = "Low detail";
pub const GAMMAMSG: [&str; 5] = [
    "Gamma correction OFF",
    "Gamma correction level 1",
    "Gamma correction level 2",
    "Gamma correction level 3",
    "Gamma correction level 4",
];
pub const EMPTYSTRING: &str = "empty slot";
pub const LOADNET: &str = "you can't do load while in a net game!\n\npress a key.";
pub const QLOADNET: &str = "you can't quickload during a netgame!\n\npress a key.";
pub const QSAVESPOT: &str = "you haven't picked a quicksave slot yet!\n\npress a key.";
pub const SAVEDEAD: &str = "you can't save if you aren't playing!\n\npress a key.";
pub const QSPROMPT_HEAD: &str = "quicksave over your game named\n\n'";
pub const QSPROMPT_TAIL: &str = "'?\n\npress y or n.";
pub const QLPROMPT_HEAD: &str = "do you want to quickload the game named\n\n'";
pub const QLPROMPT_TAIL: &str = "'?\n\npress y or n.";

// Quit messages (dstrings.c doom1_endmsg / doom2_endmsg).
pub const DOOM1_ENDMSG: [&str; 8] = [
    "are you sure you want to\nquit this great game?",
    "please don't leave, there's more\ndemons to toast!",
    "let's beat it -- this is turning\ninto a bloodbath!",
    "i wouldn't leave if i were you.\ndos is much worse.",
    "you're trying to say you like dos\nbetter than me, right?",
    "don't leave yet -- there's a\ndemon around that corner!",
    "ya know, next time you come in here\ni'm gonna toast ya.",
    "go ahead and leave. see if i care.",
];
pub const DOOM2_ENDMSG: [&str; 8] = [
    "are you sure you want to\nquit this great game?",
    "you want to quit?\nthen, thou hast lost an eighth!",
    "don't go now, there's a \ndimensional shambler waiting\nat the dos prompt!",
    "get outta here and go back\nto your boring programs.",
    "if i were your boss, i'd \n deathmatch ya in a minute!",
    "look, bud. you leave now\nand you forfeit your body count!",
    "just leave. when you come\nback, i'll be waiting with a bat.",
    "you're lucky i don't smack\nyou for thinking about leaving.",
];

// Which menu is showing (menu_t). The order is the index
// into Menu::last_on.
pub enum MenuId {
    Main,
    Episode,
    NewGame,
    Options,
    ReadThis1,
    ReadThis2,
    Sound,
    Load,
    Save,
    Controls,
}

impl Clone for MenuId {
    fn clone(&self) -> MenuId {
        *self
    }
}

impl Copy for MenuId {}

impl PartialEq for MenuId {
    fn eq(&self, other: &MenuId) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for MenuId {}

// Menu item routine (m_menu.c menuitem_t routine). The
// choice is the item index (or 0/1 for sliders).
pub enum MenuRoutine {
    NewGame,
    Episode,
    ChooseSkill,
    LoadGame,
    SaveGame,
    Options,
    EndGame,
    ReadThis,
    ReadThis2,
    QuitDoom,
    ChangeMessages,
    ChangeSensitivity,
    SfxVol,
    MusicVol,
    ChangeDetail,
    SizeDisplay,
    Sound,
    FinishReadThis,
    LoadSelect,
    SaveSelect,
    Controls,
    ControlBind,
    ResetControls,
}

impl Clone for MenuRoutine {
    fn clone(&self) -> MenuRoutine {
        *self
    }
}

impl Copy for MenuRoutine {}

impl PartialEq for MenuRoutine {
    fn eq(&self, other: &MenuRoutine) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for MenuRoutine {}

// The routine a message calls with the answering key
// (M_StartMessage's routine).
pub enum MessageRoutine {
    EndGameResponse,
    QuitResponse,
    VerifyNightmare,
    QuickSaveResponse,
    QuickLoadResponse,
}

impl Clone for MessageRoutine {
    fn clone(&self) -> MessageRoutine {
        *self
    }
}

impl Copy for MessageRoutine {}

impl PartialEq for MessageRoutine {
    fn eq(&self, other: &MessageRoutine) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for MessageRoutine {}

// One menu item (menuitem_t). status: 0 disabled, 1
// enabled, 2 slider, -1 empty slot. name is the patch lump
// (empty for text-only items). alpha is the shortcut key.
pub struct MenuItem {
    pub status: i8,
    pub name: &'static str,
    pub routine: Option<MenuRoutine>,
    pub alpha: u8,
}

impl Clone for MenuItem {
    fn clone(&self) -> MenuItem {
        *self
    }
}

impl Copy for MenuItem {}

// A menu definition (menu_t): items, the menu to return to,
// and the top-left corner. lastOn is kept per menu in
// Menu::last_on (it mutates as the player moves).
pub struct MenuDef {
    pub items: &'static [MenuItem],
    pub prev: Option<MenuId>,
    pub x: i32,
    pub y: i32,
}

const MAIN_ITEMS: [MenuItem; 6] = [
    MenuItem { status: 1, name: "M_NGAME", routine: Some(MenuRoutine::NewGame), alpha: b'n' },
    MenuItem { status: 1, name: "M_OPTION", routine: Some(MenuRoutine::Options), alpha: b'o' },
    MenuItem { status: 1, name: "M_LOADG", routine: Some(MenuRoutine::LoadGame), alpha: b'l' },
    MenuItem { status: 1, name: "M_SAVEG", routine: Some(MenuRoutine::SaveGame), alpha: b's' },
    MenuItem { status: 1, name: "M_RDTHIS", routine: Some(MenuRoutine::ReadThis), alpha: b'r' },
    MenuItem { status: 1, name: "M_QUITG", routine: Some(MenuRoutine::QuitDoom), alpha: b'q' },
];

// The commercial replacement for the Read This item
// (MainMenu[readthis] = MainMenu[quitdoom] in M_Init).
const MAIN_QUIT_ITEM: MenuItem = MenuItem {
    status: 1,
    name: "M_QUITG",
    routine: Some(MenuRoutine::QuitDoom),
    alpha: b'q',
};

const EPI_ITEMS: [MenuItem; 4] = [
    MenuItem { status: 1, name: "M_EPI1", routine: Some(MenuRoutine::Episode), alpha: b'k' },
    MenuItem { status: 1, name: "M_EPI2", routine: Some(MenuRoutine::Episode), alpha: b't' },
    MenuItem { status: 1, name: "M_EPI3", routine: Some(MenuRoutine::Episode), alpha: b'i' },
    MenuItem { status: 1, name: "M_EPI4", routine: Some(MenuRoutine::Episode), alpha: b't' },
];

const NEW_ITEMS: [MenuItem; 5] = [
    MenuItem { status: 1, name: "M_JKILL", routine: Some(MenuRoutine::ChooseSkill), alpha: b'i' },
    MenuItem { status: 1, name: "M_ROUGH", routine: Some(MenuRoutine::ChooseSkill), alpha: b'h' },
    MenuItem { status: 1, name: "M_HURT", routine: Some(MenuRoutine::ChooseSkill), alpha: b'h' },
    MenuItem { status: 1, name: "M_ULTRA", routine: Some(MenuRoutine::ChooseSkill), alpha: b'u' },
    MenuItem { status: 1, name: "M_NMARE", routine: Some(MenuRoutine::ChooseSkill), alpha: b'n' },
];

const OPT_ITEMS: [MenuItem; 9] = [
    MenuItem { status: 1, name: "M_ENDGAM", routine: Some(MenuRoutine::EndGame), alpha: b'e' },
    MenuItem { status: 1, name: "M_MESSG", routine: Some(MenuRoutine::ChangeMessages), alpha: b'm' },
    MenuItem { status: 1, name: "M_DETAIL", routine: Some(MenuRoutine::ChangeDetail), alpha: b'd' },
    MenuItem { status: 2, name: "M_SCRNSZ", routine: Some(MenuRoutine::SizeDisplay), alpha: b's' },
    MenuItem { status: -1, name: "", routine: None, alpha: 0 },
    MenuItem { status: 2, name: "M_MSENS", routine: Some(MenuRoutine::ChangeSensitivity), alpha: b'm' },
    MenuItem { status: -1, name: "", routine: None, alpha: 0 },
    MenuItem { status: 1, name: "M_SOUND", routine: Some(MenuRoutine::Sound), alpha: b's' },
    // Controls (m_controls): a text row drawn by the
    // Options drawer (there is no M_CNTRLS patch).
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::Controls), alpha: b'c' },
];

// The Controls menu (m_controls.c): one row per rebindable
// key plus a reset row. The rows are drawn as text by the
// drawer (label + current key name); the binding items
// have no shortcut key.
const CONTROLS_ITEMS: [MenuItem; 12] = [
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ControlBind), alpha: 0 },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::ResetControls), alpha: b'r' },
];

const READ1_ITEMS: [MenuItem; 1] = [MenuItem {
    status: 1,
    name: "",
    routine: Some(MenuRoutine::ReadThis2),
    alpha: 0,
}];

const READ2_ITEMS: [MenuItem; 1] = [MenuItem {
    status: 1,
    name: "",
    routine: Some(MenuRoutine::FinishReadThis),
    alpha: 0,
}];

const SOUND_ITEMS: [MenuItem; 4] = [
    MenuItem { status: 2, name: "M_SFXVOL", routine: Some(MenuRoutine::SfxVol), alpha: b's' },
    MenuItem { status: -1, name: "", routine: None, alpha: 0 },
    MenuItem { status: 2, name: "M_MUSVOL", routine: Some(MenuRoutine::MusicVol), alpha: b'm' },
    MenuItem { status: -1, name: "", routine: None, alpha: 0 },
];

// Load items start enabled (status 1); M_ReadSaveStrings
// sets LoadMenu[i].status per slot (see menu_item).
const LOAD_ITEMS: [MenuItem; 6] = [
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::LoadSelect), alpha: b'1' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::LoadSelect), alpha: b'2' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::LoadSelect), alpha: b'3' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::LoadSelect), alpha: b'4' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::LoadSelect), alpha: b'5' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::LoadSelect), alpha: b'6' },
];

// Save items are always enabled (status 1): you can save
// into an empty slot.
const SAVE_ITEMS: [MenuItem; 6] = [
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::SaveSelect), alpha: b'1' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::SaveSelect), alpha: b'2' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::SaveSelect), alpha: b'3' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::SaveSelect), alpha: b'4' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::SaveSelect), alpha: b'5' },
    MenuItem { status: 1, name: "", routine: Some(MenuRoutine::SaveSelect), alpha: b'6' },
];

// Item indices in the Options menu (m_menu.c enum).
const OPT_MESSAGES: usize = 1;
const OPT_DETAIL: usize = 2;
const OPT_SCRNSIZE: usize = 3;
const OPT_MOUSENS: usize = 5;
const OPT_CONTROLS: usize = 8;
// Item indices in the Sound menu.
const SND_SFXVOL: usize = 0;
const SND_MUSVOL: usize = 2;

// Initial lastOn per menu (Main 0, Episode 0, NewGame 2
// = hurt me, the rest 0).
const INITIAL_LAST_ON: [usize; 10] = [0, 0, 2, 0, 0, 0, 0, 0, 0, 0];

// All menu state (m_menu.c globals), owned by Doom.
pub struct Menu {
    pub active: bool,
    pub current: MenuId,
    pub item_on: usize,
    pub last_on: [usize; 10],
    pub which_skull: i32,
    pub skull_counter: i32,
    pub message_to_print: bool,
    pub message_needs_input: bool,
    pub message_routine: Option<MessageRoutine>,
    pub message_last_active: bool,
    pub message: [u8; 256],
    pub message_len: usize,
    pub save_string_enter: bool,
    pub save_slot: usize,
    pub save_char_index: usize,
    pub save_old_string: [u8; SAVESTRINGSIZE],
    pub save_old_len: usize,
    pub read1_x: i32,
    pub read1_y: i32,
    pub main_items: usize,
    pub main_y: i32,
    pub new_prev: MenuId,
    pub epi_items: usize,
    pub in_help_screens: bool,
    pub quick_save_slot: i32,
    pub quit_requested: bool,
    pub detail_level: i32,
    pub screen_size: i32,
    pub screenblocks: i32,
    pub mouse_sensitivity: i32,
    pub sfx_volume: i32,
    pub music_volume: i32,
    pub show_messages: bool,
    pub usegamma: i32,
    pub epi: i32,
    pub savegame_strings: [[u8; SAVESTRINGSIZE]; 6],
    pub savegame_lens: [usize; 6],
    pub load_status: [i32; 6],
    // Binding capture (m_controls): Some(binding index)
    // while the controls menu waits for the next key press
    // to rebind that action. None otherwise.
    pub binding_capture: Option<usize>,
}

impl Menu {
    pub fn new() -> Menu {
        Menu {
            active: false,
            current: MenuId::Main,
            item_on: 0,
            last_on: INITIAL_LAST_ON,
            which_skull: 0,
            skull_counter: 10,
            message_to_print: false,
            message_needs_input: false,
            message_routine: None,
            message_last_active: false,
            message: [0u8; 256],
            message_len: 0,
            save_string_enter: false,
            save_slot: 0,
            save_char_index: 0,
            save_old_string: [0u8; SAVESTRINGSIZE],
            save_old_len: 0,
            read1_x: 280,
            read1_y: 185,
            main_items: 6,
            main_y: 64,
            new_prev: MenuId::Episode,
            epi_items: 4,
            in_help_screens: false,
            quick_save_slot: -1,
            quit_requested: false,
            detail_level: 0,
            screen_size: 7,
            screenblocks: 10,
            mouse_sensitivity: 5,
            sfx_volume: 8,
            music_volume: 8,
            show_messages: true,
            usegamma: 0,
            epi: 0,
            savegame_strings: [[0u8; SAVESTRINGSIZE]; 6],
            savegame_lens: [0; 6],
            load_status: [0; 6],
            binding_capture: None,
        }
    }
}

// The typed character for a key-down edge: lowercase
// letters, digits, space, '=' and '-' pass through; other
// keys (arrows, function keys, control keys) have none.
// The menu shortcut search compares this against the
// items' lowercase alpha keys.
pub fn key_char(key: u8) -> u8 {
    if key >= b'a' && key <= b'z' {
        key
    } else if key >= b'0' && key <= b'9' {
        key
    } else if key == b' ' || key == b'=' || key == b'-' {
        key
    } else {
        0
    }
}

impl Doom {
    // The static def for a menu. The New Game menu's
    // previous menu and the Read This 1 position are dynamic
    // (M_Init / M_DrawReadThis1 set them).
    pub fn menu_def(&self, id: MenuId) -> MenuDef {
        match id {
            MenuId::Main => MenuDef { items: &MAIN_ITEMS, prev: None, x: 97, y: self.menu.main_y },
            MenuId::Episode => MenuDef { items: &EPI_ITEMS, prev: Some(MenuId::Main), x: 48, y: 63 },
            MenuId::NewGame => MenuDef {
                items: &NEW_ITEMS,
                prev: Some(self.menu.new_prev),
                x: 48,
                y: 63,
            },
            MenuId::Options => MenuDef { items: &OPT_ITEMS, prev: Some(MenuId::Main), x: 60, y: 37 },
            MenuId::ReadThis1 => MenuDef {
                items: &READ1_ITEMS,
                prev: Some(MenuId::Main),
                x: self.menu.read1_x,
                y: self.menu.read1_y,
            },
            MenuId::ReadThis2 => MenuDef { items: &READ2_ITEMS, prev: Some(MenuId::Main), x: 330, y: 175 },
            MenuId::Sound => MenuDef { items: &SOUND_ITEMS, prev: Some(MenuId::Options), x: 80, y: 64 },
            MenuId::Load => MenuDef { items: &LOAD_ITEMS, prev: Some(MenuId::Main), x: 80, y: 54 },
            MenuId::Save => MenuDef { items: &SAVE_ITEMS, prev: Some(MenuId::Main), x: 80, y: 54 },
            MenuId::Controls => MenuDef { items: &CONTROLS_ITEMS, prev: Some(MenuId::Options), x: 40, y: 8 },
        }
    }

    // Number of items in a menu (the commercial and
    // pre-Ultimate adjustments live in Menu).
    pub fn menu_item_count(&self, id: MenuId) -> usize {
        match id {
            MenuId::Main => self.menu.main_items,
            MenuId::Episode => self.menu.epi_items,
            _ => self.menu_def(id).items.len(),
        }
    }

    // One item, applying the commercial Read This -> Quit
    // replacement (M_Init: MainMenu[readthis] =
    // MainMenu[quitdoom]) and the Load menu's dynamic status
    // (M_ReadSaveStrings sets LoadMenu[i].status: 1 when a
    // save exists, 0 when the slot is empty).
    pub fn menu_item(&self, id: MenuId, index: usize) -> MenuItem {
        if id == MenuId::Main
            && index == 4
            && self.identity.mode == GameMode::Commercial
        {
            return MAIN_QUIT_ITEM;
        }
        let mut item = self.menu_def(id).items[index];
        if id == MenuId::Load {
            item.status = self.menu.load_status[index] as i8;
        }
        item
    }

    // M_Init: set up the menus and the config defaults
    // (D_DoomMain / m_misc defaults). Commercial removes the
    // Read This item; pre-Ultimate shows three episodes.
    pub fn menu_init(&mut self) {
        let mut m = Menu::new();
        if self.identity.mode == GameMode::Commercial {
            m.main_items = 5;
            m.main_y = 64 + 8;
            m.new_prev = MenuId::Main;
        }
        if self.identity.version < GameVersion::ExeUltimate {
            m.epi_items = 3;
        }
        self.menu = m;
    }

    // Config <-> menu sync (m_config / default.cfg). The
    // menu fields are the UI working copy; the config is
    // the persisted record. screen_size is the menu's 0..8
    // slider; screenblocks is screen_size + 3 (7 -> 10).
    pub fn apply_config_to_menu(&mut self) {
        let cfg = self.config;
        self.menu.mouse_sensitivity = cfg.mouse_sensitivity;
        self.menu.sfx_volume = cfg.sfx_volume;
        self.menu.music_volume = cfg.music_volume;
        self.menu.screenblocks = cfg.screenblocks;
        let mut size = cfg.screenblocks - 3;
        if size < 0 {
            size = 0;
        }
        if size > 8 {
            size = 8;
        }
        self.menu.screen_size = size;
        self.menu.show_messages = cfg.show_messages;
        self.menu.detail_level = cfg.detail_level;
        self.menu.usegamma = cfg.usegamma;
        self.apply_view_size();
    }

    pub fn collect_menu_to_config(&self, cfg: &mut crate::m_config::Config) {
        cfg.mouse_sensitivity = self.menu.mouse_sensitivity;
        cfg.sfx_volume = self.menu.sfx_volume;
        cfg.music_volume = self.menu.music_volume;
        cfg.screenblocks = self.menu.screenblocks;
        cfg.show_messages = self.menu.show_messages;
        cfg.detail_level = self.menu.detail_level;
        cfg.usegamma = self.menu.usegamma;
    }

    // Copy the menu scalars into the config and persist
    // the config through the tick-save blob. Called after
    // any menu change to a setting.
    pub fn sync_config_from_menu(&mut self) {
        let mut cfg = self.config;
        self.collect_menu_to_config(&mut cfg);
        self.config = cfg;
        self.persist_config();
    }

    // Apply the menu's screen size / detail to the
    // renderer (R_ExecuteSetViewSize, via setsizeneeded
    // in vanilla; the guest applies it immediately).
    pub fn apply_view_size(&mut self) {
        crate::r_main::execute_set_view_size(
            &mut self.render,
            self.menu.screenblocks,
            self.menu.detail_level,
        );
    }

    // M_Ticker: animate the skull (10 tics on the first
    // frame, 8 after).
    pub fn menu_ticker(&mut self) {
        self.menu.skull_counter = self.menu.skull_counter - 1;
        if self.menu.skull_counter <= 0 {
            self.menu.which_skull = self.menu.which_skull ^ 1;
            self.menu.skull_counter = 8;
        }
    }

    // M_StartControlPanel: open the main menu.
    pub fn start_control_panel(&mut self) {
        if self.menu.active {
            return;
        }
        self.menu.active = true;
        self.menu.current = MenuId::Main;
        self.menu.item_on = self.menu.last_on[MenuId::Main as usize];
    }

    // M_ClearMenus: close the menu.
    pub fn clear_menus(&mut self) {
        self.menu.active = false;
    }

    // M_SetupNextMenu: switch to a menu, restoring its
    // lastOn.
    pub fn setup_next_menu(&mut self, id: MenuId) {
        self.menu.current = id;
        self.menu.item_on = self.menu.last_on[id as usize];
    }

    // M_StartMessage: show a centred message (and open the
    // menu if it was closed). The routine is called with the
    // answering key.
    pub fn start_message(&mut self, text: &[u8], routine: Option<MessageRoutine>, needs_input: bool) {
        self.menu.message_last_active = self.menu.active;
        self.menu.message_to_print = true;
        let mut i: usize = 0;
        while i < text.len() && i < 255 {
            self.menu.message[i] = text[i];
            i = i + 1;
        }
        self.menu.message_len = i;
        self.menu.message_routine = routine;
        self.menu.message_needs_input = needs_input;
        self.menu.active = true;
    }

    // Start a message from parts (for the quicksave /
    // quickload prompts, which substitute the save name).
    pub fn start_message_parts(
        &mut self,
        parts: &[&[u8]],
        routine: Option<MessageRoutine>,
        needs_input: bool,
    ) {
        let mut buf: [u8; 256] = [0u8; 256];
        let mut len: usize = 0;
        let mut p: usize = 0;
        while p < parts.len() {
            let mut i: usize = 0;
            while i < parts[p].len() && len < 255 {
                buf[len] = parts[p][i];
                len = len + 1;
                i = i + 1;
            }
            p = p + 1;
        }
        self.start_message(&buf[..len], routine, needs_input);
    }

    // M_StopMessage: clear a message, restoring the menu
    // state from before it.
    pub fn stop_message(&mut self) {
        self.menu.active = self.menu.message_last_active;
        self.menu.message_to_print = false;
    }

    // The quit message for the current gametic
    // (M_SelectEndMessage): doom1 for DOOM, doom2 otherwise.
    pub fn select_end_message(&self) -> &'static str {
        let idx = (self.tic % 8) as usize;
        if logical_mission(self.identity.mission) == GameMission::Doom {
            DOOM1_ENDMSG[idx]
        } else {
            DOOM2_ENDMSG[idx]
        }
    }

    // M_ReadSaveStrings: read the slot names from the
    // tick-save blob (p_saveg). A slot with a stored save
    // shows its name and is loadable (status 1); an empty
    // slot shows "empty slot" and is disabled (status 0).
    pub fn read_save_strings(&mut self) {
        let empty = EMPTYSTRING.as_bytes();
        let mut i: usize = 0;
        while i < 6 {
            let mut j: usize = 0;
            while j < empty.len() && j < SAVESTRINGSIZE {
                self.menu.savegame_strings[i][j] = empty[j];
                j = j + 1;
            }
            self.menu.savegame_lens[i] = empty.len();
            self.menu.load_status[i] = 0;
            i = i + 1;
        }
        let blob = match &self.save_blob {
            Some(b) => b.clone(),
            None => return,
        };
        let index = match crate::p_saveg::parse_blob(&blob) {
            Some(ix) => ix,
            None => return,
        };
        let mut i: usize = 0;
        while i < 6 {
            if index.slots[i].is_some() {
                let mut j: usize = 0;
                while j < 24 {
                    self.menu.savegame_strings[i][j] = index.names[i][j];
                    j = j + 1;
                }
                self.menu.savegame_lens[i] = index.name_lens[i];
                self.menu.load_status[i] = 1;
            }
            i = i + 1;
        }
    }

    // M_QuickSave.
    pub fn quick_save(&mut self) {
        if !self.game.usergame {
            self.s_start_sound(None, SfxId::Oof);
            return;
        }
        if self.game.state != GameState::Level {
            return;
        }
        if self.menu.quick_save_slot < 0 {
            self.start_control_panel();
            self.read_save_strings();
            self.setup_next_menu(MenuId::Save);
            self.menu.quick_save_slot = -2;
            return;
        }
        let slot = self.menu.quick_save_slot as usize;
        let mut name_buf: [u8; SAVESTRINGSIZE] = [0u8; SAVESTRINGSIZE];
        let name_len = self.menu.savegame_lens[slot];
        let mut i: usize = 0;
        while i < name_len {
            name_buf[i] = self.menu.savegame_strings[slot][i];
            i = i + 1;
        }
        let head = QSPROMPT_HEAD.as_bytes();
        let tail = QSPROMPT_TAIL.as_bytes();
        self.start_message_parts(&[head, &name_buf[..name_len], tail], Some(MessageRoutine::QuickSaveResponse), true);
    }

    // M_QuickLoad.
    pub fn quick_load(&mut self) {
        if self.game.netgame {
            self.start_message(QLOADNET.as_bytes(), None, false);
            return;
        }
        if self.menu.quick_save_slot < 0 {
            self.start_message(QSAVESPOT.as_bytes(), None, false);
            return;
        }
        let slot = self.menu.quick_save_slot as usize;
        let mut name_buf: [u8; SAVESTRINGSIZE] = [0u8; SAVESTRINGSIZE];
        let name_len = self.menu.savegame_lens[slot];
        let mut i: usize = 0;
        while i < name_len {
            name_buf[i] = self.menu.savegame_strings[slot][i];
            i = i + 1;
        }
        let head = QLPROMPT_HEAD.as_bytes();
        let tail = QLPROMPT_TAIL.as_bytes();
        self.start_message_parts(&[head, &name_buf[..name_len], tail], Some(MessageRoutine::QuickLoadResponse), true);
    }

    // M_DoSave: queue the save (G_SaveGame sets sendsave;
    // the ticcmd carries BTS_SAVEGAME and G_DoSaveGame
    // runs on the next tic) and remember the quicksave slot.
    pub fn do_save(&mut self, slot: usize) {
        self.clear_menus();
        if self.menu.quick_save_slot == -2 {
            self.menu.quick_save_slot = slot as i32;
        }
        if !self.game.usergame || self.game.state != GameState::Level {
            return;
        }
        self.game.save_slot = slot as i32;
        self.game.send_save = true;
    }

    // The message routines (M_StartMessage's routine).
    pub fn message_routine(&mut self, routine: MessageRoutine, key: u8) {
        match routine {
            MessageRoutine::EndGameResponse => {
                if key != KEY_MENU_CONFIRM {
                    return;
                }
                self.menu.last_on[self.menu.current as usize] = self.menu.item_on;
                self.clear_menus();
                self.start_title();
            }
            MessageRoutine::QuitResponse => {
                if key != KEY_MENU_CONFIRM {
                    return;
                }
                // Quit sound (m_menu.c M_QuitResponse): one of
                // the quit sounds, picked by (gametic >> 2) & 7
                // (commercial uses the second set). I_WaitVBL
                // is host-side. The guest has no host quit call
                // (window_close is deliberately not injected
                // for game_tick packages), so the request is
                // recorded; the dev harness exits on it, the
                // package ignores it (the host quits via
                // Alt+F4).
                if !self.game.netgame {
                    let pick = ((self.tic >> 2) & 7) as usize;
                    let sound = if self.identity.mode == GameMode::Commercial {
                        QUIT_SOUNDS_COMMERCIAL[pick]
                    } else {
                        QUIT_SOUNDS[pick]
                    };
                    self.s_start_sound(None, sound);
                }
                self.menu.quit_requested = true;
            }
            MessageRoutine::VerifyNightmare => {
                if key != KEY_MENU_CONFIRM {
                    return;
                }
                let epi = self.menu.epi;
                self.defer_init_new(Skill::Nightmare, epi + 1, 1);
                self.clear_menus();
            }
            MessageRoutine::QuickSaveResponse => {
                if key == KEY_MENU_CONFIRM {
                    let slot = self.menu.quick_save_slot as usize;
                    self.do_save(slot);
                    self.s_start_sound(None, SfxId::Swtchx);
                }
            }
            MessageRoutine::QuickLoadResponse => {
                if key == KEY_MENU_CONFIRM {
                    // G_LoadGame: queue the load; G_Ticker
                    // runs it on the next tic.
                    self.game.save_slot = self.menu.quick_save_slot;
                    self.game.action = GameAction::LoadGame;
                    self.clear_menus();
                    self.s_start_sound(None, SfxId::Swtchx);
                }
            }
        }
    }

    // One menu routine (the item's routine with its choice).
    pub fn menu_routine(&mut self, routine: MenuRoutine, choice: i32) {
        match routine {
            MenuRoutine::NewGame => {
                if self.game.netgame && !self.game.demo_playback {
                    self.start_message(NEWGAME.as_bytes(), None, false);
                    return;
                }
                if self.identity.mode == GameMode::Commercial
                    || self.identity.mission == GameMission::PackChex
                {
                    self.setup_next_menu(MenuId::NewGame);
                } else {
                    self.setup_next_menu(MenuId::Episode);
                }
            }
            MenuRoutine::Episode => {
                let mut choice = choice;
                if self.identity.mode == GameMode::Shareware && choice != 0 {
                    self.start_message(SWSTRING.as_bytes(), None, false);
                    self.setup_next_menu(MenuId::ReadThis1);
                    return;
                }
                if self.identity.mode == GameMode::Registered && choice > 2 {
                    choice = 0;
                }
                self.menu.epi = choice;
                self.setup_next_menu(MenuId::NewGame);
            }
            MenuRoutine::ChooseSkill => {
                if choice == Skill::Nightmare.rank() {
                    self.start_message(NIGHTMARE.as_bytes(), Some(MessageRoutine::VerifyNightmare), true);
                    return;
                }
                let epi = self.menu.epi;
                self.defer_init_new(Skill::from_raw(choice), epi + 1, 1);
                self.clear_menus();
            }
            MenuRoutine::LoadGame => {
                if self.game.netgame {
                    self.start_message(LOADNET.as_bytes(), None, false);
                    return;
                }
                self.setup_next_menu(MenuId::Load);
                self.read_save_strings();
            }
            MenuRoutine::SaveGame => {
                if !self.game.usergame {
                    self.start_message(SAVEDEAD.as_bytes(), None, false);
                    return;
                }
                if self.game.state != GameState::Level {
                    return;
                }
                self.setup_next_menu(MenuId::Save);
                self.read_save_strings();
            }
            MenuRoutine::Options => {
                self.setup_next_menu(MenuId::Options);
            }
            MenuRoutine::EndGame => {
                if !self.game.usergame {
                    self.s_start_sound(None, SfxId::Oof);
                    return;
                }
                if self.game.netgame {
                    self.start_message(NETEND.as_bytes(), None, false);
                    return;
                }
                self.start_message(ENDGAME.as_bytes(), Some(MessageRoutine::EndGameResponse), true);
            }
            MenuRoutine::ReadThis => {
                self.setup_next_menu(MenuId::ReadThis1);
            }
            MenuRoutine::ReadThis2 => {
                if self.identity.version <= GameVersion::ExeDoom19
                    && self.identity.mode != GameMode::Commercial
                {
                    self.setup_next_menu(MenuId::ReadThis2);
                } else {
                    self.menu_routine(MenuRoutine::FinishReadThis, 0);
                }
            }
            MenuRoutine::QuitDoom => {
                // endstring = quit message + "\n\n" + DOSY.
                let msg = self.select_end_message();
                let mut buf: [u8; 160] = [0u8; 160];
                let mut len: usize = 0;
                let mb = msg.as_bytes();
                let mut i: usize = 0;
                while i < mb.len() && len < 160 {
                    buf[len] = mb[i];
                    len = len + 1;
                    i = i + 1;
                }
                let nl = b"\n\n";
                let mut i: usize = 0;
                while i < nl.len() && len < 160 {
                    buf[len] = nl[i];
                    len = len + 1;
                    i = i + 1;
                }
                let db = DOSY.as_bytes();
                let mut i: usize = 0;
                while i < db.len() && len < 160 {
                    buf[len] = db[i];
                    len = len + 1;
                    i = i + 1;
                }
                self.start_message(&buf[..len], Some(MessageRoutine::QuitResponse), true);
            }
            MenuRoutine::ChangeMessages => {
                self.menu.show_messages = !self.menu.show_messages;
                let cp = self.game.console_player;
                if self.menu.show_messages {
                    self.set_player_message(cp, MSGON);
                } else {
                    self.set_player_message(cp, MSGOFF);
                }
                self.hu.message_dontfuckwithme = true;
                self.sync_config_from_menu();
            }
            MenuRoutine::ChangeSensitivity => {
                if choice == 0 {
                    if self.menu.mouse_sensitivity > 0 {
                        self.menu.mouse_sensitivity = self.menu.mouse_sensitivity - 1;
                    }
                } else if self.menu.mouse_sensitivity < 9 {
                    self.menu.mouse_sensitivity = self.menu.mouse_sensitivity + 1;
                }
                self.sync_config_from_menu();
            }
            MenuRoutine::SfxVol => {
                if choice == 0 {
                    if self.menu.sfx_volume > 0 {
                        self.menu.sfx_volume = self.menu.sfx_volume - 1;
                    }
                } else if self.menu.sfx_volume < 15 {
                    self.menu.sfx_volume = self.menu.sfx_volume + 1;
                }
                self.set_sfx_volume(self.menu.sfx_volume * 8);
                self.sync_config_from_menu();
            }
            MenuRoutine::MusicVol => {
                if choice == 0 {
                    if self.menu.music_volume > 0 {
                        self.menu.music_volume = self.menu.music_volume - 1;
                    }
                } else if self.menu.music_volume < 15 {
                    self.menu.music_volume = self.menu.music_volume + 1;
                }
                self.set_music_volume(self.menu.music_volume * 8);
                self.sync_config_from_menu();
            }
            MenuRoutine::ChangeDetail => {
                self.menu.detail_level = 1 - self.menu.detail_level;
                self.apply_view_size();
                let cp = self.game.console_player;
                if self.menu.detail_level == 0 {
                    self.set_player_message(cp, DETAILHI);
                } else {
                    self.set_player_message(cp, DETAILLO);
                }
                self.sync_config_from_menu();
            }
            MenuRoutine::SizeDisplay => {
                if choice == 0 {
                    if self.menu.screen_size > 0 {
                        self.menu.screenblocks = self.menu.screenblocks - 1;
                        self.menu.screen_size = self.menu.screen_size - 1;
                    }
                } else if self.menu.screen_size < 8 {
                    self.menu.screenblocks = self.menu.screenblocks + 1;
                    self.menu.screen_size = self.menu.screen_size + 1;
                }
                self.apply_view_size();
                self.sync_config_from_menu();
            }
            MenuRoutine::Sound => {
                self.setup_next_menu(MenuId::Sound);
            }
            MenuRoutine::Controls => {
                self.setup_next_menu(MenuId::Controls);
            }
            MenuRoutine::ControlBind => {
                // Start capturing the next key press for
                // this binding (choice is the item index,
                // 0..10). The responder assigns it.
                if choice >= 0 && (choice as usize) < NUM_BINDINGS {
                    self.menu.binding_capture = Some(choice as usize);
                }
            }
            MenuRoutine::ResetControls => {
                self.config = crate::m_config::Config::defaults();
                self.apply_config_to_menu();
                self.sync_config_from_menu();
            }
            MenuRoutine::FinishReadThis => {
                self.setup_next_menu(MenuId::Main);
            }
            MenuRoutine::LoadSelect => {
                // G_LoadGame: queue the load; G_Ticker runs
                // it on the next tic. Disabled slots never
                // reach here (their status is 0).
                self.game.save_slot = choice;
                self.game.action = GameAction::LoadGame;
                self.clear_menus();
            }
            MenuRoutine::SaveSelect => {
                let slot = choice as usize;
                self.menu.save_string_enter = true;
                self.menu.save_slot = slot;
                let mut i: usize = 0;
                while i < SAVESTRINGSIZE {
                    self.menu.save_old_string[i] = self.menu.savegame_strings[slot][i];
                    i = i + 1;
                }
                self.menu.save_old_len = self.menu.savegame_lens[slot];
                if self.menu.savegame_lens[slot] == EMPTYSTRING.len() {
                    let mut same = true;
                    let mut i: usize = 0;
                    while i < EMPTYSTRING.len() {
                        if self.menu.savegame_strings[slot][i] != EMPTYSTRING.as_bytes()[i] {
                            same = false;
                        }
                        i = i + 1;
                    }
                    if same {
                        self.menu.savegame_strings[slot] = [0u8; SAVESTRINGSIZE];
                        self.menu.savegame_lens[slot] = 0;
                    }
                }
                self.menu.save_char_index = self.menu.savegame_lens[slot];
            }
        }
    }

    // M_Responder: feed one key-down edge into the menu.
    // Returns true if the key was eaten. The game responder
    // (G_Responder) runs for keys this returns false for.
    pub fn menu_responder(&mut self, key: u8, ch: u8) -> bool {
        // Save-game string input.
        if self.menu.save_string_enter {
            match key {
                input::KEY_BACKSPACE => {
                    if self.menu.save_char_index > 0 {
                        self.menu.save_char_index = self.menu.save_char_index - 1;
                        let slot = self.menu.save_slot;
                        let i = self.menu.save_char_index;
                        self.menu.savegame_strings[slot][i] = 0;
                        self.menu.savegame_lens[slot] = i;
                    }
                }
                input::KEY_ESCAPE => {
                    self.menu.save_string_enter = false;
                    let slot = self.menu.save_slot;
                    let old = self.menu.save_old_string;
                    let old_len = self.menu.save_old_len;
                    self.menu.savegame_strings[slot] = old;
                    self.menu.savegame_lens[slot] = old_len;
                }
                input::KEY_ENTER => {
                    self.menu.save_string_enter = false;
                    let slot = self.menu.save_slot;
                    if self.menu.savegame_lens[slot] > 0 {
                        self.do_save(slot);
                    }
                }
                _ => {
                    // Vanilla keyboard mapping bug: the typed
                    // char is the key code (shift ignored),
                    // then uppercased.
                    let mut c = key;
                    if c >= b'a' && c <= b'z' {
                        c = c - 32;
                    }
                    if c != b' '
                        && (c < hu_stuff::HU_FONTSTART || c > hu_stuff::HU_FONTEND)
                    {
                        return true;
                    }
                    let slot = self.menu.save_slot;
                    let cur = &self.menu.savegame_strings[slot][..self.menu.savegame_lens[slot]];
                    let w = hu_stuff::text_width(&self.wad, cur);
                    if c >= 32
                        && c <= 127
                        && self.menu.save_char_index < SAVESTRINGSIZE - 1
                        && w < ((SAVESTRINGSIZE - 2) * 8) as i32
                    {
                        let i = self.menu.save_char_index;
                        self.menu.savegame_strings[slot][i] = c;
                        self.menu.save_char_index = self.menu.save_char_index + 1;
                        self.menu.savegame_lens[slot] = self.menu.save_char_index;
                    }
                }
            }
            return true;
        }
        // Binding capture (m_controls): the controls menu
        // waits for the next key press to rebind the
        // selected action. Escape cancels; any other key
        // becomes the new binding and is persisted.
        if self.menu.binding_capture.is_some() && self.menu.current == MenuId::Controls {
            let idx = self.menu.binding_capture.expect("capture");
            if key == input::KEY_ESCAPE {
                self.menu.binding_capture = None;
                return true;
            }
            if let Some(id) = binding_from_index(idx) {
                self.config.set_binding(id, key);
                self.menu.binding_capture = None;
                self.persist_config();
            }
            return true;
        }
        // Messages that need input.
        if self.menu.message_to_print {
            if self.menu.message_needs_input
                && key != b' '
                && key != input::KEY_ESCAPE
                && key != KEY_MENU_CONFIRM
                && key != KEY_MENU_ABORT
            {
                return false;
            }
            let routine = self.menu.message_routine;
            self.menu.message_to_print = false;
            if let Some(r) = routine {
                self.message_routine(r, key);
            }
            self.s_start_sound(None, SfxId::Swtchx);
            self.menu.active = false;
            return true;
        }
        // Screenshot key is unbound (0); devparm is false.
        // F-keys when the menu is closed.
        if !self.menu.active {
            if key == KEY_MENU_DECSCREEN {
                if self.game.automap_active || self.hu.chat_on {
                    return false;
                }
                self.menu_routine(MenuRoutine::SizeDisplay, 0);
                self.s_start_sound(None, SfxId::Stnmov);
                return true;
            } else if key == KEY_MENU_INCSCREEN {
                if self.game.automap_active || self.hu.chat_on {
                    return false;
                }
                self.menu_routine(MenuRoutine::SizeDisplay, 1);
                self.s_start_sound(None, SfxId::Stnmov);
                return true;
            } else if key == KEY_MENU_HELP {
                self.start_control_panel();
                if self.identity.mode == GameMode::Retail {
                    self.setup_next_menu(MenuId::ReadThis2);
                } else {
                    self.setup_next_menu(MenuId::ReadThis1);
                }
                self.menu.item_on = 0;
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_SAVE {
                self.start_control_panel();
                self.menu_routine(MenuRoutine::SaveGame, 0);
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_LOAD {
                self.start_control_panel();
                self.menu_routine(MenuRoutine::LoadGame, 0);
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_VOLUME {
                self.start_control_panel();
                self.setup_next_menu(MenuId::Sound);
                self.menu.item_on = SND_SFXVOL;
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_DETAIL {
                self.menu_routine(MenuRoutine::ChangeDetail, 0);
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_QSAVE {
                self.quick_save();
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_ENDGAME {
                self.menu_routine(MenuRoutine::EndGame, 0);
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_MESSAGES {
                self.menu_routine(MenuRoutine::ChangeMessages, 0);
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_QLOAD {
                self.quick_load();
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_QUIT {
                self.menu_routine(MenuRoutine::QuitDoom, 0);
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            } else if key == KEY_MENU_GAMMA {
                self.menu.usegamma = self.menu.usegamma + 1;
                if self.menu.usegamma > 4 {
                    self.menu.usegamma = 0;
                }
                let cp = self.game.console_player;
                let msg = GAMMAMSG[self.menu.usegamma as usize];
                self.set_player_message(cp, msg);
                // The palette gamma (I_SetPalette) is phase 5.
                self.sync_config_from_menu();
                return true;
            }
        }
        // Pop-up menu.
        if !self.menu.active {
            if key == KEY_MENU_ACTIVATE {
                self.start_control_panel();
                self.s_start_sound(None, SfxId::Swtchn);
                return true;
            }
            return false;
        }
        // In-menu keys.
        if key == KEY_MENU_DOWN {
            let count = self.menu_item_count(self.menu.current);
            loop {
                if self.menu.item_on + 1 >= count {
                    self.menu.item_on = 0;
                } else {
                    self.menu.item_on = self.menu.item_on + 1;
                }
                self.s_start_sound(None, SfxId::Pstop);
                if self.menu_item(self.menu.current, self.menu.item_on).status != -1 {
                    break;
                }
            }
            return true;
        } else if key == KEY_MENU_UP {
            let count = self.menu_item_count(self.menu.current);
            loop {
                if self.menu.item_on == 0 {
                    self.menu.item_on = count - 1;
                } else {
                    self.menu.item_on = self.menu.item_on - 1;
                }
                self.s_start_sound(None, SfxId::Pstop);
                if self.menu_item(self.menu.current, self.menu.item_on).status != -1 {
                    break;
                }
            }
            return true;
        } else if key == KEY_MENU_LEFT {
            let item = self.menu_item(self.menu.current, self.menu.item_on);
            if let Some(r) = item.routine {
                if item.status == 2 {
                    self.s_start_sound(None, SfxId::Stnmov);
                    self.menu_routine(r, 0);
                }
            }
            return true;
        } else if key == KEY_MENU_RIGHT {
            let item = self.menu_item(self.menu.current, self.menu.item_on);
            if let Some(r) = item.routine {
                if item.status == 2 {
                    self.s_start_sound(None, SfxId::Stnmov);
                    self.menu_routine(r, 1);
                }
            }
            return true;
        } else if key == KEY_MENU_FORWARD {
            let item = self.menu_item(self.menu.current, self.menu.item_on);
            if let Some(r) = item.routine {
                if item.status != 0 {
                    self.menu.last_on[self.menu.current as usize] = self.menu.item_on;
                    if item.status == 2 {
                        self.menu_routine(r, 1);
                        self.s_start_sound(None, SfxId::Stnmov);
                    } else {
                        self.menu_routine(r, self.menu.item_on as i32);
                        self.s_start_sound(None, SfxId::Pistol);
                    }
                }
            }
            return true;
        } else if key == KEY_MENU_ACTIVATE {
            self.menu.last_on[self.menu.current as usize] = self.menu.item_on;
            self.clear_menus();
            self.s_start_sound(None, SfxId::Swtchx);
            return true;
        } else if key == KEY_MENU_BACK {
            self.menu.last_on[self.menu.current as usize] = self.menu.item_on;
            let def = self.menu_def(self.menu.current);
            if let Some(prev) = def.prev {
                self.menu.current = prev;
                self.menu.item_on = self.menu.last_on[prev as usize];
                self.s_start_sound(None, SfxId::Swtchn);
            }
            return true;
        }
        // Keyboard shortcuts (case-sensitive lowercase).
        // Vanilla only moves the skull (itemOn = i) — it does
        // NOT call the routine or set lastOn. The vanilla
        // quirk: null keys (Pause / CapsLock / ScrLck /
        // NumLock, which carry no char) also trigger the
        // search.
        if ch != 0
            || key == input::KEY_PAUSE
            || key == input::KEY_CAPSLOCK
            || key == input::KEY_SCRLCK
            || key == input::KEY_NUMLOCK
        {
            let count = self.menu_item_count(self.menu.current);
            let mut i = self.menu.item_on + 1;
            while i < count {
                if self.menu_item(self.menu.current, i).alpha == ch {
                    self.menu.item_on = i;
                    self.s_start_sound(None, SfxId::Pstop);
                    return true;
                }
                i = i + 1;
            }
            let mut i: usize = 0;
            while i <= self.menu.item_on {
                if self.menu_item(self.menu.current, i).alpha == ch {
                    self.menu.item_on = i;
                    self.s_start_sound(None, SfxId::Pstop);
                    return true;
                }
                i = i + 1;
            }
        }
        false
    }

    // M_DrawThermo: left cap, thermWidth middles, right cap,
    // and the dot at thermDot.
    pub fn draw_thermo(&mut self, x: i32, y: i32, width: i32, dot: i32) {
        let mut xx = x;
        if let Some(idx) = self.wad.find_str("M_THERML") {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, xx, y, patch);
        }
        xx = xx + 8;
        let mut i: i32 = 0;
        while i < width {
            if let Some(idx) = self.wad.find_str("M_THERMM") {
                let patch = self.wad.data(idx);
                v_video::draw_patch(&mut self.video, xx, y, patch);
            }
            xx = xx + 8;
            i = i + 1;
        }
        if let Some(idx) = self.wad.find_str("M_THERMR") {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, xx, y, patch);
        }
        if let Some(idx) = self.wad.find_str("M_THERMO") {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, (x + 8) + dot * 8, y, patch);
        }
    }

    // M_DrawSaveLoadBorder: left cap, 24 middles, right cap.
    pub fn draw_save_load_border(&mut self, x: i32, y: i32) {
        if let Some(idx) = self.wad.find_str("M_LSLEFT") {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, x - 8, y + 7, patch);
        }
        let mut xx = x;
        let mut i: i32 = 0;
        while i < 24 {
            if let Some(idx) = self.wad.find_str("M_LSCNTR") {
                let patch = self.wad.data(idx);
                v_video::draw_patch(&mut self.video, xx, y + 7, patch);
            }
            xx = xx + 8;
            i = i + 1;
        }
        if let Some(idx) = self.wad.find_str("M_LSRGHT") {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, xx, y + 7, patch);
        }
    }

    // Draw one patch by lump name at (x, y); missing lumps
    // are skipped (the menu lumps all exist in the WAD).
    pub fn draw_patch_named(&mut self, name: &str, x: i32, y: i32) {
        if let Some(idx) = self.wad.find_str(name) {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, x, y, patch);
        }
    }

    // The per-menu draw routine (currentMenu->routine).
    pub fn menu_draw_routine(&mut self) {
        match self.menu.current {
            MenuId::Main => {
                self.draw_patch_named("M_DOOM", 94, 2);
            }
            MenuId::Episode => {
                self.draw_patch_named("M_EPISOD", 54, 38);
            }
            MenuId::NewGame => {
                self.draw_patch_named("M_NEWG", 96, 14);
                self.draw_patch_named("M_SKILL", 54, 38);
            }
            MenuId::Options => {
                self.draw_patch_named("M_OPTTTL", 108, 15);
                let def = self.menu_def(MenuId::Options);
                let detail_name = if self.menu.detail_level == 0 { "M_GDHIGH" } else { "M_GDLOW" };
                self.draw_patch_named(detail_name, def.x + 175, def.y + LINEHEIGHT * OPT_DETAIL as i32);
                let msg_name = if self.menu.show_messages { "M_MSGON" } else { "M_MSGOFF" };
                self.draw_patch_named(msg_name, def.x + 120, def.y + LINEHEIGHT * OPT_MESSAGES as i32);
                let sens = self.menu.mouse_sensitivity;
                self.draw_thermo(def.x, def.y + LINEHEIGHT * (OPT_MOUSENS as i32 + 1), 10, sens);
                let size = self.menu.screen_size;
                self.draw_thermo(def.x, def.y + LINEHEIGHT * (OPT_SCRNSIZE as i32 + 1), 9, size);
                // The Controls item has no patch; draw its
                // label as text on its row.
                hu_stuff::draw_text(
                    &mut self.video,
                    &self.wad,
                    def.x,
                    def.y + LINEHEIGHT * OPT_CONTROLS as i32,
                    b"CONTROLS",
                );
            }
            MenuId::Controls => {
                // One text row per binding (label + current
                // key), then the reset row. While capturing,
                // the row shows PRESS A KEY.
                let def = self.menu_def(MenuId::Controls);
                let mut i: usize = 0;
                while i < NUM_BINDINGS {
                    let label = BINDING_LABELS[i];
                    let y = def.y + LINEHEIGHT * i as i32;
                    hu_stuff::draw_text(&mut self.video, &self.wad, def.x, y, label.as_bytes());
                    let val: &[u8] = if self.menu.binding_capture == Some(i) {
                        b"PRESS A KEY"
                    } else {
                        let id = binding_from_index(i).expect("binding");
                        key_name(self.config.binding(id)).as_bytes()
                    };
                    hu_stuff::draw_text(&mut self.video, &self.wad, def.x + 160, y, val);
                    i = i + 1;
                }
                hu_stuff::draw_text(
                    &mut self.video,
                    &self.wad,
                    def.x,
                    def.y + LINEHEIGHT * NUM_BINDINGS as i32,
                    b"RESET TO DEFAULTS",
                );
            }
            MenuId::ReadThis1 => {
                self.menu.in_help_screens = true;
                // Doom 1 1.9 registered shows HELP2 (skull at
                // 280,185); Ultimate / Chex show HELP1; Final
                // shows HELP; commercial 1.9 shows HELP (skull
                // at 330,165).
                let (lump, sx, sy) = match self.identity.version {
                    GameVersion::ExeUltimate | GameVersion::ExeChex => ("HELP1", 330, 175),
                    GameVersion::ExeFinal => ("HELP", 330, 175),
                    _ => {
                        if self.identity.mode == GameMode::Commercial {
                            ("HELP", 330, 165)
                        } else {
                            ("HELP2", 280, 185)
                        }
                    }
                };
                self.draw_patch_named(lump, 0, 0);
                self.menu.read1_x = sx;
                self.menu.read1_y = sy;
            }
            MenuId::ReadThis2 => {
                self.menu.in_help_screens = true;
                self.draw_patch_named("HELP1", 0, 0);
            }
            MenuId::Sound => {
                self.draw_patch_named("M_SVOL", 60, 38);
                let def = self.menu_def(MenuId::Sound);
                let sfx = self.menu.sfx_volume;
                self.draw_thermo(def.x, def.y + LINEHEIGHT * (SND_SFXVOL as i32 + 1), 16, sfx);
                let mus = self.menu.music_volume;
                self.draw_thermo(def.x, def.y + LINEHEIGHT * (SND_MUSVOL as i32 + 1), 16, mus);
            }
            MenuId::Load => {
                self.draw_patch_named("M_LOADG", 72, 28);
                let def = self.menu_def(MenuId::Load);
                let mut i: usize = 0;
                while i < 6 {
                    self.draw_save_load_border(def.x, def.y + LINEHEIGHT * i as i32);
                    let text = &self.menu.savegame_strings[i][..self.menu.savegame_lens[i]];
                    let mut buf: [u8; 24] = [0u8; 24];
                    let mut k: usize = 0;
                    while k < text.len() {
                        buf[k] = text[k];
                        k = k + 1;
                    }
                    let (vx, vy) = (def.x, def.y + LINEHEIGHT * i as i32);
                    hu_stuff::draw_text(&mut self.video, &self.wad, vx, vy, &buf[..text.len()]);
                    i = i + 1;
                }
            }
            MenuId::Save => {
                self.draw_patch_named("M_SAVEG", 72, 28);
                let def = self.menu_def(MenuId::Save);
                let mut i: usize = 0;
                while i < 6 {
                    self.draw_save_load_border(def.x, def.y + LINEHEIGHT * i as i32);
                    let text = &self.menu.savegame_strings[i][..self.menu.savegame_lens[i]];
                    let mut buf: [u8; 24] = [0u8; 24];
                    let mut k: usize = 0;
                    while k < text.len() {
                        buf[k] = text[k];
                        k = k + 1;
                    }
                    let (vx, vy) = (def.x, def.y + LINEHEIGHT * i as i32);
                    hu_stuff::draw_text(&mut self.video, &self.wad, vx, vy, &buf[..text.len()]);
                    i = i + 1;
                }
                if self.menu.save_string_enter {
                    let slot = self.menu.save_slot;
                    let text = &self.menu.savegame_strings[slot][..self.menu.savegame_lens[slot]];
                    let w = hu_stuff::text_width(&self.wad, text);
                    hu_stuff::draw_text(
                        &mut self.video,
                        &self.wad,
                        def.x + w,
                        def.y + LINEHEIGHT * slot as i32,
                        b"_",
                    );
                }
            }
        }
    }

    // M_Drawer: draw the menu (or a centred message) on top
    // of the game frame.
    pub fn menu_drawer(&mut self) {
        self.menu.in_help_screens = false;
        if self.menu.message_to_print {
            // Horizontally and vertically centre the message.
            let msg: [u8; 256] = self.menu.message;
            let len = self.menu.message_len;
            let text = &msg[..len];
            let height = hu_stuff::text_height(&self.wad, text);
            let mut y = 200 / 2 - height / 2;
            // One font-glyph height per line (M_Drawer uses
            // hu_font[0]->height).
            let line_h = hu_stuff::text_height(&self.wad, b"!");
            let mut start: usize = 0;
            while start < len {
                // Find the next newline (or the end).
                let mut end = start;
                while end < len && msg[end] != b'\n' {
                    end = end + 1;
                }
                let line = &msg[start..end];
                let w = hu_stuff::text_width(&self.wad, line);
                let x = 320 / 2 - w / 2;
                hu_stuff::draw_text(&mut self.video, &self.wad, x, y, line);
                y = y + line_h;
                if end < len {
                    start = end + 1;
                } else {
                    start = end;
                }
            }
            return;
        }
        if !self.menu.active {
            return;
        }
        self.menu_draw_routine();
        // Draw the menu items.
        let def = self.menu_def(self.menu.current);
        let (x, y) = (def.x, def.y);
        let count = self.menu_item_count(self.menu.current);
        let mut i: usize = 0;
        while i < count {
            let item = self.menu_item(self.menu.current, i);
            if !item.name.is_empty() {
                self.draw_patch_named(item.name, x, y + LINEHEIGHT * i as i32);
            }
            i = i + 1;
        }
        // Draw the skull.
        let skull = if self.menu.which_skull == 0 { "M_SKULL1" } else { "M_SKULL2" };
        self.draw_patch_named(skull, x + SKULLXOFF, y - 5 + self.menu.item_on as i32 * LINEHEIGHT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    // Press a key for one tic (down, tick, up) and return the
    // menu state after. An idle tick runs after the release
    // so the key-up reaches prev_keys: without it the next
    // press of the same key has no down edge (the host pump
    // runs every tick, so the guest always sees the release).
    fn press(doom: &mut Doom, key: u8) {
        doom.keys.set(key, true);
        doom.tick();
        doom.keys.set(key, false);
        doom.tick();
    }

    #[test]
    fn menu_init_defaults_for_registered() {
        let doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        assert!(!doom.menu.active);
        assert!(doom.menu.current == MenuId::Main);
        assert_eq!(doom.menu.main_items, 6);
        assert_eq!(doom.menu.epi_items, 3);
        assert_eq!(doom.menu.screenblocks, 10);
        assert_eq!(doom.menu.screen_size, 7);
        assert_eq!(doom.menu.mouse_sensitivity, 5);
        assert_eq!(doom.menu.sfx_volume, 8);
        assert_eq!(doom.menu.music_volume, 8);
        assert!(doom.menu.show_messages);
        assert_eq!(doom.menu.quick_save_slot, -1);
        assert_eq!(doom.menu.last_on[MenuId::NewGame as usize], 2);
    }

    #[test]
    fn escape_opens_and_closes_the_menu() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.tick();
        assert!(!doom.menu.active);
        press(&mut doom, input::KEY_ESCAPE);
        assert!(doom.menu.active);
        assert!(doom.menu.current == MenuId::Main);
        assert_eq!(doom.menu.item_on, 0);
        // Escape again closes it.
        press(&mut doom, input::KEY_ESCAPE);
        assert!(!doom.menu.active);
    }

    #[test]
    fn any_key_at_the_title_opens_the_menu() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.tick();
        assert!(!doom.menu.active);
        // Down is not the activate key: M_Responder returns
        // false, G_Responder opens the menu.
        press(&mut doom, input::KEY_DOWNARROW);
        assert!(doom.menu.active);
    }

    #[test]
    fn menu_navigation_skips_empty_items() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        // Main menu: 6 items. Down twice lands on Load Game.
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 2);
        // Up wraps to the last item.
        press(&mut doom, input::KEY_UPARROW);
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_UPARROW);
        assert_eq!(doom.menu.item_on, 0);
        press(&mut doom, input::KEY_UPARROW);
        assert_eq!(doom.menu.item_on, 5);
        // Options menu: items 4 and 6 are empty (-1) and are
        // skipped by down/up. The 'o' shortcut moves the skull
        // to Options (item 1); ENTER opens it.
        press(&mut doom, b'o');
        assert_eq!(doom.menu.item_on, 1);
        assert!(doom.menu.current == MenuId::Main);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::Options);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 2);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 3);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 5);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 7);
    }

    #[test]
    fn shortcut_keys_jump_to_items() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        // 'q' jumps to Quit DOOM (item 5). A shortcut only
        // moves the skull; it does not activate the item.
        press(&mut doom, b'q');
        assert_eq!(doom.menu.item_on, 5);
        assert!(!doom.menu.message_to_print);
        // 'n' jumps back to New Game (item 0).
        press(&mut doom, b'n');
        assert_eq!(doom.menu.item_on, 0);
    }

    #[test]
    fn new_game_path_reaches_the_skill_menu() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::Episode);
        // Episode 1 (item 0) -> skill menu.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::NewGame);
        assert_eq!(doom.menu.item_on, 2);
        // Hurt Me (item 2) starts E1M1 on medium.
        press(&mut doom, input::KEY_ENTER);
        assert!(!doom.menu.active);
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 1);
        assert!(doom.game.skill == Skill::Medium);
        assert!(doom.game.usergame);
    }

    #[test]
    fn nightmare_asks_for_confirmation() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_ENTER);
        press(&mut doom, input::KEY_ENTER);
        // Nightmare is item 4.
        press(&mut doom, input::KEY_DOWNARROW);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 4);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        assert!(doom.menu.message_needs_input);
        // 'n' aborts: the message clears and the menu
        // closes, no new game.
        press(&mut doom, b'n');
        assert!(!doom.menu.message_to_print);
        assert!(!doom.menu.active);
        assert!(doom.game.state == GameState::DemoScreen);
        // Re-navigate to the skill menu (the menu remembers
        // lastOn: the skill menu opens on Nightmare, item 4).
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_ENTER);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::NewGame);
        assert_eq!(doom.menu.item_on, 4);
        // 'y' confirms: nightmare E1M1.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        press(&mut doom, b'y');
        assert!(!doom.menu.message_to_print);
        assert!(doom.game.skill == Skill::Nightmare);
        assert!(doom.game.state == GameState::Level);
    }

    #[test]
    fn quit_asks_and_confirms() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        // Quit DOOM is the last main item.
        press(&mut doom, b'q');
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        assert!(doom.menu.message_needs_input);
        // 'n' aborts: the message clears and the menu closes.
        press(&mut doom, b'n');
        assert!(!doom.menu.message_to_print);
        assert!(!doom.menu.quit_requested);
        assert!(!doom.menu.active);
        // Re-open: lastOn is Quit (item 5), so ENTER opens
        // the quit message again, and 'y' confirms.
        press(&mut doom, input::KEY_ESCAPE);
        assert_eq!(doom.menu.item_on, 5);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        press(&mut doom, b'y');
        assert!(doom.menu.quit_requested);
    }

    #[test]
    fn options_sliders_change_values() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, b'o');
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::Options);
        // Messages toggle (item 1): showMessages off.
        press(&mut doom, input::KEY_DOWNARROW);
        press(&mut doom, input::KEY_ENTER);
        assert!(!doom.menu.show_messages);
        // Detail toggle (item 2).
        press(&mut doom, input::KEY_DOWNARROW);
        press(&mut doom, input::KEY_ENTER);
        assert_eq!(doom.menu.detail_level, 1);
        // Screen size slider (item 3): right grows it.
        press(&mut doom, input::KEY_DOWNARROW);
        let size = doom.menu.screen_size;
        press(&mut doom, input::KEY_RIGHTARROW);
        assert_eq!(doom.menu.screen_size, size + 1);
        press(&mut doom, input::KEY_LEFTARROW);
        assert_eq!(doom.menu.screen_size, size);
        // F5 toggles detail from outside the menu.
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_F5);
        assert_eq!(doom.menu.detail_level, 0);
        // '=' / '-' resize from outside the menu.
        press(&mut doom, input::KEY_EQUALS);
        assert_eq!(doom.menu.screen_size, size + 1);
        press(&mut doom, input::KEY_MINUS);
        assert_eq!(doom.menu.screen_size, size);
    }

    #[test]
    fn f_keys_work_with_the_menu_closed() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.tick();
        // F8 toggles messages.
        press(&mut doom, input::KEY_F8);
        assert!(!doom.menu.show_messages);
        press(&mut doom, input::KEY_F8);
        assert!(doom.menu.show_messages);
        // F1 opens the Read This screen.
        press(&mut doom, input::KEY_F1);
        assert!(doom.menu.active);
        assert!(doom.menu.current == MenuId::ReadThis1);
        // Forward goes to Read This 2.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::ReadThis2);
        // Forward returns to the main menu.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::Main);
    }

    #[test]
    fn read_this_draws_the_help_screen() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, b'r');
        assert_eq!(doom.menu.item_on, 4);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::ReadThis1);
        // One tick draws it (the drawer runs in display()).
        doom.tick();
        assert!(doom.menu.in_help_screens);
        assert_eq!(doom.menu.read1_x, 280);
        assert_eq!(doom.menu.read1_y, 185);
    }

    #[test]
    fn save_menu_string_input() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Start a game so saving is allowed. Tick once so
        // the title is running, then defer the new game.
        doom.tick();
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        // Open the save menu (F2).
        press(&mut doom, input::KEY_F2);
        assert!(doom.menu.current == MenuId::Save);
        // Slot 1 is "empty slot"; Enter starts string input.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.save_string_enter);
        assert_eq!(doom.menu.savegame_lens[0], 0);
        // Type a name: letters arrive lowercase, are stored
        // uppercase (the vanilla keyboard mapping).
        press(&mut doom, b't');
        press(&mut doom, b'e');
        press(&mut doom, b's');
        press(&mut doom, b't');
        assert_eq!(&doom.menu.savegame_strings[0][..4], b"TEST");
        // Backspace removes the last char.
        press(&mut doom, input::KEY_BACKSPACE);
        assert_eq!(&doom.menu.savegame_strings[0][..3], b"TES");
        // Escape restores the old string ("empty slot").
        press(&mut doom, input::KEY_ESCAPE);
        assert!(!doom.menu.save_string_enter);
        assert_eq!(&doom.menu.savegame_strings[0][..doom.menu.savegame_lens[0]], b"empty slot");
    }

    #[test]
    fn menu_draws_without_panicking() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Draw every menu and the help screens once.
        let menus = [
            MenuId::Main,
            MenuId::Episode,
            MenuId::NewGame,
            MenuId::Options,
            MenuId::ReadThis1,
            MenuId::ReadThis2,
            MenuId::Sound,
            MenuId::Load,
            MenuId::Save,
        ];
        let mut i: usize = 0;
        while i < menus.len() {
            doom.menu.active = true;
            doom.menu.current = menus[i];
            doom.menu.item_on = 0;
            doom.tick();
            i = i + 1;
        }
        // And a message.
        doom.start_message(ENDGAME.as_bytes(), Some(MessageRoutine::EndGameResponse), true);
        doom.tick();
        assert!(doom.menu.message_to_print);
    }
}
