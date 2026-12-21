//! Procedural macros for the RUS runtime.
//!
//! This crate provides derive macros for common traits:
//! - `Message` - Derive the Message trait for custom message types

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput};

/// Derive the `Message` trait for a struct.
///
/// # Attributes
///
/// - `#[message(type_id = "...")]` - Set the message type ID (optional, defaults to struct name)
/// - `#[message(ros_type = "...")]` - Set the ROS message type for bridging (optional)
///
/// # Example
///
/// ```ignore
/// use rus_derive::Message;
/// use serde::{Serialize, Deserialize};
///
/// #[derive(Clone, Serialize, Deserialize, Message)]
/// #[message(type_id = "my_robot/Velocity", ros_type = "geometry_msgs/msg/Twist")]
/// struct Velocity {
///     linear: f64,
///     angular: f64,
/// }
/// ```
#[proc_macro_derive(Message, attributes(message))]
pub fn derive_message(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;

    let mut type_id: Option<String> = None;
    let mut ros_type: Option<String> = None;

    // Parse attributes using syn 2.x API
    for attr in &input.attrs {
        if attr.path().is_ident("message") {
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("type_id") {
                    let value: syn::LitStr = meta.value()?.parse()?;
                    type_id = Some(value.value());
                } else if meta.path.is_ident("ros_type") {
                    let value: syn::LitStr = meta.value()?.parse()?;
                    ros_type = Some(value.value());
                }
                Ok(())
            });
        }
    }

    // Default type_id to struct name if not specified
    let type_id = type_id.unwrap_or_else(|| name.to_string());

    // Generate ROS_TYPE implementation
    let ros_type_impl = match ros_type {
        Some(rt) => quote! { Some(#rt) },
        None => quote! { None },
    };

    let expanded = quote! {
        impl rus_core::message::Message for #name {
            const TYPE_ID: &'static str = #type_id;
            const ROS_TYPE: Option<&'static str> = #ros_type_impl;
        }
    };

    TokenStream::from(expanded)
}
