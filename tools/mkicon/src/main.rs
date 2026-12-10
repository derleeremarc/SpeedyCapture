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

    // Linux: PNG-Symbole für hicolor (Menüeintrag, Taskleiste)
    let lin = assets.join("linux");
    std::fs::create_dir_all(&lin).unwrap();
    for size in [32u32, 48, 64, 128, 256, 512] {
        render(&full, size).save_png(lin.join(format!("speedycapture-{size}.png"))).unwrap();
    }

    // macOS: ICNS nach Apples Raster – Symbol 824 von 1024 px, mit Rand und weichem Schatten
    let open_end = svg.find('>').unwrap() + 1;
    let whole = &svg[open_end..svg.rfind("</svg>").unwrap()];
    let mac_svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:c2pa="http://c2pa.org/manifest" viewBox="0 0 1024 1024"><defs><filter id="s" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="12"/></filter></defs><rect x="100" y="114" width="824" height="824" rx="180" fill="#000" opacity="0.30" filter="url(#s)"/><g transform="translate(100 100) scale(1.609375)">{whole}</g></svg>"##
    );
    let mac = tree(&mac_svg);
    let mut icns: Vec<u8> = Vec::new();
    for (kind, size) in [
        (b"icp4", 16u32),
        (b"icp5", 32),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic07", 128),
        (b"ic13", 256),
        (b"ic08", 256),
        (b"ic14", 512),
        (b"ic09", 512),
        (b"ic10", 1024),
    ] {
        let png = render(&mac, size).encode_png().unwrap();
        icns.extend_from_slice(kind);
        icns.extend_from_slice(&(png.len() as u32 + 8).to_be_bytes());
        icns.extend_from_slice(&png);
    }
    let mut file = b"icns".to_vec();
    file.extend_from_slice(&(icns.len() as u32 + 8).to_be_bytes());
    file.extend_from_slice(&icns);
    std::fs::write(assets.join("speedycapture.icns"), file).unwrap();
    println!("Icons geschrieben.");
}
