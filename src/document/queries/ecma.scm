; JavaScript, and what TypeScript has in common with it.
(comment) @comment
(hash_bang_line) @comment

; Texts
((template_string) @string (#set! "highlight.allow-overlap"))
((template_substitution) @text.embedded (#set! "highlight.allow-overlap"))
(template_substitution ["${" "}"] @template)
((string) @string (#set! "highlight.allow-overlap"))
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
(regex_flags) @keyword
(regex "/" @string.regex)
(regex) @string.regex
(number) @number

; Names with a meaning
(this) @variable.language
(super) @variable.language
[(true) (false) (null) (undefined)] @boolean
((identifier) @boolean (#any-of? @boolean "NaN" "Infinity"))
((identifier) @variable.language (#eq? @variable.language "arguments"))
(import) @keyword.operator
(namespace_import "*" @boolean)
(namespace_export "*" @boolean)
(export_statement "*" @boolean)
(meta_property) @variable

; Functions
(function_declaration name: (identifier) @function)
(function_expression name: (identifier) @function)
(generator_function_declaration name: (identifier) @function)
(generator_function name: (identifier) @function)
((method_definition name: (property_identifier) @storage) (#eq? @storage "constructor"))
(method_definition name: [(property_identifier) (private_property_identifier)] @function)
((pair key: (property_identifier) @function value: [(function_expression) (generator_function) (arrow_function)]) (#set! "highlight.allow-overlap"))
((assignment_expression
  left: (member_expression property: [(property_identifier) (private_property_identifier)] @function)
  right: [(function_expression) (generator_function) (arrow_function)]) (#set! "highlight.allow-overlap"))
((assignment_expression left: (identifier) @function right: [(function_expression) (generator_function) (arrow_function)]) (#set! "highlight.allow-overlap"))
((variable_declarator name: (identifier) @function value: [(function_expression) (generator_function) (arrow_function)]) (#set! "highlight.allow-overlap"))
(call_expression function: (identifier) @function)
(call_expression function: (member_expression property: [(property_identifier) (private_property_identifier)] @function))
((call_expression function: (await_expression (identifier) @function)))
(new_expression constructor: (identifier) @function)
(new_expression constructor: (member_expression property: (property_identifier) @function))
(decorator (identifier) @function)
(decorator "@" @function)
(decorator (call_expression function: (identifier) @function))
(arrow_function parameter: (identifier) @variable.parameter)

; Types
(class_declaration name: (_) @type)
(class name: (_) @type)
((member_expression object: (identifier) @type) (#eq? @type "Promise"))

; Constants
([(identifier) (property_identifier) (shorthand_property_identifier) (shorthand_property_identifier_pattern)] @constant
  (#match? @constant "^[A-Z][A-Z0-9_$]*$"))
(lexical_declaration "const" (variable_declarator name: (identifier) @constant))
(lexical_declaration "const" (variable_declarator name: (array_pattern (identifier) @constant)))
(lexical_declaration "const" (variable_declarator name: (object_pattern (shorthand_property_identifier_pattern) @constant)))
(for_in_statement kind: "const" left: (identifier) @constant)

; Properties
((pair key: (property_identifier) @property.key value: (_)) (#set! "highlight.allow-overlap"))
(pair ":" @property.key)
(pair key: (number) @number)
(member_expression property: (property_identifier) @property)
[(property_identifier) (private_property_identifier) (shorthand_property_identifier) (shorthand_property_identifier_pattern)] @variable
(statement_identifier) @variable
(identifier) @variable

; Blocks
((statement_block) @block (#set! "highlight.allow-overlap"))

; Operators and words
["=>" "class" "const" "function" "get" "let" "set" "var"] @storage
["async" "extends" "static"] @storage.modifier
["delete" "in" "instanceof" "new" "of" "typeof" "void"] @keyword.operator
["debugger" "target" "with"] @keyword.control
["as" "await" "break" "case" "catch" "continue" "default" "do" "else" "export" "finally" "for" "from" "if" "import"
 "return" "switch" "throw" "try" "while" "yield"] @keyword.control
(ternary_expression ["?" ":"] @operator)
["-" "--" "-=" "+" "++" "+=" "*" "*=" "**" "**=" "/" "/=" "%" "%=" "<" "<=" "<<" "<<=" "=" "==" "===" "!" "!=" "!=="
 ">" ">=" ">>" ">>=" ">>>" ">>>=" "~" "^" "&" "|" "^=" "&=" "|=" "&&" "||" "??" "&&=" "||=" "??=" "..."] @operator
