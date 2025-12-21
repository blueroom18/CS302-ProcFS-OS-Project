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
    mm::{FallibleVmWrite, PAGE_SIZE, PageFlags, VmReader, VmWriter},
    timer::Jiffies,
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
    pub birthtime: u64,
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
    birthtime: u64,
}

impl ProcMeminfoInode {
    fn new() -> Self {
        let birthtime = current_time_seconds();
        ProcMeminfoInode {
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime,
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
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            PROC_DEFAULT_UID,
            PROC_DEFAULT_GID,
            size,
            self.birthtime,
        )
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
    birthtime: u64,
}

impl ProcVersionInode {
    fn new() -> Self {
        let birthtime = current_time_seconds();
        ProcVersionInode {
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime,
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
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            PROC_DEFAULT_UID,
            PROC_DEFAULT_GID,
            size,
            self.birthtime,
        )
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
    birthtime: u64,
}

impl ProcEnvironInode {
    pub fn new(pid: Option<usize>) -> Self {
        let birthtime = current_time_seconds();
        ProcEnvironInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime,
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
        let (uid, gid) = uid_gid_for_pid(self.pid);
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            uid,
            gid,
            size,
            self.birthtime,
        )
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

pub struct ProcCmdlineInode {
    pid: Option<usize>,
    metadata: InodeMeta,
    inode_id: u64,
    birthtime: u64,
}

impl ProcCmdlineInode {
    pub fn new(pid: Option<usize>) -> Self {
        let birthtime = current_time_seconds();
        ProcCmdlineInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime,
        }
    }

    fn get_cmdline_bytes(&self) -> Result<Vec<u8>> {
        if let Some(pid) = self.pid {
            if let Some(process) = Process::get_process(pid) {
                Ok(process.get_cmdline_bytes())
            } else {
                Err(Error::new(Errno::ESRCH))
            }
        } else {
            let process = current_process();
            Ok(process.get_cmdline_bytes())
        }
    }

    fn build_metadata(&self) -> ProcMetadata {
        let size = self.size() as u64;
        let (uid, gid) = uid_gid_for_pid(self.pid);
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            uid,
            gid,
            size,
            self.birthtime,
        )
    }
}

impl Inode for ProcCmdlineInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let bytes = self.get_cmdline_bytes()?;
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
        match self.get_cmdline_bytes() {
            Ok(b) => b.len(),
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
    birthtime: u64,
}

impl ProcPidDirectoryInode {
    pub fn new(pid: usize, not_found: Arc<dyn Inode>) -> Self {
        let environ_file: Arc<dyn Inode> = Arc::new(ProcEnvironInode::new(Some(pid)));
        let cmdline_file: Arc<dyn Inode> = Arc::new(ProcCmdlineInode::new(Some(pid)));
        let status_file: Arc<dyn Inode> = Arc::new(ProcStatusInode::new(Some(pid)));
        let mut entries = BTreeMap::new();
        entries.insert("environ", environ_file);
        entries.insert("cmdline", cmdline_file);
        entries.insert("status", status_file);
        let maps_file: Arc<dyn Inode> = Arc::new(ProcMapsInode::new(Some(pid)));
        let smaps_file: Arc<dyn Inode> = Arc::new(ProcSmapsInode::new(Some(pid)));
        entries.insert("maps", maps_file);
        entries.insert("smaps", smaps_file);
        let fd_dir: Arc<dyn Inode> =
            Arc::new(ProcFdDirectoryInode::new(Some(pid), not_found.clone()));
        entries.insert("fd", fd_dir);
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
            birthtime: current_time_seconds(),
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
            .map(|(&name, inode)| ProcDirEntry::new(name, dir_entry_type_from_inode(inode)))
            .collect()
    }

