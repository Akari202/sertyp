use quote::{format_ident, quote};

/// Exposes a function as typst-wasm function with automatic serialization and deserialization.
/// The function must take at least one argument and return a value.
/// The argument must implement [TryFrom]<[sertyp::Item]> and the return type must implement [Into]<[sertyp::Item]>.
///
/// Types you may find useful:
/// - [sertyp::Or]
/// - [sertyp::TypedArray]
/// - [sertyp::Pair]
/// - [sertyp::Result]
/// - [sertyp::auto_impl]
/// - [sertyp::auto_impl_str]
/// - [sertyp::auto_impl_func]
///
/// # Example
/// ```rust
/// use sertyp::typst_func;
///
/// //#[typst_func]
/// pub fn fibonacci<'a>(n: sertyp::Integer) -> Result<sertyp::Integer, sertyp::String<'a>> {
///     let n: i32 = n.try_into().map_err(|_| "Invalid integer range")?;
///
///     let (mut v0, mut v1) = (0, 1);
///     for _ in 0..n {
///         (v0, v1) = (v1, v0 + v1);
///     }
///
///     Ok(v1.into())
/// }
/// ```
#[proc_macro_attribute]
pub fn typst_func(
    _attr: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    let mut item: syn::ItemFn = syn::parse(item).unwrap();
    item.attrs.retain(|attr| !attr.path().is_ident("wasm_func"));
    let mut wrapper_sig = item.sig.clone();

    let inputs = &item.sig.inputs;
    if inputs.is_empty() {
        return syn::Error::new_spanned(
            item.sig.inputs,
            "Function must have at least one argument",
        )
        .to_compile_error()
        .into();
    }
    let arg_names = (0..inputs.len()).map(|i| format_ident!("arg_{}", i));

    for (i, j) in arg_names.clone().zip(wrapper_sig.inputs.iter_mut()) {
        match j {
            syn::FnArg::Typed(pat_type) => {
                *pat_type = syn::parse_quote! { #i: &[u8] };
            }
            syn::FnArg::Receiver(_) => {
                return syn::Error::new_spanned(j, "Function cannot take self argument")
                    .to_compile_error()
                    .into();
            }
        }
    }

    match &mut wrapper_sig.output {
        syn::ReturnType::Type(_, ty) => {
            *ty = syn::parse_quote! { Vec<u8> };
        }
        syn::ReturnType::Default => {
            return syn::Error::new_spanned(&item.sig.output, "Function must have a return type")
                .to_compile_error()
                .into();
        }
    };

    item.sig.ident = format_ident!("__impl_{}", wrapper_sig.ident);
    let ident = &item.sig.ident;
    let arg_idents: Vec<_> = arg_names.collect();

    let is_raw_vec = if let syn::ReturnType::Type(_, ty) = &item.sig.output {
        if let syn::Type::Path(p) = ty.as_ref() {
            p.path.segments.last().unwrap().ident == "Vec"
        } else {
            false
        }
    } else {
        false
    };

    let result_handler = if is_raw_vec {
        quote! { result }
    } else {
        quote! {
            match sertyp::serialize_cbor(&result.into()) {
                Ok(data) => data,
                Err(e) => {
                    sertyp::error!("Serialization Error: {}", &e);
                }
            }
        }
    };

    quote! {
        #[wasm_func]
        #wrapper_sig {
            #(
                let #arg_idents = match sertyp::deserialize_cbor(#arg_idents) {
                    Ok(v) => match v.try_into() {
                        Ok(v) => v,
                        Err(e) => {
                            sertyp::error!("Type Conversion Error: {}", &e);
                        }
                    },
                    Err(e) => {
                        sertyp::error!("Deserialization Error: {}", &e);
                    }
                };
            )*

            #item
            let result = #ident(#(#arg_idents),*);
            #result_handler
        }
    }
    .into()
}
