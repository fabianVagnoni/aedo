//! In-memory rewrite of the Kokoro graph's `STFT` node into a `Conv`.
//!
//! ONNX Runtime has no GPU kernel for `STFT`: on the WebGPU execution
//! provider that one node runs on the CPU, which costs a GPU-to-CPU copy, a
//! slow CPU DFT (about 120 ms per sentence) and a copy back. The generator's
//! STFT (`n_fft` 20, hop 5, periodic Hann window, one-sided) is exactly a
//! strided 1-D convolution with 22 fixed filters (11 cosine and 11 sine
//! rows, each multiplied by the window), so we replace
//! `Reshape -> STFT -> Transpose` with `Conv -> Reshape -> Transpose`, which
//! every execution provider runs natively. The CPU provider gets faster
//! too.
//!
//! The model file is pinned by SHA-256, so the rewrite expects its exact
//! structure and refuses anything else (the caller then keeps the original
//! graph). The rewrite works on the protobuf wire format: only the
//! `GraphProto` fields it touches are decoded; everything else is copied
//! byte for byte.
//!
//! One detail is not a plain DFT. The graph turns the spectrum into a phase
//! with `atan(im / re)` plus `Where` branches, which yields -pi where
//! `im == 0` and `re < 0`; the PyTorch model was trained with
//! `torch.angle`, which yields +pi there. The DC and Nyquist bins have an
//! imaginary part of exactly zero in our exact convolution, so their bias is
//! a tiny positive `PHASE_BIAS`, which steers those bins to +pi as in
//! training (ONNX Runtime's own STFT leaves rounding noise there, so its
//! sign is effectively random).

use std::f64::consts::PI;

/// Added to the imaginary part of the DC and Nyquist bins. Far below any
/// real signal, far above `f32` denormals.
const PHASE_BIAS: f32 = 1e-20;

#[derive(Debug, thiserror::Error)]
#[error("Kokoro graph rewrite: {0}")]
pub struct PatchError(String);

fn err<T>(msg: impl Into<String>) -> Result<T, PatchError> {
    Err(PatchError(msg.into()))
}

// ---- protobuf wire format -------------------------------------------------

const VARINT: u8 = 0;
const I64: u8 = 1;
const LEN: u8 = 2;
const I32: u8 = 5;

/// One top-level field of a message: its number, wire type, payload (the
/// bytes after the length prefix for `LEN`, the value bytes otherwise) and
/// the whole encoded field including its tag.
#[derive(Debug, Clone, Copy)]
struct Field<'a> {
    num: u32,
    wire: u8,
    payload: &'a [u8],
    raw: &'a [u8],
}

impl Field<'_> {
    fn varint(&self) -> Result<u64, PatchError> {
        let mut pos = 0;
        read_varint(self.payload, &mut pos)
    }

    fn str(&self) -> Result<&str, PatchError> {
        std::str::from_utf8(self.payload).or_else(|_| err("field is not UTF-8"))
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64, PatchError> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let Some(&byte) = buf.get(*pos) else {
            return err("truncated varint");
        };
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    err("varint too long")
}

fn fields(buf: &[u8]) -> Result<Vec<Field<'_>>, PatchError> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < buf.len() {
        let start = pos;
        let tag = read_varint(buf, &mut pos)?;
        let (num, wire) = ((tag >> 3) as u32, (tag & 7) as u8);
        let value_start = pos;
        let payload = match wire {
            VARINT => {
                read_varint(buf, &mut pos)?;
                &buf[value_start..pos]
            }
            I64 | I32 => {
                pos += if wire == I64 { 8 } else { 4 };
                buf.get(value_start..pos)
                    .ok_or(PatchError("truncated fixed field".into()))?
            }
            LEN => {
                let len = read_varint(buf, &mut pos)? as usize;
                let begin = pos;
                pos = begin
                    .checked_add(len)
                    .ok_or(PatchError("bad length".into()))?;
                buf.get(begin..pos)
                    .ok_or(PatchError("truncated field".into()))?
            }
            other => return err(format!("unsupported wire type {other}")),
        };
        out.push(Field {
            num,
            wire,
            payload,
            raw: &buf[start..pos],
        });
    }
    Ok(out)
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_tag(out: &mut Vec<u8>, num: u32, wire: u8) {
    put_varint(out, (u64::from(num) << 3) | u64::from(wire));
}

