// A Luau compiler and nothing else, built against one luau0-src release: reads source on stdin,
// writes bytecode on stdout. -O<n> and -g<n> as luau-compile takes them. Every other option is
// left at zero, so the build works with each release's lua_CompileOptions (they all start with
// the optimization and debug levels). A syntax error comes out as luau_compile gives it: a chunk
// whose first byte is 0, then the message
use std::io::{Read, Write};
use std::os::raw::{c_char, c_int};

extern "C" {
    fn luau_compile(source: *const c_char, size: usize, options: *mut c_int, outsize: *mut usize) -> *mut c_char;
    fn free(p: *mut std::ffi::c_void);
}

fn main() {
    let (mut opt, mut debug) = (1, 1);
    for arg in std::env::args().skip(1) {
        if let Some(n) = arg.strip_prefix("-O") {
            opt = n.parse().expect("-O<level>");
        } else if let Some(n) = arg.strip_prefix("-g") {
            debug = n.parse().expect("-g<level>");
        }
    }
    let mut source = Vec::new();
    std::io::stdin().read_to_end(&mut source).expect("read stdin");
    // room for any release's options struct, all zero past the two levels
    let mut options = [0u64; 64];
    let ints = options.as_mut_ptr() as *mut c_int;
    let mut size = 0usize;
    let bytes = unsafe {
        *ints = opt;
        *ints.add(1) = debug;
        let out = luau_compile(source.as_ptr() as *const c_char, source.len(), ints, &mut size);
        let bytes = std::slice::from_raw_parts(out as *const u8, size).to_vec();
        free(out as *mut _);
        bytes
    };
    std::io::stdout().write_all(&bytes).expect("write stdout");
}
