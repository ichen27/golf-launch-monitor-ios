//! Computer vision studies. The tensor runtime is the native LibTorch C++
//! library and the camera calibration and scene archives are shared with Lead.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub mod ball;
pub mod club;
pub mod coreml;
pub mod delivery;
pub mod detector;
pub mod foam;
pub mod joint;
pub mod model;
pub mod motion;
pub mod optical;
pub mod rtx_run;
pub mod samples;
pub mod scaling;
pub mod setup;
pub mod shared;
pub mod strike;
pub mod training;
pub mod trajectory;
pub mod ultrawide;
pub mod weights;
pub mod zones;
