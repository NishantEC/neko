//! The picture the real-CLI scenario attaches: a red square with a word, which must decode as a PNG (and, looked at, read ACME).

use neko_app::scenes::attach::word_png;

#[test]
fn the_word_picture_is_a_png_of_the_right_size() {
    let png = word_png("ACME", 240);
    let img = rune::image::png_rgba8(&png).expect("a PNG");
    assert_eq!(img.dimensions(), (240, 240));
    // Red ground, white letters.
    assert_eq!(img.get_pixel(2, 2).0, [200, 30, 30, 255]);
    assert!(img.pixels().any(|p| p.0 == [255, 255, 255, 255]));
    if let Some(dir) = std::env::var_os("NEKO_WORD_PNG_OUT") {
        std::fs::write(std::path::Path::new(&dir).join("acme.png"), png).unwrap();
    }
}
