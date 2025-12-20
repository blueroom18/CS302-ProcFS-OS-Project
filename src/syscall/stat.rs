use alloc::{
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
use ostd::mm::{FallibleVmRead, Vaddr, VmWriter};

use crate::error::{Errno, Error, Result};
use crate::fs::procfs::{ProcDirHandle, ProcMetadata, procfs_metadata_from_inode};
use crate::fs::util::FileInode;
use crate::fs::{Inode, ROOT};
use crate::process::Process;
use crate::syscall::SyscallReturn;

const AT_FDCWD: i32 = -100;
const AT_EMPTY_PATH: i32 = 0x1000;
const MAX_PATH_LENGTH: usize = 256;
const DEFAULT_BLOCK_SIZE: u32 = 512;
const GENERIC_MODE: u32 = 0o100644;

pub fn sys_newfstatat(
    dirfd: i32,
    pathname_addr: Vaddr,
    statbuf_addr: Vaddr,
    flags: i32,
    current_process: &Arc<Process>,
) -> Result<SyscallReturn> {
    let path = read_user_path(current_process, pathname_addr)?;
    let inode = resolve_target_inode(dirfd, &path, flags, current_process)?;

    let metadata = if let Some(proc_meta) = procfs_metadata_from_inode(&inode) {
        StatMetadata::from(proc_meta)
    } else {
        StatMetadata::from_generic_inode(&inode)
    };

    write_stat_to_user(metadata, statbuf_addr, current_process)?;
    Ok(SyscallReturn(0))
}

fn read_user_path(current_process: &Arc<Process>, pathname_addr: Vaddr) -> Result<String> {
    let vm_space = current_process.memory_space().vm_space();
    let mut bytes = Vec::new();

    for offset in 0..MAX_PATH_LENGTH {
        let mut byte = [0u8; 1];
        vm_space
            .reader(pathname_addr + offset, 1)
            .map_err(|_| Error::new(Errno::EFAULT))?
            .read_fallible(&mut VmWriter::from(&mut byte as &mut [u8]))
            .map_err(|_| Error::new(Errno::EFAULT))?;

        if byte[0] == 0 {
            return String::from_utf8(bytes).map_err(|_| Error::new(Errno::EINVAL));
        }
        bytes.push(byte[0]);
    }

    Err(Error::new(Errno::ENAMETOOLONG))
}

fn resolve_target_inode(
    dirfd: i32,
    path: &str,
    flags: i32,
    current_process: &Arc<Process>,
) -> Result<Arc<dyn Inode>> {
    if path.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(Error::new(Errno::ENOENT));
        }
        return inode_from_any_fd(dirfd, current_process);
    }

    if path.starts_with('/') {
        let root = ROOT.get().unwrap().root_inode();
        return Ok(root.open(path.to_string()));
    }

    if dirfd == AT_FDCWD {
        let root = ROOT.get().unwrap().root_inode();
        return Ok(root.open(path.to_string()));
    }

    let base = inode_from_directory_fd(dirfd, current_process)?;
    Ok(base.open(path.to_string()))
}

fn inode_from_directory_fd(dirfd: i32, current_process: &Arc<Process>) -> Result<Arc<dyn Inode>> {
    if dirfd < 0 {
        if dirfd == AT_FDCWD {
            return Ok(ROOT.get().unwrap().root_inode());
        }
        return Err(Error::new(Errno::EBADF));
    }

    let maybe_inode = {
        let file_arc = {
            let file_table = current_process.file_table();
            let entry = file_table.get(dirfd).ok_or(Error::new(Errno::EBADF))?;
            entry.file().clone()
        };
        file_arc
            .as_any()
            .downcast_ref::<ProcDirHandle>()
            .map(|handle| handle.inode())
    };

    maybe_inode.ok_or_else(|| Error::new(Errno::ENOTDIR))
}

fn inode_from_any_fd(dirfd: i32, current_process: &Arc<Process>) -> Result<Arc<dyn Inode>> {
    if dirfd < 0 {
        if dirfd == AT_FDCWD {
            return Ok(ROOT.get().unwrap().root_inode());
        }
        return Err(Error::new(Errno::EBADF));
    }

    let maybe_inode = {
        let file_arc = {
            let file_table = current_process.file_table();
            let entry = file_table.get(dirfd).ok_or(Error::new(Errno::EBADF))?;
            entry.file().clone()
        };
        if let Some(dir_handle) = file_arc.as_any().downcast_ref::<ProcDirHandle>() {
            Some(dir_handle.inode())
        } else if let Some(file_inode) = file_arc.as_any().downcast_ref::<FileInode>() {
            Some(file_inode.inode())
        } else {
            None
        }
    };

    maybe_inode.ok_or_else(|| Error::new(Errno::EBADF))
}

