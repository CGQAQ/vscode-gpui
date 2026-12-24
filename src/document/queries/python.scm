; Python
(comment) @comment
((string) @string (#set! "highlight.allow-overlap"))
(string (string_start) @storage (#match? @storage "^[a-zA-Z]+$"))
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
((escape_interpolation) @string.escape (#set! "highlight.allow-overlap"))
((interpolation) @text.embedded (#set! "highlight.allow-overlap"))
(interpolation ["{" "}"] @template)
[(integer) (float)] @number
[(true) (false) (none) (ellipsis)] @boolean

; Functions
(decorator "@" @function)
(decorator (identifier) @function)
(decorator (attribute (identifier) @function))
(decorator (call function: (identifier) @function))
(decorator (call function: (attribute (identifier) @function)))
(function_definition name: (identifier) @function.builtin (#match? @function.builtin "^__[a-z]+__$"))
(function_definition name: (identifier) @function)
(call function: (identifier) @type.builtin (#any-of? @type.builtin
  "bool" "bytearray" "bytes" "classmethod" "complex" "dict" "float" "frozenset" "int" "list" "memoryview" "object"
  "property" "set" "slice" "staticmethod" "str" "super" "tuple" "type"))
(call function: (identifier) @function.builtin (#any-of? @function.builtin
  "__import__" "abs" "aiter" "all" "any" "anext" "ascii" "bin" "breakpoint" "callable" "chr" "compile" "copyright" "credits"
  "delattr" "dir" "divmod" "enumerate" "eval" "exec" "exit" "filter" "format" "getattr" "globals" "hasattr" "hash" "help" "hex"
  "id" "input" "isinstance" "issubclass" "iter" "len" "license" "locals" "map" "max" "min" "next" "oct" "open" "ord" "pow"
  "print" "quit" "range" "reload" "repr" "reversed" "round" "setattr" "sorted" "sum" "vars" "zip"))
(call function: (identifier) @type (#match? @type "^[A-Z].*[a-z]"))
(call function: (attribute attribute: (identifier) @type) (#match? @type "^[A-Z].*[a-z]"))
(call function: (attribute attribute: (identifier) @function))
(call function: (identifier) @function)

; Types
(class_definition name: (identifier) @type)
(class_definition superclasses: (argument_list (identifier) @type))
(class_definition superclasses: (argument_list (attribute attribute: (identifier) @type)))
(type (identifier) @type.builtin (#any-of? @type.builtin
  "bool" "bytearray" "bytes" "complex" "dict" "float" "frozenset" "int" "list" "memoryview" "object" "set" "slice" "str" "tuple" "type"))
(type (identifier) @type)
(type (generic_type (identifier) @type.builtin (#any-of? @type.builtin "dict" "frozenset" "list" "set" "tuple" "type")))
(type (generic_type (identifier) @type))
((identifier) @type.builtin (#match? @type.builtin "^([A-Z][A-Za-z]*(Error|Warning|Exception)|StopIteration|StopAsyncIteration|KeyboardInterrupt|SystemExit|GeneratorExit)$"))

; Names
((identifier) @variable.language (#any-of? @variable.language "self" "cls"))
((identifier) @boolean (#any-of? @boolean "NotImplemented" "__debug__"))
(parameters (identifier) @variable.parameter)
(default_parameter name: (identifier) @variable.parameter)
(typed_parameter (identifier) @variable.parameter)
(typed_default_parameter name: (identifier) @variable.parameter)
(parameters (list_splat_pattern (identifier) @variable.parameter))
(parameters (dictionary_splat_pattern (identifier) @variable.parameter))
(lambda_parameters (identifier) @variable.parameter)
(keyword_argument name: (identifier) @variable.parameter)
([(identifier)] @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(attribute attribute: (identifier) @property)
(identifier) @variable

; Words
["class" "def" "lambda" "type"] @storage
["and" "in" "is" "is not" "not" "not in" "or"] @keyword.operator
["as" "assert" "async" "await" "break" "case" "continue" "del" "elif" "else" "except" "except*" "finally" "for" "from"
 "global" "if" "import" "match" "nonlocal" "pass" "raise" "return" "try" "while" "with" "yield"] @keyword.control
(for_statement "in" @keyword.control)
(for_in_clause "in" @keyword.control)
["exec" "print"] @function.builtin
["-" "-=" "!=" "*" "**" "**=" "*=" "/" "//" "//=" "/=" "&" "&=" "%" "%=" "^" "^=" "+" "->" "+=" "<" "<<" "<<=" "<=" "<>"
 "=" ":=" "==" ">" ">=" ">>" ">>=" "|" "|=" "~" "@="] @operator
