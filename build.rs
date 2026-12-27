use std::{fs::File, num::NonZeroU16, path::PathBuf};
use win_resource_builder::{
    image::Icon,
    resource::{CoffMachine, LanguageId, ResourceFile},
    version_info::{Version, VersionInfo},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut file = ResourceFile::new();
    let version = Version::new(
        env!("CARGO_PKG_VERSION_MAJOR").parse()?,
        env!("CARGO_PKG_VERSION_MINOR").parse()?,
        env!("CARGO_PKG_VERSION_PATCH").parse()?,
        0,
    );
    file.insert_version_info(
        &VersionInfo::options()
            .file_description("RUNSH.PW Rich Presence Studio")
            .create("RUNSH.PW", "runsh-presence.exe", version)?,
    )?;
    file.insert_icon(
        NonZeroU16::MIN,
        LanguageId::NEUTRAL,
        &Icon::options().create_from_file("assets/runsh.ico")?,
    )?;
    let obj = PathBuf::from(std::env::var("OUT_DIR")?).join("resources.obj");
    file.write_coff(File::create(&obj)?, CoffMachine::cargo_target()?)?;
    println!("cargo:rustc-link-arg-bins={}", obj.display());
    println!("cargo:rerun-if-changed=assets/runsh.ico");
    Ok(())
}
