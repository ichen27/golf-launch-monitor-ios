//! Typed interchange with numerical study archives. The reader never executes
//! object arrays and preserves the distinction between a scalar and a vector.
//! Numeric matrices are returned as rows regardless of the original strides.
use npyz::{DType, NpyFile, NpyHeader, Order, TypeChar};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn key(name: &str) -> Result<String> {
    if name.is_empty() || name.contains(['/', '\\', '\0']) || matches!(name, "." | "..") {
        return Err("invalid NPZ key".into());
    }
    Ok(format!("{name}.npy"))
}
pub struct Reader(ZipArchive<File>);
struct Array {
    header: NpyHeader,
    data: Vec<u8>,
    kind: TypeChar,
    width: u64,
}
impl Array {
    fn values<T: npyz::Deserialize>(self) -> Result<Vec<T>> {
        NpyFile::with_header(self.header, &self.data[..])
            .into_vec()
            .map_err(err)
    }
    fn ints(self) -> Result<Vec<i64>> {
        match (self.kind, self.width) {
            (TypeChar::Int, 8) => self.values(),
            (TypeChar::Int, 4) => Ok(self.values::<i32>()?.into_iter().map(i64::from).collect()),
            (TypeChar::Int, 2) => Ok(self.values::<i16>()?.into_iter().map(i64::from).collect()),
            (TypeChar::Int, 1) => Ok(self.values::<i8>()?.into_iter().map(i64::from).collect()),
            (TypeChar::Uint, 8) => self
                .values::<u64>()?
                .into_iter()
                .map(|x| i64::try_from(x).map_err(err))
                .collect(),
            (TypeChar::Uint, 4) => Ok(self.values::<u32>()?.into_iter().map(i64::from).collect()),
            (TypeChar::Uint, 2) => Ok(self.values::<u16>()?.into_iter().map(i64::from).collect()),
            (TypeChar::Uint, 1) => Ok(self.values::<u8>()?.into_iter().map(i64::from).collect()),
            _ => Err("expected integer NPZ values".into()),
        }
    }
    fn numbers(self) -> Result<Vec<f64>> {
        match (self.kind, self.width) {
            (TypeChar::Float, 8) => self.values(),
            (TypeChar::Float, 4) => Ok(self.values::<f32>()?.into_iter().map(f64::from).collect()),
            (TypeChar::Float, 2) => Ok(self
                .values::<half::f16>()?
                .into_iter()
                .map(f64::from)
                .collect()),
            _ => Ok(self.ints()?.into_iter().map(|v| v as f64).collect()),
        }
    }
}
impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let archive = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;
        Ok(Self(archive))
    }
    fn array(&mut self, name: &str) -> Result<Array> {
        let mut entry = self
            .0
            .by_name(&key(name)?)
            .map_err(|e| format!("array {name}: {e}"))?;
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(err)?;
        let mut file = Cursor::new(&data);
        let header = NpyHeader::from_reader(&mut file).map_err(err)?;
        let DType::Plain(ty) = header.dtype() else {
            return Err("expected a plain array".into());
        };
        let offset = file.position() as usize;
        let size = header
            .shape()
            .iter()
            .try_fold(
                ty.num_bytes().ok_or("unsupported array element")?,
                |n, &s| n.checked_mul(s as usize),
            )
            .ok_or("array too large")?;
        if size != data.len() - offset || ty.size_field() == 0 {
            return Err(format!("invalid payload length for {name}"));
        }
        data.drain(..offset);
        Ok(Array {
            header,
            data,
            kind: ty.type_char(),
            width: ty.size_field(),
        })
    }
    /// Validate the archive entry and its payload without type conversion.
    pub fn row_count(&mut self, name: &str) -> Result<usize> {
        let array = self.array(name)?;
        let n = array
            .header
            .shape()
            .first()
            .ok_or_else(|| format!("expected rows for {name}"))?;
        usize::try_from(*n).map_err(err)
    }
    fn tensor<T: Clone>(
        &mut self,
        name: &str,
        decode: impl FnOnce(Array) -> Result<Vec<T>>,
    ) -> Result<(Vec<usize>, Vec<T>)> {
        let array = self.array(name)?;
        let shape: Vec<_> = array
            .header
            .shape()
            .iter()
            .map(|&n| usize::try_from(n).map_err(err))
            .collect::<Result<_>>()?;
        let fortran = array.header.order() == Order::Fortran;
        let flat = decode(array)?;
        if !fortran || shape.len() < 2 || flat.is_empty() {
            return Ok((shape, flat));
        }
        let mut values = Vec::with_capacity(flat.len());
        for mut index in 0..flat.len() {
            let mut source = 0;
            for &size in shape.iter().rev() {
                source = source * size + index % size;
                index /= size;
            }
            values.push(flat[source].clone());
        }
        Ok((shape, values))
    }
    /// Numeric tensor in row-major order, retaining every axis for validation.
    pub fn float_array(&mut self, name: &str) -> Result<(Vec<usize>, Vec<f64>)> {
        self.tensor(name, Array::numbers)
    }
    pub fn int_array(&mut self, name: &str) -> Result<(Vec<usize>, Vec<i64>)> {
        self.tensor(name, Array::ints)
    }
    pub fn string_array(&mut self, name: &str) -> Result<(Vec<usize>, Vec<String>)> {
        self.tensor(name, |a| {
            if a.kind != TypeChar::UnicodeStr {
                return Err(format!("expected Unicode tensor {name}"));
            }
            a.values()
        })
    }
    pub fn bool_array(&mut self, name: &str) -> Result<(Vec<usize>, Vec<bool>)> {
        self.tensor(name, |a| {
            if a.kind != TypeChar::Bool || a.width != 1 {
                return Err(format!("expected boolean tensor {name}"));
            }
            a.values()
        })
    }
    pub fn matrix(&mut self, name: &str) -> Result<Vec<Vec<f64>>> {
        let a = self.array(name)?;
        let [r, c] = *a.header.shape() else {
            return Err(format!("expected matrix {name}"));
        };
        let (r, c) = (r as usize, c as usize);
        if c == 0 {
            return Err("empty observation width".into());
        }
        let column_major = a.header.order() == Order::Fortran;
        let flat = a.numbers()?;
        if column_major {
            Ok((0..r)
                .map(|i| (0..c).map(|j| flat[j * r + i]).collect())
                .collect())
        } else {
            Ok(flat.chunks(c).map(<[f64]>::to_vec).collect())
        }
    }
    pub fn rows<const N: usize>(&mut self, name: &str) -> Result<Vec<[f64; N]>> {
        self.matrix(name)?
            .into_iter()
            .map(|r| {
                r.try_into()
                    .map_err(|_| format!("expected {N} columns for {name}"))
            })
            .collect()
    }
    /// Return a byte tensor in row-major order. Camera archives store the
    /// shape explicitly, including the final channel dimension.
    pub fn bytes(&mut self, name: &str) -> Result<(Vec<usize>, Vec<u8>)> {
        self.tensor(name, |array| {
            if array.kind != TypeChar::Uint || array.width != 1 {
                return Err(format!("expected a uint8 tensor {name}"));
            }
            Ok(array.data)
        })
    }
    pub fn contains(&self, name: &str) -> bool {
        key(name).is_ok_and(|k| self.0.index_for_name(&k).is_some())
    }
    pub fn only(&self, name: &str) -> bool {
        self.0.len() == 1 && self.contains(name)
    }
    pub fn keys_exact(&self, names: &[&str]) -> bool {
        self.0.len() == names.len()
            && names
                .iter()
                .enumerate()
                .all(|(i, &key)| !names[..i].contains(&key) && self.contains(key))
    }
    /// Preserve the transfer schema. Decoding through f64 would silently
    /// accept integer labels, quantized features or the wrong matrix type.
    pub fn rows_f32<const N: usize>(&mut self, name: &str) -> Result<Vec<[f32; N]>> {
        let a = self.array(name)?;
        let [rows, width] = *a.header.shape() else {
            return Err(format!("expected f32 matrix {name}"));
        };
        if N == 0 || width as usize != N || a.kind != TypeChar::Float || a.width != 4 {
            return Err(format!("expected f32 matrix {name} with {N} columns"));
        }
        let n = rows as usize;
        let col = a.header.order() == Order::Fortran;
        let data = a.values::<f32>()?;
        if col {
            Ok((0..n)
                .map(|i| std::array::from_fn(|j| data[j * n + i]))
                .collect())
        } else {
            Ok(data.as_chunks::<N>().0.to_vec())
        }
    }
    pub fn ints32(&mut self, name: &str) -> Result<Vec<i32>> {
        let a = self.array(name)?;
        if a.header.shape().len() != 1 || a.kind != TypeChar::Int || a.width != 4 {
            return Err(format!("expected i32 vector {name}"));
        }
        a.values()
    }
    pub fn vector(&mut self, name: &str) -> Result<Vec<f64>> {
        let array = self.array(name)?;
        if array.header.shape().len() != 1 {
            return Err(format!("expected vector {name}"));
        }
        if array.kind == TypeChar::Bool {
            return Ok(array
                .values::<bool>()?
                .into_iter()
                .map(|x| u8::from(x) as f64)
                .collect());
        }
        array.numbers()
    }
    pub fn floats(&mut self, name: &str) -> Result<Vec<f64>> {
        let array = self.array(name)?;
        if array.header.shape().len() != 1 || array.kind != TypeChar::Float {
            return Err(format!("expected floating-point vector {name}"));
        }
        array.numbers()
    }
    pub fn scalar(&mut self, name: &str) -> Result<f64> {
        let array = self.array(name)?;
        if !array.header.shape().is_empty() || array.kind != TypeChar::Float {
            return Err(format!("expected floating-point scalar {name}"));
        }
        array.numbers()?.pop().ok_or("empty scalar".into())
    }
    pub fn integers(&mut self, name: &str) -> Result<Vec<i64>> {
        let a = self.array(name)?;
        if a.header.shape().len() != 1 {
            return Err(format!("expected integer vector {name}"));
        }
        a.ints()
    }
    pub fn integer(&mut self, name: &str) -> Result<i64> {
        let a = self.array(name)?;
        if !a.header.shape().is_empty() {
            return Err(format!("expected integer scalar {name}"));
        }
        Ok(a.ints()?[0])
    }
    pub fn string(&mut self, name: &str) -> Result<String> {
        let a = self.array(name)?;
        if !a.header.shape().is_empty() || a.kind != TypeChar::UnicodeStr {
            return Err(format!("expected Unicode scalar {name}"));
        }
        a.values::<String>()?.pop().ok_or("empty scalar".into())
    }
    pub fn strings(&mut self, name: &str) -> Result<Vec<String>> {
        let a = self.array(name)?;
        if a.header.shape().len() != 1 || a.kind != TypeChar::UnicodeStr {
            return Err(format!("expected Unicode vector {name}"));
        }
        a.values()
    }
}

