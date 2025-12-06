use alloc::sync::Arc;
use ostd::mm::Vaddr;

use crate::error::{Errno, Error, Result};
use crate::fs::procfs::ProcDirHandle;
use crate::process::Process;
use crate::syscall::SyscallReturn;

pub fn sys_getdents64(
    fd: i32,
    dirp_addr: Vaddr,
    count: usize,
    current_process: &Arc<Process>,
) -> Result<SyscallReturn> {
    if count == 0 {
        return Ok(SyscallReturn(0));
    }

    let writer = current_process
        .memory_space()
        .vm_space()
        .writer(dirp_addr, count)
        .map_err(|_| Error::new(Errno::EFAULT))?;

    // Clone file Arc while holding file_table lock, then drop the lock
    let file = {
        let table = current_process.file_table();
        let entry = table.get(fd).ok_or(Error::new(Errno::EBADF))?;
        entry.file().clone()
    };

    if let Some(dir_handle) = file.as_any().downcast_ref::<ProcDirHandle>() {
        let written = dir_handle.write_dirents(writer)?;
        Ok(SyscallReturn(written as _))
    } else {
        Err(Error::new(Errno::ENOTDIR))
    }
}
