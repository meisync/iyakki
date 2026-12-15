//! The mobile client's shared core for a web view (EXPERIMENTAL; plan: docs/development/MOBILE-CLIENT-PLAN.md section 3).
//!
//! The app's page (in the Android shell's web view today; any web view or browser later) loads this module and calls the `im_*`
//! functions; [`calls`] holds the same functions as plain Rust, and the tests call those. There is no wasm-bindgen and the module has
//! no imports: the page writes bytes into the module's memory ([`im_alloc`]), calls a function, reads the answer at [`im_result`] /
//! [`im_result_len`] and frees its own block ([`im_free`]). One answer is kept at a time.
//!
//! The functions are `unsafe extern "C"` only because they take addresses inside the module's own memory; each one builds a slice of
//! exactly the length it was given and nothing else.
//!
//! Build: `sh dist/mobile/build-core.sh` (needs `rustup target add wasm32-unknown-unknown`).
pub mod calls;
pub mod home;

use iyakki_mobile_proto::qrparts::Assembler;
use std::cell::RefCell;

struct World {
    result: Vec<u8>,
    parts: Assembler,
    /// The phone's own Home, once the page opened it (F-MOB-42).
    home: Option<home::PhoneHome>,
}

thread_local! {
    // a web view runs the module on one thread; a thread-local keeps the native tests apart from each other
    static WORLD: RefCell<World> = RefCell::new(World { result: Vec::new(), parts: Assembler::new(), home: None });
}

fn answer(bytes: Vec<u8>) -> usize {
    WORLD.with(|w| {
        let mut w = w.borrow_mut();
        w.result = bytes;
        w.result.len()
    })
}

/// # Safety
/// `ptr` must be null or the start of `len` readable bytes (a block of [`im_alloc`]).
unsafe fn bytes_at<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the caller promises `len` readable bytes at `ptr`
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