    fn build_metadata(&self) -> ProcMetadata {
        let entry_count = self.entries.len() as u32;
        let size = (entry_count as usize * core::mem::size_of::<ProcDirEntry>()) as u64;
        let (uid, gid) = Process::get_process(self.pid)
            .map(|process| (process.uid(), process.gid()))
            .unwrap_or((PROC_DEFAULT_UID, PROC_DEFAULT_GID));
        build_proc_metadata(
            self.inode_id,
            S_IFDIR | 0o555,
            (2 + entry_count).max(2),
            uid,
            gid,
            size,
            self.birthtime,
        )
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
    birthtime: u64,
}

impl ProcSelfDirectoryInode {
    pub fn new(not_found: Arc<dyn Inode>) -> Self {
        let environ_file: Arc<dyn Inode> = Arc::new(ProcEnvironInode::new(None));
        let cmdline_file: Arc<dyn Inode> = Arc::new(ProcCmdlineInode::new(None));
        let status_file: Arc<dyn Inode> = Arc::new(ProcStatusInode::new(None));
        let mut entries = BTreeMap::new();
        entries.insert("environ", environ_file);
        entries.insert("cmdline", cmdline_file);
        entries.insert("status", status_file);
        let maps_file: Arc<dyn Inode> = Arc::new(ProcMapsInode::new(None));
        let smaps_file: Arc<dyn Inode> = Arc::new(ProcSmapsInode::new(None));
        entries.insert("maps", maps_file);
        entries.insert("smaps", smaps_file);
        let fd_dir: Arc<dyn Inode> = Arc::new(ProcFdDirectoryInode::new(None, not_found.clone()));
        entries.insert("fd", fd_dir);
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
            birthtime: current_time_seconds(),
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
            .map(|(&name, inode)| ProcDirEntry::new(name, dir_entry_type_from_inode(inode)))
            .collect()
    }

    fn build_metadata(&self) -> ProcMetadata {
        let entry_count = self.entries.len() as u32;
        let size = (entry_count as usize * core::mem::size_of::<ProcDirEntry>()) as u64;
        let process = current_process();
        build_proc_metadata(
            self.inode_id,
            S_IFDIR | 0o555,
            (2 + entry_count).max(2),
            process.uid(),
            process.gid(),
            size,
            self.birthtime,
        )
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
    birthtime: u64,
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
            birthtime: current_time_seconds(),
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

        let inode: Arc<dyn Inode> =
            Arc::new(ProcPidDirectoryInode::new(pid, self.not_found.clone()));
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
            entries.push(ProcDirEntry::new(name, dir_entry_type_from_inode(inode)));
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
        build_proc_metadata(
            self.inode_id,
            S_IFDIR | 0o555,
            (2 + entry_count).max(2),
            PROC_DEFAULT_UID,
            PROC_DEFAULT_GID,
            size,
            self.birthtime,
        )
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

pub struct ProcFdDirectoryInode {
    pid: Option<usize>,
    metadata: InodeMeta,
    not_found: Arc<dyn Inode>,
    inode_id: u64,
    birthtime: u64,
}

impl ProcFdDirectoryInode {
    pub fn new(pid: Option<usize>, not_found: Arc<dyn Inode>) -> Self {
        let birthtime = current_time_seconds();
        ProcFdDirectoryInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            not_found,
            inode_id: alloc_proc_inode(),
            birthtime,
        }
    }

    fn select_child(&self, name: &str) -> Arc<dyn Inode> {
        if let Ok(fd) = name.parse::<usize>() {
            Arc::new(ProcFdLinkInode::new(self.pid, fd, self.not_found.clone()))
        } else {
            self.not_found.clone()
        }
    }

    fn list_entries(&self) -> Vec<ProcDirEntry> {
        let process_opt = if let Some(pid) = self.pid {
            Process::get_process(pid)
        } else {
            Some(current_process())
        };
        let mut entries = Vec::new();
        if let Some(process) = process_opt {
            // Collect fds while holding the file_table lock, then release the lock
            let fds: Vec<usize> = {
                let table = process.file_table();
                table
                    .iter_fds()
                    .into_iter()
                    .map(|(fd, _)| fd as usize)
                    .collect()
            };
            for fd in fds {
                entries.push(ProcDirEntry::new(format!("{}", fd), DirEntryType::Regular));
            }
        }
        entries
    }

    fn build_metadata(&self) -> ProcMetadata {
        let entry_count = self.list_entries().len() as u32;
        let size = (entry_count as usize * core::mem::size_of::<ProcDirEntry>()) as u64;
        let (uid, gid) = uid_gid_for_pid(self.pid);
        build_proc_metadata(
            self.inode_id,
            S_IFDIR | 0o555,
            (2 + entry_count).max(2),
            uid,
            gid,
            size,
            self.birthtime,
        )
    }
}

pub struct ProcFdLinkInode {
    pid: Option<usize>,
    fd: usize,
    metadata: InodeMeta,
    inode_id: u64,
    errno_not_found: Arc<dyn Inode>,
    birthtime: u64,
}

impl ProcFdLinkInode {
    pub fn new(pid: Option<usize>, fd: usize, not_found: Arc<dyn Inode>) -> Self {
        let birthtime = current_time_seconds();
        ProcFdLinkInode {
            pid,
            fd,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            errno_not_found: not_found,
            birthtime,
        }
    }

