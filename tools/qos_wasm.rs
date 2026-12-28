//! Narrow WASM ABI for one local import. The caller creates a fresh instance per file.
use foxforge::Decision;
use std::cell::RefCell;

#[path = "../src/qos.rs"]
mod qos;
#[path = "../src/rules.rs"]
mod rules;

fn exit_status(decision: Decision) -> u8 {
    match decision {
        Decision::ReviewRequired => 0,
        Decision::Blocked => 1,
        Decision::Hold => 2,
    }
}

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn reserve_input(size: usize) -> usize {
    BUFFER.with_borrow_mut(|buf| {
        buf.clear();
        if size == 0 || size > qos::MERAKI_LIMIT {
            return 0;
        }
        buf.resize(size, 0);
        buf.as_mut_ptr() as usize
    })
}

#[no_mangle]
pub extern "C" fn assess_input(mode: u32) -> usize {
    BUFFER.with_borrow_mut(|buf| {
        let Ok(raw) = std::str::from_utf8(buf) else {
            return 0;
        };
        let result = match mode {
            1 => qos::evaluate("meraki", raw),
            2 => qos::evaluate("assess", raw),
            3 => qos::evaluate("calls", raw),
            4 => rules::audit(raw),
            _ => return 0,
        };
        let Ok((summary, _)) = result else {
            return 0;
        };
        *buf = summary.into_bytes();
        buf.len()
    })
}

#[no_mangle]
pub extern "C" fn output_address() -> usize {
    BUFFER.with_borrow(|buf| buf.as_ptr() as usize)
}
