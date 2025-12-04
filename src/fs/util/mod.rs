use alloc::sync::Arc;

use crate::fs::{FileLike, Inode};
use core::any::Any;

use core::sync::atomic::{AtomicUsize, Ordering};

pub struct FileInode {
    inode: Arc<dyn Inode>,
    offset: AtomicUsize,
}

impl FileInode {
    pub fn new(inode: Arc<dyn Inode>) -> Self {
        Self {
            inode,
            offset: AtomicUsize::new(0),
        }
    }

    pub fn inode(&self) -> Arc<dyn Inode> {
        self.inode.clone()
    }
}

impl FileLike for FileInode {
    fn read(&self, mut writer: ostd::mm::VmWriter) -> crate::error::Result<usize> {
        let off = self.offset.load(Ordering::Relaxed);
        let len = self.inode.read_at(off, writer)?;
        self.offset.fetch_add(len, Ordering::Relaxed);
        Ok(len)
    }

    fn write(&self, mut reader: ostd::mm::VmReader) -> crate::error::Result<usize> {
        let off = self.offset.load(Ordering::Relaxed);
        let len = self.inode.write_at(off, reader)?;
        self.offset.fetch_add(len, Ordering::Relaxed);
        Ok(len)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
