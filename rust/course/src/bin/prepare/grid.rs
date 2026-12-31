//! One-metre NAD83 UTM zone 10N elevations and WGS84 node projection.
use super::{
    native::{checked, Gdal, Handle},
    Pt, Result, HEIGHT, NORTH, WEST, WIDTH,
};
use std::{
    ffi::{CStr, CString},
    path::Path,
    ptr::{null, null_mut},
};

pub(super) struct Tile {
    api: Gdal,
    dataset: Handle,
}
impl Drop for Tile {
    fn drop(&mut self) {
        // SAFETY: one successful GDALOpen, closed once before unloading.
        unsafe {
            (self.api.close)(self.dataset);
        }
    }
}

pub(super) fn quantize(m: f32) -> Result<u16> {
    if m < 1.32 {
        return Ok(0);
    }
    let value = (m * 20.).round_ties_even();
    if !value.is_finite() || value > u16::MAX as f32 {
        return Err("invalid course elevation".into());
    }
    Ok(value as u16)
}
impl Tile {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let file = CString::new(path.as_os_str().as_encoded_bytes())?;
        let api = Gdal::load()?;
        // SAFETY: the NUL-terminated filename lives through this call.
        // Access mode GA_ReadOnly never mutates the original USGS tile.
        unsafe {
            (api.register)();
            let dataset = checked((api.open)(file.as_ptr(), 0), "USGS DEM")?;
            let tile = Self { api, dataset };
            let crs = tile.spatial()?;
            let name = (tile.api.authority)(crs, null());
            let code = (tile.api.code)(crs, null());
            if name.is_null()
                || code.is_null()
                || CStr::from_ptr(name).to_bytes() != b"EPSG"
                || CStr::from_ptr(code).to_bytes() != b"26910"
            {
                return Err("expected a NAD83 UTM 10N DEM (EPSG:26910)".into());
            }
            Ok(tile)
        }
    }
    fn spatial(&self) -> Result<Handle> {
        // SAFETY: the SRS is owned by the still-open dataset.
        checked(
            unsafe { (self.api.spatial)(self.dataset) },
            "DEM coordinate system",
        )
    }
    pub(super) fn elevations(&self) -> Result<Vec<u8>> {
        let mut affine = [0.; 6];
        let mut heights = vec![0f32; WIDTH * HEIGHT];
        // SAFETY: affine has six doubles. GDAL reads exactly WIDTH * HEIGHT
        // Float32 cells into a packed, aligned, preallocated buffer.
        unsafe {
            if (self.api.affine)(self.dataset, affine.as_mut_ptr()) != 0 {
                return Err("missing USGS geotransform".into());
            }
            let [left, 1., 0., top, 0., -1.] = affine else {
                return Err("expected a north-up one-metre DEM".into());
            };
            if !left.is_finite() || !top.is_finite() {
                return Err("invalid USGS origin".into());
            }
            let col = (WEST + 0.5 - left).floor() as i32;
            let row = (top - (NORTH - 0.5)).floor() as i32;
            let band = checked((self.api.band)(self.dataset, 1), "first DEM band")?;
            let (w, h) = (WIDTH as i32, HEIGHT as i32);
            if (self.api.kind)(band) != 6
                || (self.api.read)(
                    band,
                    0,
                    col,
                    row,
                    w,
                    h,
                    heights.as_mut_ptr().cast(),
                    w,
                    h,
                    6,
                    0,
                    0,
                ) != 0
            {
                return Err("expected a Float32 DEM covering the entire course".into());
            }
        }
        let mut bytes = Vec::with_capacity(2 * heights.len());
        for m in heights {
            bytes.extend(quantize(m)?.to_le_bytes());
        }
        Ok(bytes)
    }

    pub(super) fn project(&self, input: &[Pt]) -> Result<Vec<Pt>> {
        let count = input.len().try_into()?;
        let (mut x, mut y): (Vec<_>, Vec<_>) = input.iter().map(|&[x, y]| (x, y)).unzip();
        if input.is_empty()
            || input
                .iter()
                .any(|[x, y]| !(-180.0..=180.).contains(x) || !(-90.0..=90.).contains(y))
        {
            return Err("invalid WGS84 map nodes".into());
        }
        let projected = self.spatial()?;
        // SAFETY: preserve both reference objects through the operation.
        // Axis order is longitude, latitude. OCTTransform accepts an absent
        // elevation vector and mutates the two same-length slices in place.
        unsafe {
            let a = &self.api;
            let wgs = checked((a.make_srs)(null()), "WGS84")?;
            if (a.import_epsg)(wgs, 4326) != 0 {
                (a.drop_srs)(wgs);
                return Err("cannot load EPSG:4326, check PROJ_DATA".into());
            }
            (a.mapping)(wgs, 0);
            let operation = (a.construct)(wgs, projected);
            let success = !operation.is_null()
                && (a.transform)(operation, count, x.as_mut_ptr(), y.as_mut_ptr(), null_mut()) != 0;
            if !operation.is_null() {
                (a.release)(operation);
            }
            (a.drop_srs)(wgs);
            if !success {
                return Err("map projection failed".into());
            }
        }
        x.into_iter()
            .zip(y)
            .map(|(e, n)| {
                if !e.is_finite() || !n.is_finite() {
                    return Err("unprojectable map node".into());
                }
                Ok([super::centimeters(e - WEST), super::centimeters(NORTH - n)])
            })
            .collect()
    }
}
