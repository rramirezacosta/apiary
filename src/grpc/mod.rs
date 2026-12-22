//! gRPC client support: targets, transport, dynamic protobuf codecs, server reflection and
//! invocation of unary/streaming methods using descriptor-backed messages.

mod codec;
mod invoke;
mod reflection;
mod target;

pub use invoke::{
    GrpcOutcome, call_client_streaming, call_server_streaming, call_streaming, call_unary,
};
pub use reflection::reflected_model;
pub use target::{GrpcTarget, connect, parse_target};
