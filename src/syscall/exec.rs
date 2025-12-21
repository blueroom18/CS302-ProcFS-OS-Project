use core::ffi::CStr;

use alloc::{
    string::{String, ToString},
    sync::Arc,
    vec,
    vec::Vec,
};
use log::info;
use ostd::arch::cpu::context::UserContext;
use ostd::mm::{FallibleVmRead, FallibleVmWrite, Vaddr, VmReader, VmWriter};
use ostd::user::UserContextApi;

use crate::error::{Errno, Error, Result};
use crate::process::Process;
use crate::syscall::SyscallReturn;

pub fn sys_execve(
    path: Vaddr, /* &[u8] */
    argv: Vaddr, /* &[&str] */
    envp: Vaddr, /* &[&str] */
    current_process: &Arc<Process>,
    user_context: &mut UserContext,
) -> Result<SyscallReturn> {
    // Suppress verbose debug logging during execve in test runs.

    // The max file name: 255 bytes + 1(\0)
    const MAX_FILENAME_LENGTH: usize = 256;
    let mut buffer = vec![0u8; MAX_FILENAME_LENGTH];
    current_process
        .memory_space()
        .vm_space()
        .reader(path, MAX_FILENAME_LENGTH)
        .unwrap()
        .read_fallible(&mut VmWriter::from(&mut buffer as &mut [u8]))
        .unwrap();

    let exec_name = CStr::from_bytes_until_nul(&buffer)
        .unwrap()
        .to_str()
        .unwrap();

    info!("[SYS_EXECVE] Execute program path: {}", exec_name);

    let args = copy_user_args(argv, current_process)?;
    let env = copy_user_args(envp, current_process)?;
    let env_strings: Vec<String> = env
        .iter()
        .map(|entry| String::from_utf8_lossy(entry).to_string())
        .collect();

    let binary = crate::progs::lookup_progs(exec_name)?;

    // Do exec:
    // 1. Cleanup all the memory space, including heap
    // 2. Change the user context to zero
    // 3. Parse ELF and load program

    // Store cmdline bytes in process (NUL-separated, trailing NUL)
    let mut cmdline_bytes: Vec<u8> = Vec::new();
    for arg in args.iter() {
        cmdline_bytes.extend_from_slice(arg);
        cmdline_bytes.push(0u8);
    }
    current_process.set_cmdline_bytes(cmdline_bytes);
    current_process.replace_environ(env_strings);

    let mut new_context = current_process.exec(binary, exec_name);
    setup_user_stack(current_process, &mut new_context, &args, &env)?;
    *user_context = new_context;

    Ok(SyscallReturn(0 as _))
}

const MAX_ARG_COUNT: usize = 32;
const MAX_ARG_LENGTH: usize = 256;
const STACK_ALIGN: usize = 16;

fn copy_user_args(argv_addr: Vaddr, current_process: &Arc<Process>) -> Result<Vec<Vec<u8>>> {
    if argv_addr == 0 {
        return Ok(Vec::new());
    }

    let mut args = Vec::new();
    let ptr_size = core::mem::size_of::<usize>();

    for index in 0..MAX_ARG_COUNT {
        let ptr_addr = argv_addr + index * ptr_size;
        let value = match read_user_usize(current_process, ptr_addr) {
            Ok(v) => v,
            Err(_) => break,
        };
        if value == 0 {
            break;
        }
        let arg = read_user_cstring(current_process, value as Vaddr)?;
        args.push(arg);
    }

    Ok(args)
}

fn read_user_usize(current_process: &Arc<Process>, addr: Vaddr) -> Result<usize> {
    let mut buf = [0u8; core::mem::size_of::<usize>()];
    current_process
        .memory_space()
        .vm_space()
        .reader(addr, buf.len())
        .map_err(|_| Error::new(Errno::EFAULT))?
        .read_fallible(&mut VmWriter::from(&mut buf as &mut [u8]))
        .map_err(|_| Error::new(Errno::EFAULT))?;
    Ok(usize::from_ne_bytes(buf))
}

fn read_user_cstring(current_process: &Arc<Process>, addr: Vaddr) -> Result<Vec<u8>> {
    if addr == 0 {
        return Ok(Vec::new());
    }

    let vm_space = current_process.memory_space().vm_space();
    let mut out = Vec::new();

    for offset in 0..MAX_ARG_LENGTH {
        let mut byte = [0u8; 1];
        vm_space
            .reader(addr + offset, 1)
            .map_err(|_| Error::new(Errno::EFAULT))?
            .read_fallible(&mut VmWriter::from(&mut byte as &mut [u8]))
            .map_err(|_| Error::new(Errno::EFAULT))?;

        if byte[0] == 0 {
            return Ok(out);
        }
        out.push(byte[0]);
    }

    Err(Error::new(Errno::ENAMETOOLONG))
}

fn setup_user_stack(
    current_process: &Arc<Process>,
    user_context: &mut UserContext,
    args: &[Vec<u8>],
    env: &[Vec<u8>],
) -> Result<()> {
    let vm_space = current_process.memory_space().vm_space();
    let mut sp = user_context.stack_pointer();
    let mut arg_ptrs = Vec::new();
    let mut env_ptrs = Vec::new();

    push_strings(&vm_space, &mut sp, args, &mut arg_ptrs)?;
    push_strings(&vm_space, &mut sp, env, &mut env_ptrs)?;

    sp = align_down(sp, STACK_ALIGN);

    let ptr_size = core::mem::size_of::<usize>();
    sp -= ptr_size;
    write_usize(&vm_space, sp, 0)?; // envp terminator
    for ptr in env_ptrs.iter() {
        sp -= ptr_size;
        write_usize(&vm_space, sp, *ptr)?;
    }
    let envp_addr = sp;

    sp -= ptr_size;
    write_usize(&vm_space, sp, 0)?; // argv terminator
    for ptr in arg_ptrs.iter() {
        sp -= ptr_size;
        write_usize(&vm_space, sp, *ptr)?;
    }
    let argv_addr = sp;

    sp -= ptr_size;
    write_usize(&vm_space, sp, arg_ptrs.len())?; // argc

    user_context.set_stack_pointer(sp);
    user_context.set_a1(argv_addr);
    user_context.set_a2(envp_addr);
    Ok(())
}

fn push_strings(
    vm_space: &ostd::mm::VmSpace,
    sp: &mut usize,
    items: &[Vec<u8>],
    out_ptrs: &mut Vec<usize>,
) -> Result<()> {
    for item in items.iter().rev() {
        let len = item.len() + 1;
        if len > MAX_ARG_LENGTH {
            return Err(Error::new(Errno::E2BIG));
        }
        *sp -= len;
        let mut writer = vm_space
            .writer(*sp, len)
            .map_err(|_| Error::new(Errno::EFAULT))?;
        if !item.is_empty() {
            writer
                .write_fallible(&mut VmReader::from(item.as_slice()))
                .map_err(|_| Error::new(Errno::EFAULT))?;
        }
        writer
            .write_val(&0u8)
            .map_err(|_| Error::new(Errno::EFAULT))?;
        out_ptrs.push(*sp);
    }
    Ok(())
}

fn write_usize(vm_space: &ostd::mm::VmSpace, addr: usize, value: usize) -> Result<()> {
    let mut writer = vm_space
        .writer(addr, core::mem::size_of::<usize>())
        .map_err(|_| Error::new(Errno::EFAULT))?;
    writer
        .write_val(&value)
        .map(|_| ())
        .map_err(|_| Error::new(Errno::EFAULT))
}

fn align_down(value: usize, align: usize) -> usize {
    value & !(align - 1)
}
