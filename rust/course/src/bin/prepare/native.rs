//! The optional course refresh uses the stable GDAL and GEOS C APIs. Load
//! their symbols only for this binary, keeping ordinary game builds portable.
use super::Result;
use libloading::{library_filename, Library};
use std::{
    env,
    ffi::{c_char, c_void},
    path::PathBuf,
};

pub(super) type Handle = *mut c_void;

fn library(env_name: &str, fallback: &str) -> Result<Library> {
    let file = match env::var_os(env_name) {
        Some(path) => PathBuf::from(path).canonicalize()?,
        None => library_filename(fallback).into(),
    };
    // SAFETY: the operator selects the native installation. The library is
    // kept open inside the symbol table until all dependent objects drop.
    unsafe { Library::new(&file) }
        .map_err(|e| format!("cannot load {} ({env_name}): {e}", file.display()).into())
}

macro_rules! bindings {
    ($name:ident,$env:literal,$default:literal; $($key:ident: $symbol:literal ($($arg:ty),*) $(-> $out:ty)?;)+) => {
        pub(super) struct $name{
            _library: Library,
            $(pub(super) $key: unsafe extern "C" fn($($arg),*) $(-> $out)?,)+
        }
        impl $name {
            pub(super) fn load()->Result<Self>{
                let library=library($env,$default)?;
                // SAFETY: each named symbol has the listed C signature.
                // All pointers obtained from these APIs are opaque handles.
                unsafe {Ok(Self{
                    $($key:*library.get::<unsafe extern "C" fn($($arg),*) $(-> $out)?>($symbol.as_bytes())?,)+
                    _library:library,
                })}
            }
        }
    }
}

bindings!(Gdal,"COURSE_GDAL","gdal";
    register:"GDALAllRegister"();
    open:"GDALOpen"(*const c_char, i32)->Handle;
    close:"GDALClose"(Handle)->i32;
    band:"GDALGetRasterBand"(Handle,i32)->Handle;
    kind:"GDALGetRasterDataType"(Handle)->i32;
    read:"GDALRasterIO"(Handle,i32,i32,i32,i32,i32,Handle,i32,i32,i32,i32,i32)->i32;
    affine:"GDALGetGeoTransform"(Handle,*mut f64)->i32;
    spatial:"GDALGetSpatialRef"(Handle)->Handle;
    code:"OSRGetAuthorityCode"(Handle,*const c_char)->*const c_char;
    authority:"OSRGetAuthorityName"(Handle,*const c_char)->*const c_char;
    make_srs:"OSRNewSpatialReference"(*const c_char)->Handle;
    import_epsg:"OSRImportFromEPSG"(Handle,i32)->i32;
    mapping:"OSRSetAxisMappingStrategy"(Handle,i32);
    drop_srs:"OSRDestroySpatialReference"(Handle);
    construct:"OCTNewCoordinateTransformation"(Handle,Handle)->Handle;
    transform:"OCTTransform"(Handle,i32,*mut f64,*mut f64,*mut f64)->i32;
    release:"OCTDestroyCoordinateTransformation"(Handle);
);

bindings!(Geos,"COURSE_GEOS","geos_c";
    init:"GEOS_init_r"()->Handle;
    finish:"GEOS_finish_r"(Handle);
    read:"GEOSGeomFromWKT_r"(Handle,*const c_char)->Handle;
    destroy:"GEOSGeom_destroy_r"(Handle,Handle);
    size:"GEOSGetNumGeometries_r"(Handle,Handle)->i32;
    part:"GEOSGetGeometryN_r"(Handle,Handle,i32)->Handle;
    area:"GEOSArea_r"(Handle,Handle,*mut f64)->i32;
    outside:"GEOSGetExteriorRing_r"(Handle,Handle)->Handle;
    inside:"GEOSGetInteriorRingN_r"(Handle,Handle,i32)->Handle;
    count:"GEOSGetNumInteriorRings_r"(Handle,Handle)->i32;
    coords:"GEOSGeom_getCoordSeq_r"(Handle,Handle)->Handle;
    length:"GEOSCoordSeq_getSize_r"(Handle,Handle,*mut u32)->i32;
    xy:"GEOSCoordSeq_getXY_r"(Handle,Handle,u32,*mut f64,*mut f64)->i32;
    free_seq:"GEOSCoordSeq_destroy_r"(Handle,Handle);
    polygonize:"GEOSPolygonize_r"(Handle,*const Handle,u32)->Handle;
    union:"GEOSUnaryUnion_r"(Handle,Handle)->Handle;
    clip:"GEOSIntersection_r"(Handle,Handle,Handle)->Handle;
    subtract:"GEOSDifference_r"(Handle,Handle,Handle)->Handle;
    buffer:"GEOSBuffer_r"(Handle,Handle,f64,i32)->Handle;
    empty:"GEOSisEmpty_r"(Handle,Handle)->c_char;
    representative:"GEOSPointOnSurface_r"(Handle,Handle)->Handle;
    nearest:"GEOSNearestPoints_r"(Handle,Handle,Handle)->Handle;
);

pub(super) fn checked(handle: Handle, what: &str) -> Result<Handle> {
    if handle.is_null() {
        Err(format!("could not read {what}").into())
    } else {
        Ok(handle)
    }
}
