extern crate libc;

use std::fmt;

use core::mem::size_of;
use core::ptr;
use std::cmp;
use std::io::{self, BufRead};
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, TryFromBytes};

#[derive(Debug, TryFromBytes, IntoBytes, KnownLayout, Immutable, PartialEq)]
#[repr(u32)]
enum IsTaken {
    Taken = 0xDEAD_BEEF,
    NotTaken = 0xDEAD_C0DE,
}

impl fmt::Display for IsTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IsTaken::Taken => write!(f, "used"),
            IsTaken::NotTaken => write!(f, "free"),
        }
    }
}

#[derive(Debug, TryFromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
struct UsedBlock {
    size: u32,
    taken: IsTaken,
}
const HEADER_SZ: u32 = size_of::<UsedBlock>() as u32;

impl UsedBlock {
    fn set(&mut self, size: u32) {
        self.size = size;
        self.taken = IsTaken::Taken;
    }
}

#[derive(Debug, TryFromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
struct FreeBlock {
    size: u32,
    taken: IsTaken,
    next: u32,
    prev: u32,
}

impl FreeBlock {
    fn set(&mut self, next: u32, prev: u32) {
        self.taken = IsTaken::NotTaken;
        self.next = next;
        self.prev = prev;
    }
    
    fn set_init(&mut self, size: u32, next: u32, prev: u32) {
        self.size = size;
        self.taken = IsTaken::NotTaken;
        self.next = next;
        self.prev = prev;
    }
}

#[derive(Debug, FromBytes, IntoBytes, KnownLayout, Immutable)]
#[repr(C)]
struct FreeListMeta {
    size: u32,
    free_list: u32,
}

const HEAP_BASE: u32 = size_of::<FreeListMeta>() as u32;

impl FreeListMeta {
    fn set(&mut self, size: u32) {
        self.size = size;
        self.free_list = HEAP_BASE;
    }
}

#[derive(Debug)]
struct FreeList {
    heap: *mut u8,
}

impl fmt::Display for FreeList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.heap.is_null() {
            write!(f, "NULL")
        } else {
            let metadata: &mut FreeListMeta = unsafe { &mut *(self.heap.cast::<FreeListMeta>()) };
            writeln!(f, "FreeList:")?;
            writeln!(f, "\tsize: {}", metadata.size)?;
            writeln!(f, "\tfree-list: {}", metadata.free_list)?;

            let mut next = metadata.free_list;
            while next != 0 {
                let free_block: &FreeBlock = unsafe {
                    &*(self.heap.add(usize::try_from(next).unwrap()).cast::<FreeBlock>())
                };
                writeln!(
                    f,
                    "\t\tsize: {}, prev: {}, next: {}",
                    free_block.size, free_block.prev, free_block.next
                )?;
                next = free_block.next;
            }

            Ok(())
        }
    }
}

const MINP: u32 = 16;

impl FreeList {
    fn new() -> Self {
        Self {
            heap: ptr::null_mut(),
        }
    }

    fn is_splittable(block: &FreeBlock, request: u32) -> bool {
        let size = block.size; 

        let (_, overflow) = size.overflowing_sub(request + HEADER_SZ + MINP);

        !overflow
    }

