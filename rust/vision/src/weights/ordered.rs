//! Older state_dict checkpoints use a protocol-2 OrderedDict at the root.
//! LibTorch's parameter reader expects a plain dictionary there. Preserve the
//! individual tensor records, including their empty backward-hook maps, in an
//! ephemeral zip. The verified input and all storage bytes stay untouched.
use super::*;
use std::io::Read;
use zip::ZipArchive;

const ORDERED: &[u8] = b"ccollections\nOrderedDict\n";
const ROOT: &[u8] = b"\x80\x02ccollections\nOrderedDict\nq\x00)Rq\x01(";

fn prefix(data: &[u8], n: usize) -> Result<&[u8]> {
    data.get(..n).ok_or("truncated checkpoint field".into())
}
fn normalize(header: &[u8]) -> Result<Vec<u8>> {
    let bytes = header
        .strip_prefix(ROOT)
        .ok_or("unsupported checkpoint header")?;
    normalize_body(bytes, 0)
}
fn normalize_body(mut bytes: &[u8], memo: u8) -> Result<Vec<u8>> {
    let mut out = b"\x80\x02}q\x00q\x01(".to_vec();
    while let Some(&op) = bytes.first() {
        // Walk record boundaries so a parameter name or a large integer
        // containing a pickle opcode is always treated as data.
        let len = match op {
            b'X' => 5 + u32::from_le_bytes(prefix(bytes, 5)?[1..].try_into()?) as usize,
            b'c' => {
                let symbol = [
                    ORDERED,
                    b"ctorch._utils\n_rebuild_tensor_v2\n",
                    b"ctorch\nFloatStorage\n",
                    b"ctorch\nLongStorage\n",
                    b"ctorch\nHalfStorage\n",
                    b"ctorch\nDoubleStorage\n",
                ]
                .into_iter()
                .find(|p| bytes.starts_with(p))
                .ok_or("non-tensor checkpoint symbol")?;
                symbol.len()
            }
            b'h' if bytes.get(1) == Some(&memo) => {
                out.extend_from_slice(ORDERED);
                bytes = &bytes[2..];
                continue;
            }
            b'q' | b'K' | b'h' => 2,
            b'M' => 3,
            b'r' | b'j' | b'J' => 5,
            b'(' | b')' | b'Q' | b'R' | b't' | 0x85..=0x89 => 1,
            // The trailing module versions describe the old module tree.
            // They are not tensor entries in a flat parameter dictionary.
            b'u' | b's' => {
                let tail = &bytes[1..];
                if tail != b"."
                    && !(tail.starts_with(b"}")
                        && tail.ends_with(b"b.")
                        && tail.windows(9).any(|w| w == b"_metadata"))
                {
                    return Err("unsupported state dictionary trailer".into());
                }
                out.extend_from_slice(&[op, b'.']);
                return Ok(out);
            }
            _ => return Err(format!("unsupported state tensor record {op:#x}").into()),
        };
        out.extend_from_slice(prefix(bytes, len)?);
        bytes = &bytes[len..];
    }
    Err("incomplete state dictionary".into())
}

pub fn load(store: &mut tch::nn::VarStore, path: &Path) -> Result<()> {
    load_state(store, path, None)
}

