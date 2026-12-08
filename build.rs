//! Links the system libraries used through hand-written FFI: libpam (lockscreen) and
//! libpolkit-agent-1 (polkit agent). pkg-config supplies the search paths when available.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if pkg_config::probe_library("polkit-agent-1").is_err() {
        println!("cargo:warning=pkg-config could not find polkit-agent-1; linking by name");
    }
    // libpam rarely ships a .pc file; the `#[link(name = "pam")]` attribute links it.
    let _ = pkg_config::Config::new().cargo_metadata(true).probe("pam");
}
