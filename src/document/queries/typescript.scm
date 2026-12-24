; What only TypeScript has.
(function_signature name: (identifier) @function)
(method_signature [name: (property_identifier) @function "?" @operator])
(abstract_method_signature name: (property_identifier) @function)
(call_expression function: [
  (identifier) @function
  (_ property: [(property_identifier) (private_property_identifier)] @function)
  (await_expression (identifier) @function)
  (non_null_expression [(identifier) @function (_ property: (property_identifier) @function)])
  (instantiation_expression (identifier) @function)])
((method_definition [
  name: (property_identifier) @storage
  name: (property_identifier) @function
  name: (private_property_identifier) @function
  "?" @operator])
  (#eq? @storage "constructor") (#not-eq? @function "constructor"))
((property_signature name: (property_identifier) @function type: (type_annotation (function_type))) (#set! "highlight.allow-overlap"))
((public_field_definition name: (property_identifier) @function value: (arrow_function)) (#set! "highlight.allow-overlap"))

; Parameters
(required_parameter pattern: [
  (identifier) @variable.parameter
  (rest_pattern (identifier) @variable.parameter)
  (array_pattern (identifier) @variable.parameter)
  (object_pattern [
    (shorthand_property_identifier_pattern) @variable.parameter
    (object_assignment_pattern left: (shorthand_property_identifier_pattern) @variable.parameter)
    (pair_pattern value: (identifier) @variable.parameter)])])
(optional_parameter [pattern: (identifier) @variable.parameter "?" @operator])
(index_signature name: (identifier) @variable.parameter)
(type_predicate name: (identifier) @variable.parameter)

; Types
(predefined_type) @type.builtin
(literal_type [(null) (undefined) (true) (false)] @type.builtin)
(this_type) @type.builtin
(type_identifier) @type
module: [(identifier) @type (_ (identifier) @type)]
(internal_module name: [(identifier) @type (_ [(identifier) (property_identifier)] @type)])
(module name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(extends_clause value: [(identifier) @type (_ object: (identifier) @type !index) (_ property: (property_identifier) @type)])
(import_require_clause (identifier) @variable)

; Members
(enum_body (property_identifier) @constant)
(enum_assignment name: (property_identifier) @constant)
(property_signature [name: (property_identifier) @variable.parameter "?" @operator])
(public_field_definition [
  name: (property_identifier) @variable.parameter
  name: (private_property_identifier) @variable.parameter
  ["?" "!"] @operator])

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
(type_arguments ["<" ">"] @plain)
(type_parameters ["<" ">"] @plain)