/// The temporal archive wraps a plain tensor dictionary in a fixed
/// {kind, state} envelope. Match that tag, keeping tensor memo indices intact.
fn unpack(header: &[u8], kind: &str) -> Result<Vec<u8>> {
    for memo in [true, false] {
        let mut outer = b"\x80\x02}".to_vec();
        if memo {
            outer.extend_from_slice(b"q\x00");
        }
        outer.push(b'(');
        let keys = if kind == "rgb-v1" {
            ["proposals", kind, "weights"]
        } else {
            ["kind", kind, "state"]
        };
        for (i, key) in keys.iter().enumerate() {
            text(&mut outer, key)?;
            if memo {
                outer.extend_from_slice(&[b'q', i as u8 + 1]);
            }
        }
        if let Some(inner) = header
            .strip_prefix(&outer[..])
            .and_then(|v| v.strip_suffix(b"u."))
        {
            if let Some(bytes) = inner.strip_prefix(b"ccollections\nOrderedDict\nq\x04)Rq\x05(") {
                return normalize_body(&[bytes, b"."].concat(), 4);
            }
            if inner.starts_with(b"}") && inner.ends_with(b"u") {
                return Ok([b"\x80\x02".as_slice(), inner, b"."].concat());
            }
        }
    }
    Err("wrong measurement architecture or state dictionary".into())
}
pub(crate) fn load_state(
    store: &mut tch::nn::VarStore,
    path: &Path,
    kind: Option<&str>,
) -> Result<()> {
    load_tag(store, path, kind, false, false).map(|_| ())
}
pub(crate) fn load_ball(store: &mut tch::nn::VarStore, path: &Path) -> Result<bool> {
    load_tag(store, path, Some("rgb-v1"), true, false)
}
pub(crate) fn load_refiner(store: &mut tch::nn::VarStore, path: &Path, name: &str) -> Result<()> {
    load_tag(store, path, Some(name), false, true).map(|_| ())
}
fn refiner(header: &[u8], name: &str) -> Result<Vec<u8>> {
    // The historical model name precedes the weights, and a positive
    // training epoch follows the module versions in each archived file.
    for memo in [false, true] {
        let mut outer = b"\x80\x02}".to_vec();
        if memo {
            outer.extend_from_slice(b"q\x00");
        }
        outer.push(b'(');
        for (i, key) in ["name", name, "weights"].iter().enumerate() {
            text(&mut outer, key)?;
            if memo {
                outer.extend_from_slice(&[b'q', i as u8 + 1]);
            }
        }
        let Some(bytes) = header
            .strip_prefix(outer.as_slice())
            .and_then(|b| b.strip_suffix(b"u."))
        else {
            continue;
        };
        let tag = b"X\x05\x00\x00\x00epoch";
        let mark = bytes
            .windows(tag.len())
            .rposition(|s| s == tag)
            .ok_or("missing training epoch")?;
        let epoch = match &bytes[mark + tag.len()..] {
            [b'r', _, _, _, _, rest @ ..] | [b'q', _, rest @ ..] if memo => rest,
            b if !memo => b,
            _ => return Err("invalid epoch tag".into()),
        };
        let epoch = match epoch {
            [b'K', x] => i32::from(*x),
            [b'M', a, b] => i32::from(u16::from_le_bytes([*a, *b])),
            [b'J', a, b, c, d] => i32::from_le_bytes([*a, *b, *c, *d]),
            _ => return Err("invalid epoch value".into()),
        };
        if epoch <= 0 {
            return Err("expected a positive epoch".into());
        }
        let state = &bytes[..mark];
        if let Some(data) = state.strip_prefix(b"ccollections\nOrderedDict\nq\x04)Rq\x05(") {
            return normalize_body(&[data, b"."].concat(), 4);
        }
        if state.starts_with(b"}(") && state.ends_with(b"u") {
            return Ok([b"\x80\x02".as_slice(), state, b"."].concat());
        }
    }
    Err("wrong refiner or invalid weights".into())
}
fn load_tag(
    store: &mut tch::nn::VarStore,
    path: &Path,
    kind: Option<&str>,
    allow_white: bool,
    scaling: bool,
) -> Result<bool> {
    if path
        .extension()
        .is_none_or(|ext| ext != "pt" && ext != "bin")
    {
        if kind.is_some() && !allow_white {
            return Err("expected tagged native checkpoint".into());
        }
        store.load(path)?;
        return Ok(false);
    }
    let mut input = ZipArchive::new(File::open(path)?)?;
    let name = {
        let mut metadata = input
            .file_names()
            .filter(|name| name.ends_with("/data.pkl"));
        let name = metadata.next().ok_or("no checkpoint metadata")?.to_string();
        if metadata.next().is_some() {
            return Err("ambiguous checkpoint metadata".into());
        }
        name
    };
    let mut header = vec![];
    input
        .by_name(&name)?
        .take(16 * 1024 * 1024)
        .read_to_end(&mut header)?;
    let kind = if allow_white && !header.windows(9).any(|s| s == b"proposals") {
        None
    } else {
        kind
    };
    let fixed = match kind {
        Some(name) if scaling => refiner(&header, name)?,
        Some(name) => unpack(&header, name)?,
        None if header.starts_with(ROOT) => normalize(&header)?,
        None => {
            store.load(path)?;
            return Ok(false);
        }
    };
    let temp = tempfile::tempdir()?;
    let normalized = temp.path().join("weights.pt");
    let mut writer = ZipWriter::new(File::create_new(&normalized)?);
    for i in 0..input.len() {
        let file = input.by_index(i)?;
        if file.name() == name {
            writer.start_file(
                &name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )?;
            writer.write_all(&fixed)?;
        } else {
            writer.raw_copy_file(file)?;
        }
    }
    writer.finish()?;
    store.load(normalized)?;
    Ok(kind.is_some())
}

#[test]
fn only_root_changes_and_embedded_opcodes_are_opaque() -> Result<()> {
    let body = b"X\x03\0\0\0uh\0h\0)Ru.";
    let result = normalize(&[ROOT, body].concat())?;
    assert!(result.ends_with(&[&body[..8], ORDERED, b")Ru."].concat()));
    for bad in [
        &b""[..],
        b"X\xff\xff",
        b"cother\nthing\nu.",
        b"u}unexpectedb.",
    ] {
        assert!(normalize(&[ROOT, bad].concat()).is_err());
    }
    Ok(())
}
