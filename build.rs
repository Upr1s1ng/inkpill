// Embeds the app icon (assets/app.rc -> assets/icon.ico) into the exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let _ = embed_resource::compile("assets/app.rc", embed_resource::NONE);
}
