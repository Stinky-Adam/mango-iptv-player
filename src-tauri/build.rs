/// Not in git, as this project is public.
const TMDB_KEY: &str = "tmdb-key.txt";

fn main() {
    // Also when it isn't there yet, or the program stays without the key after it's added.
    println!("cargo:rerun-if-changed={TMDB_KEY}");
    if let Ok(text) = std::fs::read_to_string(TMDB_KEY) {
        let key = text.trim().trim_start_matches('\u{feff}');
        // Nothing else may get in, as each line is an order to the compiler.
        assert!(key.chars().all(|x| x.is_ascii_alphanumeric() || "._-".contains(x)), "{TMDB_KEY} should only have the key in it");
        if !key.is_empty() {
            println!("cargo:rustc-env=TMDB_KEY={key}");
        }
    }
    tauri_build::build()
}
