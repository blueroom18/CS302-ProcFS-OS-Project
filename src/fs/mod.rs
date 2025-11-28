mod file;
pub mod file_table;
pub mod pipe;
pub mod procfs;
pub mod ramfs;
pub mod util;

use crate::error::{Errno, Error, Result};
use core::{any::Any, time::Duration};

use alloc::{
    boxed::Box,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
pub use file::{FileLike, Stderr, Stdin, Stdout};
use ostd::mm::{VmReader, VmWriter};
use spin::Once;

pub static ROOT: Once<Box<dyn FileSystem>> = Once::new();

pub fn init() {
    ROOT.call_once(|| {
        let ramfs = ramfs::RamFS::new();
        let procfs = procfs::ProcFS::new();
        let root = RootFileSystem::new(ramfs.root_inode(), procfs.root_inode());
        Box::new(root) as Box<dyn FileSystem>
    });
}

pub trait FileSystem: Send + Sync {
    fn name(&self) -> &str;

    fn root_inode(&self) -> Arc<dyn Inode>;
}

pub trait Inode: Send + Sync + 'static {
    fn open(self: Arc<Self>, name: String) -> Arc<dyn Inode>;
    fn read_at(&self, offset: usize, writer: VmWriter) -> Result<usize>;
    fn write_at(&self, offset: usize, reader: VmReader) -> Result<usize>;
    fn metadata(&self) -> &InodeMeta;
    fn size(&self) -> usize;
    fn as_any(&self) -> &dyn Any;
}

pub struct InodeMeta {
    /// File size
    size: usize,
    /// Last access time
    atime: Duration,
    /// Last modification time
    mtime: Duration,
    /// Last status change time
    ctime: Duration,
}

struct RootFileSystem {
    root: Arc<VirtualRootInode>,
}

impl RootFileSystem {
    fn new(default_root: Arc<dyn Inode>, proc_root: Arc<dyn Inode>) -> Self {
        RootFileSystem {
            root: Arc::new(VirtualRootInode::new(default_root, proc_root)),
        }
    }
}

impl FileSystem for RootFileSystem {
    fn name(&self) -> &str {
        "rootfs"
    }

    fn root_inode(&self) -> Arc<dyn Inode> {
        self.root.clone()
    }
}

struct VirtualRootInode {
    default_root: Arc<dyn Inode>,
    proc_root: Arc<dyn Inode>,
    metadata: InodeMeta,
}

impl VirtualRootInode {
    fn new(default_root: Arc<dyn Inode>, proc_root: Arc<dyn Inode>) -> Self {
        VirtualRootInode {
            default_root,
            proc_root,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
        }
    }
}

impl Inode for VirtualRootInode {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn open(self: Arc<Self>, name: String) -> Arc<dyn Inode> {
        match normalize_path(&name) {
            None => self,
            Some(path) => {
                if path == "proc" {
                    self.proc_root.clone()
                } else if let Some(rest) = path.strip_prefix("proc/") {
                    if rest.is_empty() {
                        self.proc_root.clone()
                    } else {
                        self.proc_root.clone().open(rest.to_string())
                    }
                } else {
                    self.default_root.clone().open(path)
                }
            }
        }
    }

    fn read_at(&self, _offset: usize, _writer: VmWriter) -> Result<usize> {
        Err(Error::new(Errno::EISDIR))
    }

    fn write_at(&self, _offset: usize, _reader: VmReader) -> Result<usize> {
        Err(Error::new(Errno::EROFS))
    }

    fn metadata(&self) -> &InodeMeta {
        &self.metadata
    }

    fn size(&self) -> usize {
        0
    }
}

fn normalize_path(input: &str) -> Option<String> {
    let segments = input
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();

    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}
