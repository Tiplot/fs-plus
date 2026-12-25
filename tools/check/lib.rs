//! Petits calculs dont le résultat doit être identique en WebAssembly et en JavaScript.

use std::hint::black_box;

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(bytes.len() as u32, |h, &b| h.wrapping_mul(31).wrapping_add(b as u32))
}

#[no_mangle]
pub extern "C" fn check(i: u32) -> u32 {
    let (word, n, x) = (black_box("verre"), black_box(1234u32), black_box(0.6875f64));
    match i {
        0 => sum(word.to_owned().as_bytes()),
 1 => sum((word.to_owned() + word).as_bytes()),
 2 => sum(n.to_string().as_bytes()),
        3 => sum(format!("{word}").as_bytes()),
        4 => sum(format!("fsplus:{word}:{n}").as_bytes()),
        5 => sum(format!("{x:.3}|{x}|{:.0}", x * 100.0).as_bytes()),
        6 => sum(&black_box(vec![7u8; 100]).clone()),
        7 => black_box("0.69").parse::<f64>().map_or(0, |v| (v * 1000.0) as u32),
        8 => black_box(-1.5f64) as i8 as i32 as u32,
        9 => black_box(200u8) as i8 as i32 as u32,
 10 => (black_box(3.0f64).hypot(4.0) * 10.0) as u32,
        11 => sum(format!("{:?}", Some(word)).as_bytes()),
        // Force la mémoire à grandir.
 12 => sum(&black_box(vec![3u8; 4 << 20])),
        _ => u32::MAX,
    }
}
