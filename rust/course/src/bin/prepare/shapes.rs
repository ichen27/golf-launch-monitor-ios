//! Native GEOS polygon assembly. Each geometry borrows its creating
//! context and owns its handle. Borrowed component rings never escape.
use super::{
    native::{checked, Geos, Handle},
    Polygon, Pt, Result,
};
use std::ffi::CString;

pub(super) struct Context {
    api: Geos,
    handle: Handle,
}
pub(super) struct Shape<'a> {
    context: &'a Context,
    ptr: Handle,
}
impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: all geometries borrowing this context have been dropped.
        unsafe { (self.api.finish)(self.handle) }
    }
}
impl Drop for Shape<'_> {
    fn drop(&mut self) {
        // SAFETY: Shape is only created from owned GEOS results.
        unsafe { (self.context.api.destroy)(self.context.handle, self.ptr) }
    }
}
impl Context {
    pub(super) fn new() -> Result<Self> {
        let api = Geos::load()?;
        // SAFETY: success creates one context for this thread.
        let handle = checked(unsafe { (api.init)() }, "GEOS context")?;
        Ok(Self { api, handle })
    }
    fn owned(&self, ptr: Handle) -> Result<Shape<'_>> {
        Ok(Shape {
            context: self,
            ptr: checked(ptr, "course geometry")?,
        })
    }
    fn parse(&self, text: String) -> Result<Shape<'_>> {
        let wkt = CString::new(text)?;
        // SAFETY: GEOS parses the supplied WKT before returning.
        self.owned(unsafe { (self.api.read)(self.handle, wkt.as_ptr()) })
    }
    pub(super) fn point(&self, [x, y]: Pt) -> Result<Shape<'_>> {
        self.parse(format!("POINT({x} {y})"))
    }
    pub(super) fn polygon(&self, rings: &[Vec<Pt>]) -> Result<Shape<'_>> {
        let mut parts = Vec::new();
        for path in rings {
            if path.len() < 3 {
                return Err("incomplete golf polygon".into());
            }
            let mut ring = path.clone();
            if ring.first() != ring.last() {
                ring.push(ring[0]);
            }
            parts.push(coordinates(&ring));
        }
        self.parse(format!("POLYGON({})", parts.join(",")))
    }
    pub(super) fn rings(&self, paths: &[Vec<Pt>]) -> Result<Shape<'_>> {
        if paths.is_empty() {
            return self.parse("GEOMETRYCOLLECTION EMPTY".into());
        }
        let lines = paths
            .iter()
            .map(|p| self.parse(format!("LINESTRING{}", coordinates(p))))
            .collect::<Result<Vec<_>>>()?;
        let handles = lines.iter().map(|s| s.ptr).collect::<Vec<_>>();
        // SAFETY: polygonization borrows the component geometries and
        // unary union returns a new independent collection of areas.
        unsafe {
            let polygons = self.owned((self.api.polygonize)(
                self.handle,
                handles.as_ptr(),
                handles.len().try_into()?,
            ))?;
            self.owned((self.api.union)(self.handle, polygons.ptr))
        }
    }
    fn samples(&self, seq: Handle) -> Result<Vec<Pt>> {
        let mut count = 0;
        // SAFETY: callers provide a borrowed coordinate sequence from a
        // live ring, point or nearest pair. Each index is within its size.
        unsafe {
            let seq = checked(seq, "shape coordinates")?;
            if (self.api.length)(self.handle, seq, &mut count) == 0 {
                return Err("invalid ring length".into());
            }
            let mut points = Vec::with_capacity(count as usize);
            for i in 0..count {
                let (mut x, mut y) = (0., 0.);
                if (self.api.xy)(self.handle, seq, i, &mut x, &mut y) == 0
                    || !x.is_finite()
                    || !y.is_finite()
                {
                    return Err("invalid map coordinates".into());
                }
                points.push([x, y]);
            }
            Ok(points)
        }
    }
    fn points(&self, shape: Handle) -> Result<Vec<Pt>> {
        // SAFETY: coordinate sequence belongs to the caller's geometry.
        self.samples(unsafe { (self.api.coords)(self.handle, checked(shape, "shape")?) })
    }
}
fn coordinates(path: &[Pt]) -> String {
    format!(
        "({})",
        path.iter()
            .map(|[x, y]| format!("{x} {y}"))
            .collect::<Vec<_>>()
            .join(",")
    )
}

impl<'a> Shape<'a> {
    pub(super) fn buffer(&self, meters: f64) -> Result<Self> {
        let c = self.context;
        // SAFETY: unary operation on a live geometry, 16 subdivisions per
        // quadrant as in the original polygon cleanup and tee inset.
        c.owned(unsafe { (c.api.buffer)(c.handle, self.ptr, meters, 16) })
    }
    pub(super) fn difference(&self, other: &Self) -> Result<Self> {
        let c = self.context;
        // SAFETY: the operation borrows two live geometries.
        c.owned(unsafe { (c.api.subtract)(c.handle, self.ptr, other.ptr) })
    }
    pub(super) fn clipped(&self, extent: &Self) -> Result<Vec<Polygon>> {
        let c = self.context;
        let api = &c.api;
        let h = c.handle;
        let mut result = Vec::new();
        // SAFETY: all component and ring handles are borrowed from clipped.
        // Counts are checked, indexing uses 0..count, and coordinates are
        // copied to owned vectors before the geometry leaves this scope.
        unsafe {
            let clipped = c.owned((api.clip)(h, self.ptr, extent.ptr))?;
            let count = (api.size)(h, clipped.ptr);
            if count < 0 {
                return Err("malformed golf feature".into());
            }
            for k in 0..count {
                let geom = checked((api.part)(h, clipped.ptr, k), "polygon")?;
                let mut area = 0.;
                if (api.area)(h, geom, &mut area) == 0 {
                    return Err("invalid area".into());
                }
                if area <= 0.5 {
                    continue;
                }
                let mut polygon = vec![c.points((api.outside)(h, geom))?];
                let interiors = (api.count)(h, geom);
                if interiors < 0 {
                    return Err("invalid surface".into());
                }
                for i in 0..interiors {
                    polygon.push(c.points((api.inside)(h, geom, i))?);
                }
                result.push(polygon);
            }
        }
        Ok(result)
    }
    pub(super) fn tee_options(&self, goal: &Self) -> Result<Option<[Pt; 2]>> {
        let c = self.context;
        let api = &c.api;
        let h = c.handle;
        // SAFETY: nearest creates a caller-owned coordinate sequence.
        // Release it even if its points could not be read. The separate
        // point-on-surface result is a geometry with ordinary RAII.
        unsafe {
            match (api.empty)(h, self.ptr) {
                1 => return Ok(None),
                0 => {}
                _ => return Err("cannot inspect tee".into()),
            }
            let pair = checked((api.nearest)(h, goal.ptr, self.ptr), "nearest tee")?;
            let samples = c.samples(pair);
            (api.free_seq)(h, pair);
            let points = samples?;
            let [x, y] = points.as_slice() else {
                return Err("expected nearest pair".into());
            };
            if super::distance(*x, *y) > 23. {
                return Ok(None);
            }
            let rep = c.owned((api.representative)(h, self.ptr))?;
            let center = c
                .points(rep.ptr)?
                .into_iter()
                .next()
                .ok_or("missing tee center")?;
            Ok(Some([center, *y]))
        }
    }
}
