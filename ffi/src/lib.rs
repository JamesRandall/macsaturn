//! The C API: see include/saturn.h.
//!
//! A session isn't thread-safe: whoever has it uses it from one thread at a time.

use serde_json::{json, Value};
use saturn_core::console::Stop;
use saturn_core::inspect;
use saturn_core::rewind::THUMB;
use saturn_core::session::{lone_command, Session};
use std::ffi::{c_char, CStr, CString};
use std::slice;

fn string(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap().into_raw()
}
unsafe fn word(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}
unsafe fn bytes<'a>(p: *const u8, n: usize) -> &'a [u8] {
    if p.is_null() || n == 0 { &[] } else { unsafe { slice::from_raw_parts(p, n) } }
}
fn give(v: Vec<u8>, length: &mut usize) -> *mut u8 {
    *length = v.len();
    Box::into_raw(v.into_boxed_slice()) as *mut u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_new(bios: *const u8, length: usize, error: *mut *mut c_char) -> *mut Session {
    match Session::new(unsafe { bytes(bios, length) }) {
        Ok(s) => Box::into_raw(Box::new(s)),
        Err(e) => {
            if !error.is_null() {
                unsafe { *error = string(e) };
            }
            std::ptr::null_mut()
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_free(s: *mut Session) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) });
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_bytes_free(p: *mut u8, length: usize) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, length)) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn saturn_run(s: &mut Session, clocks: u64) -> i32 {
    match s.run(clocks) {
        Stop::Done => 0,
        Stop::Frame => 1,
        Stop::Debugger => 2,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn saturn_now(s: &Session) -> u64 {
    s.console.time()
}
#[unsafe(no_mangle)]
pub extern "C" fn saturn_refresh_rate(s: &Session) -> f64 {
    inspect::refresh_rate(&s.console)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_frame(s: &mut Session, width: *mut u32, height: *mut u32, number: *mut u64) -> *const u32 {
    let n = s.console.bus.frames;
    let (p, w, h) = s.picture();
    unsafe {
        (*width, *height, *number) = (w as u32, h as u32, n);
    }
    p.as_ptr()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_picture(s: &Session, what: *const c_char, arguments: *const c_char, width: &mut u32, height: &mut u32, length: &mut usize) -> *mut u8 {
    let a = serde_json::from_str(&unsafe { word(arguments) }).unwrap_or(Value::Null);
    match inspect::picture(&s.console, &unsafe { word(what) }, &a) {
        Ok((w, h, p)) => {
            (*width, *height) = (w as u32, h as u32);
            give(p.iter().flat_map(|p| p.to_le_bytes()).collect(), length)
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_audio(s: &mut Session, out: *mut i16, max: usize) -> usize {
    let o = &mut s.console.bus.scsp.out;
    let n = o.len().min(max / 2);
    unsafe { std::ptr::copy_nonoverlapping(o.as_ptr() as *const i16, out, n * 2) };
    o.clear();
    n * 2
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_input(s: &mut Session, port: u32, kind: u8, buttons: u16, sticks: *const u8, dx: i16, dy: i16) {
    let mut k = [128, 128, 0, 0];
    if !sticks.is_null() {
        k.copy_from_slice(unsafe { slice::from_raw_parts(sticks, 4) });
    }
    s.input(port as usize, kind, buttons, k, [dx, dy]);
}
#[unsafe(no_mangle)]
pub extern "C" fn saturn_drive(s: &Session) -> i32 {
    match s.console.bus.cd.status() {
        "seeking" | "busy" | "scanning" => 1,
        "playing" => if s.console.bus.cd.music.is_empty() { 2 } else { 3 },
        "open" => 4,
        "empty" => 5,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_command(s: *mut Session, name: *const c_char, arguments: *const c_char) -> *mut c_char {
    let (name, a) = unsafe { (word(name), serde_json::from_str(&word(arguments)).unwrap_or(Value::Null)) };
    let r = match unsafe { s.as_mut() } {
        Some(s) => s.command(&name, &a),
        None => lone_command(&name, &a),
    };
    string(match r {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"error": e}).to_string(),
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_peek(s: &Session, address: u32, out: *mut u8, length: usize) {
    if length > 0 {
        s.peek(address, unsafe { slice::from_raw_parts_mut(out, length) });
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_poke(s: &mut Session, address: u32, data: *const u8, length: usize) -> bool {
    s.write(address, unsafe { bytes(data, length) })
}

#[unsafe(no_mangle)]
pub extern "C" fn saturn_save_state(s: &mut Session, length: &mut usize) -> *mut u8 {
    give(s.console.save_state(), length)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_load_state(s: &mut Session, data: *const u8, length: usize) -> *mut c_char {
    match s.load_state(unsafe { bytes(data, length) }) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => string(e),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_insert_card(s: &mut Session, slot: u32, data: *const u8, length: usize) -> bool {
    s.insert_card(slot as usize, unsafe { bytes(data, length) }.to_vec())
}
#[unsafe(no_mangle)]
pub extern "C" fn saturn_card_writes(s: &Session, slot: u32) -> u64 {
    s.card_writes(slot as usize)
}
#[unsafe(no_mangle)]
pub extern "C" fn saturn_card(s: &Session, slot: u32, length: &mut usize) -> *mut u8 {
    match s.card(slot as usize) {
        Some(d) => give(d.to_vec(), length),
        None => {
            *length = 0;
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn saturn_thumbnail(s: &Session, index: usize, out: *mut u32) -> u64 {
    match s.rewind.snapshots.get(index) {
        Some(p) => {
            unsafe { std::ptr::copy_nonoverlapping(p.thumbnail.as_ptr(), out, THUMB.0 * THUMB.1) };
            p.at
        }
        None => 0,
    }
}
