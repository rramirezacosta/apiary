//! A tonic codec for descriptor-backed [`DynamicMessage`]s.

use prost::Message as _;
use prost_reflect::{DynamicMessage, MessageDescriptor};
use tonic::{
    Status,
    codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder},
};

/// Encodes/decodes dynamic messages with the given descriptors' wire format.
///
/// A client call encodes the request (input type) and decodes the response (output type),
/// so the two descriptors are kept separate.
#[derive(Clone, Debug)]
pub struct DynamicCodec {
    encode: MessageDescriptor,
    decode: MessageDescriptor,
}

impl DynamicCodec {
    pub fn new(encode: MessageDescriptor, decode: MessageDescriptor) -> Self {
        Self { encode, decode }
    }
}

impl Codec for DynamicCodec {
    type Encode = DynamicMessage;
    type Decode = DynamicMessage;
    type Encoder = DynamicEncoder;
    type Decoder = DynamicDecoder;

    fn encoder(&mut self) -> Self::Encoder {
        DynamicEncoder {
            descriptor: self.encode.clone(),
        }
    }

    fn decoder(&mut self) -> Self::Decoder {
        DynamicDecoder {
            descriptor: self.decode.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DynamicEncoder {
    descriptor: MessageDescriptor,
}

impl Encoder for DynamicEncoder {
    type Item = DynamicMessage;
    type Error = Status;

    fn encode(&mut self, item: Self::Item, dst: &mut EncodeBuf<'_>) -> Result<(), Status> {
        use prost_reflect::ReflectMessage as _;
        if item.descriptor() != self.descriptor {
            return Err(Status::internal(format!(
                "Request message `{}` does not match the method input `{}`",
                item.descriptor().full_name(),
                self.descriptor.full_name()
            )));
        }
        item.encode(dst)
            .map_err(|error| Status::internal(format!("Could not encode request message: {error}")))
    }
}

#[derive(Clone, Debug)]
pub struct DynamicDecoder {
    descriptor: MessageDescriptor,
}

impl Decoder for DynamicDecoder {
    type Item = DynamicMessage;
    type Error = Status;

    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Self::Item>, Status> {
        DynamicMessage::decode(self.descriptor.clone(), src)
            .map(Some)
            .map_err(|error| Status::internal(format!("Could not decode response message: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use tonic::codec::Codec as _;

    use super::*;

    fn descriptor() -> MessageDescriptor {
        let source = "syntax = \"proto3\";\nmessage Ping { string text = 1; int32 count = 2; }";
        crate::proto::analyze(source, None, &[])
            .model
            .expect("model")
            .message("Ping")
            .expect("message")
    }

    #[test]
    fn dynamic_messages_round_trip_on_the_wire() {
        let descriptor = descriptor();
        let json = r#"{"text":"hello","count":3}"#;
        let message = crate::proto::message_from_json(descriptor.clone(), json).unwrap();

        let mut buffer = Vec::new();
        message.encode(&mut buffer).unwrap();
        let decoded = DynamicMessage::decode(descriptor, buffer.as_slice()).unwrap();
        assert_eq!(message, decoded);
    }

    #[test]
    fn codec_exposes_an_encoder_and_descriptor_bound_decoder() {
        let descriptor = descriptor();
        let mut codec = DynamicCodec::new(descriptor.clone(), descriptor);
        let _encoder = codec.encoder();
        let _decoder = codec.decoder();
    }
}
