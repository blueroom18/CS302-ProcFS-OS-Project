use align_ext::AlignExt;
use alloc::string::ToString;
use log::debug;
use ostd::{
    arch::cpu::context::UserContext,
    mm::{PAGE_SIZE, PageFlags, VmIo},
    user::UserContextApi,
};

use crate::{
    mm::{MemorySpace, VmMapping},
    process::USER_STACK_SIZE,
};

const USER_STACK_TOP: usize = 0x40_0000_0000 - 10 * PAGE_SIZE;
const USER_STACK_ENTRY_RESERVE: usize = 32;
const USER_STACK_HEADROOM: usize = 4 * PAGE_SIZE;

pub fn load_user_space(
    program: &[u8],
    memory_space: &MemorySpace,
    path_hint: Option<&str>,
) -> UserContext {
    let mut user_context = UserContext::default();
    parse_elf(program, &memory_space, &mut user_context, path_hint);
    user_context
}

pub fn create_user_space(program: &[u8], path_hint: Option<&str>) -> (MemorySpace, UserContext) {
    let memory_space = MemorySpace::new();
    let mut user_context = UserContext::default();

    parse_elf(program, &memory_space, &mut user_context, path_hint);
    (memory_space, user_context)
}

fn pseudo_inode_for_path(path: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    path.bytes().fold(FNV_OFFSET, |hash, b| {
        (hash ^ b as u64).wrapping_mul(FNV_PRIME)
    })
}

fn parse_elf(
    input: &[u8],
    memory_space: &MemorySpace,
    user_cpu_state: &mut UserContext,
    path_hint: Option<&str>,
) {
    let header = xmas_elf::header::parse_header(input).unwrap();

    let pt2 = header.pt2;
    let ph_count = pt2.ph_count();

    let mapped_path = path_hint.map(|s| s.to_string());
    let file_inode = mapped_path
        .as_ref()
        .map(|p| pseudo_inode_for_path(p))
        .unwrap_or(0);
    let (dev_major, dev_minor) = (1u32, 0u32);

    // First, map each ph
    for index in 0..ph_count {
        let program_header = xmas_elf::program::parse_program_header(input, header, index).unwrap();
        let ph64 = match program_header {
            xmas_elf::program::ProgramHeader::Ph64(ph64) => *ph64,
            xmas_elf::program::ProgramHeader::Ph32(_) => {
                todo!("Not 64 byte executable")
            }
        };
        if let Ok(typ) = ph64.get_type() {
            if typ == xmas_elf::program::Type::Load {
                let raw_start_addr = ph64.virtual_addr;
                let raw_end_addr = ph64.virtual_addr + ph64.mem_size;

                let start_addr = (raw_start_addr as usize).align_down(PAGE_SIZE);
                let end_addr = (raw_end_addr as usize).align_up(PAGE_SIZE);

                debug!(
                    "Mapping elf, raw_start_addr: {:x?}, raw_end_addr: {:x?}, mem_size: {:x?}, file_size: {:x?}",
                    raw_start_addr, raw_end_addr, ph64.mem_size, ph64.file_size
                );

                let mut perms = PageFlags::empty();
                if ph64.flags.is_execute() {
                    perms |= PageFlags::X;
                }
                if ph64.flags.is_read() {
                    perms |= PageFlags::R;
                }
                if ph64.flags.is_write() {
                    perms |= PageFlags::W;
                }
                // __stack_chk_fail
                let nframes = (end_addr - start_addr) / PAGE_SIZE;
                let offset_page = (ph64.offset as usize).align_down(PAGE_SIZE) as u64;
                let loaded_bytes = ph64.file_size as usize;
                let mapping = VmMapping::new(start_addr, nframes, perms).with_backing(
                    offset_page,
                    dev_major,
                    dev_minor,
                    file_inode,
                    mapped_path.clone(),
                    loaded_bytes,
                );
                let frames = memory_space.map(mapping);

                let copy_bytes =
                    &input[ph64.offset as usize..(ph64.offset + ph64.file_size) as usize];

                frames
                    .write_bytes(raw_start_addr as usize - start_addr, copy_bytes)
                    .unwrap();
            }
        }
    }

    // Second, init the user stack with addr: USER_STACK_TOP - USER_STACK_SIZE.
    let stack_low = USER_STACK_TOP - USER_STACK_SIZE;
    let mut stack_mapping = VmMapping::new(stack_low, USER_STACK_SIZE / PAGE_SIZE, PageFlags::RW);
    stack_mapping.set_pathname("[stack]");
    memory_space.map(stack_mapping);
    let initial_sp = USER_STACK_TOP - USER_STACK_HEADROOM - USER_STACK_ENTRY_RESERVE;
    user_cpu_state.set_stack_pointer(initial_sp.align_down(16));
    user_cpu_state.set_instruction_pointer(header.pt2.entry_point() as usize);

    // Third, map the 0 address
    let mut zero_mapping = VmMapping::new(0, 1, PageFlags::RW);
    zero_mapping.set_pathname("[zero-page]");
    memory_space.map(zero_mapping);
}
