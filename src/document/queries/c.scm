; C, and what C++ has in common with it.
(comment) @comment
(string_literal) @string
(concatenated_string (string_literal) @string)
(system_lib_string) @string
(char_literal) @string
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
(number_literal) @number
[(true) (false) (null)] @boolean

; Lines of the preprocessor
["#include" "#define" "#if" "#ifdef" "#ifndef" "#elif" "#elifdef" "#elifndef" "#else" "#endif"] @keyword.control
(preproc_directive) @keyword.control
(preproc_def name: (identifier) @storage.modifier)
(preproc_function_def name: (identifier) @storage.modifier)
(preproc_ifdef name: (identifier) @storage.modifier)
(preproc_elifdef name: (identifier) @storage.modifier)
(preproc_defined (identifier) @storage.modifier)
(preproc_if condition: (identifier) @storage.modifier)
(preproc_params (identifier) @variable.parameter)
((preproc_call directive: (preproc_directive) @keyword.control argument: (preproc_arg) @storage.modifier) (#eq? @keyword.control "#undef"))
"defined" @keyword.control

; Functions
(call_expression function: (identifier) @function)
(call_expression function: (field_expression field: (field_identifier) @function))
(function_declarator declarator: (identifier) @function)
(function_declarator declarator: (field_identifier) @function)

; Names
(parameter_declaration declarator: (identifier) @variable.parameter)
(parameter_declaration declarator: (pointer_declarator (identifier) @variable.parameter))
(parameter_declaration declarator: (pointer_declarator (pointer_declarator (identifier) @variable.parameter)))
(parameter_declaration declarator: (array_declarator (identifier) @variable.parameter))
((identifier) @constant (#match? @constant "^_*[A-Z][A-Z0-9_]+$"))
(enumerator name: (identifier) @constant)
(field_identifier) @property
(statement_identifier) @variable
(identifier) @variable

; Types
(primitive_type) @storage
(sized_type_specifier ["long" "short" "signed" "unsigned"] @storage)
((type_identifier) @storage (#match? @storage "^(u?int(8|16|32|64|ptr|max)|s?size|ptrdiff|wchar|char(8|16|32)|time|pthread(_[a-z]+)?|pid|off|uid|gid)_t$"))
(type_identifier) @type

; Words
["asm" "enum" "extern" "struct" "typedef" "union" "__asm" "__asm__" "__attribute__" "__attribute" "__declspec"] @storage
["_Atomic" "_Noreturn" "const" "constexpr" "inline" "register" "restrict" "static" "thread_local" "volatile"
 "__forceinline" "__inline" "__inline__" "__thread"] @storage.modifier
["_Alignof" "alignof" "offsetof" "sizeof"] @keyword.operator
["break" "case" "continue" "default" "do" "else" "for" "goto" "if" "return" "switch" "while"] @keyword.control
["!" "!=" "%" "%=" "&" "&&" "&=" "*" "*=" "+" "++" "+=" "-" "--" "-=" "/" "/=" "<" "<<" "<<=" "<=" "=" "==" ">" ">="
 ">>" ">>=" "^" "^=" "|" "|=" "||" "~"] @operator
(conditional_expression ["?" ":"] @operator)