fn write_stat_to_user(
    metadata: StatMetadata,
    user_addr: Vaddr,
    current_process: &Arc<Process>,
) -> Result<()> {
    const STAT_SIZE: usize = core::mem::size_of::<UserStatLayout>();
    let mut writer = current_process
        .memory_space()
        .vm_space()
        .writer(user_addr, STAT_SIZE)
        .map_err(|_| Error::new(Errno::EFAULT))?;

    write_u64(&mut writer, 0)?; // st_dev
    write_u64(&mut writer, metadata.inode)?;
    write_u32(&mut writer, metadata.mode)?;
    write_u32(&mut writer, metadata.nlink)?;
    write_u32(&mut writer, metadata.uid)?;
    write_u32(&mut writer, metadata.gid)?;
    write_u64(&mut writer, 0)?; // st_rdev
    write_u64(&mut writer, 0)?; // padding
    write_i64(&mut writer, metadata.size as i64)?;
    write_i64(&mut writer, metadata.block_size as i64)?;
    write_i64(&mut writer, metadata.blocks as i64)?;
    write_i64(&mut writer, metadata.atime as i64)?;
    write_i64(&mut writer, 0)?;
    write_i64(&mut writer, metadata.mtime as i64)?;
    write_i64(&mut writer, 0)?;
    write_i64(&mut writer, metadata.ctime as i64)?;
    write_i64(&mut writer, 0)?;
    write_i64(&mut writer, metadata.birthtime as i64)?;
    write_i64(&mut writer, 0)?;
    Ok(())
}

fn write_u64(writer: &mut VmWriter, value: u64) -> Result<()> {
    writer
        .write_val(&value)
        .map(|_| ())
        .map_err(|_| Error::new(Errno::EFAULT))
}

fn write_u32(writer: &mut VmWriter, value: u32) -> Result<()> {
    writer
        .write_val(&value)
        .map(|_| ())
        .map_err(|_| Error::new(Errno::EFAULT))
}

fn write_i64(writer: &mut VmWriter, value: i64) -> Result<()> {
    writer
        .write_val(&value)
        .map(|_| ())
        .map_err(|_| Error::new(Errno::EFAULT))
}

#[derive(Clone, Copy)]
struct StatMetadata {
    inode: u64,
    mode: u32,
    nlink: u32,
    uid: u32,
    gid: u32,
    size: u64,
    block_size: u32,
    blocks: u64,
    atime: u64,
    mtime: u64,
    ctime: u64,
    birthtime: u64,
}

impl From<ProcMetadata> for StatMetadata {
    fn from(meta: ProcMetadata) -> Self {
        StatMetadata {
            inode: meta.inode,
            mode: meta.mode,
            nlink: meta.nlink,
            uid: meta.uid,
            gid: meta.gid,
            size: meta.size,
            block_size: meta.block_size,
            blocks: meta.blocks,
            atime: meta.atime,
            mtime: meta.mtime,
            ctime: meta.ctime,
            birthtime: meta.birthtime,
        }
    }
}

impl StatMetadata {
    fn from_generic_inode(inode: &Arc<dyn Inode>) -> Self {
        let size = inode.size() as u64;
        StatMetadata {
            inode: 0,
            mode: GENERIC_MODE,
            nlink: 1,
            uid: 0,
            gid: 0,
            size,
            block_size: DEFAULT_BLOCK_SIZE,
            blocks: calc_blocks(size, DEFAULT_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
            birthtime: 0,
        }
    }
}

fn calc_blocks(size: u64, block_size: u32) -> u64 {
    if block_size == 0 {
        return 0;
    }
    if size == 0 {
        0
    } else {
        (size + (block_size as u64 - 1)) / block_size as u64
    }
}

#[repr(C)]
struct UserStatLayout {
    st_dev: u64,
    st_ino: u64,
    st_mode: u32,
    st_nlink: u32,
    st_uid: u32,
    st_gid: u32,
    st_rdev: u64,
    __pad1: u64,
    st_size: i64,
    st_blksize: i64,
    st_blocks: i64,
    st_atime_sec: i64,
    st_atime_nsec: i64,
    st_mtime_sec: i64,
    st_mtime_nsec: i64,
    st_ctime_sec: i64,
    st_ctime_nsec: i64,
    st_birthtime_sec: i64,
    st_birthtime_nsec: i64,
}
