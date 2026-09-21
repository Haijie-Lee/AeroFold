use std::fs::File;
use std::io::Read;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("usage: rust-poc <file>");
    let mut f = File::open(&path).expect("open");
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 8 * 1024 * 1024];
    let t0 = Instant::now();
    let mut total: u64 = 0;
    loop {
        let n = f.read(&mut buf).expect("read");
        if n == 0 { break; }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    let el = t0.elapsed().as_secs_f64();
    let hash = hasher.finalize();
    let peak = memory_stats::memory_stats().map(|u| u.physical_mem).unwrap_or(0);
    println!("bytes={} elapsed_s={:.3} throughput_MBps={:.1} peak_mem_MB={:.1} hash={}",
        total, el, total as f64 / el / 1e6, peak as f64 / 1e6, &hash.to_hex()[..16]);
}