    fn build_metadata_with_size(&self, size: u64) -> ProcMetadata {
        let (uid, gid) = uid_gid_for_pid(self.pid);
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            uid,
            gid,
            size,
            self.birthtime,
        )
    }
}

impl Inode for ProcFdDirectoryInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, name: String) -> Arc<dyn Inode> {
        if name.is_empty() {
            return self;
        }
        let parts: Vec<&str> = name.split('/').collect();
        if parts.is_empty() {
            return self.err_not_found();
        }
        let first_component = parts[0];
        let mut current = if first_component.is_empty() {
            return self;
        } else {
            self.select_child(first_component)
        };
        for &component in &parts[1..] {
            if component.is_empty() || component == "." {
                continue;
            }
            if component == ".." {
                return self.err_not_found();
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

impl ProcFdDirectoryInode {
    fn err_not_found(&self) -> Arc<dyn Inode> {
        self.not_found.clone()
    }
}

impl Inode for ProcFdLinkInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        // Resolve process and fd
        let process_opt = if let Some(pid) = self.pid {
            Process::get_process(pid)
        } else {
            Some(current_process())
        };
        if process_opt.is_none() {
            return Err(Error::new(Errno::ENOENT));
        }
        let process = process_opt.unwrap();
        // Clone the file Arc while holding the file_table lock, then drop the lock
        let file = {
            let table = process.file_table();
            let entry = table.get(self.fd as i32);
            if entry.is_none() {
                return Err(Error::new(Errno::ENOENT));
            }
            let file_arc = entry.unwrap().file().clone();
            file_arc
        };

        let target = if file.as_any().downcast_ref::<crate::fs::Stdin>().is_some() {
            "anon_inode:stdin".to_string()
        } else if file.as_any().downcast_ref::<crate::fs::Stdout>().is_some() {
            "anon_inode:stdout".to_string()
        } else if file.as_any().downcast_ref::<crate::fs::Stderr>().is_some() {
            "anon_inode:stderr".to_string()
        } else if let Some(pipe_reader) =
            file.as_any().downcast_ref::<crate::fs::pipe::PipeReader>()
        {
            format!("pipe:{}", pipe_reader.pipe_id())
        } else if let Some(pipe_writer) =
            file.as_any().downcast_ref::<crate::fs::pipe::PipeWriter>()
        {
            format!("pipe:{}", pipe_writer.pipe_id())
        } else if let Some(file_inode) = file.as_any().downcast_ref::<crate::fs::util::FileInode>()
        {
            let inode = file_inode.inode();
            if let Some(meta) = procfs_metadata_from_inode(&inode) {
                format!(
                    "inode:{} mode={:#05o} uid={} gid={} size={}",
                    meta.inode,
                    meta.mode & 0o7777,
                    meta.uid,
                    meta.gid,
                    meta.size
                )
            } else {
                "file:unknown".to_string()
            }
        } else {
            "unknown".to_string()
        };

        let bytes = target.as_bytes();
        if offset >= bytes.len() {
            return Ok(0);
        }
        let read_len = core::cmp::min(bytes.len() - offset, writer.avail());
        let start = offset;
        let end = offset + read_len;
        let res = writer.write_fallible(&mut VmReader::from(&bytes[start..end]));
        res.map_err(|_| Error::new(Errno::EFAULT))?;
        Ok(read_len)
    }
    fn write_at(&self, _offset: usize, _reader: VmReader) -> Result<usize> {
        Err(Error::new(Errno::EROFS))
    }
    fn metadata(&self) -> &InodeMeta {
        &self.metadata
    }
    fn size(&self) -> usize {
        // compute current target size
        let process_opt = if let Some(pid) = self.pid {
            Process::get_process(pid)
        } else {
            Some(current_process())
        };
        if process_opt.is_none() {
            return 0;
        }
        let process = process_opt.unwrap();
        // Clone the file Arc while holding the file_table lock, then drop the lock
        let file = {
            let table = process.file_table();
            let entry = table.get(self.fd as i32);
            if entry.is_none() {
                return 0;
            }
            let file_arc = entry.unwrap().file().clone();
            file_arc
        };
        let target = if file.as_any().downcast_ref::<crate::fs::Stdin>().is_some() {
            "anon_inode:stdin".to_string()
        } else if file.as_any().downcast_ref::<crate::fs::Stdout>().is_some() {
            "anon_inode:stdout".to_string()
        } else if file.as_any().downcast_ref::<crate::fs::Stderr>().is_some() {
            "anon_inode:stderr".to_string()
        } else if let Some(pipe_reader) =
            file.as_any().downcast_ref::<crate::fs::pipe::PipeReader>()
        {
            format!("pipe:{}", pipe_reader.pipe_id())
        } else if let Some(pipe_writer) =
            file.as_any().downcast_ref::<crate::fs::pipe::PipeWriter>()
        {
            format!("pipe:{}", pipe_writer.pipe_id())
        } else if let Some(file_inode) = file.as_any().downcast_ref::<crate::fs::util::FileInode>()
        {
            let inode = file_inode.inode();
            if let Some(meta) = procfs_metadata_from_inode(&inode) {
                format!("inode:{}", meta.inode)
            } else {
                "file:unknown".to_string()
            }
        } else {
            "unknown".to_string()
        };
        let len = target.len();
        len
    }
}

// /proc/[pid]/maps - list memory mappings
pub struct ProcMapsInode {
    pid: Option<usize>,
    metadata: InodeMeta,
    inode_id: u64,
    birthtime: u64,
}

impl ProcMapsInode {
    pub fn new(pid: Option<usize>) -> Self {
        ProcMapsInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime: current_time_seconds(),
        }
    }

