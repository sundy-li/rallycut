//! Explicit, local-only ONNX Runtime adapter. The host supplies its own signed library.
use anyhow::{ensure, Result};
use ort::{session::Session, value::TensorRef};
use std::{path::Path, sync::OnceLock};
static LIBRARY: OnceLock<std::path::PathBuf> = OnceLock::new();
pub struct Model(Session);
impl Model {
    pub fn open(library: &Path, path: &Path) -> Result<Self> {
        ensure!(
            library.is_absolute() && library.is_file() && path.is_absolute() && path.is_file(),
            "expected local absolute paths for runtime and model"
        );
        let library = library.canonicalize()?;
        ensure!(
            LIBRARY.get_or_init(|| library.clone()) == &library,
            "runtime already bound to another library"
        );
        ort::init_from(&library)?.commit();
        let session = Session::builder()?
            .with_intra_threads(4)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?
            .commit_from_file(path)?;
        ensure!(
            session.inputs().len() == 1
                && session.inputs()[0].name() == "frames"
                && session.outputs().len() == 1
                && session.outputs()[0].name() == "heatmap",
            "wrong BlurBall graph"
        );
        Ok(Self(session))
    }
    pub fn predict(&mut self, input: &[f32], n: usize, output: &mut [f32]) -> Result<()> {
        const PLANE: usize = 288 * 512;
        ensure!(
            (1..=4).contains(&n) && input.len() >= n * 9 * PLANE && output.len() >= n * 3 * PLANE,
            "invalid model buffers"
        );
        let tensor = TensorRef::from_array_view(([n, 9, 288, 512], &input[..n * 9 * PLANE]))?;
        let result = self.0.run(ort::inputs![tensor])?;
        let (shape, values) = result[0].try_extract_tensor::<f32>()?;
        ensure!(
            **shape == [n as i64, 3, 288, 512] && values.iter().all(|v| v.is_finite()),
            "unexpected ONNX heatmap"
        );
        output[..n * 3 * PLANE].copy_from_slice(values);
        Ok(())
    }
}
