fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:TZ-VI-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
