//! The functions of Steam's library that the engine uses, found by name when the game starts.
//!
//! Written for this engine after Valve's public documentation of the "flat" interface
//! (https://partner.steamgames.com/doc/sdk/api). Structures are read by offset instead of being
//! declared, because Valve packs them to 8 bytes on Windows and to 4 elsewhere.

use libloading::Library;
use std::ffi::{c_char, c_int, c_void};
use std::path::Path;

/// An interface object of Steam.
pub type Object = *mut c_void;
/// Number of a request that is answered later.
pub type Call = u64;
pub type Text = *const c_char;

macro_rules! library {
    ($($field:ident $symbol:literal ($($a:ty),*) $(-> $r:ty)?;)*) => {
        /// Pointers stay valid as long as `_lib`.
        #[allow(clippy::type_complexity)]
        pub struct Raw {
            $(pub $field: unsafe extern "C" fn($($a),*) $(-> $r)?,)*
            pub request_current_stats: Option<unsafe extern "C" fn(Object) -> bool>,
            pub user: Accessor,
            pub friends: Accessor,
            pub utils: Accessor,
            pub apps: Accessor,
            pub user_stats: Accessor,
            pub matchmaking: Accessor,
            pub sockets: Accessor,
            pub net_utils: Accessor,
            _lib: Library,
        }
        impl Raw {
            pub fn load(file: &Path) -> Result<Raw, String> {
                let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
                // SAFETY: the file is the one that the developer delivered with the game; loading it runs its start code.
                let lib = unsafe { Library::new(file) }.map_err(|e| bad(&e))?;
                let old = |s: &str| format!("{}: `{s}` is missing in it; take the library of Steamworks SDK 1.61 or later", file.display());
                // SAFETY: names and signatures belong together by Valve's documentation.
                unsafe {
                    Ok(Raw {
                        $($field: *lib.get(concat!($symbol, "\0").as_bytes()).map_err(|_| old($symbol))?,)*
                        // Until SDK 1.60 stats had to be asked for.
                        request_current_stats: lib.get(b"SteamAPI_ISteamUserStats_RequestCurrentStats\0").ok().map(|f| *f),
                        user: accessor(&lib, "SteamAPI_SteamUser_v").ok_or_else(|| old("SteamUser"))?,
                        friends: accessor(&lib, "SteamAPI_SteamFriends_v").ok_or_else(|| old("SteamFriends"))?,
                        utils: accessor(&lib, "SteamAPI_SteamUtils_v").ok_or_else(|| old("SteamUtils"))?,
                        apps: accessor(&lib, "SteamAPI_SteamApps_v").ok_or_else(|| old("SteamApps"))?,
                        user_stats: accessor(&lib, "SteamAPI_SteamUserStats_v").ok_or_else(|| old("SteamUserStats"))?,
                        matchmaking: accessor(&lib, "SteamAPI_SteamMatchmaking_v").ok_or_else(|| old("SteamMatchmaking"))?,
                        sockets: accessor(&lib, "SteamAPI_SteamNetworkingSockets_SteamAPI_v").ok_or_else(|| old("SteamNetworkingSockets"))?,
                        net_utils: accessor(&lib, "SteamAPI_SteamNetworkingUtils_SteamAPI_v").ok_or_else(|| old("SteamNetworkingUtils"))?,
                        _lib: lib,
                    })
                }
            }
        }
    };
}

pub type Accessor = unsafe extern "C" fn() -> Object;

/// The names of these functions end in the version of the interface, which new SDKs raise. The
/// functions that take the object fit the version in the same library, so any is right.
unsafe fn accessor(lib: &Library, name: &str) -> Option<Accessor> {
    (1..=99).rev().find_map(|v| lib.get(format!("{name}{v:03}\0").as_bytes()).ok().map(|f| *f))
}

