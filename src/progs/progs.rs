const CHANGE_ENVIRON: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/change_environ");
const CONCURRENCY_STRESS: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/concurrency_stress");
const EAT_MEM: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/eat_mem");
const EXEC: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/exec");
const FD_TARGET_TEST: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/fd_target_test");
const FD_TEST: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/fd_test");
const FORK: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/fork");
const HELLO_WORLD: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/hello_world");
const INIT_PROC: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/init_proc");
const LS: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/ls");
const PIPE: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/pipe");
const PROC_CMDLINE: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/proc_cmdline");
const PROC_DEMO: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/proc_demo");
const PROC_ENVIRON: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/proc_environ");
const PROC_MAPS: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/proc_maps");
const PROC_STATUS: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/proc_status");
const RAMFS: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/ramfs");
const READ_STDIN: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/read_stdin");
const REPARENT: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/reparent");
const RR_TEST: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/rr_test");
const SHELL: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/shell");
const START_FIFTEEN_NEW_PROCESSES: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/start_fifteen_new_processes");
const START_FIVE_NEW_PROCESSES: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/start_five_new_processes");
const STAT: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/stat");
const WAIT: &[u8] =
    include_bytes_aligned::include_bytes_aligned!(32, "../../target/user_prog/wait");

pub fn init() {
    super::USER_PROGS.call_once(|| {
        let mut user_progs = alloc::collections::btree_map::BTreeMap::new();
        user_progs.insert("change_environ", CHANGE_ENVIRON);
        user_progs.insert("concurrency_stress", CONCURRENCY_STRESS);
        user_progs.insert("eat_mem", EAT_MEM);
        user_progs.insert("exec", EXEC);
        user_progs.insert("fd_target_test", FD_TARGET_TEST);
        user_progs.insert("fd_test", FD_TEST);
        user_progs.insert("fork", FORK);
        user_progs.insert("hello_world", HELLO_WORLD);
        user_progs.insert("init_proc", INIT_PROC);
        user_progs.insert("ls", LS);
        user_progs.insert("pipe", PIPE);
        user_progs.insert("proc_cmdline", PROC_CMDLINE);
        user_progs.insert("proc_demo", PROC_DEMO);
        user_progs.insert("proc_environ", PROC_ENVIRON);
        user_progs.insert("proc_maps", PROC_MAPS);
        user_progs.insert("proc_status", PROC_STATUS);
        user_progs.insert("ramfs", RAMFS);
        user_progs.insert("read_stdin", READ_STDIN);
        user_progs.insert("reparent", REPARENT);
        user_progs.insert("rr_test", RR_TEST);
        user_progs.insert("shell", SHELL);
        user_progs.insert("start_fifteen_new_processes", START_FIFTEEN_NEW_PROCESSES);
        user_progs.insert("start_five_new_processes", START_FIVE_NEW_PROCESSES);
        user_progs.insert("stat", STAT);
        user_progs.insert("wait", WAIT);
        user_progs
    });
}
