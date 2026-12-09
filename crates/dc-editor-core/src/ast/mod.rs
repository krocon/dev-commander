//! Pure-Rust incremental structural AST engine for Dev Commander Super-Editor.
//! Supports all Stage-1 languages with zero C FFI dependencies.

mod helpers;
mod operations;
mod parsers_code;
mod parsers_markup;
#[cfg(test)]
mod tests;
mod types;

pub use operations::*;
pub use types::*;

use helpers::*;
use parsers_code::*;
use parsers_markup::*;

use crate::highlight::LanguageId;
use crate::treesitter::{
    build_ast_children_from_ts, incremental_reparse_text, parse_with_tree_sitter,
    ts_selection_ancestors,
};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
