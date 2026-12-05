//! A zero-initialised `u32` buffer backed by 2 MiB-aligned memory that asks
//! the kernel for transparent huge pages (Linux `madvise(MADV_HUGEPAGE)`).
//!
//! The inverse-BWT walk is a dependent pointer chase over a table of up to
//! 3.6 MB. With 4 KiB pages nearly every step is also a TLB miss; with 2 MiB
//! pages the whole table is a couple of TLB entries (measured: the walk runs
//! ~30% faster). 7-Zip's source carries the same advice in `BigAlloc`
//! (`C/Alloc.c`, posix_memalign builds), though the 7zz 23.01/25.01
//! linux-arm64 binaries measured for STATUS.md end up with no huge pages. On
//! kernels with THP set to `never` (or other OSes) the advice is a no-op and
//! this is an ordinary aligned allocation.

use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
use std::ptr::NonNull;

const HUGE: usize = 2 << 20;

pub(crate) struct HugeBuf {
    ptr: NonNull<u32>,
    len: usize,
    layout: Option<Layout>,
}

#[cfg(target_os = "linux")]
extern "C" {
    fn madvise(addr: *mut std::ffi::c_void, len: usize, advice: std::ffi::c_int)
        -> std::ffi::c_int;
}

impl HugeBuf {
    pub(crate) fn new(len: usize) -> Self {
        let bytes = len.checked_mul(4).expect("HugeBuf size overflow");
        if bytes == 0 {
            return Self {
                ptr: NonNull::dangling(),
                len: 0,
                layout: None,
            };
        }
        // Small tables (short streams) gain nothing from huge pages and
        // should not pay for a 2 MiB allocation.
        let huge = bytes >= HUGE / 2;
        let (size, align) = if huge {
            (bytes.div_ceil(HUGE) * HUGE, HUGE)
        } else {
            (bytes, 64)
        };
        let layout = Layout::from_size_align(size, align).expect("HugeBuf layout");
        // SAFETY: `layout` has non-zero size.
        let raw = unsafe { alloc(layout) };
        let Some(ptr) = NonNull::new(raw.cast::<u32>()) else {
            handle_alloc_error(layout)
        };
        #[cfg(target_os = "linux")]
        if huge {
            const MADV_HUGEPAGE: std::ffi::c_int = 14;
            // SAFETY: `raw` is the start of a live allocation of `size`
            // bytes, aligned to 2 MiB; madvise only changes paging policy.
            // Failure (e.g. THP disabled) is harmless and ignored.
            unsafe {
                madvise(raw.cast(), size, MADV_HUGEPAGE);
            }
        }
        // Touch after advising so first-touch faults map huge pages.
        // SAFETY: `raw` is valid for `size` bytes of writes.
        unsafe { raw.write_bytes(0, size) };
        Self {
            ptr,
            len,
            layout: Some(layout),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn as_mut_slice(&mut self) -> &mut [u32] {
        // SAFETY: `ptr` is valid, aligned and initialised for `len` u32s (or
        // dangling with `len == 0`), and `&mut self` makes the borrow unique.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for HugeBuf {
    fn drop(&mut self) {
        if let Some(layout) = self.layout {
            // SAFETY: allocated in `new` with exactly this layout.
            unsafe { dealloc(self.ptr.as_ptr().cast(), layout) };
        }
    }
}

// SAFETY: HugeBuf uniquely owns its allocation, like Vec<u32>.
unsafe impl Send for HugeBuf {}
// SAFETY: shared access hands out no interior mutability.
unsafe impl Sync for HugeBuf {}
