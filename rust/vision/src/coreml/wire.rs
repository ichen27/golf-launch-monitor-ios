//! Core ML NeuralNetwork (specification version 4) writer for the original
//! iOS checkpoints. Field numbers use Apple's Model, FeatureTypes and
//! NeuralNetwork protobuf schemas. Only fixed shape float32 tensors occur.
#[derive(Default)]
pub struct Message(pub Vec<u8>);
fn varint(buf: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        buf.push((n as u8) | 0x80);
        n >>= 7;
    }
    buf.push(n as u8);
}
impl Message {
    pub fn int(mut self, field: usize, v: usize) -> Self {
        varint(&mut self.0, field << 3);
        varint(&mut self.0, v);
        self
    }
    pub fn float(mut self, field: usize, v: f32) -> Self {
        varint(&mut self.0, (field << 3) | 5);
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn data(mut self, field: usize, v: &[u8]) -> Self {
        varint(&mut self.0, (field << 3) | 2);
        varint(&mut self.0, v.len());
        self.0.extend_from_slice(v);
        self
    }
    pub fn message(self, field: usize, v: Self) -> Self {
        self.data(field, &v.0)
    }
    pub fn ints(self, field: usize, shape: &[usize]) -> Self {
        let mut buf = vec![];
        for &n in shape {
            varint(&mut buf, n);
        }
        self.data(field, &buf)
    }
    pub fn floats(self, field: usize, values: &[f32]) -> Self {
        let mut buf = Vec::with_capacity(values.len() * 4);
        for &x in values {
            buf.extend(x.to_le_bytes());
        }
        self.message(field, Self::default().data(1, &buf))
    }
}
pub fn model(name: &str, shape: &[usize], network: Message) -> Vec<u8> {
    model_output(name, shape, "result", network)
}
pub fn model_output(name: &str, shape: &[usize], output: &str, network: Message) -> Vec<u8> {
    tagged(name, shape, output, network, &[])
}
pub fn tagged(
    name: &str,
    shape: &[usize],
    output: &str,
    network: Message,
    labels: &[(&str, &str)],
) -> Vec<u8> {
    let feature = |name: &str, dims: &[usize]| {
        let mut array = Message::default();
        if !dims.is_empty() {
            array = array.ints(1, dims);
        }
        Message::default()
            .data(1, name.as_bytes())
            .message(3, Message::default().message(5, array.int(2, 65568)))
    };
    let mut description = Message::default()
        .message(1, feature(name, shape))
        .message(10, feature(output, &[]));
    if !labels.is_empty() {
        let mut metadata = Message::default();
        for (key, value) in labels {
            let pair = Message::default()
                .data(1, key.as_bytes())
                .data(2, value.as_bytes());
            metadata = metadata.message(100, pair);
        }
        description = description.message(100, metadata);
    }
    Message::default()
        .int(1, 4)
        .message(2, description)
        .message(500, network.int(5, 1).int(6, 1))
        .0
}
