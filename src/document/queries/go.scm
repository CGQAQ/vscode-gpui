; Go
(comment) @comment
[(interpreted_string_literal) (raw_string_literal) (rune_literal)] @string
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
[(int_literal) (float_literal) (imaginary_literal)] @number
[(true) (false) (nil) (iota)] @boolean

; Functions
(call_expression function: (identifier) @function.builtin (#any-of? @function.builtin
  "append" "cap" "clear" "close" "complex" "copy" "delete" "imag" "len" "make" "max" "min" "new" "panic" "print" "println"
  "real" "recover"))
(call_expression function: (identifier) @function)
(call_expression function: (selector_expression field: (field_identifier) @function))
(function_declaration name: (identifier) @function)
(method_declaration name: (field_identifier) @function)
(method_elem name: (field_identifier) @function)

; Types
((type_identifier) @storage (#any-of? @storage
  "any" "bool" "byte" "comparable" "complex128" "complex64" "error" "float32" "float64" "int" "int16" "int32" "int64" "int8"
  "rune" "string" "uint" "uint16" "uint32" "uint64" "uint8" "uintptr"))
(type_identifier) @type
(package_clause (package_identifier) @type)
(package_identifier) @variable

; Names
(parameter_declaration name: (identifier) @variable.parameter)
(variadic_parameter_declaration name: (identifier) @variable.parameter)
(const_spec name: (identifier) @constant)
(field_identifier) @property
[(identifier) (blank_identifier) (label_name)] @variable

; Words
["break" "case" "continue" "default" "defer" "else" "fallthrough" "for" "go" "goto" "if" "import" "range" "return" "select"
 "switch"] @keyword.control
["chan" "const" "func" "interface" "map" "package" "struct" "type" "var"] @keyword
["!" "!=" "%" "%=" "&" "&&" "&=" "&^" "&^=" "*" "*=" "+" "++" "+=" "-" "--" "-=" "..." "/" "/=" ":=" "<" "<-" "<<" "<<="
 "<=" "=" "==" ">" ">=" ">>" ">>=" "^" "^=" "|" "|=" "||" "~"] @operator
