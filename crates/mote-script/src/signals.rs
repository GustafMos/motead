//! .NET turns a null reference into an exception inside a signal handler, which runs on the stack
//! that the thread has for signals. Rust gives its threads one of 8 KB, or what the kernel asks
//! for. .NET used 10 KB of it on a processor with AVX-512, because both the kernel and .NET put all
//! registers there. Where that did not fit, the process died with signal 11. .NET keeps a stack
//! that it finds, so a thread gets a large one before it runs scripts.

#[cfg(unix)]
pub(crate) const SIZE: usize = 256 * 1024;

#[cfg(unix)]
pub(crate) fn make_room() {
    thread_local! { static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if DONE.replace(true) {
        return;
    }
    unsafe {
        let mut old: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut old) != 0 || old.ss_flags & libc::SS_DISABLE == 0 && old.ss_size >= SIZE {
            return;
        }
        // Never freed: a signal may arrive until the thread is gone, and few threads run scripts.
        let p = libc::mmap(std::ptr::null_mut(), SIZE, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0);
        if p != libc::MAP_FAILED {
            libc::sigaltstack(&libc::stack_t { ss_sp: p, ss_size: SIZE, ss_flags: 0 }, std::ptr::null_mut());
        }
    }
}
#[cfg(not(unix))]
pub(crate) fn make_room() {}
