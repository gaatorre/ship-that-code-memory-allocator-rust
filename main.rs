use std::io::{self, BufRead};

const HDR: i64 = 8; // header bytes before every block's data
const MINP: i64 = 16; // smallest payload

struct Block {
    addr: i64, // data address
    size: i64,
    free: bool,
}

fn alloc(blocks: &mut Vec<Block>, n: i64) -> i64 {
    let m = if n > MINP { n } else { MINP };
    for i in 0..blocks.len() {
        if blocks[i].free && blocks[i].size >= m {
            let rem = blocks[i].size - m - HDR;
            if rem >= MINP {
                let rest = Block { addr: blocks[i].addr + m + HDR, size: rem, free: true };
                blocks.insert(i + 1, rest);
                blocks[i].size = m;
            }
            blocks[i].free = false;
            return blocks[i].addr;
        }
    }
    -1
}

fn coalesce(blocks: &mut Vec<Block>) {
    let mut cur = 0;

    while cur < blocks.len() && (cur + 1) < blocks.len() {
        if blocks[cur].free && blocks[cur + 1].free {
            let new_size = HDR + blocks[cur].size + blocks[cur + 1].size;
            let cur_block = blocks.get_mut(cur).unwrap(); 

            cur_block.size = new_size;
            blocks.remove(cur + 1);
        } else {
            cur += 1;
        }
    }
}

fn free(blocks: &mut Vec<Block>, addr: i64) -> bool {
    for i in 0..blocks.len() {
        if blocks[i].addr == addr && !blocks[i].free {
            blocks[i].free = true;
            coalesce(blocks);
            return true;
        }
    }
    false
}

fn main() {
    let stdin = io::stdin();
    let mut blocks: Vec<Block> = Vec::new();
    let mut out = String::new();

    for line in stdin.lock().lines() {
        let l = line.unwrap();
        let parts: Vec<&str> = l.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        let arg: i64 = if parts.len() > 1 { parts[1].parse().unwrap() } else { 0 };
        match parts[0] {
            "INIT" => {
                blocks.clear();
                blocks.push(Block { addr: HDR, size: arg - HDR, free: true });
                out.push_str("OK\n");
            }
            "ALLOC" => {
                let r = alloc(&mut blocks, arg);
                if r < 0 {
                    out.push_str("OOM\n");
                } else {
                    out.push_str(&format!("{}\n", r));
                }
            }
            "FREE" => {
                if free(&mut blocks, arg) {
                    out.push_str("OK\n");
                } else {
                    out.push_str("BAD\n");
                }
            }
            "BLOCKS" => {
                for b in blocks.iter() {
                    let state = if b.free { "free" } else { "used" };
                    out.push_str(&format!("{}:{}:{}\n", b.addr, b.size, state));
                }
            }
            "LARGEST" => {
                let mut best = 0;
                for b in blocks.iter() {
                    if b.free && b.size > best {
                        best = b.size;
                    }
                }
                out.push_str(&format!("{}\n", best));
            }
            _ => {}
        }
    }
    print!("{}", out);
}
