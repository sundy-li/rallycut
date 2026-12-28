//! Invoked only on a fresh private build staging directory.
use rallycut_core::model_asset::{Asset, MANIFEST};
use std::{env, fs, path::PathBuf};
fn main() -> anyhow::Result<()> {
    let mut args = env::args_os().skip(1);
    let src = PathBuf::from(args.next().expect("source path"));
    let dir = PathBuf::from(args.next().expect("asset directory"));
    let asset = Asset::pinned()?;
    anyhow::ensure!(!dir.exists(), "stale model staging directory");
    if !asset.eligible() {
        println!("external");
        return Ok(());
    }
    asset.verify(&src)?;
    fs::create_dir(&dir)?;
    let dest = dir.join("RallyBall-S1617.onnx");
    fs::copy(src, &dest)?;
    asset.verify(&dest)?;
    fs::write(dir.join("manifest.json"), MANIFEST)?;
    println!("embedded");
    Ok(())
}
