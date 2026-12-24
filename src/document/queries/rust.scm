; Rust
[(line_comment) (block_comment)] @comment
(shebang) @comment
((string_literal) @string (#set! "highlight.allow-overlap"))
[(raw_string_literal) (char_literal)] @string
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
(boolean_literal) @boolean
[(integer_literal) (float_literal)] @number

; Functions
(macro_invocation macro: (identifier) @function)
(macro_invocation macro: (scoped_identifier name: (identifier) @function))
(macro_invocation "!" @function)
(macro_definition name: (identifier) @function)
(function_item name: (identifier) @function)
(function_signature_item name: (identifier) @function)
(call_expression function: (identifier) @type (#match? @type "^[A-Z]"))
(call_expression function: (scoped_identifier name: (identifier) @type) (#match? @type "^[A-Z]"))
(call_expression function: (identifier) @function)
(call_expression function: (field_expression field: (field_identifier) @function))
(call_expression function: (scoped_identifier name: (identifier) @function))
(generic_function function: (identifier) @function)
(generic_function function: (scoped_identifier name: (identifier) @function))
(generic_function function: (field_expression field: (field_identifier) @function))

; Names
[(self) (metavariable)] @variable.language
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))
((identifier) @type (#match? @type "^_?[A-Z]"))
(scoped_identifier path: (identifier) @type)
(scoped_identifier path: (scoped_identifier name: (identifier) @type))
(scoped_type_identifier path: (identifier) @type)
(scoped_type_identifier path: (scoped_identifier name: (identifier) @type))
(scoped_use_list path: (identifier) @type)
(scoped_use_list path: (scoped_identifier name: (identifier) @type))
(mod_item name: (identifier) @type)
(lifetime ["'" (identifier)] @type)
(label ["'" (identifier)] @type)
(type_identifier) @type
(primitive_type) @storage
(fragment_specifier) @type
(field_identifier) @property
(shorthand_field_identifier) @variable
(identifier) @variable

; Words
["const" "enum" "extern" "let" "macro_rules!" "mod" "struct" "trait" "type"] @storage
["pub" "static"] @storage.modifier
(mutable_specifier) @storage.modifier
["await" "break" "continue" "else" "for" "if" "loop" "match" "return" "try" "while" "yield"] @keyword.control
["as" "async" "default" "dyn" "fn" "gen" "impl" "in" "move" "raw" "ref" "union" "unsafe" "use" "where"] @keyword
[(crate) (super)] @keyword
["!=" "%" "%=" "&" "&&" "&=" "*" "*=" "+" "+=" "-" "-=" "->" "." ".." "..." "..=" "/" "/=" ":" "::" "<<" "<<=" "<=" "="
 "==" "=>" ">=" ">>" ">>=" "?" "@" "^" "^=" "|" "|=" "||" "!"] @operator
(binary_expression ["<" ">"] @operator)
