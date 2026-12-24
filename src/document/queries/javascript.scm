; Parameters, which TypeScript has in a node of their own.
(formal_parameters [
  (identifier) @variable.parameter
  (rest_pattern (identifier) @variable.parameter)
  (assignment_pattern left: (identifier) @variable.parameter)
  (array_pattern (identifier) @variable.parameter)
  (object_pattern [
    (shorthand_property_identifier_pattern) @variable.parameter
    (object_assignment_pattern left: (shorthand_property_identifier_pattern) @variable.parameter)
    (pair_pattern value: (identifier) @variable.parameter)])])
(field_definition property: (property_identifier) @function value: (arrow_function))
function: [
  (identifier) @function
  (_ property: [(property_identifier) (private_property_identifier)] @function)
  (await_expression (identifier) @function)]
((method_definition [
  name: (property_identifier) @storage
  name: (property_identifier) @function
  name: (private_property_identifier) @function])
  (#eq? @storage "constructor") (#not-eq? @function "constructor"))
[(class_declaration name: (_) @type) (class name: (_) @type)]
(class_heritage [(identifier) @type (_ property: (property_identifier) @type)])
(field_definition property: [(property_identifier) (private_property_identifier)] @variable)