    fn init(&mut self, size: u32) -> Result<(), ()> {
        let size_to_request = size + u32::try_from(size_of::<FreeListMeta>()).unwrap();

        let ptr = unsafe {
            libc::mmap(
                ptr::null_mut(),
                usize::try_from(size_to_request).unwrap(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1, // No file descriptor
                0,  // Offset is 0 for anonymous mappings
            )
        };

        if ptr == libc::MAP_FAILED {
            return Err(());
        }

        self.heap = ptr.cast::<u8>();

        let metadata: &mut FreeListMeta = unsafe { &mut *(self.heap.cast::<FreeListMeta>()) };
        metadata.set(size);

        let block: &mut FreeBlock = unsafe {
            &mut *(self.heap.add(usize::try_from(HEAP_BASE).unwrap()).cast::<FreeBlock>())
        };
        block.set_init(size - HEADER_SZ, 0, 0);

        println!("OK");

        Ok(())
    }

    fn print_blocks(&self) {
        if self.heap.is_null() {
            println!("OOM");
        }

        let metadata: &mut FreeListMeta = unsafe { &mut *(self.heap.cast::<FreeListMeta>()) };
        let mut addr = HEAP_BASE;
        while addr < metadata.size {
            let cur_block: &FreeBlock = unsafe {
                & *(self.heap.add(usize::try_from(addr).unwrap()).cast::<FreeBlock>())
            };

            println!("{}:{}:{}", addr, cur_block.size, cur_block.taken);

            addr += cur_block.size + HEADER_SZ;
        }
    }

    fn alloc(&mut self, size: u32) {
        if self.heap.is_null() {
            println!("OOM");
        }

        let metadata: &mut FreeListMeta = unsafe { &mut *(self.heap.cast::<FreeListMeta>()) };

        // 1. Look for a whole big enough
        let mut prev_link = 0u32;
        let mut cur_link = metadata.free_list;
        while cur_link != 0 {
            let cur_block: &mut FreeBlock = unsafe {
                &mut *(self.heap.add(usize::try_from(cur_link).unwrap()).cast::<FreeBlock>())
            };

            // We found a block that fits!
            if cur_block.size >= size {
                // Do we need to split this??
                if Self::is_splittable(cur_block, size) {
                    let other_block: &mut FreeBlock = unsafe {
                        &mut *(self.heap.add(usize::try_from(cur_link + size + HEADER_SZ).unwrap()).cast::<FreeBlock>())
                    };

                    // Inserting the block at the head
                    // Most likely will be a largish block so next alloc will quickly grab the
                    // largest block. Unsure if that is a good thing or not
                    other_block.size = cur_block.size - HEADER_SZ - size;
                    other_block.set(cur_link, 0);
                    metadata.free_list = cur_link + size + HEADER_SZ;

                    cur_block.prev = metadata.free_list;
                    cur_block.size = size;
                    prev_link = metadata.free_list;
                }

                // println!("TEST: {}", self);

                cur_block.taken = IsTaken::Taken;

                // We are at head of the list
                if prev_link == 0 {
                    // Remove this node from the list
                    metadata.free_list = cur_block.next;

                    // If there is a next node, fix the pointers
                    if cur_block.next != 0 {
                        let next_block: &mut FreeBlock = unsafe {
                            &mut *(self.heap.add(usize::try_from(cur_block.next).unwrap()).cast::<FreeBlock>())
                        };
                        next_block.prev = 0;
                    }
                }
                // We are not at the head
                else {
                    let prev_block: &mut FreeBlock = unsafe {
                        &mut *(self.heap.add(usize::try_from(prev_link).unwrap()).cast::<FreeBlock>())
                    };
                    prev_block.next = cur_block.next;

                    // If there is a next node, fix the pointers
                    if cur_block.next != 0 {
                        let next_block: &mut FreeBlock = unsafe {
                            &mut *(self.heap.add(usize::try_from(cur_block.next).unwrap()).cast::<FreeBlock>())
                        };
                        next_block.prev = prev_link;
                    }
                }

                println!("{}", cur_link + 8 - HEAP_BASE);

                return;
            }

            prev_link = cur_link;
            cur_link = cur_block.next;
        }
    }

    fn free(&mut self, addr: u32) {
        if self.heap.is_null() {
            println!("OOM");
        }

        let metadata: &mut FreeListMeta = unsafe { &mut *(self.heap.cast::<FreeListMeta>()) };

        let header_addr = addr - 8 + HEAP_BASE;
        let free_block: &mut FreeBlock = unsafe {
            &mut *(self.heap.add(usize::try_from(header_addr).unwrap()).cast::<FreeBlock>())
        };

        if free_block.taken != IsTaken::Taken {
            println!("BAD");
            return;
        }

        let mut free: &mut FreeBlock = unsafe {
            &mut *(self.heap.add(usize::try_from(metadata.free_list).unwrap()).cast::<FreeBlock>())
        };
        let mut free_addr = metadata.free_list;

        while free.next != 0 {
            free_addr = free.next;
            free = unsafe {
                &mut *(self.heap.add(usize::try_from(free_addr).unwrap()).cast::<FreeBlock>())
            };
        }

        free.next = header_addr;
        free_block.set(0, free_addr);

        println!("OK");
    }
}

fn main() {
    let mut alloc = FreeList::new();

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let l = line.unwrap();
        if l.is_empty() {
            continue;
        }
        let cmd: Vec<&str> = l.split(' ').collect();

        match cmd[0] {
            "INIT" => alloc.init(cmd[1].parse().unwrap()).expect("Init failed"),
            "ALLOC" => alloc.alloc(cmd[1].parse().unwrap()),
            "FREE" => alloc.free(cmd[1].parse().unwrap()),
            "BLOCKS" => alloc.print_blocks(),
            _ => {}
        }

        // println!("{}", alloc);
    }
}
