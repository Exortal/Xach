#![forbid(unsafe_code)]
use std::io;

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/Xach.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/Xach.ico")
        .set("ProductName", "Xach")
        .set("FileDescription", "Xach")
        .set("OriginalFilename", "Xach.exe")
        .set("InternalName", "Xach")
        .compile()
}
