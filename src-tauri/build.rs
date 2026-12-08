fn main() {
    // Android: the audio backend (oboe, C++) needs the C++ runtime; link it into the app
    // statically so no libc++_shared.so has to ship next to it
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-lib=c++_static");
        println!("cargo:rustc-link-lib=c++abi");
    }
    tauri_build::build()
}
