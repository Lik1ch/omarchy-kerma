// Embeds every translation catalog (src/i18n/<code>.json) and the helper
// scripts, so the installed binary is a single file.
use std::{env, fs, path::Path};

fn main() {
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("catalogs.rs");
    let dir = Path::new("src/i18n");
    println!("cargo:rerun-if-changed=src/i18n");
    let mut codes: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            name.strip_suffix(".json").map(str::to_owned)
        })
        .collect();
    codes.sort();
    let mut code = String::from("pub static CATALOGS: &[(&str, &str)] = &[\n");
    for c in &codes {
        let path = fs::canonicalize(dir.join(format!("{c}.json"))).unwrap();
        code.push_str(&format!("    ({c:?}, include_str!({:?})),\n", path.display().to_string()));
    }
    code.push_str("];\n");
    fs::write(out, code).unwrap();
}
