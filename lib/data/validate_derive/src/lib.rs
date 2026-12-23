/*
 * Copyright (c) 2024 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use proc_macro::TokenStream;
use quote::{ToTokens, quote};
use syn::{DeriveInput, Expr, Meta, parse_macro_input};

struct Rule {
    r#type: RuleType,
    is_option: bool,
}

enum RuleType {
    Ascii,
    #[cfg(feature = "email")]
    Email,
    #[cfg(feature = "url")]
    Url,
    LengthMin(Expr),
    LengthMax(Expr),
    RangeMin(Expr),
    RangeMax(Expr),
    Custom(Expr),
}

/// [Validate] derive
#[proc_macro_derive(Validate, attributes(validate))]
pub fn validate_derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let generics = &input.generics;
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();

    // Parse context type
    let mut context = None;
    for attr in &input.attrs {
        if attr.path().is_ident("validate") {
            let list = attr
                .parse_args_with(
                    syn::punctuated::Punctuated::<_, syn::token::Comma>::parse_terminated,
                )
                .expect("Invalid attribute");
            for item in list {
                if let Meta::List(meta_list) = item
                    && meta_list.path.is_ident("context")
                {
                    let list = meta_list
                        .parse_args_with(
                            syn::punctuated::Punctuated::<_, syn::token::Comma>::parse_terminated,
                        )
                        .expect("Invalid attribute");
                    if let Meta::Path(path) = &list[0] {
                        context = Some(path.get_ident().expect("Invalid attribute").clone());
                    }
                }
            }
        }
    }

    // Parse fields with #[validate] attribute
    let fields = if let syn::Data::Struct(data) = &input.data {
        if !matches!(data.fields, syn::Fields::Named(_)) {
            return syn::Error::new_spanned(
                name,
                "Validate only supports structs with named fields",
            )
            .into_compile_error()
            .into();
        }
        let mut fields = Vec::new();
        for field in &data.fields {
            let is_option = field.ty.to_token_stream().to_string().starts_with("Option");
            let mut rules = Vec::new();
            for attr in &field.attrs {
                if attr.path().is_ident("validate") {
                    let list = attr
                        .parse_args_with(
                            syn::punctuated::Punctuated::<_, syn::token::Comma>::parse_terminated,
                        )
                        .expect("Invalid attribute");
                    for item in list {
                        match item {
                            Meta::Path(path) => {
                                if path.is_ident("ascii") {
                                    rules.push(Rule {
                                        r#type: RuleType::Ascii,
                                        is_option,
                                    });
                                }
                                #[cfg(feature = "email")]
                                if path.is_ident("email") {
                                    rules.push(Rule {
                                        r#type: RuleType::Email,
                                        is_option,
                                    });
                                }
                                #[cfg(feature = "url")]
                                if path.is_ident("url") {
                                    rules.push(Rule {
                                        r#type: RuleType::Url,
                                        is_option,
                                    });
                                }
                            }
                            Meta::List(meta_list) => {
                                let list = meta_list
                                    .parse_args_with(
                                        syn::punctuated::Punctuated::<_, syn::token::Comma>::parse_terminated,
                                    )
                                    .expect("Invalid attribute");
                                if meta_list.path.is_ident("length") {
                                    for item in &list {
                                        if let Meta::NameValue(name_value) = item {
                                            if name_value.path.is_ident("min") {
                                                rules.push(Rule {
                                                    r#type: RuleType::LengthMin(
                                                        name_value.value.clone(),
                                                    ),
                                                    is_option,
                                                });
                                            }
                                            if name_value.path.is_ident("max") {
                                                rules.push(Rule {
                                                    r#type: RuleType::LengthMax(
                                                        name_value.value.clone(),
                                                    ),
                                                    is_option,
                                                });
                                            }
                                        }
                                    }
                                }
                                if meta_list.path.is_ident("range") {
                                    for item in &list {
                                        if let Meta::NameValue(name_value) = item {
                                            if name_value.path.is_ident("min") {
                                                rules.push(Rule {
                                                    r#type: RuleType::RangeMin(
                                                        name_value.value.clone(),
                                                    ),
                                                    is_option,
                                                });
                                            }
                                            if name_value.path.is_ident("max") {
                                                rules.push(Rule {
                                                    r#type: RuleType::RangeMax(
                                                        name_value.value.clone(),
                                                    ),
                                                    is_option,
                                                });
                                            }
                                        }
                                    }
                                }
                                if meta_list.path.is_ident("custom") {
                                    for item in &list {
                                        if let Meta::Path(path) = item {
                                            rules.push(Rule {
                                                r#type: RuleType::Custom(
                                                    syn::parse2(path.to_token_stream())
                                                        .expect("Invalid attribute"),
                                                ),
                                                is_option,
                                            });
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            fields.push((field.clone(), rules));
        }
        fields
    } else {
        panic!("Validate can only be used on structs");
    };

    // Generate code
    let context_type = match &context {
        Some(context) => quote! { #context },
        None => quote! { () },
    };

    let validate_fields = fields.iter().map(|(field, rules)| {
        let field_name = field.ident.as_ref().expect("Invalid field");
        let validate_rules = rules.iter().map(|rule| {
            let test_condition = |condition, error| {
                let field_name_string = field_name.to_string().replace("r#", "");
                if rule.is_option {
                    quote! {
                        if let Some(value) = &self.#field_name {
                            if #condition {
                                report.insert_error(#field_name_string, #error);
                            }
                        }
                    }
                } else {
                    quote! {
                        let value = &self.#field_name;
                        if #condition {
                            report.insert_error(#field_name_string, #error);
                        }
                    }
                }
            };

            match &rule.r#type {
                RuleType::Ascii => test_condition(quote! { !value.is_ascii() }, quote! { "ascii" }),
                #[cfg(feature = "email")]
                RuleType::Email => test_condition(
                    quote! { !validate::is_valid_email(value) },
                    quote! { "email" },
                ),
                #[cfg(feature = "url")]
                RuleType::Url => {
                    test_condition(quote! { !validate::is_valid_url(value) }, quote! { "url" })
                }
                RuleType::LengthMin(min) => test_condition(
                    quote! { value.len() < #min as usize },
                    quote! {
                        if value.is_empty() {
                            "required".to_string()
                        } else {
                            format!("length_min:{}", #min)
                        }
                    },
                ),
                RuleType::LengthMax(max) => test_condition(
                    quote! { value.len() > #max as usize },
                    quote! { format!("length_max:{}", #max) },
                ),
                RuleType::RangeMin(min) => test_condition(
                    quote! { *value < #min },
                    quote! { format!("range_min:{}", #min) },
                ),
                RuleType::RangeMax(max) => test_condition(
                    quote! { *value > #max },
                    quote! { format!("range_max:{}", #max) },
                ),
                RuleType::Custom(custom) => {
                    if context.is_some() {
                        if rule.is_option {
                            quote! {
                                if let Some(value) = &self.#field_name {
                                    if let Err(err) = #custom(value, context) {
                                        report.insert_error(stringify!(#field_name), err.code());
                                    }
                                }
                            }
                        } else {
                            quote! {
                                let value = &self.#field_name;
                                if let Err(err) = #custom(value, context) {
                                    report.insert_error(stringify!(#field_name), err.code());
                                }
                            }
                        }
                    } else if rule.is_option {
                        quote! {
                            if let Some(value) = &self.#field_name {
                                if let Err(err) = #custom(value) {
                                    report.insert_error(stringify!(#field_name), err.code());
                                }
                            }
                        }
                    } else {
                        quote! {
                            let value = &self.#field_name;
                            if let Err(err) = #custom(value) {
                                report.insert_error(stringify!(#field_name), err.code());
                            }
                        }
                    }
                }
            }
        });
        quote! {
            #(#validate_rules)*
        }
    });

    TokenStream::from(quote! {
        impl #impl_generics validate::Validate for #name #type_generics #where_clause {
            type Context = #context_type;
            fn validate_with(&self, context: &Self::Context) -> std::result::Result<(), validate::Report> {
                let mut report = validate::Report::new();
                #(#validate_fields;)*
                if report.is_empty() {
                    Ok(())
                } else {
                    Err(report)
                }
            }
        }
    })
}