fn put_len(out: &mut Vec<u8>, num: u32, bytes: &[u8]) {
    put_tag(out, num, LEN);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn put_int(out: &mut Vec<u8>, num: u32, v: i64) {
    put_tag(out, num, VARINT);
    put_varint(out, v as u64);
}

// ---- the ONNX messages we read and write ------------------------------------

// ModelProto.graph; GraphProto.node / .initializer; NodeProto fields;
// AttributeProto fields; TensorProto fields (onnx.proto3 field numbers).
const MODEL_GRAPH: u32 = 7;
const GRAPH_NODE: u32 = 1;
const GRAPH_INITIALIZER: u32 = 5;
const NODE_INPUT: u32 = 1;
const NODE_OUTPUT: u32 = 2;
const NODE_NAME: u32 = 3;
const NODE_OP_TYPE: u32 = 4;
const NODE_ATTRIBUTE: u32 = 5;
const ATTR_NAME: u32 = 1;
const ATTR_I: u32 = 3;
const ATTR_INTS: u32 = 8;
const ATTR_TYPE: u32 = 20;
const ATTR_TYPE_INT: i64 = 2;
const ATTR_TYPE_INTS: i64 = 7;
const TENSOR_DIMS: u32 = 1;
const TENSOR_DATA_TYPE: u32 = 2;
const TENSOR_FLOAT_DATA: u32 = 4;
const TENSOR_INT64_DATA: u32 = 7;
const TENSOR_NAME: u32 = 8;
const TENSOR_RAW_DATA: u32 = 9;
const FLOAT: i64 = 1;
const INT64: i64 = 7;

#[derive(Debug, Default)]
struct Node {
    inputs: Vec<String>,
    outputs: Vec<String>,
    op_type: String,
    /// Integer attributes by name, `int` ones as one-element lists (enough
    /// for a Transpose's `perm` and an STFT's `onesided`).
    ints: Vec<(String, Vec<i64>)>,
}

impl Node {
    fn ints(&self, name: &str) -> Option<&[i64]> {
        self.ints
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_slice())
    }
}

fn parse_node(buf: &[u8]) -> Result<Node, PatchError> {
    let mut node = Node::default();
    for f in fields(buf)? {
        match f.num {
            NODE_INPUT => node.inputs.push(f.str()?.to_string()),
            NODE_OUTPUT => node.outputs.push(f.str()?.to_string()),
            NODE_OP_TYPE => node.op_type = f.str()?.to_string(),
            NODE_ATTRIBUTE => {
                let mut name = String::new();
                let mut ints = Vec::new();
                for a in fields(f.payload)? {
                    match (a.num, a.wire) {
                        (ATTR_NAME, LEN) => name = a.str()?.to_string(),
                        (ATTR_I, VARINT) => ints.push(a.varint()? as i64),
                        (ATTR_INTS, VARINT) => ints.push(a.varint()? as i64),
                        (ATTR_INTS, LEN) => {
                            let mut pos = 0;
                            while pos < a.payload.len() {
                                ints.push(read_varint(a.payload, &mut pos)? as i64);
                            }
                        }
                        _ => {}
                    }
                }
                node.ints.push((name, ints));
            }
            _ => {}
        }
    }
    Ok(node)
}

