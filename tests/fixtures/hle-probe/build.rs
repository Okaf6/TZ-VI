fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:tzvi-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
