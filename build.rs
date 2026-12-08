// Compiles native/fastcalls.cpp, the fast-path side of the call tracer (see the file). It reads
// Luau's internal headers, so it's built against the very Luau source mlua builds (the pinned
// luau0-src, found through cargo metadata) and with the defines luau0-src builds it with: a
// different LUA_VECTOR_SIZE, for one, would read every value at the wrong offsets. luau.rs checks
// the result at startup.

use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=native/fastcalls.cpp");
    println!("cargo:rerun-if-changed=Cargo.lock");
    let luau = luau_source().join("luau");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .warnings(false)
        .include(luau.join("Common").join("include"))
        .include(luau.join("VM").join("include"))
        .include(luau.join("VM").join("src"))
        // as luau0-src's Build defaults, which mlua-sys keeps (max C stack and vector size set
        // to the same values, no longjmp, no codegen)
        .define("LUAI_MAXCSTACK", "1000000")
        .define("LUA_VECTOR_SIZE", "3")
        .define("LUA_API", "extern \"C\"")
        .file("native/fastcalls.cpp")
        .compile("rosetta_fastcalls");
}

// the directory of the luau0-src package this build resolved
fn luau_source() -> PathBuf {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--manifest-path"])
        .arg(PathBuf::from(&manifest).join("Cargo.toml"))
        .output()
        .expect("run cargo metadata");
    assert!(output.status.success(), "cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("cargo metadata's JSON");
    let package = metadata["packages"]
        .as_array()
        .and_then(|packages| packages.iter().find(|p| p["name"] == "luau0-src"))
        .expect("luau0-src among the packages");
    PathBuf::from(package["manifest_path"].as_str().expect("its manifest path")).parent().expect("its directory").to_path_buf()
}
