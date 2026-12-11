fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=setup.rc");
        println!("cargo:rerun-if-changed=../../assets/fed.ico");
        embed_resource::compile("setup.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