pub struct Writer(ZipWriter<File>);
impl Writer {
    pub fn create(path: &Path) -> Result<Self> {
        let mut options = File::options();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        Ok(Self(ZipWriter::new(options.open(path).map_err(err)?)))
    }
    fn start(&mut self, name: &str, dtype: &str, shape: &[usize]) -> Result<()> {
        self.0
            .start_file(
                key(name)?,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .map_err(err)?;
        let mut dimensions = shape
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if shape.len() == 1 {
            dimensions.push(',');
        }
        let mut text =
            format!("{{'descr': '{dtype}', 'fortran_order': False, 'shape': ({dimensions}), }}");
        text.push_str(&" ".repeat((11 + text.len()).next_multiple_of(64) - 11 - text.len()));
        text.push('\n');
        let n = u16::try_from(text.len()).map_err(err)?;
        self.0.write_all(b"\x93NUMPY\x01\x00").map_err(err)?;
        self.0.write_all(&n.to_le_bytes()).map_err(err)?;
        self.0.write_all(text.as_bytes()).map_err(err)
    }
    pub fn rows<const N: usize>(&mut self, name: &str, rows: &[[f64; N]]) -> Result<()> {
        self.start(name, "<f8", &[rows.len(), N])?;
        let mut data = std::io::BufWriter::new(&mut self.0);
        for v in rows.iter().flatten() {
            data.write_all(&v.to_le_bytes()).map_err(err)?;
        }
        data.flush().map_err(err)
    }
    pub fn rows_f32<const N: usize>(&mut self, name: &str, rows: &[[f32; N]]) -> Result<()> {
        self.array_f32(name, &[rows.len(), N], rows.as_flattened())
    }
    /// Store the frozen half-precision encoder features in their original dtype.
    pub fn rows_f16<const N: usize>(&mut self, name: &str, rows: &[[f32; N]]) -> Result<()> {
        let bytes: Vec<_> = rows
            .iter()
            .flatten()
            .flat_map(|&x| half::f16::from_f32(x).to_le_bytes())
            .collect();
        self.start(name, "<f2", &[rows.len(), N])?;
        self.0.write_all(&bytes).map_err(err)
    }
    pub fn array_f32(&mut self, name: &str, shape: &[usize], values: &[f32]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(values.len()) {
            return Err(format!("shape does not match element count for {name}"));
        }
        self.start(name, "<f4", shape)?;
        let mut data = std::io::BufWriter::new(&mut self.0);
        for v in values {
            data.write_all(&v.to_le_bytes()).map_err(err)?;
        }
        data.flush().map_err(err)
    }
    pub fn booleans(&mut self, name: &str, flags: &[bool]) -> Result<()> {
        self.bool_array(name, &[flags.len()], flags)
    }
    pub fn bool_array(&mut self, name: &str, shape: &[usize], flags: &[bool]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(flags.len()) {
            return Err(format!("shape does not match boolean count for {name}"));
        }
        self.start(name, "|b1", shape)?;
        self.0
            .write_all(&flags.iter().copied().map(u8::from).collect::<Vec<_>>())
            .map_err(err)
    }
    pub fn bytes(&mut self, name: &str, shape: &[usize], data: &[u8]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(data.len()) {
            return Err(format!("shape does not match byte count for {name}"));
        }
        self.start(name, "|u1", shape)?;
        self.0.write_all(data).map_err(err)
    }
    pub fn floats(&mut self, name: &str, values: &[f64]) -> Result<()> {
        self.float_array(name, &[values.len()], values)
    }
    pub fn scalar(&mut self, name: &str, value: f64) -> Result<()> {
        self.float_array(name, &[], &[value])
    }
    pub fn float_array(&mut self, name: &str, shape: &[usize], values: &[f64]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(values.len()) {
            return Err(format!("shape does not match element count for {name}"));
        }
        self.start(name, "<f8", shape)?;
        let mut data = std::io::BufWriter::new(&mut self.0);
        for v in values {
            data.write_all(&v.to_le_bytes()).map_err(err)?;
        }
        data.flush().map_err(err)
    }
    pub fn matrix(&mut self, name: &str, rows: &[Vec<f64>]) -> Result<()> {
        let width = rows.first().ok_or("missing matrix width")?.len();
        if width == 0 || rows.iter().any(|r| r.len() != width) {
            return Err("inconsistent row widths".into());
        }
        self.start(name, "<f8", &[rows.len(), width])?;
        let mut data = std::io::BufWriter::new(&mut self.0);
        for v in rows.iter().flatten() {
            data.write_all(&v.to_le_bytes()).map_err(err)?;
        }
        data.flush().map_err(err)
    }
    pub fn integer(&mut self, name: &str, x: i64) -> Result<()> {
        self.start(name, "<i8", &[])?;
        self.0.write_all(&x.to_le_bytes()).map_err(err)
    }
    pub fn integers(&mut self, name: &str, values: &[i64]) -> Result<()> {
        self.int_array(name, &[values.len()], values)
    }
    pub fn int_array(&mut self, name: &str, shape: &[usize], values: &[i64]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(values.len()) {
            return Err(format!("shape does not match element count for {name}"));
        }
        self.start(name, "<i8", shape)?;
        for x in values {
            self.0.write_all(&x.to_le_bytes()).map_err(err)?;
        }
        Ok(())
    }
    pub fn ints32(&mut self, name: &str, values: &[i32]) -> Result<()> {
        self.int32_array(name, &[values.len()], values)
    }
    pub fn int32_array(&mut self, name: &str, shape: &[usize], values: &[i32]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(values.len()) {
            return Err(format!("shape does not match element count for {name}"));
        }
        self.start(name, "<i4", shape)?;
        for x in values {
            self.0.write_all(&x.to_le_bytes()).map_err(err)?;
        }
        Ok(())
    }
    fn text(&mut self, name: &str, strings: &[&str], shape: &[usize]) -> Result<()> {
        let width = strings
            .iter()
            .map(|x| x.chars().count())
            .max()
            .unwrap_or(0)
            .max(1);
        self.start(name, &format!("<U{width}"), shape)?;
        for s in strings {
            for c in s.chars().chain(std::iter::repeat('\0')).take(width) {
                self.0.write_all(&(c as u32).to_le_bytes()).map_err(err)?;
            }
        }
        Ok(())
    }
    pub fn string(&mut self, name: &str, x: &str) -> Result<()> {
        self.text(name, &[x], &[])
    }
    pub fn strings(&mut self, name: &str, x: &[String]) -> Result<()> {
        self.string_array(name, &[x.len()], x)
    }
    pub fn string_array(&mut self, name: &str, shape: &[usize], x: &[String]) -> Result<()> {
        if shape.iter().try_fold(1usize, |n, &s| n.checked_mul(s)) != Some(x.len()) {
            return Err(format!("shape does not match string count for {name}"));
        }
        self.text(
            name,
            &x.iter().map(String::as_str).collect::<Vec<_>>(),
            shape,
        )
    }
    pub fn finish(self) -> Result<()> {
        self.0.finish().map_err(err)?.sync_all().map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_component_transfer_types() -> Result<()> {
        let tmp = crate::test_support::Temp::new().map_err(err)?;
        let path = tmp.0.join("components.npz");
        let mut out = Writer::create(&path)?;
        out.rows_f32("rows", &[[0., 1.], [1., 2.]])?;
        out.ints32("offsets", &[0, 0, 2])?;
        out.finish()?;
        let mut input = Reader::open(&path)?;
        assert!(input.keys_exact(&["offsets", "rows"]));
        assert!(!input.keys_exact(&["rows", "rows"]));
        assert_eq!(input.ints32("offsets")?, [0, 0, 2]);
        assert_eq!(input.rows_f32::<2>("rows")?, [[0., 1.], [1., 2.]]);
        assert!(input.rows_f32::<1>("rows").is_err());
        assert!(input.ints32("rows").is_err());
        Ok(())
    }
    #[test]
    fn landmarks_and_faces_round_trip() -> Result<()> {
        let tmp = crate::test_support::Temp::new().map_err(err)?;
        let file = tmp.0.join("landmarks.npz");
        let mut w = Writer::create(&file)?;
        let obs: Vec<_> = (0..2 * 33 * 7).map(|i| i as f64 / 3.).collect();
        let faces = [0_i64, 1, 2, 2, 3, 0];
        w.float_array("landmarks", &[2, 33, 7], &obs)?;
        w.array_f32("tensor", &[1, 2, 1], &[1.5, 0.25])?;
        assert!(w.array_f32("short", &[4], &[1.]).is_err());
        w.int_array("faces", &[2, 3], &faces)?;
        assert!(w.int_array("bad", &[2, 2], &faces).is_err());
        assert!(w.int_array("overflow", &[usize::MAX, 2], &[]).is_err());
        w.finish()?;
        let mut r = Reader::open(&file)?;
        assert_eq!(r.float_array("landmarks")?, (vec![2, 33, 7], obs));
        assert_eq!(r.float_array("tensor")?, (vec![1, 2, 1], vec![1.5, 0.25]));
        assert_eq!(r.int_array("faces")?, (vec![2, 3], faces.to_vec()));
        assert!(r.int_array("landmarks").is_err());
        assert!(r.integers("faces").is_err());
        Ok(())
    }
    #[test]
    fn image_clock_round_trip() -> Result<()> {
        let tmp = crate::test_support::Temp::new().map_err(err)?;
        let path = tmp.0.join("recorded.npz");
        let times = [0., 251. / 60_000., 752. / 60_000.];
        let pixels = (0..36).map(|i| i * 7).collect::<Vec<u8>>();
        let shape = [3, 2, 2, 3];
        let mut writer = Writer::create(&path)?;
        assert!(writer.bytes("short", &shape, &pixels[..35]).is_err());
        assert!(writer.bytes("overflow", &[usize::MAX, 2], &[]).is_err());
        writer.bytes("pixels", &shape, &pixels)?;
        writer.floats("times", &times)?;
        writer.finish()?;
        let mut reader = Reader::open(&path)?;
        assert_eq!(reader.bytes("pixels")?, (shape.to_vec(), pixels));
        assert_eq!(reader.floats("times")?, times);
        assert!(reader.floats("pixels").is_err());
        assert!(reader.bytes("times").is_err());
        Ok(())
    }
    #[test]
    fn interchange() -> Result<()> {
        let tmp = crate::test_support::Temp::new().map_err(err)?;
        let p = tmp.0.join("session.npz");
        let mut out = Writer::create(&p)?;
        out.string("day", "2026-12-15")?;
        out.strings("words", &["β".into(), "flight".into()])?;
        out.integers("id", &[111, 222])?;
        out.integer("attempts", 4)?;
        out.booleans("valid", &[true, false, true])?;
        out.rows_f32("xy", &[[1.25, -7.5]])?;
        out.rows("values", &[[1., 2.], [3., f64::NAN]])?;
        out.finish()?;
        assert!(Writer::create(&p).is_err());
        let mut input = Reader::open(&p)?;
        assert_eq!(input.string("day")?, "2026-12-15");
        assert_eq!(input.strings("words")?, ["β", "flight"]);
        assert_eq!(input.integer("attempts")?, 4);
        assert_eq!(input.integers("id")?, [111, 222]);
        assert!(
            input.contains("valid") && !input.contains("absent") && !input.contains("../valid")
        );
        assert_eq!(input.vector("valid")?, [1., 0., 1.]);
        assert_eq!(input.rows::<2>("xy")?, [[1.25, -7.5]]);
        assert_eq!(input.vector("id")?, [111., 222.]);
        assert!(
            input.vector("attempts").is_err()
                && input.vector("words").is_err()
                && input.vector("values").is_err()
        );
        assert!(input.integer("id").is_err());
        assert!(input.rows::<3>("values").is_err());
        assert!(input.rows::<2>("values")?[1][1].is_nan());
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_SPIN_SESSION"]
    fn original_session() -> Result<()> {
        let mut input = Reader::open(
            &std::path::PathBuf::from(std::env::var_os("LEAD_SPIN_SESSION").unwrap())
                .join("paired.npz"),
        )?;
        assert_eq!(input.integer("attempts")?, 77);
        assert_eq!(input.integers("id")?.len(), 51);
        assert_eq!(input.rows::<10>("reference")?.len(), 51);
        assert_eq!(input.string("day")?.len(), 10);
        Ok(())
    }
}
