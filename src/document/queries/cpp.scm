; What only C++ has.
(this) @variable.language
(auto) @storage
; CUDA, which has no grammar of its own
([(identifier) (type_identifier)] @storage.modifier (#match? @storage.modifier "^__(constant|device|forceinline|global|host|managed|noinline|shared)__$"))
([(identifier) (type_identifier)] @storage (#any-of? @storage "bool" "char" "double" "float" "int" "void"))
(raw_string_literal) @string
(raw_string_delimiter) @string
(literal_suffix) @keyword

; Functions
(call_expression function: (identifier) @keyword.operator
  (#any-of? @keyword.operator "alignas" "const_cast" "dynamic_cast" "reinterpret_cast" "static_cast" "typeid"))
(template_function name: (identifier) @keyword.operator
  (#any-of? @keyword.operator "const_cast" "dynamic_cast" "reinterpret_cast" "static_cast"))
(call_expression function: (qualified_identifier name: (identifier) @function))
(call_expression function: (qualified_identifier name: (qualified_identifier name: (identifier) @function)))
(function_declarator declarator: (qualified_identifier name: (identifier) @function))
(function_declarator declarator: (qualified_identifier name: (qualified_identifier name: (identifier) @function)))
(template_function name: (identifier) @function)
(template_method name: (field_identifier) @function)
(destructor_name) @function
(operator_name "operator" @keyword.operator)
(operator_name) @function

; Types
(namespace_identifier) @type
(namespace_definition name: (_) @type)
(using_declaration (identifier) @type)
(concept_definition name: (identifier) @type)
(optional_parameter_declaration declarator: (identifier) @variable.parameter)
(parameter_declaration declarator: (reference_declarator (identifier) @variable.parameter))
(optional_parameter_declaration declarator: (reference_declarator (identifier) @variable.parameter))

; Words
["class" "concept" "decltype" "namespace" "template" "typename"] @storage
(access_specifier) @storage.modifier
["consteval" "constinit" "explicit" "final" "friend" "mutable" "override" "private" "protected" "public" "virtual"] @storage.modifier
["delete" "new" "noexcept" "requires" "static_assert"
 "and" "and_eq" "bitand" "bitor" "compl" "not" "not_eq" "or" "or_eq" "xor" "xor_eq"] @keyword.operator
["catch" "co_await" "co_return" "co_yield" "throw" "try" "using"] @keyword.control
["<=>" "->*" ".*"] @operator
(template_argument_list ["<" ">"] @plain)
(template_parameter_list ["<" ">"] @plain)
(reference_declarator ["&" "&&"] @storage.modifier)
(abstract_reference_declarator ["&" "&&"] @storage.modifier)
