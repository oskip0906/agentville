//! Native Linux ABI only. Unknown syscalls (including clone3 and io_uring)
//! return ENOSYS so libc can use the checked, older interfaces.
use libc::*;

#[rustfmt::skip]
const ALLOW: &[c_long] = &[
    SYS_execve, SYS_exit, SYS_exit_group, SYS_wait4, SYS_waitid,
    SYS_read, SYS_write, SYS_readv, SYS_writev, SYS_pread64, SYS_pwrite64,
    SYS_preadv, SYS_pwritev, SYS_lseek, SYS_openat, SYS_close, SYS_close_range,
    SYS_dup, SYS_dup3, SYS_pipe2, SYS_fstat, SYS_newfstatat, SYS_statx,
    SYS_statfs, SYS_fstatfs, SYS_getdents64, SYS_readlinkat, SYS_faccessat,
    SYS_faccessat2, SYS_getcwd, SYS_chdir, SYS_fchdir, SYS_umask,
    SYS_mkdirat, SYS_unlinkat, SYS_symlinkat, SYS_linkat, SYS_renameat,
    SYS_renameat2, SYS_fchmod, SYS_fchmodat, SYS_utimensat, SYS_truncate,
    SYS_ftruncate, SYS_fallocate, SYS_fsync, SYS_fdatasync, SYS_flock,
    SYS_sendfile, SYS_copy_file_range, SYS_splice, SYS_fcntl,
    SYS_brk, SYS_mmap, SYS_munmap, SYS_mprotect, SYS_mremap, SYS_madvise, SYS_msync,
    SYS_rt_sigaction, SYS_rt_sigprocmask, SYS_rt_sigreturn, SYS_rt_sigsuspend,
    SYS_rt_sigtimedwait, SYS_rt_sigpending, SYS_sigaltstack, SYS_kill, SYS_tgkill,
    SYS_getuid, SYS_getgid, SYS_geteuid, SYS_getegid, SYS_getresuid, SYS_getresgid,
    SYS_getgroups, SYS_getpid, SYS_getppid, SYS_gettid, SYS_getpgid, SYS_setpgid,
    SYS_getsid, SYS_setsid, SYS_set_tid_address, SYS_set_robust_list, SYS_rseq,
    SYS_futex, SYS_getrandom, SYS_clock_gettime, SYS_clock_getres, SYS_clock_nanosleep,
    SYS_nanosleep, SYS_gettimeofday, SYS_sched_yield, SYS_sched_getaffinity,
    SYS_sched_getparam, SYS_sched_getscheduler, SYS_getrusage, SYS_times,
    SYS_uname, SYS_sysinfo, SYS_prlimit64, SYS_getrlimit, SYS_getpriority,
    SYS_ppoll, SYS_pselect6, SYS_epoll_create1, SYS_epoll_ctl, SYS_epoll_pwait,
    SYS_epoll_pwait2, SYS_eventfd2, SYS_signalfd4, SYS_timerfd_create,
    SYS_timerfd_settime, SYS_timerfd_gettime, SYS_setitimer, SYS_getitimer,
    // Connected local socket pairs only (e.g. child process pipes in libuv).
    SYS_sendmsg, SYS_recvmsg, SYS_sendto, SYS_recvfrom,
    SYS_getsockname, SYS_getpeername, SYS_getsockopt, SYS_setsockopt, SYS_shutdown,
];

#[cfg(target_arch="x86_64")]
#[rustfmt::skip]
const LEGACY: &[c_long] = &[
    SYS_arch_prctl, SYS_fork, SYS_vfork, SYS_access, SYS_readlink, SYS_open,
    SYS_stat, SYS_lstat, SYS_getdents, SYS_dup2, SYS_pipe, SYS_poll, SYS_select,
    SYS_epoll_wait, SYS_time, SYS_getpgrp, SYS_mkdir, SYS_rmdir, SYS_unlink,
    SYS_link, SYS_symlink, SYS_rename, SYS_chmod, SYS_alarm, SYS_pause,
];

pub(super) fn filter() -> Vec<u8> {
    #[cfg(target_arch = "x86_64")]
    let (arch, legacy) = (0xc000003e, LEGACY);
    #[cfg(target_arch = "aarch64")]
    let (arch, legacy) = (0xc00000b7, &[][..]);
    let mut bytes = Vec::new();
    let mut emit = |op: u32, yes, no, value: u32| {
        bytes.extend((op as u16).to_ne_bytes());
        bytes.extend([yes, no]);
        bytes.extend(value.to_ne_bytes());
    };
    let load = BPF_LD | BPF_W | BPF_ABS;
    let eq = BPF_JMP | BPF_JEQ | BPF_K;
    let ret = BPF_RET | BPF_K;
    let deny = SECCOMP_RET_ERRNO | EPERM as u32;
    emit(load, 0, 0, 4); // seccomp_data.arch
    emit(eq, 1, 0, arch);
    emit(ret, 0, 0, SECCOMP_RET_KILL_PROCESS);
    emit(load, 0, 0, 0); // nr
    for &nr in ALLOW.iter().chain(legacy) {
        emit(eq, 0, 1, nr as u32);
        emit(ret, 0, 0, SECCOMP_RET_ALLOW);
    }
    // clone flags are the first argument on both supported ABIs.
    emit(eq, 0, 4, SYS_clone as u32);
    emit(load, 0, 0, 16);
    emit(
        BPF_JMP | BPF_JSET | BPF_K,
        0,
        1,
        (CLONE_NEWUSER
            | CLONE_NEWPID
            | CLONE_NEWNET
            | CLONE_NEWNS
            | CLONE_NEWUTS
            | CLONE_NEWIPC
            | CLONE_NEWCGROUP
            | CLONE_PTRACE
            | CLONE_UNTRACED) as u32,
    );
    emit(ret, 0, 0, deny);
    emit(ret, 0, 0, SECCOMP_RET_ALLOW);
    for (nr, offset, values) in [
        (SYS_socketpair, 16, &[AF_UNIX as u32][..]),
        (
            SYS_prctl,
            16,
            &[
                PR_GET_NAME as u32,
                PR_SET_NAME as u32,
                PR_GET_NO_NEW_PRIVS as u32,
                PR_GET_SECCOMP as u32,
            ][..],
        ),
        (
            SYS_ioctl,
            24,
            &[
                FIOCLEX as u32,
                FIONBIO as u32,
                FIONREAD as u32,
                TCGETS as u32,
                TIOCGWINSZ as u32,
            ][..],
        ),
    ] {
        emit(eq, 0, 2 + 2 * values.len() as u8, nr as u32);
        emit(load, 0, 0, offset);
        for &value in values {
            emit(eq, 0, 1, value);
            emit(ret, 0, 0, SECCOMP_RET_ALLOW);
        }
        emit(ret, 0, 0, deny);
    }
    emit(ret, 0, 0, SECCOMP_RET_ERRNO | ENOSYS as u32);
    bytes
}
