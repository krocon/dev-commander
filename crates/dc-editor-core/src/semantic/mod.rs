//! LSP Semantic Tokens layer merging, frecency completion ranking, syntax conversion
//! refactorings, and cross-file Move Symbol planning (Prompt 037).

use crate::highlight::{HighlightSpan, TokenKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

mod completion;
mod convert;
mod move_symbol;
#[cfg(test)]
mod tests;
mod tokens;

pub use completion::{
    CompletionCandidate, CompletionCaseSensitivity, CompletionFrecencyScorer, FrecencyEntry,
    ScoredCompletion,
};
pub use convert::{SyntaxConversionResult, SyntaxConvertKind, convert_syntax};
pub use move_symbol::{MoveSymbolFileUpdate, MoveSymbolPlan, plan_move_symbol};
pub use tokens::{
    MergedHighlightSpan, SemanticTokenLegend, SemanticTokenModifier, SemanticTokenSpan,
    SemanticTokenType, SemanticTokensEdit, apply_semantic_tokens_delta,
    decode_semantic_tokens_data, merge_semantic_over_syntax,
};