    fn get_maps_string(&self) -> Result<String> {
        let process = if let Some(pid) = self.pid {
            Process::get_process(pid).ok_or_else(|| Error::new(Errno::ENOENT))?
        } else {
            current_process()
        };

        let mut s = String::new();
        let mappings = process.memory_space().mappings_info();
        for info in mappings {
            let start = info.start;
            let end = info.end;
            let perms = perms_to_string(info.perms);
            let offset = info.offset as usize;
            let dev = format!("{:02x}:{:02x}", info.dev_major, info.dev_minor);
            let inode = info.inode as usize;
            let pathname = info.pathname.unwrap_or_default();
            s.push_str(&format!(
                "{:016x}-{:016x} {} {:08x} {} {} {}\n",
                start, end, perms, offset, dev, inode, pathname
            ));
        }
        Ok(s)
    }

    fn build_metadata(&self) -> ProcMetadata {
        let size = match self.get_maps_string() {
            Ok(s) => s.len() as u64,
            Err(_) => 0,
        };
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            PROC_DEFAULT_UID,
            PROC_DEFAULT_GID,
            size,
            self.birthtime,
        )
    }
}

impl Inode for ProcMapsInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let s = self.get_maps_string()?;
        let bytes = s.as_bytes();
        if offset >= bytes.len() {
            return Ok(0);
        }
        let read_len = min(bytes.len() - offset, writer.avail());
        writer
            .write_fallible(&mut VmReader::from(&bytes[offset..offset + read_len]))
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
        match self.get_maps_string() {
            Ok(s) => s.len(),
            Err(_) => 0,
        }
    }
}

// /proc/[pid]/smaps - extended mapping information
pub struct ProcSmapsInode {
    pid: Option<usize>,
    metadata: InodeMeta,
    inode_id: u64,
    birthtime: u64,
}

