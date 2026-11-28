//! Proc-macros for NDG configuration system.
//!
//! Provides derive macros for automatic configuration handling.
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::{
  Attribute,
  Data,
  DeriveInput,
  Ident,
  LitStr,
  Type,
  parse_macro_input,
};

mod template;

/// Derive annotated TOML output from configuration fields and their defaults.
///
/// Uses field doc comments and Serde names, skips runtime-only fields, and
/// writes values before nested tables. `#[template(nested)]` marks child tables
/// or arrays of tables; `#[template(example = expression)]` supplies an example
/// for absent optional values or empty arrays of tables.
#[proc_macro_derive(ConfigTemplate, attributes(template))]
pub fn derive_config_template(input: TokenStream) -> TokenStream {
  let input = parse_macro_input!(input as DeriveInput);
  template::expand(&input)
    .unwrap_or_else(syn::Error::into_compile_error)
    .into()
}

/// Attribute configuration for a field.
#[derive(Default)]
struct FieldConfig {
  /// The config key name (defaults to field name).
  key: Option<String>,

  /// Whether this field is nested.
  nested: bool,

  /// Allow empty values (set to None).
  allow_empty: bool,
}

impl FieldConfig {
  fn from_attrs(attrs: &[Attribute]) -> (Self, bool) {
    let mut config = Self::default();
    let mut has_config_attr = false;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("config")) {
      has_config_attr = true;
      let _ = attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("key") {
          config.key = Some(meta.value()?.parse::<LitStr>()?.value());
        } else if meta.path.is_ident("allow_empty") {
          config.allow_empty = true;
        } else if meta.path.is_ident("nested") {
          config.nested = true;
        }
        Ok(())
      });
    }
    (config, has_config_attr)
  }
}

/// Get the last path segment of a type, if it is a simple path type.
fn last_type_segment(ty: &syn::Type) -> Option<&syn::Ident> {
  if let syn::Type::Path(tp) = ty {
    tp.path.segments.last().map(|s| &s.ident)
  } else {
    None
  }
}

/// Returns true if the type's last path segment matches `name`. Works for
/// `Option<T>`, `Vec<T>`, `HashMap<K, V>`, etc.
fn type_is(ty: &syn::Type, name: &str) -> bool {
  last_type_segment(ty).is_some_and(|ident| ident == name)
}

/// Get the first generic type argument of a type (e.g., T from `Option<T>`).
fn first_type_arg(ty: &syn::Type) -> Option<&syn::Type> {
  if let syn::Type::Path(tp) = ty
    && let Some(last) = tp.path.segments.last()
    && let syn::PathArguments::AngleBracketed(args) = &last.arguments
  {
    for arg in &args.args {
      if let syn::GenericArgument::Type(inner) = arg {
        return Some(inner);
      }
    }
  }
  None
}

/// Derive macro for configuration structs.
#[proc_macro_derive(Configurable, attributes(config))]
pub fn derive_configurable(input: TokenStream) -> TokenStream {
  let input = parse_macro_input!(input as DeriveInput);
  let name = &input.ident;
  let (impl_generics, ty_generics, where_clause) =
    input.generics.split_for_impl();

  let Data::Struct(data) = &input.data else {
    return syn::Error::new_spanned(
      input,
      "Configurable can only be derived for structs",
    )
    .into_compile_error()
    .into();
  };
  let mut override_handlers = Vec::new();
  let mut merge_handlers = Vec::new();
  let mut valid_keys = Vec::new();
  for field in &data.fields {
    let Some(field_name) = &field.ident else {
      return syn::Error::new_spanned(
        field,
        "Configurable requires named struct fields",
      )
      .into_compile_error()
      .into();
    };
    let (config, has_config_attr) = FieldConfig::from_attrs(&field.attrs);
    merge_handlers.push(generate_merge_handler(field_name, &field.ty, &config));
    if !has_config_attr {
      continue;
    }

    let mut key = config.key.unwrap_or_else(|| field_name.to_string());
    if config.nested {
      key.push('.');
      override_handlers.push(quote! {
        if let Some(subkey) = key.strip_prefix(#key) {
          return self.#field_name.get_or_insert_with(Default::default)
            .apply_override(subkey, value);
        }
      });
    } else if !type_is(&field.ty, "Vec") && !type_is(&field.ty, "HashMap") {
      let assignment =
        generate_value_assignment(field_name, &field.ty, config.allow_empty);
      override_handlers.push(quote! {
        if key == #key {
          #assignment
          return Ok(());
        }
      });
    }
    valid_keys.push(key);
  }

  // Generate unique function names to avoid conflicts when multiple structs use
  // the macro
  let find_similar_fn = syn::Ident::new(
    &format!("_ndg_find_similar_keys_{}", name.to_string().to_lowercase()),
    name.span(),
  );
  let calc_similarity_fn = syn::Ident::new(
    &format!("_ndg_calc_similarity_{}", name.to_string().to_lowercase()),
    name.span(),
  );

  let expanded = quote! {
    const _: () = {
      impl #impl_generics #name #ty_generics #where_clause {
        /// Apply a configuration override by key.
        pub fn apply_override(
          &mut self,
          key: &str,
          value: &str,
        ) -> std::result::Result<(), crate::error::ConfigError> {
          use crate::error::ConfigError;

          #(#override_handlers)*

          // Generate "did you mean" suggestions
          let valid_keys: &[&str] = &[#(#valid_keys),*];
          let suggestions = #find_similar_fn(key, valid_keys, 3, 0.5);

          let error_msg = if suggestions.is_empty() {
            format!("Unknown configuration key: '{key}'. See documentation for supported keys.")
          } else {
            let suggestions_str = suggestions.join("', '");
            format!("Unknown configuration key: '{key}'. Did you mean: '{suggestions_str}'?")
          };

          Err(ConfigError::Config(error_msg))
        }

        /// Merge another config into this one.
        pub fn merge_fields(&mut self, other: Self) {
          #(#merge_handlers)*
        }
      }

      fn #find_similar_fn<'a>(
        unknown: &str,
        candidates: &[&'a str],
        max_suggestions: usize,
        threshold: f64,
      ) -> Vec<&'a str> {
        let unknown: Vec<char> = unknown.chars().collect();
        let mut scored: Vec<_> = candidates
          .iter()
          .filter_map(|&candidate| {
            let score = #calc_similarity_fn(&unknown, candidate);
            (score >= threshold).then_some((candidate, score))
          })
          .collect();

        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.into_iter().take(max_suggestions).map(|(key, _)| key).collect()
      }

      fn #calc_similarity_fn(a_chars: &[char], b: &str) -> f64 {
        let b_chars: Vec<char> = b.chars().collect();
        let a_len = a_chars.len();
        let b_len = b_chars.len();

        if a_len == 0 && b_len == 0 {
          return 1.0;
        }
        if a_len == 0 || b_len == 0 {
          return 0.0;
        }

        let mut prev_row: Vec<usize> = (0..=b_len).collect();
        let mut curr_row = vec![0; b_len + 1];

        for (i, a) in a_chars.iter().enumerate() {
          curr_row[0] = i + 1;
          for (j, b) in b_chars.iter().enumerate() {
            let j = j + 1;
            let cost = usize::from(a != b);
            curr_row[j] = (prev_row[j] + 1)
              .min(curr_row[j - 1] + 1)
              .min(prev_row[j - 1] + cost);
          }
          std::mem::swap(&mut prev_row, &mut curr_row);
        }

        let distance = prev_row[b_len] as f64;
        let max_len = a_len.max(b_len) as f64;
        1.0 - (distance / max_len)
      }
    };
  };

  TokenStream::from(expanded)
}