/// Values of a FLOAT or INT64 initializer, widened to f64; `None` for other
/// types (the graph has INT32 and BOOL constants the rewrite never reads).
fn tensor_values(buf: &[u8]) -> Result<Option<(String, Vec<f64>)>, PatchError> {
    let (mut name, mut data_type, mut values) = (String::new(), 0i64, Vec::new());
    let mut raw: &[u8] = &[];
    for f in fields(buf)? {
        match (f.num, f.wire) {
            (TENSOR_NAME, LEN) => name = f.str()?.to_string(),
            (TENSOR_DATA_TYPE, VARINT) => data_type = f.varint()? as i64,
            (TENSOR_RAW_DATA, LEN) => raw = f.payload,
            (TENSOR_FLOAT_DATA, LEN) => values.extend(
                f.payload
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c) as f64),
            ),
            (TENSOR_FLOAT_DATA, I32) => {
                values.push(f32::from_le_bytes(f.payload.try_into().unwrap()) as f64)
            }
            (TENSOR_INT64_DATA, VARINT) => values.push(f.varint()? as i64 as f64),
            (TENSOR_INT64_DATA, LEN) => {
                let mut pos = 0;
                while pos < f.payload.len() {
                    values.push(read_varint(f.payload, &mut pos)? as i64 as f64);
                }
            }
            _ => {}
        }
    }
    if !raw.is_empty() {
        values = match data_type {
            FLOAT => raw
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| f32::from_le_bytes(*c) as f64)
                .collect(),
            INT64 => raw
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| i64::from_le_bytes(*c) as f64)
                .collect(),
            _ => return Ok(None),
        };
    }
    Ok(Some((name, values)))
}

fn tensor(name: &str, dims: &[i64], data_type: i64, raw: &[u8]) -> Vec<u8> {
    let mut t = Vec::new();
    for &d in dims {
        put_int(&mut t, TENSOR_DIMS, d);
    }
    put_int(&mut t, TENSOR_DATA_TYPE, data_type);
    put_len(&mut t, TENSOR_NAME, name.as_bytes());
    put_len(&mut t, TENSOR_RAW_DATA, raw);
    t
}

fn f32_tensor(name: &str, dims: &[i64], values: &[f32]) -> Vec<u8> {
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    tensor(name, dims, FLOAT, &raw)
}

fn i64_tensor(name: &str, values: &[i64]) -> Vec<u8> {
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    tensor(name, &[values.len() as i64], INT64, &raw)
}

enum Attr<'a> {
    #[cfg_attr(not(test), allow(dead_code))] // only the test graph uses it
    Int(&'a str, i64),
    Ints(&'a str, &'a [i64]),
}

fn node(op: &str, name: &str, inputs: &[&str], outputs: &[&str], attrs: &[Attr]) -> Vec<u8> {
    let mut n = Vec::new();
    for i in inputs {
        put_len(&mut n, NODE_INPUT, i.as_bytes());
    }
    for o in outputs {
        put_len(&mut n, NODE_OUTPUT, o.as_bytes());
    }
    put_len(&mut n, NODE_NAME, name.as_bytes());
    put_len(&mut n, NODE_OP_TYPE, op.as_bytes());
    for attr in attrs {
        let mut a = Vec::new();
        match attr {
            Attr::Int(key, v) => {
                put_len(&mut a, ATTR_NAME, key.as_bytes());
                put_int(&mut a, ATTR_I, *v);
                put_int(&mut a, ATTR_TYPE, ATTR_TYPE_INT);
            }
            Attr::Ints(key, vs) => {
                put_len(&mut a, ATTR_NAME, key.as_bytes());
                for v in *vs {
                    put_int(&mut a, ATTR_INTS, *v);
                }
                put_int(&mut a, ATTR_TYPE, ATTR_TYPE_INTS);
            }
        }
        put_len(&mut n, NODE_ATTRIBUTE, &a);
    }
    n
}

// ---- the rewrite -----------------------------------------------------------