impl ProcSmapsInode {
    pub fn new(pid: Option<usize>) -> Self {
        ProcSmapsInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime: current_time_seconds(),
        }
    }

    fn get_smaps_string(&self) -> Result<String> {
        let process = if let Some(pid) = self.pid {
            Process::get_process(pid).ok_or_else(|| Error::new(Errno::ENOENT))?
        } else {
            current_process()
        };

        let mut s = String::new();
        let mappings = process.memory_space().mappings_info();
        for info in mappings {
            let start = info.start;
            let end = info.end;
            let perms = perms_to_string(info.perms);
            let offset = info.offset as usize;
            let dev = format!("{:02x}:{:02x}", info.dev_major, info.dev_minor);
            let inode = info.inode as usize;
            let pathname = info.pathname.clone().unwrap_or_default();
            // header line like maps
            s.push_str(&format!(
                "{:016x}-{:016x} {} {:08x} {} {} {}\n",
                start, end, perms, offset, dev, inode, pathname
            ));
            let size_kb = (end - start) / 1024;
            let rss_kb = size_kb; // resident == mapped in this OS
            // Determine sharing for read-only file-backed mappings
            let sharedable = (info.inode != 0) && !perms.contains('w');
            let mut shared_count = 1usize;
            if sharedable {
                let all = crate::process::Process::all_processes();
                for other in all {
                    if other.pid() == process.pid() {
                        continue;
                    }
                    for mi in other.memory_space().mappings_info() {
                        if mi.inode == info.inode
                            && mi.offset == info.offset
                            && mi.dev_major == info.dev_major
                            && mi.dev_minor == info.dev_minor
                            && (mi.end - mi.start) / 1024 == size_kb
                            && !perms_to_string(mi.perms).contains('w')
                        {
                            shared_count += 1;
                            break;
                        }
                    }
                }
            }
            let shared_clean_kb = if sharedable && shared_count > 1 {
                size_kb
            } else {
                0
            };
            // Approximate clean bytes loaded from file for private part
            let loaded_kb = info.loaded_bytes / 1024;
            let mut private_clean_kb = loaded_kb.min(rss_kb);
            if shared_clean_kb > 0 {
                private_clean_kb = 0;
            }
            let private_dirty_kb = rss_kb.saturating_sub(private_clean_kb + shared_clean_kb);
            let pss_kb = private_clean_kb + private_dirty_kb + shared_clean_kb / shared_count;
            s.push_str(&format!("Size:\t{} kB\n", size_kb));
            s.push_str(&format!("Rss:\t{} kB\n", rss_kb));
            s.push_str(&format!("Pss:\t{} kB\n", pss_kb));
            s.push_str(&format!("Shared_Clean:\t{} kB\n", shared_clean_kb));
            s.push_str(&format!("Shared_Dirty:\t{} kB\n", 0));
            s.push_str(&format!("Private_Clean:\t{} kB\n", private_clean_kb));
            s.push_str(&format!("Private_Dirty:\t{} kB\n", private_dirty_kb));
        }
        Ok(s)
    }

    fn build_metadata(&self) -> ProcMetadata {
        let size = match self.get_smaps_string() {
            Ok(s) => s.len() as u64,
            Err(_) => 0,
        };
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            PROC_DEFAULT_UID,
            PROC_DEFAULT_GID,
            size,
            self.birthtime,
        )
    }
}

impl Inode for ProcSmapsInode {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }
    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let s = self.get_smaps_string()?;
        let bytes = s.as_bytes();
        if offset >= bytes.len() {
            return Ok(0);
        }
        let read_len = min(bytes.len() - offset, writer.avail());
        writer
            .write_fallible(&mut VmReader::from(&bytes[offset..offset + read_len]))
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
        match self.get_smaps_string() {
            Ok(s) => s.len(),
            Err(_) => 0,
        }
    }
}
pub struct ProcStatusInode {
    pid: Option<usize>,
    metadata: InodeMeta,
    inode_id: u64,
    birthtime: u64,
}

impl ProcStatusInode {
    pub fn new(pid: Option<usize>) -> Self {
        ProcStatusInode {
            pid,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            inode_id: alloc_proc_inode(),
            birthtime: current_time_seconds(),
        }
    }

