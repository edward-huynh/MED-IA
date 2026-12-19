//! Write the standard fixture set to a directory: `cargo run -p opt-media-fixtures --example dump -- DIR [--big]`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().expect("usage: dump DIR [--big]");
    let big = args.iter().any(|a| a == "--big");
    std::fs::create_dir_all(dir).expect("create dir");
    for f in opt_media_fixtures::all(big) {
        std::fs::write(std::path::Path::new(dir).join(f.name), &f.bytes).expect("write");
        println!("{} {} bytes", f.name, f.bytes.len());
    }
}
