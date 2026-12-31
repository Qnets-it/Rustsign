//! Asks the system's smart card service (pcscd on Linux) what the card drivers do not tell.
use std::{
    ffi::{CStr, c_char, c_void},
    mem, ptr,
};

const SCOPE_SYSTEM: Dword = 2;
const STATE_MUTE: Dword = 0x200;

#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{CStr, c_long, c_ulong};
    pub type Dword = c_ulong;
    pub type Long = c_long;
    pub type Handle = c_long;
    pub const ATR: usize = 33;
    pub const LIBRARY: &CStr = c"libpcsclite.so.1";
    pub const LIST_READERS: &CStr = c"SCardListReaders";
    pub const GET_STATUS_CHANGE: &CStr = c"SCardGetStatusChange";
}
#[cfg(target_os = "macos")]
mod system {
    use std::ffi::CStr;
    pub type Dword = u32;
    pub type Long = i32;
    pub type Handle = i32;
    pub const ATR: usize = 33;
    pub const LIBRARY: &CStr = c"/System/Library/Frameworks/PCSC.framework/PCSC";
    pub const LIST_READERS: &CStr = c"SCardListReaders";
    pub const GET_STATUS_CHANGE: &CStr = c"SCardGetStatusChange";
}
#[cfg(windows)]
mod system {
    use std::ffi::CStr;
    pub type Dword = u32;
    pub type Long = i32;
    pub type Handle = usize;
    pub const ATR: usize = 36;
    pub const LIBRARY: &CStr = c"winscard.dll";
    pub const LIST_READERS: &CStr = c"SCardListReadersA";
    pub const GET_STATUS_CHANGE: &CStr = c"SCardGetStatusChangeA";
}
use system::{ATR, Dword, Handle, Long};

/// `SCARD_READERSTATE`, which macOS packs.
#[cfg_attr(not(target_os = "macos"), repr(C))]
#[cfg_attr(target_os = "macos", repr(C, packed))]
struct ReaderState {
    reader: *const c_char,
    user_data: *const c_void,
    current: Dword,
    event: Dword,
    atr_size: Dword,
    atr: [u8; ATR],
}

type Establish = unsafe extern "C" fn(Dword, *const c_void, *const c_void, *mut Handle) -> Long;
type ListReaders = unsafe extern "C" fn(Handle, *const c_char, *mut c_char, *mut Dword) -> Long;
type GetStatusChange = unsafe extern "C" fn(Handle, Dword, *mut ReaderState, Dword) -> Long;
type Release = unsafe extern "C" fn(Handle) -> Long;

#[cfg(unix)]
mod library {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        pub fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        pub fn dlclose(library: *mut c_void) -> c_int;
    }
    pub unsafe fn open(file: *const c_char) -> *mut c_void {
        const RTLD_NOW: c_int = 2;
        unsafe { dlopen(file, RTLD_NOW) }
    }
}
#[cfg(windows)]
mod library {
    use std::ffi::{c_char, c_int, c_void};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "LoadLibraryA"]
        pub fn open(file: *const c_char) -> *mut c_void;
        #[link_name = "GetProcAddress"]
        pub fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        #[link_name = "FreeLibrary"]
        pub fn dlclose(library: *mut c_void) -> c_int;
    }
}
use library::{dlclose, dlsym};

/// Whether a reader holds a card that does not answer: upside down, broken, or too much for the reader.
pub fn has_silent_card() -> bool {
    has_silent_card_in(system::LIBRARY)
}

/// Opens the library only now, as it must be the system's own and may be missing. `false` if it is.
pub fn has_silent_card_in(library: &CStr) -> bool {
    unsafe {
        let library = library::open(library.as_ptr());
        if library.is_null() {
            return false;
        }
        let silent = ask(library).unwrap_or(false);
        dlclose(library);
        silent
    }
}

/// `None` if the service does not answer or has no readers.
unsafe fn ask(library: *mut c_void) -> Option<bool> {
    let symbol = |name: &CStr| {
        let found = unsafe { dlsym(library, name.as_ptr()) };
        (!found.is_null()).then_some(found)
    };
    unsafe {
        let establish: Establish = mem::transmute(symbol(c"SCardEstablishContext")?);
        let list: ListReaders = mem::transmute(symbol(system::LIST_READERS)?);
        let status: GetStatusChange = mem::transmute(symbol(system::GET_STATUS_CHANGE)?);
        let release: Release = mem::transmute(symbol(c"SCardReleaseContext")?);

        let mut context = 0;
        if establish(SCOPE_SYSTEM, ptr::null(), ptr::null(), &mut context) != 0 {
            return None;
        }
        // Names that each end in a zero, then an empty one. Longer lists than this are an error.
        let mut names = [0u8; 4096];
        let mut size = names.len() as Dword;
        let listed = list(context, ptr::null(), names.as_mut_ptr().cast(), &mut size) == 0;
        let silent = listed.then(|| {
            names
                .split_inclusive(|byte| *byte == 0)
                .take_while(|name| name.len() > 1)
                .any(|name| {
                    let mut state = ReaderState {
                        reader: name.as_ptr().cast(),
                        user_data: ptr::null(),
                        current: 0,
                        event: 0,
                        atr_size: 0,
                        atr: [0; ATR],
                    };
                    status(context, 0, &mut state, 1) == 0 && state.event & STATE_MUTE != 0
                })
        });
        release(context);
        silent
    }
}
