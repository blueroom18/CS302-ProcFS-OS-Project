use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    sync::Arc,
    vec,
    vec::Vec,
};
use core::sync::atomic::{AtomicU64, Ordering};
use core::{any::Any, cmp::min, time::Duration};
use osdk_frame_allocator::load_total_free_size;
use ostd::{
    boot::{boot_info, memory_region::MemoryRegionType},
    mm::{FallibleVmWrite, VmReader, VmWriter},
};
use spin::{Mutex, Once};

use crate::error::{Errno, Error, Result};
use crate::fs::{FileLike, FileSystem, Inode, InodeMeta};
use crate::process::Process;
use crate::process::current_process;

const PROC_DEFAULT_UID: u32 = 0;
const PROC_DEFAULT_GID: u32 = 0;
const PROC_BLOCK_SIZE: u32 = 512;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;

static NEXT_PROC_INODE: AtomicU64 = AtomicU64::new(1);

fn alloc_proc_inode() -> u64 {
    NEXT_PROC_INODE.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcMetadata {
    pub inode: u64,
    pub mode: u32,
    pub nlink: u32,
    pub uid: u32,
    pub gid: u32,
    pub size: u64,
    pub block_size: u32,
    pub blocks: u64,
    pub atime: u64,
    pub mtime: u64,
    pub ctime: u64,
}

pub struct ProcFS {
    root: Arc<ProcDynamicDirectoryInode>,
}

impl ProcFS {
    pub fn new() -> Self {
        let version_file: Arc<dyn Inode> = Arc::new(ProcVersionInode::new());
        let meminfo_file: Arc<dyn Inode> = Arc::new(ProcMeminfoInode::new());
        let not_found: Arc<dyn Inode> = Arc::new(ProcErrorInode::new(Errno::ENOENT));
        let self_dir: Arc<dyn Inode> = Arc::new(ProcSelfDirectoryInode::new(not_found.clone()));

        let static_entries = vec![
            ("version", version_file.clone()),
            ("meminfo", meminfo_file.clone()),
            ("self", self_dir.clone()),
        ];

        let root = Arc::new(ProcDynamicDirectoryInode::new(
            static_entries,
            not_found.clone(),
        ));
        ProcFS { root }
    }
}

impl FileSystem for ProcFS {
    fn name(&self) -> &str {
        "procfs"
    }
    fn root_inode(&self) -> Arc<dyn Inode> {
        self.root.clone()
    }
}

struct ProcMeminfoInode {
    metadata: InodeMeta,
    inode_id: u64,
}

impl ProcMeminfoInode {
    fn new() -> Self {
        ProcMeminfoInode {
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
        }
    }

    fn snapshot() -> String {
        let total_kb = total_memory_bytes() / 1024;
        let available_kb = load_total_free_size() / 1024;
        format!(
            "MemTotal:      {:>8} kB\nMemAvailable: {:>8} kB\n",
            total_kb, available_kb
        )
    }

    fn build_metadata(&self) -> ProcMetadata {
        let size = Self::snapshot().len() as u64;
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFREG | 0o444,
            nlink: 1,
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size,
            block_size: PROC_BLOCK_SIZE,
            blocks: calc_blocks(size, PROC_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcMeminfoInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let snapshot = Self::snapshot();
        let bytes = snapshot.as_bytes();
        if offset >= bytes.len() {
            return Ok(0);
        }
        let read_len = min(bytes.len() - offset, writer.avail());
        writer
            .write_fallible(&mut VmReader::from(&bytes[offset..offset + read_len]))
            .unwrap();
        Ok(read_len)
    }
    fn write_at(&self, _offset: usize, _reader: VmReader) -> Result<usize> {
        Err(Error::new(Errno::EROFS))
    }
    fn metadata(&self) -> &InodeMeta {
        &self.metadata
    }
    fn size(&self) -> usize {
        Self::snapshot().len()
    }
}

struct ProcVersionInode {
    metadata: InodeMeta,
    inode_id: u64,
}

impl ProcVersionInode {
    fn new() -> Self {
        ProcVersionInode {
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
        }
    }

    fn snapshot() -> String {
        let builder = option_env!("PROJECT_BUILDER")
            .or(option_env!("USER"))
            .unwrap_or("unknown-builder");
        let host = option_env!("PROJECT_BUILD_HOST")
            .or(option_env!("HOSTNAME"))
            .unwrap_or("unknown-host");
        let compiler = option_env!("PROJECT_COMPILER").unwrap_or("rustc 1.86.0-nightly");
        let linker = option_env!("PROJECT_LINKER").unwrap_or("ld.lld");
        let profile = option_env!("PROFILE").unwrap_or("release");
        let build_tag = option_env!("PROJECT_BUILD_TAG").unwrap_or("#1");
        let build_time = option_env!("PROJECT_BUILD_TIME").unwrap_or("unknown build time UTC");
        let toolchain = format!("{compiler}, {linker}");
        format!(
            "project-s-os version {version} ({builder}@{host}) ({toolchain} {profile} for {arch}) {build_tag} SMP PREEMPT_DYNAMIC {build_time}\n",
            version = env!("CARGO_PKG_VERSION"),
            builder = builder,
            host = host,
            toolchain = toolchain,
            profile = profile,
            arch = arch_tag(),
            build_tag = build_tag,
            build_time = build_time,
        )
    }
    fn build_metadata(&self) -> ProcMetadata {
        let size = Self::snapshot().len() as u64;
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFREG | 0o444,
            nlink: 1,
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size,
            block_size: PROC_BLOCK_SIZE,
            blocks: calc_blocks(size, PROC_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcVersionInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let snapshot = Self::snapshot();
        let bytes = snapshot.as_bytes();
        if offset >= bytes.len() {
            return Ok(0);
        }
        let read_len = min(bytes.len() - offset, writer.avail());
        writer
            .write_fallible(&mut VmReader::from(&bytes[offset..offset + read_len]))
            .unwrap();
        Ok(read_len)
    }
    fn write_at(&self, _offset: usize, _reader: VmReader) -> Result<usize> {
        Err(Error::new(Errno::EROFS))
    }
    fn metadata(&self) -> &InodeMeta {
        &self.metadata
    }
    fn size(&self) -> usize {
        Self::snapshot().len()
    }
}

pub struct ProcEnvironInode {
    pid: Option<usize>,
    metadata: InodeMeta,
    inode_id: u64,
}

impl ProcEnvironInode {
    pub fn new(pid: Option<usize>) -> Self {
        ProcEnvironInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
        }
    }

    fn get_environ_string(&self) -> Result<String> {
        if let Some(pid) = self.pid {
            if let Some(process) = Process::get_process(pid) {
                Ok(process.get_environ_string())
            } else {
                Err(Error::new(Errno::ENOENT))
            }
        } else {
            let process = current_process();
            Ok(process.get_environ_string())
        }
    }

    fn build_metadata(&self) -> ProcMetadata {
        let size = self.size() as u64;
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFREG | 0o444,
            nlink: 1,
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size,
            block_size: PROC_BLOCK_SIZE,
            blocks: calc_blocks(size, PROC_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcEnvironInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let environ_string = self.get_environ_string()?;
        let bytes = environ_string.as_bytes();
        if offset >= bytes.len() {
            return Ok(0);
        }
        let read_len = min(bytes.len() - offset, writer.avail());
        let start = offset;
        let end = offset + read_len;
        writer
            .write_fallible(&mut VmReader::from(&bytes[start..end]))
            .map_err(|_| Error::new(Errno::EFAULT))?;
        Ok(read_len)
    }
    fn write_at(&self, _offset: usize, _reader: VmReader) -> Result<usize> {
        Err(Error::new(Errno::EROFS))
    }
    fn metadata(&self) -> &InodeMeta {
        &self.metadata
    }
    fn size(&self) -> usize {
        match self.get_environ_string() {
            Ok(s) => s.len(),
            Err(_) => 0,
        }
    }
}

pub struct ProcPidDirectoryInode {
    pid: usize,
    entries: BTreeMap<&'static str, Arc<dyn Inode>>,
    metadata: InodeMeta,
    not_found: Arc<dyn Inode>,
    inode_id: u64,
}

impl ProcPidDirectoryInode {
    pub fn new(pid: usize, not_found: Arc<dyn Inode>) -> Self {
        let environ_file: Arc<dyn Inode> = Arc::new(ProcEnvironInode::new(Some(pid)));
        let mut entries = BTreeMap::new();
        entries.insert("environ", environ_file);
        ProcPidDirectoryInode {
            pid,
            entries,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            not_found,
            inode_id: alloc_proc_inode(),
        }
    }

    fn select_child(&self, name: &str) -> Arc<dyn Inode> {
        self.entries
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.not_found.clone())
    }

    fn list_entries(&self) -> Vec<ProcDirEntry> {
        self.entries
            .iter()
            .map(|(&name, inode)| {
                ProcDirEntry::new(name, dir_entry_type_from_inode(inode))
            })
            .collect()
    }

    fn build_metadata(&self) -> ProcMetadata {
        let entry_count = self.entries.len() as u32;
        let size = (entry_count as usize * core::mem::size_of::<ProcDirEntry>()) as u64;
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFDIR | 0o555,
            nlink: (2 + entry_count).max(2),
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size,
            block_size: PROC_BLOCK_SIZE,
            blocks: calc_blocks(size, PROC_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcPidDirectoryInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, name: String) -> Arc<dyn Inode> {
        match normalize_single_component(&name) {
            None => self,
            Some(component) => {
                if component.contains('/') {
                    self.not_found.clone()
                } else {
                    self.select_child(&component)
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

pub struct ProcSelfDirectoryInode {
    entries: BTreeMap<&'static str, Arc<dyn Inode>>,
    metadata: InodeMeta,
    not_found: Arc<dyn Inode>,
    inode_id: u64,
}

impl ProcSelfDirectoryInode {
    pub fn new(not_found: Arc<dyn Inode>) -> Self {
        let environ_file: Arc<dyn Inode> = Arc::new(ProcEnvironInode::new(None));
        let mut entries = BTreeMap::new();
        entries.insert("environ", environ_file);
        ProcSelfDirectoryInode {
            entries,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            not_found,
            inode_id: alloc_proc_inode(),
        }
    }
    fn select_child(&self, name: &str) -> Arc<dyn Inode> {
        self.entries
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.not_found.clone())
    }

    fn list_entries(&self) -> Vec<ProcDirEntry> {
        self.entries
            .iter()
            .map(|(&name, inode)| {
                ProcDirEntry::new(name, dir_entry_type_from_inode(inode))
            })
            .collect()
    }

    fn build_metadata(&self) -> ProcMetadata {
        let entry_count = self.entries.len() as u32;
        let size = (entry_count as usize * core::mem::size_of::<ProcDirEntry>()) as u64;
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFDIR | 0o555,
            nlink: (2 + entry_count).max(2),
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size,
            block_size: PROC_BLOCK_SIZE,
            blocks: calc_blocks(size, PROC_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcSelfDirectoryInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, name: String) -> Arc<dyn Inode> {
        if name.is_empty() {
            return self;
        }
        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() == 0 {
            return self;
        }
        let first_component = parts[0];
        let mut current = self.select_child(first_component);
        for &component in &parts[1..] {
            if component.is_empty() || component == "." {
                continue;
            }
            if component == ".." {
                return self.not_found.clone();
            }
            current = current.clone().open(component.to_string());
            if current.as_any().downcast_ref::<ProcErrorInode>().is_some() {
                return current;
            }
        }
        current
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

pub struct ProcDynamicDirectoryInode {
    static_entries: BTreeMap<&'static str, Arc<dyn Inode>>,
    pid_entries: Mutex<BTreeMap<usize, Arc<dyn Inode>>>,
    metadata: InodeMeta,
    not_found: Arc<dyn Inode>,
    inode_id: u64,
}

impl ProcDynamicDirectoryInode {
    fn new(static_entries: Vec<(&'static str, Arc<dyn Inode>)>, not_found: Arc<dyn Inode>) -> Self {
        let mut map = BTreeMap::new();
        for (name, inode) in static_entries {
            map.insert(name, inode);
        }
        ProcDynamicDirectoryInode {
            static_entries: map,
            pid_entries: Mutex::new(BTreeMap::new()),
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            not_found,
            inode_id: alloc_proc_inode(),
        }
    }

    fn get_or_create_pid_inode(&self, pid: usize) -> Option<Arc<dyn Inode>> {
        let mut cache = self.pid_entries.lock();
        if let Some(inode) = cache.get(&pid) {
            if Process::get_process(pid).is_some() {
                return Some(inode.clone());
            }
            cache.remove(&pid);
            return None;
        }

        if Process::get_process(pid).is_none() {
            return None;
        }

        let inode: Arc<dyn Inode> = Arc::new(ProcPidDirectoryInode::new(pid, self.not_found.clone()));
        cache.insert(pid, inode.clone());
        Some(inode)
    }

    fn select_child(&self, name: &str) -> Arc<dyn Inode> {
        if let Some(inode) = self.static_entries.get(name) {
            return inode.clone();
        }
        match name.parse::<usize>() {
            Ok(pid) => self
                .get_or_create_pid_inode(pid)
                .unwrap_or_else(|| self.not_found.clone()),
            Err(_) => self.not_found.clone(),
        }
    }

    fn list_entries(&self) -> Vec<ProcDirEntry> {
        let mut entries = Vec::new();
        for (&name, inode) in self.static_entries.iter() {
            entries.push(ProcDirEntry::new(
                name,
                dir_entry_type_from_inode(inode),
            ));
        }
        let processes = Process::all_processes();
        {
            let mut cache = self.pid_entries.lock();
            cache.retain(|pid, _| Process::get_process(*pid).is_some());
            for process in &processes {
                let pid = process.pid();
                if !cache.contains_key(&pid) {
                    let inode: Arc<dyn Inode> =
                        Arc::new(ProcPidDirectoryInode::new(pid, self.not_found.clone()));
                    cache.insert(pid, inode);
                }
            }
        }
        for process in processes {
            entries.push(ProcDirEntry::new(
                format!("{}", process.pid()),
                DirEntryType::Directory,
            ));
        }
        entries
    }

    fn build_metadata(&self) -> ProcMetadata {
        let entry_count = self.list_entries().len() as u32;
        let size = (entry_count as usize * core::mem::size_of::<ProcDirEntry>()) as u64;
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFDIR | 0o555,
            nlink: (2 + entry_count).max(2),
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size,
            block_size: PROC_BLOCK_SIZE,
            blocks: calc_blocks(size, PROC_BLOCK_SIZE),
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcDynamicDirectoryInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, name: String) -> Arc<dyn Inode> {
        if name.is_empty() {
            return self;
        }
        let parts: Vec<&str> = name.split('/').collect();
        if parts.is_empty() {
            return self.not_found.clone();
        }
        let first_component = parts[0];
        let mut current = self.select_child(first_component);
        if current.as_any().downcast_ref::<ProcErrorInode>().is_some() {
            return current;
        }
        for &component in &parts[1..] {
            if component.is_empty() || component == "." {
                continue;
            }
            if component == ".." {
                return self.not_found.clone();
            }
            current = current.clone().open(component.to_string());
            if current.as_any().downcast_ref::<ProcErrorInode>().is_some() {
                return current;
            }
        }
        current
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

struct ProcErrorInode {
    errno: Errno,
    metadata: InodeMeta,
    inode_id: u64,
}

impl ProcErrorInode {
    fn new(errno: Errno) -> Self {
        ProcErrorInode {
            errno,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
        }
    }

    fn build_metadata(&self) -> ProcMetadata {
        ProcMetadata {
            inode: self.inode_id,
            mode: S_IFREG | 0o000,
            nlink: 1,
            uid: PROC_DEFAULT_UID,
            gid: PROC_DEFAULT_GID,
            size: 0,
            block_size: PROC_BLOCK_SIZE,
            blocks: 0,
            atime: 0,
            mtime: 0,
            ctime: 0,
        }
    }
}

impl Inode for ProcErrorInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, _offset: usize, _writer: VmWriter) -> Result<usize> {
        Err(Error::new(self.errno))
    }
    fn write_at(&self, _offset: usize, _reader: VmReader) -> Result<usize> {
        Err(Error::new(self.errno))
    }
    fn metadata(&self) -> &InodeMeta {
        &self.metadata
    }
    fn size(&self) -> usize {
        0
    }
}

fn total_memory_bytes() -> usize {
    static TOTAL_MEMORY_BYTES: Once<usize> = Once::new();
    *TOTAL_MEMORY_BYTES.call_once(|| {
        boot_info()
            .memory_regions
            .iter()
            .filter(|region| region.typ() == MemoryRegionType::Usable)
            .map(|region| region.len())
            .sum()
    })
}

fn arch_tag() -> &'static str {
    #[cfg(target_arch = "riscv64")]
    {
        "riscv64"
    }
    #[cfg(not(target_arch = "riscv64"))]
    {
        "unknown-arch"
    }
}

#[allow(dead_code)]
fn visit_all_subnodes(inode: &Arc<dyn Inode>) -> Vec<ProcDirEntry> {
    if let Some(dynamic_dir) = inode.as_any().downcast_ref::<ProcDynamicDirectoryInode>() {
        return dynamic_dir.list_entries();
    }
    if let Some(pid_dir) = inode.as_any().downcast_ref::<ProcPidDirectoryInode>() {
        return pid_dir.list_entries();
    }
    if let Some(self_dir) = inode.as_any().downcast_ref::<ProcSelfDirectoryInode>() {
        return self_dir.list_entries();
    }
    Vec::new()
}

#[derive(Clone)]
struct ProcDirEntry {
    name: String,
    entry_type: DirEntryType,
}

impl ProcDirEntry {
    fn new(name: impl Into<String>, entry_type: DirEntryType) -> Self {
        ProcDirEntry {
            name: name.into(),
            entry_type,
        }
    }
}

#[derive(Copy, Clone)]
enum DirEntryType {
    Directory,
    Regular,
}

impl DirEntryType {
    fn as_dirent_type(self) -> u8 {
        match self {
            DirEntryType::Directory => 4,
            DirEntryType::Regular => 8,
        }
    }
}

fn align_up(value: usize, align: usize) -> usize {
    (value + (align - 1)) & !(align - 1)
}

fn dir_entry_type_from_inode(inode: &Arc<dyn Inode>) -> DirEntryType {
    if inode
        .as_any()
        .downcast_ref::<ProcDynamicDirectoryInode>()
        .is_some()
        || inode
            .as_any()
            .downcast_ref::<ProcPidDirectoryInode>()
            .is_some()
        || inode
            .as_any()
            .downcast_ref::<ProcSelfDirectoryInode>()
            .is_some()
    {
        DirEntryType::Directory
    } else {
        DirEntryType::Regular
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

pub struct ProcDirHandle {
    inode: Arc<dyn Inode>,
    entries: Vec<ProcDirEntry>,
    cursor: Mutex<usize>,
}

impl ProcDirHandle {
    pub fn try_new(inode: Arc<dyn Inode>) -> Option<Arc<Self>> {
        let is_directory = inode
            .as_any()
            .downcast_ref::<ProcDynamicDirectoryInode>()
            .is_some()
            || inode
                .as_any()
                .downcast_ref::<ProcPidDirectoryInode>()
                .is_some()
            || inode
                .as_any()
                .downcast_ref::<ProcSelfDirectoryInode>()
                .is_some();
        if !is_directory {
            return None;
        }
        let entries = visit_all_subnodes(&inode);
        Some(Arc::new(ProcDirHandle {
            inode,
            entries,
            cursor: Mutex::new(0),
        }))
    }

    pub fn inode(&self) -> Arc<dyn Inode> {
        self.inode.clone()
    }

    pub fn write_dirents(&self, mut writer: VmWriter) -> Result<usize> {
        const DIRENT_HEADER_LEN: usize = 8 + 8 + 2 + 1;
        let mut written = 0;
        let mut cursor = self.cursor.lock();
        let mut index = *cursor;
        while index < self.entries.len() {
            let entry = &self.entries[index];
            let name_bytes = entry.name.as_bytes();
            let record_len = align_up(DIRENT_HEADER_LEN + name_bytes.len() + 1, 8);
            if writer.avail() < record_len {
                if written == 0 {
                    return Err(Error::new(Errno::EINVAL));
                }
                break;
            }
            let mut buffer = vec![0u8; record_len];
            buffer[0..8].copy_from_slice(&((index + 1) as u64).to_le_bytes());
            buffer[8..16].copy_from_slice(&((index + 1) as u64).to_le_bytes());
            buffer[16..18].copy_from_slice(&(record_len as u16).to_le_bytes());
            buffer[18] = entry.entry_type.as_dirent_type();
            buffer[19..19 + name_bytes.len()].copy_from_slice(name_bytes);
            buffer[19 + name_bytes.len()] = 0;
            writer
                .write_fallible(&mut VmReader::from(&buffer[..]))
                .unwrap();
            written += record_len;
            index += 1;
        }
        *cursor = index;
        Ok(written)
    }
}

impl FileLike for ProcDirHandle {
    fn read(&self, _writer: VmWriter) -> Result<usize> {
        Err(Error::new(Errno::EISDIR))
    }
    fn write(&self, _reader: VmReader) -> Result<usize> {
        Err(Error::new(Errno::EROFS))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub fn procfs_metadata_from_inode(inode: &Arc<dyn Inode>) -> Option<ProcMetadata> {
    if let Some(dir) = inode.as_any().downcast_ref::<ProcDynamicDirectoryInode>() {
        return Some(dir.build_metadata());
    }
    if let Some(dir) = inode.as_any().downcast_ref::<ProcPidDirectoryInode>() {
        return Some(dir.build_metadata());
    }
    if let Some(dir) = inode.as_any().downcast_ref::<ProcSelfDirectoryInode>() {
        return Some(dir.build_metadata());
    }
    if let Some(file) = inode.as_any().downcast_ref::<ProcMeminfoInode>() {
        return Some(file.build_metadata());
    }
    if let Some(file) = inode.as_any().downcast_ref::<ProcVersionInode>() {
        return Some(file.build_metadata());
    }
    if let Some(file) = inode.as_any().downcast_ref::<ProcEnvironInode>() {
        return Some(file.build_metadata());
    }
    if let Some(err) = inode.as_any().downcast_ref::<ProcErrorInode>() {
        return Some(err.build_metadata());
    }
    None
}

fn normalize_single_component(input: &str) -> Option<&str> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('/') {
        return None;
    }
    if trimmed == ".." {
        return None;
    }
    if trimmed == "." {
        return None;
    }
    Some(trimmed)
}
