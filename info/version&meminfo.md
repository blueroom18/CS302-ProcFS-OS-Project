# Version&Meminfo Implementation Log

**1. `file_table`、`file`、`pipe`、`ramfs` 的主要作用**  
- **`file_table`：** 记录进程打开的所有文件描述符（fd → `FileEntry`）。每个进程持有自己的 `FileTable`，`insert/get/close` 用于分配/查找/关闭 fd，负责进程级别的 fd 映射。文件：file_table.rs。  
- **`file`（`FileLike` trait / `Stdin`/`Stdout`/`Stderr`）：** 抽象“可读/可写”资源的统一接口（`read(writer)` / `write(reader)`），使得终端、普通文件、管道等都能用同一套 syscall 读写逻辑。文件：file.rs。  
- **`pipe`：** 实现匿名管道（环形缓冲区），提供 `PipeReader`/`PipeWriter` 两端点，二者实现 `FileLike`。当内核执行 `pipe()`/`pipe2()` 时会创建一对 `Pipe`，并把两个端点放进进程 `FileTable`，用于进程间一方向字节流传输。文件：pipe.rs。  
- **`ramfs`：** 一个内存文件系统示例，提供 `Inode` 的实现（当前实现是单文件 root inode 支持读写），展示 VFS 如何组织 inode 和数据存储。路径解析、`open/read/write` 的行为在 `Inode` 上实现。文件：ramfs.rs，mod.rs 提供 VFS trait。  

**2. 新增的 `procfs` 调用了哪些 FS 相关接口、主要实现了哪些函数（并结合 `version`/`meminfo` 说明 workflow）**  
- **新增文件**：procfs.rs（实现了 `ProcFS`、`ProcDirectoryInode`、`ProcVersionInode`、`ProcMeminfoInode`、`ProcErrorInode` 等）。mod.rs 被修改以把 `ProcFS` 的 root 集成到虚拟根（`VirtualRootInode`）。Cargo.toml 添加了 `osdk-frame-allocator`。  
- **用到的 VFS 接口**：实现并调用了 `FileSystem::root_inode()`、`Inode::open()`、`Inode::read_at()`、`Inode::write_at()`、`Inode::metadata()`、`Inode::size()`（这些 trait 在 mod.rs 定义）。  
- **主要实现与其在 workflow 中的作用**：  
  - `ProcFS::new()`：构造 procfs，并把 `version` 与 `meminfo` 两个 inode 注册进 `ProcDirectoryInode` 的 `entries`。当系统把根 inode 的某个子路径解析到 proc 时，会转发到此目录 inode。  
  - `VirtualRootInode::open(name)`（在 mod.rs）：这是把 `root` 改成一个“虚拟根”，用于把以 `proc` 开头的路径分发到 `procfs`（而不在 syscall 层做字符串匹配）。其工作流程：`sys_openat` → `root_inode.open(path)` → `VirtualRootInode` 判断是否以 `proc` 开头并把请求派发到 `ProcFS` 的 root。  
  - `ProcDirectoryInode::open(name)`：接收单个组件（例如 `"version"` 或 `"meminfo"`），返回对应 child `Inode` 或 `ProcErrorInode`（ENOENT）。这实现了目录层次的下一步解析。  
  - `ProcVersionInode::read_at(offset, writer)`：动态生成 version 的字符串（包含 package 版本、构建者/主机、工具链信息、SMP/标识、构建时间等），然后把字节写入用户进程传入的 `VmWriter`（以支持跨地址空间写入）。该函数在用户 `read()` syscall 发起时被调用，负责把内容“按需”生成并输出。  
  - `ProcMeminfoInode::snapshot()` + `read_at`：在 `read_at` 中调用 `snapshot()` 生成当前 `MemTotal`/`MemAvailable` 文本，然后写入 `VmWriter`。因此每次用户读 meminfo 时都能得到动态最新值。  
  - `ProcErrorInode`：当目录没有子项时返回错误类型 inode（在 `read_at` 时返回对应 errno），用于统一错误处理。  
- **与 syscall 的联动**（整体调用链）：  
  1. 用户态调用 `open("/proc/meminfo", ...)` → kernel 的 `sys_openat`。  
  2. `sys_openat` 调用 `fs::ROOT.get().unwrap().root_inode().open(path)`（即 `VirtualRootInode::open`），路径被路由到 `ProcFS` 的目录 inode，最终返回对应的 `Arc<dyn Inode>`。  
  3. `sys_openat` 用 `fs::util::FileInode::new(open_inode)` 包装 inode 并把 `Arc<dyn FileLike>` 放入 `current_process.file_table().insert(...)`，得到一个 fd 返回用户。  
  4. 用户对该 fd 调用 `read`（`sys_read`），内核在 `FileTable` 中取出 `FileEntry` 并调用其 `file().read(VmWriter)`；对于 `FileInode`，`read` 会调用 `inode.read_at(0, writer)`，于是 `ProcMeminfoInode::read_at` 或 `ProcVersionInode::read_at` 被执行，数据写回用户空间。  

