//! The Mobile view as a WebAssembly module for the computer's client page (EXPERIMENTAL, F-MOB-49): a small C-style interface over
//! [`crate::view::PhoneView`], no wasm-bindgen and no imports. The page writes a block with [`ma_alloc`], calls a function and reads the
//! answer at [`ma_result`] ([`ma_result_len`] bytes, valid until the next call). One view per module instance.
//!
//! The page's loop: `ma_open` (the first frame), then for every input `ma_input` (the next frame); after each of them `ma_take_out` (call
//! lines to send as `port_call`), and for every `port_answer` `ma_put`, then `ma_input` with a `tick` for the frame that shows it.

use crate::view::PhoneView;
use std::cell::RefCell;

struct World {
    result: Vec<u8>,
    view: Option<PhoneView>,
}

thread_local! {
    // a web view runs the module on one thread; a thread-local keeps native tests apart from each other
    static WORLD: RefCell<World> = const { RefCell::new(World { result: Vec::new(), view: None }) };
}

fn answer(bytes: Vec<u8>) -> usize {
    WORLD.with(|w| {
        let mut w = w.borrow_mut();
        w.result = bytes;
        w.result.len()
    })
}

/// # Safety
/// `ptr` must be null or the start of `len` readable bytes (a block of [`ma_alloc`]).
unsafe fn text_at<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    // SAFETY: the caller promises `len` readable bytes at `ptr`; bytes that are not UTF-8 are read as nothing
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) }).unwrap_or("")
}

fn with_view<T: Default>(f: impl FnOnce(&mut PhoneView) -> T) -> T {
    WORLD.with(|w| w.borrow_mut().view.as_mut().map(f).unwrap_or_default())
}

/// A block of `len` bytes for the page to write into.
#[no_mangle]
pub extern "C" fn ma_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` must come from `ma_alloc(len)` with the same `len`, and not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn ma_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: the caller promises it is a block of `ma_alloc(len)`
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

/// Where the last answer is ([`ma_result_len`] bytes), valid until the next call.
#[no_mangle]
pub extern "C" fn ma_result() -> *const u8 {
    WORLD.with(|w| w.borrow().result.as_ptr())
}

#[no_mangle]
pub extern "C" fn ma_result_len() -> usize {
    WORLD.with(|w| w.borrow().result.len())
}

/// Open the view ([`PhoneView::new`]) for a pane of `w` by `h` units at the text size `text` (1 to 3). The block is three lines: the
/// computer's name, the scope words the computer said this device holds, the time for the bar; an optional fourth line `tiles` opens on the menu of the phone's tiles ([`PhoneView::with_tiles`], F-MOB-181, F-MOB-188). The answer is the first frame.
/// # Safety
/// See [`text_at`].
#[no_mangle]
pub unsafe extern "C" fn ma_open(ptr: *const u8, len: usize, w: f32, h: f32, text: f32) -> usize {
    let mut lines = unsafe { text_at(ptr, len) }.lines();
    let (title, scopes, clock) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""), lines.next().unwrap_or(""));
    let tiles = lines.next().map(|l| l.trim() == "tiles").unwrap_or(false);
    let mut made = if tiles { PhoneView::with_tiles(title, scopes, w, h, text) } else { PhoneView::new(title, scopes, w, h, text) };
    made.set_clock(clock);
    let frame = made.frame();
    WORLD.with(|world| world.borrow_mut().view = Some(made));
    answer(frame.into_bytes())
}

/// A batch of the SDK's input lines ([`PhoneView::input`]). The answer is the next frame, or `error ` and a sentence when the batch could
/// not be read (nothing was applied) or the view is not open.
/// # Safety
/// See [`text_at`].
#[no_mangle]
pub unsafe extern "C" fn ma_input(ptr: *const u8, len: usize) -> usize {
    let batch = unsafe { text_at(ptr, len) };
    let out = WORLD.with(|world| match world.borrow_mut().view.as_mut() {
        Some(v) => v.input(batch).unwrap_or_else(|e| format!("error {e}")),
        None => "error the view is not open".to_string(),
    });
    answer(out.into_bytes())
}

/// The time for the bar changed ([`PhoneView::set_clock`]). The answer is the next frame (nothing when the view is not open).
/// # Safety
/// See [`text_at`].
#[no_mangle]
pub unsafe extern "C" fn ma_clock(ptr: *const u8, len: usize) -> usize {
    let clock = unsafe { text_at(ptr, len) };
    answer(with_view(|v| { v.set_clock(clock); v.frame() }).into_bytes())
}

/// The call lines that wait to be sent to the computer, one a line ([`PhoneView::take_out`]). Gives the length (0: none).
#[no_mangle]
pub extern "C" fn ma_take_out() -> usize {
    answer(with_view(|v| v.take_out().join("\n")).into_bytes())
}

/// An answer of the computer: the text of a `port_answer` ([`PhoneView::put`]).
/// # Safety
/// See [`text_at`].
#[no_mangle]
pub unsafe extern "C" fn ma_put(ptr: *const u8, len: usize) {
    let text = unsafe { text_at(ptr, len) };
    with_view(|v| v.put(text));
}

/// The session ended ([`PhoneView::dropped`]).
#[no_mangle]
pub extern "C" fn ma_dropped() {
    with_view(|v| v.dropped());
}

/// The computer's sentences for the person's writes since the last call, one a line. Gives the length (0: none).
#[no_mangle]
pub extern "C" fn ma_take_said() -> usize {
    answer(with_view(|v| v.take_said().iter().map(|s| s.replace('\n', " ")).collect::<Vec<_>>().join("\n")).into_bytes())
}

/// What the person asked for that the page does, one key a line (`remote:`, `remote:FOLDER`, `app:leave`, `bar:settings`, `bar:sound`).
#[no_mangle]
pub extern "C" fn ma_take_asked() -> usize {
    answer(with_view(|v| v.take_asked().join("\n")).into_bytes())
}

/// Round trips answered so far.
#[no_mangle]
pub extern "C" fn ma_answered() -> u32 {
    with_view(|v| v.answered().min(u32::MAX as u64) as u32)
}
