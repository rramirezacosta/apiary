//! gRPC client support: targets, transport, dynamic protobuf codecs, server reflection and
//! invocation of unary/streaming methods using descriptor-backed messages.

mod codec;
mod invoke;
mod reflection;
mod target;

pub use codec::{DynamicCodec, DynamicDecoder, DynamicEncoder};
pub use invoke::{GrpcCall, GrpcOutcome, call_unary, metadata_map, metadata_pairs};
pub use reflection::{ReflectedMethod, list_services, resolve_method};
pub use target::{GrpcScheme, GrpcTarget, connect, parse_target};
