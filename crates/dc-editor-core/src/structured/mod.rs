//! Structured editor modes (JSON/JSONC, XML, HTML, Markdown GFM) for `dc-editor-core`.

pub mod html;
pub mod json;
pub mod markdown;
pub mod xml;

pub use html::{
    HtmlPreviewOptions, HtmlTagDepthSpan, analyze_html_tag_tree, build_safe_html_preview,
    expand_emmet, is_void_html_tag,
};
pub use json::{
    JsonFormatMode, JsonPathMatch, JsonSchemaHint, JsonTableData, JsonTreeNode,
    JsonValidationError, JsonValidationResult, JsonValueKind, extract_json_table,
    flatten_json_tree, format_json, json_schema_hints, query_json_path, strip_jsonc_comments,
    validate_json,
};
pub use markdown::{
    MarkdownHeading, MarkdownRenderResult, extract_markdown_toc, render_markdown_to_html,
};
pub use xml::{
    XPathMatch, XmlAttribute, XmlError, XmlNode, XmlValidationResult, decode_xml_entities,
    encode_xml_entities, format_xml, parse_xml_tree, query_xpath, validate_xml,
};
