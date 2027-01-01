// The manifest (today's controls, sharp text on every screen, no administrator) and the icon go into the program
fn main() {
    let d = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{d}\\Mac.manifest");
    println!("cargo:rustc-link-arg-bin=Mac={d}\\icon.res");
    println!("cargo:rustc-link-arg-bin=MacApps={d}\\drawer.res");
    for f in ["Mac.manifest", "icon.res", "drawer.res", "payload.bin", "plan.bin"] { println!("cargo:rerun-if-changed={f}"); }
}