library! {
    init "SteamAPI_InitFlat" (*mut [c_char; 1024]) -> c_int;
    shutdown "SteamAPI_Shutdown" ();
    restart "SteamAPI_RestartAppIfNecessary" (u32) -> bool;
    pipe "SteamAPI_GetHSteamPipe" () -> i32;
    dispatch_init "SteamAPI_ManualDispatch_Init" ();
    run_frame "SteamAPI_ManualDispatch_RunFrame" (i32);
    next_callback "SteamAPI_ManualDispatch_GetNextCallback" (i32, *mut Bytes<24>) -> bool;
    free_callback "SteamAPI_ManualDispatch_FreeLastCallback" (i32);
    call_result "SteamAPI_ManualDispatch_GetAPICallResult" (i32, Call, *mut c_void, c_int, c_int, *mut bool) -> bool;

    user_id "SteamAPI_ISteamUser_GetSteamID" (Object) -> u64;
    persona_name "SteamAPI_ISteamFriends_GetPersonaName" (Object) -> Text;
    friend_name "SteamAPI_ISteamFriends_GetFriendPersonaName" (Object, u64) -> Text;
    set_rich_presence "SteamAPI_ISteamFriends_SetRichPresence" (Object, Text, Text) -> bool;
    overlay "SteamAPI_ISteamFriends_ActivateGameOverlay" (Object, Text);
    overlay_web "SteamAPI_ISteamFriends_ActivateGameOverlayToWebPage" (Object, Text, c_int);
    overlay_invite "SteamAPI_ISteamFriends_ActivateGameOverlayInviteDialog" (Object, u64);
    is_deck "SteamAPI_ISteamUtils_IsSteamRunningOnSteamDeck" (Object) -> bool;
    app_id "SteamAPI_ISteamUtils_GetAppID" (Object) -> u32;
    game_language "SteamAPI_ISteamApps_GetCurrentGameLanguage" (Object) -> Text;

    achievement_count "SteamAPI_ISteamUserStats_GetNumAchievements" (Object) -> u32;
    achievement_name "SteamAPI_ISteamUserStats_GetAchievementName" (Object, u32) -> Text;
    achievement "SteamAPI_ISteamUserStats_GetAchievement" (Object, Text, *mut bool) -> bool;
    set_achievement "SteamAPI_ISteamUserStats_SetAchievement" (Object, Text) -> bool;
    clear_achievement "SteamAPI_ISteamUserStats_ClearAchievement" (Object, Text) -> bool;
    show_progress "SteamAPI_ISteamUserStats_IndicateAchievementProgress" (Object, Text, u32, u32) -> bool;
    stat_int "SteamAPI_ISteamUserStats_GetStatInt32" (Object, Text, *mut i32) -> bool;
    stat_float "SteamAPI_ISteamUserStats_GetStatFloat" (Object, Text, *mut f32) -> bool;
    set_stat_int "SteamAPI_ISteamUserStats_SetStatInt32" (Object, Text, i32) -> bool;
    set_stat_float "SteamAPI_ISteamUserStats_SetStatFloat" (Object, Text, f32) -> bool;
    store_stats "SteamAPI_ISteamUserStats_StoreStats" (Object) -> bool;
    find_board "SteamAPI_ISteamUserStats_FindLeaderboard" (Object, Text) -> Call;
    upload_score "SteamAPI_ISteamUserStats_UploadLeaderboardScore" (Object, u64, c_int, i32, *const i32, c_int) -> Call;
    download_scores "SteamAPI_ISteamUserStats_DownloadLeaderboardEntries" (Object, u64, c_int, c_int, c_int) -> Call;
    downloaded_score "SteamAPI_ISteamUserStats_GetDownloadedLeaderboardEntry" (Object, u64, c_int, *mut Bytes<32>, *mut i32, c_int) -> bool;

    create_lobby "SteamAPI_ISteamMatchmaking_CreateLobby" (Object, c_int, c_int) -> Call;
    join_lobby "SteamAPI_ISteamMatchmaking_JoinLobby" (Object, u64) -> Call;
    leave_lobby "SteamAPI_ISteamMatchmaking_LeaveLobby" (Object, u64);
    lobby_filter "SteamAPI_ISteamMatchmaking_AddRequestLobbyListStringFilter" (Object, Text, Text, c_int);
    lobby_limit_filter "SteamAPI_ISteamMatchmaking_AddRequestLobbyListResultCountFilter" (Object, c_int);
    lobby_distance_filter "SteamAPI_ISteamMatchmaking_AddRequestLobbyListDistanceFilter" (Object, c_int);
    find_lobbies "SteamAPI_ISteamMatchmaking_RequestLobbyList" (Object) -> Call;
    found_lobby "SteamAPI_ISteamMatchmaking_GetLobbyByIndex" (Object, c_int) -> u64;
    lobby_members "SteamAPI_ISteamMatchmaking_GetNumLobbyMembers" (Object, u64) -> c_int;
    lobby_member "SteamAPI_ISteamMatchmaking_GetLobbyMemberByIndex" (Object, u64, c_int) -> u64;
    lobby_owner "SteamAPI_ISteamMatchmaking_GetLobbyOwner" (Object, u64) -> u64;
    lobby_limit "SteamAPI_ISteamMatchmaking_GetLobbyMemberLimit" (Object, u64) -> c_int;
    lobby_data_count "SteamAPI_ISteamMatchmaking_GetLobbyDataCount" (Object, u64) -> c_int;
    lobby_data_at "SteamAPI_ISteamMatchmaking_GetLobbyDataByIndex" (Object, u64, c_int, *mut c_char, c_int, *mut c_char, c_int) -> bool;
    set_lobby_data "SteamAPI_ISteamMatchmaking_SetLobbyData" (Object, u64, Text, Text) -> bool;
    set_lobby_open "SteamAPI_ISteamMatchmaking_SetLobbyJoinable" (Object, u64, bool) -> bool;

    init_relay "SteamAPI_ISteamNetworkingUtils_InitRelayNetworkAccess" (Object);
    set_net_option "SteamAPI_ISteamNetworkingUtils_SetGlobalConfigValueInt32" (Object, c_int, i32) -> bool;
    new_message "SteamAPI_ISteamNetworkingUtils_AllocateMessage" (Object, c_int) -> *mut u8;
    listen "SteamAPI_ISteamNetworkingSockets_CreateListenSocketP2P" (Object, c_int, c_int, *const c_void) -> u32;
    stop_listening "SteamAPI_ISteamNetworkingSockets_CloseListenSocket" (Object, u32) -> bool;
    connect "SteamAPI_ISteamNetworkingSockets_ConnectP2P" (Object, *const Bytes<136>, c_int, c_int, *const c_void) -> u32;
    accept "SteamAPI_ISteamNetworkingSockets_AcceptConnection" (Object, u32) -> c_int;
    close "SteamAPI_ISteamNetworkingSockets_CloseConnection" (Object, u32, c_int, Text, bool) -> bool;
    lanes "SteamAPI_ISteamNetworkingSockets_ConfigureConnectionLanes" (Object, u32, c_int, *const c_int, *const u16) -> c_int;
    status "SteamAPI_ISteamNetworkingSockets_GetConnectionRealTimeStatus" (Object, u32, *mut Bytes<120>, c_int, *mut c_void) -> c_int;
    send "SteamAPI_ISteamNetworkingSockets_SendMessages" (Object, c_int, *const *mut u8, *mut i64);
    receive "SteamAPI_ISteamNetworkingSockets_ReceiveMessagesOnConnection" (Object, u32, *mut *mut u8, c_int) -> c_int;
    release_message "SteamAPI_SteamNetworkingMessage_t_Release" (*mut u8);
}

