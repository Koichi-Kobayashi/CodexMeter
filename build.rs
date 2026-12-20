// SPDX-License-Identifier: MIT

fn main() {
    slint_build::compile("ui/main.slint").unwrap();
    let mut ico = vec![0, 0, 1, 0, 1, 0, 32, 32, 0, 0, 1, 0, 32, 0];
    for n in [4264u32, 22, 40, 32, 64, 2097153, 0, 4096, 0, 0, 0, 0] {
        ico.extend(n.to_le_bytes())
    }
    // The ICO stores bottom-up BGRA. Slint needs the same pixels as top-down RGBA.
    let mut rgba = [0u8; 32 * 32 * 4];
    for row in 0..32i32 {
        for x in 0..32i32 {
            let y = 31 - row;
            let d = (x - 16).abs();
            let v = (y - 16).abs();
            let on = ((d + v - 11).abs() <= 1 && v <= 5) || (x * 3 + y - 63).abs() <= 3 && v < 9;
            let a = if (d - 9).max(0).pow(2) + (v - 9).max(0).pow(2) > 49 {
                0
            } else {
                255
            };
            let [b, g, r, a] = if on {
                [255, 250, 240, a]
            } else {
                [205, 143 - y as u8 * 3, 71, a]
            };
            ico.extend([b, g, r, a]);
            let pos = (y * 32 + x) as usize * 4;
            rgba[pos..pos + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    ico.extend([0u8; 128]);
    let dest = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("meter.ico");
    std::fs::write(&dest, ico).unwrap();
    std::fs::write(dest.with_extension("rgba"), rgba).unwrap();
    winresource::WindowsResource::new()
        .set_icon(dest.to_str().unwrap())
        .set("ProductName", "Codex Meter")
        .set("FileDescription", "Codex Meter")
        .compile()
        .unwrap();
}
