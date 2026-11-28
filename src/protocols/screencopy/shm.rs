//! Audited SHM write boundary. Never create a Rust slice over client memory.
use smithay::{
    reexports::wayland_server::protocol::{wl_buffer::WlBuffer, wl_shm},
    wayland::shm::with_buffer_contents_mut,
};
pub fn compatible(buffer: &WlBuffer, width: i32, height: i32) -> bool {
    smithay::wayland::shm::with_buffer_contents(buffer, |_, len, data| {
        data.width == width
            && data.height == height
            && data.format == wl_shm::Format::Xrgb8888
            && layout(data.offset, data.width, data.height, data.stride, len).is_some()
    })
    .unwrap_or(false)
}
pub fn write(buffer: &WlBuffer, width: i32, height: i32, bytes: &[u8]) -> bool {
    with_buffer_contents_mut(buffer, |ptr, len, data| {
        let Some(size) = layout(data.offset, data.width, data.height, data.stride, len) else {
            return false;
        };
        if data.width != width
            || data.height != height
            || data.format != wl_shm::Format::Xrgb8888
            || bytes.len() != size
        {
            return false;
        }
        // SAFETY: layout checked nonnegative offset, exact packed stride, checked
        // multiplication/addition, and full containment in the mapped pool.
        // Smithay holds exclusive pool access and guards SIGBUS during this call.
        // The source is renderer-owned memory, not aliased client SHM.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.add(data.offset as usize), size);
        }
        true
    })
    .unwrap_or(false)
}
fn layout(offset: i32, width: i32, height: i32, stride: i32, len: usize) -> Option<usize> {
    if offset < 0 || width <= 0 || height <= 0 || width.checked_mul(4)? != stride {
        return None;
    }
    let size = (stride as usize).checked_mul(height as usize)?;
    if size > 64 * 1024 * 1024 || (offset as usize).checked_add(size)? > len {
        return None;
    }
    Some(size)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_bounds_and_overflow() {
        assert_eq!(layout(4, 2, 2, 8, 20), Some(16));
        for args in [
            (-1, 2, 2, 8, 20),
            (4, 2, 2, 8, 19),
            (0, i32::MAX, 2, 4, usize::MAX),
            (0, 2, 0, 8, 20),
            (0, 2, 2, 12, 40),
        ] {
            assert_eq!(layout(args.0, args.1, args.2, args.3, args.4), None);
        }
    }
}