/// Room for one of Steam's structures, read by offset.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct Bytes<const N: usize>(pub [u8; N]);

impl<const N: usize> Bytes<N> {
    pub const ZERO: Bytes<N> = Bytes([0; N]);
}

/// Numbers in a structure; 0 when it is too short.
pub fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |x| u32::from_ne_bytes(x.try_into().unwrap()))
}
pub fn i32_at(b: &[u8], at: usize) -> i32 {
    u32_at(b, at) as i32
}
pub fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |x| u64::from_ne_bytes(x.try_into().unwrap()))
}

/// Where a 64 bit number stands that follows one of 32 bits or less at the start.
pub const WIDE: usize = if cfg!(windows) { 8 } else { 4 };

/// `SteamNetworkingIdentity` of a user: kind 16, size 8, then the id.
pub fn identity(user: u64) -> Bytes<136> {
    let mut b = Bytes::ZERO;
    b.0[..4].copy_from_slice(&16u32.to_ne_bytes());
    b.0[4..8].copy_from_slice(&8u32.to_ne_bytes());
    b.0[8..16].copy_from_slice(&user.to_ne_bytes());
    b
}
/// The user of an identity, or 0 when it is something else, such as an address.
pub fn user_of(identity: &[u8]) -> u64 {
    if u32_at(identity, 0) == 16 { u64_at(identity, 8) } else { 0 }
}
