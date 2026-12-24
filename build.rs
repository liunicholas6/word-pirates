fn main() {
    // The web page is baked into the program, so rebuild when it changes.
    println!("cargo:rerun-if-changed=web/dist");
}
