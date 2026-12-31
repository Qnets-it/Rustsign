//! Asks the system's smart card service (pcscd) what the card drivers do not tell.
use std::{
    ffi::{CStr, c_char, c_int, c_long, c_ulong, c_void},
    mem, ptr,
};

const RTLD_NOW: c_int = 2;
const SCOPE_SYSTEM: c_ulong = 2;
const STATE_MUTE: c_ulong = 0x200;

/// `SCARD_READERSTATE` of pcsc-lite.
#[repr(C)]
struct ReaderState {
    reader: *const c_char,
    user_data: *const c_void,
    current: c_ulong,
    event: c_ulong,
    atr_size: c_ulong,
    atr: [u8; 33],
}

type Establish = unsafe extern "C" fn(c_ulong, *const c_void, *const c_void, *mut c_long) -> c_long;
type ListReaders = unsafe extern "C" fn(c_long, *const c_char, *mut c_char, *mut c_ulong) -> c_long;
type GetStatusChange = unsafe extern "C" fn(c_long, c_ulong, *mut ReaderState, c_ulong) -> c_long;
type Release = unsafe extern "C" fn(c_long) -> c_long;

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(library: *mut c_void) -> c_int;
}

/// Whether a reader holds a card that does not answer: upside down, broken, or too much for the reader.
pub fn has_silent_card() -> bool {
    has_silent_card_in(c"libpcsclite.so.1")
}

/// Opens the library only now, as it must be the system's own and may be missing. `false` if it is.
pub fn has_silent_card_in(library: &CStr) -> bool {
    unsafe {
        let library = dlopen(library.as_ptr(), RTLD_NOW);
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
        let list: ListReaders = mem::transmute(symbol(c"SCardListReaders")?);
        let status: GetStatusChange = mem::transmute(symbol(c"SCardGetStatusChange")?);
        let release: Release = mem::transmute(symbol(c"SCardReleaseContext")?);

        let mut context = 0;
        if establish(SCOPE_SYSTEM, ptr::null(), ptr::null(), &mut context) != 0 {
            return None;
        }
        // Names that each end in a zero, then an empty one. Longer lists than this are an error.
        let mut names = [0u8; 4096];
        let mut size = names.len() as c_ulong;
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
                        atr: [0; 33],
                    };
                    status(context, 0, &mut state, 1) == 0 && state.event & STATE_MUTE != 0
                })
        });
        release(context);
        silent
    }
}
