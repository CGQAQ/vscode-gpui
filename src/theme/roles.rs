//! What the queries in `document/queries` call the parts of a text. The
//! component has a fixed set of color names, so each part borrows one.

/// The own name, the name of the component, and another part that stands in
/// for it in themes that don't know it.
pub(crate) const ROLES: [(&str, &str, &str); 41] = [
    ("attribute", "attribute", "property"),
    ("block", "embedded", "none"),
    ("boolean", "boolean", "keyword"),
    ("comment", "comment", ""),
    ("constant", "constant", "variable"),
    ("css.property", "constructor", "property"),
    ("css.selector", "tag.doctype", "attribute"),
    ("css.value", "text.code.span", "constant"),
    ("emphasis", "emphasis", "none"),
    ("emphasis.strong", "emphasis.strong", "none"),
    ("function", "function", ""),
    ("function.builtin", "preproc", "function"),
    ("json.property", "string.special", "property"),
    ("keyword", "keyword", ""),
    ("keyword.control", "primary", "keyword"),
    ("keyword.operator", "hint", "keyword"),
    ("link", "link_uri", "none"),
    ("quote.mark", "comment.doc", "quote"),
    ("list", "punctuation.list_marker", "none"),
    ("number", "number", ""),
    ("operator", "operator", "none"),
    ("property", "property", "variable"),
    ("property.key", "link_text", "property"),
    ("quote", "enum", "none"),
    ("raw", "text.literal", "string"),
    ("storage", "label", "keyword"),
    ("storage.modifier", "predictive", "keyword"),
    ("string", "string", ""),
    ("string.attribute", "string.special.symbol", "string"),
    ("string.escape", "string.escape", "string"),
    ("string.regex", "string.regex", "string"),
    ("tag", "tag", "keyword"),
    ("tag.punctuation", "punctuation.bracket", "none"),
    ("template", "punctuation.special", "keyword"),
    ("text.embedded", "punctuation.delimiter", "none"),
    ("title", "title", "keyword"),
    ("type", "type", ""),
    ("type.builtin", "punctuation", "type"),
    ("variable", "variable", ""),
    ("variable.language", "variable.special", "keyword"),
    ("variable.parameter", "variant", "variable"),
];

/// The name that the component knows.
pub(crate) fn slot(name: &str) -> Option<&'static str> {
    let found = ROLES.iter().find(|role| role.0 == name)?;
    Some(found.1)
}

/// The own name of a color of the component.
pub(crate) fn name(slot: &str) -> Option<&'static str> {
    let found = ROLES.iter().find(|role| role.1 == slot)?;
    Some(found.0)
}
