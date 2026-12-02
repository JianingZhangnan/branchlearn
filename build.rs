use std::{env, fs, path::Path};
fn main() {
    println!("cargo:rerun-if-changed=agy-plugin");
    fn walk(root: &Path, dir: &Path, out: &mut String) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push_str(&format!(
                    "({rel:?}, include_bytes!({:?})),\n",
                    p.canonicalize().unwrap().to_string_lossy()
                ));
            }
        }
    }
    let mut code = "pub const PLUGIN_FILES: &[(&str,&[u8])] = &[\n".to_string();
    walk(Path::new("agy-plugin"), Path::new("agy-plugin"), &mut code);
    code.push_str("];\n");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("plugin_files.rs"),
        code,
    )
    .unwrap();
}