fn generate_value_assignment(
  field: &Ident,
  ty: &Type,
  allow_empty: bool,
) -> Tokens {
  let optional = type_is(ty, "Option");
  let value_type = if optional {
    first_type_arg(ty)
  } else {
    Some(ty)
  };
  let type_name = value_type.and_then(last_type_segment).map(Ident::to_string);
  let diagnostics = match type_name.as_deref() {
    Some("usize") => ". Expected a positive integer",
    Some("u8") => ". Expected a number between 0-255",
    Some("f32") => ". Expected a number",
    _ => "",
  };
  let parse = match (optional, type_name.as_deref()) {
    (false, Some("PathBuf")) => quote!(std::path::PathBuf::from(value)),
    (false, Some("String")) => quote!(value.to_string()),
    (false, Some("bool")) => {
      quote! {
        match value.to_lowercase().as_str() {
          "true" | "yes" | "1" => true,
          "false" | "no" | "0" => false,
          _ => {
            return Err(ConfigError::Config(format!(
              "Invalid boolean value for '{}': '{}'. Expected true/false, yes/no, or 1/0",
              stringify!(#field), value
            )));
          }
        }
      }
    },
    (_, Some("SidebarOrdering")) | (false, Some("DuplicateAnchorPolicy")) => {
      quote! {
        value.parse().map_err(|e: String| ConfigError::Config(format!(
          "Invalid value for '{}': '{}' - {}", stringify!(#field), value, e
        )))?
      }
    },
    _ => {
      quote! {
        value.parse().map_err(|_| ConfigError::Config(format!(
          "Invalid value for '{}': '{}'{}", stringify!(#field), value, #diagnostics
        )))?
      }
    },
  };
  let value = if !optional {
    parse
  } else if allow_empty
    || !diagnostics.is_empty()
    || type_name.as_deref() == Some("SidebarOrdering")
  {
    quote!(if value.is_empty() { None } else { Some(#parse) })
  } else {
    quote!(Some(#parse))
  };
  quote!(self.#field = #value;)
}

fn generate_merge_handler(
  field: &Ident,
  ty: &Type,
  config: &FieldConfig,
) -> Tokens {
  let optional = type_is(ty, "Option");
  if !config.nested
    && optional
    && first_type_arg(ty).is_some_and(|inner| type_is(inner, "HashMap"))
  {
    quote! {
      match (self.#field.as_mut(), other.#field) {
        (Some(current), Some(incoming)) => current.extend(incoming),
        (None, Some(incoming)) => self.#field = Some(incoming),
        _ => {}
      }
    }
  } else if config.nested || optional {
    quote! {
      if other.#field.is_some() {
        self.#field = other.#field;
      }
    }
  } else if type_is(ty, "Vec") || type_is(ty, "HashMap") {
    quote!(self.#field.extend(other.#field);)
  } else {
    quote!(self.#field = other.#field;)
  }
}
