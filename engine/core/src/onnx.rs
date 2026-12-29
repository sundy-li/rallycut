//! Explicit, local-only ONNX Runtime adapter. The host supplies its own signed library.
use anyhow::{ensure, Result};
use ort::{session::Session, value::TensorRef};
#[cfg(windows)]
use std::mem::ManuallyDrop;
use std::{path::Path, sync::OnceLock};
static LIBRARY: OnceLock<std::path::PathBuf> = OnceLock::new();
// DirectML can abort with STATUS_STACK_BUFFER_OVERRUN while a finished session
// is dropped. The engine process is short-lived, so Windows keeps the session
// until the process exits.
#[cfg(windows)]
type SessionHandle = ManuallyDrop<Session>;
#[cfg(not(windows))]
type SessionHandle = Session;
pub struct Model(SessionHandle);
impl Model {
    pub fn open(library: &Path, path: &Path) -> Result<Self> {
        Self::open_with_backend(library, path, false)
    }
    pub(crate) fn open_with_backend(library: &Path, path: &Path, nnapi: bool) -> Result<Self> {
        ensure!(
            !nnapi || cfg!(target_os = "android"),
            "NNAPI requires Android"
        );
        ensure!(
            library.is_absolute() && library.is_file() && path.is_absolute() && path.is_file(),
            "expected local absolute paths for runtime and model"
        );
        let library = library.canonicalize()?;
        ensure!(
            LIBRARY.get_or_init(|| library.clone()) == &library,
            "runtime already bound to another library"
        );
        #[cfg(windows)]
        if !nnapi {
            if let Some(model) = open_directml(&library, path) {
                return Ok(model);
            }
        }
        ort::init_from(&library)?.commit();
        let mut builder = Session::builder()?
            .with_intra_threads(4)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        if nnapi {
            // Registration alone does not imply graph placement. Fail closed if
            // any computation would be dispatched to the default CPU provider.
            let ep = ort::ep::NNAPI::default()
                .with_disable_cpu(true)
                .with_fp16(false)
                .build()
                .error_on_failure();
            builder = builder
                .with_execution_providers([ep])
                .map_err(|e| anyhow::anyhow!(e.to_string()))?
                .with_disable_cpu_fallback()
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        }
        let model = Self(handle(commit(builder, path)?));
        #[cfg(windows)]
        if !nnapi {
            eprintln!("rallycut-ort-device=onnxruntime");
        }
        Ok(model)
    }
    pub fn predict(&mut self, input: &[f32], n: usize, output: &mut [f32]) -> Result<()> {
        const PLANE: usize = 288 * 512;
        ensure!(
            (1..=4).contains(&n) && input.len() >= n * 9 * PLANE && output.len() >= n * 3 * PLANE,
            "invalid model buffers"
        );
        // The pinned export has a fixed batch of one; desktop submits up to four windows.
        if n > 1 {
            let windows = input
                .chunks_exact(9 * PLANE)
                .zip(output.chunks_exact_mut(3 * PLANE))
                .take(n);
            for (i, o) in windows {
                self.predict(i, 1, o)?;
            }
            return Ok(());
        }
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

fn handle(session: Session) -> SessionHandle {
    #[cfg(windows)]
    {
        ManuallyDrop::new(session)
    }
    #[cfg(not(windows))]
    {
        session
    }
}

fn commit(mut builder: ort::session::builder::SessionBuilder, path: &Path) -> Result<Session> {
    let session = builder.commit_from_file(path)?;
    ensure!(
        session.inputs().len() == 1
            && session.inputs()[0].name() == "frames"
            && session.outputs().len() == 1
            && session.outputs()[0].name() == "heatmap",
        "unexpected model graph"
    );
    Ok(session)
}

#[cfg(windows)]
fn open_directml(library: &Path, path: &Path) -> Option<Model> {
    // DirectML EP loads DirectML.dll by name. Preload the copy beside the
    // engine so a newer System32 redistributable cannot win the search.
    let dml = library.parent()?.join("DirectML.dll");
    if !dml.is_file() {
        return None;
    }
    let _ = ort::util::preload_dylib(&dml);
    ort::init_from(library).ok()?.commit();
    let builder = Session::builder().ok()?;
    let builder = builder.with_intra_threads(4).ok()?;
    // DirectML rejects memory-pattern optimization and parallel execution.
    let builder = builder.with_memory_pattern(false).ok()?;
    let builder = builder.with_parallel_execution(false).ok()?;
    let ep = ort::ep::DirectML::default()
        .with_device_filter(ort::ep::directml::DeviceFilter::Gpu)
        .with_performance_preference(ort::ep::directml::PerformancePreference::HighPerformance)
        .build()
        .error_on_failure();
    let builder = builder.with_execution_providers([ep]).ok()?;
    let mut model = Model(handle(commit(builder, path).ok()?));
    // Session creation can succeed on a machine whose first GPU dispatch fails.
    let mut output = vec![0.; 3 * 288 * 512];
    model
        .predict(&vec![0.; 9 * 288 * 512], 1, &mut output)
        .ok()?;
    eprintln!("rallycut-ort-device=directml");
    Some(model)
}