/// A block of `len` bytes for the page to write into.
#[no_mangle]
pub extern "C" fn im_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` must come from `im_alloc(len)` with the same `len`, and not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn im_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: the caller promises it is a block of `im_alloc(len)`
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

/// Where the last answer is ([`im_result_len`] bytes), valid until the next call.
#[no_mangle]
pub extern "C" fn im_result() -> *const u8 {
    WORLD.with(|w| w.borrow().result.as_ptr())
}

#[no_mangle]
pub extern "C" fn im_result_len() -> usize {
    WORLD.with(|w| w.borrow().result.len())
}

/// [`calls::qr_make`]. Gives the length of the answer.
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_qr_make(ptr: *const u8, len: usize) -> usize {
    answer(calls::qr_make(unsafe { bytes_at(ptr, len) }))
}

/// [`calls::qr_diag`]: the diagnosis line of the last reading. Gives the length of the answer.
#[no_mangle]
pub extern "C" fn im_qr_diag() -> usize {
    answer(calls::qr_diag().into_bytes())
}

/// [`calls::qr_scan_rgba`]. Gives the length of the answer (0: no code in the picture).
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_qr_scan_rgba(w: usize, h: usize, ptr: *const u8, len: usize) -> usize {
    answer(calls::qr_scan_rgba(w, h, unsafe { bytes_at(ptr, len) }))
}

/// [`calls::offer_check`]; `now` in seconds since 1970 (a float, as the page has it), the remembered key as hex text or nothing.
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_offer_check(ptr: *const u8, len: usize, now: f64, known: *const u8, known_len: usize) -> usize {
    let known = std::str::from_utf8(unsafe { bytes_at(known, known_len) }).unwrap_or("?");
    let now = if now.is_finite() && now > 0.0 { now as u64 } else { 0 };
    answer(calls::offer_check(unsafe { bytes_at(ptr, len) }, now, known).into_bytes())
}

/// [`calls::link_check`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_link_check(ptr: *const u8, len: usize) -> usize {
    answer(calls::link_check(unsafe { bytes_at(ptr, len) }).into_bytes())
}

/// [`calls::route_choose`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_route_choose(ptr: *const u8, len: usize) -> usize {
    let text = std::str::from_utf8(unsafe { bytes_at(ptr, len) }).unwrap_or("");
    answer(calls::route_choose(text).into_bytes())
}

/// [`calls::vpn_use`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_vpn_use(ptr: *const u8, len: usize) -> usize {
    let text = std::str::from_utf8(unsafe { bytes_at(ptr, len) }).unwrap_or("");
    answer(calls::vpn_use(text).into_bytes())
}

/// [`calls::parts_split`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_parts_split(id: u32, kind: u32, ptr: *const u8, len: usize) -> usize {
    answer(calls::parts_split(id, kind.min(255) as u8, unsafe { bytes_at(ptr, len) }))
}

/// [`calls::parts_push`] on the module's one collector.
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_parts_push(ptr: *const u8, len: usize) -> usize {
    let scanned = unsafe { bytes_at(ptr, len) };
    let out = WORLD.with(|w| calls::parts_push(&mut w.borrow_mut().parts, scanned));
    answer(out)
}

/// Forget the parts collected so far.
#[no_mangle]
pub extern "C" fn im_parts_reset() {
    WORLD.with(|w| w.borrow_mut().parts.reset());
}

/// # Safety
/// See [`bytes_at`].
unsafe fn text_at<'a>(ptr: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(unsafe { bytes_at(ptr, len) }).unwrap_or("")
}

/// [`calls::manual_check`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_manual_check(ptr: *const u8, len: usize) -> usize {
    answer(calls::manual_check(unsafe { text_at(ptr, len) }).into_bytes())
}

/// [`calls::pin_show`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_pin_show(ptr: *const u8, len: usize) -> usize {
    answer(calls::pin_show(unsafe { text_at(ptr, len) }).into_bytes())
}

/// [`calls::vpn_inspect`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_vpn_inspect(ptr: *const u8, len: usize) -> usize {
    answer(calls::vpn_inspect(unsafe { bytes_at(ptr, len) }).into_bytes())
}

/// [`calls::station_check`].
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_station_check(ptr: *const u8, len: usize) -> usize {
    answer(calls::station_check(unsafe { text_at(ptr, len) }).into_bytes())
}

// ---------------------------------------------------------------------------------------------------------------- the phone's own Home (F-MOB-42)

/// Open the phone's own Home ([`home::PhoneHome::new`]) for a pane of `w` by `h` units at the text size `text` (1 to 3); the block is what
/// the page knows ([`home::Spec`]). The answer is the first frame as display-list text.
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_home_open(ptr: *const u8, len: usize, w: f32, h: f32, text: f32) -> usize {
    let spec = unsafe { text_at(ptr, len) };
    let mut made = home::PhoneHome::new(spec, w, h, text);
    let frame = made.frame();
    WORLD.with(|world| world.borrow_mut().home = Some(made));
    answer(frame.into_bytes())
}

/// What the page knows changed ([`home::PhoneHome::set`]). The answer is the next frame; nothing when Home is not open.
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_home_set(ptr: *const u8, len: usize) -> usize {
    let spec = unsafe { text_at(ptr, len) };
    let frame = WORLD.with(|world| world.borrow_mut().home.as_mut().map(|h| { h.set(spec); h.frame() }));
    answer(frame.unwrap_or_default().into_bytes())
}

/// A batch of the SDK's input lines for Home ([`home::PhoneHome::input`]). The answer is the next frame, or `error ` and a sentence when
/// the batch could not be read (nothing was applied) or Home is not open.
/// # Safety
/// See [`bytes_at`].
#[no_mangle]
pub unsafe extern "C" fn im_home_input(ptr: *const u8, len: usize) -> usize {
    let batch = unsafe { text_at(ptr, len) };
    let out = WORLD.with(|world| match world.borrow_mut().home.as_mut() {
        Some(h) => h.input(batch).unwrap_or_else(|e| format!("error {e}")),
        None => "error Home is not open".to_string(),
    });
    answer(out.into_bytes())
}

/// What the person asked for on Home since the last call ([`home::PhoneHome::take`]): keys, one a line. Gives the length (0: nothing).
#[no_mangle]
pub extern "C" fn im_home_take() -> usize {
    let out = WORLD.with(|world| world.borrow_mut().home.as_mut().map(|h| h.take()).unwrap_or_default());
    answer(out.into_bytes())
}

/// 1 while Home's page is sliding in (the page then sends a heartbeat for each picture), else 0.
#[no_mangle]
pub extern "C" fn im_home_moving() -> u32 {
    WORLD.with(|world| world.borrow().home.as_ref().is_some_and(|h| h.moving())) as u32
}
