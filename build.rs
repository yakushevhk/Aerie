fn main() {
    #[cfg(target_os = "linux")]
    {
        println!("cargo:rerun-if-changed=compat/libstdcxx_string_replace_cold.cc");
        let objects = cc::Build::new()
            .cpp(true)
            .file("compat/libstdcxx_string_replace_cold.cc")
            .compile_intermediates();
        for object in objects {
            println!("cargo:rustc-link-arg={}", object.display());
        }
        println!("cargo:rustc-link-lib=stdc++");
    }
}