**3. 如何动态获得内存可用大小以及总大小**  
- **总内存（`MemTotal`）**：通过 `ostd::boot::boot_info()` 中的 `memory_regions` 聚合计算所有 `MemoryRegionType::Usable` 区域的长度之和（在 procfs.rs 的 `total_memory_bytes()` 实现中用一个 `Once<usize>` 缓存总字节数）。即遍历引导时记录的物理内存区域并求和。  
- **可用内存（`MemAvailable`）**：调用 `osdk-frame-allocator::load_total_free_size()` 来读取 frame 分配器维护的“当前可用物理字节数”（`TOTAL_FREE_SIZE`），该值由 `osdk-frame-allocator` 在分配/释放时更新。将字节换算成 kB 并格式化输出。  
- 这两项都在 `ProcMeminfoInode::snapshot()` 中被读取并拼成文本供 `read_at` 输出，因此是实时的（非长期驻留的静态字符串）。

**4. 如何使用 `eat_mem` 进行测试（步骤）**  
- 在项目根执行：  
  ```bash
  make run
  ```  
  这会编译用户程序并启动内核（QEMU）。  
- 在 shell 中：  
  1. 先运行 `proc_demo`（或直接 `proc_demo`）：观察并记录初始 `MemAvailable`。  
  2. 运行 `eat_mem`（程序会每次 `malloc(1MiB)` 并填充）——你会看到 `allocated N MiB` 的输出，程序保持在 `press enter to exit` 等待状态，因此内存会保持分配。  
  3. 再次运行 `proc_demo`：你应当看到 `MemAvailable` 明显下降（大致接近已分配内存量，可能略有偏差因为页表/栈等额外开销）。  
  4. 切回 `eat_mem` 的会话，按回车使 `eat_mem` 退出，释放内存。再次 `proc_demo`，`MemAvailable` 应恢复到接近初始值。  
- 结果验证：`MemAvailable` 的差值可被用作对进程占用内存的“近似量化”验证（注意：总差值可能略大于显式 `malloc` 的字节数，因为页表、堆元数据、C 库开销等也占用物理页）。

**5. 为实现这两个功能对项目哪些文件做了修改/新增**  
- 新增：procfs.rs（实现 `ProcFS` 与两个 inode：`version` & `meminfo`）。  
- 修改：  
  - mod.rs：引入 `procfs` module、添加 `VirtualRootInode`（把以 `proc` 路径转发到 procfs 的 root），初始化时把该 root 作为文件系统之一装入 `ROOT`。  
  - Cargo.toml：添加 `osdk-frame-allocator` 依赖以读取可用内存统计。  
- 关联/已存在的关键文件（未必改动但参与工作流）：  
  - open.rs：路径字符串被读取并传给 VFS（即 `Inode::open`），最终对 procfs 的 `open` 进行调用。  
  - mod.rs：`FileInode` 把 `Inode` 包装成 `FileLike` 用于 `FileTable`。  
  - file_table.rs、file.rs：fd 管理与 `FileLike` 抽象（用于 `read/write` 的运行时）。  
  - proc_demo.c：测试读取 version 与 meminfo。  
  - eat_mem.c：用于动态占用内存以验证 `meminfo`。  
  - progs.rs（由 Makefile 的 `generate_progs_rs` 生成）：把 user 下的可执行 ELF 嵌入内核供 `execl` 调用。  

**6. 目前 ProcFS 的整体架构（树状视图）**  
- 虚拟根（`VirtualRootInode`，在 mod.rs）  
  - `proc` → `ProcDirectoryInode`（procfs.rs）  
    - `version` → `ProcVersionInode`（动态生成 banner，包含版本/构建工具链/构建者/时间等）  
    - `meminfo` → `ProcMeminfoInode`（每次 `read` 时动态读取 `MemTotal` 与 `MemAvailable` 并输出）  
  - 其他路径 → 转发到 `RamFS` 的 root（现有 `RamFS` 实现仍然负责非 proc 的路径）  

（注：当前实现是简化版 ProcFS，只实现系统级的两个伪文件；后续可以在 `ProcDirectoryInode` 中按 pid 动态生成 `/proc/<pid>/...` 子目录，或实现更多文件/目录。）

**7. 如果想填充unknown信息，请在`make run`之前运行以下程序：**
```bash
export PROJECT_BUILD_HOST=$(hostname)
export PROJECT_BUILD_TIME="$(date -u)"
```