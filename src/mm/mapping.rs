use alloc::string::String;
use ostd::mm::{PAGE_SIZE, PageFlags, Segment, Vaddr};

#[derive(Debug)]
pub struct VmMapping {
    base_vaddr: Vaddr,
    /// Mapping page count with PAGE_SIZE as unit.
    pages: usize,
    frames: Option<Segment<()>>,
    perms: PageFlags,
    offset: u64,
    dev_major: u32,
    dev_minor: u32,
    inode: u64,
    pathname: Option<String>,
    loaded_bytes: usize,
}

impl VmMapping {
    pub fn new(base_vaddr: Vaddr, pages: usize, perms: PageFlags) -> Self {
        Self {
            base_vaddr,
            pages,
            frames: None,
            perms,
            offset: 0,
            dev_major: 0,
            dev_minor: 0,
            inode: 0,
            pathname: None,
            loaded_bytes: 0,
        }
    }

    pub fn with_backing(
        mut self,
        offset: u64,
        dev_major: u32,
        dev_minor: u32,
        inode: u64,
        pathname: Option<String>,
        loaded_bytes: usize,
    ) -> Self {
        self.offset = offset;
        self.dev_major = dev_major;
        self.dev_minor = dev_minor;
        self.inode = inode;
        self.pathname = pathname;
        self.loaded_bytes = loaded_bytes;
        self
    }

    pub fn set_pathname<S: Into<String>>(&mut self, name: S) {
        self.pathname = Some(name.into());
    }

    pub fn set_frames(&mut self, frames: Segment<()>) {
        self.frames = Some(frames);
    }

    pub fn base_vaddr(&self) -> Vaddr {
        self.base_vaddr
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    pub fn perms(&self) -> PageFlags {
        self.perms
    }

    pub fn frames(&self) -> &Segment<()> {
        self.frames.as_ref().unwrap()
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    pub fn dev_major(&self) -> u32 {
        self.dev_major
    }

    pub fn dev_minor(&self) -> u32 {
        self.dev_minor
    }

    pub fn inode(&self) -> u64 {
        self.inode
    }

    pub fn pathname(&self) -> Option<&String> {
        self.pathname.as_ref()
    }

    pub fn loaded_bytes(&self) -> usize {
        self.loaded_bytes
    }

    pub fn to_info(&self) -> MappingInfo {
        MappingInfo {
            start: self.base_vaddr,
            end: self.base_vaddr + self.pages * PAGE_SIZE,
            perms: self.perms,
            offset: self.offset,
            dev_major: self.dev_major,
            dev_minor: self.dev_minor,
            inode: self.inode,
            pathname: self.pathname.clone(),
            loaded_bytes: self.loaded_bytes,
        }
    }

    pub fn clone_without_frames(&self) -> Self {
        Self {
            base_vaddr: self.base_vaddr,
            pages: self.pages,
            frames: None,
            perms: self.perms,
            offset: self.offset,
            dev_major: self.dev_major,
            dev_minor: self.dev_minor,
            inode: self.inode,
            pathname: self.pathname.clone(),
            loaded_bytes: self.loaded_bytes,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MappingInfo {
    pub start: Vaddr,
    pub end: Vaddr,
    pub perms: PageFlags,
    pub offset: u64,
    pub dev_major: u32,
    pub dev_minor: u32,
    pub inode: u64,
    pub pathname: Option<String>,
    pub loaded_bytes: usize,
}
