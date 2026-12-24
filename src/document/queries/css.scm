; CSS
[(comment) (js_comment)] @comment

; Selectors
((tag_name) @tag (#match? @tag "-"))
(tag_name) @css.selector
(nesting_selector) @css.selector
(universal_selector) @css.selector
(namespace_name) @css.selector
(attribute_name) @css.selector
(pseudo_class_selector ":" @css.selector)
(pseudo_element_selector "::" @css.selector)
(id_selector "#" @css.selector)
(class_selector "." @css.selector)
(id_name) @css.selector
(class_name) @css.selector
(attribute_selector (plain_value) @string)
(attribute_selector ["=" "^=" "|=" "~=" "$=" "*="] @operator)
([">" "~" "+"] @operator)

; Properties
(property_name) @css.property
(feature_name) @css.property
((plain_value) @css.property (#match? @css.property "^--"))

; Values
((call_expression (function_name) @function.builtin (arguments (plain_value) @css.property)) (#eq? @function.builtin "url"))
(function_name) @function.builtin
((plain_value) @number (#match? @number "^[0-9.]+[a-z%]*$"))
(plain_value) @css.value
(important) @keyword
(grid_value) @css.value
(color_value) @css.value
(integer_value) @number
(float_value) @number
(string_value) @string

; Rules
["@media" "@import" "@charset" "@namespace" "@supports" "@keyframes"] @keyword.control
(at_keyword) @keyword.control
(keyframes_name) @variable
[(to) (from)] @css.selector
(keyword_query) @css.value
["and" "or" "not" "only" "of" "selector"] @keyword.operator
(binary_expression ["-" "*" "/" "+"] @operator)
