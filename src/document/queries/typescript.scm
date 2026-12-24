; What only TypeScript has.
(function_signature name: (identifier) @function)
(method_signature name: (property_identifier) @function)
(abstract_method_signature name: (property_identifier) @function)
(call_expression function: (non_null_expression (identifier) @function))
(call_expression function: (non_null_expression (member_expression property: (property_identifier) @function)))
(call_expression function: (instantiation_expression (identifier) @function))
((property_signature name: (property_identifier) @function type: (type_annotation (function_type))) (#set! "highlight.allow-overlap"))
((public_field_definition name: (property_identifier) @function value: (arrow_function)) (#set! "highlight.allow-overlap"))

; Parameters
(required_parameter pattern: (this) @variable.language)
(required_parameter pattern: (identifier) @variable.parameter)
(required_parameter pattern: (rest_pattern (identifier) @variable.parameter))
(required_parameter pattern: (object_pattern (shorthand_property_identifier_pattern) @variable.parameter))
(required_parameter pattern: (object_pattern (object_assignment_pattern left: (shorthand_property_identifier_pattern) @variable.parameter)))
(required_parameter pattern: (object_pattern (pair_pattern value: (identifier) @variable.parameter)))
(required_parameter pattern: (array_pattern (identifier) @variable.parameter))
(optional_parameter pattern: (identifier) @variable.parameter)
(index_signature name: (identifier) @variable.parameter)
(type_predicate name: (identifier) @variable.parameter)
(function_type parameters: (formal_parameters (required_parameter pattern: (identifier) @variable.parameter)))

; Types
(predefined_type) @type.builtin
(literal_type [(null) (undefined) (true) (false)] @type.builtin)
(this_type) @type.builtin
(type_identifier) @type
(nested_type_identifier module: (identifier) @type)
(nested_type_identifier module: (nested_identifier (identifier) @type))
(internal_module name: (identifier) @type)
(internal_module name: (nested_identifier (identifier) @type))
(internal_module name: (nested_identifier (property_identifier) @type))
(module name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(extends_clause value: (identifier) @type)
(extends_clause value: (member_expression property: (property_identifier) @type))
(extends_clause value: (member_expression object: (identifier) @type))
(import_require_clause (identifier) @variable)

; Members
(enum_body (property_identifier) @constant)
(enum_assignment name: (property_identifier) @constant)
(property_signature name: (property_identifier) @variable.parameter)
(public_field_definition name: [(property_identifier) (private_property_identifier)] @variable.parameter)

; Words
["enum" "interface" "namespace" "module" "type"] @storage
["abstract" "accessor" "declare" "implements" "override" "private" "protected" "public" "readonly"] @storage.modifier
["asserts" "infer" "is" "keyof" "unique symbol"] @keyword.operator
["require" "satisfies"] @keyword.control
(type_annotation ":" @operator)
(type_predicate_annotation ":" @operator)
(asserts_annotation ":" @operator)
(omitting_type_annotation "-?:" @operator)
(opting_type_annotation "?:" @operator)
(conditional_type ["?" ":"] @operator)
(optional_parameter "?" @operator)
(property_signature "?" @operator)
(public_field_definition ["?" "!"] @operator)
(method_signature "?" @operator)
(method_definition "?" @operator)
(type_arguments ["<" ">"] @plain)
(type_parameters ["<" ">"] @plain)
