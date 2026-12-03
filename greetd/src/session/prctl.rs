use nix::Result;

#[cfg(target_os = "linux")]
pub const PRCTL_SET_PDEATHSIG: i32 = 1;

#[allow(non_camel_case_types)]
pub enum PrctlOption {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    SET_PDEATHSIG(i32),
}

#[cfg(target_os = "linux")]
pub fn prctl(option: PrctlOption) -> Result<()> {
    nix::errno::Errno::result(match option {
        PrctlOption::SET_PDEATHSIG(sig) => unsafe {
            libc::prctl(PRCTL_SET_PDEATHSIG, sig, 0, 0, 0)
        },
    })
    .map(drop)
}

/// There is no parent-death signal outside Linux. On illumos the session
/// command is expected to run in a process contract that ends its members
/// (`ctrun -o noorphan`), which covers the same case.
#[cfg(not(target_os = "linux"))]
pub fn prctl(option: PrctlOption) -> Result<()> {
    match option {
        PrctlOption::SET_PDEATHSIG(_) => Ok(()),
    }
}
