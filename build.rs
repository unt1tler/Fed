fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=fed.rc");
        println!("cargo:rerun-if-changed=assets/fed.ico");
        embed_resource::compile("fed.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
