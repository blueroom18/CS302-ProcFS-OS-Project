use core::{any::Any, cmp::min, time::Duration};

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    sync::Arc,
    vec,
    vec::Vec,
};
use osdk_frame_allocator::load_total_free_size;
use ostd::{
    boot::{boot_info, memory_region::MemoryRegionType},
    mm::{FallibleVmWrite, VmReader, VmWriter},
};
use spin::{Mutex, Once};

use crate::error::{Errno, Error, Result};
use crate::fs::{FileLike, FileSystem, Inode, InodeMeta};

pub struct ProcFS {
    /**
     * ProcFS 实例化阶段创建了三个 inode（两个对外文件 + 一个错误占位），
     * 把两个文件 type 的 inode 作为目录条目放进 ProcDirectoryInode 的 map 中，
     * 然后把该目录作为 proc 的 root 返回。
     */
    root: Arc<ProcDirectoryInode>,
}

impl ProcFS {
    pub fn new() -> Self {
        let version_file: Arc<dyn Inode> = Arc::new(ProcVersionInode::new());
        let meminfo_file: Arc<dyn Inode> = Arc::new(ProcMeminfoInode::new());
        let not_found: Arc<dyn Inode> = Arc::new(ProcErrorInode::new(Errno::ENOENT));

        let entries = vec![
            ("version", version_file.clone()),
            ("meminfo", meminfo_file.clone()),
        ];

        let root = Arc::new(ProcDirectoryInode::new(entries, not_found.clone()));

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

struct ProcDirectoryInode {
    entries: BTreeMap<&'static str, Arc<dyn Inode>>,
    metadata: InodeMeta,
    not_found: Arc<dyn Inode>,
}

impl ProcDirectoryInode {
    fn new(entries: Vec<(&'static str, Arc<dyn Inode>)>, not_found: Arc<dyn Inode>) -> Self {
        let mut map = BTreeMap::new();
        for (name, inode) in entries {
            map.insert(name, inode);
        }
        ProcDirectoryInode {
            entries: map,
            metadata: InodeMeta {
                size: 0,
                atime: Duration::new(0, 0),
                mtime: Duration::new(0, 0),
                ctime: Duration::new(0, 0),
            },
            not_found,
        }
    }

    fn select_child(&self, name: &str) -> Arc<dyn Inode> {
        self.entries
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.not_found.clone())
    }
}

impl Inode for ProcDirectoryInode {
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
                    // find node by name, not by string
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

struct ProcMeminfoInode {
    metadata: InodeMeta,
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

struct ProcErrorInode {
    errno: Errno,
    metadata: InodeMeta,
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

fn normalize_single_component(input: &str) -> Option<String> {
    let segments = input
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();

    if segments.is_empty() {
        return None;
    }

    Some(segments.join("/"))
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
    // judge whether inode is directory
    let maybe_dir = inode.as_any().downcast_ref::<ProcDirectoryInode>();

    /*
     * Q: how to make connection of inode here and ProcDirectoryInode struct?
     * A: by downcasting inode to ProcDirectoryInode struct
     */
    let mut names = Vec::new();
    let Some(dir) = maybe_dir else {
        return names;
    };

    // visit subnodes(depth == 1 is ok) of the inode by ProcDirectoryInode.select_child() method
    for (name, inode) in dir.entries.iter() {
        let entry_type = if inode
            .as_any()
            .downcast_ref::<ProcDirectoryInode>()
            .is_some()
        {
            DirEntryType::Directory
        } else {
            DirEntryType::Regular
        };
        names.push(ProcDirEntry {
            name: (*name).to_string(),
            entry_type,
        });
    }

    // record all visited inode names in a vector and return it
    names
}

#[allow(dead_code)]
fn visit_proc_path(root: &Arc<ProcDirectoryInode>, path: &str) -> Vec<ProcDirEntry> {
    let Some(components) = normalize_proc_target(path) else {
        return Vec::new();
    };

    let mut current: Arc<dyn Inode> = root.clone();
    for component in components {
        let next = current.clone().open(component);
        if next.as_any().downcast_ref::<ProcErrorInode>().is_some() {
            return Vec::new();
        }
        current = next;
    }

    visit_all_subnodes(&current)
}

fn normalize_proc_target(path: &str) -> Option<Vec<String>> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Some(Vec::new());
    }

    let mut components: Vec<String> = trimmed
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .map(|segment| segment.to_string())
        .collect();

    if components.iter().any(|segment| segment == "..") {
        return None;
    }

    if trimmed.starts_with('/') {
        if components.first().map(|c| c.as_str()) != Some("proc") {
            return None;
        }
        components.remove(0);
        return Some(components);
    }

    if components.len() == 1 && components[0] == "proc" {
        return Some(Vec::new());
    }

    Some(components)
}

#[derive(Clone)]
struct ProcDirEntry {
    name: String,
    entry_type: DirEntryType,
}

#[derive(Copy, Clone)]
enum DirEntryType {
    Directory,
    Regular,
}

impl DirEntryType {
    fn as_dirent_type(self) -> u8 {
        match self {
            DirEntryType::Directory => 4, // DT_DIR
            DirEntryType::Regular => 8,   // DT_REG
        }
    }
}

fn align_up(value: usize, align: usize) -> usize {
    (value + (align - 1)) & !(align - 1)
}

pub struct ProcDirHandle {
    _inode: Arc<dyn Inode>,
    entries: Vec<ProcDirEntry>,
    cursor: Mutex<usize>,
}

impl ProcDirHandle {
    pub fn try_new(inode: Arc<dyn Inode>) -> Option<Arc<Self>> {
        if inode
            .as_any()
            .downcast_ref::<ProcDirectoryInode>()
            .is_none()
        {
            return None;
        }

        let entries = visit_all_subnodes(&inode);
        Some(Arc::new(ProcDirHandle {
            _inode: inode,
            entries,
            cursor: Mutex::new(0),
        }))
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
