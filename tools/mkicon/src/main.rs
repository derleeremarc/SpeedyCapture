//! Erzeugt aus assets/speedycapture.svg das Windows-ICO und die PNGs.
use std::path::Path;

fn tree(svg: &str) -> resvg::usvg::Tree {
    let opt = resvg::usvg::Options::default();
    resvg::usvg::Tree::from_data(svg.as_bytes(), &opt).expect("SVG parsen")
}

fn render(tree: &resvg::usvg::Tree, size: u32) -> resvg::tiny_skia::Pixmap {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / tree.size().width();
    resvg::render(tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let assets = root.join("assets");
    let svg = std::fs::read_to_string(assets.join("speedycapture.svg")).expect("SVG lesen");
    let full = tree(&svg);
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        let pm = render(&full, size);
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        for p in pm.pixels() {
            let c = p.demultiply();
            rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        dir.add_entry(ico::IconDirEntry::encode(&ico::IconImage::from_rgba_data(size, size, rgba)).unwrap());
    }
    dir.write(std::fs::File::create(assets.join("speedycapture.ico")).unwrap()).unwrap();
    render(&full, 256).save_png(assets.join("speedycapture-256.png")).unwrap();
    render(&full, 64).save_png(assets.join("speedycapture-64.png")).unwrap();
    println!("Icons geschrieben.");
}
