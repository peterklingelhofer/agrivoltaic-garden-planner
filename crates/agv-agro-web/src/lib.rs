//! The crop science's browser boundary: one JSON call by name over `agv_agro::json`, as a plain C
//! ABI over `wasm32-unknown-unknown`, and no bindings generator. Built to `public/agv-agro.wasm`.
//!
//! A crate of its own so the crop science ships as a second file. The page's first paint waits on
//! the physics in `agv-web` and nothing else, and this file loads after that paint, beside the
//! catalog the crop science reads. The values here are nested structs with string enums, so they
//! cross as JSON through `agv_call`, where a field order for each would be a second schema to keep
//! in step with the first. `src/sim/rust-core.ts` does the whole of the JavaScript side

/// `agv_sim::WASM_ABI_VERSION`, which the page checks before it uses this core
#[no_mangle]
pub extern "C" fn agv_abi_version() -> u32 {
    agv_agro::WASM_ABI_VERSION
}

/// Byte scratch for the JSON boundary, the `u8` twin of `agv-web`'s `agv_alloc_f64`.
///
/// A `Vec` is leaked deliberately: JavaScript owns the buffer between calls, writes a call's name
/// or input into it, and gives it back through `agv_free_u8` with the same `len`, which rebuilds
/// the `Vec` at its full capacity and makes the free exact
#[no_mangle]
pub extern "C" fn agv_alloc_u8(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len);
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

/// # Safety
/// `pointer` must be one `agv_alloc_u8` or `agv_call` returned, with the length it was allocated
/// or answered with, freed once
#[no_mangle]
pub unsafe extern "C" fn agv_free_u8(pointer: *mut u8, len: usize) {
    if pointer.is_null() {
        return;
    }
    drop(Vec::from_raw_parts(pointer, 0, len));
}

/// One call into the crop science by name, JSON in and JSON out, answered by
/// `agv_agro::json::call` as an `{"ok": ...}` or `{"err": "..."}` envelope.
///
/// Ownership: the caller keeps the name and input buffers and frees them itself. The answer is a
/// fresh buffer leaked on purpose and sized exactly to the JSON. Its length goes to `out_len_ptr`,
/// and the caller copies the bytes out and gives the buffer back through `agv_free_u8` with that
/// length. A name or input that isn't UTF-8 is answered with an `err` envelope like any other
/// refusal, because a trap would read in the browser as a crash. A null pointer in writes nothing
/// and returns null.
///
/// # Safety
/// `name_ptr` must point at `name_len` readable bytes, `in_ptr` at `in_len`, and `out_len_ptr` at
/// four writable ones, which needn't be aligned
#[no_mangle]
pub unsafe extern "C" fn agv_call(
    name_ptr: *const u8,
    name_len: usize,
    in_ptr: *const u8,
    in_len: usize,
    out_len_ptr: *mut u32,
) -> *mut u8 {
    if name_ptr.is_null() || in_ptr.is_null() || out_len_ptr.is_null() {
        return std::ptr::null_mut();
    }
    let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len));
    let input = std::str::from_utf8(std::slice::from_raw_parts(in_ptr, in_len));
    let answer = match (name, input) {
        (Ok(name), Ok(input)) => agv_agro::json::call(name, input),
        (Err(_), _) => agv_agro::json::err("the call name isn't valid UTF-8"),
        (_, Err(_)) => agv_agro::json::err("the call input isn't valid UTF-8"),
    };
    // a boxed slice, because its allocation is exactly its length, which is the capacity
    // `agv_free_u8` rebuilds. A `String`'s spare capacity would make that free the wrong size
    let bytes = answer.into_bytes().into_boxed_slice();
    let Ok(len) = u32::try_from(bytes.len()) else {
        return std::ptr::null_mut();
    };
    // the slot comes from `agv_alloc_u8`, which promises one-byte alignment and no more
    out_len_ptr.write_unaligned(len);
    Box::into_raw(bytes).cast::<u8>()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `callJson` in `src/sim/rust-core.ts` does, from buffers this side allocates: copy the
    /// name and input in, call, read the length slot, copy the answer out, free all four
    fn call(name: &[u8], input: &[u8]) -> Option<String> {
        unsafe {
            let name_ptr = agv_alloc_u8(name.len());
            name_ptr.copy_from_nonoverlapping(name.as_ptr(), name.len());
            let in_ptr = agv_alloc_u8(input.len());
            in_ptr.copy_from_nonoverlapping(input.as_ptr(), input.len());
            let slot = agv_alloc_u8(4);
            let out = agv_call(name_ptr, name.len(), in_ptr, input.len(), slot.cast());
            let answer = if out.is_null() {
                None
            } else {
                let len = slot.cast::<u32>().read_unaligned() as usize;
                let text = String::from_utf8_lossy(std::slice::from_raw_parts(out, len));
                let text = text.into_owned();
                agv_free_u8(out, len);
                Some(text)
            };
            agv_free_u8(name_ptr, name.len());
            agv_free_u8(in_ptr, input.len());
            agv_free_u8(slot, 4);
            answer
        }
    }

    #[test]
    fn answers_a_call_in_an_ok_envelope() {
        let answer = call(
            b"laub_central_relative_yield",
            br#"{"group":"berries","groupNote":null,"rsr":0.3,"waterLimited":true}"#,
        );
        assert_eq!(answer.as_deref(), Some(r#"{"ok":1.161}"#));
    }

    #[test]
    fn refuses_bytes_that_arent_utf8_in_an_err_envelope() {
        assert_eq!(
            call(b"laub_curve", b"{\"group\":\"\xff\"}").as_deref(),
            Some(r#"{"err":"the call input isn't valid UTF-8"}"#)
        );
        assert_eq!(
            call(b"laub_\xc3", b"{}").as_deref(),
            Some(r#"{"err":"the call name isn't valid UTF-8"}"#)
        );
    }

    #[test]
    fn refuses_an_unknown_call_and_an_empty_input() {
        assert_eq!(
            call(b"", b"").as_deref(),
            Some(r#"{"err":"unknown call ``"}"#)
        );
        let empty = call(b"laub_curve", b"").unwrap_or_default();
        assert!(empty.starts_with(r#"{"err":"laub_curve: "#), "{empty}");
    }

    #[test]
    fn a_null_pointer_writes_nothing_and_returns_null() {
        let bytes = b"{}";
        let mut slot = [0xAB_u8; 4];
        let slot_ptr = slot.as_mut_ptr().cast::<u32>();
        unsafe {
            assert!(agv_call(std::ptr::null(), 0, bytes.as_ptr(), 2, slot_ptr).is_null());
            assert!(agv_call(bytes.as_ptr(), 2, std::ptr::null(), 0, slot_ptr).is_null());
            assert!(agv_call(bytes.as_ptr(), 2, bytes.as_ptr(), 2, std::ptr::null_mut()).is_null());
            agv_free_u8(std::ptr::null_mut(), 8);
        }
        assert_eq!(slot, [0xAB; 4]);
    }
}
