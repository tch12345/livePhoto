fn main() {
    // Test programs link the Swift bridge, so they need the system Swift runtime path.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}
