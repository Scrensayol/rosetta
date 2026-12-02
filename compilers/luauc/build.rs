// Links the release's static libraries as one group: old luau0-src releases list them in an
// order the linker can't resolve in one pass (the compiler needs the AST library after it)
fn main() {
    let artifacts = luau0_src::Build::new().build();
    println!("cargo:rustc-link-arg=-Wl,--start-group");
    for lib in artifacts.libs() {
        println!("cargo:rustc-link-arg={}/lib{}.a", artifacts.lib_dir().display(), lib);
    }
    println!("cargo:rustc-link-arg=-Wl,--end-group");
    // after the group, so it resolves what the libraries need
    println!("cargo:rustc-link-arg=-lstdc++");
    println!("cargo:rustc-link-arg=-lm");
}