    fn get_status_string(&self) -> Result<String> {
        // 获取目标进程
        let process = if let Some(pid) = self.pid {
            Process::get_process(pid).ok_or_else(|| Error::new(Errno::ENOENT))?
        } else {
            current_process()
        };

        // 构建状态字符串，包含项目要求的字段：
        // 1. 进程名称
        // 2. 状态
        // 3. PID
        // 4. PPID
        // 5. 程序占用的内存
        let name = process.name();
        let state = process.state_string();
        let pid = process.pid();
        let ppid = process.ppid();
        let memory_kb = process.memory_usage_kb();
        // Use memory_space to derive VmSize and VmRSS (approximate)
        let vm_size_kb = process.memory_space().total_mapped_bytes() / 1024;
        let vm_rss_kb = process.memory_space().total_resident_bytes() / 1024;

        // Only include fields that are actually implemented in this kernel:
        // Name, State, Pid, PPid, Threads, VmSize, VmRSS
        let threads = 1; // 单线程实现

        // 构建状态字符串，格式类似Linux的/proc/[pid]/status，但移除了未实现的字段
        let status = format!(
            "Name:\t{name}\n\
             State:\t{state}\n\
             Pid:\t{pid}\n\
             PPid:\t{ppid}\n\
             Threads:\t{threads}\n\
             VmSize:\t{vm_size_kb} kB\n\
             VmRSS:\t{vm_rss_kb} kB\n",
            name = name,
            state = state,
            pid = pid,
            ppid = ppid,
            threads = threads,
            vm_size_kb = vm_size_kb,
            vm_rss_kb = vm_rss_kb,
        );

        Ok(status)
    }

    fn build_metadata(&self) -> ProcMetadata {
        let size = match self.get_status_string() {
            Ok(s) => s.len() as u64,
            Err(_) => 0,
        };
        let (uid, gid) = uid_gid_for_pid(self.pid);
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o444,
            1,
            uid,
            gid,
            size,
            self.birthtime,
        )
    }
}

impl Inode for ProcStatusInode {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn open(self: Arc<Self>, _name: String) -> Arc<dyn Inode> {
        self
    }

    fn read_at(&self, offset: usize, mut writer: VmWriter) -> Result<usize> {
        let status_string = self.get_status_string()?;
        let bytes = status_string.as_bytes();

        if offset >= bytes.len() {
            return Ok(0);
        }

        let read_len = core::cmp::min(bytes.len() - offset, writer.avail());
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
        match self.get_status_string() {
            Ok(s) => s.len(),
            Err(_) => 0,
        }
    }
}

