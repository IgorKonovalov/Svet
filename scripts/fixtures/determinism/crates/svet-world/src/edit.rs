//! Seeded: three findings, one per rule, on lines 9, 14 and 19. The rest of the file is
//! silent: tokens in comments and strings, a tuple index, a range, a hex literal, `env!`.

// thread::spawn, std::env::var and f32 in a comment are not uses.
const NOTE: &str = "thread::spawn std::env::var 1.5 f32";
const HEX: u32 = 0x1e3;

pub fn spread(jobs: Vec<u32>) {
    let _ = std::thread::spawn(move || jobs.len());
}

pub fn radius() -> u32 {
    let built = env!("CARGO_PKG_NAME").len() as u32;
    let scale = std::env::var("SCALE").map_or(1, |s| s.len() as u32);
    built + scale
}

pub fn centre(p: ((i32, i32), i32)) -> i32 {
    let half = p.0.1 as f32;
    let mut sum = 0;
    for k in 0..2 {
        sum += k;
    }
    sum + half as i32 + HEX as i32 + NOTE.len() as i32
}