/// The DFT filters for a one-sided STFT as one Conv weight `[2 * bins, 1,
/// n_fft]` (real rows, then imaginary rows) and its bias.
fn stft_filters(window: &[f64]) -> (Vec<f32>, Vec<f32>, usize) {
    let n_fft = window.len();
    let bins = n_fft / 2 + 1;
    let mut weight = vec![0f32; 2 * bins * n_fft];
    for k in 0..bins {
        for (n, w) in window.iter().enumerate() {
            let angle = 2.0 * PI * (k * n % n_fft) as f64 / n_fft as f64;
            let (re, im) = (angle.cos() * w, -angle.sin() * w);
            // Exact zeros where the DFT has them (sin(0), sin(pi), ...), so
            // the DC and Nyquist imaginary parts are exactly zero.
            let snap = |x: f64| if x.abs() < 1e-12 { 0.0 } else { x as f32 };
            weight[k * n_fft + n] = snap(re);
            weight[(bins + k) * n_fft + n] = snap(im);
        }
    }
    let mut bias = vec![0f32; 2 * bins];
    bias[bins] = PHASE_BIAS;
    if n_fft.is_multiple_of(2) {
        bias[2 * bins - 1] = PHASE_BIAS;
    }
    (weight, bias, bins)
}

/// Returns `model` with its one `STFT` node rewritten as a `Conv`.
pub fn patch_stft(model: &[u8]) -> Result<Vec<u8>, PatchError> {
    let top = fields(model)?;
    let Some(graph_field) = top.iter().find(|f| f.num == MODEL_GRAPH && f.wire == LEN) else {
        return err("no graph");
    };
    let graph = fields(graph_field.payload)?;

    let mut nodes = Vec::new();
    let mut initializers = std::collections::HashMap::new();
    for (i, f) in graph.iter().enumerate() {
        match (f.num, f.wire) {
            (GRAPH_NODE, LEN) => nodes.push((i, parse_node(f.payload)?)),
            (GRAPH_INITIALIZER, LEN) => {
                // Only small tensors are worth decoding (the STFT constants).
                if f.payload.len() < 4096 {
                    if let Some((name, values)) = tensor_values(f.payload)? {
                        initializers.insert(name, values);
                    }
                }
            }
            _ => {}
        }
    }
    let consumers = |name: &str| {
        nodes
            .iter()
            .filter(|(_, n)| n.inputs.iter().any(|i| i == name))
            .collect::<Vec<_>>()
    };
    let producer = |name: &str| {
        nodes
            .iter()
            .find(|(_, n)| n.outputs.iter().any(|o| o == name))
    };

    let stfts: Vec<_> = nodes.iter().filter(|(_, n)| n.op_type == "STFT").collect();
    let [(stft_at, stft)] = stfts.as_slice() else {
        return err(format!("expected one STFT node, found {}", stfts.len()));
    };
    let [signal, step, window, length] = stft.inputs.as_slice() else {
        return err("STFT without window and frame length");
    };
    let constant = |name: &String| {
        initializers
            .get(name)
            .ok_or_else(|| PatchError(format!("STFT input {name} is not a constant")))
    };
    let (step, window, length) = (constant(step)?, constant(window)?, constant(length)?);
    let (n_fft, hop) = (window.len(), step.first().copied().unwrap_or(0.0) as i64);
    if n_fft < 2 || length.first().copied() != Some(n_fft as f64) || hop < 1 {
        return err("unexpected STFT parameters");
    }
    // The filters compute the one-sided spectrum (ONNX's default).
    if stft.ints("onesided").is_some_and(|v| v != [1]) {
        return err("STFT is not onesided");
    }

    // signal = Reshape(x, [batch, samples]) of the 3-D padded audio `x`
    // ([batch, 1, samples]); the Conv takes `x` directly, so check that it
    // is that: a Pad's output, flattened to two dimensions.
    let Some((reshape_at, reshape)) = producer(signal).filter(|(_, n)| n.op_type == "Reshape")
    else {
        return err("STFT signal is not a Reshape");
    };
    let [audio, target] = reshape.inputs.as_slice() else {
        return err("Reshape without a shape");
    };
    let two_dims = match initializers.get(target) {
        Some(dims) => dims.len() == 2,
        None => producer(target).is_some_and(|(_, n)| n.op_type == "Concat" && n.inputs.len() == 2),
    };
    if !two_dims {
        return err("the STFT's Reshape does not flatten to [batch, samples]");
    }
    if producer(audio).is_none_or(|(_, n)| n.op_type != "Pad") {
        return err("the STFT's Reshape does not read the padded audio (a Pad)");
    }
    let audio = audio.clone();
    let reshape_only_feeds_stft = consumers(signal).len() == 1;

    // STFT gives [batch, frames, bins, 2]; the graph transposes it to
    // [batch, bins, frames, 2] and only uses that.
    let stft_users = consumers(&stft.outputs[0]);
    let [(transpose_at, transpose)] = stft_users.as_slice() else {
        return err("STFT output has more than one consumer");
    };
    if transpose.op_type != "Transpose" || transpose.ints("perm") != Some(&[0, 2, 1, 3][..]) {
        return err("STFT is not followed by Transpose(perm 0,2,1,3)");
    }
    let out = transpose.outputs[0].clone();

    let (weight, bias, bins) = stft_filters(window);
    let replacement = [
        node(
            "Conv",
            "local_voice/stft_as_conv",
            &[&audio, "local_voice/stft_w", "local_voice/stft_b"],
            &["local_voice/stft_conv"],
            &[
                Attr::Ints("kernel_shape", &[n_fft as i64]),
                Attr::Ints("strides", &[hop]),
            ],
        ),
        // [batch, 2 * bins, frames] -> [batch, 2, bins, frames]
        node(
            "Reshape",
            "local_voice/stft_split",
            &["local_voice/stft_conv", "local_voice/stft_shape"],
            &["local_voice/stft_split"],
            &[],
        ),
        // -> [batch, bins, frames, 2], what the Transpose produced.
        node(
            "Transpose",
            "local_voice/stft_complex_last",
            &["local_voice/stft_split"],
            &[&out],
            &[Attr::Ints("perm", &[0, 2, 3, 1])],
        ),
    ];
    let new_initializers = [
        f32_tensor(
            "local_voice/stft_w",
            &[2 * bins as i64, 1, n_fft as i64],
            &weight,
        ),
        f32_tensor("local_voice/stft_b", &[2 * bins as i64], &bias),
        i64_tensor("local_voice/stft_shape", &[0, 2, bins as i64, -1]),
    ];
    let mut new_graph = Vec::with_capacity(graph_field.payload.len() + 4096);
    for (i, f) in graph.iter().enumerate() {
        if i == *stft_at {
            for n in &replacement {
                put_len(&mut new_graph, GRAPH_NODE, n);
            }
        } else if i == *transpose_at || (i == *reshape_at && reshape_only_feeds_stft) {
            // dropped
        } else {
            new_graph.extend_from_slice(f.raw);
        }
    }
    for t in &new_initializers {
        put_len(&mut new_graph, GRAPH_INITIALIZER, t);
    }

    let mut out_model = Vec::with_capacity(model.len() + 4096);
    for f in &top {
        if std::ptr::eq(f.raw, graph_field.raw) {
            put_len(&mut out_model, MODEL_GRAPH, &new_graph);
        } else {
            out_model.extend_from_slice(f.raw);
        }
    }
    Ok(out_model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hann(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())
            .collect()
    }

    /// Samples of the tiny model's input `x` (`[1, 1, SAMPLES]`).
    const SAMPLES: i64 = 200;

    /// What [`tiny`] builds: Kokoro's generator by default.
    struct Tiny {
        onesided: i64,
        /// The Reshape's target shape (Kokoro flattens to `[batch, samples]`).
        shape: &'static [i64],
        /// Whether the Reshape reads a `Pad` of `x` (as in Kokoro) or `x`.
        padded: bool,
    }

    const KOKORO_LIKE: Tiny = Tiny {
        onesided: 1,
        shape: &[1, -1],
        padded: true,
    };

    /// A `ValueInfoProto`: a float tensor, with its shape if given.
    fn float_value(name: &str, dims: Option<&[i64]>) -> Vec<u8> {
        let mut tensor_type = Vec::new();
        put_int(&mut tensor_type, 1, FLOAT); // elem_type
        if let Some(dims) = dims {
            let mut shape = Vec::new();
            for &d in dims {
                let mut dim = Vec::new();
                put_int(&mut dim, 1, d); // dim_value
                put_len(&mut shape, 1, &dim);
            }
            put_len(&mut tensor_type, 2, &shape);
        }
        let mut type_proto = Vec::new();
        put_len(&mut type_proto, 1, &tensor_type); // tensor_type
        let mut v = Vec::new();
        put_len(&mut v, 1, name.as_bytes());
        put_len(&mut v, 2, &type_proto);
        v
    }

    /// A runnable graph shaped like Kokoro's generator:
    /// `x [1, 1, samples] -> Pad -> Reshape [1, samples'] -> STFT ->
    /// Transpose(0, 2, 1, 3) -> y [1, bins, frames, 2]`.
    fn tiny(t: &Tiny) -> Vec<u8> {
        let signal = if t.padded { "xp" } else { "x" };
        let mut g = Vec::new();
        if t.padded {
            let pad = node("Pad", "p", &["x", "pads"], &["xp"], &[]);
            put_len(&mut g, GRAPH_NODE, &pad);
        }
        let reshape = node("Reshape", "r", &[signal, "shape"], &["sig"], &[]);
        put_len(&mut g, GRAPH_NODE, &reshape);
        let stft = node(
            "STFT",
            "s",
            &["sig", "step", "win", "len"],
            &["spec"],
            &[Attr::Int("onesided", t.onesided)],
        );
        put_len(&mut g, GRAPH_NODE, &stft);
        let perm = Attr::Ints("perm", &[0, 2, 1, 3]);
        put_len(&mut g, GRAPH_NODE, &node("Transpose", "t", &["spec"], &["y"], &[perm]));
        put_len(&mut g, 2, b"tiny"); // name
        let win: Vec<f32> = hann(20).iter().map(|&v| v as f32).collect();
        put_len(&mut g, GRAPH_INITIALIZER, &i64_tensor("pads", &[0, 0, 10, 0, 0, 10]));
        put_len(&mut g, GRAPH_INITIALIZER, &i64_tensor("shape", t.shape));
        // frame_step and frame_length are scalars.
        let scalar = |name: &str, v: i64| tensor(name, &[], INT64, &v.to_le_bytes());
        put_len(&mut g, GRAPH_INITIALIZER, &scalar("step", 5));
        put_len(&mut g, GRAPH_INITIALIZER, &f32_tensor("win", &[20], &win));
        put_len(&mut g, GRAPH_INITIALIZER, &scalar("len", 20));
        // Kokoro also has small INT32 constants, which the rewrite skips.
        put_len(&mut g, GRAPH_INITIALIZER, &tensor("i32", &[1], 6, &[7, 0, 0, 0]));
        put_len(&mut g, 11, &float_value("x", Some(&[1, 1, SAMPLES]))); // input
        put_len(&mut g, 12, &float_value("y", None)); // output
        let mut opset = Vec::new();
        put_len(&mut opset, 1, b""); // domain: the default ONNX domain
        put_int(&mut opset, 2, 20); // version, as in Kokoro
        let mut m = Vec::new();
        put_int(&mut m, 1, 9); // ir_version, as in Kokoro
        put_len(&mut m, MODEL_GRAPH, &g);
        put_len(&mut m, 8, &opset); // opset_import
        m
    }

    fn tiny_model() -> Vec<u8> {
        tiny(&KOKORO_LIKE)
    }

    #[test]
    fn varints_round_trip() {
        for v in [
            0u64,
            1,
            127,
            128,
            300,
            u32::MAX as u64,
            u64::MAX,
            (-1i64) as u64,
        ] {
            let mut buf = Vec::new();
            put_varint(&mut buf, v);
            let mut pos = 0;
            assert_eq!(read_varint(&buf, &mut pos).unwrap(), v);
            assert_eq!(pos, buf.len());
        }
    }

    #[test]
    fn rewrites_stft_into_conv_and_keeps_other_fields() {
        let original = tiny_model();
        let patched = patch_stft(&original).unwrap();
        let top = fields(&patched).unwrap();
        assert_eq!(top.iter().map(|f| f.num).collect::<Vec<_>>(), vec![1, 7, 8]);
        assert_eq!(top[2].raw, fields(&original).unwrap()[2].raw, "opset_import kept");

        let graph = fields(top[1].payload).unwrap();
        let ops: Vec<String> = graph
            .iter()
            .filter(|f| f.num == GRAPH_NODE)
            .map(|f| parse_node(f.payload).unwrap().op_type)
            .collect();
        assert_eq!(ops, ["Pad", "Conv", "Reshape", "Transpose"]);
        let last =
            parse_node(graph.iter().rfind(|f| f.num == GRAPH_NODE).unwrap().payload).unwrap();
        assert_eq!(
            last.outputs,
            ["y"],
            "the graph's consumers still find their input"
        );
        let conv = parse_node(graph[1].payload).unwrap();
        assert_eq!(
            conv.inputs[0], "xp",
            "the Conv reads the padded 3-D audio, not the reshaped signal"
        );

        let tensors: Vec<(String, Vec<f64>)> = graph
            .iter()
            .filter(|f| f.num == GRAPH_INITIALIZER)
            .filter_map(|f| tensor_values(f.payload).unwrap())
            .collect();
        let kept = graph.iter().filter(|f| f.num == GRAPH_INITIALIZER).count();
        assert_eq!(
            kept,
            tensors.len() + 1,
            "the INT32 constant is kept as it was"
        );
        let w = &tensors
            .iter()
            .find(|(n, _)| n == "local_voice/stft_w")
            .unwrap()
            .1;
        assert_eq!(w.len(), 22 * 20);
        let b = &tensors
            .iter()
            .find(|(n, _)| n == "local_voice/stft_b")
            .unwrap()
            .1;
        assert_eq!(b.iter().filter(|&&v| v > 0.0).count(), 2);
    }

    #[test]
    fn filters_compute_the_one_sided_dft_of_a_windowed_frame() {
        let window = hann(20);
        let (w, _, bins) = stft_filters(&window);
        let frame: Vec<f64> = (0..20).map(|i| ((i * 7 % 11) as f64 - 5.0) / 5.0).collect();
        for k in 0..bins {
            let (mut re, mut im) = (0.0, 0.0);
            for n in 0..20 {
                let a = 2.0 * PI * (k * n) as f64 / 20.0;
                re += frame[n] * window[n] * a.cos();
                im -= frame[n] * window[n] * a.sin();
            }
            let conv = |row: usize| {
                (0..20)
                    .map(|n| frame[n] * w[row * 20 + n] as f64)
                    .sum::<f64>()
            };
            assert!((conv(k) - re).abs() < 1e-5, "re bin {k}");
            assert!((conv(bins + k) - im).abs() < 1e-5, "im bin {k}");
        }
        // DC and Nyquist rows have exactly zero imaginary filters.
        assert!(w[bins * 20..(bins + 1) * 20].iter().all(|&v| v == 0.0));
        assert!(w[(2 * bins - 1) * 20..].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn refuses_a_two_sided_stft() {
        let model = tiny(&Tiny {
            onesided: 0,
            ..KOKORO_LIKE
        });
        let e = patch_stft(&model).unwrap_err().to_string();
        assert!(e.contains("onesided"), "{e}");
    }

    #[test]
    fn refuses_a_reshape_that_does_not_flatten_to_batch_and_samples() {
        let model = tiny(&Tiny {
            shape: &[1, -1, 1],
            ..KOKORO_LIKE
        });
        let e = patch_stft(&model).unwrap_err().to_string();
        assert!(e.contains("Reshape"), "{e}");
    }

    #[test]
    fn refuses_a_signal_that_is_not_the_padded_audio() {
        let model = tiny(&Tiny {
            padded: false,
            ..KOKORO_LIKE
        });
        let e = patch_stft(&model).unwrap_err().to_string();
        assert!(e.contains("Pad"), "{e}");
    }

    /// Runs the tiny model and its rewrite on ONNX Runtime's CPU provider
    /// and compares the spectra, except the imaginary part of the DC and
    /// Nyquist bins (0 plus the phase bias in the rewrite, rounding noise in
    /// ONNX Runtime's STFT). `onnxruntime.dll` from `TTS_RS_ONNXRUNTIME`,
    /// else the copy the app's tests use under `.bench/tts-assets`.
    #[test]
    #[ignore = "needs onnxruntime.dll (docs/benchmarks/tts.md)"]
    fn the_rewrite_computes_what_onnx_runtime_stft_computes() {
        use ort::session::Session;
        use ort::value::TensorRef;
        let dll = std::env::var_os("TTS_RS_ONNXRUNTIME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
                    "../../../.bench/tts-assets/tts/onnxruntime-webgpu-1.27.0/onnxruntime/capi/onnxruntime.dll",
                )
            });
        let env = super::super::model::environment(&dll).unwrap();
        let x: Vec<f32> = (0..SAMPLES)
            .map(|i| ((i * 37 % 101) as f32 - 50.0) / 50.0 + (i as f32 * 0.3).sin())
            .collect();
        let run = |model: &[u8]| {
            let mut s = Session::builder(env)
                .unwrap()
                .commit_from_memory(model)
                .unwrap();
            let input = TensorRef::from_array_view(([1usize, 1, SAMPLES as usize], &x[..])).unwrap();
            let out = s.run(ort::inputs!["x" => input]).unwrap();
            let (shape, y) = out[0].try_extract_tensor::<f32>().unwrap();
            (shape.to_vec(), y.to_vec())
        };
        let (shape, want) = run(&tiny_model());
        let (patched_shape, got) = run(&patch_stft(&tiny_model()).unwrap());
        assert_eq!(shape, patched_shape);
        let (bins, frames) = (shape[1] as usize, shape[2] as usize);
        assert_eq!((bins, frames), (11, (SAMPLES as usize + 20 - 20) / 5 + 1));
        let mut compared = 0;
        for k in 0..bins {
            for t in 0..frames {
                for c in 0..2 {
                    if c == 1 && (k == 0 || k == bins - 1) {
                        continue;
                    }
                    let i = (k * frames + t) * 2 + c;
                    assert!(
                        (want[i] - got[i]).abs() < 1e-4,
                        "bin {k} frame {t} part {c}: {} vs {}",
                        want[i],
                        got[i]
                    );
                    compared += 1;
                }
            }
        }
        assert_eq!(compared, bins * frames * 2 - 2 * frames);
    }

    #[test]
    fn refuses_a_graph_without_stft() {
        let mut g = Vec::new();
        put_len(&mut g, GRAPH_NODE, &node("Relu", "r", &["x"], &["y"], &[]));
        let mut m = Vec::new();
        put_len(&mut m, MODEL_GRAPH, &g);
        assert!(patch_stft(&m).is_err());
    }
}
