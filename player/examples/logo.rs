//! logo GAME OUT.ppm: the title logo in a game's file, over grey.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let title = zakuro_fs::Title::load(std::path::Path::new(&args[0])).unwrap();
    let logo = player::logo::logo(&title.exefs_file("banner").expect("no banner")).expect("no logo");
    let mut out = format!("P6 {} {} 255\n", logo.width, logo.height).into_bytes();
    for [r, g, b, a] in logo.rgba {
        out.extend([r, g, b].map(|c| ((u32::from(c) * u32::from(a) + 90 * (255 - u32::from(a))) / 255) as u8));
    }
    std::fs::write(&args[1], out).unwrap();
}