struct ProcErrorInode {
    errno: Errno,
    metadata: InodeMeta,
    inode_id: u64,
    birthtime: u64,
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
            birthtime: current_time_seconds(),
        }
    }

    fn build_metadata(&self) -> ProcMetadata {
        build_proc_metadata(
            self.inode_id,
            S_IFREG | 0o000,
            1,
            PROC_DEFAULT_UID,
            PROC_DEFAULT_GID,
            0,
            self.birthtime,
        )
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
    if let Some(fd_dir) = inode.as_any().downcast_ref::<ProcFdDirectoryInode>() {
        return fd_dir.list_entries();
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
        || inode
            .as_any()
            .downcast_ref::<ProcFdDirectoryInode>()
            .is_some()
    {
        DirEntryType::Directory
    } else {
        DirEntryType::Regular
    }
}

fn perms_to_string(perms: PageFlags) -> String {
    // Fallback: inspect Debug representation to guess flags (works across PageFlags APIs)
    let repr = format!("{:?}", perms).to_ascii_lowercase();
    let r = if repr.contains('r') || repr.contains("read") {
        'r'
    } else {
        '-'
    };
    let w = if repr.contains('w') || repr.contains("write") {
        'w'
    } else {
        '-'
    };
    let x = if repr.contains('x') || repr.contains("exec") || repr.contains("execute") {
        'x'
    } else {
        '-'
    };
    let mut s = String::new();
    s.push(r);
    s.push(w);
    s.push(x);
    s.push('p');
    s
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

fn current_time_seconds() -> u64 {
    Jiffies::elapsed().as_duration().as_secs()
}

fn build_proc_metadata(
    inode: u64,
    mode: u32,
    nlink: u32,
    uid: u32,
    gid: u32,
    size: u64,
    birthtime: u64,
) -> ProcMetadata {
    let now = current_time_seconds();
    ProcMetadata {
        inode,
        mode,
        nlink,
        uid,
        gid,
        size,
        block_size: PROC_BLOCK_SIZE,
        blocks: calc_blocks(size, PROC_BLOCK_SIZE),
        atime: now,
        mtime: now,
        ctime: now,
        birthtime,
    }
}

fn uid_gid_for_pid(pid: Option<usize>) -> (u32, u32) {
    if let Some(pid) = pid {
        if let Some(process) = Process::get_process(pid) {
            return (process.uid(), process.gid());
        }
        (PROC_DEFAULT_UID, PROC_DEFAULT_GID)
    } else {
        let process = current_process();
        (process.uid(), process.gid())
    }
}

pub struct ProcDirHandle {
    inode: Arc<dyn Inode>,
    entries: Vec<ProcDirEntry>,
    cursor: Mutex<usize>,
}

impl ProcDirHandle {
    pub fn try_new(inode: Arc<dyn Inode>) -> Option<Arc<Self>> {
        // First, if procfs can provide metadata and it marks this inode as a directory,
        // treat it as a directory. This makes directory detection robust across
        // different Proc* inode types.
        let is_directory = if let Some(meta) = procfs_metadata_from_inode(&inode) {
            (meta.mode & S_IFDIR) != 0
        } else {
            inode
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
                || inode
                    .as_any()
                    .downcast_ref::<ProcFdDirectoryInode>()
                    .is_some()
        };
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
    fn helper(inode: &Arc<dyn Inode>, depth: usize) -> Option<ProcMetadata> {
        if depth == 0 {
            return None;
        }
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
        if let Some(file) = inode.as_any().downcast_ref::<ProcCmdlineInode>() {
            return Some(file.build_metadata());
        }
        if let Some(dir) = inode.as_any().downcast_ref::<ProcFdDirectoryInode>() {
            return Some(dir.build_metadata());
        }
        if let Some(file) = inode.as_any().downcast_ref::<ProcStatusInode>() {
            return Some(file.build_metadata());
        }
        // Inline handling for ProcFdLinkInode to avoid recursive size() -> procfs_metadata_from_inode loop
        if let Some(link) = inode.as_any().downcast_ref::<ProcFdLinkInode>() {
            // compute current target size without calling link.size() to prevent recursion
            let process_opt = if let Some(pid) = link.pid {
                Process::get_process(pid)
            } else {
                Some(current_process())
            };
            if process_opt.is_none() {
                return Some(link.build_metadata_with_size(0));
            }
            let process = process_opt.unwrap();
            let file_arc = {
                let table = process.file_table();
                let entry = table.get(link.fd as i32);
                if entry.is_none() {
                    return Some(link.build_metadata_with_size(0));
                }
                entry.unwrap().file().clone()
            };
            let target = if file_arc
                .as_any()
                .downcast_ref::<crate::fs::Stdin>()
                .is_some()
            {
                "anon_inode:stdin".to_string()
            } else if file_arc
                .as_any()
                .downcast_ref::<crate::fs::Stdout>()
                .is_some()
            {
                "anon_inode:stdout".to_string()
            } else if file_arc
                .as_any()
                .downcast_ref::<crate::fs::Stderr>()
                .is_some()
            {
                "anon_inode:stderr".to_string()
            } else if let Some(pipe_reader) = file_arc
                .as_any()
                .downcast_ref::<crate::fs::pipe::PipeReader>()
            {
                format!("pipe:{}", pipe_reader.pipe_id())
            } else if let Some(pipe_writer) = file_arc
                .as_any()
                .downcast_ref::<crate::fs::pipe::PipeWriter>()
            {
                format!("pipe:{}", pipe_writer.pipe_id())
            } else if let Some(file_inode) = file_arc
                .as_any()
                .downcast_ref::<crate::fs::util::FileInode>()
            {
                let inner_inode = file_inode.inode();
                if let Some(meta) = helper(&inner_inode, depth - 1) {
                    format!("inode:{}", meta.inode)
                } else {
                    "file:unknown".to_string()
                }
            } else {
                "unknown".to_string()
            };
            return Some(link.build_metadata_with_size(target.len() as u64));
        }
        if let Some(err) = inode.as_any().downcast_ref::<ProcErrorInode>() {
            return Some(err.build_metadata());
        }
        None
    }

    helper(inode, 6)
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
