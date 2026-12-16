//! Bounded mobile adapter. The platform owns decoding and synchronous prediction.
use crate::{
    affine::{rgb_chw, Affine, HEIGHT, WIDTH},
    batch::{Batch, Normalizer},
    peaks::Peaks,
    session::{Geometry, Session},
    Monitor,
};
use anyhow::{ensure, Result};
use std::{collections::VecDeque, ffi::c_void};
const FRAME: usize = WIDTH * HEIGHT * 3;
pub type Predict = unsafe extern "C" fn(*mut c_void, *mut f32, i32, *mut f32) -> i32;
pub enum Pixels<'a> {
    Bgra(&'a [u8], usize),
    Yuv(&'a crate::yuv::Yuv),
}
pub struct Pipeline {
    monitor: Monitor,
    surface: crate::surface::SurfaceMonitor,
    affine: Affine,
    chw: Vec<u8>,
    packed: Vec<u8>,
    width: usize,
    height: usize,
    batch: Batch,
    normalizer: Normalizer,
    heat: Vec<f32>,
    peaks: Peaks,
    index: usize,
    recent: VecDeque<(usize, f64, Geometry)>,
    last: Option<f64>,
    pub cuts: Vec<f64>,
}
impl Pipeline {
    pub fn matches(&self, w: u32, h: u32) -> bool {
        self.width == w as usize && self.height == h as usize
    }
    pub fn new(w: usize, h: usize) -> Option<Self> {
        if w > 8192 || h > 8192 {
            return None;
        }
        Some(Self {
            monitor: Monitor::new(w, h)?,
            surface: Default::default(),
            affine: Affine::new(w as u32, h as u32),
            chw: vec![0; FRAME],
            packed: vec![0; w * h * 3],
            width: w,
            height: h,
            batch: Batch::new(),
            normalizer: Normalizer::new(),
            heat: vec![0.; FRAME],
            peaks: Peaks::default(),
            index: 0,
            recent: VecDeque::new(),
            last: None,
            cuts: vec![],
        })
    }
    pub fn push(
        &mut self,
        session: &mut Session,
        t: f64,
        pixels: Pixels<'_>,
        model: *mut c_void,
        predict: Predict,
    ) -> Result<bool> {
        ensure!(
            t.is_finite() && t >= 0. && self.last.is_none_or(|last| t > last),
            "invalid frame timestamp"
        );
        self.last = Some(t);
        match pixels {
            Pixels::Yuv(src) => unsafe { src.convert(self.width, self.height, &mut self.packed)? },
            Pixels::Bgra(data, stride) => {
                ensure!(
                    stride >= self.width * 4 && data.len() / stride >= self.height,
                    "invalid BGRA frame"
                );
                for (row, dst) in data
                    .chunks_exact(stride)
                    .zip(self.packed.chunks_exact_mut(self.width * 3))
                {
                    for (pixel, bgr) in row.chunks_exact(4).zip(dst.chunks_exact_mut(3)) {
                        bgr.copy_from_slice(&pixel[..3]);
                    }
                }
            }
        }
        let cut = self.monitor.push(t, &self.packed);
        if cut {
            self.cuts.push(t);
            self.recent.clear();
        }
        let geometry = self
            .surface
            .observe(t, cut, &self.packed, self.width, self.height);
        rgb_chw(
            self.affine.apply(&self.packed, self.width * 3),
            &mut self.chw,
        );
        let id = self.index;
        self.index += 1;
        let prev = self.batch.duplicates;
        // Drain each completed window, retaining the last frame for deduplication.
        self.batch
            .push(id, cut, &self.chw, &mut |_, _| unreachable!());
        if self.batch.duplicates != prev {
            return Ok(cut);
        }
        self.recent.push_back((id, t, geometry.clone()));
        if self.recent.len() == 3 {
            let mut status = -1;
            self.batch.flush(&mut |ids, bytes| {
                debug_assert_eq!(ids.len(), 3);
                self.normalizer.apply(bytes);
                self.heat.fill(f32::NAN);
                // SAFETY: the host guarantees a synchronous callback. It borrows one window.
                status = unsafe {
                    predict(
                        model,
                        self.normalizer.storage().as_mut_ptr(),
                        1,
                        self.heat.as_mut_ptr(),
                    )
                };
            });
            ensure!(
                status == 0 && self.heat.iter().all(|v| v.is_finite()),
                "prediction failed"
            );
            for ((_, pts, shot), map) in self
                .recent
                .drain(..)
                .zip(self.heat.chunks_exact(WIDTH * HEIGHT))
            {
                let raw = self.peaks.run(map, self.width as f64, self.height as f64);
                session.observe(pts, &shot, &raw)?;
            }
        }
        Ok(cut)
    }
}
